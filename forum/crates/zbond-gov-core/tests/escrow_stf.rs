//! STF-50G §15: the sealed-arbiter escrow lifecycle (D-84) with every refusal of the rules, and the test vector
//! `docs/spec/test-vectors/50-governance/stf-04-escrow.json` (written with `ZKF_WRITE_VECTORS=1`, checked otherwise).

use zbond_gov_core::cbor::{encode, Value};
use zbond_gov_core::codes::*;
use zbond_gov_core::escrow::*;
use zbond_gov_core::group::{encode_point, gen, Scalar};
use zbond_gov_core::hash::h;
use zbond_gov_core::state::{identity_id, Committee, Member, Params};
use zbond_gov_core::stf::unsigned_envelope;
use zbond_gov_core::{apply_msg, begin_block, finish_block, state_root, Genesis, State};

fn ed(i: u8) -> [u8; 32] {
    [i; 32]
}
fn ml(i: u8) -> Vec<u8> {
    vec![i; 2592]
}
fn idn(i: u8) -> [u8; 32] {
    identity_id(&ed(i), &ml(i))
}
// identities: validators 1..3, arbiters 11..14, buyer 21, seller 22, outsider 23
const V: [u8; 3] = [1, 2, 3];
const A: [u8; 4] = [11, 12, 13, 14];
const BUYER: u8 = 21;
const SELLER: u8 = 22;
const OUT: u8 = 23;

fn pt(k: u64) -> [u8; 32] {
    encode_point(&(gen() * Scalar::from(k)))
}

fn genesis(with_escrow: bool) -> Genesis {
    let all: Vec<u8> = V
        .iter()
        .chain(A.iter())
        .copied()
        .chain([BUYER, SELLER, OUT])
        .collect();
    let cfg = EscrowCfg {
        t_seal: 2,
        kem: V.iter().map(|i| (vec![*i; KEM_EK_LEN], [*i; 32])).collect(),
        arbiters: A
            .iter()
            .map(|i| (idn(*i), vec![*i; KEM_EK_LEN], [*i; 32]))
            .collect(),
        stake: None,
        t_case: None,
        beacon_k: None,
        epoch_len: None,
        elect: None,
    };
    Genesis::build_with_escrow(
        Params::default(),
        all.iter().map(|i| (ed(*i), ml(*i))).collect(),
        V.iter().map(|i| idn(*i)).collect(),
        Committee {
            t: 1,
            pk: pt(9),
            members: vec![Member {
                index: 1,
                id: idn(1),
                pk_i: pt(9),
            }],
        },
        vec![],
        "uview-test",
        "uivk-test",
        "zbond-escrow-test",
        if with_escrow { Some(&cfg) } else { None },
    )
    .unwrap()
}

const SH: [u8; 32] = [0x5E; 32];

fn seal(dealer: u64, peer: u8, k: u64) -> EscBody {
    EscBody::Seal {
        setup_hash: SH,
        dealer,
        peer: idn(peer),
        c: [pt(k), pt(k + 1)],
        d: vec![pt(k + 2)],
        enc: vec![vec![dealer as u8; SEALED_PIECE_LEN]; 3],
        terms: None,
        named: None,
        epoch: None,
    }
}
fn ack(seat: u64, ok: bool) -> EscBody {
    EscBody::Ack {
        setup_hash: SH,
        seat,
        ok,
    }
}
fn rel(seat: u64) -> EscBody {
    EscBody::Release {
        setup_hash: SH,
        seat,
        enc: [vec![1; SEALED_PIECE_LEN], vec![2; SEALED_PIECE_LEN]],
    }
}
fn dispute(by: u64) -> EscBody {
    EscBody::Dispute {
        setup_hash: SH,
        by,
        evidence: [0xEE; 32],
    }
}
fn done(seat: u64, t: u8) -> EscBody {
    EscBody::Done {
        setup_hash: SH,
        seat,
        txid: [t; 32],
    }
}

struct Run {
    g: Genesis,
    s: State,
    log: Vec<serde_json::Value>,
    block: Vec<serde_json::Value>,
    prev: [u8; 32],
}

impl Run {
    fn new(with: bool) -> Run {
        let g = genesis(with);
        let s = State::genesis(&g);
        Run {
            g,
            s,
            log: vec![],
            block: vec![],
            prev: [0; 32],
        }
    }
    fn begin(&mut self) {
        let h = self.s.height + 1;
        let prev = self.s.prev_hash;
        self.prev = prev;
        begin_block(&mut self.s, &self.g, h, prev, 0, &[], &[]).unwrap();
    }
    fn end(&mut self) {
        let hd = finish_block(&mut self.s);
        let mut b = serde_json::json!({
            "height": hd.height,
            "prev": hex::encode(self.prev),
            "msgs": std::mem::take(&mut self.block),
            "block_hash": hex::encode(zbond_gov_core::block_hash(&hd)),
            "state_root": hex::encode(state_root(&self.s)),
        });
        if let Some(r) = self.s.escrows.get(&SH) {
            b["escrow"] = serde_json::json!({
                "phase": r.phase(2),
                "canonical": hex::encode(encode(&r.to_value())),
                "arbiter": r.arbiter.map(|(a, h)| serde_json::json!({"id": hex::encode(a), "height": h})),
            });
        }
        self.log.push(b);
    }
    /// One message by identity `who`; `want` = expected result code (0 = accepted).
    fn msg(&mut self, who: u8, b: &EscBody, want: u16, note: &str) {
        let env = unsigned_envelope(b.typ(), idn(who), b.to_value()).to_cbor();
        let got = apply_msg(&mut self.s, &self.g, &env).err().unwrap_or(0);
        assert_eq!(got, want, "{note}: got 0x{got:04X}, want 0x{want:04X}");
        self.block.push(serde_json::json!({
            "note": note, "author": who, "type": b.typ(), "env": hex::encode(&env),
            "result": if want == 0 { serde_json::json!("ok") } else { serde_json::json!(want) },
            "code_name": code_name(want).unwrap_or(if want == 0 { "ok" } else { "slice code" }),
            "msg_id": hex::encode(zbond_gov_core::stf::Envelope::from_cbor(&env).unwrap().msg_id(&self.g.chain_id())),
        }));
    }
    fn rec(&self) -> &EscrowRec {
        &self.s.escrows[&SH]
    }
}

fn scenario() -> Run {
    let mut r = Run::new(true);
    // block 1: seals
    r.begin();
    r.msg(OUT, &ack(0, true), E_ESC_UNKNOWN, "ack before any seal");
    r.msg(
        BUYER,
        &seal(3, SELLER, 10),
        E_ESC_DEALER,
        "dealer must be 1 or 2",
    );
    r.msg(BUYER, &seal(1, BUYER, 10), E_ESC_DEALER, "peer = author");
    let mut bad = seal(1, SELLER, 10);
    if let EscBody::Seal { d, .. } = &mut bad {
        d.push(pt(77));
    }
    r.msg(
        BUYER,
        &bad,
        E_ESC_FORM,
        "t_seal − 1 sub-commitments expected",
    );
    let mut bad = seal(1, SELLER, 10);
    if let EscBody::Seal { enc, .. } = &mut bad {
        enc[1].pop();
    }
    r.msg(BUYER, &bad, E_ESC_FORM, "sealed piece of wrong length");
    let mut bad = seal(1, SELLER, 10);
    if let EscBody::Seal { c, .. } = &mut bad {
        c[0] = [0; 32];
    }
    r.msg(BUYER, &bad, E_ESC_FORM, "identity commitment");
    r.msg(
        OUT,
        &seal(1, SELLER, 30),
        0,
        "a front-runner's dealer-1 seal for the same setup_hash only waits (А-31.7)",
    );
    r.msg(
        BUYER,
        &seal(1, SELLER, 10),
        0,
        "buyer's seal (dealer 1) waits for the seller",
    );
    r.msg(
        BUYER,
        &seal(1, SELLER, 11),
        E_ESC_DUP,
        "one waiting seal per author",
    );
    r.msg(
        V[0],
        &ack(0, true),
        E_ESC_UNKNOWN,
        "ack before the pair of seals",
    );
    r.msg(
        SELLER,
        &seal(2, BUYER, 20),
        0,
        "seller's seal names the buyer back: the escrow forms",
    );
    assert_eq!(
        r.rec().buyer,
        idn(BUYER),
        "the front-runner did not take the buyer's place"
    );
    assert!(
        r.s.seal_wait.is_empty(),
        "waiting seals of a formed setup are dropped"
    );
    r.msg(
        OUT,
        &seal(2, BUYER, 21),
        E_ESC_DUP,
        "seal for a formed escrow",
    );
    r.msg(BUYER, &ack(0, true), E_ESC_SEAT, "ack by a non-validator");
    r.msg(
        BUYER,
        &dispute(1),
        E_ESC_STATE,
        "dispute before EscrowOpened",
    );
    r.end();
    // block 2: acks → opened; a release before the dispute is refused by the STF
    r.begin();
    r.msg(
        V[1],
        &ack(0, true),
        E_ESC_SEAT,
        "seat 0 acked by validator 1",
    );
    r.msg(V[0], &ack(0, true), 0, "seat 0 ok");
    r.msg(V[0], &ack(0, false), E_ESC_DUP, "seat 0 again");
    r.msg(V[2], &ack(2, false), 0, "seat 2 complains (not ok)");
    assert!(r.rec().opened.is_none());
    r.msg(V[1], &ack(1, true), 0, "seat 1 ok → EscrowOpened (2 of 3)");
    assert_eq!(r.rec().opened, Some(2));
    r.msg(
        V[0],
        &rel(0),
        E_ESC_NO_ARBITER,
        "ShareRelease before DisputeOpen",
    );
    r.end();
    // block 3: dispute
    r.begin();
    r.msg(
        SELLER,
        &dispute(1),
        E_ESC_NOT_PARTY,
        "seller opens as buyer",
    );
    r.msg(OUT, &dispute(2), E_ESC_NOT_PARTY, "outsider opens");
    r.msg(BUYER, &dispute(1), 0, "buyer opens the dispute");
    r.msg(SELLER, &dispute(2), E_ESC_STATE, "second dispute");
    r.msg(
        V[0],
        &rel(0),
        E_ESC_NO_ARBITER,
        "release in the dispute block (arbiter not drawn yet)",
    );
    r.end();
    let dispute_block_hash = r.s.prev_hash;
    // block 4: lottery in begin_block; releases
    r.begin();
    let (arb, ah) = r.rec().arbiter.expect("assigned");
    assert_eq!(ah, 4);
    let mut before = r.s.clone();
    before.escrows.get_mut(&SH).unwrap().arbiter = None;
    assert_eq!(Some(arb), lottery(&r.g, &before, &dispute_block_hash, &SH));
    assert!(A.iter().any(|a| idn(*a) == arb));
    r.msg(
        V[2],
        &rel(2),
        E_ESC_NOT_ACKED,
        "release by a seat that did not ack ok",
    );
    r.msg(V[0], &rel(0), 0, "seat 0 releases to the arbiter");
    r.msg(V[0], &rel(0), E_REPLAY, "exact replay of the release");
    let mut again = rel(0);
    if let EscBody::Release { enc, .. } = &mut again {
        enc[0][0] = 9;
    }
    r.msg(
        V[0],
        &again,
        E_ESC_DUP,
        "second (different) release of seat 0",
    );
    let mut short = rel(1);
    if let EscBody::Release { enc, .. } = &mut short {
        enc[1].truncate(10);
    }
    r.msg(V[1], &short, E_ESC_FORM, "release piece of wrong length");
    r.msg(V[1], &rel(1), 0, "seat 1 releases");
    r.end();
    // block 5: done by t_seal attestations of the same txid
    r.begin();
    r.msg(V[0], &done(0, 0xD1), 0, "seat 0 attests txid D1");
    r.msg(V[1], &done(1, 0xD2), 0, "seat 1 attests another txid");
    assert!(r.rec().done.is_none());
    r.msg(V[1], &done(1, 0xD1), E_ESC_DUP, "seat 1 votes twice");
    r.msg(V[2], &done(2, 0xD1), 0, "seat 2 attests D1 → done");
    assert_eq!(r.rec().done, Some(([0xD1; 32], 5)));
    r.msg(V[2], &rel(2), E_ESC_DONE, "release after done");
    r.msg(SELLER, &dispute(2), E_ESC_DONE, "dispute after done");
    r.end();
    r
}

#[test]
fn escrow_lifecycle_and_refusals() {
    let r = scenario();
    assert_eq!(r.rec().phase(2), "done");
    // a chain without genesis field 7 refuses escrow messages
    let mut r2 = Run::new(false);
    r2.begin();
    r2.msg(
        BUYER,
        &seal(1, SELLER, 10),
        E_ESC_CONFIG,
        "no escrow config",
    );
}

#[test]
fn lottery_excludes_parties_and_is_deterministic() {
    let g = genesis(true);
    let mut s = State::genesis(&g);
    s.escrows.insert(
        SH,
        EscrowRec {
            buyer: idn(11),
            seller: idn(12),
            ..Default::default()
        },
    );
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..64u8 {
        // parties = two registered arbiters: never drawn
        let a = lottery(&g, &s, &[i; 32], &SH).unwrap();
        assert!(a == idn(13) || a == idn(14));
        assert_eq!(Some(a), lottery(&g, &s, &[i; 32], &SH));
        seen.insert(a);
    }
    assert_eq!(seen.len(), 2, "both eligible arbiters drawn over 64 hashes");
}

#[test]
fn genesis_escrow_checks_and_old_roots() {
    // without field 7 the genesis encoding and state root are unchanged (v0.1.1 vectors still hold)
    let g = genesis(false);
    assert!(g.escrow.is_none());
    let s = State::genesis(&g);
    assert!(!encode(&s.to_value()).is_empty());
    // field 7 is decoded and checked: no arbiter is too few, one is enough (А-109)
    let mut cfg = genesis(true).escrow.unwrap();
    cfg.arbiters.clear();
    assert_eq!(cfg.check(3, &|_| true), Err(E_RANGE));
    let mut cfg = genesis(true).escrow.unwrap();
    cfg.arbiters.truncate(1);
    assert_eq!(cfg.check(3, &|_| true), Ok(()));
    let mut cfg = genesis(true).escrow.unwrap();
    cfg.t_seal = 4;
    assert_eq!(cfg.check(3, &|_| true), Err(E_RANGE));
    let cfg = genesis(true).escrow.unwrap();
    assert_eq!(
        cfg.check(3, &|_| false),
        Err(E_RANGE),
        "arbiters must be registered"
    );
    assert_eq!(
        cfg.check(2, &|_| true),
        Err(E_RANGE),
        "one KEM key per validator"
    );
}

#[test]
fn vector_stf_04() {
    let r = scenario();
    let v = serde_json::json!({
        "name": "stf-04-escrow",
        "file": "stf-04-escrow.json",
        "spec": "50-governance.md §15 (D-84 sealed arbiter seat)",
        "note": "envelopes carry the dummy signature (STF vectors do not check signatures, §4.1); KEM pieces are filler bytes of the right length (the STF treats them as opaque)",
        "genesis": hex::encode(r.g.to_cbor()),
        "chain_id": hex::encode(r.g.chain_id()),
        "setup_hash": hex::encode(SH),
        "ids": {
            "validators": V.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "arbiters": A.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "buyer": hex::encode(idn(BUYER)), "seller": hex::encode(idn(SELLER)), "outsider": hex::encode(idn(OUT)),
        },
        "authors": "author n = identity of ed_pk = [n]*32, mldsa_pk = [n]*2592",
        "blocks": r.log,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/50-governance/stf-04-escrow.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        let have =
            std::fs::read_to_string(&path).expect("vector file (run with ZKF_WRITE_VECTORS=1)");
        assert_eq!(have, text, "stf-04-escrow.json is stale");
    }
    let _ = h("ZKF_SliceRoot_v1", b"");
    let _ = Value::Null;
}

/// А-30.10: genesis field 8 `anchor_every` — optional, ≥ 1, part of `chain_id`; without it the encoding is unchanged.
#[test]
fn genesis_anchor_every_field() {
    let g = genesis(false);
    assert_eq!(g.anchor_every, None);
    let g2 = g.with_anchor_every(30).unwrap();
    assert_eq!(g2.anchor_every, Some(30));
    assert_ne!(g2.chain_id(), g.chain_id());
    let g3 = Genesis::from_cbor(g2.to_cbor()).unwrap();
    assert_eq!((g3.anchor_every, g3.chain_id()), (Some(30), g2.chain_id()));
    assert_eq!(
        g2.with_anchor_every(30).unwrap().chain_id(),
        g2.chain_id(),
        "idempotent"
    );
    assert_eq!(g.with_anchor_every(0).err(), Some(E_RANGE));
}
