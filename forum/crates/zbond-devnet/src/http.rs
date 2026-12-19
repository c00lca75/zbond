//! Minimal HTTP/1.1 JSON server and client on std sockets (localhost only, `Connection: close`).
//! The server also serves the embedded read-only dashboard ([`crate::ui`]) at `GET /`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use serde_json::{json, Value as J};

pub const MAX_BODY: usize = 4 << 20;
/// Request line + all headers (А-15.2: a single unbounded line would exhaust memory).
pub const MAX_HEAD: u64 = 16 << 10;

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub body: J,
}

impl Request {
    pub fn q(&self, k: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
}

fn read_request(stream: &mut TcpStream, expect_host: &str) -> Result<Request, (u16, String)> {
    let mut r = BufReader::new(stream);
    let mut head_left = MAX_HEAD;
    let mut read_line =
        |r: &mut BufReader<&mut TcpStream>, out: &mut String| -> Result<(), (u16, String)> {
            let n = r
                .by_ref()
                .take(head_left)
                .read_line(out)
                .map_err(|e| (400, e.to_string()))?;
            head_left -= n as u64;
            if !out.ends_with('\n') {
                return Err((431, "request head too large or truncated".into()));
            }
            Ok(())
        };
    let mut line = String::new();
    read_line(&mut r, &mut line)?;
    let mut parts = line.split_whitespace();
    let method = parts
        .next()
        .ok_or((400, "no method".to_string()))?
        .to_string();
    let target = parts
        .next()
        .ok_or((400, "no target".to_string()))?
        .to_string();
    let mut len = 0usize;
    let mut host = None;
    let mut origin = None;
    let mut ctype = None;
    loop {
        let mut h = String::new();
        read_line(&mut r, &mut h)?;
        let h = h.trim_end();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim());
            if k == "content-length" {
                len = v
                    .parse()
                    .map_err(|_| (400, "bad content-length".to_string()))?;
            } else if k == "host" {
                if host.replace(v.to_string()).is_some() {
                    return Err((400, "duplicate Host".into()));
                }
            } else if k == "origin" {
                origin = Some(v.to_string());
            } else if k == "content-type" {
                ctype = Some(v.to_ascii_lowercase());
            }
        }
    }
    // DNS-rebinding defence: only the exact loopback authority is accepted.
    if host.as_deref() != Some(expect_host) {
        return Err((421, format!("Host header must be {expect_host}")));
    }
    // CSRF defence (А-15.1): a web page can reach 127.0.0.1 with the right Host. Browsers always send
    // `Origin` on cross-site POST and cannot send `application/json` without a CORS preflight, which
    // this server never answers. The CLI sends JSON and no Origin.
    if method == "POST"
        && (origin.is_some()
            || ctype
                .as_deref()
                .map(|c| c.split(';').next().unwrap_or("").trim())
                != Some("application/json"))
    {
        return Err((
            403,
            "POST requires Content-Type: application/json and no Origin".into(),
        ));
    }
    if len > MAX_BODY {
        return Err((413, "body too large".into()));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|e| (400, e.to_string()))?;
    let body = if buf.is_empty() {
        J::Null
    } else {
        serde_json::from_slice(&buf).map_err(|e| (400, format!("json: {e}")))?
    };
    let (path, qs) = target.split_once('?').unwrap_or((&target, ""));
    let query = qs
        .split('&')
        .filter(|s| !s.is_empty())
        .map(|kv| {
            let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
            (k.to_string(), v.to_string())
        })
        .collect();
    Ok(Request {
        method,
        path: path.to_string(),
        query,
        body,
    })
}

fn reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Payload Too Large",
        421 => "Misdirected Request",
        431 => "Request Header Fields Too Large",
        _ => "Error",
    }
}

fn write_raw(stream: &mut TcpStream, code: u16, ctype: &str, extra: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {code} {}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\n{extra}Connection: close\r\n\r\n{body}",
        reason(code),
        body.len()
    );
    let _ = stream.flush();
}

fn write_response(stream: &mut TcpStream, code: u16, body: &J) {
    write_raw(stream, code, "application/json", "", &body.to_string());
}

/// Dashboard asset (see [`crate::ui`]) with CSP and no-store.
fn write_asset(stream: &mut TcpStream, ctype: &str, body: &str) {
    let extra = format!("Content-Security-Policy: {}\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\n", crate::ui::CSP);
    write_raw(stream, 200, ctype, &extra, body);
}

/// Serves forever on `listener` (must be bound to 127.0.0.1). One thread per connection.
pub fn serve<F>(listener: TcpListener, handler: F)
where
    F: Fn(&Request) -> (u16, J) + Send + Sync + 'static,
{
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let expect = format!("127.0.0.1:{port}");
    let handler = std::sync::Arc::new(handler);
    for s in listener.incoming() {
        let Ok(mut s) = s else { continue };
        let h = handler.clone();
        let expect = expect.clone();
        std::thread::spawn(move || {
            let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
            match read_request(&mut s, &expect) {
                Ok(req) => {
                    if req.method == "GET" {
                        if let Some((ctype, body)) = crate::ui::asset(&req.path) {
                            write_asset(&mut s, ctype, body);
                            return;
                        }
                    }
                    let (code, body) = h(&req);
                    write_response(&mut s, code, &body);
                }
                Err((code, e)) => write_response(&mut s, code, &json!({"error": e})),
            }
        });
    }
}

/// `http://127.0.0.1:PORT` → `127.0.0.1:PORT`.
pub fn authority(url: &str) -> Result<String, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or("only http://127.0.0.1:PORT URLs are supported")?;
    Ok(rest.trim_end_matches('/').to_string())
}

/// JSON request; non-2xx → `Err` with the server's `error` text.
pub fn call(url: &str, method: &str, path: &str, body: Option<&J>) -> Result<J, String> {
    let auth = authority(url)?;
    let mut s = TcpStream::connect(&auth).map_err(|e| format!("connect {auth}: {e}"))?;
    s.set_read_timeout(Some(Duration::from_secs(60))).ok();
    let text = body.map(|b| b.to_string()).unwrap_or_default();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
    .map_err(|e| e.to_string())?;
    let mut resp = Vec::new();
    s.read_to_end(&mut resp).map_err(|e| e.to_string())?;
    let sep = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("bad HTTP response")?;
    let head = String::from_utf8_lossy(&resp[..sep]).to_string();
    let code: u16 = head
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("bad status line")?;
    let body: J = serde_json::from_slice(&resp[sep + 4..]).map_err(|e| format!("json: {e}"))?;
    if !(200..300).contains(&code) {
        return Err(format!(
            "HTTP {code}: {}",
            body["error"].as_str().unwrap_or("")
        ));
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start() -> u16 {
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || serve(l, |_req| (404, json!({"error": "no route"}))));
        port
    }

    fn raw(port: u16, req: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn dashboard_served_with_csp() {
        let port = start();
        let r = raw(
            port,
            &format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"),
        );
        assert!(r.starts_with("HTTP/1.1 200 OK\r\n"), "{r}");
        assert!(r.contains(&format!("Content-Security-Policy: {}\r\n", crate::ui::CSP)));
        assert!(r.contains("require-trusted-types-for 'script'"));
        assert!(r.contains("Content-Type: text/html; charset=utf-8\r\n"));
        assert!(r.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(r.contains("Referrer-Policy: no-referrer\r\n"));
        assert!(r.contains("Cache-Control: no-store\r\n"));
        assert!(r.contains("<script src=\"/ui/app.js\""));
        for (p, ct) in [
            ("/ui/app.js", "text/javascript"),
            ("/ui/style.css", "text/css"),
        ] {
            let r = raw(
                port,
                &format!("GET {p} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
            );
            assert!(
                r.starts_with("HTTP/1.1 200 OK\r\n") && r.contains(&format!("Content-Type: {ct}")),
                "{r}"
            );
        }
        // JSON routes still go to the handler (and get nosniff); POST / is not an asset.
        let r = raw(
            port,
            &format!("GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"),
        );
        assert!(
            r.starts_with("HTTP/1.1 404")
                && r.contains("X-Content-Type-Options: nosniff")
                && !r.contains("Content-Security")
        );
    }

    #[test]
    fn dashboard_wrong_host_is_421() {
        let port = start();
        for host in ["evil.example", "localhost:{port}", "127.0.0.1"] {
            let r = raw(
                port,
                &format!(
                    "GET / HTTP/1.1\r\nHost: {}\r\n\r\n",
                    host.replace("{port}", &port.to_string())
                ),
            );
            assert!(r.starts_with("HTTP/1.1 421 "), "{host}: {r}");
            assert!(!r.contains("<html"));
        }
    }
}
