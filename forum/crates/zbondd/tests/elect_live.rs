//! А-85: arbiter elections from zbondd against a live devnet node (in-process, over HTTP, blocks every 150 ms).
//!
//! Two sealed escrows complete on the forum chain (seals by the zbondd identities, validator acks, `t_seal` equal
//! `EscrowDone` votes): Ann ↔ Cid and Bo ↔ Dee. Then, through zbondd's own API and its trusted-window confirmations:
//! Ann stands; Bo binds his deal to his reputation key and casts a zero-knowledge ballot for Ann. The chain counts it
//! under the poll nullifier, never under Bo's ID, and the ballot's author is a throwaway ID. Cid, Ann's partner,
//! cannot vote on her (conflict of interest), and a member without deals cannot stand.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rand_core::OsRng;
use serde_json::{json, Value};
use zbond_deal_chat::keys::Party;
use zbond_devnet::client::{submit_wait, InProc};
use zbond_devnet::keys::{load_genesis, load_validator_keys};
use zbond_devnet::node::{Node, NodeCfg as DevCfg};
use zbond_escrow_seal as es;
use zbond_gov_core::escrow::EscBody;
use zbondd::http::Request;
use zbondd::node::NodeCfg;
use zbondd::Daemon;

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

struct Ui {
    d: Daemon,
    token: String,
    host: String,
}

impl Ui {
    fn new(root: &Path, who: &str, seed: [u8; 32], port: u16, node: u16) -> Ui {
        let relay = root.join("relay");
        zbond_chat::init(&root.join(who), &relay, Some(seed)).unwrap();
        let d = Daemon::new(&root.join(who), &relay, port)
            .unwrap()
            .with_node(NodeCfg::new(node))
            .unwrap();
        let host = format!("127.0.0.1:{port}");
        let mut u = Ui {
            d,
            token: String::new(),
            host,
        };
        let url = u.d.new_pairing();
        let code = url.split("#pair=").nth(1).unwrap().to_string();
        let (_, v) = u.call("POST", "/api/pair", Some(json!({ "code": code })));
        u.token = v["token"].as_str().unwrap().to_string();
        u
    }
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let origin = format!("http://{}", self.host);
        let auth = format!("Bearer {}", self.token);
        let mut h: Vec<(&str, &str)> =
            vec![("Host", &self.host), ("Sec-Fetch-Site", "same-origin")];
        if method == "POST" {
            h.push(("Origin", &origin));
            h.push(("Content-Type", "application/json"));
        }
        if !self.token.is_empty() {
            h.push(("Authorization", &auth));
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
    fn elect(&self) -> Value {
        let (st, v) = self.call("GET", "/api/elect", None);
        assert_eq!(st, 200, "{v}");
        v
    }
    /// A privileged request: returns what the trusted window shows, then approves it there.
    fn approve(&self, path: &str, body: Value) -> (String, String) {
        let (st, v) = self.call("POST", path, Some(body));
        assert_eq!(st, 200, "{path}: {v}");
        let id = v["pending"].as_u64().expect("goes to the trusted window");
        let shown = self.d.pending_display(id).unwrap();
        (shown, self.d.confirm(id, true))
    }
    fn sync_until(&self, what: &str, f: impl Fn(&Value) -> bool) -> Value {
        let t = Instant::now();
        loop {
            self.call("POST", "/api/sync", Some(json!({})));
            let v = self.elect();
            if f(&v) {
                return v;
            }
            assert!(t.elapsed() < Duration::from_secs(120), "{what}: {v}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn run(api: &InProc, demo: &Path, args: &str) -> String {
    let argv: Vec<String> = args.split_whitespace().map(str::to_string).collect();
    zbond_devnet::cli::run(api, demo, &argv).unwrap_or_else(|e| panic!("`zbond {args}`: {e}"))
}

/// A sealed escrow between two zbondd identities, completed on the forum chain.
fn completed_escrow(api: &InProc, demo: &Path, buyer: &Party, seller: &Party, tag: u8) {
    let g = load_genesis(&demo.join("genesis.cbor")).unwrap();
    let cid = g.chain_id();
    let (b, s) = (buyer.id(), seller.id());
    let ctx = es::ctx_hash(&cid, &[tag; 32], &[tag ^ 0x55; 32], &b, &s);
    let (d1, d2, gr) = loop {
        let d1 = es::Dealer::new(1, ctx, &mut OsRng).unwrap();
        let d2 = es::Dealer::new(2, ctx, &mut OsRng).unwrap();
        if let Ok(gr) = es::Group::new(&d1.reveal, &d2.reveal) {
            break (d1, d2, gr);
        }
    };
    let sh = [tag; 32];
    let cfg = g.escrow.clone().unwrap();
    for (p, d, peer) in [(buyer, &d1, s), (seller, &d2, b)] {
        let mut body = es::build_seal(
            d, &gr, &peer, &cid, &sh, cfg.t_seal, &cfg.kem, None, &mut OsRng,
        )
        .unwrap();
        if let EscBody::Seal { epoch, .. } = &mut body {
            *epoch = Some(0);
        }
        let env = zbondd::forum_chain::sign_envelope(p, &cid, body.typ(), body.to_value());
        submit_wait(api, &env.to_cbor()).unwrap();
    }
    let shx = hex::encode(sh);
    for v in 0..3 {
        run(
            api,
            demo,
            &format!("escrow ack --validator validator{v} --setup {shx}"),
        );
    }
    let tx = hex::encode([tag ^ 0xAA; 32]);
    for v in 0..2 {
        run(
            api,
            demo,
            &format!("escrow done --validator validator{v} --setup {shx} --txid {tx}"),
        );
    }
    assert!(run(api, demo, &format!("escrow status --setup {shx}")).contains("PHASE=done"));
}

#[test]
fn elections_from_zbondd() {
    let root: PathBuf = std::env::temp_dir().join(format!("zbondd-elect-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let demo = root.join("demo");
    // a long vote window (1 deal, 2 points, 2000 blocks): under a loaded machine 40 blocks of 150 ms pass too fast
    if std::env::var("ZBOND_DEMO_ELECT").is_err() {
        std::env::set_var("ZBOND_DEMO_ELECT", "1,2,2000");
    }
    zbond_devnet::cli::cmd_genesis_with(
        &demo,
        "seed-zbondd-elect",
        false,
        zbond_devnet::keys::EscrowGenesis::Sealed,
    )
    .unwrap();
    let g = load_genesis(&demo.join("genesis.cbor")).unwrap();
    let e = g.escrow.as_ref().unwrap().elect.clone().unwrap();
    assert!(e.zk, "the demo genesis elects with zero-knowledge ballots");
    let gb = std::fs::read(demo.join("genesis.cbor")).unwrap();
    let node = Node::open_leader(
        &root.join("node"),
        Some(&gb),
        load_validator_keys(&demo, &g),
        DevCfg {
            anchor_every: 0,
            mine_per_block: 1,
            censor_types: vec![],
        },
    )
    .unwrap();
    let node = Arc::new(Mutex::new(node));
    let api = InProc { node: node.clone() };
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = l.local_addr().unwrap().port();
    let n2 = node.clone();
    std::thread::spawn(move || {
        zbond_devnet::http::serve(l, move |r| zbond_devnet::api::handle(&n2, r))
    });
    let n3 = node.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(150));
        let _ = n3.lock().unwrap().produce_block();
    });

    let seeds = [[0xA1; 32], [0xB2; 32], [0xC3; 32], [0xD4; 32], [0xE5; 32]];
    let [ann, bo, cid_p, dee, eve] = seeds.map(|s| Party::from_seed(&s));
    let cid = g.chain_id();
    for p in [&ann, &bo, &cid_p, &dee, &eve] {
        submit_wait(&api, &zbondd::forum_chain::id_register(p, &cid).to_cbor()).unwrap();
    }
    completed_escrow(&api, &demo, &ann, &cid_p, 0x31);
    completed_escrow(&api, &demo, &bo, &dee, 0x32);

    let base = 18900 + (std::process::id() % 50) as u16 * 5;
    let ua = Ui::new(&root, "ann", seeds[0], base, port);
    let ub = Ui::new(&root, "bo", seeds[1], base + 1, port);
    let uc = Ui::new(&root, "cid", seeds[2], base + 2, port);
    let ue = Ui::new(&root, "eve", seeds[4], base + 3, port);
    assert_eq!(ua.d.my_id(), hex::encode(ann.id()));

    // status from the own replay
    let v = ua.elect();
    assert_eq!(v["available"], true, "{v}");
    assert_eq!(v["zk"], true);
    assert_eq!(v["me"]["deal_rep"], 1, "{v}");
    assert_eq!(v["me"]["unbound"], 1, "{v}");

    // no deals: the window is not even offered
    let (st, r) = ue.call("POST", "/api/elect/stand", Some(json!({})));
    assert_eq!(st, 409, "{r}");
    assert!(r.to_string().contains("standing needs"), "{r}");

    // Bo binds his deal (RepKey, then RepBind on a later sync)
    let (shown, done) = ub.approve("/api/elect/bind", json!({}));
    assert!(
        shown.contains("RepKey (once)") && shown.contains("not yet bound  1"),
        "{shown}"
    );
    assert!(done.contains("binding 1 deals"), "{done}");
    let v = ub.sync_until("Bo's deal is bound", |v| {
        v["me"]["bound"] == 1 && v["queued"]["binding"] == false
    });
    assert_eq!(v["me"]["rep_key"], true);
    assert_eq!(v["me"]["unbound"], 0);

    // Cid binds too (before any poll opens: only deals bound by then count in it)
    uc.approve("/api/elect/bind", json!({}));
    uc.sync_until("Cid's deal is bound", |v| v["me"]["bound"] == 1);
    // Ann stands
    let (shown, done) = ua.approve("/api/elect/stand", json!({}));
    assert!(shown.starts_with("STAND AS AN ARBITER"), "{shown}");
    assert!(done.contains("ArbStand posted"), "{done}");
    let v = ua.sync_until("Ann's poll opens", |v| v["me"]["standing"] == true);
    let ann_hex = hex::encode(ann.id());
    assert!(v["polls"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["target"] == ann_hex.as_str() && p["mine"] == true && p["open"] == true));

    // Cid dealt with Ann: excluded from her vote
    let (st, r) = uc.call(
        "POST",
        "/api/elect/vote",
        Some(json!({ "target": ann_hex, "choice": "yes" })),
    );
    assert_eq!(st, 409, "{r}");
    assert!(r.to_string().contains("E_ARB_ELECT"), "{r}");

    // Dee binds only after the poll opened: the poll counts the tree as it was at ArbStand
    let ud = Ui::new(&root, "dee", seeds[3], base + 4, port);
    ud.approve("/api/elect/bind", json!({}));
    ud.sync_until("Dee's deal is bound", |v| v["me"]["bound"] == 1);
    let (st, r) = ud.call(
        "POST",
        "/api/elect/vote",
        Some(json!({ "target": ann_hex, "choice": "yes" })),
    );
    assert_eq!(st, 409, "{r}");
    assert!(r.to_string().contains("E_ARB_REP"), "{r}");

    // video (not in check.sh): ZBONDD_ELECT_HOLD_AT=vote serves Bo's zbondd before his ballot, so a person (or a recording
    // script) votes in the real UI; see `hold`
    if std::env::var("ZBONDD_ELECT_HOLD_AT").as_deref() == Ok("vote") {
        let secs = std::env::var("ZBONDD_ELECT_HOLD").map_or(300, |s| s.parse().unwrap_or(300));
        hold(ub.d, base + 1, secs);
        return;
    }

    // Bo's zero-knowledge ballot for Ann
    let before: Vec<_> = node.lock().unwrap().chain.st.ids.keys().copied().collect();
    let (shown, done) = ub.approve(
        "/api/elect/vote",
        json!({ "target": ann_hex, "choice": "yes" }),
    );
    assert!(shown.starts_with("SECRET VOTE ON AN ARBITER"), "{shown}");
    assert!(
        shown.contains("my choice  YES")
            && shown.contains("from 1 of my deals")
            && shown.contains("throwaway ID"),
        "{shown}"
    );
    assert!(done.contains("secret ballot queued"), "{done}");
    ub.sync_until("Bo's ballot is on chain", |v| {
        v["polls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["target"] == ann_hex.as_str() && p["ballots"] == 1)
            && v["queued"]["votes"] == 0
    });

    // only Bo's own zbondd sees that it is his ballot (it alone can compute his nullifier)
    let mine = |u: &Ui| {
        u.elect()["polls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["target"] == ann_hex.as_str())
            .unwrap()["voted"]
            .clone()
    };
    assert_eq!(mine(&ub), true);
    assert_eq!(mine(&uc), false);
    // removal vote on a genesis arbiter: Eve has no deals, Bo may call it (his ID is public as the caller)
    let v = ub.elect();
    let arb0 = v["arbiters"][0]["id"].as_str().unwrap().to_string();
    let (st, r) = ue.call("POST", "/api/elect/recall", Some(json!({ "target": arb0 })));
    assert_eq!(st, 409, "{r}");
    assert!(r.to_string().contains("calling a vote needs"), "{r}");
    let (shown, done) = ub.approve("/api/elect/recall", json!({ "target": arb0 }));
    assert!(
        shown.starts_with("CALL A VOTE TO REMOVE AN ARBITER"),
        "{shown}"
    );
    assert!(done.contains("ArbRecall posted"), "{done}");
    ub.sync_until("the removal vote opens", |v| {
        v["polls"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["target"] == arb0.as_str() && p["kind"] == "recall")
            && v["arbiters"][0]["poll"] == true
    });

    // on chain: one voter key, not Bo's ID; the ballot's author is a fresh ID that only registered itself
    let n = node.lock().unwrap();
    let p = n.chain.st.arbs[&ann.id()].poll.clone().unwrap();
    assert_eq!(p.voters.len(), 1);
    let (nu, w) = p.voters.iter().next().unwrap();
    assert_ne!(*nu, bo.id());
    assert!(*w >= 1);
    let new: Vec<_> = n
        .chain
        .st
        .ids
        .keys()
        .filter(|i| !before.contains(i))
        .collect();
    assert_eq!(new.len(), 1, "one throwaway ID registered for the ballot");
    assert!(![ann.id(), bo.id(), cid_p.id(), dee.id(), eve.id()].contains(new[0]));
    drop(n);

    // screenshots (not in check.sh): ZBONDD_ELECT_HOLD=<secs> serves Bo's zbondd on 127.0.0.1:<port> for that long and
    // writes its pairing URL to ZBONDD_ELECT_HOLD_URL
    if let Ok(secs) = std::env::var("ZBONDD_ELECT_HOLD") {
        hold(ub.d, base + 1, secs.parse().unwrap_or(60));
    }
}

/// Serves `d` on `port` for `secs`. With `ZBONDD_ELECT_HOLD_TW=<file>` it also stands in for the trusted window: each
/// confirmation zbondd would print is appended to the file, and it is approved once `<file>.yes` names its number (a
/// recording script shows the text first).
fn hold(d: Daemon, port: u16, secs: u64) {
    let d = Arc::new(d);
    let l = zbondd::bind(port).unwrap();
    if let Ok(f) = std::env::var("ZBONDD_ELECT_HOLD_URL") {
        std::fs::write(f, d.new_pairing()).unwrap();
    }
    if let Ok(tw) = std::env::var("ZBONDD_ELECT_HOLD_TW") {
        let d = d.clone();
        std::thread::spawn(move || {
            use std::io::Write;
            let log = |t: &str| {
                let mut f = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&tw)
                    .unwrap();
                f.write_all(t.as_bytes()).unwrap();
            };
            // ids are sequential; the ones before the hold were approved by the test itself
            let mut next = (1..1000u64)
                .filter(|&i| d.pending_display(i).is_some())
                .max()
                .unwrap_or(0)
                + 1;
            loop {
                std::thread::sleep(Duration::from_millis(200));
                let Some(text) = d.pending_display(next) else {
                    continue;
                };
                log(&format!("CONFIRM #{next}\n{text}\n"));
                let yes = format!("{tw}.yes");
                while !std::fs::read_to_string(&yes)
                    .is_ok_and(|s| s.split_whitespace().any(|x| x == next.to_string()))
                {
                    std::thread::sleep(Duration::from_millis(100));
                }
                log(&format!("#{next}: {}\n", d.confirm(next, true)));
                next += 1;
            }
        });
    }
    l.set_nonblocking(true).unwrap();
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        match l.accept() {
            Ok((mut s, _)) => {
                s.set_nonblocking(false).unwrap();
                let d = d.clone();
                std::thread::spawn(move || {
                    if let Ok(r) = zbondd::http::read_request(&mut s) {
                        let _ = zbondd::http::write_response(&mut s, &d.handle(&r));
                    }
                });
            }
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}
