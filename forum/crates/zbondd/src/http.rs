//! Minimal HTTP/1.1 for a loopback daemon (FE-1 §2 p. 5): one request per connection, strict limits,
//! no chunked bodies, no keep-alive. Anything unusual is rejected rather than interpreted.

use std::io::{Read, Write};
use std::time::Duration;

pub const MAX_HEAD: usize = 16 * 1024;
pub const MAX_BODY: usize = 64 * 1024;
pub const READ_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    /// Header names lower-cased; duplicates kept (a duplicated security header is rejected by the guard).
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// The single value of a header; `Err(DuplicateHeader)` if it appears more than once.
    pub fn header(&self, name: &str) -> Result<Option<&str>, DuplicateHeader> {
        let mut it = self.headers.iter().filter(|(k, _)| k == name);
        let first = it.next().map(|(_, v)| v.as_str());
        if it.next().is_some() {
            return Err(DuplicateHeader);
        }
        Ok(first)
    }

    pub fn query_param(&self, name: &str) -> Option<String> {
        self.query.split('&').find_map(|kv| {
            let (k, v) = kv.split_once('=')?;
            (k == name).then(|| v.to_string())
        })
    }
}

/// A security-relevant header appeared more than once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplicateHeader;

#[derive(Debug)]
pub enum ParseError {
    BadRequest,
    TooLarge,
    Timeout,
}

impl ParseError {
    pub fn status(&self) -> u16 {
        match self {
            ParseError::BadRequest => 400,
            ParseError::TooLarge => 413,
            ParseError::Timeout => 408,
        }
    }
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Reads one request. `r` should have a read timeout set (see [`READ_TIMEOUT`]).
pub fn read_request(r: &mut impl Read) -> Result<Request, ParseError> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        if let Some(p) = find_head_end(&buf) {
            break p;
        }
        if buf.len() > MAX_HEAD {
            return Err(ParseError::TooLarge);
        }
        let n = r.read(&mut chunk).map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => ParseError::Timeout,
            _ => ParseError::BadRequest,
        })?;
        if n == 0 {
            return Err(ParseError::BadRequest);
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    if head_end > MAX_HEAD {
        return Err(ParseError::TooLarge);
    }
    let head = std::str::from_utf8(&buf[..head_end]).map_err(|_| ParseError::BadRequest)?;
    let mut lines = head.split("\r\n");
    let start = lines.next().ok_or(ParseError::BadRequest)?;
    let mut parts = start.split(' ');
    let (method, target, version) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(t), Some(v), None) => (m, t, v),
        _ => return Err(ParseError::BadRequest),
    };
    if version != "HTTP/1.1" && version != "HTTP/1.0" {
        return Err(ParseError::BadRequest);
    }
    if !matches!(method, "GET" | "POST") || !target.starts_with('/') {
        return Err(ParseError::BadRequest);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut headers = vec![];
    for l in lines {
        let (k, v) = l.split_once(':').ok_or(ParseError::BadRequest)?;
        if k.is_empty() || k.bytes().any(|b| !(b.is_ascii_alphanumeric() || b == b'-')) {
            return Err(ParseError::BadRequest);
        }
        headers.push((k.to_ascii_lowercase(), v.trim().to_string()));
    }
    let mut req = Request {
        method: method.into(),
        path: path.into(),
        query: query.into(),
        headers,
        body: vec![],
    };
    if req
        .header("transfer-encoding")
        .map_err(|_| ParseError::BadRequest)?
        .is_some()
    {
        return Err(ParseError::BadRequest);
    }
    let len = match req
        .header("content-length")
        .map_err(|_| ParseError::BadRequest)?
    {
        Some(v) => v.parse::<usize>().map_err(|_| ParseError::BadRequest)?,
        None => 0,
    };
    if len > MAX_BODY {
        return Err(ParseError::TooLarge);
    }
    let mut body = buf[head_end + 4..].to_vec();
    if body.len() > len {
        return Err(ParseError::BadRequest); // pipelined data: one request per connection
    }
    while body.len() < len {
        let n = r.read(&mut chunk).map_err(|e| match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => ParseError::Timeout,
            _ => ParseError::BadRequest,
        })?;
        if n == 0 {
            return Err(ParseError::BadRequest);
        }
        body.extend_from_slice(&chunk[..n]);
        if body.len() > len {
            return Err(ParseError::BadRequest);
        }
    }
    req.body = body;
    Ok(req)
}

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    pub fn json(status: u16, v: &serde_json::Value) -> Response {
        Response {
            status,
            content_type: "application/json; charset=utf-8",
            body: serde_json::to_vec(v).unwrap(),
        }
    }
    pub fn error(status: u16, msg: &str) -> Response {
        Response::json(status, &serde_json::json!({ "error": msg }))
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        421 => "Misdirected Request",
        423 => "Locked",
        429 => "Too Many Requests",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Error",
    }
}

/// FE-1 §4 p. 3: security headers on every response.
pub const CSP: &str =
    "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; connect-src 'self'; \
base-uri 'none'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'";

pub const SECURITY_HEADERS: &[(&str, &str)] = &[
    ("Content-Security-Policy", CSP),
    ("X-Frame-Options", "DENY"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Cross-Origin-Opener-Policy", "same-origin"),
    ("Cross-Origin-Resource-Policy", "same-origin"),
    ("Cache-Control", "no-store"),
    (
        "Permissions-Policy",
        "camera=(), microphone=(), geolocation=(), usb=(), payment=()",
    ),
];

pub fn serialize(resp: &Response) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {} {}\r\n", resp.status, reason(resp.status)).into_bytes();
    for (k, v) in SECURITY_HEADERS {
        out.extend_from_slice(format!("{k}: {v}\r\n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "Content-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            resp.content_type,
            resp.body.len()
        )
        .as_bytes(),
    );
    out.extend_from_slice(&resp.body);
    out
}

pub fn write_response(w: &mut impl Write, resp: &Response) -> std::io::Result<()> {
    w.write_all(&serialize(resp))?;
    w.flush()
}
