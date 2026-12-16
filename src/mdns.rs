//! mDNS advertisement of a fake Chromecast (`_googlecast._tcp.local`).
//!
//! This is what makes Cast senders on the LAN discover us. The TXT records
//! (`id`, `md`, `fn`, `ca`, ...) are what the Android Cast SDK / Google Home
//! reads to decide we are a plausible Chromecast.

use anyhow::{Context, Result};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use std::time::Duration;
use tracing::info;

/// Register `_googlecast._tcp.local` and return the daemon (keep it alive!).
pub struct Advertisement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Drop for Advertisement {
    fn drop(&mut self) {
        // Dropping ServiceDaemon alone leaves the old name in sender caches until its TTL expires.
        // Say goodbye first, then stop the daemon; a rename must not leave two receivers behind.
        if let Ok(status) = self.daemon.unregister(&self.fullname) {
            let _ = status.recv_timeout(Duration::from_secs(1));
        }
        if let Ok(status) = self.daemon.shutdown() {
            let _ = status.recv_timeout(Duration::from_secs(1));
        }
    }
}

pub fn advertise(
    friendly_name: &str,
    model: &str,
    device_id: &str,
    port: u16,
    capabilities: u32,
) -> Result<Advertisement> {
    let daemon = ServiceDaemon::new().context("failed to start mDNS daemon")?;

    let host_name = format!("{}.local.", sanitize_host(friendly_name));

    let ca = capabilities.to_string();
    let properties: Vec<(&str, &str)> = vec![
        ("id", device_id),     // device id (16 hex chars)
        ("ve", "05"),          // version
        ("md", model),         // model, e.g. "Chromecast Ultra"
        ("fn", friendly_name), // friendly name
        ("ca", &ca),           // capabilities bitmask (decimal)
        ("st", "0"),           // setup state
        ("ic", "/setup/icon.png"),
        ("nf", "1"),
        ("rs", ""),
    ];

    // No address up front: a machine with a VPN, a hotspot or Docker running has several LAN
    // addresses, and picking one here advertised the receiver on an address senders on the other
    // network could not dial. With addr-auto the daemon answers every interface with its own
    // address, and keeps doing so when one appears or disappears.
    let mut service = ServiceInfo::new(
        "_googlecast._tcp.local.",
        friendly_name,
        &host_name,
        "",
        port,
        &properties[..],
    )
    .context("failed to build mDNS service info")?;
    // IPv4 only: the extra AAAA set (link-local, one per interface) is noise a Cast sender has to
    // sort through before it can dial us, and nothing about Cast needs it.
    service.set_interfaces(vec![IfKind::IPv4]);
    let service = service.enable_addr_auto();

    let fullname = service.get_fullname().to_string();
    daemon
        .register(service)
        .context("failed to register mDNS service")?;

    info!(
        "advertising _googlecast._tcp.local '{friendly_name}' ({model}) on all interfaces, port {port}"
    );
    Ok(Advertisement { daemon, fullname })
}

fn sanitize_host(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "openchromecast".to_string()
    } else {
        cleaned
    }
}
