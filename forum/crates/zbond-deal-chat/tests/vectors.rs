//! Replays the DC-1 test vectors (`docs/spec/test-vectors/41-deal-chat/`) byte-for-byte.

use serde_json::Value as J;
use std::collections::HashMap;
use zbond_deal_chat::prim::{kdf, kdf48, key_commit, mac, pad, pick_class};
use zbond_deal_chat::session::{chain_key, head_init, msg_key, msg_tag};
use zbond_deal_chat::*;

const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../docs/spec/test-vectors/41-deal-chat/"
);

fn load(name: &str) -> J {
    let s = std::fs::read_to_string(format!("{DIR}{name}")).expect("vector file");
    serde_json::from_str(&s).expect("json")
}
fn hx(v: &J) -> Vec<u8> {
    hex::decode(v.as_str().expect("hex string")).expect("hex")
}
fn h32(v: &J) -> [u8; 32] {
    hx(v).try_into().expect("32 bytes")
}
fn code(v: &J) -> u16 {
    v.as_u64().expect("code") as u16
}

#[test]
fn primitives() {
    let p = load("dc-primitives.json");
    let k = &p["kdf"];
    let ctx = k["ctx"].as_str().unwrap();
    assert_eq!(kdf(ctx, &[&hx(&k["in"])]).to_vec(), hx(&k["out32"]));
    // VECTOR NOTE: `out48` is not KDF48 under `ctx` (that would extend `out32`); it matches
    // KDF48("ZKF v1 deal transcript", in). The JSON does not name that context.
    let ctx48 = k
        .get("ctx48")
        .and_then(|v| v.as_str())
        .unwrap_or("ZKF v1 deal transcript");
    assert_eq!(kdf48(ctx, &[&hx(&k["in"])])[..32], hx(&k["out32"])[..]);
    assert_eq!(kdf48(ctx48, &[&hx(&k["in"])]).to_vec(), hx(&k["out48"]));
    let m = &p["mac"];
    assert_eq!(
        mac(&h32(&m["key"]), &[&hx(&m["in"])]).to_vec(),
        hx(&m["out"])
    );

    let s = &p["session_keys"];
    let k_root = h32(&s["k_root"]);
    let deal = h32(&s["deal32"]);
    let c0 = chain_key(&k_root, 0);
    let c1 = chain_key(&k_root, 1);
    assert_eq!(c0.to_vec(), hx(&s["chain0"]));
    assert_eq!(c1.to_vec(), hx(&s["chain1"]));
    let mk = msg_key(&c1, &deal, 5);
    assert_eq!(mk.to_vec(), hx(&s["mk1_5"]));
    assert_eq!(msg_tag(&c1, 5).to_vec(), hx(&s["tag1_5"]));
    assert_eq!(key_commit(&mk).to_vec(), hx(&s["kc1_5"]));
    assert_eq!(head_init(&deal, 0).to_vec(), hx(&s["h0_0"]));
    assert_eq!(head_init(&deal, 1).to_vec(), hx(&s["h0_1"]));

    let a = &p["party_alice"];
    let alice = Party::from_seed(&h32(&a["seed"]));
    let ap = alice.public();
    assert_eq!(ap.sig.ed_pk.to_vec(), hx(&a["ed_pk"]));
    assert_eq!(ap.sig.mldsa_pk, hx(&a["mldsa_pk"]));
    assert_eq!(ap.ek, hx(&a["ek"]));
    assert_eq!(ap.x_pk.to_vec(), hx(&a["x_pk"]));
    assert_eq!(alice.id().to_vec(), hx(&a["id"]));

    let hs = &p["hybrid_sig"];
    let sig = alice.sign(&hx(&hs["msg"]));
    assert_eq!(sig.ed.to_vec(), hx(&hs["ed_sig"]));
    assert_eq!(sig.mldsa, hx(&hs["mldsa_sig"]));
    assert!(ap.sig.verify(&hx(&hs["msg"]), &sig));

    for c in p["pad"].as_array().unwrap() {
        let len = c["len"].as_u64().unwrap() as usize;
        match c.get("err") {
            Some(e) => assert_eq!(pick_class(len).unwrap_err().code, code(e)),
            None => {
                let cl = pick_class(len).unwrap();
                assert_eq!(cl as u64, c["class"].as_u64().unwrap());
                assert!(pad(&vec![1u8; len], cl).is_ok());
            }
        }
    }

    let kv = &p["kem"];
    assert_eq!(kv["to"].as_str(), Some("alice"));
    let out =
        zbond_deal_chat::keys::kem_encaps_for_test(&ap.ek, &ap.x_pk, &h32(&kv["rseed"])).unwrap();
    assert_eq!(out.0, hx(&kv["ct_m"]));
    assert_eq!(out.1.to_vec(), hx(&kv["epk"]));
    assert_eq!(out.2.to_vec(), hx(&kv["k"]));
    assert_eq!(out.3.to_vec(), hx(&kv["kc"]));
}

struct Gate(Vec<[u8; 32]>, [u8; 32]);
impl DisputeGate for Gate {
    fn allowed(&self, deal32: &[u8; 32], juror_id: &[u8; 32]) -> bool {
        *deal32 == self.1 && self.0.contains(juror_id)
    }
}

fn check_err<T: std::fmt::Debug>(i: usize, op: &J, r: Result<T, DcError>) -> Option<T> {
    match op.get("err") {
        Some(e) => {
            let got = r.expect_err(&format!("op {i} expected error {op_e}", op_e = e));
            assert_eq!(got.code, code(e), "op {i} ({}): got {got}", op["note"]);
            if let Some(pa) = op.get("party") {
                assert_eq!(got.party.map(u64::from), pa.as_u64(), "op {i} party");
            }
            if let Some(ix) = op.get("index") {
                assert_eq!(got.index, ix.as_u64(), "op {i} index");
            }
            None
        }
        None => Some(r.unwrap_or_else(|e| panic!("op {i} ({}): unexpected {e}", op["note"]))),
    }
}

#[test]
fn scenario() {
    let s = load("dc-scenario.json");
    let chain_id = h32(&s["chain_id"]);
    let deal32 = h32(&s["deal32"]);
    let mut parties: HashMap<String, Party> = HashMap::new();
    for (name, p) in s["parties"].as_object().unwrap() {
        let party = Party::from_seed(&h32(&p["seed"]));
        assert_eq!(party.id().to_vec(), hx(&p["id"]), "{name} id");
        assert_eq!(party.public().sig.ed_pk.to_vec(), hx(&p["ed_pk"]));
        assert_eq!(party.public().sig.mldsa_pk, hx(&p["mldsa_pk"]));
        assert_eq!(party.public().ek, hx(&p["ek"]));
        assert_eq!(party.public().x_pk.to_vec(), hx(&p["x_pk"]));
        parties.insert(name.clone(), party);
    }
    let codes = &s["codes"];
    assert_eq!(code(&codes["EQUIVOCATION"]), error::E_DC_EQUIVOCATION);
    assert_eq!(code(&codes["TOO_LONG"]), error::E_DC_TOO_LONG);
    let id = |n: &str| parties[n].id();
    let buyer_id = id("buyer");
    let seller_id = id("seller");
    let mut sessions: HashMap<String, Session> = HashMap::new();
    let mut pre_send: HashMap<String, Session> = HashMap::new();
    let mut forks: HashMap<String, Session> = HashMap::new();
    let mut counts: HashMap<String, usize> = HashMap::new();

    for (i, op) in s["ops"].as_array().unwrap().iter().enumerate() {
        let kind = op["op"].as_str().unwrap();
        *counts.entry(kind.to_string()).or_default() += 1;
        let actor = op["actor"].as_str().unwrap_or("");
        match kind {
            "hs_recv" => {
                let has = sessions.contains_key(actor);
                let r = handshake_recv(
                    &chain_id,
                    &parties[actor],
                    &hx(&op["hs"]),
                    &|d: &[u8; 32]| (*d == deal32).then_some(buyer_id),
                    &|d: &[u8; 32]| has && *d == deal32,
                );
                if let Some(sess) = check_err(i, op, r) {
                    assert_eq!(sess.k_root().to_vec(), hx(&op["k_root"]), "op {i}");
                    assert_eq!(*sess.deal32(), deal32);
                    sessions.insert(actor.to_string(), sess);
                }
            }
            "hs_send" => {
                let (bytes, sess) = handshake_send(
                    &chain_id,
                    &deal32,
                    &parties[actor],
                    parties["seller"].public(),
                    &h32(&op["rseed"]),
                )
                .unwrap();
                assert_eq!(hex::encode(&bytes), op["hs"].as_str().unwrap(), "op {i}");
                assert_eq!(sess.k_root().to_vec(), hx(&op["k_root"]));
                sessions.insert(actor.to_string(), sess);
            }
            "send" | "send_fork" => {
                let body = match op.get("body") {
                    Some(b) => hx(b),
                    None => vec![0u8; op["body_len"].as_u64().unwrap() as usize],
                };
                let k = op["kind"].as_u64().unwrap();
                let t = op["time"].as_u64().unwrap();
                let sess = if kind == "send" {
                    pre_send.insert(actor.to_string(), sessions[actor].clone());
                    sessions.get_mut(actor).unwrap()
                } else {
                    let f = pre_send[actor].clone();
                    forks.insert(actor.to_string(), f);
                    forks.get_mut(actor).unwrap()
                };
                let before = sess.to_bytes();
                let r = sess.send(&parties[actor], k, t, &body);
                if let Some(env) = check_err(i, op, r) {
                    assert_eq!(hex::encode(&env), op["env"].as_str().unwrap(), "op {i}");
                } else {
                    assert_eq!(sess.to_bytes(), before, "op {i}: failed send changed state");
                }
            }
            "recv" => {
                let sess = sessions.get_mut(actor).unwrap();
                let before = sess.to_bytes();
                let r = sess.receive(&hx(&op["env"]));
                let is_gap = op.get("err").map(code) == Some(error::E_DC_GAP);
                if let Some(rcv) = check_err(i, op, r) {
                    let want: Vec<(u64, u64, u64, String)> = op["delivered"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|d| {
                            (
                                d[0].as_u64().unwrap(),
                                d[1].as_u64().unwrap(),
                                d[2].as_u64().unwrap(),
                                d[3].as_str().unwrap().to_string(),
                            )
                        })
                        .collect();
                    let got: Vec<(u64, u64, u64, String)> = rcv
                        .delivered
                        .iter()
                        .map(|d| (d.i, d.kind, d.time, hex::encode(&d.body)))
                        .collect();
                    assert_eq!(got, want, "op {i}");
                    let want_drop: Vec<(u64, u16)> = op
                        .get("dropped")
                        .map(|a| {
                            a.as_array()
                                .unwrap()
                                .iter()
                                .map(|x| (x[0].as_u64().unwrap(), code(&x[1])))
                                .collect()
                        })
                        .unwrap_or_default();
                    let got_drop: Vec<(u64, u16)> =
                        rcv.dropped.iter().map(|(j, e)| (*j, e.code)).collect();
                    assert_eq!(got_drop, want_drop, "op {i} dropped");
                } else if !is_gap {
                    assert_eq!(sess.to_bytes(), before, "op {i}: failed recv changed state");
                }
            }
            "heads" => {
                let (n0, n1, h0, h1) = sessions[actor].heads();
                assert_eq!(n0, op["n0"].as_u64().unwrap(), "op {i}");
                assert_eq!(n1, op["n1"].as_u64().unwrap(), "op {i}");
                assert_eq!(hex::encode(h0), op["h0"].as_str().unwrap(), "op {i}");
                assert_eq!(hex::encode(h1), op["h1"].as_str().unwrap(), "op {i}");
            }
            "anchor_propose" => {
                let a = sessions[actor].anchor_propose(&parties[actor]).unwrap();
                assert_eq!(hex::encode(a), op["anchor"].as_str().unwrap(), "op {i}");
            }
            "anchor_cosign" => {
                let sess = sessions.get_mut(actor).unwrap();
                let before = sess.to_bytes();
                let r = sess.anchor_cosign(&parties[actor], &hx(&op["anchor"]));
                if let Some(out) = check_err(i, op, r) {
                    assert_eq!(hex::encode(out), op["out"].as_str().unwrap(), "op {i}");
                } else {
                    assert_eq!(sess.to_bytes(), before);
                }
            }
            "anchor_accept" => {
                let sess = sessions.get_mut(actor).unwrap();
                let before = sess.to_bytes();
                let r = sess.anchor_accept(&hx(&op["anchor"]));
                if check_err(i, op, r).is_some() {
                    assert_eq!(
                        sess.last_anchor_bytes().map(hex::encode).as_deref(),
                        op["anchor"].as_str()
                    );
                } else {
                    assert_eq!(sess.to_bytes(), before);
                }
            }
            "disclose" | "disclose_fork" => {
                let juror = op["juror"].as_str().unwrap();
                let gate_ids: Vec<[u8; 32]> = match op.get("gate") {
                    Some(g) => g
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|n| id(n.as_str().unwrap()))
                        .collect(),
                    None => vec![id(juror)],
                };
                let gate = Gate(gate_ids, deal32);
                let sess = if kind == "disclose" {
                    &sessions[actor]
                } else {
                    &forks[actor]
                };
                let r = disclose(sess, &gate, parties[juror].public(), &h32(&op["rseed"]));
                if let Some(out) = check_err(i, op, r) {
                    assert_eq!(hex::encode(out), op["out"].as_str().unwrap(), "op {i}");
                }
            }
            "juror_open" => {
                let ps: Vec<[u8; 32]> = op["parties"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| id(n.as_str().unwrap()))
                    .collect();
                let r = juror_open(
                    &chain_id,
                    &deal32,
                    &parties[actor],
                    &hx(&op["disclosure"]),
                    [ps[0], ps[1]],
                );
                if let Some(t) = check_err(i, op, r) {
                    check_transcript(i, op, &t);
                    let want: Vec<(u64, u64, String)> = op["texts"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|x| {
                            (
                                x[0].as_u64().unwrap(),
                                x[1].as_u64().unwrap(),
                                x[2].as_str().unwrap().to_string(),
                            )
                        })
                        .collect();
                    let got: Vec<(u64, u64, String)> = t
                        .texts()
                        .into_iter()
                        .map(|(d, j, b)| (d as u64, j, hex::encode(b)))
                        .collect();
                    assert_eq!(got, want, "op {i} texts");
                }
            }
            "merge" => {
                let open = |k: &str| {
                    juror_open(
                        &chain_id,
                        &deal32,
                        &parties["juror"],
                        &hx(&op[k]),
                        [buyer_id, seller_id],
                    )
                    .unwrap()
                };
                let (a, b) = (open("a"), open("b"));
                if let Some(t) = check_err(i, op, merge(&a, &b)) {
                    check_transcript(i, op, &t);
                }
            }
            "addr_cert" => {
                let c = addr_cert(&chain_id, &parties[actor]);
                assert_eq!(hex::encode(c), op["out"].as_str().unwrap(), "op {i}");
            }
            "addr_verify" => {
                let exp = id(op["expect"].as_str().unwrap());
                let r = verify_addr_cert(&chain_id, &hx(&op["cert"]), &exp);
                if let Some(pp) = check_err(i, op, r) {
                    assert_eq!(pp.id(), exp);
                }
            }
            other => panic!("op {i}: unknown op {other}"),
        }
    }
    eprintln!("replayed ops: {counts:?}");
}

fn check_transcript(i: usize, op: &J, t: &Transcript) {
    assert_eq!(t.n(0), op["n0"].as_u64().unwrap(), "op {i} n0");
    assert_eq!(t.n(1), op["n1"].as_u64().unwrap(), "op {i} n1");
    assert_eq!(
        hex::encode(t.head(0)),
        op["h0"].as_str().unwrap(),
        "op {i} h0"
    );
    assert_eq!(
        hex::encode(t.head(1)),
        op["h1"].as_str().unwrap(),
        "op {i} h1"
    );
    let ak = t.anchor.as_ref().map(|a| a.k);
    assert_eq!(
        ak,
        op.get("anchor_k").and_then(|v| v.as_u64()),
        "op {i} anchor_k"
    );
}
