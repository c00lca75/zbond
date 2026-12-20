//! `zbond-webgate` (D-88, `docs/architecture/55-web-only-client.md` §2): what the web version of zbondd needs from a
//! server, and nothing more. It is stateless apart from the relay directory, holds no keys and sees what the relay,
//! the node and lightwalletd already see natively (ciphertext, public certificates, block requests). Several
//! independent gateways can serve the same users; a user may run their own.
//!
//! Routes (all answers carry CORS for any origin, no credentials — the page may come from any IPFS gateway):
//! - `/relay/{stat,read,list,write,mkdir,rename,unlink}?p=…` — the blob folder `b/` of the shared relay (what
//!   `--relay DIR` is to a native zbondd), and nothing else: a path outside `b/` is 404 whatever lies in the folder
//!   (А-111). Paths: components of `[A-Za-z0-9._-]`, no `.`/`..`, depth ≤ 8; files ≤ [`MAX_FILE`].
//! - `/node/<route>?…` — GET: the read routes zbondd's node proxy forwards (`zbondd::node::ROUTES`) and the routes zbondd's own
//!   chain replay reads (`/genesis`, `/blocks`, `/msg`); POST only `/node/submit` (a signed envelope; the node checks it).
//! - `/lwd/cash.z.wallet.sdk.rpc.CompactTxStreamer/<Method>` — gRPC-web → gRPC, the six methods zbondd uses.
//! - `/rate.json` — the USD price of 1 ZEC from this gateway's own cache ([`price`]); the browser never asks a price
//!   service itself.
//! - anything else: the static release directory (`--static DIR`, e.g. `web/dist`), GET only.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub mod grpcweb;
pub mod mirror;
pub mod pack;
pub mod price;

pub const MAX_HEAD: usize = 16 * 1024;
/// Largest relay file (a FROST transcript or a sealed bundle is far smaller).
pub const MAX_FILE: usize = 4 << 20;
pub const MAX_BODY: usize = MAX_FILE;
pub const READ_TIMEOUT: Duration = Duration::from_secs(20);
/// The whole request (head and body) must arrive within this (А-73).
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(60);
/// A response write that makes no progress for this long ends the connection (А-73).
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub struct Req {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Req {
    pub fn header(&self, k: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
    }
    pub fn param(&self, k: &str) -> Option<String> {
        self.query.split('&').find_map(|kv| {
            let (a, b) = kv.split_once('=')?;
            (a == k).then(|| pct_decode(b))
        })
    }
}

pub struct Resp {
    pub status: u16,
    pub ctype: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn new(status: u16, ctype: &'static str, body: Vec<u8>) -> Resp {
        Resp {
            status,
            ctype,
            headers: vec![],
            body,
        }
    }
    pub fn text(status: u16, s: &str) -> Resp {
        Resp::new(status, "text/plain; charset=utf-8", s.as_bytes().to_vec())
    }
    pub fn json(v: &serde_json::Value) -> Resp {
        Resp::new(200, "application/json", v.to_string().into_bytes())
    }
}

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 3 <= b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads one HTTP/1.1 request: bounded head and body (`Content-Length` only, no chunked).
pub fn read_request(r: &mut impl Read) -> Result<Req, u16> {
    read_request_ex(r).map(|(r, _)| r)
}

/// А-113: the connection ended cleanly before a request (a keep-alive client that went away): not an error.
pub const EOF: u16 = 0;

/// [`read_request`] plus whether the connection stays open after the answer (HTTP/1.1 default; HTTP/1.0 only with
/// `Connection: keep-alive`). A page reload asks for dozens of files (a 15 MiB wasm, the UI, every relay blob), so a
/// connection per file pays a TCP and a TLS handshake each.
pub fn read_request_ex(r: &mut impl Read) -> Result<(Req, bool), u16> {
    // А-73: one deadline for head and body, not only per read: a client sending a byte now and then cannot hold a
    // connection slot for days
    let t0 = std::time::Instant::now();
    let late = || t0.elapsed() > REQUEST_DEADLINE;
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 8192];
    let end = loop {
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        if buf.len() > MAX_HEAD {
            return Err(431);
        }
        if late() {
            return Err(408);
        }
        let n = r.read(&mut chunk).map_err(|_| 408u16)?;
        if n == 0 {
            // nothing of a request arrived: the client closed an idle keep-alive connection
            return Err(if buf.is_empty() { EOF } else { 400 });
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = std::str::from_utf8(&buf[..end]).map_err(|_| 400u16)?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or(""), first.next().unwrap_or(""));
    let version = match first.next() {
        Some("HTTP/1.1") => "1.1",
        Some("HTTP/1.0") => "1.0",
        _ => return Err(400),
    };
    if !target.starts_with('/') {
        return Err(400);
    }
    let mut headers = vec![];
    for l in lines {
        let (k, v) = l.split_once(':').ok_or(400u16)?;
        let k = k.trim().to_ascii_lowercase();
        if k == "transfer-encoding" {
            return Err(501);
        }
        headers.push((k, v.trim().to_string()));
    }
    // one Content-Length of plain digits (А-73): no room for a front proxy to read the request differently
    let mut cl = headers.iter().filter(|(k, _)| k == "content-length");
    let len: usize = match (cl.next(), cl.next()) {
        (None, _) => 0,
        (Some((_, v)), None) if !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) => {
            v.parse().map_err(|_| 400u16)?
        }
        _ => return Err(400),
    };
    if len > MAX_BODY {
        return Err(413);
    }
    let mut body = buf[end + 4..].to_vec();
    while body.len() < len {
        if late() {
            return Err(408);
        }
        let n = r.read(&mut chunk).map_err(|_| 408u16)?;
        if n == 0 {
            return Err(400);
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let conn = headers
        .iter()
        .find(|(k, _)| k == "connection")
        .map(|(_, v)| v.to_ascii_lowercase());
    let keep = match version {
        "1.1" => conn.as_deref() != Some("close"),
        _ => conn.as_deref() == Some("keep-alive"),
    };
    Ok((
        Req {
            method: method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            headers,
            body,
        },
        keep,
    ))
}

pub const CORS: &[(&str, &str)] = &[
    ("Access-Control-Allow-Origin", "*"),
    ("Access-Control-Allow-Methods", "GET, POST, PUT, OPTIONS"),
    (
        "Access-Control-Allow-Headers",
        "content-type, x-grpc-web, x-user-agent, accept",
    ),
    ("Access-Control-Expose-Headers", "grpc-status, grpc-message"),
    ("Access-Control-Max-Age", "600"),
];

pub fn write_response(w: &mut impl Write, r: &Resp, extra: &[(&str, &str)]) -> std::io::Result<()> {
    write_response_keep(w, r, extra, true)
}

/// [`write_response`], with the connection policy spelled out: `close` false keeps the connection open for the next
/// request (А-113: a page reload asks for dozens of files over one connection instead of one per file).
/// The cache policy is the response's own when it set one (static files: `no-cache` + `ETag`); everything else — the
/// relay, the node, lightwalletd, the state of an account — stays `no-store`.
pub fn write_response_keep(
    w: &mut impl Write,
    r: &Resp,
    extra: &[(&str, &str)],
    close: bool,
) -> std::io::Result<()> {
    let mut out = format!("HTTP/1.1 {} X\r\n", r.status);
    for (k, v) in CORS.iter().chain(extra) {
        out += &format!("{k}: {v}\r\n");
    }
    for (k, v) in &r.headers {
        out += &format!("{k}: {v}\r\n");
    }
    let cache = if r
        .headers
        .iter()
        .any(|(k, _)| k.eq_ignore_ascii_case("cache-control"))
    {
        ""
    } else {
        "Cache-Control: no-store\r\n"
    };
    out += &format!(
        "X-Content-Type-Options: nosniff\r\n{cache}Content-Type: {}\r\nContent-Length: {}\r\n{}\r\n",
        r.ctype,
        r.body.len(),
        if close { "Connection: close\r\n" } else { "" }
    );
    w.write_all(out.as_bytes())?;
    w.write_all(&r.body)?;
    w.flush()
}

// ------------------------------------------------------------------------------------------- relay

/// A relay path → a path under `root`. Refuses anything but plain names.
pub fn relay_path(root: &Path, p: &str) -> Result<PathBuf, u16> {
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() || parts.len() > 8 {
        return Err(400);
    }
    let mut out = root.to_path_buf();
    for s in parts {
        let ok = s.len() <= 128
            && s != "."
            && s != ".."
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'));
        if !ok {
            return Err(400);
        }
        out.push(s);
    }
    Ok(out)
}

fn io_status(e: &std::io::Error) -> u16 {
    use std::io::ErrorKind::*;
    match e.kind() {
        NotFound => 404,
        AlreadyExists => 409,
        _ => 500,
    }
}

/// A file only its own bytes can fill (А-59): a blob of [`mirror::BLOB_DIRS`] (`b/` since UB-1: handshakes,
/// envelopes, profiles, address certificates and disclosures alike). `None` for staging files (`*.tmp`, how
/// `write_atomic` writes) and for anything else. Such a file is written once, only with bytes that verify, and never
/// removed or replaced:
/// a writer (any browser, or Mallory) can add junk that clients drop, but cannot erase or swap what is there.
/// А-73: the top of the sealed directory (`b`, UB-1) or anything below one but the `d/n` form itself.
/// Such a path is never made a directory, moved or a target of a move: a sealed directory cannot be swapped whole
/// and a sealed name cannot be squatted by a directory.
fn in_sealed_tree(p: &str) -> bool {
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    parts.first().is_some_and(|d| mirror::BLOB_DIRS.contains(d))
}

fn sealed(p: &str) -> Option<(String, String)> {
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    match parts[..] {
        [d, n] if mirror::BLOB_DIRS.contains(&d) && !n.ends_with(".tmp") => {
            Some((d.to_string(), n.to_string()))
        }
        _ => None,
    }
}

/// А-75: a stored relay file keeps no write time (set to the epoch): a copy of the relay disk then does not show
/// when each handshake or envelope arrived. The inode change time and the file system journal are beyond a program's
/// reach: an encrypted volume, or a RAM disk, for the relay directory covers those (`deploy/web-testnet/README.md`).
fn forget_time(p: &Path) {
    if let Ok(f) = std::fs::File::options().write(true).open(p) {
        let t = std::time::UNIX_EPOCH;
        let _ = f.set_times(std::fs::FileTimes::new().set_modified(t).set_accessed(t));
    }
}

/// Put `bytes` at the sealed `dest` (`d/n`): 403 unless they verify there; 409 if other bytes are already there;
/// the same bytes again are fine (idempotent).
fn seal_check(dest: &Path, d: &str, n: &str, bytes: &[u8]) -> Result<bool, u16> {
    if !mirror::verifies(d, n, bytes) {
        return Err(403);
    }
    match std::fs::read(dest) {
        Ok(old) if old == bytes => Ok(false),
        Ok(_) => Err(409),
        Err(_) => Ok(true),
    }
}

/// Put the already verified `bytes` at the sealed `dest`, once: they are staged under a name of their own and
/// hard-linked to `dest`, which fails if `dest` exists, so nothing can overwrite a sealed file. А-71: the bytes that
/// land are the bytes that were checked; a rename of the staging file would move whatever is there at that moment,
/// and anyone may rewrite a `.tmp` between the check and the rename (Mallory's replay did: an empty certificate).
pub fn put_sealed(dest: &Path, bytes: &[u8]) -> Result<(), u16> {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dest.with_file_name(format!(
        ".tmp-{}-{n}-{}",
        std::process::id(),
        dest.file_name().unwrap().to_string_lossy()
    ));
    std::fs::write(&tmp, bytes).map_err(|e| io_status(&e))?;
    forget_time(&tmp);
    let linked = std::fs::hard_link(&tmp, dest);
    let _ = std::fs::remove_file(&tmp);
    match linked {
        Ok(()) => Ok(()),
        // someone sealed it first: the same bytes are fine, other bytes are refused
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => match std::fs::read(dest) {
            Ok(old) if old == bytes => Ok(()),
            _ => Err(409),
        },
        Err(e) => Err(io_status(&e)),
    }
}

/// One relay operation (the `RemoteFS` of `web/runtime/wasi.js`).
pub fn relay(root: &Path, op: &str, r: &Req) -> Resp {
    if op == "readmany" {
        return read_many(root, r);
    }
    match relay_op(root, op, r) {
        Ok(x) => x,
        Err(st) => Resp::text(st, "relay"),
    }
}

/// Blobs one `readmany` returns at most (256 × 24 KiB ≈ 6 MiB).
pub const READ_MANY_MAX: usize = 256;

/// А-114: `POST /relay/readmany?p=b`, body: blob names of `b/`, one per line. A device's first sign-in reads every
/// blob of the folder (a uniform blob's kind shows only inside it, UB-1); one request per blob made that minutes. The
/// answer, for each name in the order asked: a 4-byte big-endian length and the blob, or `0xFFFFFFFF` for one that is
/// not there. Each blob goes through the same `read` as a single request does (the journal of `--pack` included), and
/// only sealed blob names (`<64 hex>.bin`) are taken: staging files stay their writer's.
fn read_many(root: &Path, r: &Req) -> Resp {
    if r.method != "POST" {
        return Resp::text(405, "relay");
    }
    if r.param("p").as_deref().map(|p| p.trim_matches('/')) != Some("b") {
        return Resp::text(404, "relay");
    }
    let Ok(text) = std::str::from_utf8(&r.body) else {
        return Resp::text(400, "relay");
    };
    let names: Vec<&str> = text.split('\n').filter(|s| !s.is_empty()).collect();
    let blob_name = |n: &str| {
        n.strip_suffix(".bin").is_some_and(|h| {
            h.len() == 64 && h.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
        })
    };
    if names.is_empty() || names.len() > READ_MANY_MAX || !names.iter().all(|n| blob_name(n)) {
        return Resp::text(400, "relay");
    }
    let mut out = Vec::with_capacity(names.len() * (4 + 24 * 1024));
    for n in names {
        let one = Req {
            method: "GET".into(),
            path: String::new(),
            query: format!("p=b/{n}"),
            headers: vec![],
            body: vec![],
        };
        match relay_op(root, "read", &one) {
            Ok(x) if x.status == 200 => {
                out.extend_from_slice(&(x.body.len() as u32).to_be_bytes());
                out.extend_from_slice(&x.body);
            }
            _ => out.extend_from_slice(&u32::MAX.to_be_bytes()),
        }
    }
    Resp::new(200, "application/octet-stream", out)
}

fn relay_op(root: &Path, op: &str, r: &Req) -> Result<Resp, u16> {
    // `--pack`: the blob folder lives in the journal (doc 56 §3б)
    if let Some(res) = pack::PACK.get().and_then(|p| p.op(root, op, r)) {
        return res;
    }
    // А-111: over HTTP the relay is the blob folder and nothing else. Every plain name outside it used to go to the
    // folder on disk as it was, with no account: a report of 19.12 put a file at the root, made folders, renamed one
    // file over another (which replaced the second and removed the first) and moved a whole folder, so whatever a
    // client might have kept next to `b/` was anyone's to swap. zbondd reads and writes `b/` only; what else the folder
    // holds is the operator's: not served, not changed, not removed. (No name at all is not the root either.)
    let names: &[&str] = if op == "rename" {
        &["from", "to"]
    } else {
        &["p"]
    };
    for k in names {
        let raw = r.param(k).unwrap_or_default();
        if raw.trim_matches('/').is_empty() {
            return Err(404);
        }
        relay_path(root, &raw)?;
        if !in_sealed_tree(&raw) {
            return Err(404);
        }
    }
    let path = |k: &str| relay_path(root, &r.param(k).ok_or(400u16)?);
    let want = |m: &str| if r.method == m { Ok(()) } else { Err(405u16) };
    match op {
        "stat" => {
            want("GET")?;
            let m = std::fs::metadata(path("p")?).map_err(|e| io_status(&e))?;
            // А-75: no write times — they would tell who talks to whom and when; clients never need them
            Ok(Resp::json(&serde_json::json!({
                "type": if m.is_dir() { "dir" } else { "file" }, "size": m.len(), "mtime": 0
            })))
        }
        "read" => {
            want("GET")?;
            let p = path("p")?;
            if p.is_dir() {
                return Err(400);
            }
            let b = std::fs::read(p).map_err(|e| io_status(&e))?;
            Ok(Resp::new(200, "application/octet-stream", b))
        }
        "list" => {
            want("GET")?;
            let p = r.param("p").unwrap_or_default();
            let dir = if p.trim_matches('/').is_empty() {
                root.to_path_buf()
            } else {
                relay_path(root, &p)?
            };
            let mut v = vec![];
            let mut ents: Vec<_> = std::fs::read_dir(dir)
                .map_err(|e| io_status(&e))?
                .flatten()
                .collect();
            // А-75: in name order (hashes), not in the order the disk keeps, which can follow write order
            ents.sort_by_key(|e| e.file_name());
            for e in ents {
                let name = e.file_name().to_string_lossy().into_owned();
                // staging files are nobody else's business: hidden, a writer cannot be raced to its own rename
                if name.starts_with(".tmp-") || name.ends_with(".tmp") {
                    continue;
                }
                let dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                v.push(serde_json::json!({"name": name, "type": if dir { "dir" } else { "file" }}));
            }
            Ok(Resp::json(&serde_json::Value::Array(v)))
        }
        "write" => {
            want("PUT")?;
            if r.body.len() > MAX_FILE {
                return Err(413);
            }
            let p = path("p")?;
            if p.is_dir() {
                return Err(400);
            }
            if !p.parent().is_some_and(Path::is_dir) {
                return Err(404);
            }
            if let Some((d, n)) = sealed(&r.param("p").unwrap_or_default()) {
                if seal_check(&p, &d, &n, &r.body)? {
                    put_sealed(&p, &r.body)?;
                }
                return Ok(Resp::text(200, "ok"));
            }
            // atomic replace: a reader never sees half a file
            let tmp = p.with_file_name(format!(
                ".tmp-{}-{}",
                std::process::id(),
                p.file_name().unwrap().to_string_lossy()
            ));
            std::fs::write(&tmp, &r.body).map_err(|e| io_status(&e))?;
            forget_time(&tmp);
            std::fs::rename(&tmp, &p).map_err(|e| io_status(&e))?;
            Ok(Resp::text(200, "ok"))
        }
        "mkdir" => {
            want("POST")?;
            let raw = r.param("p").unwrap_or_default();
            // only the sealed directory itself, never a directory inside one (А-73: it would squat a sealed name)
            if in_sealed_tree(&raw) && raw.split('/').filter(|s| !s.is_empty()).count() > 1 {
                return Err(403);
            }
            std::fs::create_dir(path("p")?).map_err(|e| io_status(&e))?;
            Ok(Resp::text(200, "ok"))
        }
        "rename" => {
            want("POST")?;
            let (a, b) = (path("from")?, path("to")?);
            if b.is_dir() {
                return Err(409);
            }
            // А-73: a directory never moves into, out of or over a sealed tree (`from=certs` would carry every
            // certificate away, and a directory moved to `certs` would replace them all)
            let (fr, to) = (
                r.param("from").unwrap_or_default(),
                r.param("to").unwrap_or_default(),
            );
            if a.is_dir() && (in_sealed_tree(&fr) || in_sealed_tree(&to)) {
                return Err(403);
            }
            if sealed(&r.param("from").unwrap_or_default()).is_some() {
                return Err(403);
            }
            if let Some((d, n)) = sealed(&r.param("to").unwrap_or_default()) {
                // А-71: what is checked is what lands — the read bytes, never a second look at the staging file
                let bytes = std::fs::read(&a).map_err(|e| io_status(&e))?;
                if seal_check(&b, &d, &n, &bytes)? {
                    put_sealed(&b, &bytes)?;
                }
                let _ = std::fs::remove_file(&a);
                return Ok(Resp::text(200, "ok"));
            }
            std::fs::rename(a, b).map_err(|e| io_status(&e))?;
            Ok(Resp::text(200, "ok"))
        }
        "unlink" => {
            want("POST")?;
            let p = path("p")?;
            if sealed(&r.param("p").unwrap_or_default()).is_some() {
                return Err(403);
            }
            if p.is_dir() {
                return Err(400);
            }
            std::fs::remove_file(p).map_err(|e| io_status(&e))?;
            Ok(Resp::text(200, "ok"))
        }
        _ => Err(404),
    }
}

// ------------------------------------------------------------------------------------------- node

/// The node read routes zbondd forwards (`zbondd::node::ROUTES`); zbondd itself validates the query again.
pub const NODE_ROUTES: &[&str] = &[
    "/status",
    "/block",
    "/block-list",
    "/find-block",
    "/escrow/arbiters",
    // zbondd's own replay of the forum chain (А-60.1): it checks every block itself
    "/genesis",
    "/blocks",
    "/msg",
];

/// Largest `POST /node/submit` body: one signed envelope as `{"env": hex}` (a sealed-escrow `Seal` is the biggest).
pub const MAX_SUBMIT: usize = 256 << 10;

/// `GET /node/<route>?q` → `GET <route>?q` on `127.0.0.1:port` (Host as the node requires), answer passed through.
pub fn node(port: u16, r: &Req) -> Resp {
    let route = r.path.trim_start_matches("/node");
    if r.method == "POST" && route == "/submit" {
        // the node verifies the envelope's signatures and the chain rules; the gateway only bounds the size
        if r.body.len() > MAX_SUBMIT || !r.query.is_empty() {
            return Resp::text(413, "submit too large");
        }
        return match node_call(port, "POST", "/submit", &r.body) {
            Ok((st, body)) => Resp::new(st, "application/json", body),
            Err(e) => node_down(&e),
        };
    }
    if r.method != "GET" {
        return Resp::text(405, "GET only (POST: /node/submit)");
    }
    if !NODE_ROUTES.contains(&route)
        || r.query.len() > 512
        || !r.query.bytes().all(|c| c.is_ascii_graphic())
    {
        return Resp::text(404, "not a node read route");
    }
    let target = if r.query.is_empty() {
        route.to_string()
    } else {
        format!("{route}?{}", r.query)
    };
    match node_call(port, "GET", &target, &[]) {
        Ok((st, body)) => Resp::new(st, "application/json", body),
        Err(e) => node_down(&e),
    }
}

/// `--node-upstream URL`: the same node routes, forwarded to a public site's gateway (`URL/node/<route>`) instead of a
/// node on this machine. A desktop zbondd on the forum chain of that site uses `--node http://127.0.0.1:PORT/node`.
/// The checks are the node's own (the request is the same allowlisted route and bounded body); zbondd replays and
/// verifies every block itself, so the upstream is as untrusted as a local node.
pub fn node_upstream(base: &str, r: &Req) -> Resp {
    let route = r.path.trim_start_matches("/node");
    let (method, body) = if r.method == "POST" && route == "/submit" {
        if r.body.len() > MAX_SUBMIT || !r.query.is_empty() {
            return Resp::text(413, "submit too large");
        }
        ("POST", Some(&r.body[..]))
    } else if r.method != "GET" {
        return Resp::text(405, "GET only (POST: /node/submit)");
    } else if !NODE_ROUTES.contains(&route)
        || r.query.len() > 512
        || !r.query.bytes().all(|c| c.is_ascii_graphic())
    {
        return Resp::text(404, "not a node read route");
    } else {
        ("GET", None)
    };
    let url = if r.query.is_empty() {
        format!("{base}/node{route}")
    } else {
        format!("{base}/node{route}?{}", r.query)
    };
    match zbond_testnet::price::request_capped(&url, method, body, (MAX_BODY + (64 << 10)) as u64) {
        Ok((st, b)) => Resp::new(st, "application/json", b),
        Err(e) => {
            eprintln!("zbond-webgate: node upstream: {e}");
            node_error(503, "the upstream forum node is not reachable")
        }
    }
}

/// А-73.10: the client learns only that the node is down; the reason (local address, OS error) stays in the log.
fn node_down(e: &dyn std::fmt::Display) -> Resp {
    eprintln!("zbond-webgate: node: {e}");
    node_error(503, "the forum node is not running yet: it starts once the arbiter keys are in (local-up.sh / bootstrap.sh)")
}

/// A node-route error as JSON `{"error": ...}`, the shape zbondd reads from the node itself.
pub fn node_error(code: u16, msg: &str) -> Resp {
    Resp::new(
        code,
        "application/json",
        serde_json::json!({ "error": msg }).to_string().into_bytes(),
    )
}

fn node_call(
    port: u16,
    method: &str,
    target: &str,
    body: &[u8],
) -> std::io::Result<(u16, Vec<u8>)> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    let ct = if method == "POST" {
        "Content-Type: application/json\r\n"
    } else {
        ""
    };
    write!(
        s,
        "{method} {target} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\n{ct}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)?;
    let mut buf = vec![];
    s.take(8 << 20).read_to_end(&mut buf)?;
    let bad = || std::io::Error::other("malformed answer");
    let sep = buf
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(bad)?;
    let head = String::from_utf8_lossy(&buf[..sep]).into_owned();
    let st: u16 = head
        .split(' ')
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or_else(bad)?;
    Ok((st, buf[sep + 4..].to_vec()))
}

// ------------------------------------------------------------------------------------------- static

pub fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        _ => "application/octet-stream",
    }
}

/// The CSP of the release pages when served over HTTP (the pages also carry it as `<meta>` for IPFS gateways). No page
/// may be framed by another site (clickjacking on Approve); the app page may frame only its own origin.
pub const STATIC_CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self'; \
connect-src 'self' http: https:; worker-src 'self'; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types zbondd-worker";

/// D-99: a person may approve inside the app page, in a panel that frames the trusted page. Only that page may be
/// framed, and only by its own origin; every other page keeps `frame-ancestors 'none'` (А-87).
pub fn static_csp(rel: &str) -> String {
    if rel == "/trusted.html" {
        STATIC_CSP.replace("frame-ancestors 'none'", "frame-ancestors 'self'")
    } else {
        STATIC_CSP.to_string()
    }
}

/// D-101: the trusted window opens as a popup (with an opener, or Chrome makes it a tab). `noopener-allow-popups`
/// cuts it off from the app page that opened it, even on the same origin: the app page cannot read or navigate it.
/// A browser that does not know the value treats it as `unsafe-none`, which differs from the app page's
/// `same-origin`, so the opener is cut off there too.
pub fn static_coop(rel: &str) -> &'static str {
    if rel == "/trusted.html" {
        "noopener-allow-popups"
    } else {
        "same-origin"
    }
}

pub fn static_file(root: &Path, r: &Req) -> Resp {
    if r.method != "GET" {
        return Resp::text(405, "GET only");
    }
    let rel = if r.path == "/" {
        "/index.html"
    } else {
        r.path.as_str()
    };
    // А-73: no dotfiles (`.git`, `.env`) from the static directory
    if rel.split('/').any(|s| s.starts_with('.')) {
        return Resp::text(404, "not found");
    }
    let Ok(p) = relay_path(root, rel) else {
        return Resp::text(404, "not found");
    };
    // А-113: `no-cache` + `ETag`: the browser asks again every time, and gets a 304 (a few dozen bytes) when the file
    // did not change. Release files keep their names (app.js, zbondd_web.wasm), so `immutable` would pin an old build
    // in the browser; `no-store` (the old answer) made it download 15 MiB of wasm per reload. The tag is the file's
    // size and mtime, so a 304 does not even read the file.
    let Ok(md) = std::fs::metadata(&p) else {
        return Resp::text(404, "not found");
    };
    if !md.is_file() {
        return Resp::text(404, "not found");
    }
    let etag = etag_of(&md);
    let headers = |x: &mut Resp| {
        x.headers.push(("Content-Security-Policy", static_csp(rel)));
        x.headers.push(("Referrer-Policy", "no-referrer".into()));
        x.headers
            .push(("Cross-Origin-Opener-Policy", static_coop(rel).into()));
        x.headers.push(("ETag", etag.clone()));
        x.headers.push(("Cache-Control", "no-cache".into()));
    };
    // a weak or strong tag alike: the tag is opaque, the bytes behind it are the file
    if r.header("if-none-match").is_some_and(|v| {
        v.split(',')
            .any(|t| t.trim().trim_start_matches("W/") == etag)
    }) {
        let mut y = Resp::new(304, "text/plain; charset=utf-8", Vec::new());
        headers(&mut y);
        return y;
    }
    match std::fs::read(&p) {
        Ok(b) => {
            let mut x = Resp::new(200, content_type(&p), b);
            headers(&mut x);
            x
        }
        Err(_) => Resp::text(404, "not found"),
    }
}

/// A release file's version tag: its length and its modification time (nanoseconds since the epoch). Cheap: a page
/// reload compares tags without the file being read or sent again.
pub fn etag_of(m: &std::fs::Metadata) -> String {
    let t = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("\"{:x}-{:x}\"", m.len(), t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_node_that_is_not_up_yet_answers_json() {
        // a free port: nothing listens there, as before the forum chain starts
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let r = Req {
            method: "GET".into(),
            path: format!("/node{}", NODE_ROUTES[0]),
            query: String::new(),
            headers: vec![],
            body: vec![],
        };
        let a = node(port, &r);
        assert_eq!(a.status, 503);
        assert_eq!(a.ctype, "application/json");
        let v: serde_json::Value = serde_json::from_slice(&a.body).unwrap();
        assert!(v["error"].as_str().unwrap().contains("not running yet"));
    }

    #[test]
    fn the_trusted_page_is_cut_off_from_its_opener() {
        assert_eq!(static_coop("/trusted.html"), "noopener-allow-popups");
        for p in ["/index.html", "/app.js", "/trusted.js", "/engine.js"] {
            assert_eq!(static_coop(p), "same-origin", "{p}");
        }
    }

    #[test]
    fn only_the_trusted_page_may_be_framed_and_only_by_its_origin() {
        assert!(static_csp("/trusted.html").contains("frame-ancestors 'self'"));
        assert!(!static_csp("/trusted.html").contains("frame-ancestors 'none'"));
        for p in [
            "/index.html",
            "/app.js",
            "/trusted.js",
            "/Trusted.html",
            "/x/trusted.html",
        ] {
            assert!(static_csp(p).contains("frame-ancestors 'none'"), "{p}");
        }
        assert!(STATIC_CSP.contains("frame-src 'self'"));
    }

    #[test]
    fn relay_paths_stay_inside() {
        let root = Path::new("/r");
        assert_eq!(
            relay_path(root, "certs/a.cert").unwrap(),
            Path::new("/r/certs/a.cert")
        );
        for bad in [
            "",
            "..",
            "a/../b",
            "a/./b",
            "a\\b",
            "a b",
            "/",
            "a/b/c/d/e/f/g/h/i",
            "%2e%2e",
        ] {
            assert!(relay_path(root, bad).is_err(), "{bad}");
        }
    }

    /// The calls of `web/runtime/wasi.js` on the blob folder: a client makes the folder, stages a file, renames it,
    /// lists, stats and removes (А-111: nothing but `b/` is the relay's, see `outside_the_blob_folder_nothing_is_served`).
    #[test]
    fn relay_roundtrip() {
        let d = std::env::temp_dir().join(format!("zbond-webgate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let req = |m: &str, q: &str, body: &[u8]| Req {
            method: m.into(),
            path: String::new(),
            query: q.into(),
            headers: vec![],
            body: body.to_vec(),
        };
        assert_eq!(relay(&d, "mkdir", &req("POST", "p=b", b"")).status, 200);
        assert_eq!(relay(&d, "mkdir", &req("POST", "p=b", b"")).status, 409);
        assert_eq!(
            relay(&d, "write", &req("PUT", "p=b%2Fa.tmp", b"hi")).status,
            200
        );
        assert_eq!(
            relay(&d, "write", &req("PUT", "p=b%2Fnodir%2Fa", b"hi")).status,
            404
        );
        assert_eq!(relay(&d, "read", &req("GET", "p=b/a.tmp", b"")).body, b"hi");
        assert_eq!(
            relay(&d, "read", &req("POST", "p=b/a.tmp", b"")).status,
            405
        );
        assert_eq!(
            relay(&d, "rename", &req("POST", "from=b/a.tmp&to=b/b.tmp", b"")).status,
            200
        );
        // a staging file is nobody else's business: not listed
        assert_eq!(relay(&d, "list", &req("GET", "p=b", b"")).body, b"[]");
        let good = &zbond_chat::ub::wrap(zbond_chat::ub::Kind::Envelope, b"an envelope")[..];
        let n = format!("{}.bin", blake3::hash(good).to_hex());
        assert_eq!(
            relay(&d, "write", &req("PUT", &format!("p=b/{n}"), good)).status,
            200
        );
        let l = relay(&d, "list", &req("GET", "p=b", b""));
        assert_eq!(
            String::from_utf8(l.body).unwrap(),
            format!(r#"[{{"name":"{n}","type":"file"}}]"#)
        );
        assert_eq!(relay(&d, "stat", &req("GET", "p=b/a.tmp", b"")).status, 404);
        assert_eq!(relay(&d, "stat", &req("GET", "p=b/b.tmp", b"")).status, 200);
        assert_eq!(
            relay(&d, "unlink", &req("POST", "p=b/b.tmp", b"")).status,
            200
        );
        assert_eq!(
            relay(&d, "read", &req("GET", "p=../etc/passwd", b"")).status,
            400
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// А-114: `readmany` answers each sealed blob asked, in order, length-prefixed; a missing one is `0xFFFFFFFF`;
    /// staging files, other folders, bad names, too many names and other methods are refused.
    #[test]
    fn read_many_blobs_in_one_answer() {
        let d = std::env::temp_dir().join(format!("zbond-webgate-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let req = |m: &str, q: &str, body: &[u8]| Req {
            method: m.into(),
            path: String::new(),
            query: q.into(),
            headers: vec![],
            body: body.to_vec(),
        };
        assert_eq!(relay(&d, "mkdir", &req("POST", "p=b", b"")).status, 200);
        let blobs: Vec<Vec<u8>> = [b"one".as_slice(), b"two, longer"]
            .iter()
            .map(|x| zbond_chat::ub::wrap(zbond_chat::ub::Kind::Envelope, x))
            .collect();
        let names: Vec<String> = blobs
            .iter()
            .map(|b| format!("{}.bin", blake3::hash(b).to_hex()))
            .collect();
        for (n, b) in names.iter().zip(&blobs) {
            assert_eq!(
                relay(&d, "write", &req("PUT", &format!("p=b/{n}"), b)).status,
                200
            );
        }
        let gone = format!("{}.bin", "0".repeat(64));
        let body = format!("{}\n{gone}\n{}\n", names[1], names[0]);
        let r = relay(&d, "readmany", &req("POST", "p=b", body.as_bytes()));
        assert_eq!(r.status, 200);
        let mut want = vec![];
        want.extend_from_slice(&(blobs[1].len() as u32).to_be_bytes());
        want.extend_from_slice(&blobs[1]);
        want.extend_from_slice(&u32::MAX.to_be_bytes());
        want.extend_from_slice(&(blobs[0].len() as u32).to_be_bytes());
        want.extend_from_slice(&blobs[0]);
        assert_eq!(r.body, want);
        assert_eq!(
            relay(&d, "write", &req("PUT", "p=b/a.tmp", b"hi")).status,
            200
        );
        let too_many = vec![names[0].as_str(); READ_MANY_MAX + 1].join("\n");
        for (m, q, b) in [
            ("GET", "p=b", names[0].as_str()),
            ("POST", "p=c", names[0].as_str()),
            ("POST", "p=b", "a.tmp"),
            ("POST", "p=b", "../x.bin"),
            ("POST", "p=b", ""),
            ("POST", "p=b", too_many.as_str()),
        ] {
            let st = relay(&d, "readmany", &req(m, q, b.as_bytes())).status;
            assert_ne!(st, 200, "{m} {q} {}", &b[..b.len().min(40)]);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// А-71: a sealed name is written once, with the bytes that were checked, and never overwritten; no staging
    /// file is left behind.
    #[test]
    fn put_sealed_writes_once_with_the_checked_bytes() {
        let d = std::env::temp_dir().join(format!("zbond-webgate-put-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let dest = d.join("x.bin");
        assert_eq!(put_sealed(&dest, b"first"), Ok(()));
        assert_eq!(
            put_sealed(&dest, b"first"),
            Ok(()),
            "the same bytes again are fine"
        );
        assert_eq!(
            put_sealed(&dest, b"other"),
            Err(409),
            "other bytes never replace a sealed file"
        );
        assert_eq!(std::fs::read(&dest).unwrap(), b"first");
        let left: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(left.len(), 1, "no staging file left: {left:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// А-59: a writer can add, but not erase or swap, a blob or a certificate.
    /// А-75: the relay keeps and tells no write times, and lists in name order.
    #[test]
    fn relay_keeps_no_write_times() {
        let d = std::env::temp_dir().join(format!("zbond-webgate-a75-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("b")).unwrap();
        let req = |m: &str, q: &str, b: &[u8]| Req {
            method: m.into(),
            path: String::new(),
            query: q.into(),
            headers: vec![],
            body: b.to_vec(),
        };
        let one = zbond_chat::ub::wrap(zbond_chat::ub::Kind::Envelope, b"an envelope");
        let two = zbond_chat::ub::wrap(zbond_chat::ub::Kind::Handshake, b"a handshake");
        let name = |b: &[u8]| format!("{}.bin", blake3::hash(b).to_hex());
        // two blobs, the one whose name comes last written first: the listing follows the names, not the writes
        let (lo, hi) = if name(&one) < name(&two) {
            (one, two)
        } else {
            (two, one)
        };
        assert_eq!(
            relay(&d, "write", &req("PUT", "p=b/a.tmp", b"1")).status,
            200
        );
        assert_eq!(
            relay(&d, "write", &req("PUT", &format!("p=b/{}", name(&hi)), &hi)).status,
            200
        );
        assert_eq!(
            relay(&d, "write", &req("PUT", &format!("p=b/{}", name(&lo)), &lo)).status,
            200
        );
        for f in [
            d.join("b/a.tmp"),
            d.join("b").join(name(&hi)),
            d.join("b").join(name(&lo)),
        ] {
            let m = std::fs::metadata(&f).unwrap().modified().unwrap();
            assert_eq!(m, std::time::UNIX_EPOCH, "{f:?} keeps its write time");
        }
        let st: serde_json::Value =
            serde_json::from_slice(&relay(&d, "stat", &req("GET", "p=b/a.tmp", b"")).body).unwrap();
        assert_eq!(st["mtime"], 0);
        let ls: serde_json::Value =
            serde_json::from_slice(&relay(&d, "list", &req("GET", "p=b", b"")).body).unwrap();
        assert_eq!(ls[0]["name"], name(&lo));
        assert_eq!(ls[1]["name"], name(&hi));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// А-73: a sealed directory cannot be moved away or replaced whole, and a sealed name cannot be squatted by a
    /// directory; requests that dribble in or carry two lengths are refused; no dotfiles from the static directory.
    #[test]
    fn sealed_dirs_cannot_be_swapped_or_squatted() {
        let d = std::env::temp_dir().join(format!("zbond-webgate-a73-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::write(d.join("b").join("aa.bin"), b"c").unwrap();
        let req = |m: &str, q: &str| Req {
            method: m.into(),
            path: String::new(),
            query: q.into(),
            headers: vec![],
            body: vec![],
        };
        let st = |op: &str, q: &str| relay(&d, op, &req("POST", q)).status;
        assert_eq!(st("rename", "from=b&to=b/gone"), 403, "the whole blob dir");
        assert_eq!(
            st("mkdir", "p=b"),
            409,
            "the sealed dir itself: already there"
        );
        // a directory from outside (`from=x&to=b`, `from=x&to=b/sub`): there is no outside any more, so such a
        // request is 404 like every other name beyond `b/` (А-111, `outside_the_blob_folder_nothing_is_served`)
        assert_eq!(st("rename", "from=x&to=b"), 404);
        assert_eq!(st("rename", "from=x&to=b/sub"), 404);
        let squat = format!("p=b/{}.bin", "b".repeat(64));
        assert_eq!(st("mkdir", &squat), 403, "a dir under a sealed name");
        assert_eq!(st("mkdir", "p=b/sub"), 403);
        assert_eq!(st("mkdir", "p=x/sub"), 404, "no other folder is made");
        assert!(d.join("b").join("aa.bin").exists());
        let _ = std::fs::remove_dir_all(&d);
        // two lengths, or a length that is not plain digits
        let rq = |h: &str| {
            read_request(&mut std::io::Cursor::new(
                format!("PUT /x HTTP/1.1\r\n{h}\r\n\r\nab").into_bytes(),
            ))
        };
        assert_eq!(
            rq("Content-Length: 2\r\nContent-Length: 1").err(),
            Some(400)
        );
        assert_eq!(rq("Content-Length: +2").err(), Some(400));
        assert_eq!(
            rq("Content-Length: 2").map(|r| r.body).ok(),
            Some(b"ab".to_vec())
        );
        // dotfiles
        let s = std::env::temp_dir().join(format!("zbond-webgate-a73s-{}", std::process::id()));
        std::fs::create_dir_all(s.join(".git")).unwrap();
        std::fs::write(s.join(".git").join("config"), b"secret").unwrap();
        std::fs::write(s.join(".env"), b"secret").unwrap();
        let get = |p: &str| Req {
            method: "GET".into(),
            path: p.into(),
            query: String::new(),
            headers: vec![],
            body: vec![],
        };
        assert_eq!(static_file(&s, &get("/.env")).status, 404);
        assert_eq!(static_file(&s, &get("/.git/config")).status, 404);
        let _ = std::fs::remove_dir_all(&s);
    }

    /// А-111: over HTTP the relay is the blob folder and nothing else. Until 19.12 every plain name outside `b/`
    /// went to the folder on disk as it was, with no account: a report put a file at the relay root, made folders,
    /// renamed one file over another (which replaced the second and removed the first) and moved a whole folder,
    /// so whatever a client might have kept next to `b/` was anyone's to swap. Now nothing outside `b/` is read,
    /// listed, made, moved or removed, including what earlier reports left behind; `b/` works as before.
    #[test]
    fn outside_the_blob_folder_nothing_is_served() {
        let d = std::env::temp_dir().join(format!("zbond-webgate-a111-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        // the report's proof of concept, as it left the folder
        std::fs::create_dir_all(d.join("b")).unwrap();
        std::fs::create_dir_all(d.join("i1107_test").join("sub1")).unwrap();
        std::fs::write(d.join("I1107_ROOT_TEST.txt"), b"root-level-test").unwrap();
        std::fs::write(d.join("i1107_test").join("a.bin"), b"AAAA-original").unwrap();
        std::fs::write(d.join("i1107_test").join("b.bin"), b"BBBB-original").unwrap();
        let req = |m: &str, q: &str| Req {
            method: m.into(),
            path: String::new(),
            query: q.into(),
            headers: vec![],
            body: b"changed".to_vec(),
        };
        let st = |op: &str, m: &str, q: &str| relay(&d, op, &req(m, q)).status;
        for (op, m, q) in [
            // 1) a file anywhere but `b/`
            ("write", "PUT", "p=I1107_ROOT_TEST.txt"),
            ("write", "PUT", "p=i1107_test/b.bin"),
            ("write", "PUT", "p=i1107_test2/a.bin"),
            ("mkdir", "POST", "p=i1107_test2"),
            ("mkdir", "POST", "p=i1107_test/sub2"),
            ("mkdir", "POST", "p=B"),
            // 2) a rename over a name: the replace, and with it the remove
            (
                "rename",
                "POST",
                "from=i1107_test/a.bin&to=i1107_test/b.bin",
            ),
            ("rename", "POST", "from=i1107_test&to=i1107_test2"),
            (
                "rename",
                "POST",
                "from=I1107_ROOT_TEST.txt&to=i1107_test/b.bin",
            ),
            ("unlink", "POST", "p=I1107_ROOT_TEST.txt"),
            ("unlink", "POST", "p=i1107_test/a.bin"),
            // across the edge, both ways
            ("rename", "POST", "from=i1107_test/a.bin&to=b/x.tmp"),
            ("rename", "POST", "from=b/x.tmp&to=i1107_test/a.bin"),
            ("rename", "POST", "from=b&to=i1107_test2"),
            // 3) what is there is not served either
            ("read", "GET", "p=I1107_ROOT_TEST.txt"),
            ("read", "GET", "p=i1107_test/b.bin"),
            ("stat", "GET", "p=I1107_ROOT_TEST.txt"),
            ("stat", "GET", "p=i1107_test"),
            ("list", "GET", "p=/"),
            ("list", "GET", "p="),
            ("list", "GET", "p=i1107_test"),
            // names that only look like the blob folder
            ("write", "PUT", "p=B/x.tmp"),
            ("write", "PUT", "p=bb/x.tmp"),
            ("write", "PUT", "p=b./x.tmp"),
            ("stat", "GET", "p=B"),
        ] {
            assert_eq!(st(op, m, q), 404, "{op} {q}");
        }
        // the folder is as the report left it
        assert_eq!(
            std::fs::read(d.join("I1107_ROOT_TEST.txt")).unwrap(),
            b"root-level-test"
        );
        assert_eq!(
            std::fs::read(d.join("i1107_test").join("a.bin")).unwrap(),
            b"AAAA-original"
        );
        assert_eq!(
            std::fs::read(d.join("i1107_test").join("b.bin")).unwrap(),
            b"BBBB-original"
        );
        assert_eq!(
            std::fs::read_dir(&d).unwrap().count(),
            3,
            "only `b` and what the report left"
        );
        assert_eq!(std::fs::read_dir(d.join("i1107_test")).unwrap().count(), 3);
        // the blob folder as before
        assert_eq!(st("write", "PUT", "p=b/a.tmp"), 200);
        assert_eq!(st("rename", "POST", "from=b/a.tmp&to=b/b.tmp"), 200);
        assert_eq!(st("stat", "GET", "p=b/b.tmp"), 200);
        assert_eq!(st("list", "GET", "p=b"), 200);
        assert_eq!(
            st("read", "GET", "p=b"),
            400,
            "a folder is not read, as before"
        );
        assert_eq!(st("unlink", "POST", "p=b/b.tmp"), 200);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sealed_files_cannot_be_erased_or_swapped() {
        let d = std::env::temp_dir().join(format!("zbond-webgate-seal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("b")).unwrap();
        let req = |m: &str, q: &str, body: &[u8]| Req {
            method: m.into(),
            path: String::new(),
            query: q.into(),
            headers: vec![],
            body: body.to_vec(),
        };
        let st = |op: &str, m: &str, q: &str, b: &[u8]| relay(&d, op, &req(m, q, b)).status;
        let good = &zbond_chat::ub::wrap(zbond_chat::ub::Kind::Envelope, b"an envelope")[..];
        let n = format!("{}.bin", blake3::hash(good).to_hex());
        let p = format!("p=b/{n}");
        // write_atomic: stage, then rename onto the name its hash gives
        assert_eq!(st("write", "PUT", "p=b/x.tmp", good), 200);
        assert_eq!(
            st("rename", "POST", &format!("from=b/x.tmp&to=b/{n}"), b""),
            200
        );
        assert_eq!(relay(&d, "read", &req("GET", &p, b"")).body, good);
        assert_eq!(
            st("stat", "GET", "p=b/x.tmp", b""),
            404,
            "the staging file is gone"
        );
        // the same bytes again: fine (two clients, a replay); the staging file is cleaned up
        assert_eq!(st("write", "PUT", &p, good), 200);
        assert_eq!(st("write", "PUT", "p=b/y.tmp", good), 200);
        assert_eq!(
            st("rename", "POST", &format!("from=b/y.tmp&to=b/{n}"), b""),
            200
        );
        assert_eq!(st("stat", "GET", "p=b/y.tmp", b""), 404);
        // Mallory: overwrite with junk, stage junk and rename it over, unlink, rename the blob away
        assert_eq!(st("write", "PUT", &p, b"junk"), 403);
        assert_eq!(st("write", "PUT", "p=b/z.tmp", b"junk"), 200);
        assert_eq!(
            st("rename", "POST", &format!("from=b/z.tmp&to=b/{n}"), b""),
            403
        );
        assert_eq!(st("unlink", "POST", &p, b""), 403);
        assert_eq!(
            st("rename", "POST", &format!("from=b/{n}&to=b/w.tmp"), b""),
            403
        );
        assert_eq!(
            relay(&d, "read", &req("GET", &p, b"")).body,
            good,
            "untouched"
        );
        // UB-1: a well-formed blob of junk under its own hash is accepted (clients drop it), and is then sealed too
        let junk = zbond_chat::ub::wrap(zbond_chat::ub::Kind::Cert, b"junk");
        let j = format!("{}.bin", blake3::hash(&junk).to_hex());
        assert_eq!(st("write", "PUT", &format!("p=b/{j}"), &junk), 200);
        assert_eq!(st("unlink", "POST", &format!("p=b/{j}"), b""), 403);
        // bytes that are not a UB-1 blob (another size, an unknown kind) are refused even under their own hash
        let j = format!("{}.bin", blake3::hash(b"junk").to_hex());
        assert_eq!(st("write", "PUT", &format!("p=b/{j}"), b"junk"), 403);
        let mut odd = junk.clone();
        odd[0] = 9;
        let j = format!("{}.bin", blake3::hash(&odd).to_hex());
        assert_eq!(st("write", "PUT", &format!("p=b/{j}"), &odd), 403);
        assert_eq!(
            st("unlink", "POST", "p=b/z.tmp", b""),
            200,
            "staging files stay removable"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn requests() {
        let raw = b"PUT /relay/write?p=a HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\n\r\nabc";
        let r = read_request(&mut &raw[..]).unwrap();
        assert_eq!(
            (
                r.method.as_str(),
                r.path.as_str(),
                r.param("p").as_deref(),
                &r.body[..]
            ),
            ("PUT", "/relay/write", Some("a"), &b"abc"[..])
        );
        let chunked = b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert_eq!(read_request(&mut &chunked[..]).unwrap_err(), 501);
        let big = format!("PUT / HTTP/1.1\r\nContent-Length: {}\r\n\r\n", MAX_BODY + 1);
        assert_eq!(read_request(&mut big.as_bytes()).unwrap_err(), 413);
        assert_eq!(pct_decode("a%2Fb%zz"), "a/b%zz");
    }

    #[test]
    fn keep_alive_is_the_default_and_told_apart() {
        let one = |head: &str| read_request_ex(&mut head.as_bytes()).unwrap().1;
        assert!(one("GET / HTTP/1.1\r\nHost: x\r\n\r\n"), "HTTP/1.1 default");
        assert!(!one("GET / HTTP/1.1\r\nConnection: close\r\n\r\n"));
        assert!(!one("GET / HTTP/1.0\r\n\r\n"), "HTTP/1.0 closes by default");
        assert!(one("GET / HTTP/1.0\r\nConnection: keep-alive\r\n\r\n"));
        // an idle keep-alive connection the client gave up on is not an error: the server just closes
        assert_eq!(read_request_ex(&mut &b""[..]).unwrap_err(), EOF);
        assert_eq!(read_request_ex(&mut &b"GET"[..]).unwrap_err(), 400);
    }

    #[test]
    fn a_static_file_is_revalidated_not_stored() {
        let d = std::env::temp_dir().join(format!("zbond-static-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("app.js"), b"console.log(1)").unwrap();
        let req = |inm: Option<&str>| Req {
            method: "GET".into(),
            path: "/app.js".into(),
            query: String::new(),
            headers: inm
                .map(|v| vec![("if-none-match".to_string(), v.to_string())])
                .unwrap_or_default(),
            body: vec![],
        };
        let a = static_file(&d, &req(None));
        assert_eq!(a.status, 200);
        assert_eq!(a.body, b"console.log(1)");
        let h = |r: &Resp, k: &str| {
            r.headers
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(h(&a, "Cache-Control").as_deref(), Some("no-cache"));
        let etag = h(&a, "ETag").unwrap();
        assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag}");
        // the browser asks again and gets the tag back: no body, no disk read even
        let b = static_file(&d, &req(Some(&etag)));
        assert_eq!(b.status, 304);
        assert!(b.body.is_empty());
        assert_eq!(h(&b, "ETag").as_deref(), Some(etag.as_str()));
        // a weak tag and a list are compared alike
        let weak = format!("W/{etag}");
        let c = static_file(&d, &req(Some(&weak)));
        assert_eq!(c.status, 304);
        let d2 = static_file(&d, &req(Some("\"nope\", ")));
        assert_eq!(d2.status, 200, "a tag that does not match: the file itself");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// What a browser gets: the relay, the node and lightwalletd are never stored; a page's files are; and a
    /// connection is not closed after every answer.
    #[test]
    fn headers_say_what_may_be_kept() {
        let out = |r: &Resp| {
            let mut v = Vec::new();
            write_response_keep(&mut v, r, &[], false).unwrap();
            String::from_utf8_lossy(&v).to_string()
        };
        let secret = out(&Resp::text(200, "blob"));
        assert!(secret.contains("Cache-Control: no-store\r\n"), "{secret}");
        assert!(!secret.contains("Connection: close"), "{secret}");
        let mut static_ = Resp::new(200, "application/wasm", vec![0; 4]);
        static_.headers.push(("Cache-Control", "no-cache".into()));
        static_.headers.push(("ETag", "\"1-2\"".into()));
        let s = out(&static_);
        assert!(s.contains("Cache-Control: no-cache\r\n"), "{s}");
        assert!(!s.contains("no-store"), "{s}");
        let mut closed = Vec::new();
        write_response_keep(&mut closed, &Resp::text(200, "x"), &[], true).unwrap();
        assert!(String::from_utf8_lossy(&closed).contains("Connection: close\r\n"));
    }
}
