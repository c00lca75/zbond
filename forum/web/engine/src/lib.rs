//! `zbondd-web` (D-88, `docs/architecture/55-web-only-client.md`): the zbondd daemon itself, compiled to `wasm32-wasip1`
//! and run in a browser Worker. Nothing here re-implements zbondd: the same [`zbondd::Daemon::handle`] answers every
//! `/api/*` request, the same [`zbondd::cli`] builds it from the same command line and runs the trusted-window commands.
//!
//! What differs is only the outside (the Worker, `web/runtime/`):
//! - files: WASI over an in-memory tree; `/home` is kept encrypted in IndexedDB, `/relay` is the shared relay over HTTP;
//! - network: `zbond-host` (node proxy, gRPC-web to lightwalletd);
//! - transport: requests come as messages from the page instead of TCP. The engine adds the headers a same-origin
//!   browser request to `127.0.0.1:<port>` carries (Host, Origin, Sec-Fetch-Site, Content-Type), so the daemon's
//!   guard and pairing run unchanged; the page's token goes in `Authorization` exactly as natively;
//! - the trusted window: a separate page that shows the console output (stderr) and sends console lines.
//!
//! ABI (all strings UTF-8 JSON or text; results are kept until [`zbond_take`]):
//! `zbond_alloc(n) → ptr`, `zbond_free(ptr, n)`, `zbond_start(argv_json) → n`, `zbond_http(req_json) → n`,
//! `zbond_console(line) → n`, `zbond_init(seed_hex) → n`, `zbond_kdf(salt32 ‖ password) → n`, `zbond_take(buf)`.

use std::cell::RefCell;

use serde_json::{json, Value};
use zbondd::http::Request;
use zbondd::{cli, Daemon};

thread_local! {
    static D: RefCell<Option<Daemon>> = const { RefCell::new(None) };
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn keep(b: Vec<u8>) -> u32 {
    let n = b.len() as u32;
    OUT.with(|o| *o.borrow_mut() = b);
    n
}

/// # Safety
/// Called by the host with a length it then writes into.
#[no_mangle]
pub extern "C" fn zbond_alloc(n: usize) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(n.max(1));
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// # Safety
/// `p`, `n` from [`zbond_alloc`].
#[no_mangle]
pub unsafe extern "C" fn zbond_free(p: *mut u8, n: usize) {
    drop(Vec::from_raw_parts(p, 0, n.max(1)));
}

/// # Safety
/// `buf` has room for the length the last call returned.
#[no_mangle]
pub unsafe extern "C" fn zbond_take(buf: *mut u8) {
    OUT.with(|o| {
        let o = o.borrow();
        std::ptr::copy_nonoverlapping(o.as_ptr(), buf, o.len());
    });
}

unsafe fn input(p: *const u8, n: usize) -> &'static [u8] {
    std::slice::from_raw_parts(p, n)
}

/// `argv` = JSON array of the command line (`["zbondd", "--home", "/home", …]`). Prints the banner to stderr (the trusted
/// window) and returns `{ok, pair, port}`; `pair` = the one-time code the page uses for `/api/pair`.
///
/// # Safety
/// `p`, `n` = a buffer the host filled.
#[no_mangle]
pub unsafe extern "C" fn zbond_start(p: *const u8, n: usize) -> u32 {
    let args: Vec<String> = match serde_json::from_slice(input(p, n)) {
        Ok(a) => a,
        Err(_) => {
            return keep(
                json!({"ok": false, "error": "argv: JSON array"})
                    .to_string()
                    .into_bytes(),
            )
        }
    };
    if D.with(|d| d.borrow().is_some()) {
        return keep(
            json!({"ok": false, "error": "already started"})
                .to_string()
                .into_bytes(),
        );
    }
    let out = match cli::build(&args) {
        Err((code, e)) => {
            eprintln!("{e}");
            json!({"ok": false, "code": code, "error": e})
        }
        Ok((d, home)) => {
            let link = d.new_pairing();
            let code = link.rsplit("#pair=").next().unwrap_or("").to_string();
            eprintln!(
                "{}",
                cli::banner(
                    &d,
                    &home,
                    "this browser tab (the page pairs itself; type `pair` here for a new code)"
                )
            );
            let port = d.port;
            D.with(|x| *x.borrow_mut() = Some(d));
            json!({"ok": true, "pair": code, "port": port})
        }
    };
    keep(out.to_string().into_bytes())
}

/// One request from the page: `{method, path, query, auth, body}` (`body` a string, `auth` the bearer token or
/// null). Returns `{status, content_type, body}`.
///
/// # Safety
/// `p`, `n` = a buffer the host filled.
#[no_mangle]
pub unsafe extern "C" fn zbond_http(p: *const u8, n: usize) -> u32 {
    let r: Value = serde_json::from_slice(input(p, n)).unwrap_or(Value::Null);
    let out = D.with(|d| {
        let d = d.borrow();
        let Some(d) = d.as_ref() else {
            return json!({"status": 503, "content_type": "application/json", "body": "{\"error\":\"zbondd not started\"}"});
        };
        let resp = d.handle(&request(d.port, &r));
        json!({
            "status": resp.status,
            "content_type": resp.content_type,
            "body": String::from_utf8_lossy(&resp.body),
        })
    });
    keep(out.to_string().into_bytes())
}

/// The headers a same-origin `fetch` from `http://127.0.0.1:<port>/` carries; the method, path, query, token and body
/// are the page's own. The daemon's guard checks them as for any browser request.
fn request(port: u16, r: &Value) -> Request {
    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
    let method = s("method");
    let host = format!("127.0.0.1:{port}");
    let mut headers = vec![
        ("host".to_string(), host.clone()),
        ("sec-fetch-site".to_string(), "same-origin".to_string()),
    ];
    if method == "POST" {
        headers.push(("origin".to_string(), format!("http://{host}")));
        headers.push(("content-type".to_string(), "application/json".to_string()));
    }
    if let Some(t) = r["auth"].as_str() {
        headers.push(("authorization".to_string(), format!("Bearer {t}")));
    }
    Request {
        method,
        path: s("path"),
        query: s("query"),
        headers,
        body: s("body").into_bytes(),
    }
}

/// One line typed in the trusted window (`y 3`, `n 3`, `pair`). Prints the answer to stderr like the native console
/// and returns it.
///
/// # Safety
/// `p`, `n` = a buffer the host filled.
#[no_mangle]
pub unsafe extern "C" fn zbond_console(p: *const u8, n: usize) -> u32 {
    let line = String::from_utf8_lossy(input(p, n)).into_owned();
    let out = D.with(|d| match d.borrow().as_ref() {
        None => Some("zbondd not started".to_string()),
        Some(d) => cli::console(d, &line),
    });
    if let Some(o) = &out {
        eprintln!("{o}");
    }
    keep(out.unwrap_or_default().into_bytes())
}

/// `zbond-chat init` of the web build: creates the identity in `/home` (seed) and publishes its KEM address to `/relay`,
/// the same function the native CLI runs. Input: empty (new random seed) or 64 hex (restore an exported seed).
/// Returns `{ok, id}`; the seed itself stays in `/home/seed` (the trusted window reads it for the backup).
///
/// # Safety
/// `p`, `n` = a buffer the host filled.
#[no_mangle]
pub unsafe extern "C" fn zbond_init(p: *const u8, n: usize) -> u32 {
    let s = String::from_utf8_lossy(input(p, n)).trim().to_string();
    let seed = if s.is_empty() {
        Ok(None)
    } else {
        zbond_chat::hex32(&s).map(Some)
    };
    let out = match seed.and_then(|seed| {
        zbond_chat::init(
            std::path::Path::new("/home"),
            std::path::Path::new("/relay"),
            seed,
        )
    }) {
        Ok(id) => json!({"ok": true, "id": hex::encode(id)}),
        Err(e) => json!({"ok": false, "error": e}),
    };
    keep(out.to_string().into_bytes())
}

/// Argon2id (m = 64 MiB, t = 3, p = 1, RFC 9106 second recommended set) of the password: the 32-byte key that
/// encrypts the home at rest. Input `salt (32 bytes) ‖ password`; output 32 bytes, or empty on error.
///
/// # Safety
/// `p`, `n` = a buffer the host filled.
#[no_mangle]
pub unsafe extern "C" fn zbond_kdf(p: *const u8, n: usize) -> u32 {
    let b = input(p, n);
    if b.len() < 32 {
        return keep(vec![]);
    }
    let (salt, pw) = b.split_at(32);
    let mut out = [0u8; 32];
    let ok = argon2::Params::new(64 * 1024, 3, 1, Some(32))
        .map(|pr| argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, pr))
        .and_then(|a| a.hash_password_into(pw, salt, &mut out))
        .is_ok();
    keep(if ok { out.to_vec() } else { vec![] })
}
