//! FE-1 §8b: the read-only node proxy `GET /api/chain`. A fake node on loopback records what zbondd sends it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use zbondd::http::Request;
use zbondd::node::{parse_node_url, NodeCfg, MAX_RESPONSE};
use zbondd::Daemon;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zbondd-proxy-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const PORT: u16 = 18797;

fn req(method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Request {
    Request {
        method: method.into(),
        path: path.split('?').next().unwrap().into(),
        query: path
            .split_once('?')
            .map(|x| x.1.to_string())
            .unwrap_or_default(),
        headers: headers
            .iter()
            .map(|(k, v)| (k.to_ascii_lowercase(), v.to_string()))
            .collect(),
        body: body.to_vec(),
    }
}

/// What the fake node does after it has read a request.
type Reply = Arc<dyn Fn(&mut TcpStream) + Send + Sync>;

/// Fake node on 127.0.0.1:<random>: records every request head it receives, then runs `reply`.
fn fake_node(reply: Reply) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(vec![]));
    let s2 = Arc::clone(&seen);
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let (seen, reply) = (Arc::clone(&s2), Arc::clone(&reply));
            std::thread::spawn(move || {
                c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut buf = vec![];
                let mut b = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut b) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&b[..n]),
                    }
                }
                seen.lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf).to_string());
                reply(&mut c);
            });
        }
    });
    (port, seen)
}

fn json_reply(body: &'static str) -> Reply {
    Arc::new(move |c: &mut TcpStream| {
        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    })
}

struct Ui {
    d: Daemon,
    token: Option<String>,
    host: String,
}

impl Ui {
    fn new(name: &str, node: Option<NodeCfg>) -> Ui {
        let root = tmp(name);
        let relay = root.join("relay");
        zbond_chat::init(&root.join("me"), &relay, Some([7; 32])).unwrap();
        let mut d = Daemon::new(&root.join("me"), &relay, PORT).unwrap();
        if let Some(n) = node {
            d = d.with_node(n).unwrap();
        }
        let mut u = Ui {
            d,
            token: None,
            host: format!("127.0.0.1:{PORT}"),
        };
        let url = u.d.new_pairing();
        let code = url.split("#pair=").nth(1).unwrap().to_string();
        let (st, v) = u.call("POST", "/api/pair", Some(json!({ "code": code })), &[]);
        assert_eq!(st, 200, "{v}");
        u.token = Some(v["token"].as_str().unwrap().to_string());
        u
    }
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        extra: &[(&str, &str)],
    ) -> (u16, Value) {
        let origin = format!("http://{}", self.host);
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let mut h: Vec<(&str, &str)> =
            vec![("Host", &self.host), ("Sec-Fetch-Site", "same-origin")];
        if method == "POST" {
            h.push(("Origin", &origin));
            h.push(("Content-Type", "application/json"));
        }
        if let Some(a) = &auth {
            h.push(("Authorization", a));
        }
        h.extend_from_slice(extra);
        let b = body
            .map(|v| serde_json::to_vec(&v).unwrap())
            .unwrap_or_default();
        let r = self.d.handle(&req(method, path, &h, &b));
        (
            r.status,
            serde_json::from_slice(&r.body).unwrap_or(Value::Null),
        )
    }
    fn get(&self, path: &str) -> (u16, Value) {
        self.call("GET", path, None, &[])
    }
}

const STATUS: &str =
    r#"{"height":12,"network":"devnet","members":[{"id":"ab","nick":"al\u202eice"}]}"#;

#[test]
fn no_node_configured_is_503_and_info_says_so() {
    let u = Ui::new("nonode", None);
    let (st, v) = u.get("/api/chain?path=/status");
    assert_eq!(st, 503);
    assert_eq!(v["error"], "no node configured");
    let (_, i) = u.get("/api/info");
    assert!(i["node"].is_null() && i["node_url"].is_null());
}

#[test]
fn forwards_allowlisted_get_and_reveals_hidden_characters() {
    let (port, seen) = fake_node(json_reply(STATUS));
    let u = Ui::new("ok", Some(NodeCfg::new(port)));
    let (st, v) = u.get("/api/chain?path=/status");
    assert_eq!(st, 200, "{v}");
    assert_eq!(v["height"], 12);
    // the node can put bidi controls in a nick: zbondd reveals them before the UI sees the string
    assert_eq!(v["members"][0]["nick"], "al⟦U+202E⟧ice");
    let (_, i) = u.get("/api/info");
    assert_eq!(i["node"], format!("127.0.0.1:{port}"));
    for (q, target) in [
        ("path=%2Fblock&h=3", "/block?h=3"),
        (
            "path=/block-list&before=40&limit=25",
            "/block-list?before=40&limit=25",
        ),
        ("path=/block-list", "/block-list"),
        (
            "path=/find-block&prefix=00ab12",
            "/find-block?prefix=00ab12",
        ),
    ] {
        assert_eq!(u.get(&format!("/api/chain?{q}")).0, 200, "{q}");
        let last = seen.lock().unwrap().last().unwrap().clone();
        assert!(
            last.starts_with(&format!("GET {target} HTTP/1.1\r\n")),
            "{q}: {last}"
        );
    }
}

#[test]
fn rejects_paths_keys_and_values_outside_the_allowlist_without_contacting_the_node() {
    let (port, seen) = fake_node(json_reply(STATUS));
    let u = Ui::new("allow", Some(NodeCfg::new(port)));
    for q in [
        // paths outside the allowlist (writes, mock wallet, raw blocks, traversal, absolute URLs)
        "path=/submit",
        "path=/zc/pay",
        "path=/zc/mine",
        "path=/zc/treasury-spend",
        "path=/blocks",
        "path=/genesis",
        "path=/msg&id=00",
        "path=/",
        "path=",
        "path=/status/",
        "path=/status/../submit",
        "path=//127.0.0.1:1/status",
        "path=http://example.com/status",
        "path=%2Fsubmit",
        "h=1",
        // unknown keys, and keys of another route
        "path=/status&x=1",
        "path=/status&from=1",
        "path=/status&h=1",
        "path=/block&h=1&prefix=abcdef",
        "path=/find-block&prefix=abcdef&limit=1",
        // bad values
        "path=/block",
        "path=/block&h=",
        "path=/block&h=-1",
        "path=/block&h=0x10",
        "path=/block&h=1e3",
        "path=/block&h=12345678901234567890",
        "path=/block&h=1%26path=/submit",
        "path=/block-list&limit=0",
        "path=/block-list&limit=101",
        "path=/block-list&before=a",
        "path=/find-block&prefix=abc",
        "path=/find-block&prefix=ABCDEF",
        "path=/find-block&prefix=zzzzzz",
        "path=/find-block&prefix=abcdef%0d%0a",
        // duplicates and malformed pieces
        "path=/block&h=1&h=2",
        "path=/status&path=/submit",
        "path=/status&",
        "path=/status&&h=1",
        "path",
    ] {
        let (st, v) = u.get(&format!("/api/chain?{q}"));
        assert_eq!(st, 400, "{q}: {v}");
    }
    assert!(
        seen.lock().unwrap().is_empty(),
        "the node must not be contacted for a rejected request"
    );
}

#[test]
fn requires_the_token_and_the_guard_and_is_get_only() {
    let (port, seen) = fake_node(json_reply(STATUS));
    let u = Ui::new("guard", Some(NodeCfg::new(port)));
    let host = format!("127.0.0.1:{PORT}");
    // no token
    let r = u.d.handle(&req(
        "GET",
        "/api/chain?path=/status",
        &[("Host", &host), ("Sec-Fetch-Site", "same-origin")],
        b"",
    ));
    assert_eq!(r.status, 401);
    // wrong token
    let bad = format!("Bearer {}", "00".repeat(32));
    let r = u.d.handle(&req(
        "GET",
        "/api/chain?path=/status",
        &[("Host", &host), ("Authorization", &bad)],
        b"",
    ));
    assert_eq!(r.status, 401);
    // with the token, but from another site / origin / Host
    let tok = format!("Bearer {}", u.token.as_ref().unwrap());
    let r = u.d.handle(&req(
        "GET",
        "/api/chain?path=/status",
        &[
            ("Host", &host),
            ("Authorization", &tok),
            ("Sec-Fetch-Site", "cross-site"),
        ],
        b"",
    ));
    assert_eq!(r.status, 403);
    let r = u.d.handle(&req(
        "GET",
        "/api/chain?path=/status",
        &[
            ("Host", &host),
            ("Authorization", &tok),
            ("Origin", "http://evil.example"),
        ],
        b"",
    ));
    assert_eq!(r.status, 403);
    let r = u.d.handle(&req(
        "GET",
        "/api/chain?path=/status",
        &[("Host", "evil.example:18797"), ("Authorization", &tok)],
        b"",
    ));
    assert_eq!(r.status, 421);
    // POST is never forwarded
    assert_eq!(
        u.call("POST", "/api/chain?path=/status", Some(json!({})), &[])
            .0,
        405
    );
    assert_eq!(
        u.call(
            "POST",
            "/api/chain?path=/submit",
            Some(json!({ "env": "00" })),
            &[]
        )
        .0,
        405
    );
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn forwards_no_browser_headers() {
    let (port, seen) = fake_node(json_reply(STATUS));
    let u = Ui::new("headers", Some(NodeCfg::new(port)));
    let extra = [
        ("Cookie", "session=SECRET-COOKIE"),
        ("User-Agent", "Mozilla/5.0 BrowserUA"),
        ("Referer", "http://127.0.0.1:18797/#/overview"),
        ("Accept-Language", "ru-RU"),
        ("X-Forwarded-For", "10.0.0.1"),
        ("Origin", "http://127.0.0.1:18797"),
    ];
    let (st, _) = u.call("GET", "/api/chain?path=/block&h=3", None, &extra);
    assert_eq!(st, 200);
    let sent = seen.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    // byte-exact: nothing from the browser request (no token, cookie, UA, origin, referer …)
    assert_eq!(sent[0], format!("GET /block?h=3 HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"));
    let tok = u.token.as_ref().unwrap();
    for leak in [
        tok.as_str(),
        "Authorization",
        "SECRET-COOKIE",
        "Mozilla",
        "Referer",
        "ru-RU",
        "X-Forwarded",
        "Origin",
        "Sec-Fetch",
    ] {
        assert!(!sent[0].contains(leak), "forwarded {leak}");
    }
}

#[test]
fn non_json_redirect_error_and_unreachable_are_502() {
    let html: Reply = Arc::new(|c: &mut TcpStream| {
        let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 27\r\n\r\n<script>alert(1)</script>!!");
    });
    let (port, _) = fake_node(html);
    let u = Ui::new("html", Some(NodeCfg::new(port)));
    let (st, v) = u.get("/api/chain?path=/status");
    assert_eq!(st, 502);
    assert!(v["error"].as_str().unwrap().contains("not JSON"), "{v}");

    let redirect: Reply = Arc::new(|c: &mut TcpStream| {
        let _ = c.write_all(
            b"HTTP/1.1 302 Found\r\nLocation: http://evil.example/\r\nContent-Length: 2\r\n\r\n{}",
        );
    });
    let (port, seen) = fake_node(redirect);
    let u = Ui::new("redirect", Some(NodeCfg::new(port)));
    assert_eq!(u.get("/api/chain?path=/status").0, 502);
    assert_eq!(seen.lock().unwrap().len(), 1, "a redirect is not followed");

    let chunked: Reply = Arc::new(|c: &mut TcpStream| {
        let _ = c.write_all(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
        );
    });
    let (port, _) = fake_node(chunked);
    assert_eq!(
        Ui::new("chunked", Some(NodeCfg::new(port)))
            .get("/api/chain?path=/status")
            .0,
        502
    );

    let notfound: Reply = Arc::new(|c: &mut TcpStream| {
        let body = r#"{"error":"no block\u202e here"}"#;
        let _ = write!(
            c,
            "HTTP/1.1 404 Not Found\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
    });
    let (port, _) = fake_node(notfound);
    let (st, v) = Ui::new("404", Some(NodeCfg::new(port))).get("/api/chain?path=/block&h=999");
    assert_eq!(st, 502);
    let e = v["error"].as_str().unwrap();
    assert!(
        e.contains("HTTP 404") && e.contains("⟦U+202E⟧") && !e.contains('\u{202e}'),
        "{e}"
    );

    // nothing listens on the port
    let free = TcpListener::bind(("127.0.0.1", 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let st = Ui::new("down", Some(NodeCfg::new(free)))
        .get("/api/chain?path=/status")
        .0;
    // Windows retries a refused connect for about 2 s, past the 1 s connect timeout: "down" may surface as 504 there.
    if cfg!(windows) {
        assert!(st == 502 || st == 504, "{st}");
    } else {
        assert_eq!(st, 502);
    }
}

#[test]
fn oversized_response_is_502() {
    let big: Reply = Arc::new(|c: &mut TcpStream| {
        let n = MAX_RESPONSE + 1024;
        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n\"", n);
        let chunk = vec![b'a'; 64 * 1024];
        let mut sent = 0;
        while sent < n {
            if c.write_all(&chunk).is_err() {
                break;
            }
            sent += chunk.len();
        }
    });
    let (port, _) = fake_node(big);
    let u = Ui::new("big", Some(NodeCfg::new(port)));
    let (st, v) = u.get("/api/chain?path=/status");
    assert_eq!(st, 502);
    assert!(v["error"].as_str().unwrap().contains("larger than"), "{v}");
}

#[test]
fn slow_or_dripping_node_times_out() {
    let cfg = |port| NodeCfg {
        port,
        deadline: Duration::from_millis(400),
        prefix: "",
    };
    let silent: Reply = Arc::new(|_c: &mut TcpStream| std::thread::sleep(Duration::from_secs(3)));
    let (port, _) = fake_node(silent);
    let u = Ui::new("slow", Some(cfg(port)));
    let t = Instant::now();
    let (st, v) = u.get("/api/chain?path=/status");
    assert_eq!(st, 504, "{v}");
    assert!(
        t.elapsed() < Duration::from_millis(1500),
        "{:?}",
        t.elapsed()
    );

    // a byte every 100 ms never trips a per-read timeout, only the overall deadline
    let drip: Reply = Arc::new(|c: &mut TcpStream| {
        for b in b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nX-Pad: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n\r\n{}" {
            if c.write_all(&[*b]).is_err() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let (port, _) = fake_node(drip);
    let u = Ui::new("drip", Some(cfg(port)));
    let t = Instant::now();
    assert_eq!(u.get("/api/chain?path=/status").0, 504);
    assert!(
        t.elapsed() < Duration::from_millis(1500),
        "{:?}",
        t.elapsed()
    );
}

#[test]
fn node_must_be_http_on_localhost() {
    assert_eq!(parse_node_url("http://127.0.0.1:7650"), Ok(7650));
    assert_eq!(parse_node_url("http://localhost:7650"), Ok(7650));
    for u in [
        "http://10.0.0.1:7650",
        "http://192.168.1.2:7650",
        "http://0.0.0.0:7650",
        "http://127.0.0.2:7650",
        "http://[::1]:7650",
        "https://127.0.0.1:7650",
        "http://example.com:7650",
        "http://localhost.example.com:7650",
        "http://127.0.0.1.nip.io:7650",
        "http://user:pw@127.0.0.1:7650",
        "http://127.0.0.1:7650/status",
        "http://127.0.0.1",
        "http://127.0.0.1:0",
        "ws://127.0.0.1:7650",
    ] {
        assert!(parse_node_url(u).is_err(), "{u}");
    }
    // zbondd refuses to proxy to itself
    let root = tmp("self");
    let relay = root.join("relay");
    zbond_chat::init(&root.join("me"), &relay, Some([8; 32])).unwrap();
    let d = Daemon::new(&root.join("me"), &relay, PORT).unwrap();
    assert!(d.with_node(NodeCfg::new(PORT)).is_err());
    // and the binary refuses to start with a remote node
    for bad in [
        "http://10.0.0.1:7650",
        "https://127.0.0.1:7650",
        "http://evil.example:80",
    ] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_zbondd"))
            .args([
                "--home",
                root.join("me").to_str().unwrap(),
                "--relay",
                relay.to_str().unwrap(),
                "--port",
                "18798",
                "--node",
                bad,
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{bad}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("--node must be"),
            "{bad}"
        );
    }
}

/// А-55.3: a name in the chain registry belongs to its owner only. Two directory profiles claim `shop`; the node
/// says the chain gave `shop` to A. A bare `@shop` resolves to A, shown plain; B is shown as `shop~<B's ID>`.
#[test]
fn chain_registry_decides_a_shared_nick() {
    let root = tmp("registry");
    let relay = root.join("relay");
    let a = zbond_chat::init(&root.join("a"), &relay, Some([1; 32])).unwrap();
    let b = zbond_chat::init(&root.join("b"), &relay, Some([2; 32])).unwrap();
    for who in ["a", "b"] {
        zbond_chat::Home::load(&root.join(who), &relay)
            .unwrap()
            .publish_profile("shop")
            .unwrap();
    }
    let status: &'static str = Box::leak(
        json!({ "height": 3, "names": [{ "name": "shop", "owner": hex::encode(a), "since": 2 }] })
            .to_string()
            .into_boxed_str(),
    );
    let (port, seen) = fake_node(json_reply(status));
    zbond_chat::init(&root.join("me"), &relay, Some([7; 32])).unwrap();
    let mut d = Daemon::new(&root.join("me"), &relay, PORT + 40).unwrap();
    d = d.with_node(NodeCfg::new(port)).unwrap();
    let mut u = Ui {
        d,
        token: None,
        host: format!("127.0.0.1:{}", PORT + 40),
    };
    let url = u.d.new_pairing();
    let code = url.split("#pair=").nth(1).unwrap().to_string();
    let (_, v) = u.call("POST", "/api/pair", Some(json!({ "code": code })), &[]);
    u.token = Some(v["token"].as_str().unwrap().to_string());
    let start = |nick: &str| {
        let (st, v) = u.call(
            "POST",
            "/api/start",
            Some(json!({ "nick": nick, "title": "t", "amount": "0.1" })),
            &[],
        );
        assert_eq!(st, 200, "{v}");
        let id = v["pending"].as_u64().unwrap();
        let txt = u.d.pending_display(id).unwrap();
        u.d.confirm(id, false);
        txt
    };
    // without the registry this nick would be refused (two holders); with it, the registered owner
    let t = start("@shop");
    assert!(t.contains(&hex::encode(a)) && t.contains("@shop "), "{t}");
    // the impostor is still reachable by the long form, and never looks like the owner
    let long = format!("shop~{}", &hex::encode(b)[..6]);
    let t = start(&format!("@{long}"));
    assert!(
        t.contains(&hex::encode(b)) && t.contains(&format!("@{long}")),
        "{t}"
    );
    // the registry is read whole from /status, never per name
    assert!(seen
        .lock()
        .unwrap()
        .iter()
        .all(|r| r.starts_with("GET /status ")));
}
