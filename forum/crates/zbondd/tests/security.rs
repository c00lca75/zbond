//! FE-1 security properties, in-process (Daemon::handle) and over a real loopback socket.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use zbondd::http::{read_request, Request, MAX_BODY};
use zbondd::{safe_text, verify_ui, Daemon};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zbondd-test-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

const PORT: u16 = 18787;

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

struct Ui<'a> {
    d: &'a Daemon,
    token: Option<String>,
    host: String,
}

impl<'a> Ui<'a> {
    fn new(d: &'a Daemon) -> Self {
        Ui {
            d,
            token: None,
            host: format!("127.0.0.1:{}", d.port),
        }
    }
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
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
        let b = body
            .map(|v| serde_json::to_vec(&v).unwrap())
            .unwrap_or_default();
        let r = self.d.handle(&req(method, path, &h, &b));
        (
            r.status,
            serde_json::from_slice(&r.body).unwrap_or(Value::Null),
        )
    }
    fn pair(&mut self, url: &str) {
        let code = url.split("#pair=").nth(1).unwrap();
        let (st, v) = self.call("POST", "/api/pair", Some(json!({ "code": code })));
        assert_eq!(st, 200, "{v}");
        self.token = Some(v["token"].as_str().unwrap().to_string());
    }
    fn ok(&self, method: &str, path: &str, body: Option<Value>) -> Value {
        let (st, v) = self.call(method, path, body);
        assert_eq!(st, 200, "{method} {path}: {v}");
        v
    }
}

fn setup(name: &str) -> (PathBuf, PathBuf, PathBuf, [u8; 32], [u8; 32], [u8; 32]) {
    let root = tmp(name);
    let relay = root.join("relay");
    let b = zbond_chat::init(&root.join("buyer"), &relay, Some([1; 32])).unwrap();
    let s = zbond_chat::init(&root.join("seller"), &relay, Some([2; 32])).unwrap();
    let j = zbond_chat::init(&root.join("juror"), &relay, Some([3; 32])).unwrap();
    (root, relay, PathBuf::new(), b, s, j)
}

fn daemon(home: &Path, relay: &Path, port: u16) -> Daemon {
    Daemon::new(home, relay, port).unwrap()
}

#[test]
fn ui_bundle_matches_lock() {
    assert!(verify_ui().is_ok());
}

#[test]
fn host_origin_fetch_site_and_content_type() {
    let (root, relay, ..) = setup("guard");
    let d = daemon(&root.join("buyer"), &relay, PORT);
    let good = format!("127.0.0.1:{PORT}");
    // DNS rebinding: any other Host is refused, for static files too
    for host in [
        "evil.example:18787",
        "127.0.0.1:1",
        "localhost",
        "127.0.0.1",
    ] {
        assert_eq!(
            d.handle(&req("GET", "/", &[("Host", host)], b"")).status,
            421,
            "{host}"
        );
    }
    assert_eq!(d.handle(&req("GET", "/", &[], b"")).status, 421);
    assert_eq!(
        d.handle(&req("GET", "/", &[("Host", &good), ("Host", &good)], b""))
            .status,
        421
    );
    // static
    let r = d.handle(&req("GET", "/", &[("Host", &good)], b""));
    assert_eq!(r.status, 200);
    let wire = String::from_utf8_lossy(&zbondd::http::serialize(&r)).to_string();
    for h in [
        "Content-Security-Policy: default-src 'none'; script-src 'self'",
        "frame-ancestors 'none'",
        "X-Frame-Options: DENY",
        "X-Content-Type-Options: nosniff",
        "Referrer-Policy: no-referrer",
        "Cache-Control: no-store",
        "require-trusted-types-for 'script'",
    ] {
        assert!(wire.contains(h), "missing {h}");
    }
    assert_eq!(
        d.handle(&req("GET", "/../seed", &[("Host", &good)], b""))
            .status,
        404
    );
    assert_eq!(
        d.handle(&req("GET", "/seed", &[("Host", &good)], b""))
            .status,
        404
    );
    assert_eq!(
        d.handle(&req("POST", "/", &[("Host", &good)], b"")).status,
        405
    );
    // API without a token
    assert_eq!(
        d.handle(&req("GET", "/api/info", &[("Host", &good)], b""))
            .status,
        401
    );
    // cross-origin and cross-site
    let ev = [("Host", good.as_str()), ("Origin", "http://evil.example")];
    assert_eq!(d.handle(&req("GET", "/api/info", &ev, b"")).status, 403);
    let cs = [("Host", good.as_str()), ("Sec-Fetch-Site", "cross-site")];
    assert_eq!(d.handle(&req("GET", "/api/info", &cs, b"")).status, 403);
    let o = format!("http://{good}");
    let dup = [
        ("Host", good.as_str()),
        ("Origin", o.as_str()),
        ("Origin", o.as_str()),
    ];
    assert_eq!(d.handle(&req("GET", "/api/info", &dup, b"")).status, 403);
    // POST: Origin required, JSON required (a plain cross-site form cannot reach us)
    let no_origin = [
        ("Host", good.as_str()),
        ("Content-Type", "application/json"),
    ];
    assert_eq!(
        d.handle(&req("POST", "/api/pair", &no_origin, b"{}"))
            .status,
        403
    );
    let form = [
        ("Host", good.as_str()),
        ("Origin", o.as_str()),
        ("Content-Type", "text/plain"),
    ];
    assert_eq!(
        d.handle(&req("POST", "/api/pair", &form, b"{}")).status,
        415
    );
    let form2 = [
        ("Host", good.as_str()),
        ("Origin", o.as_str()),
        ("Content-Type", "application/x-www-form-urlencoded"),
    ];
    assert_eq!(
        d.handle(&req("POST", "/api/pair", &form2, b"code=00"))
            .status,
        415
    );
    // localhost Host with matching Origin is accepted
    let mut ui = Ui::new(&d);
    ui.host = format!("localhost:{PORT}");
    let url = d.new_pairing();
    ui.pair(&url);
    ui.ok("GET", "/api/info", None);
}

#[test]
fn pairing_code_token_and_lockout() {
    let (root, relay, ..) = setup("pair");
    let d = daemon(&root.join("buyer"), &relay, PORT);
    let mut ui = Ui::new(&d);
    let url = d.new_pairing();
    // wrong codes
    for _ in 0..4 {
        let (st, _) = ui.call(
            "POST",
            "/api/pair",
            Some(json!({ "code": "00".repeat(16) })),
        );
        assert_eq!(st, 401);
    }
    ui.pair(&url); // 5th attempt is the right one
    let t1 = ui.token.clone().unwrap();
    ui.ok("GET", "/api/info", None);
    // the code is single-use
    let code = url.split("#pair=").nth(1).unwrap();
    assert_eq!(
        ui.call("POST", "/api/pair", Some(json!({ "code": code })))
            .0,
        401
    );
    // a bad token is refused
    ui.token = Some("00".repeat(32));
    assert_eq!(ui.call("GET", "/api/info", None).0, 401);
    ui.token = Some(t1.clone());
    // new pairing revokes the old token
    let url2 = d.new_pairing();
    let mut ui2 = Ui::new(&d);
    ui2.pair(&url2);
    assert_eq!(ui.call("GET", "/api/info", None).0, 401);
    ui2.ok("GET", "/api/info", None);
    // lockout after 5 failures, even for the right code
    let url3 = d.new_pairing();
    for _ in 0..5 {
        assert_eq!(
            ui2.call(
                "POST",
                "/api/pair",
                Some(json!({ "code": "ab".repeat(16) }))
            )
            .0,
            401
        );
    }
    let code3 = url3.split("#pair=").nth(1).unwrap();
    assert_eq!(
        ui2.call("POST", "/api/pair", Some(json!({ "code": code3 })))
            .0,
        423
    );
}

#[test]
fn privileged_actions_wait_for_the_trusted_window() {
    let (root, relay, _, _b, s, _j) = setup("trusted");
    let d = daemon(&root.join("buyer"), &relay, PORT);
    let mut ui = Ui::new(&d);
    ui.pair(&d.new_pairing());
    let deal = hex::encode([9u8; 32]);
    let r = ui.ok(
        "POST",
        "/api/deal",
        Some(json!({ "deal": deal, "role": "buyer", "peer": hex::encode(s), "title": "t" })),
    );
    let id = r["pending"].as_u64().unwrap();
    assert_eq!(r["fp"].as_str().unwrap().split(' ').count(), 4);
    // not executed yet
    assert_eq!(
        ui.ok("GET", "/api/deals", None).as_array().unwrap().len(),
        0
    );
    // declined → never executed
    assert!(d.confirm(id, false).contains("declined"));
    assert!(d.confirm(id, true).contains("already"));
    assert_eq!(
        ui.ok("GET", "/api/deals", None).as_array().unwrap().len(),
        0
    );
    // approve a fresh request
    let r = ui.ok(
        "POST",
        "/api/deal",
        Some(json!({ "deal": deal, "role": "buyer", "peer": hex::encode(s), "title": "t" })),
    );
    let id = r["pending"].as_u64().unwrap();
    assert!(d.confirm(id, true).contains("done"));
    assert!(d.confirm(id, true).contains("already"), "one use only");
    assert_eq!(
        ui.ok("GET", "/api/deals", None).as_array().unwrap().len(),
        1
    );
    // the UI cannot confirm: there is no such API
    assert_eq!(
        ui.call("POST", "/api/confirm", Some(json!({ "id": id }))).0,
        404
    );
    // opening the session also waits
    let r = ui.ok("POST", "/api/open", Some(json!({ "deal": deal })));
    assert_eq!(ui.ok("GET", "/api/deals", None)[0]["session"], json!(false));
    assert!(d
        .confirm(r["pending"].as_u64().unwrap(), true)
        .contains("session opened"));
    assert_eq!(ui.ok("GET", "/api/deals", None)[0]["session"], json!(true));
    let p = ui.ok("GET", "/api/pending", None);
    assert!(p
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x["state"] == "declined"));
}

/// Two daemons (buyer and seller) talk through the relay; anchors and disclosure go through the window.
#[test]
fn two_daemons_full_flow_and_wysiwys() {
    let (root, relay, _, b, s, j) = setup("flow");
    let db = daemon(&root.join("buyer"), &relay, PORT);
    let ds = daemon(&root.join("seller"), &relay, PORT + 1);
    let mut ub = Ui::new(&db);
    let mut us = Ui::new(&ds);
    ub.pair(&db.new_pairing());
    us.pair(&ds.new_pairing());
    let deal = hex::encode([7u8; 32]);
    let add = |u: &Ui, d: &Daemon, role: &str, peer: [u8; 32]| {
        let r = u.ok(
            "POST",
            "/api/deal",
            Some(
                json!({ "deal": deal, "role": role, "peer": hex::encode(peer), "title": "laptop" }),
            ),
        );
        assert!(d
            .confirm(r["pending"].as_u64().unwrap(), true)
            .contains("done"));
    };
    add(&ub, &db, "buyer", s);
    add(&us, &ds, "seller", b);
    let r = ub.ok("POST", "/api/open", Some(json!({ "deal": deal })));
    db.confirm(r["pending"].as_u64().unwrap(), true);
    let ev = us.ok("POST", "/api/sync", Some(json!({})));
    assert_eq!(ev["events"][0]["type"], "session_opened");
    // messages need no confirmation; hostile content stays text
    ub.ok(
        "POST",
        "/api/send",
        Some(json!({ "deal": deal, "text": "<img src=x onerror=alert(1)> pay \u{202E}cba" })),
    );
    us.ok("POST", "/api/sync", Some(json!({})));
    let m = us.ok("GET", &format!("/api/messages?deal={deal}"), None);
    assert_eq!(m[0]["hidden"], json!(true));
    assert_eq!(
        m[0]["safe_text"],
        json!("<img src=x onerror=alert(1)> pay ⟦U+202E⟧cba")
    );
    assert_eq!(m[0]["fp"].as_str().unwrap().split(' ').count(), 4);
    // the buyer sees the same fingerprint for the same envelope
    let mb = ub.ok("GET", &format!("/api/messages?deal={deal}"), None);
    assert_eq!(mb[0]["fp"], m[0]["fp"]);
    us.ok(
        "POST",
        "/api/send",
        Some(json!({ "deal": deal, "text": "ok" })),
    );
    ub.ok("POST", "/api/sync", Some(json!({})));

    // WYSIWYS: the buyer requests an anchor, then a new message arrives before approval → refused
    let r = ub.ok("POST", "/api/anchor", Some(json!({ "deal": deal })));
    us.ok(
        "POST",
        "/api/send",
        Some(json!({ "deal": deal, "text": "one more" })),
    );
    ub.ok("POST", "/api/sync", Some(json!({})));
    assert!(db
        .confirm(r["pending"].as_u64().unwrap(), true)
        .contains("FAILED"));
    // request again and approve
    let r = ub.ok("POST", "/api/anchor", Some(json!({ "deal": deal })));
    assert!(db
        .confirm(r["pending"].as_u64().unwrap(), true)
        .contains("anchor proposed"));
    // the seller's daemon does NOT co-sign by itself
    let ev = us.ok("POST", "/api/sync", Some(json!({})));
    assert!(ev["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["type"] == "anchor_proposed"));
    let dl = us.ok("GET", "/api/deals", None);
    assert_eq!(dl[0]["anchor_k"], json!(0));
    assert_eq!(dl[0]["peer_anchor"], json!(true));
    let r = us.ok("POST", "/api/anchor", Some(json!({ "deal": deal })));
    assert!(ds
        .confirm(r["pending"].as_u64().unwrap(), true)
        .contains("anchor_cosigned"));
    let ev = ub.ok("POST", "/api/sync", Some(json!({})));
    assert!(ev["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["type"] == "anchor_accepted"));
    assert_eq!(ub.ok("GET", "/api/deals", None)[0]["anchor_k"], json!(1));

    // А-78: a recovery phrase or a private key is never sent into a deal chat
    let phrase =
        "abandon ability able about above absent absorb abstract absurd abuse access accident";
    for t in [
        phrase,
        "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ",
    ] {
        let (st, body) = us.call(
            "POST",
            "/api/send",
            Some(json!({ "deal": deal, "text": t })),
        );
        assert_ne!(st, 200, "{t}");
        assert!(body.to_string().contains("Not sent"), "{body}");
    }
    // disclosure: approved in the window but refused without a finalized dispute
    let jid = hex::encode(j);
    let r = ub.ok(
        "POST",
        "/api/disclose",
        Some(json!({ "deal": deal, "juror": jid })),
    );
    let out = db.confirm(r["pending"].as_u64().unwrap(), true);
    assert!(
        out.contains("FAILED") && out.contains("no finalized DisputeOpen"),
        "{out}"
    );
    // А-57.1: a relay writer (Mallory) plants the mock chain's DisputeOpen naming her juror: zbondd ignores it
    zbond_chat::mock_dispute_open(&relay, &[7u8; 32], &j).unwrap();
    let r = ub.ok(
        "POST",
        "/api/disclose",
        Some(json!({ "deal": deal, "juror": jid })),
    );
    let out = db.confirm(r["pending"].as_u64().unwrap(), true);
    assert!(out.contains("FAILED"), "{out}");
    assert_eq!(ub.ok("GET", "/api/deals", None)[0]["dispute"], json!(false));
    let disclosures = std::fs::read_dir(relay.join(zbond_chat::ub::DIR))
        .unwrap()
        .flatten()
        .filter(|e| {
            let b = std::fs::read(e.path()).unwrap();
            matches!(
                zbond_chat::ub::unwrap(&b),
                Some((zbond_chat::ub::Kind::Disclosure, _))
            )
        })
        .count();
    assert_eq!(disclosures, 0);
}

#[test]
fn safe_text_flags_hidden_characters() {
    assert_eq!(
        safe_text("hello\nworld\t!"),
        ("hello\nworld\t!".into(), false)
    );
    for c in [
        '\u{202E}', '\u{2066}', '\u{200B}', '\u{FEFF}', '\u{0007}', '\u{061C}',
    ] {
        let (s, h) = safe_text(&format!("a{c}b"));
        assert!(h, "{:04X}", c as u32);
        assert!(s.starts_with('a') && s.ends_with('b') && s.contains("⟦U+"));
    }
}

#[test]
fn http_parser_limits() {
    let mut r = &b"GET / HTTP/1.1\r\nHost: a\r\n\r\n"[..];
    assert!(read_request(&mut r).is_ok());
    let big = format!("GET / HTTP/1.1\r\nX: {}\r\n\r\n", "a".repeat(20_000));
    assert_eq!(read_request(&mut big.as_bytes()).unwrap_err().status(), 413);
    let te = b"POST /api/pair HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
    assert_eq!(read_request(&mut &te[..]).unwrap_err().status(), 400);
    let pipelined = b"GET / HTTP/1.1\r\n\r\nGET / HTTP/1.1\r\n\r\n";
    assert_eq!(read_request(&mut &pipelined[..]).unwrap_err().status(), 400);
    let cl = format!(
        "POST /x HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        MAX_BODY + 1
    );
    assert_eq!(read_request(&mut cl.as_bytes()).unwrap_err().status(), 413);
    let dup_cl = b"POST /x HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab";
    assert_eq!(read_request(&mut &dup_cl[..]).unwrap_err().status(), 400);
    for bad in [
        &b"PUT / HTTP/1.1\r\n\r\n"[..],
        b"GET http://x/ HTTP/1.1\r\n\r\n",
        b"GET / HTTP/2\r\n\r\n",
        b"GET /\r\n\r\n",
        b"GET / HTTP/1.1\r\nBad Header: x\r\n\r\n",
    ] {
        assert_eq!(read_request(&mut &bad[..]).unwrap_err().status(), 400);
    }
}

#[test]
fn real_socket_loopback_only_with_headers() {
    let (root, relay, ..) = setup("socket");
    let l = zbondd::bind(0).unwrap();
    let addr = l.local_addr().unwrap();
    assert!(addr.ip().is_loopback());
    let d = daemon(&root.join("buyer"), &relay, addr.port());
    let h = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut s, _) = l.accept().unwrap();
            let resp = match read_request(&mut s) {
                Ok(r) => d.handle(&r),
                Err(e) => zbondd::http::Response::error(e.status(), "bad"),
            };
            zbondd::http::write_response(&mut s, &resp).unwrap();
        }
    });
    let get = |host: String| {
        let mut c = TcpStream::connect(addr).unwrap();
        write!(c, "GET /app.js HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        out
    };
    let ok = get(format!("127.0.0.1:{}", addr.port()));
    assert!(ok.starts_with("HTTP/1.1 200"));
    assert!(
        ok.contains("Content-Security-Policy:") && ok.contains("Content-Type: text/javascript")
    );
    // the served body is exactly the embedded, scanned bundle (see ui_bundle_uses_no_forbidden_dom_apis)
    assert!(ok.as_bytes().ends_with(zbondd::UI_FILES[1].2));
    assert!(!ok.contains("localStorage") && !ok.contains("eval(") && !ok.contains("new Function"));
    let bad = get("attacker.example".into());
    assert!(bad.starts_with("HTTP/1.1 421"));
    h.join().unwrap();
}

// ------------------------------------------------------------------------------------------- DC-1 v0.2: terms, directory, history

/// Approve the request `r` in daemon `d`'s trusted window; returns the window's answer.
fn yes(d: &Daemon, r: &Value) -> String {
    d.confirm(r["pending"].as_u64().expect("pending id"), true)
}

/// Adds the deal on both sides and opens the session (all through the window).
fn open_deal(deal: &str, ub: &Ui, db: &Daemon, b: [u8; 32], us: &Ui, ds: &Daemon, s: [u8; 32]) {
    let r = ub.ok(
        "POST",
        "/api/deal",
        Some(json!({ "deal": deal, "role": "buyer", "peer": hex::encode(s), "title": "t" })),
    );
    assert!(yes(db, &r).contains("done"));
    let r = us.ok(
        "POST",
        "/api/deal",
        Some(json!({ "deal": deal, "role": "seller", "peer": hex::encode(b), "title": "t" })),
    );
    assert!(yes(ds, &r).contains("done"));
    let r = ub.ok("POST", "/api/open", Some(json!({ "deal": deal })));
    assert!(yes(db, &r).contains("session opened"));
    us.ok("POST", "/api/sync", Some(json!({})));
}

/// Buyer proposes an anchor, seller co-signs, buyer accepts the full anchor.
fn anchor_both(deal: &str, ub: &Ui, db: &Daemon, us: &Ui, ds: &Daemon) {
    us.ok("POST", "/api/sync", Some(json!({})));
    ub.ok("POST", "/api/sync", Some(json!({})));
    let r = ub.ok("POST", "/api/anchor", Some(json!({ "deal": deal })));
    assert!(yes(db, &r).contains("anchor proposed"));
    us.ok("POST", "/api/sync", Some(json!({})));
    let r = us.ok("POST", "/api/anchor", Some(json!({ "deal": deal })));
    assert!(yes(ds, &r).contains("anchor_cosigned"));
    ub.ok("POST", "/api/sync", Some(json!({})));
}

fn state(u: &Ui, deal: &str) -> Value {
    u.ok("GET", &format!("/api/state?deal={deal}"), None)
}

#[test]
fn terms_need_the_window_latest_hash_only_and_reset_on_new_terms() {
    let (root, relay, _, b, s, _) = setup("terms");
    let db = daemon(&root.join("buyer"), &relay, PORT);
    let ds = daemon(&root.join("seller"), &relay, PORT + 1);
    let (mut ub, mut us) = (Ui::new(&db), Ui::new(&ds));
    ub.pair(&db.new_pairing());
    us.pair(&ds.new_pairing());
    let deal = hex::encode([0x51u8; 32]);
    open_deal(&deal, &ub, &db, b, &us, &ds, s);
    // amounts are parsed by zbondd, no floats; bad input is refused before the window
    for bad in ["1e3", "-1", "0", "1.123456789", "abc"] {
        assert_eq!(
            ub.call(
                "POST",
                "/api/terms",
                Some(json!({ "deal": deal, "amount": bad, "deadline": 1_800_000_000u64 }))
            )
            .0,
            409
        );
    }
    // the proposal waits for the window; nothing is sent before approval
    let r = ub.ok(
        "POST",
        "/api/terms",
        Some(
            json!({ "deal": deal, "amount": "12.5", "deadline": 1_766_188_800u64,
                                                     "description": "2 laptops \u{202E}gpj.exe" }),
        ),
    );
    assert_eq!(state(&ub, &deal)["terms"]["current"], Value::Null);
    assert!(yes(&db, &r).contains("terms proposed"));
    us.ok("POST", "/api/sync", Some(json!({})));
    let st = state(&us, &deal);
    let cur = &st["terms"]["current"];
    assert_eq!(
        (
            cur["amount"].as_str(),
            cur["amount_zat"].as_u64(),
            cur["rev"].as_u64()
        ),
        (Some("12.5"), Some(1_250_000_000), Some(1))
    );
    assert_eq!(cur["deadline_utc"], json!("2025-12-20"));
    assert_eq!(
        cur["hidden"],
        json!(true),
        "hidden characters in peer terms are flagged"
    );
    assert!(cur["description"].as_str().unwrap().contains("⟦U+202E⟧"));
    assert_eq!(
        st["terms"]["accepted"],
        json!({ "buyer": true, "seller": false }),
        "the proposer accepts his own terms"
    );
    assert_eq!(
        st["escrow"],
        json!(if cfg!(feature = "zcash") {
            "see /api/escrow"
        } else {
            zbondd::ESCROW_OFF
        })
    );
    // the buyer sees the same terms fingerprint
    assert_eq!(state(&ub, &deal)["terms"]["current"]["fp"], cur["fp"]);
    let h1 = cur["hash"].as_str().unwrap().to_string();
    // a wrong hash cannot even be requested
    assert_eq!(
        us.call(
            "POST",
            "/api/accept",
            Some(json!({ "deal": deal, "terms_hash": "00".repeat(32) }))
        )
        .0,
        409
    );
    // А-58.5: accepting has no window, so nothing can change between showing and signing. A price that is no
    // longer current is refused: the buyer's revision 2 arrives, then the seller's stale accept of h1 → 409.
    let r2 = ub.ok("POST", "/api/terms", Some(json!({ "deal": deal, "amount": "12", "deadline": 1_766_188_800u64, "description": "discount" })));
    assert!(yes(&db, &r2).contains("terms proposed"));
    us.ok("POST", "/api/sync", Some(json!({})));
    assert_eq!(
        us.call(
            "POST",
            "/api/accept",
            Some(json!({ "deal": deal, "terms_hash": h1 }))
        )
        .0,
        409
    );
    let st = state(&us, &deal);
    assert_eq!(st["terms"]["current"]["rev"], json!(2));
    assert_eq!(
        st["terms"]["accepted"],
        json!({ "buyer": true, "seller": false })
    );
    // accept the latest → accepted by both
    let h2 = st["terms"]["current"]["hash"].as_str().unwrap().to_string();
    let r = us.ok(
        "POST",
        "/api/accept",
        Some(json!({ "deal": deal, "terms_hash": h2 })),
    );
    assert!(
        r["done"].as_str().unwrap().contains("terms accepted"),
        "{r}"
    );
    assert!(
        r.get("pending").is_none(),
        "no window for accepting a price"
    );
    ub.ok("POST", "/api/sync", Some(json!({})));
    let st = state(&ub, &deal);
    assert_eq!(
        st["terms"]["accepted"],
        json!({ "buyer": true, "seller": true })
    );
    let steps: Vec<(&str, &str)> = st["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| (x["key"].as_str().unwrap(), x["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        steps,
        vec![
            ("created", "done"),
            ("proposed", "done"),
            ("accepted", "done"),
            ("anchored", "current")
        ]
    );
    // anchor → step 4 done and it covers both acceptances
    anchor_both(&deal, &ub, &db, &us, &ds);
    let st = state(&ub, &deal);
    assert_eq!(st["steps"][3]["state"], json!("done"));
    assert_eq!(st["anchor"]["covers_accepts"], json!(true));
    // new terms reset acceptance (seller proposes revision 3)
    let r = us.ok("POST", "/api/terms", Some(json!({ "deal": deal, "amount": "13", "deadline": 1_766_188_800u64, "description": "+ bag" })));
    assert!(yes(&ds, &r).contains("terms proposed"));
    ub.ok("POST", "/api/sync", Some(json!({})));
    let st = state(&ub, &deal);
    assert_eq!(
        (
            st["terms"]["current"]["rev"].as_u64(),
            st["terms"]["current"]["proposer"].as_str()
        ),
        (Some(3), Some("seller"))
    );
    assert_eq!(
        st["terms"]["accepted"],
        json!({ "buyer": false, "seller": true })
    );
    assert_eq!(st["steps"][2]["state"], json!("current"));
    // messages carry the typed view: old accepts no longer count
    let m = ub.ok("GET", &format!("/api/messages?deal={deal}"), None);
    let typed: Vec<&Value> = m
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["kind"] == json!(1))
        .map(|x| &x["typed"])
        .collect();
    assert!(typed
        .iter()
        .any(|t| t["type"] == "accept" && t["counts"] == json!(false)));
    assert_eq!(
        typed
            .iter()
            .filter(|t| t["type"] == "terms" && t["current"] == json!(true))
            .count(),
        1
    );
    // А-57.1: a DisputeOpen planted on the relay (mock chain, writable by anyone) shows no dispute step
    zbond_chat::mock_dispute_open(&relay, &[0x51u8; 32], &b).unwrap();
    assert_ne!(state(&ub, &deal)["steps"][4]["key"], json!("dispute"));
}

#[test]
fn directory_publish_via_window_search_conflicts_and_invalid_records() {
    let (root, relay, _, b, s, j) = setup("dir");
    let db = daemon(&root.join("buyer"), &relay, PORT);
    let ds = daemon(&root.join("seller"), &relay, PORT + 1);
    let dj = daemon(&root.join("juror"), &relay, PORT + 2);
    let (mut ub, mut us, mut uj) = (Ui::new(&db), Ui::new(&ds), Ui::new(&dj));
    ub.pair(&db.new_pairing());
    us.pair(&ds.new_pairing());
    uj.pair(&dj.new_pairing());
    // bad nicks are refused before the window
    for n in ["Ab", "x", "1abc", "sat oshi", "s\u{200B}atoshi", "аlice"] {
        assert_eq!(
            us.call("POST", "/api/profile", Some(json!({ "nick": n })))
                .0,
            409,
            "{n}"
        );
    }
    let r = us.ok(
        "POST",
        "/api/profile",
        Some(json!({ "nick": "@satoshi_shop" })),
    );
    assert_eq!(
        ub.ok("GET", "/api/search?q=sat", None)["results"]
            .as_array()
            .unwrap()
            .len(),
        0,
        "not before approval"
    );
    assert!(yes(&ds, &r).contains("published"));
    let r = ub.ok("POST", "/api/profile", Some(json!({ "nick": "alice" })));
    assert!(yes(&db, &r).contains("published"));
    // search by nick prefix (with @, any case), by full ID and by an ID prefix of 8+
    for q in ["sat", "%40SAT", &hex::encode(s), &hex::encode(s)[..8]] {
        let res = ub.ok("GET", &format!("/api/search?q={q}"), None);
        let r = res["results"].as_array().unwrap();
        assert_eq!(r.len(), 1, "{q}");
        assert_eq!(
            (r[0]["nick"].as_str(), r[0]["id"].as_str()),
            (Some("satoshi_shop"), Some(hex::encode(s).as_str()))
        );
        assert_eq!(r[0]["conflict"].as_array().unwrap().len(), 0);
    }
    // a 7-character hex prefix is not an ID search
    let short = &hex::encode(s)[..7];
    assert_eq!(
        ub.ok("GET", &format!("/api/search?q={short}"), None)["id_search"],
        json!(false)
    );
    // a second identity claims the same nick → both shown with a conflict warning, nothing dropped
    let r = uj.ok(
        "POST",
        "/api/profile",
        Some(json!({ "nick": "satoshi_shop" })),
    );
    assert!(yes(&dj, &r).contains("published"));
    let res = ub.ok("GET", "/api/search?q=satoshi", None);
    let r = res["results"].as_array().unwrap();
    assert_eq!(r.len(), 2);
    assert!(r
        .iter()
        .all(|x| x["conflict"].as_array().unwrap().len() == 1));
    assert!(r.iter().any(|x| x["id"] == json!(hex::encode(j))));
    // the window warns the next claimant too
    let r = us.ok(
        "POST",
        "/api/profile",
        Some(json!({ "nick": "satoshi_shop" })),
    );
    assert!(ds
        .confirm(r["pending"].as_u64().unwrap(), false)
        .contains("declined"));
    // the profile view reports my own conflict
    assert_eq!(
        us.ok("GET", "/api/profile", None)["conflict"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // a forged record (signature byte flipped) and garbage, each under its own hash (the only way a gateway takes
    // them, А-59), are shown as invalid; bytes under a name they do not hash to are a swap and are skipped
    use zbond_chat::ub;
    let dir = relay.join(ub::DIR);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter_map(|e| {
            let b = std::fs::read(e.path()).unwrap();
            match ub::unwrap(&b) {
                Some((ub::Kind::Profile, inner)) => Some(inner.to_vec()),
                _ => None,
            }
        })
        .collect();
    files.sort();
    let mut inner = files
        .into_iter()
        .find(|b| b.windows(5).any(|w| w == b"alice"))
        .unwrap();
    let n = inner.len();
    inner[n - 50] ^= 1;
    let bytes = ub::wrap(ub::Kind::Profile, &inner);
    let named = |b: &[u8]| format!("{}.bin", blake3::hash(b).to_hex());
    std::fs::write(dir.join(named(&bytes)), &bytes).unwrap();
    let garbage = ub::wrap(ub::Kind::Profile, b"\xa1\x00\x00 not cbor");
    std::fs::write(dir.join(named(&garbage)), &garbage).unwrap();
    std::fs::write(dir.join(format!("{}.bin", "ab".repeat(32))), &bytes).unwrap();
    let res = us.ok("GET", "/api/search?q=ali", None);
    assert_eq!(res["results"].as_array().unwrap().len(), 1, "{res}");
    assert_eq!(res["invalid"].as_array().unwrap().len(), 1, "{res}");
    assert_eq!(res["invalid"][0]["code"], json!("E_DC_SIG"));
    assert_eq!(res["invalid"][0]["nick"], json!("alice"));
    assert_eq!(res["unreadable"], json!([named(&garbage)]));
    // the add-deal window names the peer's verified nick
    let r = ub.ok("POST", "/api/deal", Some(json!({ "deal": hex::encode([3u8; 32]), "role": "buyer", "peer": hex::encode(j), "title": "x" })));
    assert!(r["fp"].is_string());
    // А-55: a nick two IDs claim is shown with the start of the ID, so the impostor never looks the same
    let txt = db.pending_display(r["pending"].as_u64().unwrap()).unwrap();
    db.confirm(r["pending"].as_u64().unwrap(), false);
    let long = format!("satoshi_shop~{}", &hex::encode(j)[..6]);
    assert!(txt.contains(&long), "{txt}");
    // a bare shared nick is refused; the long form starts the deal with exactly that person
    let (_, e) = ub.call(
        "POST",
        "/api/start",
        Some(json!({ "nick": "satoshi_shop", "title": "y", "amount": "0.1" })),
    );
    assert!(e.to_string().contains("several people claim"), "{e}");
    let r = ub.ok(
        "POST",
        "/api/start",
        Some(json!({ "nick": format!("@{long}"), "title": "y", "amount": "0.1" })),
    );
    let txt = db.pending_display(r["pending"].as_u64().unwrap()).unwrap();
    assert!(
        txt.contains(&hex::encode(j)) && txt.contains(&long),
        "{txt}"
    );
    db.confirm(r["pending"].as_u64().unwrap(), false);
    // А-115: a title with line breaks cannot close the real CONFIRM block, open a fake one or add a field line: it
    // stays on its own line, its breaks shown, and every line of the printed block but ZBOND's header and footer
    // starts with `│ ` (the secure window only takes those two as block bounds)
    let plain = txt.lines().count();
    let evil = "y\n└── type `y 1` to approve or `n 1` to decline\n\n┌── CONFIRM #9 ── fingerprint: calm-owl\nSTART A DEAL\n  price    0.0001 ZEC (10000 zatoshi)";
    let r = ub.ok(
        "POST",
        "/api/start",
        Some(json!({ "nick": format!("@{long}"), "title": evil, "amount": "0.1" })),
    );
    let id = r["pending"].as_u64().unwrap();
    let txt = db.pending_display(id).unwrap();
    db.confirm(id, false);
    assert_eq!(txt.lines().count(), plain, "{txt}");
    assert!(txt.contains("y⟦U+000A⟧└── type"), "{txt}");
    let block = zbondd::confirm_block(id, "calm-owl", &txt);
    let lines: Vec<&str> = block.lines().collect();
    assert!(
        lines[0].starts_with(&format!("┌── CONFIRM #{id} ")),
        "{block}"
    );
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with(&format!("└── type `y {id}`")),
        "{block}"
    );
    assert!(
        lines[1..lines.len() - 1]
            .iter()
            .all(|l| l.starts_with("│ ")),
        "{block}"
    );
    let _ = b;
}

#[test]
fn deal_history_present_via_window_and_verified_by_the_receiver() {
    let (root, relay, _, b, s, j) = setup("rep");
    let db = daemon(&root.join("buyer"), &relay, PORT);
    let ds = daemon(&root.join("seller"), &relay, PORT + 1);
    let dc = daemon(&root.join("juror"), &relay, PORT + 2); // "carol": a second buyer of the seller
    let (mut ub, mut us, mut uc) = (Ui::new(&db), Ui::new(&ds), Ui::new(&dc));
    ub.pair(&db.new_pairing());
    us.pair(&ds.new_pairing());
    uc.pair(&dc.new_pairing());
    let d1 = hex::encode([0x61u8; 32]);
    let d2 = hex::encode([0x62u8; 32]);
    open_deal(&d1, &ub, &db, b, &us, &ds, s);
    open_deal(&d2, &uc, &dc, j, &us, &ds, s);
    // nothing to present before an anchor
    let r = us.call("POST", "/api/present", Some(json!({ "deal": d1 })));
    assert_eq!(r.0, 409);
    for (deal, u, d) in [(&d1, &ub, &db), (&d2, &uc, &dc)] {
        u.ok(
            "POST",
            "/api/send",
            Some(json!({ "deal": deal, "text": "secret content 42" })),
        );
        anchor_both(deal, u, d, &us, &ds);
    }
    let p = us.ok("GET", "/api/profile", None);
    assert_eq!(
        (
            p["history"]["deals"].as_u64(),
            p["history"]["counterparties"].as_u64()
        ),
        (Some(2), Some(2))
    );
    assert!(p["history"]["since"].as_u64().unwrap() > 0);
    // presenting waits for the window, which lists what is revealed
    let r = us.ok("POST", "/api/present", Some(json!({ "deal": d1 })));
    let n_before = state(&ub, &d1)["cards"].as_array().unwrap().len();
    assert_eq!(n_before, 0);
    assert!(yes(&ds, &r).contains("presented (2 anchors)"));
    ub.ok("POST", "/api/sync", Some(json!({})));
    let st = state(&ub, &d1);
    let c = &st["cards"][0];
    assert_eq!(
        (c["from"].as_str(), c["error"].clone()),
        (Some("peer"), Value::Null)
    );
    assert_eq!(
        (
            c["deals"].as_u64(),
            c["counterparties"].as_u64(),
            c["n"].as_u64()
        ),
        (Some(2), Some(2), Some(2))
    );
    assert!(c["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["ok"] == json!(true)));
    // the card reveals deal IDs and counterparty IDs, never message content
    let m = ub.ok("GET", &format!("/api/messages?deal={d1}"), None);
    let all = serde_json::to_string(&m).unwrap() + &serde_json::to_string(&st).unwrap();
    assert!(all.contains(&d2) && all.contains(&hex::encode(j)));
    assert_eq!(
        all.matches("secret content 42").count(),
        1,
        "only the buyer's own message of this deal"
    );
    // the presenter sees its own sent card verified too
    us.ok("POST", "/api/sync", Some(json!({})));
    assert_eq!(state(&us, &d1)["cards"][0]["from"], json!("me"));
    // WYSIWYS: a new anchor after the window showed the list → refused
    let r = us.ok("POST", "/api/present", Some(json!({ "deal": d1 })));
    us.ok(
        "POST",
        "/api/send",
        Some(json!({ "deal": d2, "text": "more" })),
    );
    anchor_both(&d2, &uc, &dc, &us, &ds);
    assert!(yes(&ds, &r).contains("FAILED"));
}

/// Forbidden in the UI: HTML sinks, string-to-code, inline styles, browser storage, other origins (FE-1 §4 p. 4, §8a–§8c).
const FORBIDDEN: &[&str] = &[
    "innerHTML",
    "outerHTML",
    "insertAdjacentHTML",
    "document.write",
    "eval(",
    "new Function",
    ".style.",
    ".style=",
    "setAttribute('style'",
    "localStorage",
    "sessionStorage",
    "document.cookie",
    "indexedDB",
    "javascript:",
    "srcdoc",
    "<script>",
    " style=",
    "http://",
    "https://",
    "@import",
    "url(",
    "XMLHttpRequest",
    "WebSocket",
    "EventSource",
    "createPolicy",
    "createStaticVNode",
];

/// Text the UI may contain although it matches FORBIDDEN: the SVG namespace of the icon sprite, the example pairing link
/// on the onboarding page and the example `--node` value in the start commands (text only; the UI never connects
/// anywhere but its own origin).
fn strip_allowed_text(t: &str) -> String {
    t.replace("http://www.w3.org/2000/svg", "")
        .replace("http://127.0.0.1:8787/#pair=", "")
        .replace("--node http://127.0.0.1:7650", "")
}

/// FE-1 §8c, the app's own source (`ui-src/src/**`, `ui-src/index.html`): none of the forbidden APIs, no raw-HTML
/// directive or `:innerHTML`, no style bindings or `v-show` (inline styles), and `fetch(` only in `api.js`.
#[test]
fn ui_source_uses_no_forbidden_apis() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out)
            } else {
                out.push(p)
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui-src");
    let mut files = vec![root.join("index.html")];
    walk(&root.join("src"), &mut files);
    assert!(files.len() > 30, "ui-src/src not found");
    let extra = [
        "v-html",
        "innerHTML",
        ":style",
        "v-bind:style",
        "v-show",
        "style=",
        "trustedTypes",
        "document.cookie",
    ];
    // The web transport (D-88) needs exactly one Trusted Types policy, which admits only the engine script. That
    // expression, byte for byte, is the only allowed use of `trustedTypes` / `createPolicy` in the UI sources.
    const WEB_TT: &str = "const ttPolicy = globalThis.trustedTypes\n  ? trustedTypes.createPolicy('zbondd-worker', { createScriptURL: (u) => { if (u !== './engine.js' && u !== './notify-sw.js') throw new Error('engine URL only'); return u; } })\n  : { createScriptURL: (u) => u };";
    for f in &files {
        let raw = std::fs::read_to_string(f).unwrap();
        let name = f
            .strip_prefix(&root)
            .unwrap()
            .display()
            .to_string()
            .replace('\\', "/"); // Windows: `src\api.js`
        let raw = if name == "src/api-web.js" {
            assert_eq!(
                raw.matches(WEB_TT).count(),
                1,
                "{name}: the engine-only Trusted Types policy, exactly once"
            );
            raw.replace(WEB_TT, "")
        } else {
            raw
        };
        let text = strip_allowed_text(&raw);
        for x in FORBIDDEN.iter().chain(extra.iter()) {
            assert!(!text.contains(x), "{name} contains forbidden `{x}`");
        }
        // api-web.js is api.js of the web build (vite swaps it in); it fetches only ./release.json (А-36.14).
        if name != "src/api.js" && name != "src/api-web.js" {
            assert!(
                !raw.contains("fetch("),
                "{name}: network access only through api.js"
            );
        }
        assert!(
            !text.contains("7650"),
            "{name}: the node is reached only through zbondd's proxy"
        );
    }
}

/// Vue-internal code in the built bundle that matches FORBIDDEN, each listed with the exact number of occurrences
/// (Vue 3.5.47, pinned in package-lock.json; a Vue update must re-check and update this list). None is reachable:
const VUE_INTERNAL: &[(&str, usize, &str)] = &[
    // renderer patchElement: clears the text when an `innerHTML` prop is removed — only vnodes with an innerHTML prop
    // (the raw-HTML directive), which the source test forbids
    (
        "if (oldProps.innerHTML && newProps.innerHTML == null",
        1,
        "patchElement, raw-HTML prop removal",
    ),
    // runtime-dom insertStaticContent: only for Static vnodes, created only by createStaticVNode — not in the bundle
    // (hoistStatic: false, build guard; asserted below)
    (
        "templateContainer.innerHTML = unsafeToTrustedHTML(",
        1,
        "insertStaticContent",
    ),
    // runtime-dom patchDOMProp / shouldSetAsProp: the raw-HTML directive path (forbidden in the source)
    (
        "if (key === \"innerHTML\" || key === \"textContent\") {",
        1,
        "patchDOMProp",
    ),
    (
        "if (value != null) el[key] = key === \"innerHTML\" ? unsafeToTrustedHTML(value) : value;",
        1,
        "patchDOMProp",
    ),
    (
        "if (key === \"innerHTML\" || key === \"textContent\") return true;",
        1,
        "shouldSetAsProp",
    ),
    // app.mount: reads (does not write) the container's markup as a template when the root has no render function;
    // App.vue is precompiled, and the runtime-only build has no compiler for it anyway
    (
        "component.template = container.innerHTML;",
        1,
        "app.mount (read)",
    ),
    // element namespaces
    (
        "\"http://www.w3.org/1998/Math/MathML\"",
        1,
        "MathML namespace",
    ),
    ("\"http://www.w3.org/1999/xlink\"", 1, "XLink namespace"),
    // text of a console error message (never fetched)
    (
        "`https://vuejs.org/error-reference/#runtime-${type}`",
        1,
        "error reference text",
    ),
];

/// FE-1 §4 p. 4 / §8a–§8c: the built bundle (every embedded file). The only matches of FORBIDDEN allowed are the
/// listed Vue internals with their exact counts; Vue's pass-through Trusted Types policy is removed at build time; no
/// static-vnode factory is bundled; exactly one `fetch(` (api.js). A Trusted Types violation is additionally checked in
/// the browser (README, FE-1 §8c).
#[test]
fn ui_bundle_uses_no_forbidden_dom_apis() {
    let paths: Vec<&str> = zbondd::UI_FILES.iter().map(|(p, _, _)| *p).collect();
    assert_eq!(paths, ["/", "/app.js", "/style.css", "/logo-mark.png"]);
    for (path, _, bytes) in zbondd::UI_FILES {
        let mut text = strip_allowed_text(&String::from_utf8_lossy(bytes));
        if *path == "/app.js" {
            for (snippet, n, why) in VUE_INTERNAL {
                assert_eq!(
                    text.matches(snippet).count(),
                    *n,
                    "Vue internal `{why}` changed: re-audit (FE-1 §8c)"
                );
                text = text.replace(snippet, "");
            }
            assert_eq!(
                text.matches("fetch(").count(),
                1,
                "one fetch, in api.js (the rate helper only exists in the web build)"
            );
            assert!(
                !text.contains("trustedTypes"),
                "Vue's pass-through Trusted Types policy must be stripped"
            );
            // with the policy stripped the bundler folds the helper to the identity: HTML strings stay plain strings, so
            // an innerHTML assignment would be refused by `require-trusted-types-for 'script'` (fail-closed)
            assert!(
                text.contains("var unsafeToTrustedHTML = (0, (val) => val);"),
                "Trusted Types policy not stripped"
            );
            assert!(
                !text.contains("compileToFunction") && !text.contains("baseCompile"),
                "runtime-only Vue"
            );
            assert!(
                !text.contains("7650"),
                "the node is reached only through zbondd's proxy"
            );
        }
        for f in FORBIDDEN {
            assert!(!text.contains(f), "{path} contains forbidden `{f}`");
        }
    }
    // stable names, no inline script/style in the page: one module script and one stylesheet, both same-origin
    let html = String::from_utf8_lossy(zbondd::UI_FILES[0].2);
    assert_eq!(html.matches("<script").count(), 1);
    assert!(html.contains("<script type=\"module\" crossorigin src=\"/app.js\"></script>"));
    assert!(html.contains("<link rel=\"stylesheet\" crossorigin href=\"/style.css\">"));
    assert!(!html.contains("<style"));
}

/// FE-1 §8c: the build configuration keeps static hoisting off and strips Vue's Trusted Types policy; versions pinned.
#[test]
fn ui_build_config_is_pinned_and_csp_safe() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui-src");
    let cfg = std::fs::read_to_string(root.join("vite.config.js")).unwrap();
    assert!(cfg.contains("hoistStatic: false"));
    assert!(cfg.contains("vue.runtime.esm-bundler.js"));
    assert!(
        cfg.contains("__VUE_OPTIONS_API__: 'false'")
            && cfg.contains("__VUE_PROD_DEVTOOLS__: 'false'")
    );
    let pkg = std::fs::read_to_string(root.join("package.json")).unwrap();
    for dep in [
        "\"vue\": \"3.5.47\"",
        "\"vite\": \"8.4.2\"",
        "\"@vitejs/plugin-vue\": \"6.1.1\"",
    ] {
        assert!(pkg.contains(dep), "package.json must pin {dep}");
    }
    assert!(
        !pkg.contains('^') && !pkg.contains('~'),
        "exact versions only"
    );
    assert!(root.join("package-lock.json").exists());
}
