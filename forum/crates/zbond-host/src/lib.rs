//! Web version (D-88, `docs/architecture/55-web-only-client.md` §2): the one network primitive the browser host gives
//! to code compiled for `wasm32-wasip1` (zbondd running in a Worker). WASI preview 1 has no sockets, so the Worker
//! imports `zbond.http_call` / `zbond.http_take`, implemented with a synchronous `XMLHttpRequest` (allowed in workers):
//! the Rust side stays synchronous, exactly as natively.
//!
//! Wire between Rust and the host (all lengths big-endian):
//! - request: `u32 head_len | head JSON {method, url, headers: [[k, v]…], timeout_ms} | body`;
//! - `http_call` returns the response length `n` (the host keeps the bytes) or `u32::MAX` if there is no host;
//! - `http_take(buf)` copies the kept response: `u16 status | u32 head_len | head JSON {headers: [[k, v]…]} | body`;
//!   status 0 = transport failure (network, CORS, timeout), body = the reason.
//!
//! The host enforces nothing for us: what may be called, and what is accepted back, is checked by the callers
//! (zbondd's node proxy allowlist, the lightwalletd client's own checks), as natively.

use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    /// Header names in lowercase.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

#[cfg(target_os = "wasi")]
#[link(wasm_import_module = "zbond")]
extern "C" {
    fn http_call(req: *const u8, len: usize) -> u32;
    fn http_take(buf: *mut u8);
}

/// Encodes a request for the host (also used by tests of the host implementation).
pub fn encode_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout_ms: u64,
) -> Vec<u8> {
    let head = json!({
        "method": method,
        "url": url,
        "headers": headers.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        "timeout_ms": timeout_ms,
    })
    .to_string();
    let mut v = Vec::with_capacity(4 + head.len() + body.len());
    v.extend_from_slice(&(head.len() as u32).to_be_bytes());
    v.extend_from_slice(head.as_bytes());
    v.extend_from_slice(body);
    v
}

/// Decodes the host's answer.
pub fn decode_response(b: &[u8]) -> Result<Response, String> {
    if b.len() < 6 {
        return Err("host: short response".into());
    }
    let status = u16::from_be_bytes([b[0], b[1]]);
    let hl = u32::from_be_bytes([b[2], b[3], b[4], b[5]]) as usize;
    let head = b
        .get(6..6 + hl)
        .ok_or_else(|| "host: bad response head".to_string())?;
    let body = b[6 + hl..].to_vec();
    if status == 0 {
        return Err(format!(
            "network: {}",
            String::from_utf8_lossy(&body)
                .chars()
                .take(300)
                .collect::<String>()
        ));
    }
    let head: Value =
        serde_json::from_slice(head).map_err(|_| "host: bad response head".to_string())?;
    let headers = head["headers"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    Some((
                        p.get(0)?.as_str()?.to_ascii_lowercase(),
                        p.get(1)?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Response {
        status,
        headers,
        body,
    })
}

/// Is there a browser host (a `wasm32-wasip1` build)? Natively the callers use their own sockets instead.
pub const AVAILABLE: bool = cfg!(target_os = "wasi");

/// One HTTP exchange through the host. Natively: an error (callers use sockets there).
pub fn http(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout_ms: u64,
) -> Result<Response, String> {
    let req = encode_request(method, url, headers, body, timeout_ms);
    #[cfg(target_os = "wasi")]
    {
        let n = unsafe { http_call(req.as_ptr(), req.len()) };
        if n == u32::MAX {
            return Err("no browser host".into());
        }
        let mut buf = vec![0u8; n as usize];
        unsafe { http_take(buf.as_mut_ptr()) };
        decode_response(&buf)
    }
    #[cfg(not(target_os = "wasi"))]
    {
        let _ = req;
        Err("zbond-host: only in the web build".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_roundtrip_and_failure() {
        let head = br#"{"headers":[["Content-Type","x"]]}"#;
        let mut b = vec![0, 200];
        b.extend_from_slice(&(head.len() as u32).to_be_bytes());
        b.extend_from_slice(head);
        b.extend_from_slice(b"body");
        let r = decode_response(&b).unwrap();
        assert_eq!(
            (r.status, r.header("content-type"), &r.body[..]),
            (200, Some("x"), &b"body"[..])
        );
        let mut f = vec![0, 0, 0, 0, 0, 2];
        f.extend_from_slice(b"{}cors");
        assert!(decode_response(&f).unwrap_err().contains("cors"));
        assert!(decode_response(&[0, 200, 0, 0, 0, 9, b'{']).is_err());
        let q = encode_request("GET", "http://a/b", &[("k", "v")], b"x", 5);
        let hl = u32::from_be_bytes(q[..4].try_into().unwrap()) as usize;
        let h: Value = serde_json::from_slice(&q[4..4 + hl]).unwrap();
        assert_eq!(
            (h["url"].as_str(), &q[4 + hl..]),
            (Some("http://a/b"), &b"x"[..])
        );
    }
}
