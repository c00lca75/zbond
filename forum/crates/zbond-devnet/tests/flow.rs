//! Full governance flow in-process (no sockets, no timers): the CLI commands run against the node
//! router, and every wait produces exactly one block, so the run is deterministic.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use zbond_devnet::cli;
use zbond_devnet::client::{Api, InProc};
use zbond_devnet::keys::{load_genesis, load_validator_keys};
use zbond_devnet::mockzc::MockZcash;
use zbond_devnet::node::{MsgStatus, Node, NodeCfg};
use zbond_devnet::verify::{render_html, render_text, verify, Level};
use zbond_gov_core::cbor::Value;
use zbond_gov_core::stf;

const RECIPIENT: &str = "u1-bugbounty-recipient-MOCK";

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zbond-devnet-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Env {
    demo: PathBuf,
    data: PathBuf,
    api: InProc,
}

impl Env {
    fn new(tag: &str, anchor_every: u64) -> Env {
        let root = tmp(tag);
        let demo = root.join("demo");
        let data = root.join("node");
        cli::cmd_genesis(&demo, &format!("seed-{tag}"), false).unwrap();
        let g = load_genesis(&demo.join("genesis.cbor")).unwrap();
        let keys = load_validator_keys(&demo, &g);
        assert_eq!(keys.len(), 3);
        let gb = std::fs::read(demo.join("genesis.cbor")).unwrap();
        let node = Node::open_leader(
            &data,
            Some(&gb),
            keys,
            NodeCfg {
                anchor_every,
                mine_per_block: 1,
                censor_types: vec![],
            },
        )
        .unwrap();
        Env {
            demo,
            data,
            api: InProc {
                node: Arc::new(Mutex::new(node)),
            },
        }
    }

    fn run(&self, args: &str) -> String {
        let argv: Vec<String> = args.split_whitespace().map(str::to_string).collect();
        match cli::run(&self.api, &self.demo, &argv) {
            Ok(o) => o,
            Err(e) => panic!("`zbond {args}` failed: {e}"),
        }
    }

    fn try_run(&self, args: &[&str]) -> Result<String, String> {
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        cli::run(&self.api, &self.demo, &argv)
    }

    fn node(&self) -> std::sync::MutexGuard<'_, Node> {
        self.api.node.lock().unwrap()
    }

    fn users(&self) {
        for u in ["alice", "bob", "carol"] {
            self.run(&format!("id register --user {u}"));
            self.run(&format!("name commit --user {u} --name {u}"));
            self.run(&format!("name reveal --user {u}"));
        }
        self.run("wait --blocks 3"); // nicks must predate the proposal snapshot (h − SNAP_D)
    }

    fn propose(&self, method: u64) -> String {
        let out = self
            .try_run(&[
                "propose",
                "--user",
                "alice",
                "--amount",
                "50000000",
                "--to",
                RECIPIENT,
                "--title",
                "Bug bounty pool",
                "--body",
                "Allocate 0.5 ZEC to the bug bounty",
                "--method",
                &method.to_string(),
            ])
            .unwrap();
        out.lines()
            .find_map(|l| l.strip_prefix("PID="))
            .unwrap()
            .to_string()
    }
}

fn inputs(data: &Path) -> zbond_devnet::verify::Inputs {
    zbond_devnet::load_inputs_dir(data, 30).unwrap()
}

#[test]
fn method3_full_flow_verify_restart_and_tamper() {
    let e = Env::new("m3", 30);
    e.run("fund --zat 1000000000");
    e.users();
    let pid = e.propose(3);
    e.run(&format!("vote --user alice --proposal {pid} --choice yes"));
    e.run(&format!("vote --user bob --proposal {pid} --choice no"));
    // bob changes his vote: free replacement (no second fee)
    let out = e.run(&format!("vote --user bob --proposal {pid} --choice yes"));
    assert!(out.contains("replacement, no new fee"), "{out}");
    e.run(&format!("vote --user carol --proposal {pid} --choice no"));
    dashboard_before_tally(&e, &pid);
    e.run(&format!("tally-share --member validator2 --proposal {pid}"));
    e.run(&format!("tally-share --member validator0 --proposal {pid}"));
    e.run(&format!("wait --proposal {pid} --phase decided"));
    let st = e.run(&format!("status --proposal {pid}"));
    assert!(st.contains("result: passed (yes 2 no 1 abstain 0)"), "{st}");
    e.run(&format!("confirm --validator validator0 --proposal {pid}"));
    e.run(&format!("confirm --validator validator1 --proposal {pid}"));
    let out = e.run(&format!("execute --proposal {pid}"));
    assert!(out.contains("SpendExecuted included"), "{out}");
    // signer policy: a second payout signature for the same proposal is refused
    let again = e.try_run(&["execute", "--proposal", &pid]);
    assert!(again.is_err());
    let st = e.run(&format!("status --proposal {pid}"));
    assert!(st.contains("payout: executed"), "{st}");
    e.run("wait --height 31"); // past ANCHOR_EVERY = 30
    dashboard_after_execution(&e, &pid);

    let (h, root, bal) = {
        let n = e.node();
        let s = &n.chain.st;
        // bond refunded to alice's balance; treasury paid 0.5 ZEC + mock fee
        let alice = s
            .ids
            .keys()
            .find(|id| s.id_name.contains_key(*id) && s.balances.get(*id) == Some(&100_000));
        assert!(alice.is_some(), "bond refunded");
        assert!(!n.anchors.is_empty());
        // §9 events: ProposalResult, SpendApproved, SpendDone — each anchored (proposal creation is not an event)
        assert_eq!(n.chain.events.len(), 3, "{:?}", n.chain.events);
        for h in &n.chain.events {
            assert!(
                n.anchors.iter().any(|(a, _)| a == h),
                "event block {h} anchored"
            );
        }
        (
            n.chain.height(),
            n.chain.roots.last().unwrap().1,
            n.zc.balance(RECIPIENT),
        )
    };
    assert_eq!(bal, 50_000_000, "recipient got the payout");

    // independent verification
    let r = verify(&inputs(&e.data));
    let text = render_text(&r);
    assert!(r.ok(), "{text}");
    assert!(text.contains("RESULT: OK"));
    assert!(
        r.checks
            .iter()
            .any(|c| c.name == "anchors" && c.level == Level::Ok),
        "{text}"
    );
    assert!(
        r.checks
            .iter()
            .any(|c| c.name == "payout" && c.level == Level::Ok),
        "{text}"
    );
    assert_eq!(r.height, h);
    assert!(render_html(&r).contains("VERIFIED"));

    // tamper: flip one byte in a copy of the block log → verification fails
    let mut bad = inputs(&e.data);
    let k = bad.log.len() / 2;
    bad.log[k] ^= 0x01;
    let rb = verify(&bad);
    assert!(!rb.ok(), "tampered log must fail:\n{}", render_text(&rb));

    // anchors: an anchor-shaped memo that matches no block → FAIL; a valid anchor memo paid to a foreign address is
    // not seen by the anchor scan; a log cut back to before the last event recomputes fine but misses its anchors
    {
        use zbond_devnet::mockzc::{Op, OutReq};
        let anchor_addr = e.node().chain.g.anchor_ivk.clone();
        let mut forged = inputs(&e.data);
        forged
            .zc
            .exec(Op::Pay(OutReq {
                addr: anchor_addr,
                value: 0,
                memo_hash: Some([0xAB; 32]),
            }))
            .unwrap();
        let rf = verify(&forged);
        assert!(
            rf.checks.iter().any(|c| c.name == "anchors"
                && c.level == Level::Fail
                && c.detail.contains("matches no recomputed")),
            "{}",
            render_text(&rf)
        );
        let (cid, (bh, sr)) = {
            let n = e.node();
            (n.chain.cid, n.chain.roots[0])
        };
        let mut foreign = inputs(&e.data);
        let m = zbond_gov_core::memo::anchor(&cid, 1, &bh, &sr);
        foreign
            .zc
            .exec(Op::Pay(OutReq {
                addr: "u1-someone-else-MOCK".into(),
                value: 0,
                memo_hash: Some(m),
            }))
            .unwrap();
        assert!(
            verify(&foreign).ok(),
            "an output to another address is not an anchor"
        );
        let blocks = zbond_devnet::block::split_log(&inputs(&e.data).log).unwrap();
        let last_event = *e.node().chain.events.last().unwrap();
        let mut cut = inputs(&e.data);
        cut.log = blocks[..(last_event - 1) as usize]
            .iter()
            .flat_map(|b| b.to_cbor())
            .collect();
        let rc = verify(&cut);
        assert!(
            rc.checks
                .iter()
                .any(|c| c.name == "recompute" && c.level == Level::Ok),
            "{}",
            render_text(&rc)
        );
        assert!(
            rc.checks
                .iter()
                .any(|c| c.name == "anchors" && c.level == Level::Fail),
            "rolled-back log must fail the anchors:\n{}",
            render_text(&rc)
        );
    }

    // forged Zcash view: drop the first fee payment from the scan → the treasury check fails
    let mut forged = inputs(&e.data);
    let mut j = forged.zc.to_json();
    j["txs"].as_array_mut().unwrap().remove(1);
    forged.zc = MockZcash::from_json(&j).unwrap();
    assert!(!verify(&forged).ok());

    // read-only observer of the same data dir reaches the same state
    let ro = Node::open_readonly(&e.data).unwrap();
    assert_eq!(
        (ro.chain.height(), ro.chain.roots.last().unwrap().1),
        (h, root)
    );

    // follower fed with the leader's blocks re-applies and checks them (incl. A-9.1 header check)
    let (g, blocks, zc) = {
        let n = e.node();
        (
            n.chain.g.clone(),
            n.chain.blocks.clone(),
            MockZcash::from_json(&n.zc.to_json()).unwrap(),
        )
    };
    let mut f = Node::follower(g, "http://127.0.0.1:1");
    assert_eq!(f.apply_remote(blocks, zc).unwrap(), h as usize);
    assert_eq!(f.chain.roots.last().unwrap().1, root);

    // restart: the leader reopens its data dir deterministically and keeps producing
    let demo = e.demo.clone();
    let data = e.data.clone();
    drop(e);
    let g = load_genesis(&demo.join("genesis.cbor")).unwrap();
    let mut n = Node::open_leader(
        &data,
        None,
        load_validator_keys(&demo, &g),
        NodeCfg::default(),
    )
    .unwrap();
    assert_eq!(
        (n.chain.height(), n.chain.roots.last().unwrap().1),
        (h, root)
    );
    assert!(!n.anchors.is_empty());
    n.produce_block().unwrap();
    assert_eq!(n.chain.height(), h + 1);
    assert!(verify(&inputs(&data)).ok());
}

fn get(e: &Env, path: &str) -> Result<serde_json::Value, String> {
    use zbond_devnet::client::Api as _;
    e.api.call("GET", path, None)
}

/// Dashboard data while ballots are open: members with registration heights, public participation
/// (ballot keys only) and the ballot-secrecy rule of `/block` (vote authors withheld).
fn dashboard_before_tally(e: &Env, pid: &str) {
    let s = get(e, "/status").unwrap();
    let members = s["members"].as_array().unwrap();
    assert_eq!(members.len(), 6, "3 validators + 3 users");
    let alice = members.iter().find(|m| m["nick"] == "alice").unwrap();
    let reg = alice["registered"].as_u64().unwrap();
    assert!(
        reg >= 1 && alice["name_since"].as_u64().unwrap() >= reg,
        "{alice}"
    );
    assert_eq!(alice["ed_pk"].as_str().unwrap().len(), 64);
    assert!(
        members
            .iter()
            .filter(|m| m["validator_seat"].is_u64())
            .count()
            == 3
    );
    assert!(members
        .iter()
        .filter(|m| m["validator_seat"].is_u64())
        .all(|m| m["registered"] == 0));
    // participation is public in /status as name keys only (no ciphertexts or choices of VoteEnc)
    let ballots = s["ballots"].as_array().unwrap();
    assert_eq!(ballots.iter().filter(|b| b["proposal"] == pid).count(), 3);
    assert!(ballots.iter().any(|b| b["name_key"] == alice["name_key"]));
    // inflows: the proposal bond and three ballot fees are classified from the fee_ref index
    let inflows = s["treasury"]["inflows"].as_array().unwrap();
    assert_eq!(
        inflows
            .iter()
            .filter(|i| i["kind"] == "proposal bond")
            .count(),
        1,
        "{inflows:?}"
    );
    assert_eq!(
        inflows.iter().filter(|i| i["kind"] == "ballot fee").count(),
        3,
        "{inflows:?}"
    );
    assert!(inflows.iter().any(|i| i["kind"] == "deposit"));
    assert_eq!(
        s["treasury"]["inflow_count"].as_u64().unwrap() as usize,
        inflows.len()
    );
    let p = s["proposals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == pid)
        .unwrap()
        .clone();
    assert_eq!(p["body"], "Allocate 0.5 ZEC to the bug bounty");
    // the block with the proposal lists it with author; vote blocks withhold the author
    let h = s["height"].as_u64().unwrap();
    let mut saw_prop = false;
    let mut votes = 0;
    for k in 1..=h {
        let b = get(e, &format!("/block?h={k}")).unwrap();
        assert_eq!(b["height"], k);
        assert_eq!(
            b["msgs"].as_u64().unwrap() as usize,
            b["messages"].as_array().unwrap().len()
        );
        for m in b["messages"].as_array().unwrap() {
            assert!(m.get("body").is_none() && m.get("choice").is_none());
            match m["type_name"].as_str().unwrap() {
                "Proposal" => {
                    saw_prop = true;
                    assert_eq!(m["msg_id"], pid);
                    assert_eq!(m["proposal"], pid);
                    assert_eq!(m["author_nick"], "alice");
                }
                "VoteEnc" => {
                    votes += 1;
                    assert!(
                        m["author"].is_null()
                            && m["author_nick"].is_null()
                            && m["author_withheld"] == true,
                        "{m}"
                    );
                    assert_eq!(m["proposal"], pid);
                }
                _ => assert!(m["author"].is_string()),
            }
        }
    }
    assert!(saw_prop);
    assert_eq!(votes, 4, "3 ballots + bob's replacement");
}

/// Dashboard routes after the payout: payout change classified; `/block`, `/block-list`,
/// `/find-block` return the right data and refuse invalid or unbounded input.
fn dashboard_after_execution(e: &Env, pid: &str) {
    let s = get(e, "/status").unwrap();
    let inflows = s["treasury"]["inflows"].as_array().unwrap();
    assert!(
        inflows
            .iter()
            .any(|i| i["kind"] == "payout change" && i["change_of"] == pid),
        "{inflows:?}"
    );
    let h = s["height"].as_u64().unwrap();
    let tip_hash = s["block_hash"].as_str().unwrap().to_string();

    let b = get(e, &format!("/block?h={h}")).unwrap();
    assert_eq!(b["block_hash"], tip_hash);
    assert_eq!(b["state_root"], s["state_root"]);
    assert_eq!(b["tip"], h);
    assert!(b["cert_seats"].as_array().unwrap().len() >= 2);
    for bad in ["/block", "/block?h=", "/block?h=x", "/block?h=-1"] {
        assert!(get(e, bad).unwrap_err().starts_with("HTTP 400"), "{bad}");
    }
    for missing in [
        "/block?h=0".to_string(),
        format!("/block?h={}", h + 1),
        "/block?h=18446744073709551615".into(),
    ] {
        assert!(
            get(e, &missing).unwrap_err().starts_with("HTTP 404"),
            "{missing}"
        );
    }

    let l = get(e, "/block-list").unwrap();
    let rows = l["blocks"].as_array().unwrap();
    assert_eq!(rows.len(), 25);
    assert_eq!(rows[0]["height"], h);
    assert_eq!(rows[0]["block_hash"], tip_hash);
    assert_eq!(rows[24]["height"], h - 24);
    let l = get(e, "/block-list?before=5&limit=100").unwrap();
    let hs: Vec<u64> = l["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["height"].as_u64().unwrap())
        .collect();
    assert_eq!(hs, vec![4, 3, 2, 1]);
    assert_eq!(
        get(e, "/block-list?before=1").unwrap()["blocks"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    assert_eq!(
        get(e, "/block-list?before=99999999999").unwrap()["blocks"][0]["height"],
        h
    );
    for bad in [
        "/block-list?limit=0",
        "/block-list?limit=101",
        "/block-list?limit=1000000",
        "/block-list?before=x",
    ] {
        assert!(get(e, bad).unwrap_err().starts_with("HTTP 400"), "{bad}");
    }

    let f = get(
        e,
        &format!("/find-block?prefix={}", tip_hash[..10].to_uppercase()),
    )
    .unwrap();
    assert_eq!(f["blocks"][0]["height"], h);
    let f = get(e, &format!("/find-block?prefix={tip_hash}")).unwrap();
    assert_eq!(f["blocks"].as_array().unwrap().len(), 1);
    // every block hash starts with one of 16 digits: a 6-digit prefix hits at most FIND_BLOCK_MAX
    for d in "0123456789abcdef".chars() {
        let f = get(
            e,
            &format!("/find-block?prefix={}", d.to_string().repeat(6)),
        )
        .unwrap();
        assert!(f["blocks"].as_array().unwrap().len() <= zbond_devnet::api::FIND_BLOCK_MAX);
    }
    for bad in [
        "/find-block",
        "/find-block?prefix=abcde",
        "/find-block?prefix=zzzzzz",
        &format!("/find-block?prefix={tip_hash}0"),
    ] {
        assert!(get(e, bad).unwrap_err().starts_with("HTTP 400"), "{bad}");
    }
}

#[test]
fn method1_flow_and_atomic_rejections() {
    let e = Env::new("m1", 30);
    e.run("fund --zat 1000000000");
    e.users();
    let pid = e.propose(1);
    e.run(&format!("vote --user alice --proposal {pid} --choice yes"));
    e.run(&format!("vote --user bob --proposal {pid} --choice yes"));
    e.run(&format!("vote --user carol --proposal {pid} --choice no"));

    // A message with a broken signature and a message failing the STF are dropped from the block,
    // the block stays valid.
    let (bad_sig, early_reveal) = {
        let n = e.node();
        let cid = n.chain.cid;
        let k = zbond_devnet::keys::KeyFile::load(&e.demo, "alice")
            .unwrap()
            .key();
        let mut env = zbond_gov_core::stf::unsigned_envelope(
            stf::T_NAME_COMMIT,
            k.id(),
            Value::umap(vec![(0, Value::bytes(&[9; 32]))]),
        );
        k.sign(&cid, &mut env);
        env.mldsa_sig[5] ^= 1;
        let reveal = zbond_devnet::client::signed_env(
            &k,
            &cid,
            stf::T_VOTE_REVEAL,
            Value::umap(vec![
                (0, Value::bytes(&hex::decode(&pid).unwrap())),
                (1, Value::Uint(1)),
                (2, Value::bytes(&[0; 32])),
                (
                    3,
                    Value::bytes(&zbond_gov_core::hash::h("ZKF_NameKey_v1", b"alice")),
                ),
            ]),
        );
        (env.to_cbor(), reveal)
    };
    let (id1, id2, h0) = {
        let mut n = e.node();
        let a = n.submit(bad_sig).unwrap();
        let b = n.submit(early_reveal).unwrap();
        let h0 = n.chain.height();
        n.produce_block().unwrap();
        (a, b, h0)
    };
    {
        let n = e.node();
        assert_eq!(n.chain.height(), h0 + 1);
        assert_eq!(
            n.status_of(&id1),
            Some(&MsgStatus::Rejected(zbond_devnet::util::E_SIG))
        );
        assert_eq!(
            n.status_of(&id2),
            Some(&MsgStatus::Rejected(zbond_gov_core::codes::E_WINDOW))
        );
        assert!(n.chain.blocks.last().unwrap().msgs.is_empty());
    }

    for u in ["alice", "bob", "carol"] {
        e.run(&format!("reveal --user {u} --proposal {pid}"));
    }
    e.run(&format!("wait --proposal {pid} --phase decided"));
    let st = e.run(&format!("status --proposal {pid}"));
    assert!(st.contains("result: passed (yes 2 no 1 abstain 0)"), "{st}");
    // only one confirmation → not approved (need = 2)
    e.run(&format!("confirm --validator validator1 --proposal {pid}"));
    let out = e.try_run(&["execute", "--proposal", &pid]);
    assert!(out.unwrap_err().contains("not approved"));
    let r = verify(&inputs(&e.data));
    assert!(r.ok(), "{}", render_text(&r));
    assert!(render_text(&r).contains("not approved"));

    // А-15.8: a lying node claims the payout is approved (status 1). The CLI collector believes it, but
    // every `zbond-signer` replays the chain itself and refuses (P1); no signature is produced.
    let liar = LyingApi { inner: &e.api };
    let argv: Vec<String> = ["execute", "--proposal", &pid]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let err = cli::run(&liar, &e.demo, &argv).unwrap_err();
    assert!(err.contains("P1") && err.contains("own replay"), "{err}");
    assert!(
        !std::fs::read_to_string(e.demo.join("signer-validator0.journal"))
            .unwrap_or_default()
            .contains(&pid)
    );
    // Same for a confirmation of a proposal the node pretends is still open for confirms.
    let argv: Vec<String> = ["confirm", "--validator", "validator2", "--proposal", &pid]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let err = cli::run(&e.api, &e.demo, &argv).unwrap_err();
    assert!(err.contains("own replay"), "{err}");
    let _ = e.api.max_idles();
}

/// A node that lies in `/status`: every pending spend is reported as approved.
struct LyingApi<'a> {
    inner: &'a InProc,
}

impl Api for LyingApi<'_> {
    fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<serde_json::Value, String> {
        let mut r = self.inner.call(method, path, body)?;
        if path == "/status" {
            if let Some(a) = r["pending"].as_array_mut() {
                for p in a {
                    p["status"] = serde_json::json!(1);
                }
            }
        }
        Ok(r)
    }
    fn idle(&self) {
        self.inner.idle()
    }
}

#[test]
fn http_api_checks_host_header() {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        zbond_devnet::http::serve(l, |_| (200, serde_json::json!({"ok": true})))
    });
    let url = format!("http://127.0.0.1:{port}");
    assert_eq!(
        zbond_devnet::http::call(&url, "GET", "/status", None).unwrap()["ok"],
        true
    );
    // DNS rebinding: a foreign Host header is refused
    let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        s,
        "GET /status HTTP/1.1\r\nHost: evil.example:{port}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut resp = String::new();
    s.read_to_string(&mut resp).unwrap();
    assert!(resp.starts_with("HTTP/1.1 421"), "{resp}");
    let raw = |req: String| {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(req.as_bytes()).unwrap();
        let mut resp = String::new();
        let _ = s.read_to_string(&mut resp);
        resp
    };
    // А-15.1 CSRF: a web page's POST (simple text/plain, or with Origin) is refused
    let r = raw(format!("POST /zc/pay HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: text/plain\r\nContent-Length: 2\r\n\r\n{{}}"));
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");
    let r = raw(format!("POST /zc/pay HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}"));
    assert!(r.starts_with("HTTP/1.1 403"), "{r}");
    assert_eq!(
        zbond_devnet::http::call(&url, "POST", "/x", Some(&serde_json::json!({}))).unwrap()["ok"],
        true
    );
    // А-15.2: an oversized header line is refused, not buffered
    let r = raw(format!(
        "GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX: {}\r\n\r\n",
        "a".repeat(20_000)
    ));
    assert!(r.starts_with("HTTP/1.1 431"), "{r}");
}

/// А-15.10: a crash between the block log and the mock Zcash journal (the anchor of block 30 never reached the
/// journal) is repaired at restart: the leader sends the missing anchor and the verifier passes.
#[test]
fn restart_repairs_a_missing_anchor() {
    let e = Env::new("anchor-repair", 30);
    for _ in 0..30 {
        e.node().produce_block().unwrap();
    }
    assert!(e.node().anchors.iter().any(|a| a.0 == 30));
    let (demo, data) = (e.demo.clone(), e.data.clone());
    drop(e);
    // the crash: drop the last journal line (block 30's anchor payment)
    let zp = data.join("zc.jsonl");
    let txt = std::fs::read_to_string(&zp).unwrap();
    let mut lines: Vec<&str> = txt.lines().collect();
    assert!(
        lines.last().unwrap().contains("Pay") || lines.last().unwrap().contains("pay"),
        "{:?}",
        lines.last()
    );
    lines.pop();
    std::fs::write(&zp, lines.join("\n") + "\n").unwrap();
    let g = load_genesis(&demo.join("genesis.cbor")).unwrap();
    let n = Node::open_leader(
        &data,
        None,
        load_validator_keys(&demo, &g),
        NodeCfg::default(),
    )
    .unwrap();
    assert!(n.anchors.iter().any(|a| a.0 == 30), "anchor 30 sent again");
    drop(n);
    let r = verify(&inputs(&data));
    assert!(r.ok(), "{}", render_text(&r));
}
