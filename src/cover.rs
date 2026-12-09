//! Fetching the artwork a sender offers, because mpv cannot.
//!
//! A Cast `LOAD` may carry `metadata.images`, and the URL points back at the sender: a phone on the same
//! network, serving plain HTTP. mpv can only be *given* a file, so the picture is fetched now and handed
//! over as a path. This is deliberately not a dependency - it is one GET of a small image from a device
//! next door, over `http`, and there is nothing here for a TLS stack or a connection pool to do.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

/// A cover is a poster, not a file. Anything past this is a sender that is not sending one, and the
/// connection is dropped rather than the process growing until the kernel kills it.
const MAX_BODY: usize = 8 * 1024 * 1024;
/// The sender is on the same network, so a connect that takes longer is a host that is not there.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// One read. A peer that has stopped sending is one this cast does not need a cover from.
const READ_TIMEOUT: Duration = Duration::from_secs(5);
/// The whole exchange, so a peer dripping a byte per read cannot hold the load open.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(15);

/// Download `url` into the temporary directory and return where it landed.
///
/// `None` for anything that is not a plain `http` URL, for a network that will not answer, and for a
/// response that is not a 200 - all of which are a track with no cover rather than a failed cast.
pub async fn fetch(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("http://")?;
    let (authority, path) = match rest.find("/") {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let authority = if authority.contains(":") {
        authority.to_string()
    } else {
        format!("{authority}:80")
    };

    // The URL comes from whoever sent the `LOAD`, so it is not a host this code chose: resolve it,
    // keep the answers a cover could live at, and connect to one of those. The sender is on the local
    // network, so private ranges are the normal case and are allowed; the receiver itself and the
    // machine's metadata service are not.
    let addresses = timeout(CONNECT_TIMEOUT, tokio::net::lookup_host(&authority))
        .await
        .ok()?
        .ok()?;
    let mut stream = None;
    for address in addresses.filter(reachable) {
        if let Ok(Ok(connected)) =
            timeout(CONNECT_TIMEOUT, tokio::net::TcpStream::connect(address)).await
        {
            stream = Some(connected);
            break;
        }
    }
    let mut stream = stream?;

    let request = format!("GET {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.ok()?;
    let raw = timeout(TOTAL_TIMEOUT, read_capped(&mut stream))
        .await
        .ok()??;

    let picture = body_of(&raw)?;
    // One directory per process, so two receivers on one machine do not hand each other a file, and
    // nothing lands on a path another user could have made a symlink at.
    let dir = std::env::temp_dir().join(format!("openchromecast-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join("cover");
    std::fs::write(&out, picture).ok()?;
    Some(out)
}

/// Whether a resolved address is one a cover could be at. Loopback is the receiver itself, link-local is
/// the machine's metadata service, and neither is a phone casting a video.
fn reachable(address: &SocketAddr) -> bool {
    match address.ip() {
        IpAddr::V4(ip) => {
            !(ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_multicast())
        }
        IpAddr::V6(ip) => !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast()),
    }
}

/// The response, one read at a time, with a ceiling: `read_to_end` on a socket a stranger controls is
/// however many bytes that stranger decides to send.
async fn read_capped(stream: &mut tokio::net::TcpStream) -> Option<Vec<u8>> {
    let mut raw = Vec::new();
    let mut buffer = vec![0u8; 16 * 1024];
    loop {
        let read = timeout(READ_TIMEOUT, stream.read(&mut buffer))
            .await
            .ok()?
            .ok()?;
        if read == 0 {
            return Some(raw);
        }
        raw.extend_from_slice(&buffer[..read]);
        if raw.len() > MAX_BODY + 64 * 1024 {
            return None;
        }
    }
}

/// The payload of a response: past the headers, and de-chunked if it arrived that way.
fn body_of(raw: &[u8]) -> Option<Vec<u8>> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let (head, body) = raw.split_at(split);
    let head = String::from_utf8_lossy(head).to_ascii_lowercase();
    if !head.starts_with("http/1.1 200") && !head.starts_with("http/1.0 200") {
        return None;
    }
    if !head.contains("transfer-encoding: chunked") {
        return Some(body.to_vec());
    }
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest.windows(2).position(|w| w == b"\r\n")?;
        let size =
            usize::from_str_radix(std::str::from_utf8(&rest[..line_end]).ok()?.trim(), 16).ok()?;
        rest = rest.get(line_end + 2..)?;
        if size == 0 {
            break;
        }
        out.extend_from_slice(rest.get(..size)?);
        rest = rest.get(size + 2..)?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::body_of;

    fn response(head: &str, body: &[u8]) -> Vec<u8> {
        let mut raw = head.as_bytes().to_vec();
        raw.extend_from_slice(body);
        raw
    }

    #[test]
    fn a_plain_response_keeps_its_body() {
        let raw = response("HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\n", b"png");
        assert_eq!(body_of(&raw).as_deref(), Some(&b"png"[..]));
    }

    #[test]
    fn a_chunked_response_is_joined() {
        let raw = response(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
        );
        assert_eq!(body_of(&raw).as_deref(), Some(&b"abcde"[..]));
    }

    #[test]
    fn a_response_that_is_not_a_200_is_no_cover() {
        let raw = response("HTTP/1.1 404 Not Found\r\n\r\n", b"nope");
        assert!(body_of(&raw).is_none());
    }

    #[test]
    fn a_response_with_no_header_is_no_cover() {
        assert!(body_of(b"not http at all").is_none());
    }

    #[test]
    fn a_chunked_response_that_lies_about_its_length_is_no_cover() {
        let raw = response(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            b"ff\r\nabc",
        );
        assert!(body_of(&raw).is_none());
    }
}
