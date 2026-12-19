//! gRPC channel to lightwalletd: TLS always (rustls, verification on), optional proxy: an HTTP CONNECT tunnel
//! (`http://host:port`) or SOCKS5 with the name resolved by the proxy (`socks5h://host:port`, Tor's 9050), from
//! [`set_proxy`] (`zbondd --proxy` / `--tor`) or else `HTTPS_PROXY`. Loopback targets always go direct.
//!
//! tonic does not read the proxy environment, so the TCP leg is ours: [`Connector`] dials the proxy, sends
//! `CONNECT host:port`, checks `200`, and hands the tunnel to tonic, which runs TLS (ALPN `h2`) over it with
//! the server name of the endpoint. Trust roots: the Mozilla set (`webpki-roots`) plus every certificate in
//! `SSL_CERT_FILE` (if set) and in an explicit `--ca-file`. TLS verification is never disabled.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use http::Uri;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint};

use crate::network::ZNet;
use crate::Error;

/// Connect (TCP + proxy + TLS handshake) deadline.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Per-request deadline for unary calls (streaming calls are bounded by the caller).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// Longest proxy reply head we read.
const MAX_PROXY_HEAD: usize = 8 * 1024;

/// How the proxy is spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyKind {
    /// `CONNECT host:port` over HTTP/1.1.
    Http,
    /// SOCKS5, no authentication, the target sent as a name (the proxy resolves it: no DNS leak).
    Socks5,
}

/// Proxy for the TCP leg.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proxy {
    pub kind: ProxyKind,
    pub host: String,
    pub port: u16,
}

/// The proxy set for this process (`zbondd --proxy URL` / `--tor`); `None` inside = explicitly none.
static PROXY: std::sync::OnceLock<Option<Proxy>> = std::sync::OnceLock::new();

/// Sets the proxy for this process: every lightwalletd connection, and [`dial_blocking`] (the gateway's mirror).
/// Takes precedence over `HTTPS_PROXY`. Once per process; a second call fails.
pub fn set_proxy(p: Option<Proxy>) -> Result<(), Error> {
    PROXY
        .set(p)
        .map_err(|_| Error::Transport("proxy already set".into()))
}

/// The proxy for `target_host`: loopback never; else the one set by [`set_proxy`]; else the environment.
pub fn proxy_for(target_host: &str) -> Result<Option<Proxy>, Error> {
    if is_loopback(target_host) {
        return Ok(None);
    }
    match PROXY.get() {
        Some(p) => Ok(p.clone()),
        None => proxy_from_env(target_host),
    }
}

/// `localhost`, `127.x.y.z`, `::1`.
pub fn is_loopback(h: &str) -> bool {
    let h = h.trim_start_matches('[').trim_end_matches(']');
    h.eq_ignore_ascii_case("localhost")
        || h == "::1"
        || h.parse::<std::net::Ipv4Addr>()
            .is_ok_and(|a| a.is_loopback())
}

fn valid_host(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && h.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

/// Parses `http://host:port` (as in `HTTPS_PROXY`) or `socks5h://host:port` (`socks5://` is taken as `socks5h`:
/// the name always goes to the proxy, never to the local resolver). Credentials and other schemes are refused.
pub fn parse_proxy(url: &str) -> Result<Proxy, Error> {
    let (kind, rest) = if let Some(r) = url.strip_prefix("http://") {
        (ProxyKind::Http, r)
    } else if let Some(r) = url
        .strip_prefix("socks5h://")
        .or_else(|| url.strip_prefix("socks5://"))
    {
        (ProxyKind::Socks5, r)
    } else {
        return Err(Error::Transport(format!(
            "proxy URL must be http://host:port or socks5h://host:port, got {url:?}"
        )));
    };
    let rest = rest.trim_end_matches('/');
    if rest.contains('@') {
        return Err(Error::Transport(
            "proxy credentials in the URL are not supported".into(),
        ));
    }
    let (host, port) = rest
        .rsplit_once(':')
        .ok_or_else(|| Error::Transport("proxy URL without port".into()))?;
    let port: u16 = port
        .parse()
        .map_err(|_| Error::Transport("bad proxy port".into()))?;
    if !valid_host(host) {
        return Err(Error::Transport("bad proxy host".into()));
    }
    Ok(Proxy {
        kind,
        host: host.to_string(),
        port,
    })
}

/// Is `host` excluded from proxying by a `NO_PROXY` list (exact name, `.suffix` / `suffix` domain match, `*`)?
pub fn no_proxy_matches(list: &str, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    list.split(',')
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .any(|e| {
            if e == "*" {
                return true;
            }
            let e = e.trim_start_matches("*.").trim_start_matches('.');
            host == e || host.ends_with(&format!(".{e}"))
        })
}

/// Proxy from the environment for `target_host` (`HTTPS_PROXY`/`https_proxy`, minus `NO_PROXY`/`no_proxy`).
pub fn proxy_from_env(target_host: &str) -> Result<Option<Proxy>, Error> {
    let get = |a: &str, b: &str| {
        std::env::var(a)
            .or_else(|_| std::env::var(b))
            .ok()
            .filter(|v| !v.is_empty())
    };
    let Some(url) = get("HTTPS_PROXY", "https_proxy") else {
        return Ok(None);
    };
    if let Some(np) = get("NO_PROXY", "no_proxy") {
        if no_proxy_matches(&np, target_host) {
            return Ok(None);
        }
    }
    parse_proxy(&url).map(Some)
}

/// TCP leg for tonic: direct, or a CONNECT tunnel through [`Proxy`].
#[derive(Clone, Debug)]
pub struct Connector {
    pub proxy: Option<Proxy>,
}

type BoxFut<T> = Pin<Box<dyn Future<Output = Result<T, std::io::Error>> + Send>>;

impl tower_service::Service<Uri> for Connector {
    type Response = TokioIo<TcpStream>;
    type Error = std::io::Error;
    type Future = BoxFut<Self::Response>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let proxy = self.proxy.clone();
        Box::pin(async move {
            let bad =
                |m: &str| std::io::Error::new(std::io::ErrorKind::InvalidInput, m.to_string());
            let host = uri
                .host()
                .ok_or_else(|| bad("URI without host"))?
                .to_string();
            if !valid_host(&host) {
                return Err(bad("bad host"));
            }
            let port = uri.port_u16().unwrap_or(443);
            let stream = match proxy {
                None => TcpStream::connect((host.as_str(), port)).await?,
                Some(p) => {
                    let mut s = TcpStream::connect((p.host.as_str(), p.port)).await?;
                    match p.kind {
                        ProxyKind::Http => connect_tunnel(&mut s, &host, port).await?,
                        ProxyKind::Socks5 => socks5_async(&mut s, &host, port).await?,
                    }
                    s
                }
            };
            stream.set_nodelay(true)?;
            Ok(TokioIo::new(stream))
        })
    }
}

/// SOCKS5 greeting + CONNECT request for `host:port` (RFC 1928, no auth, ATYP 3 = domain name).
pub fn socks5_request(host: &str, port: u16) -> std::io::Result<Vec<u8>> {
    if host.is_empty() || host.len() > 255 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "SOCKS5: bad host length",
        ));
    }
    let mut r = vec![0x05, 0x01, 0x00, 0x03, host.len() as u8];
    r.extend_from_slice(host.as_bytes());
    r.extend_from_slice(&port.to_be_bytes());
    Ok(r)
}

/// Checks a SOCKS5 reply head `VER REP RSV ATYP`; returns how many address bytes follow (then 2 port bytes).
pub fn socks5_reply(head: [u8; 4], len_byte: Option<u8>) -> Result<usize, String> {
    if head[0] != 0x05 {
        return Err("SOCKS5: not a SOCKS5 proxy".into());
    }
    if head[1] != 0x00 {
        let why = match head[1] {
            0x01 => "general failure",
            0x02 => "not allowed by ruleset",
            0x03 => "network unreachable",
            0x04 => "host unreachable",
            0x05 => "connection refused",
            0x06 => "TTL expired",
            0x07 => "command not supported",
            0x08 => "address type not supported",
            _ => "error",
        };
        return Err(format!("SOCKS5 proxy: {why}"));
    }
    match head[3] {
        0x01 => Ok(4),
        0x04 => Ok(16),
        0x03 => Ok(len_byte.ok_or("SOCKS5: missing name length")? as usize),
        _ => Err("SOCKS5: bad address type in reply".into()),
    }
}

async fn socks5_async(s: &mut TcpStream, host: &str, port: u16) -> std::io::Result<()> {
    let to = |m: String| std::io::Error::other(m);
    s.write_all(&[0x05, 0x01, 0x00]).await?;
    let mut g = [0u8; 2];
    s.read_exact(&mut g).await?;
    if g != [0x05, 0x00] {
        return Err(to(
            "SOCKS5: proxy wants authentication or is not SOCKS5".into()
        ));
    }
    s.write_all(&socks5_request(host, port)?).await?;
    let mut head = [0u8; 4];
    s.read_exact(&mut head).await?;
    let len = if head[3] == 0x03 {
        let mut l = [0u8; 1];
        s.read_exact(&mut l).await?;
        Some(l[0])
    } else {
        None
    };
    let n = socks5_reply(head, len).map_err(to)?;
    let mut rest = vec![0u8; n + 2];
    s.read_exact(&mut rest).await.map(|_| ())
}

/// Blocking TCP connection to `host:port` through [`proxy_for`] (the gateway's mirror and other plain-HTTP
/// callers): direct, an HTTP CONNECT tunnel, or SOCKS5 with the name sent to the proxy (no local DNS lookup).
pub fn dial_blocking(
    host: &str,
    port: u16,
    timeout: Duration,
) -> std::io::Result<std::net::TcpStream> {
    use std::io::{Read, Write};
    use std::net::ToSocketAddrs;
    let proxy = proxy_for(host).map_err(|e| std::io::Error::other(e.to_string()))?;
    let (dh, dp) = match &proxy {
        None => (host, port),
        Some(p) => (p.host.as_str(), p.port),
    };
    let addr = (dh, dp)
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::other(format!("{dh}: no address")))?;
    let mut s = std::net::TcpStream::connect_timeout(&addr, timeout)?;
    let Some(p) = proxy else {
        return Ok(s);
    };
    s.set_read_timeout(Some(timeout))?;
    s.set_write_timeout(Some(timeout))?;
    match p.kind {
        ProxyKind::Http => {
            let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
            s.write_all(req.as_bytes())?;
            let mut head = Vec::new();
            let mut b = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                if head.len() >= MAX_PROXY_HEAD || s.read(&mut b)? == 0 {
                    return Err(std::io::Error::other("proxy reply too long or closed"));
                }
                head.push(b[0]);
            }
            check_connect_reply(&head).map_err(std::io::Error::other)?;
        }
        ProxyKind::Socks5 => {
            s.write_all(&[0x05, 0x01, 0x00])?;
            let mut g = [0u8; 2];
            s.read_exact(&mut g)?;
            if g != [0x05, 0x00] {
                return Err(std::io::Error::other(
                    "SOCKS5: proxy wants authentication or is not SOCKS5",
                ));
            }
            s.write_all(&socks5_request(host, port)?)?;
            let mut head = [0u8; 4];
            s.read_exact(&mut head)?;
            let len = if head[3] == 0x03 {
                let mut l = [0u8; 1];
                s.read_exact(&mut l)?;
                Some(l[0])
            } else {
                None
            };
            let n = socks5_reply(head, len).map_err(std::io::Error::other)?;
            let mut rest = vec![0u8; n + 2];
            s.read_exact(&mut rest)?;
        }
    }
    Ok(s)
}

/// Parses the proxy's reply head; `Ok` only for a 2xx status.
pub fn check_connect_reply(head: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(head).map_err(|_| "proxy reply is not text".to_string())?;
    let line = text.lines().next().unwrap_or("");
    let mut it = line.split_whitespace();
    let ver = it.next().unwrap_or("");
    let code = it.next().unwrap_or("");
    if !ver.starts_with("HTTP/1.") {
        return Err(format!("unexpected proxy reply {line:?}"));
    }
    match code.parse::<u16>() {
        Ok(c) if (200..300).contains(&c) => Ok(()),
        _ => Err(format!("proxy refused CONNECT: {line:?}")),
    }
}

async fn connect_tunnel(s: &mut TcpStream, host: &str, port: u16) -> std::io::Result<()> {
    let req = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
    s.write_all(req.as_bytes()).await?;
    // Byte by byte: nothing after the head may be consumed (TLS starts right after it).
    let mut head = Vec::with_capacity(256);
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if head.len() >= MAX_PROXY_HEAD {
            return Err(std::io::Error::other("proxy reply head too long"));
        }
        if s.read(&mut b).await? == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "proxy closed the connection",
            ));
        }
        head.push(b[0]);
    }
    check_connect_reply(&head).map_err(std::io::Error::other)
}

/// Extra trust roots: `SSL_CERT_FILE` (if set and readable) and `ca_file` (must be readable).
pub fn extra_roots(ca_file: Option<&Path>) -> Result<Vec<Certificate>, Error> {
    let mut out = vec![];
    if let Some(p) = std::env::var_os("SSL_CERT_FILE") {
        if let Ok(pem) = std::fs::read(&p) {
            out.push(Certificate::from_pem(pem));
        }
    }
    if let Some(p) = ca_file {
        let pem =
            std::fs::read(p).map_err(|e| Error::Transport(format!("{}: {e}", p.display())))?;
        out.push(Certificate::from_pem(pem));
    }
    Ok(out)
}

/// Opens the gRPC channel to `url`. `https://` always (TLS, proxy from the environment); plain `http://` only
/// when `net` allows it for that host (regtest on loopback), then without proxy.
pub async fn connect(url: &str, ca_file: Option<&Path>, net: &ZNet) -> Result<Channel, Error> {
    let uri: Uri = url
        .parse()
        .map_err(|e| Error::Transport(format!("bad URL {url:?}: {e}")))?;
    let host = uri
        .host()
        .ok_or_else(|| Error::Transport("URL without host".into()))?
        .to_string();
    let mut ep =
        Endpoint::from_shared(url.to_string()).map_err(|e| Error::Transport(e.to_string()))?;
    let connector = match uri.scheme_str() {
        Some("https") => {
            let tls = ClientTlsConfig::new().domain_name(host.clone()).with_webpki_roots().ca_certificates(extra_roots(ca_file)?);
            ep = ep.tls_config(tls).map_err(|e| Error::Transport(format!("TLS config: {e}")))?;
            Connector { proxy: proxy_for(&host)? }
        }
        Some("http") if net.allows_plain_http(&host) => Connector { proxy: None },
        // an onion service is end-to-end encrypted and authenticated by its name: plain http is fine through Tor
        Some("http") if host.ends_with(".onion") => match proxy_for(&host)? {
            Some(p) if p.kind == ProxyKind::Socks5 => Connector { proxy: Some(p) },
            _ => {
                return Err(Error::Transport(format!(
                    "{host} is an onion service: start with --tor or --proxy socks5h://HOST:PORT"
                )))
            }
        },
        _ => {
            return Err(Error::Transport(format!(
                "lightwalletd URL must be https:// (TLS is mandatory on {}; plain http:// only for regtest on 127.0.0.1)",
                net.name()
            )))
        }
    };
    let ep = ep
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .http2_keep_alive_interval(Duration::from_secs(30))
        .keep_alive_timeout(Duration::from_secs(20));
    ep.connect_with_connector(connector)
        .await
        .map_err(|e| Error::Transport(format!("connect {url}: {}", err_chain(&e))))
}

/// `e: cause: cause…` (tonic hides the root cause behind "transport error").
pub fn err_chain(e: &dyn std::error::Error) -> String {
    let mut s = e.to_string();
    let mut cur = e.source();
    while let Some(c) = cur {
        s.push_str(": ");
        s.push_str(&c.to_string());
        cur = c.source();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_url_parsing() {
        assert_eq!(
            parse_proxy("http://127.0.0.1:41213").unwrap(),
            Proxy {
                kind: ProxyKind::Http,
                host: "127.0.0.1".into(),
                port: 41213
            }
        );
        assert_eq!(parse_proxy("http://proxy.local:8080/").unwrap().port, 8080);
        assert!(
            parse_proxy("https://p:1").is_err(),
            "TLS-to-proxy not supported, refuse instead of guessing"
        );
        assert!(parse_proxy("http://user:pw@p:1").is_err());
        assert!(parse_proxy("http://p").is_err());
        assert!(parse_proxy("http://p q:1").is_err());
        let t = parse_proxy("socks5h://127.0.0.1:9050").unwrap();
        assert_eq!((t.kind, t.port), (ProxyKind::Socks5, 9050));
        assert_eq!(
            parse_proxy("socks5://tor:9150").unwrap().kind,
            ProxyKind::Socks5
        );
        assert!(parse_proxy("socks4://p:1").is_err());
        assert!(parse_proxy("socks5h://u:p@p:1").is_err());
    }

    #[test]
    fn socks5_wire() {
        assert_eq!(
            socks5_request("ab.onion", 443).unwrap(),
            [&[5, 1, 0, 3, 8][..], b"ab.onion", &[1, 187]].concat()
        );
        assert!(socks5_request(&"x".repeat(256), 1).is_err());
        assert_eq!(socks5_reply([5, 0, 0, 1], None), Ok(4));
        assert_eq!(socks5_reply([5, 0, 0, 3], Some(9)), Ok(9));
        assert!(socks5_reply([5, 4, 0, 1], None)
            .unwrap_err()
            .contains("host unreachable"));
        assert!(socks5_reply([4, 0, 0, 1], None).is_err());
        assert!(is_loopback("127.0.0.1") && is_loopback("localhost") && is_loopback("[::1]"));
        assert!(!is_loopback("testnet.zec.rocks"));
    }

    /// A tiny SOCKS5 server on loopback: the connector must send the name (not an address) and get a stream.
    #[test]
    fn socks5_connector_through_proxy() {
        use std::io::{Read, Write};
        use tower_service::Service;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let srv = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            let mut g = [0u8; 3];
            c.read_exact(&mut g).unwrap();
            assert_eq!(g, [5, 1, 0]);
            c.write_all(&[5, 0]).unwrap();
            let mut h = [0u8; 5];
            c.read_exact(&mut h).unwrap();
            assert_eq!(&h[..4], &[5, 1, 0, 3]);
            let mut name = vec![0u8; h[4] as usize + 2];
            c.read_exact(&mut name).unwrap();
            assert_eq!(&name[..name.len() - 2], b"lwd.example.onion");
            assert_eq!(&name[name.len() - 2..], &9067u16.to_be_bytes());
            c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
            c.write_all(b"hello").unwrap();
        });
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut conn = Connector {
            proxy: Some(Proxy {
                kind: ProxyKind::Socks5,
                host: "127.0.0.1".into(),
                port,
            }),
        };
        let uri: Uri = "http://lwd.example.onion:9067".parse().unwrap();
        let io = rt.block_on(conn.call(uri)).unwrap();
        let mut s = io.into_inner();
        let mut b = [0u8; 5];
        rt.block_on(s.read_exact(&mut b)).unwrap();
        assert_eq!(&b, b"hello");
        srv.join().unwrap();
    }

    #[test]
    fn no_proxy_rules() {
        let l = "localhost,127.0.0.1,.svc.cluster.local,index.crates.io";
        assert!(no_proxy_matches(l, "localhost"));
        assert!(no_proxy_matches(l, "a.svc.cluster.local"));
        assert!(no_proxy_matches(l, "INDEX.crates.io"));
        assert!(!no_proxy_matches(l, "testnet.zec.rocks"));
        assert!(!no_proxy_matches(l, "evil-localhost"));
        assert!(no_proxy_matches("*", "anything"));
    }

    #[test]
    fn connect_reply() {
        assert!(check_connect_reply(b"HTTP/1.1 200 Connection established\r\n\r\n").is_ok());
        assert!(check_connect_reply(b"HTTP/1.0 200 OK\r\n\r\n").is_ok());
        assert!(check_connect_reply(b"HTTP/1.1 403 Forbidden\r\n\r\n").is_err());
        assert!(
            check_connect_reply(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n").is_err()
        );
        assert!(check_connect_reply(b"SSH-2.0-x\r\n\r\n").is_err());
    }

    #[test]
    fn plain_http_refused() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let e = rt
            .block_on(connect("http://testnet.zec.rocks:443", None, &ZNet::Test))
            .unwrap_err();
        assert!(matches!(e, Error::Transport(m) if m.contains("https")));
        // not even loopback on the testnet
        assert!(rt
            .block_on(connect("http://127.0.0.1:9067", None, &ZNet::Test))
            .is_err());
        // regtest: plain http only to loopback
        let r = ZNet::Regtest(crate::network::regtest_default());
        let e = rt
            .block_on(connect("http://10.1.2.3:9067", None, &r))
            .unwrap_err();
        assert!(matches!(e, Error::Transport(m) if m.contains("regtest")));
    }
}
