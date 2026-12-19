//! Read-only proxy to a local ZBOND node (FE-1 §8b): `GET /api/chain?path=…` → `GET <path>?… ` on `127.0.0.1:<port>`.
//!
//! The browser never talks to the node: it only sees zbondd's origin (CSP `connect-src 'self'` unchanged), and zbondd
//! forwards a fixed allowlist of read-only GET routes with validated parameters. Nothing from the browser request is
//! forwarded (no headers, no token, no cookies); the node's answer must be a JSON 200 within a size cap and a deadline,
//! is re-serialized by zbondd, and every string in it passes the hidden-character reveal (§6). The node is untrusted: it
//! can lie, and the UI labels the data "unverified; verify with zbond-verify".

#[cfg(not(target_os = "wasi"))]
use std::io::{Read, Write};
#[cfg(not(target_os = "wasi"))]
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;
#[cfg(not(target_os = "wasi"))]
use std::time::Instant;

use serde_json::{Map, Value};

use crate::safe_text;

/// Most bytes accepted from the node (head + body).
pub const MAX_RESPONSE: usize = 4 << 20;
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
/// Whole exchange deadline (connect, write, read); also bounds a node that drips bytes slowly.
pub const DEADLINE: Duration = Duration::from_secs(5);
/// The same through a local gateway that forwards to a public site, maybe over Tor.
pub const GATEWAY_DEADLINE: Duration = Duration::from_secs(45);

/// Node routes the proxy forwards, with the only query keys each accepts and which of them are required.
pub const ROUTES: &[(&str, &[&str], &[&str])] = &[
    ("/status", &[], &[]),
    ("/block", &["h"], &["h"]),
    ("/block-list", &["before", "limit"], &[]),
    ("/find-block", &["prefix"], &["prefix"]),
    // sealed-escrow arbiter catalog (STF §15.11–15.12); `setup` = a deal's setup hash
    ("/escrow/arbiters", &["setup"], &[]),
];

/// The configured node: loopback port and the exchange deadline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeCfg {
    pub port: u16,
    pub deadline: Duration,
    /// `""` (a node on this machine) or `"/node"` (a gateway on this machine that forwards to a public site's node:
    /// `zbond-webgate --node-upstream`, the desktop app on the forum chain of zbond.cc). Still loopback only.
    pub prefix: &'static str,
}

impl NodeCfg {
    pub fn new(port: u16) -> NodeCfg {
        NodeCfg {
            port,
            deadline: DEADLINE,
            prefix: "",
        }
    }
    /// A local gateway's `/node` that forwards to a public site (more time: it may go through Tor).
    pub fn via_gateway(port: u16) -> NodeCfg {
        NodeCfg {
            port,
            deadline: GATEWAY_DEADLINE,
            prefix: "/node",
        }
    }
    /// `127.0.0.1:<port>`: shown in the UI next to every page of node data. Web build: the node's base URL.
    pub fn authority(&self) -> String {
        #[cfg(target_os = "wasi")]
        if let Some(b) = WEB_BASE.get() {
            return b.clone();
        }
        format!("127.0.0.1:{}", self.port)
    }
}

/// The node's base URL for a command line: exactly one scheme. A native node authority is `127.0.0.1:PORT`;
/// the web build's base already carries `http(s)://` (so prefixing it again would produce `http://https://…`).
pub fn base_url(authority: &str) -> String {
    let a = authority.trim().trim_end_matches('/');
    if a.contains("://") {
        a.to_string()
    } else {
        format!("http://{a}")
    }
}

/// `--node` value: only `http://127.0.0.1:PORT` or `http://localhost:PORT` (optional trailing `/`), or the same with the
/// path `/node` (a local gateway's forward to a public site's node, `zbond-webgate --node-upstream`). No other host,
/// scheme, path, user info or IPv6: the proxy never leaves this machine and never resolves names.
pub fn parse_node_url(s: &str) -> Result<u16, String> {
    parse_node(s).map(|c| c.port)
}

/// [`parse_node_url`] with the kind of node: on this machine, or a local gateway's `/node`.
pub fn parse_node(s: &str) -> Result<NodeCfg, String> {
    let bad = || {
        format!("--node must be http://127.0.0.1:PORT or http://127.0.0.1:PORT/node (a local zbond-webgate --node-upstream), got {s:?}")
    };
    let rest = s.strip_prefix("http://").ok_or_else(bad)?;
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (rest, gateway) = match rest.strip_suffix("/node") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let (host, port) = rest.split_once(':').ok_or_else(bad)?;
    if host != "127.0.0.1" && host != "localhost" {
        return Err(bad());
    }
    if port.is_empty() || port.len() > 5 || !port.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    match port.parse::<u16>() {
        Ok(p) if p > 0 && gateway => Ok(NodeCfg::via_gateway(p)),
        Ok(p) if p > 0 => Ok(NodeCfg::new(p)),
        _ => Err(bad()),
    }
}

/// Validates the `/api/chain` query and builds the node request target (`/block?h=5`).
/// Rules: keys only `path` + the route's own keys, no duplicates, no empty pieces; `h`, `before` — 1..=19 digits,
/// `limit` — 1..=100, `prefix` — 6..=64 lowercase hex.
pub fn build_target(query: &str) -> Result<String, String> {
    let mut path: Option<String> = None;
    let mut params: Vec<(&str, &str)> = vec![];
    if query.len() > 512 {
        return Err("query too long".into());
    }
    for piece in query.split('&') {
        let (k, v) = piece.split_once('=').ok_or("malformed query")?;
        if k == "path" {
            if path.is_some() {
                return Err("duplicate path".into());
            }
            path = Some(v.replace("%2F", "/").replace("%2f", "/"));
            continue;
        }
        if !matches!(k, "h" | "before" | "limit" | "prefix" | "setup") {
            return Err(format!("unknown query key {:?}", safe_text(k).0));
        }
        if params.iter().any(|(x, _)| *x == k) {
            return Err(format!("duplicate {k}"));
        }
        let ok = match k {
            "prefix" => {
                (6..=64).contains(&v.len())
                    && v.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }
            "limit" => digits(v) && v.parse::<u64>().is_ok_and(|n| (1..=100).contains(&n)),
            "setup" => {
                v.len() == 64
                    && v.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            }
            _ => digits(v),
        };
        if !ok {
            return Err(format!("bad value for {k}"));
        }
        params.push((k, v));
    }
    let path = path.ok_or("missing path")?;
    let (route, allowed, required) = ROUTES
        .iter()
        .find(|(r, ..)| *r == path)
        .ok_or_else(|| format!("path not allowed: {:?}", safe_text(&path).0))?;
    for (k, _) in &params {
        if !allowed.contains(k) {
            return Err(format!("{k} is not a parameter of {route}"));
        }
    }
    for r in *required {
        if !params.iter().any(|(k, _)| k == r) {
            return Err(format!("{route} needs {r}"));
        }
    }
    let q: Vec<String> = params.iter().map(|(k, v)| format!("{k}={v}")).collect();
    Ok(if q.is_empty() {
        route.to_string()
    } else {
        format!("{route}?{}", q.join("&"))
    })
}

fn digits(v: &str) -> bool {
    (1..=19).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_digit())
}

/// Why a proxied request failed; maps to the status zbondd returns.
#[derive(Debug, PartialEq, Eq)]
pub enum ProxyError {
    /// Connection refused / reset / malformed answer / non-JSON / redirect / non-200 → 502.
    Bad(String),
    /// Answer larger than [`MAX_RESPONSE`] → 502.
    TooLarge,
    /// Deadline passed → 504.
    Timeout,
}

impl ProxyError {
    pub fn status(&self) -> u16 {
        match self {
            ProxyError::Timeout => 504,
            _ => 502,
        }
    }
    pub fn message(&self) -> String {
        match self {
            ProxyError::Bad(m) => format!("node: {m}"),
            ProxyError::TooLarge => format!("node: response larger than {} bytes", MAX_RESPONSE),
            ProxyError::Timeout => "node: no complete answer in time".into(),
        }
    }
}

#[cfg(not(target_os = "wasi"))]
fn io_err(e: std::io::Error) -> ProxyError {
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => ProxyError::Timeout,
        _ => ProxyError::Bad(format!("{}", e.kind())),
    }
}

/// The exact request zbondd sends: nothing from the browser request is copied into it.
pub fn request_bytes(cfg: &NodeCfg, target: &str) -> Vec<u8> {
    format!("GET {}{target} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n", cfg.prefix, cfg.authority())
        .into_bytes()
}

/// A POST with a JSON body (internal `/submit` only).
pub fn post_bytes(cfg: &NodeCfg, target: &str, body: &[u8]) -> Vec<u8> {
    let mut r = format!(
        "POST {}{target} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        cfg.prefix,
        cfg.authority(),
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    r
}

/// Web build (D-88, `55` §2): the node is a public URL reached through the browser host (CORS), set once by
/// `zbondd-web` at start. The allowlist, query validation, size cap, deadline and strict answer parsing are the same code.
#[cfg(target_os = "wasi")]
static WEB_BASE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Sets the node base URL of the web build (`https://gate.example/node`); only `http(s)://`, no query or fragment.
#[cfg(target_os = "wasi")]
pub fn set_web_base(url: &str) -> Result<(), String> {
    let u = url.trim_end_matches('/');
    if !(u.starts_with("https://") || u.starts_with("http://")) || u.contains(['?', '#', '@']) {
        return Err(format!(
            "node URL must be http(s)://host[:port][/path], got {url:?}"
        ));
    }
    WEB_BASE
        .set(u.to_string())
        .map_err(|_| "node URL already set".to_string())
}

/// Web build: the same GET through the browser host; the answer is re-framed as HTTP/1.1 and goes through the same
/// [`parse_response`] (status, length, JSON, reveal).
#[cfg(target_os = "wasi")]
pub fn fetch(cfg: &NodeCfg, target: &str) -> Result<Value, ProxyError> {
    exchange(cfg, "GET", target, None).and_then(|b| parse_response(&b))
}

/// Web build: one exchange through the browser host, re-framed as HTTP/1.1 for the strict parser.
#[cfg(target_os = "wasi")]
fn exchange(
    cfg: &NodeCfg,
    method: &str,
    target: &str,
    body: Option<&[u8]>,
) -> Result<Vec<u8>, ProxyError> {
    let base = WEB_BASE
        .get()
        .ok_or_else(|| ProxyError::Bad("no node URL".into()))?;
    let mut headers = vec![("accept", "application/json")];
    if body.is_some() {
        headers.push(("content-type", "application/json"));
    }
    let r = zbond_host::http(
        method,
        &format!("{base}{target}"),
        &headers,
        body.unwrap_or(&[]),
        cfg.deadline.as_millis() as u64,
    )
    .map_err(|e| {
        if e.contains("timeout") {
            ProxyError::Timeout
        } else {
            ProxyError::Bad(e)
        }
    })?;
    if r.body.len() > MAX_RESPONSE {
        return Err(ProxyError::TooLarge);
    }
    let mut buf = format!(
        "HTTP/1.1 {} X\r\nContent-Length: {}\r\n\r\n",
        r.status,
        r.body.len()
    )
    .into_bytes();
    buf.extend_from_slice(&r.body);
    Ok(buf)
}

/// One GET to the node; returns the parsed JSON body of a 200 answer with every string revealed (§6).
#[cfg(not(target_os = "wasi"))]
pub fn fetch(cfg: &NodeCfg, target: &str) -> Result<Value, ProxyError> {
    exchange(cfg, &request_bytes(cfg, target)).and_then(|b| parse_response(&b))
}

/// One loopback exchange: connect, write `req`, read the whole answer within the deadline and the size cap.
#[cfg(not(target_os = "wasi"))]
fn exchange(cfg: &NodeCfg, req: &[u8]) -> Result<Vec<u8>, ProxyError> {
    let start = Instant::now();
    let left = |start: Instant| {
        cfg.deadline
            .checked_sub(start.elapsed())
            .filter(|d| !d.is_zero())
            .ok_or(ProxyError::Timeout)
    };
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), cfg.port);
    let mut s =
        TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT.min(cfg.deadline)).map_err(io_err)?;
    s.set_write_timeout(Some(left(start)?)).map_err(io_err)?;
    s.write_all(req).map_err(io_err)?;
    let mut buf = Vec::with_capacity(16 * 1024);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        s.set_read_timeout(Some(left(start)?)).map_err(io_err)?;
        let n = s.read(&mut chunk).map_err(io_err)?;
        if n == 0 {
            break;
        }
        if buf.len() + n > MAX_RESPONSE {
            return Err(ProxyError::TooLarge);
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Ok(buf)
}

/// Strict parse of the node's answer: HTTP/1.x 200, no `Transfer-Encoding`, `Content-Length` (if any) exact, JSON body.
pub fn parse_response(buf: &[u8]) -> Result<Value, ProxyError> {
    parse_strict(buf).map(reveal)
}

/// [`parse_response`] without the reveal: for zbondd's own chain calls below, whose hex payloads are decoded strictly
/// (a hidden character in them is a decode error, never a silently rewritten byte string).
fn parse_strict(buf: &[u8]) -> Result<Value, ProxyError> {
    let bad = |m: &str| ProxyError::Bad(m.to_string());
    let sep = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| bad("malformed HTTP answer"))?;
    let head = std::str::from_utf8(&buf[..sep]).map_err(|_| bad("malformed HTTP answer"))?;
    let body = &buf[sep + 4..];
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap_or("");
    let mut sp = status.splitn(3, ' ');
    let (ver, code) = (sp.next().unwrap_or(""), sp.next().unwrap_or(""));
    if ver != "HTTP/1.1" && ver != "HTTP/1.0" {
        return Err(bad("malformed status line"));
    }
    let code: u16 = code.parse().map_err(|_| bad("malformed status line"))?;
    if (300..400).contains(&code) {
        return Err(bad("redirect refused"));
    }
    let mut len = None;
    for l in lines {
        let (k, v) = l.split_once(':').ok_or_else(|| bad("malformed header"))?;
        match k.trim().to_ascii_lowercase().as_str() {
            "transfer-encoding" => return Err(bad("Transfer-Encoding not supported")),
            "content-length" => {
                if len.is_some() {
                    return Err(bad("duplicate Content-Length"));
                }
                len = Some(
                    v.trim()
                        .parse::<usize>()
                        .map_err(|_| bad("bad Content-Length"))?,
                );
            }
            _ => {}
        }
    }
    if len.is_some_and(|n| n != body.len()) {
        return Err(bad("body length does not match Content-Length"));
    }
    let v: Value = serde_json::from_slice(body).map_err(|_| bad("answer is not JSON"))?;
    if code != 200 {
        let msg = v
            .get("error")
            .and_then(Value::as_str)
            .map(|e| safe_text(e).0)
            .unwrap_or_default();
        return Err(ProxyError::Bad(format!(
            "HTTP {code} {}",
            msg.chars().take(200).collect::<String>()
        )));
    }
    Ok(v)
}

// ------------------------------------------------------------------------------------------- zbondd's own chain calls

// А-60.1: zbondd replays the forum chain itself and posts its own signed messages (IdRegister, EscrowSeal). These calls
// are internal: no browser route reaches them (`/api/chain` forwards only [`ROUTES`], all read-only GETs). The node is
// untrusted: blocks are checked by the own replay (certificates, signatures, STF, roots); a submitted envelope is
// already signed, so the node can drop it but not change it.

/// Most bytes of one envelope zbondd posts.
pub const MAX_SUBMIT: usize = 1 << 20;

#[cfg(not(target_os = "wasi"))]
fn call(
    cfg: &NodeCfg,
    method: &str,
    target: &str,
    body: Option<&[u8]>,
) -> Result<Value, ProxyError> {
    let req = match body {
        Some(b) => post_bytes(cfg, target, b),
        None => request_bytes(cfg, target),
    };
    let _ = method;
    exchange(cfg, &req).and_then(|b| parse_strict(&b))
}

#[cfg(target_os = "wasi")]
fn call(
    cfg: &NodeCfg,
    method: &str,
    target: &str,
    body: Option<&[u8]>,
) -> Result<Value, ProxyError> {
    exchange(cfg, method, target, body).and_then(|b| parse_strict(&b))
}

/// Strict lowercase/uppercase hex of a JSON string field.
fn hex_field(v: &Value, k: &str) -> Result<Vec<u8>, ProxyError> {
    let s = v
        .get(k)
        .and_then(Value::as_str)
        .ok_or_else(|| ProxyError::Bad(format!("{k}: hex string expected")))?;
    hex::decode(s).map_err(|_| ProxyError::Bad(format!("{k}: not hex")))
}

/// `GET /genesis` → the canonical genesis bytes.
pub fn get_genesis(cfg: &NodeCfg) -> Result<Vec<u8>, ProxyError> {
    hex_field(&call(cfg, "GET", "/genesis", None)?, "genesis")
}

/// `GET /blocks?from=N&limit=M` → (node height, encoded blocks from `from`).
pub fn get_blocks(cfg: &NodeCfg, from: u64, limit: u64) -> Result<(u64, Vec<Vec<u8>>), ProxyError> {
    if from == 0 || !(1..=1000).contains(&limit) {
        return Err(ProxyError::Bad("blocks: from ≥ 1, limit 1..=1000".into()));
    }
    let v = call(
        cfg,
        "GET",
        &format!("/blocks?from={from}&limit={limit}"),
        None,
    )?;
    let height = v
        .get("height")
        .and_then(Value::as_u64)
        .ok_or_else(|| ProxyError::Bad("blocks: height".into()))?;
    let list = v
        .get("blocks")
        .and_then(Value::as_array)
        .ok_or_else(|| ProxyError::Bad("blocks: list".into()))?;
    if list.len() as u64 > limit {
        return Err(ProxyError::Bad("blocks: more than asked".into()));
    }
    let mut out = Vec::with_capacity(list.len());
    for b in list {
        let s = b
            .as_str()
            .ok_or_else(|| ProxyError::Bad("blocks: hex string expected".into()))?;
        out.push(hex::decode(s).map_err(|_| ProxyError::Bad("blocks: not hex".into()))?);
    }
    Ok((height, out))
}

/// What the node says about a submitted message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MsgState {
    Unknown,
    Pending,
    Included(u64),
    /// STF code and its name (as the node reports it; the own replay is what counts).
    Rejected(u16, String),
}

/// `GET /msg?id=` → the node's word on one message (advisory: the own replay decides).
pub fn get_msg(cfg: &NodeCfg, id: &[u8; 32]) -> Result<MsgState, ProxyError> {
    let v = call(cfg, "GET", &format!("/msg?id={}", hex::encode(id)), None)?;
    Ok(match v.get("status").and_then(Value::as_str) {
        Some("unknown") => MsgState::Unknown,
        Some("pending") => MsgState::Pending,
        Some("included") => {
            MsgState::Included(v.get("height").and_then(Value::as_u64).unwrap_or(0))
        }
        Some("rejected") => MsgState::Rejected(
            v.get("code").and_then(Value::as_u64).unwrap_or(0) as u16,
            safe_text(v.get("code_name").and_then(Value::as_str).unwrap_or("")).0,
        ),
        _ => return Err(ProxyError::Bad("msg: unknown status".into())),
    })
}

/// `POST /submit {"env": hex}` → the message id the node computed. The caller compares it with its own.
/// `(msg_id, the node's receipt if it gave one)` (А-99: checked and kept by `Forum::submit`).
pub fn submit(cfg: &NodeCfg, env: &[u8]) -> Result<([u8; 32], Option<Value>), ProxyError> {
    if env.is_empty() || env.len() > MAX_SUBMIT {
        return Err(ProxyError::Bad("envelope size".into()));
    }
    let body = serde_json::to_vec(&serde_json::json!({ "env": hex::encode(env) }))
        .map_err(|_| ProxyError::Bad("encode".into()))?;
    let v = call(cfg, "POST", "/submit", Some(&body))?;
    let id: [u8; 32] = hex_field(&v, "msg_id")?
        .try_into()
        .map_err(|_| ProxyError::Bad("msg_id: 32 bytes expected".into()))?;
    Ok((id, v.get("receipt").filter(|r| !r.is_null()).cloned()))
}

/// Every string (and object key) with hidden characters replaced by visible `⟦U+XXXX⟧` (§6).
pub fn reveal(v: Value) -> Value {
    match v {
        Value::String(s) => Value::String(safe_text(&s).0),
        Value::Array(a) => Value::Array(a.into_iter().map(reveal).collect()),
        Value::Object(o) => Value::Object(
            o.into_iter()
                .map(|(k, v)| (safe_text(&k).0, reveal(v)))
                .collect::<Map<_, _>>(),
        ),
        x => x,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(build_target("path=/status").unwrap(), "/status");
        assert_eq!(build_target("path=%2Fblock&h=7").unwrap(), "/block?h=7");
        assert_eq!(
            build_target("path=/block-list&before=40&limit=25").unwrap(),
            "/block-list?before=40&limit=25"
        );
        assert_eq!(
            build_target("path=/find-block&prefix=00ab12").unwrap(),
            "/find-block?prefix=00ab12"
        );
        assert_eq!(
            build_target("path=/escrow/arbiters").unwrap(),
            "/escrow/arbiters"
        );
        let sh = "ab".repeat(32);
        assert_eq!(
            build_target(&format!("path=%2Fescrow%2Farbiters&setup={sh}")).unwrap(),
            format!("/escrow/arbiters?setup={sh}")
        );
        for q in [
            "",
            "path=/submit",
            "path=/zc/pay",
            "path=/status&x=1",
            "path=/block",
            "path=/block&h=",
            "path=/block&h=-1",
            "path=/block&h=1&h=2",
            "path=/status&path=/status",
            "path=/find-block&prefix=ABCDEF",
            "path=/find-block&prefix=abc",
            "path=/block-list&limit=101",
            "path=/block-list&limit=0",
            "path=/status&h=1",
            "path=/status&",
            "path=/block&h=1%26x",
            "path=//evil/status",
            "path=/status/../submit",
            "path=/block&h=1 HTTP/1.1",
            "path=/escrow/arbiters&setup=abc",
            "path=/escrow/arbiters&setup=ABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABABAB",
            "path=/status&setup=abababababababababababababababababababababababababababababababab",
        ] {
            assert!(build_target(q).is_err(), "{q}");
        }
    }

    #[test]
    fn urls() {
        assert_eq!(parse_node_url("http://127.0.0.1:7650"), Ok(7650));
        assert_eq!(parse_node_url("http://localhost:7650/"), Ok(7650));
        assert_eq!(
            parse_node("http://127.0.0.1:8791/node").unwrap(),
            NodeCfg::via_gateway(8791)
        );
        assert_eq!(parse_node("http://127.0.0.1:7650").unwrap().prefix, "");
        assert!(request_bytes(&NodeCfg::via_gateway(8791), "/status")
            .starts_with(b"GET /node/status HTTP/1.1"));
        for u in [
            "http://127.0.0.1:8791/nodes",
            "http://127.0.0.1:8791/node/x",
            "http://example.org:80/node",
        ] {
            assert!(parse_node(u).is_err(), "{u}");
        }
        for u in [
            "https://127.0.0.1:7650",
            "http://10.0.0.1:7650",
            "http://127.0.0.2:7650",
            "http://[::1]:7650",
            "http://127.0.0.1",
            "http://127.0.0.1:0",
            "http://127.0.0.1:99999",
            "http://127.0.0.1:7650/status",
            "http://user@127.0.0.1:7650",
            "http://localhost.evil.example:7650",
            "127.0.0.1:7650",
            "http://0.0.0.0:7650",
        ] {
            assert!(parse_node_url(u).is_err(), "{u}");
        }
    }

    #[test]
    fn base_url_has_exactly_one_scheme() {
        assert_eq!(base_url("127.0.0.1:7650"), "http://127.0.0.1:7650");
        assert_eq!(base_url("https://zbond.cc/node/"), "https://zbond.cc/node");
        assert_eq!(base_url("http://127.0.0.1:7650"), "http://127.0.0.1:7650");
        // a URL that already has a scheme is never prefixed a second time
        assert_eq!(
            base_url("https://gate.example/node"),
            "https://gate.example/node"
        );
    }

    #[test]
    fn internal_routes_stay_off_the_browser_allowlist() {
        for q in [
            "path=/genesis",
            "path=/blocks&from=1&limit=5",
            "path=/msg&id=00",
            "path=/submit",
        ] {
            assert!(build_target(q).is_err(), "{q}");
        }
        assert!(!ROUTES
            .iter()
            .any(|(r, ..)| matches!(*r, "/genesis" | "/blocks" | "/msg" | "/submit")));
    }

    #[test]
    fn post_request_is_exact() {
        let cfg = NodeCfg::new(7650);
        let r = post_bytes(&cfg, "/submit", b"{\"env\":\"00\"}");
        let t = String::from_utf8(r).unwrap();
        assert!(t.starts_with("POST /submit HTTP/1.1\r\nHost: 127.0.0.1:7650\r\n"));
        assert!(t.contains("Content-Length: 12\r\n"));
        assert!(t.ends_with("\r\n\r\n{\"env\":\"00\"}"));
    }

    #[test]
    fn strict_parse_keeps_hex_and_rejects_hidden() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\n\r\n{\"genesis\":\"a0\"}";
        assert_eq!(
            hex_field(&parse_strict(ok).unwrap(), "genesis").unwrap(),
            vec![0xA0]
        );
        // a hidden character inside hex is a decode error, not a rewritten byte string
        let bad = b"HTTP/1.1 200 OK\r\n\r\n{\"genesis\":\"a\\u202e0\"}";
        assert!(hex_field(&parse_strict(bad).unwrap(), "genesis").is_err());
    }

    #[test]
    fn responses() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 20\r\n\r\n{\"t\":\"a\\u202eb\"}  ";
        assert!(parse_response(ok).is_err()); // length mismatch
        let ok = b"HTTP/1.1 200 OK\r\nContent-Length: 16\r\n\r\n{\"t\":\"a\\u202eb\"}";
        assert_eq!(parse_response(ok).unwrap()["t"], "a⟦U+202E⟧b");
        assert!(parse_response(b"HTTP/1.1 302 Found\r\nLocation: http://evil/\r\n\r\n{}").is_err());
        assert!(parse_response(b"HTTP/1.1 200 OK\r\n\r\n<html>").is_err());
        assert!(parse_response(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n"
        )
        .is_err());
        assert!(
            matches!(parse_response(b"HTTP/1.1 404 Not Found\r\n\r\n{\"error\":\"no block\"}"), Err(ProxyError::Bad(m)) if m.contains("404"))
        );
    }
}
