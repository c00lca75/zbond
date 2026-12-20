//! The USD price of 1 ZEC for the USD → ZEC price helper, polled on a fixed timer: the same code serves the gateway
//! (`zbond-webgate` `/rate.json`) and the desktop app (`zbondd` `/api/rate`).
//!
//! Privacy: the poll runs every [`EVERY`] whether or not anyone is pricing a deal, so the price service learns nothing
//! about deals or when they are made. It goes through `--proxy` / `--tor` when set ([`crate::net::dial_blocking`]).
//! The source is CoinGecko by default, or another gateway's `/rate.json` (`--price-url https://zbond.cc/rate.json`),
//! so a desktop app can ask the gateway it already uses instead of a third party.
//!
//! The rate is a typing aid only: signed terms hold the ZEC amount, never USD.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

pub const DEFAULT_URL: &str =
    "https://api.coingecko.com/api/v3/simple/price?ids=zcash&vs_currencies=usd";
/// How often the feed asks.
pub const EVERY: Duration = Duration::from_secs(300);
/// An older rate is not served: the page then asks the person to type it.
pub const MAX_AGE: u64 = 1800;
const MAX_ANSWER: u64 = 16 << 10;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The rate out of a JSON body: CoinGecko's `{"zcash":{"usd":…}}` or a gateway's `{"usd":…}`, if it is a sane number.
pub fn parse(body: &[u8]) -> Option<f64> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let usd = v
        .get("zcash")
        .and_then(|z| z.get("usd"))
        .or_else(|| v.get("usd"))?
        .as_f64()?;
    (usd.is_finite() && (0.01..=9_999_999.0).contains(&usd)).then_some(usd)
}

/// A source URL split into (tls, host, port, target); only `https://` and `http://` (a private link or loopback).
pub fn parse_url(u: &str) -> Result<(bool, String, u16, String), String> {
    let (tls, rest) = if let Some(r) = u.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = u.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("{u}: not an http(s) URL"));
    };
    let (auth, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    // `[v6]:port`, `[v6]`, `host:port` or `host`
    let (host, port) = match auth.rfind(':') {
        Some(i)
            if auth[..i].ends_with(']') || !auth[..i].contains(':') && !auth.starts_with('[') =>
        {
            let p = auth[i + 1..]
                .parse()
                .map_err(|_| format!("{u}: bad port"))?;
            (auth[..i].to_string(), p)
        }
        _ => (auth.to_string(), if tls { 443 } else { 80 }),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-[]:".contains(&c))
    {
        return Err(format!("{u}: bad host"));
    }
    let path = if path.is_empty() { "/" } else { path };
    if !path.bytes().all(|c| c.is_ascii_graphic()) {
        return Err(format!("{u}: bad path"));
    }
    Ok((tls, host, port, path.to_string()))
}

/// The last good rate, when it was fetched (unix seconds), and the source's name.
pub struct Feed {
    cur: Mutex<Option<(f64, u64)>>,
    url: String,
    pub source: String,
}

impl Feed {
    pub fn new(url: &str) -> Result<Feed, String> {
        let (_, host, _, _) = parse_url(url)?;
        let source = if url == DEFAULT_URL {
            "CoinGecko".to_string()
        } else {
            host
        };
        Ok(Feed {
            cur: Mutex::new(None),
            url: url.to_string(),
            source,
        })
    }

    pub fn set(&self, usd: f64, at: u64) {
        *self.cur.lock().unwrap_or_else(|e| e.into_inner()) = Some((usd, at));
    }

    /// `{"usd", "at", "source"}` while the rate is fresh at time `t`, else an error to show.
    pub fn view_at(&self, t: u64) -> Result<Value, String> {
        match *self.cur.lock().unwrap_or_else(|e| e.into_inner()) {
            Some((usd, at)) if t.saturating_sub(at) <= MAX_AGE => {
                Ok(json!({ "usd": usd, "at": at, "source": self.source }))
            }
            _ => Err("no fresh ZEC rate yet; type the rate yourself".into()),
        }
    }

    pub fn view(&self) -> Result<Value, String> {
        self.view_at(now())
    }

    /// Polls the source every [`EVERY`] in a thread of its own; a failed poll keeps the last good rate.
    pub fn run(self: Arc<Self>, who: &'static str) {
        std::thread::spawn(move || loop {
            match fetch(&self.url) {
                Ok(usd) => self.set(usd, now()),
                Err(e) => eprintln!("{who}: price feed: {e}"),
            }
            std::thread::sleep(EVERY);
        });
    }
}

/// One GET of the rate (HTTP/1.0, so the answer is never chunked) through the configured proxy, if any.
pub fn fetch(url: &str) -> Result<f64, String> {
    match request(url, "GET", None)? {
        (200, body) => parse(&body).ok_or_else(|| "not a ZEC rate".into()),
        (st, _) => Err(format!("HTTP {st}")),
    }
}

/// One small HTTP/1.0 request (a JSON body for POST) through the configured proxy, if any; returns (status, body).
/// Also used by the desktop app to reach a gateway's faucet. Answers are capped at 16 KiB.
pub fn request(
    url: &str,
    method: &str,
    json_body: Option<&[u8]>,
) -> Result<(u16, Vec<u8>), String> {
    request_capped(url, method, json_body, MAX_ANSWER)
}

/// [`request`] with its own answer cap (a gateway forwarding forum-chain blocks needs megabytes).
pub fn request_capped(
    url: &str,
    method: &str,
    json_body: Option<&[u8]>,
    cap: u64,
) -> Result<(u16, Vec<u8>), String> {
    let (tls, host, port, target) = parse_url(url)?;
    let bare = host.trim_matches(['[', ']']).to_string();
    let tcp = crate::net::dial_blocking(&bare, port, Duration::from_secs(30))
        .map_err(|e| e.to_string())?;
    tcp.set_read_timeout(Some(Duration::from_secs(20)))
        .map_err(|e| e.to_string())?;
    // a generic client name: nothing about this machine or its user
    let mut req = format!(
        "{method} {target} HTTP/1.0\r\nHost: {host}\r\nUser-Agent: zbond\r\nAccept: application/json\r\n"
    );
    if let Some(b) = json_body {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            b.len()
        ));
    }
    req.push_str("\r\n");
    let mut req = req.into_bytes();
    req.extend_from_slice(json_body.unwrap_or_default());
    let buf = if tls {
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
        let name = rustls::pki_types::ServerName::try_from(bare).map_err(|e| e.to_string())?;
        let conn = rustls::ClientConnection::new(Arc::new(cfg), name).map_err(|e| e.to_string())?;
        exchange(rustls::StreamOwned::new(conn, tcp), &req, cap)?
    } else {
        exchange(tcp, &req, cap)?
    };
    let sep = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("malformed answer")?;
    let head = String::from_utf8_lossy(&buf[..sep]);
    let st = head
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("malformed answer")?;
    Ok((st, buf[sep + 4..].to_vec()))
}

fn exchange<S: Read + Write>(mut s: S, req: &[u8], cap: u64) -> Result<Vec<u8>, String> {
    s.write_all(req).map_err(|e| e.to_string())?;
    let mut buf = vec![];
    match s.take(cap).read_to_end(&mut buf) {
        Ok(_) => Ok(buf),
        // a server that closes TLS without close_notify still gave a whole HTTP/1.0 answer
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof && !buf.is_empty() => Ok(buf),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_a_sane_rate() {
        assert_eq!(parse(br#"{"zcash":{"usd":665.68}}"#), Some(665.68));
        assert_eq!(
            parse(br#"{"usd":661.35,"at":1,"source":"CoinGecko"}"#),
            Some(661.35)
        );
        for b in [
            &br#"{}"#[..],
            br#"{"zcash":{"usd":"665"}}"#,
            br#"{"zcash":{"usd":0}}"#,
            br#"{"usd":1e12}"#,
            br#"{"zcash":{"usd":-3}}"#,
            br#"{"error":"no fresh ZEC rate"}"#,
            b"not json",
        ] {
            assert_eq!(parse(b), None, "{}", String::from_utf8_lossy(b));
        }
    }

    #[test]
    fn urls() {
        assert_eq!(
            parse_url(DEFAULT_URL).unwrap(),
            (
                true,
                "api.coingecko.com".into(),
                443,
                "/api/v3/simple/price?ids=zcash&vs_currencies=usd".into()
            )
        );
        assert_eq!(
            parse_url("https://zbond.cc/rate.json").unwrap(),
            (true, "zbond.cc".into(), 443, "/rate.json".into())
        );
        assert_eq!(
            parse_url("http://127.0.0.1:8790/rate.json").unwrap(),
            (false, "127.0.0.1".into(), 8790, "/rate.json".into())
        );
        for u in [
            "ftp://x/y",
            "https://",
            "https://a b/",
            "http://h:notaport/x",
            "https://h/\u{7f}",
        ] {
            assert!(parse_url(u).is_err(), "{u}");
        }
    }

    #[test]
    fn serves_a_fresh_rate_and_refuses_a_stale_one() {
        let f = Feed::new(DEFAULT_URL).unwrap();
        assert!(f.view_at(1000).is_err(), "nothing fetched yet");
        f.set(665.68, 1000);
        let v = f.view_at(1000 + MAX_AGE).unwrap();
        assert_eq!(
            (v["usd"].as_f64(), v["at"].as_u64(), v["source"].as_str()),
            (Some(665.68), Some(1000), Some("CoinGecko"))
        );
        assert!(f.view_at(1001 + MAX_AGE).is_err(), "too old");
        assert_eq!(
            Feed::new("https://zbond.cc/rate.json").unwrap().source,
            "zbond.cc"
        );
    }
}
