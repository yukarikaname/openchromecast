//! The sender half: find a receiver over mDNS, then drive it.
//!
//! A sender needs no Google identity at all. Device auth is the receiver proving itself to us, not the
//! other way round, so this half talks to a real Chromecast and to our own receiver alike, and the TLS
//! certificate is accepted as-is: every receiver out there is self-signed by design.
//!
//! Only the flinging workflow lives here (launch, load, transport control). Mirroring and DRM are out of
//! scope for the same reason they are out of scope for the receiver.

use crate::config::{Command, ControlAction};
use crate::proto::cast_channel::{
    AuthChallenge, CastMessage, DeviceAuthMessage, HashAlgorithm, PayloadType, SignatureAlgorithm,
};
use crate::server::{NS_CONNECTION, NS_DEVICE_AUTH, NS_HEARTBEAT, NS_MEDIA, NS_RECEIVER};
use anyhow::{Context, Result, bail};
use mdns_sd::{ServiceDaemon, ServiceEvent};
use prost::Message as _;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use serde_json::{Value, json};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tracing::{debug, info};

/// The app every receiver has: Google's default media receiver, which is what plays a plain URL.
const DEFAULT_RECEIVER_APP: &str = "CC1AD845";
/// How long discovery listens before returning what it has.
const DISCOVERY_TIME: Duration = Duration::from_secs(4);
/// One Cast call, including the receiver's answer.
const CALL_TIME: Duration = Duration::from_secs(15);

/// A receiver discovered on the LAN.
#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    pub addr: IpAddr,
    pub port: u16,
}

/// Listen for `_googlecast._tcp` advertisements and return what answered.
pub async fn discover(wait: Duration) -> Result<Vec<Device>> {
    let daemon = ServiceDaemon::new().context("failed to start mDNS daemon")?;
    let events = daemon.browse("_googlecast._tcp.local.")?;
    let mut devices = Vec::new();
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left.is_zero() {
            break;
        }
        let Ok(event) = timeout(left, events.recv_async()).await else {
            break;
        };
        let Ok(ServiceEvent::ServiceResolved(info)) = event else {
            continue;
        };
        // Loopback is advertised too, and it is only useful to a sender on this same machine; a LAN
        // address is always the better answer when there is one.
        let addr = info
            .get_addresses()
            .iter()
            .find(|ip| ip.is_ipv4() && !ip.to_ip_addr().is_loopback())
            .or_else(|| info.get_addresses().iter().find(|ip| ip.is_ipv4()))
            .map(|ip| ip.to_ip_addr());
        let Some(addr) = addr else {
            continue;
        };
        let device = Device {
            name: info
                .get_property_val_str("fn")
                .unwrap_or_else(|| info.get_fullname())
                .to_string(),
            addr,
            port: info.get_port(),
        };
        if !devices
            .iter()
            .any(|d: &Device| d.name == device.name && d.addr == device.addr)
        {
            devices.push(device);
        }
    }
    let _ = daemon.shutdown();
    Ok(devices)
}

/// Pick the receiver the user asked for, or the only one there is.
async fn pick(to: Option<&str>) -> Result<Device> {
    let devices = discover(DISCOVERY_TIME).await?;
    if let Some(want) = to {
        // An address is used as-is, a name is matched loosely because friendly names have spaces.
        if let Ok(addr) = want.parse::<IpAddr>() {
            return Ok(Device {
                name: want.to_string(),
                addr,
                port: 8009,
            });
        }
        let want = want.to_lowercase();
        return devices
            .into_iter()
            .find(|d| d.name.to_lowercase().contains(&want))
            .with_context(|| format!("no receiver matching '{want}' on the LAN"));
    }
    match devices.len() {
        0 => bail!("no Cast receiver found on the LAN; pass --to <ip> to skip discovery"),
        1 => Ok(devices.into_iter().next().expect("one device")),
        _ => {
            for d in &devices {
                println!("{} ({}:{})", d.name, d.addr, d.port);
            }
            bail!("more than one receiver; pick one with --to <name>")
        }
    }
}

/// Accept the receiver's certificate whatever it is: Cast receivers are self-signed on purpose, and the
/// device-auth exchange that follows is what binds the session to that certificate.
#[derive(Debug)]
struct AcceptReceiverCert {
    schemes: Vec<rustls::SignatureScheme>,
}

impl ServerCertVerifier for AcceptReceiverCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.schemes.clone()
    }
}

/// One sender connection: TLS plus the bookkeeping a session needs.
struct Session {
    stream: TlsStream<TcpStream>,
    next_request: u32,
    /// The launched app's transport, which is where media commands go.
    transport: Option<String>,
    media_session: Option<u64>,
}

impl Session {
    /// TLS, device auth, then the virtual connection to the receiver.
    async fn connect(device: &Device) -> Result<Self> {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let verifier = AcceptReceiverCert {
            schemes: provider
                .signature_verification_algorithms
                .supported_schemes(),
        };
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        let server_name = ServerName::try_from(device.addr.to_string())?;
        let tcp = TcpStream::connect((device.addr, device.port)).await?;
        let connector = TlsConnector::from(Arc::new(config));
        let mut session = Self {
            stream: connector.connect(server_name, tcp).await?,
            next_request: 0,
            transport: None,
            media_session: None,
        };
        session.authenticate().await?;
        session
            .send(NS_CONNECTION, "receiver-0", &json!({"type": "CONNECT"}))
            .await?;
        info!(
            "connected to {} ({}:{})",
            device.name, device.addr, device.port
        );
        Ok(session)
    }

    /// Sign-nonce challenge: the receiver answers with its certificate chain and a signature over
    /// `nonce || tls_cert_der`. A permissive sender records the chain instead of path-building it.
    async fn authenticate(&mut self) -> Result<()> {
        let challenge = DeviceAuthMessage {
            challenge: Some(AuthChallenge {
                signature_algorithm: Some(SignatureAlgorithm::RsassaPkcs1v15 as i32),
                sender_nonce: Some(uuid::Uuid::new_v4().as_bytes().to_vec()),
                hash_algorithm: Some(HashAlgorithm::Sha256 as i32),
            }),
            ..Default::default()
        };
        self.write(
            NS_DEVICE_AUTH,
            "receiver-0",
            None,
            Some(challenge.encode_to_vec()),
        )
        .await?;
        loop {
            let msg = self.read().await?;
            if msg.namespace == NS_DEVICE_AUTH {
                let auth = DeviceAuthMessage::decode(msg.payload_binary.as_deref().unwrap_or(&[]))?;
                if auth.error.is_some() {
                    bail!("receiver rejected device auth");
                }
                let response = auth.response.context("empty device-auth response")?;
                debug!(
                    "device auth: {} chain cert(s), {} byte signature",
                    1 + response.intermediate_certificate.len(),
                    response.signature.len()
                );
                return Ok(());
            }
        }
    }

    async fn write(
        &mut self,
        namespace: &str,
        destination: &str,
        json_payload: Option<String>,
        binary_payload: Option<Vec<u8>>,
    ) -> Result<()> {
        let msg = CastMessage {
            protocol_version: 0,
            source_id: "sender-0".to_string(),
            destination_id: destination.to_string(),
            namespace: namespace.to_string(),
            payload_type: if binary_payload.is_some() {
                PayloadType::Binary as i32
            } else {
                PayloadType::String as i32
            },
            payload_utf8: json_payload,
            payload_binary: binary_payload,
            ..Default::default()
        };
        let bytes = msg.encode_to_vec();
        self.stream
            .write_all(&(bytes.len() as u32).to_be_bytes())
            .await?;
        self.stream.write_all(&bytes).await?;
        Ok(())
    }

    async fn send(&mut self, namespace: &str, destination: &str, payload: &Value) -> Result<()> {
        self.write(namespace, destination, Some(payload.to_string()), None)
            .await
    }

    /// Read the next message that is not a heartbeat, answering pings as they come.
    async fn read(&mut self) -> Result<CastMessage> {
        loop {
            let msg = timeout(CALL_TIME, crate::server::read_message(&mut self.stream))
                .await
                .context("timed out waiting for the receiver")??;
            if msg.namespace == NS_HEARTBEAT {
                self.send(NS_HEARTBEAT, "receiver-0", &json!({"type": "PONG"}))
                    .await?;
                continue;
            }
            return Ok(msg);
        }
    }

    /// Send a request and wait for the answer with the same request id, keeping the latest media
    /// session id as a side effect of whatever passes by.
    async fn call(
        &mut self,
        namespace: &str,
        destination: &str,
        mut payload: Value,
    ) -> Result<Value> {
        self.next_request += 1;
        let id = self.next_request;
        payload["requestId"] = json!(id);
        self.send(namespace, destination, &payload).await?;
        loop {
            let msg = self.read().await?;
            let Some(text) = msg.payload_utf8 else {
                continue;
            };
            let body: Value = serde_json::from_str(&text)?;
            if let Some(session) = media_session_id(&body) {
                self.media_session = Some(session);
            }
            if body.get("requestId").and_then(Value::as_u64) == Some(id as u64) {
                if body.get("type").and_then(Value::as_str) == Some("INVALID_REQUEST") {
                    bail!("receiver rejected the request: {text}");
                }
                return Ok(body);
            }
        }
    }

    /// The launched app's transport, launching the default receiver if nothing is running yet.
    async fn transport(&mut self, launch: bool) -> Result<String> {
        if let Some(transport) = &self.transport {
            return Ok(transport.clone());
        }
        let answer = if launch {
            self.call(
                NS_RECEIVER,
                "receiver-0",
                json!({"type": "LAUNCH", "appId": DEFAULT_RECEIVER_APP}),
            )
            .await?
        } else {
            self.call(NS_RECEIVER, "receiver-0", json!({"type": "GET_STATUS"}))
                .await?
        };
        let transport = answer
            .pointer("/status/applications/0/transportId")
            .and_then(Value::as_str)
            .context("no media application is running on the receiver")?
            .to_string();
        self.send(NS_CONNECTION, &transport, &json!({"type": "CONNECT"}))
            .await?;
        self.transport = Some(transport.clone());
        Ok(transport)
    }

    /// PLAY, PAUSE, SEEK and STOP all address one media session.
    async fn media_command(&mut self, action: ControlAction, position: Option<f64>) -> Result<()> {
        let transport = self.transport(false).await?;
        if self.media_session.is_none() {
            self.call(NS_MEDIA, &transport, json!({"type": "GET_STATUS"}))
                .await?;
        }
        let session = self
            .media_session
            .context("nothing is playing on the receiver")?;
        let mut payload = json!({"type": action.cast_type(), "mediaSessionId": session});
        if matches!(action, ControlAction::Seek) {
            payload["currentTime"] = json!(position.context("seek needs --position <seconds>")?);
            payload["resumeState"] = json!("PLAYBACK_START");
        }
        let answer = self.call(NS_MEDIA, &transport, payload).await?;
        // A STOP answer already says IDLE, and re-asking would race the session teardown.
        if matches!(action, ControlAction::Status | ControlAction::Stop) {
            print_media_status(&answer);
            return Ok(());
        }
        // The receiver applies a command through its player, and the player's state snapshot updates
        // asynchronously (mpv emits the property change after the fact), so an immediate status read is
        // the old state and looks like the command did nothing. Give it a beat, then ask.
        tokio::time::sleep(Duration::from_millis(400)).await;
        let fresh = self
            .call(NS_MEDIA, &transport, json!({"type": "GET_STATUS"}))
            .await?;
        print_media_status(&fresh);
        Ok(())
    }
}

fn media_session_id(body: &Value) -> Option<u64> {
    if body.get("type").and_then(Value::as_str) != Some("MEDIA_STATUS") {
        return None;
    }
    body.pointer("/status/0/mediaSessionId")
        .and_then(Value::as_u64)
}

/// What a person running the CLI wants to know, not the whole status document.
fn print_media_status(body: &Value) {
    if let Some(status) = body.pointer("/status/0") {
        println!(
            "{}  {:.1}s / {:.1}s",
            status
                .get("playerState")
                .and_then(Value::as_str)
                .unwrap_or("?"),
            status
                .get("currentTime")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
            status
                .pointer("/media/duration")
                .and_then(Value::as_f64)
                .unwrap_or(0.0),
        );
    }
}

impl ControlAction {
    fn cast_type(self) -> &'static str {
        match self {
            ControlAction::Play => "PLAY",
            ControlAction::Pause => "PAUSE",
            ControlAction::Stop => "STOP",
            ControlAction::Seek => "SEEK",
            ControlAction::Status => "GET_STATUS",
        }
    }
}

/// Entry point for the sender subcommands.
pub async fn run(command: Command) -> Result<()> {
    match command {
        Command::Discover => {
            let devices = discover(DISCOVERY_TIME).await?;
            if devices.is_empty() {
                println!("no Cast receiver found on the LAN");
            }
            for d in devices {
                println!("{}  {}:{}", d.name, d.addr, d.port);
            }
            Ok(())
        }
        Command::Send {
            url,
            to,
            content_type,
            title,
        } => {
            let device = pick(to.as_deref()).await?;
            let mut session = Session::connect(&device).await?;
            let transport = session.transport(true).await?;
            let answer = session
                .call(
                    NS_MEDIA,
                    &transport,
                    json!({
                        "type": "LOAD",
                        "media": {
                            "contentId": url,
                            "contentType": content_type,
                            "streamType": "BUFFERED",
                            "metadata": {"metadataType": 0, "title": title.unwrap_or(url.clone())},
                        },
                        "autoplay": true,
                        "currentTime": 0,
                    }),
                )
                .await?;
            print_media_status(&answer);
            Ok(())
        }
        Command::Control {
            action,
            to,
            position,
        } => {
            let device = pick(to.as_deref()).await?;
            let mut session = Session::connect(&device).await?;
            session.media_command(action, position).await
        }
    }
}
