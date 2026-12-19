//! Relay mirroring between gateways (`--mirror http://host:port`, А-47): no single relay is a point of failure.
//!
//! Pull only. Every few seconds the gateway lists what a peer gateway holds and copies what it lacks — but only what
//! verifies on its own, so a hostile peer can add nothing a client would not already reject:
//! - content-addressed blobs (`hs/`, `env/`, `dir/`, `disclosures/`): the bytes must hash (BLAKE3) to the file name;
//! - address certificates (`certs/<id>.cert`): the hybrid signature must verify for that ID (DC-1 §1.1a).
//!
//! Nothing is ever deleted or overwritten by mirroring; copies count against the local relay quota.
//! Peers are `https://host[:port]` (rustls, Mozilla roots, verification on) or `http://host:port` (a private link).

use std::io::{Read, Write};

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use crate::MAX_FILE;

/// The one directory of content-addressed blobs (`<blake3 hex>.bin`): UB-1, doc 56 §3в. Handshakes, envelopes,
/// profiles, address certificates and disclosures all live here, one size each (`zbond_chat::ub`).
pub const BLOB_DIRS: [&str; 1] = [zbond_chat::ub::DIR];
/// At most this many files copied from one peer in one round (the rest come next round).
pub const ROUND_MAX: usize = 500;

/// A peer gateway: `https://host[:port]` or `http://host:port`.
#[derive(Clone, Debug)]
pub struct Peer {
    pub host: String,
    pub port: u16,
    pub tls: bool,
}

impl Peer {
    pub fn parse(url: &str) -> Result<Peer, String> {
        let (tls, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else {
            return Err("mirror: http(s)://host[:port]".into());
        };
        let rest = rest.trim_end_matches('/');
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) if !h.ends_with(']') || rest.starts_with('[') => {
                (h, p.parse().map_err(|_| "mirror: bad port")?)
            }
            _ if tls => (rest, 443),
            _ => return Err("mirror: http needs host:port".into()),
        };
        if host.is_empty()
            || !host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-[]:".contains(&c))
        {
            return Err("mirror: bad host".into());
        }
        Ok(Peer {
            host: host.into(),
            port,
            tls,
        })
    }

    fn get(&self, target: &str) -> Result<Vec<u8>, String> {
        match self.request("GET", target, &[])? {
            (200, b) => Ok(b),
            (st, _) => Err(format!("HTTP {st}")),
        }
    }

    /// One HTTP/1.1 request; returns (status, body).
    fn request(&self, method: &str, target: &str, body: &[u8]) -> Result<(u16, Vec<u8>), String> {
        // through `--proxy` / `--tor` when set (a home gateway's upstream must not learn the user's IP)
        let tcp = zbond_testnet::net::dial_blocking(
            self.host.trim_matches(['[', ']']),
            self.port,
            Duration::from_secs(
                if zbond_testnet::net::proxy_for(&self.host)
                    .ok()
                    .flatten()
                    .is_some()
                {
                    30
                } else {
                    3
                },
            ),
        )
        .map_err(|e| e.to_string())?;
        tcp.set_read_timeout(Some(Duration::from_secs(15)))
            .map_err(|e| e.to_string())?;
        let mut req = format!(
            "{method} {target} HTTP/1.1\r\nHost: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            self.host,
            body.len()
        )
        .into_bytes();
        req.extend_from_slice(body);
        let buf = if self.tls {
            // Classical TLS (ring has no ML-KEM): fine here — only public certificates and blobs that are already
            // PQ-sealed end to end cross this link (invariant 9 holds at the inner layer, А-47.7).
            #[allow(deprecated)]
            let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
                rustls::crypto::ring::default_provider(),
            ))
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(rustls::RootCertStore {
                roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
            })
            .with_no_client_auth();
            let name = rustls::pki_types::ServerName::try_from(
                self.host.trim_matches(['[', ']']).to_string(),
            )
            .map_err(|e| e.to_string())?;
            let conn =
                rustls::ClientConnection::new(Arc::new(cfg), name).map_err(|e| e.to_string())?;
            exchange(rustls::StreamOwned::new(conn, tcp), &req)?
        } else {
            exchange(tcp, &req)?
        };
        let sep = buf
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("malformed answer")?;
        let head = String::from_utf8_lossy(&buf[..sep]);
        let st: u16 = head
            .split(' ')
            .nth(1)
            .and_then(|c| c.parse().ok())
            .ok_or("malformed answer")?;
        if head
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
        {
            return Err("chunked answers are not read".into());
        }
        Ok((st, buf[sep + 4..].to_vec()))
    }

    fn list(&self, dir: &str) -> Vec<String> {
        let Ok(b) = self.get(&format!("/relay/list?p={dir}")) else {
            return vec![];
        };
        let Ok(serde_json::Value::Array(v)) = serde_json::from_slice(&b) else {
            return vec![];
        };
        v.iter()
            .filter(|e| e["type"] == "file")
            .filter_map(|e| e["name"].as_str().map(str::to_string))
            .collect()
    }
}

/// Sends `req`, reads the answer to the end (a peer that closes TLS without `close_notify` still counts).
fn exchange<S: Read + Write>(mut s: S, req: &[u8]) -> Result<Vec<u8>, String> {
    s.write_all(req).map_err(|e| e.to_string())?;
    let mut buf = vec![];
    match s.take((MAX_FILE + (64 << 10)) as u64).read_to_end(&mut buf) {
        Ok(_) => Ok(buf),
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !buf.is_empty() => Ok(buf),
        Err(e) => Err(e.to_string()),
    }
}

fn hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

/// Does `bytes` belong under `dir/name` on its own merits?
pub fn verifies(dir: &str, name: &str, bytes: &[u8]) -> bool {
    if bytes.len() > MAX_FILE {
        return false;
    }
    // UB-1: named by its hash, and a well-formed blob (whole units, known kind, length inside): anything else is
    // refused at the door, so junk on the relay has the one size and shape real records have
    BLOB_DIRS.contains(&dir)
        && name.strip_suffix(".bin").is_some_and(hex64)
        && name == format!("{}.bin", blake3::hash(bytes).to_hex())
        && zbond_chat::ub::unwrap(bytes).is_some()
}

/// Is `name` already here (in the journal with `--pack`, else in the folder)?
fn local_has(root: &Path, dir: &str, name: &str) -> bool {
    match crate::pack::PACK.get() {
        Some(p) => p.has(name),
        None => root.join(dir).join(name).exists(),
    }
}

/// One round against one peer: copy what verifies and we lack. `store(dest, bytes)` seals the verified bytes at
/// `dest` within the quota and counts them (true = a new file was stored; А-73.7: nothing is counted for a file that
/// was already there, so racing the mirror with the same blob cannot inflate the quota counter).
/// Returns how many files were copied.
pub fn round(root: &Path, peer: &Peer, store: &dyn Fn(&Path, &[u8]) -> bool) -> usize {
    let mut n = 0;
    for dir in BLOB_DIRS {
        let local = root.join(dir);
        for name in peer.list(dir) {
            if n >= ROUND_MAX {
                return n;
            }
            let ok_name = name.strip_suffix(".bin").is_some_and(hex64);
            if !ok_name || local_has(root, dir, &name) {
                continue;
            }
            let Ok(b) = peer.get(&format!("/relay/read?p={dir}/{name}")) else {
                continue;
            };
            if !verifies(dir, &name, &b) {
                continue;
            }
            let stored = match crate::pack::PACK.get() {
                Some(p) => p.add(&name, &b) == Ok(true),
                None => std::fs::create_dir_all(&local).is_ok() && store(&local.join(&name), &b),
            };
            if stored {
                n += 1;
            }
        }
    }
    n
}

/// Upstream push (`--upstream`): send the peer every local file that verifies and it lacks — for a gateway next to
/// a native zbondd behind NAT, which the public gateway cannot pull from. The peer accepts relay writes from anyone
/// (as from browsers) and its own quota applies. Returns how many files were sent.
pub fn push(root: &Path, peer: &Peer) -> usize {
    let mut n = 0;
    for dir in BLOB_DIRS {
        let names: Vec<String> = match crate::pack::PACK.get() {
            Some(p) => p.names(),
            None => match std::fs::read_dir(root.join(dir)) {
                Ok(rd) => rd
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect(),
                Err(_) => continue,
            },
        };
        let remote: std::collections::BTreeSet<String> = peer.list(dir).into_iter().collect();
        let mut made = false;
        for name in names {
            if n >= ROUND_MAX {
                return n;
            }
            if remote.contains(&name) {
                continue;
            }
            let b = match crate::pack::PACK.get() {
                Some(p) => p.get(&name),
                None => std::fs::read(root.join(dir).join(&name)).ok(),
            };
            let Some(b) = b else {
                continue;
            };
            if !verifies(dir, &name, &b) {
                continue;
            }
            if !made {
                let _ = peer.request("POST", &format!("/relay/mkdir?p={dir}"), &[]);
                made = true;
            }
            if matches!(
                peer.request("PUT", &format!("/relay/write?p={dir}/{name}"), &b),
                Ok((200, _))
            ) {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peer_urls() {
        let p = Peer::parse("https://gate.example.org").unwrap();
        assert!(p.tls && p.port == 443 && p.host == "gate.example.org");
        let p = Peer::parse("https://gate.example.org:8443/").unwrap();
        assert!(p.tls && p.port == 8443);
        let p = Peer::parse("http://10.0.0.2:8790").unwrap();
        assert!(!p.tls && p.port == 8790 && p.host == "10.0.0.2");
        for bad in [
            "gate:1",
            "ftp://x:1",
            "http://x",
            "http://:1",
            "https://a b",
            "http://x:port",
        ] {
            assert!(Peer::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_self_verifying_files() {
        let b = &zbond_chat::ub::wrap(zbond_chat::ub::Kind::Handshake, b"blob")[..];
        let name = format!("{}.bin", blake3::hash(b).to_hex());
        assert!(verifies("b", &name, b));
        assert!(!verifies("b", &name, b"other"));
        assert!(
            !verifies("env", &name, b),
            "the folders before UB-1 are not mirrored"
        );
        assert!(!verifies("chain", &name, b));
        let raw = b"blob";
        let rn = format!("{}.bin", blake3::hash(raw).to_hex());
        assert!(!verifies("b", &rn, raw), "self-verifying but not UB-1");
    }
}
