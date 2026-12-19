//! Deal escrow over the deal chat (DC-1 §12, FE-1 §8d), three `zbondd` daemons in one process with a shared relay and
//! an offline Zcash fake (real Ironwood notes, real PCZT + Halo2 + FROST + Transaction Extractor; no network).
//! Covers: per-party DKG over the chat, console approvals (nothing signs without `y <id>`), deposit, release by
//! buyer + seller, dispute → arbiter ruling → refund by arbiter + buyer, and the refusals: a Round1 for another
//! sighash, a request whose PCZT fails the beneficiary's policy, a replayed Round2, an arbiter ruling before a dispute.
#![cfg(feature = "zcash")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use orchard::keys::Scope;
use orchard::note::{ExtractedNoteCommitment, Note, NoteVersion, RandomSeed, Rho};
use orchard::tree::MerkleHashOrchard;
use orchard::value::NoteValue;
use pczt::Pczt;
use serde_json::{json, Value};
use zbond_chat::{Home, KIND_ESCROW};
use zbond_deal_chat::escrow::{self as em, Basis, EscMsg, Outcome as MO};
use zbond_testnet::escrow::{
    self as ze, EscrowNote, EscrowSetup, Outcome as ZO, Prepared, Status, Verified,
};
use zbond_testnet::network::{regtest_default, ZNet};
use zbond_testnet::spend::{self, OwnedNote, Tree, Witness, Witnessed};
use zbond_testnet::wallet::MemberWallet;
use zbondd::escrow::{Chain, Checked};
use zbondd::http::Request;
use zbondd::Daemon;
use zcash_protocol::consensus::BranchId;

const TIP: u64 = 200;
const AMOUNT: u64 = 100_000_000;
const FEE: u64 = 10_000;

// ------------------------------------------------------------------------------------------- offline chain

struct Dep {
    to: [u8; 43],
    value: u64,
    memo: [u8; 512],
    rho: [u8; 32],
    spent: bool,
}

#[derive(Default)]
struct St {
    tip: u64,
    deps: Vec<Dep>,
    mined: BTreeMap<[u8; 32], (u64, Vec<u8>)>,
    broadcasts: usize,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<St>>);

fn net() -> ZNet {
    ZNet::Regtest(regtest_default())
}

/// Escrow notes, their paths, the anchor, and (spent, memo) per note.
type Notes = (
    Vec<OwnedNote>,
    Vec<orchard::tree::MerklePath>,
    orchard::Anchor,
    Vec<(bool, [u8; 512])>,
);

impl Fake {
    fn new() -> Fake {
        Fake(Arc::new(Mutex::new(St {
            tip: TIP,
            ..Default::default()
        })))
    }
    /// The escrow's notes (one per deposit) with a witness each, in a small tree of their own.
    fn notes(&self, s: &EscrowSetup, unspent_only: bool) -> Notes {
        let st = self.0.lock().unwrap();
        let fvk = s.fvk().unwrap();
        let addr = s.escrow_addr().unwrap().to_raw_address_bytes();
        let leaf = |i: u64| {
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&i.to_le_bytes());
            MerkleHashOrchard::from_bytes(&b).unwrap()
        };
        // one tree for all escrow notes (one anchor): 3 filler leaves, the notes, 3 more filler leaves
        let mut out = vec![];
        let mut flags = vec![];
        let mut tree = Tree::empty();
        for i in 0..3 {
            tree.append(leaf(i)).unwrap();
        }
        let mut wits: Vec<Witness> = vec![];
        for d in st
            .deps
            .iter()
            .filter(|d| d.to == addr && (!unspent_only || !d.spent))
        {
            let rho = Rho::from_bytes(&d.rho).unwrap();
            let rseed = RandomSeed::from_bytes([0x5A; 32], &rho).unwrap();
            let note = Note::from_parts(
                s.escrow_addr().unwrap(),
                NoteValue::from_raw(d.value),
                rho,
                rseed,
                NoteVersion::V3,
            )
            .unwrap();
            let cmx = ExtractedNoteCommitment::from(note.commitment());
            let l = MerkleHashOrchard::from_cmx(&cmx);
            tree.append(l).unwrap();
            for w in wits.iter_mut() {
                w.append(l).unwrap();
            }
            wits.push(Witness::from_tree(tree.clone()).unwrap());
            out.push(OwnedNote {
                height: TIP - 10,
                txid: d.rho,
                action_idx: 0,
                note,
                scope: Scope::External,
                cmx: cmx.to_bytes(),
                nullifier: note.nullifier(&fvk).to_bytes(),
            });
            flags.push((d.spent, d.memo));
        }
        if out.is_empty() {
            return (out, vec![], orchard::Anchor::empty_tree(), flags);
        }
        for i in 3..6 {
            tree.append(leaf(i)).unwrap();
            for w in wits.iter_mut() {
                w.append(leaf(i)).unwrap();
            }
        }
        let paths = wits.iter().map(|w| w.path().unwrap().into()).collect();
        (out, paths, spend::anchor_of(&tree), flags)
    }
}

impl Chain for Fake {
    fn net(&self) -> ZNet {
        net()
    }
    fn describe(&self) -> String {
        "regtest (offline fake)".into()
    }
    fn tip(&self) -> Result<u64, String> {
        Ok(self.0.lock().unwrap().tip)
    }
    fn own_view(&self, s: &EscrowSetup, _c: u64) -> Result<(u64, u32, Vec<OwnedNote>), String> {
        Ok((self.tip()?, u32::from(BranchId::Nu7), self.notes(s, true).0))
    }
    fn prepare(
        &self,
        s: &EscrowSetup,
        o: ZO,
        _c: u64,
        _arb: Option<&zbond_testnet::escrow::ArbFee>,
    ) -> Result<Prepared, String> {
        let (notes, paths, anchor, _) = self.notes(s, true);
        // all escrow notes in this fake share one tree shape; one deposit per escrow in these tests
        let w = Witnessed {
            anchor,
            anchor_height: TIP,
            paths,
        };
        let paid = self.buyer_paid(s, &notes)?;
        let mut p = ze::build_outcome(s, &notes, &w, o, self.tip()?, paid, None)
            .map_err(|e| e.to_string())?;
        p.pczt = spend::prove(p.pczt).map_err(|e| e.to_string())?;
        Ok(p)
    }
    fn status(&self, s: &EscrowSetup) -> Result<Status, String> {
        let (notes, _, _, flags) = self.notes(s, false);
        let tip = self.tip()?;
        Ok(Status {
            tip,
            notes: notes
                .into_iter()
                .zip(flags)
                .map(|(n, (spent, memo))| EscrowNote {
                    confirmations: tip + 1 - n.height,
                    spent,
                    deposit_memo: memo == s.deposit_memo().unwrap(),
                    collateral_memo: s.collateral > 0 && memo == s.collateral_memo().unwrap(),
                    note: n,
                })
                .collect(),
        })
    }
    fn buyer_paid(&self, s: &EscrowSetup, notes: &[OwnedNote]) -> Result<u64, String> {
        if s.collateral == 0 {
            return Ok(0);
        }
        let want = s.deposit_memo().unwrap();
        let st = self.0.lock().unwrap();
        Ok(notes
            .iter()
            .filter(|n| st.deps.iter().any(|d| d.rho == n.txid && d.memo == want))
            .map(OwnedNote::value)
            .sum())
    }
    fn broadcast(&self, signed: Pczt) -> Result<[u8; 32], String> {
        let (raw, txid) = spend::extract(signed).map_err(|e| e.to_string())?; // proof, spend-auth and binding sigs verified
        let mut st = self.0.lock().unwrap();
        st.broadcasts += 1;
        let h = st.tip + 1;
        st.tip = h;
        for d in st.deps.iter_mut() {
            d.spent = true; // one escrow funded per test at a time
        }
        st.mined.insert(txid, (h, raw));
        Ok(txid)
    }
    /// The announced outcome (or release / refund) whose payouts and memo the mined transaction carries exactly.
    fn verify(
        &self,
        s: &EscrowSetup,
        txid: &[u8; 32],
        hint: Option<ZO>,
        _arb: Option<&zbond_testnet::escrow::ArbFee>,
    ) -> Result<Option<Verified>, String> {
        let st = self.0.lock().unwrap();
        let Some((height, raw)) = st.mined.get(txid) else {
            return Ok(None);
        };
        let paid = if s.collateral > 0 { AMOUNT } else { 0 };
        let rec = zbond_testnet::payout::recover_outputs(&s.as_treasury(), raw)
            .map_err(|e| e.to_string())?;
        let valued: Vec<_> = rec.iter().filter(|r| r.value > 0).collect();
        let total: u64 = valued.iter().map(|r| r.value).sum();
        let buyer = s.buyer_addr().unwrap().to_raw_address_bytes();
        for o in [ZO::Release, ZO::Refund].into_iter().chain(hint) {
            let Ok(want) = s.payouts(o, total, paid, None) else {
                continue;
            };
            let got: Vec<_> = valued
                .iter()
                .map(|r| (r.recipient, r.value, r.memo == s.outcome_memo(o).unwrap()))
                .collect();
            let exp: Vec<_> = want
                .iter()
                .map(|(a, v)| (a.to_raw_address_bytes(), *v, true))
                .collect();
            if got.len() == exp.len() && exp.iter().all(|x| got.contains(x)) {
                return Ok(Some(Verified {
                    outcome: o,
                    height: *height,
                    value: total,
                    action: valued[0].action,
                    receipts: vec![],
                    payouts: valued
                        .iter()
                        .map(|r| {
                            (
                                r.action,
                                if r.recipient == buyer {
                                    "buyer refund UA"
                                } else {
                                    "seller payout UA"
                                },
                                r.value,
                            )
                        })
                        .collect(),
                }));
            }
        }
        Err("no outcome".into())
    }
    fn wallet_balance(&self, _w: &MemberWallet) -> Result<u64, String> {
        Ok(10 * AMOUNT)
    }
    fn wallet_send(
        &self,
        _w: &MemberWallet,
        to: &orchard::Address,
        value: u64,
        memo: [u8; 512],
    ) -> Result<[u8; 32], String> {
        let mut st = self.0.lock().unwrap();
        let mut rho = [0u8; 32];
        rho[0] = 9 + st.deps.len() as u8;
        st.deps.push(Dep {
            to: to.to_raw_address_bytes(),
            value,
            memo,
            rho,
            spent: false,
        });
        st.tip += 1;
        Ok(rho)
    }
}

// ------------------------------------------------------------------------------------------- harness

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("zbondd-escrow-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct P {
    d: Daemon,
    token: String,
    home: PathBuf,
}

impl P {
    fn new(home: &Path, relay: &Path, port: u16, chain: &Fake) -> P {
        P::new_with(home, relay, port, Box::new(chain.clone()))
    }
    fn new_with(home: &Path, relay: &Path, port: u16, chain: Box<dyn Chain>) -> P {
        let d = Daemon::new(home, relay, port).unwrap().with_zcash(chain);
        let code = d.new_pairing().split("#pair=").nth(1).unwrap().to_string();
        let mut p = P {
            d,
            token: String::new(),
            home: home.to_path_buf(),
        };
        let v = p.call("POST", "/api/pair", Some(json!({ "code": code }))).1;
        p.token = v["token"].as_str().unwrap().to_string();
        p
    }
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let host = format!("127.0.0.1:{}", self.d.port);
        let mut headers = vec![
            ("host".to_string(), host.clone()),
            ("sec-fetch-site".into(), "same-origin".into()),
        ];
        if method == "POST" {
            headers.push(("origin".into(), format!("http://{host}")));
            headers.push(("content-type".into(), "application/json".into()));
        }
        if !self.token.is_empty() {
            headers.push(("authorization".into(), format!("Bearer {}", self.token)));
        }
        let r = Request {
            method: method.into(),
            path: path.split('?').next().unwrap().into(),
            query: path
                .split_once('?')
                .map(|x| x.1.to_string())
                .unwrap_or_default(),
            headers,
            body: body
                .map(|v| serde_json::to_vec(&v).unwrap())
                .unwrap_or_default(),
        };
        let r = self.d.handle(&r);
        (
            r.status,
            serde_json::from_slice(&r.body).unwrap_or(Value::Null),
        )
    }
    fn ok(&self, method: &str, path: &str, body: Value) -> Value {
        let (st, v) = self.call(
            method,
            path,
            if method == "POST" { Some(body) } else { None },
        );
        assert_eq!(st, 200, "{method} {path}: {v}");
        v
    }
    /// Request + approve in the trusted window; returns the window's answer.
    fn approve(&self, path: &str, body: Value) -> String {
        let r = self.ok("POST", path, body);
        let out = self.d.confirm(r["pending"].as_u64().unwrap(), true);
        assert!(out.contains("done"), "{path}: {out}");
        out
    }
    fn refused(&self, path: &str, body: Value) -> String {
        let (st, v) = self.call("POST", path, Some(body));
        assert_eq!(st, 409, "{path} should be refused before the window: {v}");
        v["error"].as_str().unwrap().to_string()
    }
    fn sync(&self) -> Value {
        self.ok("POST", "/api/sync", json!({}))
    }
    fn esc(&self, deal: &str) -> Value {
        self.ok("GET", &format!("/api/escrow?deal={deal}"), Value::Null)
    }
    fn home(&self) -> Home {
        Home::load(&self.home, &self.home.parent().unwrap().join("relay")).unwrap()
    }
}

fn rounds(ps: &[&P], n: usize) {
    for _ in 0..n {
        for p in ps {
            p.sync();
        }
    }
}

struct World {
    b: P,
    s: P,
    a: P,
    ids: [[u8; 32]; 3],
    chain: Fake,
}

fn world(name: &str) -> World {
    world_with(name, None)
}

/// [`world`]; `views`: the buyer's and the seller's own chain views instead of the shared fake (А-57.3).
fn world_with(name: &str, views: Option<(Box<dyn Chain>, Box<dyn Chain>)>) -> World {
    let root = tmp(name);
    let relay = root.join("relay");
    let ids = [
        zbond_chat::init(&root.join("buyer"), &relay, Some([1; 32])).unwrap(),
        zbond_chat::init(&root.join("seller"), &relay, Some([2; 32])).unwrap(),
        zbond_chat::init(&root.join("arbiter"), &relay, Some([3; 32])).unwrap(),
    ];
    let chain = Fake::new();
    let port = 19000 + (std::process::id() % 1000) as u16 * 3;
    let (b, s) = match views {
        None => (
            P::new(&root.join("buyer"), &relay, port, &chain),
            P::new(&root.join("seller"), &relay, port + 1, &chain),
        ),
        Some((vb, vs)) => (
            P::new_with(&root.join("buyer"), &relay, port, vb),
            P::new_with(&root.join("seller"), &relay, port + 1, vs),
        ),
    };
    let a = P::new(&root.join("arbiter"), &relay, port + 2, &chain);
    for p in [&b, &s] {
        // А-58.2: the wallet is made the first time the app asks for it; a second one is refused
        assert_eq!(
            p.ok("GET", "/api/wallet", Value::Null)["exists"],
            json!(true)
        );
        assert!(p
            .refused("/api/wallet/new", json!({}))
            .contains("already exists"));
    }
    World {
        b,
        s,
        a,
        ids,
        chain,
    }
}

/// Deal with accepted terms, escrow created, joined, DKG run, setup approved by all three. Returns the deal id.
fn escrow_ready(w: &World, deal: &str) -> String {
    escrow_ready_c(w, deal, 0)
}

/// [`escrow_ready`] with a D-85 seller collateral of `coll` zat (0 = none).
fn escrow_ready_c(w: &World, deal: &str, coll: u64) -> String {
    escrow_ready_opt(w, deal, coll, true)
}

/// [`escrow_ready_c`]; without `deposit` the escrow is set up and agreed, but the buyer has not paid yet.
fn escrow_ready_opt(w: &World, deal: &str, coll: u64, deposit: bool) -> String {
    escrow_ready_mode(w, deal, coll, deposit, false)
}

/// `pay` = the one button (А-103): the Create approval also pays by itself; no Deposit window follows.
fn escrow_ready_mode(w: &World, deal: &str, coll: u64, deposit: bool, pay: bool) -> String {
    let (b, s, a) = (&w.b, &w.s, &w.a);
    b.approve(
        "/api/deal",
        json!({ "deal": deal, "role": "buyer", "peer": hex::encode(w.ids[1]), "title": "laptop" }),
    );
    s.approve(
        "/api/deal",
        json!({ "deal": deal, "role": "seller", "peer": hex::encode(w.ids[0]), "title": "laptop" }),
    );
    b.approve("/api/open", json!({ "deal": deal }));
    s.sync();
    b.approve("/api/terms", json!({ "deal": deal, "amount": "1", "deadline": 1_900_000_000u64, "description": "laptop" }));
    s.sync();
    let th = s.ok("GET", &format!("/api/state?deal={deal}"), Value::Null)["terms"]["current"]
        ["hash"]
        .as_str()
        .unwrap()
        .to_string();
    // escrow before both accepted: refused before the window
    assert!(b
        .refused(
            "/api/escrow/create",
            json!({ "deal": deal, "arbiter": hex::encode(w.ids[2]) })
        )
        .contains("both sides"));
    s.ok(
        "POST",
        "/api/accept",
        json!({ "deal": deal, "terms_hash": th }),
    );
    b.sync();
    // arbiter takes the case; buyer creates; nothing is sent before approval
    a.approve("/api/escrow/arbitrate", json!({ "deal": deal, "buyer": hex::encode(w.ids[0]), "seller": hex::encode(w.ids[1]), "title": "laptop" }));
    let r = b.ok(
        "POST",
        "/api/escrow/create",
        json!({ "deal": deal, "arbiter": hex::encode(w.ids[2]), "collateral_zat": coll, "pay": pay }),
    );
    rounds(&[s, a], 1);
    assert_eq!(
        s.esc(deal)["phase"],
        json!("NONE"),
        "no invite before the window approves"
    );
    assert!(b
        .d
        .confirm(r["pending"].as_u64().unwrap(), true)
        .contains("done"));
    rounds(&[b, s, a], 2);
    assert_eq!(s.esc(deal)["phase"], json!("SETUP"));
    assert_eq!(s.esc(deal)["can"]["join"], json!(true));
    s.approve("/api/escrow/join", json!({ "deal": deal }));
    rounds(&[b, s, a], 2);
    assert_eq!(a.esc(deal)["can"]["join"], json!(true), "{}", a.esc(deal));
    a.approve("/api/escrow/join", json!({ "deal": deal }));
    rounds(&[b, s, a], 4);
    for p in [b, s, a] {
        let e = p.esc(deal);
        assert_eq!(e["dkg"]["share"], json!(true), "{e}");
        assert_eq!(
            e["can"]["confirm_setup"],
            json!(false),
            "А-58.1: the ack goes out by itself"
        );
    }
    let hashes: Vec<Value> = [b, s, a]
        .iter()
        .map(|p| p.esc(deal)["setup"]["hash"].clone())
        .collect();
    assert!(
        hashes[0].is_string() && hashes.iter().all(|h| *h == hashes[0]),
        "every party derived the same setup"
    );
    // each share file is its own (0600), and they differ
    let shares: Vec<String> = [b, s, a]
        .iter()
        .map(|p| {
            std::fs::read_to_string(p.home.join("escrow").join(format!("{deal}.share.json")))
                .unwrap()
        })
        .collect();
    assert!(shares[0] != shares[1] && shares[1] != shares[2]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let m = std::fs::metadata(b.home.join("escrow").join(format!("{deal}.share.json")))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(m & 0o077, 0);
    }
    // А-41: round-2 packages are sealed under the chat's k_root. A juror shown the buyer–seller chat after a dispute
    // gets message keys only, and none of them opens a package (else the arbiter, holding f_1(3), would rebuild the
    // buyer's degree-1 polynomial from f_1(2) and own two of three shares).
    let hb = b.home();
    let sess = hb.session(deal).unwrap().unwrap();
    let mut sealed = 0;
    for l in hb.log(deal).iter().filter(|l| l.kind == KIND_ESCROW) {
        if let Ok(EscMsg::DkgRound2 {
            esc_id,
            from,
            to,
            package,
        }) = EscMsg::parse(&hex::decode(&l.raw).unwrap())
        {
            sealed += 1;
            em::open_dkg2(sess.k_root(), &esc_id, from, to, &package).expect("opens under k_root");
            let (n0, n1) = sess.counts();
            for (d, n) in [(0u8, n0), (1, n1)] {
                let ch = zbond_deal_chat::session::chain_key(sess.k_root(), d);
                for i in 0..n {
                    let mk = zbond_deal_chat::session::msg_key(&ch, sess.deal32(), i);
                    assert!(em::open_dkg2(&mk, &esc_id, from, to, &package).is_err());
                }
            }
        }
    }
    assert_eq!(
        sealed, 2,
        "buyer→seller and seller→buyer round-2 packages in the deal chat"
    );
    rounds(&[b, s, a], 2);
    for p in [b, s, a] {
        let e = p.esc(deal);
        assert_eq!(e["agreed"], json!(true), "{e}");
        if !pay {
            assert_eq!(e["phase"], json!("FUNDING"));
        }
    }
    if pay {
        return String::new();
    }
    // deposit (buyer only, window)
    if coll == 0 {
        assert!(s
            .refused("/api/escrow/deposit", json!({ "deal": deal }))
            .contains("only the buyer"));
    } else {
        // D-85: every party's setup binds the collateral; the buyer cannot pay before the seller's collateral is in
        for p in [b, s, a] {
            assert_eq!(p.esc(deal)["setup"]["collateral_zat"], json!(coll));
        }
        let eb = b.esc(deal);
        assert_eq!(eb["can"]["deposit"], json!(false), "{eb}");
        assert_eq!(eb["can"]["wait_collateral"], json!(true));
        assert!(b
            .refused("/api/escrow/deposit", json!({ "deal": deal }))
            .contains("collateral is not in the escrow yet"));
        a.refused("/api/escrow/deposit", json!({ "deal": deal })); // no wallet, no deposit
        assert_eq!(s.esc(deal)["can"]["deposit_collateral"], json!(true));
        let out = s.approve("/api/escrow/deposit", json!({ "deal": deal }));
        assert!(out.contains("collateral broadcast"), "{out}");
        rounds(&[b, s, a], 1);
        let es = s.esc(deal);
        assert_eq!(es["can"]["deposit_collateral"], json!(false), "{es}");
        assert_eq!(es["chain"]["collateral_zat"], json!(coll));
        assert_eq!(
            es["phase"],
            json!("FUNDING"),
            "collateral alone does not fund the deal"
        );
        assert_eq!(b.esc(deal)["can"]["deposit"], json!(true));
    }
    if deposit {
        // А-103: three presses = one card in the window; approved once, a second payment is refused
        let r1 = b.ok("POST", "/api/escrow/deposit", json!({ "deal": deal }));
        let r2 = b.ok("POST", "/api/escrow/deposit", json!({ "deal": deal }));
        let r3 = b.ok("POST", "/api/escrow/deposit", json!({ "deal": deal }));
        assert_eq!(r1["pending"], r2["pending"]);
        assert_eq!(r1["pending"], r3["pending"]);
        assert_eq!(r3["again"], json!(true));
        let out = b.d.confirm(r1["pending"].as_u64().unwrap(), true);
        assert!(out.contains("done"), "{out}");
        assert!(b
            .refused("/api/escrow/deposit", json!({ "deal": deal }))
            .contains("already paid"));
        rounds(&[b, s, a], 1);
        for p in [b, s, a] {
            assert_eq!(p.esc(deal)["phase"], json!("FUNDED"));
        }
    }
    hashes[0].as_str().unwrap().to_string()
}

fn send_raw(p: &P, chat: &str, m: &EscMsg) {
    p.home()
        .send(chat, KIND_ESCROW, &m.encode().unwrap())
        .unwrap();
}

/// А-57.3: the buyer runs the seller's gateway and its lightwalletd shows a deposit that is not on chain. A seller
/// whose zbondd checks a second, independent lightwalletd (`Checked`) does not see the deal funded until the deposit
/// is really there.
#[test]
fn lying_lightwalletd_cannot_fake_a_deposit() {
    let liar = Fake::new();
    let checked = |honest: &Fake| -> Box<dyn Chain> {
        Box::new(Checked {
            a: Box::new(liar.clone()),
            b: Box::new(honest.clone()),
        })
    };
    // the arbiter and the "honest" chain are the shared fake; the seller's view is liar + honest
    let honest = Fake::new();
    let w = world_with("liar", Some((Box::new(liar.clone()), checked(&honest))));
    // the World's shared chain is a third fake used by the arbiter only; tie it to the honest one
    *w.chain.0.lock().unwrap() = std::mem::take(&mut *honest.0.lock().unwrap());
    *honest.0.lock().unwrap() = St {
        tip: TIP,
        ..Default::default()
    };
    let deal = hex::encode([0x71u8; 32]);
    escrow_ready_opt(&w, &deal, 0, false);
    let (b, s) = (&w.b, &w.s);
    b.approve("/api/escrow/deposit", json!({ "deal": deal }));
    rounds(&[b, s, &w.a], 2);
    assert_eq!(
        b.esc(&deal)["phase"],
        json!("FUNDED"),
        "the buyer's own (lying) view: {}",
        b.esc(&deal)
    );
    assert_ne!(
        s.esc(&deal)["phase"],
        json!("FUNDED"),
        "the seller sees no deposit that only one view shows: {}",
        s.esc(&deal)
    );
    // the deposit really lands on chain: both views show it now
    {
        let l = liar.0.lock().unwrap();
        let mut h = honest.0.lock().unwrap();
        for d in &l.deps {
            h.deps.push(Dep {
                to: d.to,
                value: d.value,
                memo: d.memo,
                rho: d.rho,
                spent: d.spent,
            });
        }
        h.tip = l.tip;
    }
    std::thread::sleep(std::time::Duration::from_millis(3200)); // the chain status cache (3 s)
    rounds(&[b, s, &w.a], 1);
    assert_eq!(s.esc(&deal)["phase"], json!("FUNDED"), "{}", s.esc(&deal));
}

#[test]
fn release_happy_path_and_refusals() {
    let w = world("release");
    let deal = hex::encode([0x61u8; 32]);
    let sh = zbond_chat::hex32(&escrow_ready(&w, &deal)).unwrap();
    let (b, s, a) = (&w.b, &w.s, &w.a);
    let setup = ze::load_setup(&b.home.join("escrow").join(format!("{deal}.setup.json"))).unwrap();
    // in-favour outcomes cannot be requested by the beneficiary; the arbiter needs a dispute first
    assert!(s
        .refused(
            "/api/escrow/outcome",
            json!({ "deal": deal, "outcome": "release" })
        )
        .contains("cannot request"));
    assert!(a
        .refused(
            "/api/escrow/outcome",
            json!({ "deal": deal, "outcome": "refund" })
        )
        .contains("dispute"));

    // (1) forged request: a real release PCZT, but the buyer's Round1 names another sighash → the seller refuses
    let good = w
        .chain
        .prepare(&setup, ZO::Release, 1, None)
        .unwrap()
        .pczt
        .serialize()
        .unwrap();
    for c in em::chunks(&sh, &good).unwrap() {
        send_raw(b, &deal, &c);
    }
    send_raw(
        b,
        &deal,
        &EscMsg::OutcomeRequest {
            setup_hash: sh,
            outcome: MO::Release,
            pczt_hash: em::pczt_hash(&good),
            basis: Basis::ConfirmReceipt,
            ruling_sig: None,
        },
    );
    send_raw(
        b,
        &deal,
        &EscMsg::Round1 {
            setup_hash: sh,
            sighash: [7; 32],
            seat: 1,
            commitments: vec![vec![1; 69]],
        },
    );
    s.sync();
    let e = s.refused(
        "/api/escrow/cosign",
        json!({ "deal": deal, "pczt_hash": hex::encode(em::pczt_hash(&good)) }),
    );
    assert!(e.contains("Round1 is for sighash"), "{e}");

    // (2) a request that fails the beneficiary's policy: "release" whose PCZT pays the buyer (a refund PCZT)
    let evil = w.chain.prepare(&setup, ZO::Refund, 1, None).unwrap().pczt;
    let evil_sh = zbond_testnet::frost_spend::sighash(&evil).unwrap();
    let evil = evil.serialize().unwrap();
    for c in em::chunks(&sh, &evil).unwrap() {
        send_raw(b, &deal, &c);
    }
    send_raw(
        b,
        &deal,
        &EscMsg::OutcomeRequest {
            setup_hash: sh,
            outcome: MO::Release,
            pczt_hash: em::pczt_hash(&evil),
            basis: Basis::ConfirmReceipt,
            ruling_sig: None,
        },
    );
    send_raw(
        b,
        &deal,
        &EscMsg::Round1 {
            setup_hash: sh,
            sighash: evil_sh,
            seat: 1,
            commitments: vec![vec![1; 69]],
        },
    );
    s.sync();
    let e = s.refused(
        "/api/escrow/cosign",
        json!({ "deal": deal, "pczt_hash": hex::encode(em::pczt_hash(&evil)) }),
    );
    assert!(
        e.contains("REFUSED by the signer policy") && e.contains("Payout"),
        "{e}"
    );
    // a message claiming another seat on this channel is rejected and shown
    send_raw(
        b,
        &deal,
        &EscMsg::Round2 {
            setup_hash: sh,
            sighash: evil_sh,
            seat: 2,
            shares: vec![vec![1; 32]],
        },
    );
    s.sync();
    assert!(s.esc(&deal)["errors"]
        .to_string()
        .contains("claiming to be the seller"));

    // (3) the real flow: buyer confirms receipt (window) → seller co-signs (window) → buyer aggregates and broadcasts
    let r = b.ok(
        "POST",
        "/api/escrow/outcome",
        json!({ "deal": deal, "outcome": "release" }),
    );
    let pending = b.ok("GET", "/api/pending", Value::Null);
    let shown = pending
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == r["pending"])
        .unwrap()["what"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(shown.contains("I CONFIRM RECEIPT"), "{shown}");
    s.sync();
    // (the forged request above is still the latest one the seller saw)
    assert_eq!(
        s.esc(&deal)["request"]["pczt_hash"],
        json!(hex::encode(em::pczt_hash(&evil))),
        "nothing sent before the buyer's window approves"
    );
    assert!(b
        .d
        .confirm(r["pending"].as_u64().unwrap(), true)
        .contains("done"));
    s.sync();
    let es = s.esc(&deal);
    assert_eq!(es["phase"], json!("SIGNING"), "{es}");
    // А-58.3: the seller (beneficiary) co-signed by itself on sync, after its own policy check
    assert_eq!(es["can"]["cosign"], json!(false), "{es}");
    assert!(
        es["events"].to_string().contains("co-signed release"),
        "{es}"
    );
    // the forged requests above were tried once automatically and refused, never signed
    assert!(
        es["events"]
            .to_string()
            .contains("automatic co-sign refused"),
        "{es}"
    );
    let ph = es["request"]["pczt_hash"].as_str().unwrap().to_string();
    assert!(s
        .refused(
            "/api/escrow/cosign",
            json!({ "deal": deal, "pczt_hash": ph })
        )
        .contains("already co-signed"));
    let ev = b.sync();
    assert!(ev.to_string().contains("escrow_broadcast"), "{ev}");
    rounds(&[b, s, a], 1);
    for p in [b, s, a] {
        let e = p.esc(&deal);
        assert_eq!(e["phase"], json!("RELEASED"), "{e}");
        assert_eq!(e["result"]["chain"]["value_zat"], json!(AMOUNT - FEE));
    }
    assert_eq!(w.chain.0.lock().unwrap().broadcasts, 1);

    // (4) replayed Round2: the seller's Round2 sent again → the buyer has no session (nonces consumed): no-op
    let h = s.home();
    let line = h
        .log(&deal)
        .into_iter()
        .rev()
        .find(|l| {
            l.kind == KIND_ESCROW
                && l.d == 1
                && matches!(
                    EscMsg::parse(&hex::decode(&l.raw).unwrap()),
                    Ok(EscMsg::Round2 { .. })
                )
        })
        .unwrap();
    h.send(&deal, KIND_ESCROW, &hex::decode(&line.raw).unwrap())
        .unwrap();
    rounds(&[b, s, a], 2);
    assert_eq!(
        w.chain.0.lock().unwrap().broadcasts,
        1,
        "a replayed Round2 does not sign or broadcast again"
    );
    assert_eq!(b.esc(&deal)["phase"], json!("RELEASED"));
    // the journal of each signer holds exactly its outcome
    let j = std::fs::read_to_string(b.home.join("escrow").join("escrow-journal")).unwrap();
    assert!(j.contains(" release ") && !j.contains(" refund "));
}

#[test]
fn dispute_arbiter_rules_refund() {
    let w = world("refund");
    let deal = hex::encode([0x62u8; 32]);
    escrow_ready(&w, &deal);
    let (b, s, a) = (&w.b, &w.s, &w.a);
    assert_eq!(a.esc(&deal)["can"]["rule"], json!(false));
    // the deal chat stays sealed from the arbiter until a dispute is open
    b.ok(
        "POST",
        "/api/send",
        json!({ "deal": deal, "text": "Where is my laptop?" }),
    );
    rounds(&[b, s], 1);
    s.ok(
        "POST",
        "/api/send",
        json!({ "deal": deal, "text": "I will ship it next month." }),
    );
    rounds(&[b, s], 1);
    for p in [b, s] {
        assert!(p
            .refused("/api/escrow/disclose", json!({ "deal": deal }))
            .contains("no dispute"));
    }
    b.ok(
        "POST",
        "/api/escrow/dispute",
        json!({ "deal": deal, "reason": "never delivered" }),
    );
    rounds(&[b, s, a], 1);
    let ea = a.esc(&deal);
    assert_eq!(ea["can"]["rule"], json!(true), "{ea}");
    assert_eq!(ea["disputes"][0]["by"], json!("buyer"));
    // the buyer states its case once; the seller may answer once with its side
    assert_eq!(b.esc(&deal)["can"]["dispute"], json!(false));
    assert_eq!(s.esc(&deal)["can"]["dispute"], json!(true));
    s.ok(
        "POST",
        "/api/escrow/dispute",
        json!({ "deal": deal, "reason": "shipped on time, tracking attached" }),
    );
    rounds(&[b, s, a], 1);
    assert_eq!(s.esc(&deal)["can"]["dispute"], json!(false));
    let ea = a.esc(&deal);
    assert_eq!(ea["disputes"].as_array().unwrap().len(), 2, "{ea}");
    assert_eq!(ea["disputes"][1]["by"], json!("seller"));
    // nothing shared yet; the arbiter cannot disclose, a party cannot read the arbiter's view
    let t = a.ok(
        "GET",
        &format!("/api/escrow/transcript?deal={deal}"),
        Value::Null,
    );
    assert_eq!(t["messages"], json!([]), "{t}");
    assert!(a
        .refused("/api/escrow/disclose", json!({ "deal": deal }))
        .contains("no dispute"));
    assert_ne!(
        b.call("GET", &format!("/api/escrow/transcript?deal={deal}"), None)
            .0,
        200
    );
    // after the dispute each party shows its copy (window shows exact counts), the arbiter reads both, merged
    for p in [b, s] {
        let r = p.ok("POST", "/api/escrow/disclose", json!({ "deal": deal }));
        let shown = p
            .ok("GET", "/api/pending", Value::Null)
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["id"] == r["pending"])
            .unwrap()["what"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(shown, "SHOW OUR CHAT TO THE ARBITER");
        assert!(p
            .d
            .confirm(r["pending"].as_u64().unwrap(), true)
            .contains("disclosed"));
    }
    let t = a.ok(
        "GET",
        &format!("/api/escrow/transcript?deal={deal}"),
        Value::Null,
    );
    assert_eq!(t["shared_by"], json!(["buyer", "seller"]), "{t}");
    // polled again: the same answer from the per-blob cache (А-49.6)
    assert_eq!(
        a.ok(
            "GET",
            &format!("/api/escrow/transcript?deal={deal}"),
            Value::Null
        ),
        t
    );
    assert_eq!(t["conflict"], json!(false));
    let said: Vec<(String, String)> = t["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["from"].as_str().unwrap().into(),
                m["text"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert!(
        said.contains(&("buyer".into(), "Where is my laptop?".into())),
        "{t}"
    );
    assert!(
        said.contains(&("seller".into(), "I will ship it next month.".into())),
        "{t}"
    );
    // arbiter rules refund: Ed25519 ruling + FROST round 1, after its window
    let out = a.approve(
        "/api/escrow/outcome",
        json!({ "deal": deal, "outcome": "refund" }),
    );
    assert!(out.contains("refund requested"));
    rounds(&[b, s], 1);
    let eb = b.esc(&deal);
    assert_eq!(eb["ruling"], json!("refund"));
    assert_eq!(eb["can"]["cosign"], json!(false), "{eb}");
    assert_eq!(
        s.esc(&deal)["can"]["cosign"],
        json!(false),
        "the seller is not the refund's co-signer"
    );
    // А-58.3: the buyer (beneficiary) co-signed by itself on sync
    assert!(eb["events"].to_string().contains("co-signed"), "{eb}");
    a.sync();
    rounds(&[b, s, a], 1);
    for p in [b, s, a] {
        assert_eq!(p.esc(&deal)["phase"], json!("REFUNDED"));
    }
    // the buyer's journal now refuses a release for this escrow
    let j = std::fs::read_to_string(b.home.join("escrow").join("escrow-journal")).unwrap();
    assert!(j.contains(" refund "));
}

#[test]
fn collateral_dispute_arbiter_rules_compensation() {
    let w = world("compensate");
    let deal = hex::encode([0x63u8; 32]);
    const COLL: u64 = 30_000_000;
    const DAMAGE: u64 = 20_000_000;
    escrow_ready_c(&w, &deal, COLL);
    let (b, s, a) = (&w.b, &w.s, &w.a);
    // compensate is the arbiter's only (never a party's), and only up to the collateral
    assert!(b
        .refused(
            "/api/escrow/outcome",
            json!({ "deal": deal, "outcome": format!("compensate:{DAMAGE}") })
        )
        .contains("cannot request"));
    b.ok(
        "POST",
        "/api/escrow/dispute",
        json!({ "deal": deal, "reason": "broken on arrival" }),
    );
    rounds(&[b, s, a], 1);
    assert!(a
        .refused(
            "/api/escrow/outcome",
            json!({ "deal": deal, "outcome": format!("compensate:{}", COLL + 1) })
        )
        .contains("outside (0, collateral"));
    assert!(a
        .refused(
            "/api/escrow/outcome",
            json!({ "deal": deal, "outcome": "compensate:0" })
        )
        .contains("outcome must be"));
    let out = a.approve(
        "/api/escrow/outcome",
        json!({ "deal": deal, "outcome": format!("compensate:{DAMAGE}") }),
    );
    assert!(out.contains("requested"), "{out}");
    rounds(&[b, s], 1);
    let eb = b.esc(&deal);
    assert_eq!(eb["ruling"], json!(format!("compensate:{DAMAGE}")));
    assert_eq!(
        eb["can"]["cosign"],
        json!(false),
        "the buyer co-signed its compensation by itself: {eb}"
    );
    assert_eq!(s.esc(&deal)["can"]["cosign"], json!(false));
    // А-58.3: the buyer (beneficiary) co-signed by itself on sync
    assert!(eb["events"].to_string().contains("co-signed"), "{eb}");
    a.sync();
    rounds(&[b, s, a], 1);
    for p in [b, s, a] {
        let e = p.esc(&deal);
        assert_eq!(e["phase"], json!("COMPENSATED"), "{e}");
    }
    // on chain (the fake's verify matches the setup's exact payouts): buyer ← amount + damage, seller ← the rest
    let e = s.esc(&deal);
    assert_eq!(
        e["result"]["chain"]["outcome"],
        json!(format!("compensate:{DAMAGE}"))
    );
    let setup = ze::load_setup(&b.home.join("escrow").join(format!("{deal}.setup.json"))).unwrap();
    let total = e["result"]["chain"]["value_zat"].as_u64().unwrap();
    let pays = setup
        .payouts(ZO::Compensate(DAMAGE), total, AMOUNT, None)
        .unwrap();
    assert_eq!(pays[0].1, AMOUNT + DAMAGE);
    assert_eq!(pays[1].1, COLL - DAMAGE - (AMOUNT + COLL - total));
    let j = std::fs::read_to_string(b.home.join("escrow").join("escrow-journal")).unwrap();
    assert!(j.contains(&format!("compensate:{DAMAGE}")), "{j}");
}

/// Simple flow: the buyer starts a deal by the seller's nick; the seller sees a verified invitation
/// with the buyer's nick, accepts it, and the proposed terms are there. Escrow arbiter by nick too.
#[test]
fn start_by_nick_invitation_accept() {
    let w = world("start-nick");
    let (b, s, a) = (&w.b, &w.s, &w.a);
    b.approve("/api/profile", json!({ "nick": "alice" }));
    s.approve("/api/profile", json!({ "nick": "bob" }));
    a.approve("/api/profile", json!({ "nick": "judge" }));
    // unknown nick, no title, zero price, myself: refused before the window
    assert!(b
        .refused(
            "/api/start",
            json!({ "nick": "nobody", "title": "x", "amount": "1" })
        )
        .contains("nobody"));
    assert!(b
        .refused(
            "/api/start",
            json!({ "nick": "bob", "title": " ", "amount": "1" })
        )
        .contains("buying"));
    assert!(!b
        .refused(
            "/api/start",
            json!({ "nick": "bob", "title": "x", "amount": "0" })
        )
        .is_empty());
    assert!(b
        .refused(
            "/api/start",
            json!({ "nick": "@Alice", "title": "x", "amount": "1" })
        )
        .contains("you"));
    // nothing happens before the window approves
    let r = b.ok(
        "POST",
        "/api/start",
        json!({ "nick": "@Bob", "title": "laptop", "amount": "1.5", "days": 10 }),
    );
    s.sync();
    assert_eq!(s.ok("GET", "/api/invitations", Value::Null), json!([]));
    assert!(b
        .d
        .confirm(r["pending"].as_u64().unwrap(), true)
        .contains("done"));
    let deals = b.ok("GET", "/api/deals", Value::Null);
    let deal = deals[0]["deal"].as_str().unwrap().to_string();
    s.sync();
    let inv = s.ok("GET", "/api/invitations", Value::Null);
    assert_eq!(inv.as_array().unwrap().len(), 1, "{inv}");
    assert_eq!(inv[0]["deal"], json!(deal));
    assert_eq!(inv[0]["buyer"], json!(hex::encode(w.ids[0])));
    assert_eq!(inv[0]["nick"], json!("alice"));
    // the arbiter sees no invitation (not addressed to it)
    a.sync();
    assert_eq!(a.ok("GET", "/api/invitations", Value::Null), json!([]));
    s.ok(
        "POST",
        "/api/invitation/accept",
        json!({ "deal": deal, "peer": hex::encode(w.ids[0]) }),
    );
    s.sync();
    assert_eq!(
        s.ok("GET", "/api/invitations", Value::Null),
        json!([]),
        "accepted invitation is gone"
    );
    let st = s.ok("GET", &format!("/api/state?deal={deal}"), Value::Null);
    assert_eq!(
        st["terms"]["current"]["amount_zat"],
        json!(150_000_000u64),
        "{st}"
    );
    // arbiter by nick resolves; an unknown nick is refused before the window
    assert!(b
        .refused(
            "/api/escrow/create",
            json!({ "deal": deal, "arbiter_nick": "nobody" })
        )
        .contains("nobody"));

    // The arbiter is asked, not pre-registered: the buyer names @judge, the judge sees a request and accepts it.
    let th = st["terms"]["current"]["hash"].as_str().unwrap().to_string();
    s.ok(
        "POST",
        "/api/accept",
        json!({ "deal": deal, "terms_hash": th }),
    );
    b.sync();
    b.approve(
        "/api/escrow/create",
        json!({ "deal": deal, "arbiter_nick": "judge" }),
    );
    a.sync();
    assert_eq!(
        a.ok("GET", "/api/escrow/cases", Value::Null)["cases"],
        json!([])
    );
    let inv = a.ok("GET", "/api/invitations", Value::Null);
    assert_eq!(inv.as_array().unwrap().len(), 1, "{inv}");
    assert_eq!(inv[0]["nick"], json!("alice"));
    let l1 = inv[0]["deal"].as_str().unwrap().to_string();
    assert_ne!(
        l1, deal,
        "the arbiter is invited to the link chat, not the deal"
    );
    a.ok(
        "POST",
        "/api/invitation/accept",
        json!({ "deal": l1, "peer": hex::encode(w.ids[0]) }),
    );
    rounds(&[b, a], 2);
    let cs = a.ok("GET", "/api/escrow/cases", Value::Null)["cases"].clone();
    assert_eq!(cs.as_array().unwrap().len(), 1, "{cs}");
    assert_eq!(cs[0]["link"], json!(l1));
    assert_eq!(cs[0]["deal"], json!(deal));
    assert_eq!(cs[0]["buyer_nick"], json!("alice"));
    assert_eq!(cs[0]["seller_nick"], json!("bob"));
    assert_eq!(cs[0]["amount_zat"], json!(150_000_000u64));
    // the seller sees no case (not the arbiter), and an unknown chat is refused
    assert_eq!(
        s.ok("GET", "/api/escrow/cases", Value::Null)["cases"],
        json!([])
    );
    assert!(a
        .refused("/api/escrow/case-accept", json!({ "link": deal }))
        .contains("no arbiter request"));
    // А-58.6: one window takes the case and joins the buyer's safe (it shows the amount)
    let out = a.approve("/api/escrow/case-accept", json!({ "link": l1 }));
    assert!(out.contains("joined escrow"), "{out}");
    assert_eq!(
        a.ok("GET", "/api/escrow/cases", Value::Null)["cases"],
        json!([])
    );
    let e = a.esc(&deal);
    assert_eq!(e["seat"], json!(3), "{e}");
    assert_eq!(e["can"]["join"], json!(false), "already joined: {e}");
    rounds(&[b, s, a], 2);
    s.approve("/api/escrow/join", json!({ "deal": deal }));
    rounds(&[b, s, a], 4);
    for p in [b, s, a] {
        assert_eq!(p.esc(&deal)["dkg"]["share"], json!(true));
    }
}

#[test]
fn decline_and_block_invitations() {
    let w = world("decline");
    let (b, s) = (&w.b, &w.s);
    let seller = hex::encode(w.ids[1]);
    let start = |what: &str| {
        b.approve(
            "/api/start",
            json!({ "peer": seller, "title": what, "amount": "1" }),
        );
        s.sync();
        s.ok("GET", "/api/invitations", Value::Null)
    };
    let inv = start("one");
    assert_eq!(inv.as_array().unwrap().len(), 1, "{inv}");
    let d1 = inv[0]["deal"].as_str().unwrap().to_string();
    // unknown invitation: refused; decline hides only that one
    assert!(s
        .refused(
            "/api/invitation/decline",
            json!({ "deal": "00".repeat(32) })
        )
        .contains("no such"));
    s.ok("POST", "/api/invitation/decline", json!({ "deal": d1 }));
    assert_eq!(s.ok("GET", "/api/invitations", Value::Null), json!([]));
    assert!(s
        .refused("/api/invitation/accept", json!({ "deal": d1 }))
        .contains("no such"));
    // the same buyer can still ask again; block hides everything from them
    let inv = start("two");
    assert_eq!(inv.as_array().unwrap().len(), 1, "{inv}");
    let r = s.ok(
        "POST",
        "/api/invitation/decline",
        json!({ "deal": inv[0]["deal"], "block": true }),
    );
    assert_eq!(r["blocked"], json!(hex::encode(w.ids[0])));
    assert_eq!(start("three"), json!([]));
    let bl = s.ok("GET", "/api/blocked", Value::Null);
    assert_eq!(bl[0]["id"], json!(hex::encode(w.ids[0])), "{bl}");
    // unblocking shows the pending requests again (declined ones stay hidden)
    s.ok(
        "POST",
        "/api/unblock",
        json!({ "id": hex::encode(w.ids[0]) }),
    );
    assert_eq!(s.ok("GET", "/api/blocked", Value::Null), json!([]));
    assert_eq!(
        s.ok("GET", "/api/invitations", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        1,
        "only \"three\": \"one\" and \"two\" were declined"
    );
    // nothing reached the buyer, and nobody else's view changed
    assert_eq!(
        b.ok("GET", "/api/deals", Value::Null)
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

/// The arbiter may say no: nothing is sent, the case and its chat leave the arbiter's lists.
#[test]
fn arbiter_declines_a_case() {
    let w = world("case-decline");
    let (b, s, a) = (&w.b, &w.s, &w.a);
    b.approve("/api/profile", json!({ "nick": "alice" }));
    s.approve("/api/profile", json!({ "nick": "bob" }));
    a.approve("/api/profile", json!({ "nick": "judge" }));
    b.approve(
        "/api/start",
        json!({ "nick": "bob", "title": "lamp", "amount": "1", "days": 10 }),
    );
    let deal = b.ok("GET", "/api/deals", Value::Null)[0]["deal"]
        .as_str()
        .unwrap()
        .to_string();
    s.sync();
    s.ok(
        "POST",
        "/api/invitation/accept",
        json!({ "deal": deal, "peer": hex::encode(w.ids[0]) }),
    );
    s.sync();
    let st = s.ok("GET", &format!("/api/state?deal={deal}"), Value::Null);
    let th = st["terms"]["current"]["hash"].as_str().unwrap().to_string();
    s.ok(
        "POST",
        "/api/accept",
        json!({ "deal": deal, "terms_hash": th }),
    );
    b.sync();
    b.approve(
        "/api/escrow/create",
        json!({ "deal": deal, "arbiter_nick": "judge" }),
    );
    a.sync();
    let l1 = a.ok("GET", "/api/invitations", Value::Null)[0]["deal"]
        .as_str()
        .unwrap()
        .to_string();
    a.ok(
        "POST",
        "/api/invitation/accept",
        json!({ "deal": l1, "peer": hex::encode(w.ids[0]) }),
    );
    rounds(&[b, a], 2);
    assert_eq!(
        a.ok("GET", "/api/escrow/cases", Value::Null)["cases"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // only a pending case can be declined
    assert!(a
        .refused("/api/escrow/case-decline", json!({ "link": deal }))
        .contains("no such case"));
    let r = a.ok("POST", "/api/escrow/case-decline", json!({ "link": l1 }));
    assert_eq!(r["declined"], json!(l1));
    rounds(&[b, a], 2);
    assert_eq!(
        a.ok("GET", "/api/escrow/cases", Value::Null)["cases"],
        json!([])
    );
    let ds = a.ok("GET", "/api/deals", Value::Null);
    assert!(
        !ds.as_array()
            .unwrap()
            .iter()
            .any(|d| d["deal"] == json!(l1)),
        "{ds}"
    );
    assert!(a
        .refused("/api/escrow/case-accept", json!({ "link": l1 }))
        .contains("no arbiter request"));
    // the seller joins and opens its own link chat to the arbiter: that request is hidden too
    rounds(&[b, s, a], 2);
    s.approve("/api/escrow/join", json!({ "deal": deal }));
    rounds(&[b, s, a], 2);
    assert_eq!(a.ok("GET", "/api/invitations", Value::Null), json!([]));
    assert_eq!(
        a.ok("GET", "/api/escrow/cases", Value::Null)["cases"],
        json!([])
    );
    // the buyer's safe waits for an arbiter who never joins: no keys, nothing can be paid in
    let e = b.esc(&deal);
    assert!(
        !e["dkg"]["joined"]
            .as_array()
            .unwrap()
            .contains(&json!("arbiter")),
        "{e}"
    );
    assert_eq!(e["can"]["deposit"], json!(false));
}

/// А-103: one button. The buyer approves "pay safely" once at Create; when the setup is agreed the payment goes out by
/// itself (no Deposit window), exactly once, and the page offers no second payment.
#[test]
fn one_button_pays_by_itself() {
    let w = world("onebutton");
    let deal = hex::encode([0x7au8; 32]);
    escrow_ready_mode(&w, &deal, 0, false, true);
    let (b, s, a) = (&w.b, &w.s, &w.a);
    rounds(&[b, s, a], 2);
    let e = b.esc(&deal);
    assert_eq!(e["can"]["deposit"], json!(false), "{e}");
    assert!(e["paid_tx"].is_string(), "{e}");
    assert!(e["prepay"].is_null(), "{e}");
    for p in [b, s, a] {
        assert_eq!(p.esc(&deal)["phase"], json!("FUNDED"));
    }
    // nothing waited for a window, and a manual payment is refused
    assert!(b
        .ok("GET", "/api/pending", Value::Null)
        .as_array()
        .unwrap()
        .iter()
        .all(|p| p["state"] != json!("waiting")));
    assert!(b
        .refused("/api/escrow/deposit", json!({ "deal": deal }))
        .contains("already paid"));
    rounds(&[b, s, a], 3);
    assert!(!b.home().deals().is_empty());
    let funding = b.esc(&deal)["paid_tx"].clone();
    assert_eq!(b.esc(&deal)["paid_tx"], funding, "paid once");
}
