//! STF-50G §15.14–15.15: the Zcash beacon of the arbiter lottery (D-94, А-31.4) and the seat-key epochs with re-seal
//! (D-93, А-31.3) — `BeaconVote`, `SeatKey`, `SealRotate`, `EscrowSeal.9`, the begin-block drop of stale waiting seals
//! and the pruning of old seat keys, with every refusal. Writes / checks the vector
//! `docs/spec/test-vectors/50-governance/stf-07-escrow-beacon-epochs.json` (`ZKF_WRITE_VECTORS=1`).

use zbond_gov_core::cbor::encode;
use zbond_gov_core::codes::*;
use zbond_gov_core::escrow::*;
use zbond_gov_core::group::{encode_point, gen, Scalar};
use zbond_gov_core::hash::h_parts;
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
// identities: validators 1..3 (seats 0..2), arbiters 11..13, buyer 21, seller 22
const V: [u8; 3] = [1, 2, 3];
const A: [u8; 3] = [11, 12, 13];
const BUYER: u8 = 21;
const SELLER: u8 = 22;
const SH: [u8; 32] = [0x5E; 32];
const SH2: [u8; 32] = [0x6E; 32];
const SH4: [u8; 32] = [0x8E; 32];
const BEACON_K: u64 = 2;
const EPOCH_LEN: u64 = 4;
const ZC: u64 = 100;
const HY: [u8; 32] = [0xA2; 32];

fn idx(dom: &str, seed: &[u8; 32]) -> u64 {
    let r = h_parts(dom, &[seed, &SH]);
    u64::from_le_bytes(r[..8].try_into().unwrap()) % 3
}
/// The beacon hash of the vector: one whose draw differs between the v2 and the v1 domain, so that a checker using the
/// wrong domain fails.
fn hx() -> [u8; 32] {
    (0xB1u8..)
        .map(|b| [b; 32])
        .find(|x| idx(DOM_LOTTERY_V2, x) != idx(DOM_LOTTERY, x))
        .unwrap()
}

fn pt(k: u64) -> [u8; 32] {
    encode_point(&(gen() * Scalar::from(k)))
}

fn genesis(on: bool) -> Genesis {
    let all: Vec<u8> = V
        .iter()
        .chain(A.iter())
        .copied()
        .chain([BUYER, SELLER])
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
        beacon_k: on.then_some(BEACON_K),
        epoch_len: on.then_some(EPOCH_LEN),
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
        "zbond-escrow-epoch-test",
        Some(&cfg),
    )
    .unwrap()
}

fn seal(sh: [u8; 32], dealer: u64, peer: u8, k: u64, epoch: Option<u64>) -> EscBody {
    EscBody::Seal {
        setup_hash: sh,
        dealer,
        peer: idn(peer),
        c: [pt(k), pt(k + 1)],
        d: vec![pt(k + 2)],
        enc: vec![vec![dealer as u8; SEALED_PIECE_LEN]; 3],
        terms: None,
        named: None,
        epoch,
    }
}
fn ack(sh: [u8; 32], seat: u64) -> EscBody {
    EscBody::Ack {
        setup_hash: sh,
        seat,
        ok: true,
    }
}
fn key(seat: u64, epoch: u64, b: u8) -> EscBody {
    EscBody::SeatKey {
        seat,
        epoch,
        ek: vec![b; KEM_EK_LEN],
        x_pk: [b; 32],
    }
}
fn rot(sh: [u8; 32], seat: u64, epoch: u64) -> EscBody {
    EscBody::SealRotate {
        setup_hash: sh,
        seat,
        epoch,
        enc: [
            vec![0xA0 + seat as u8; SEALED_PIECE_LEN],
            vec![0xB0 + seat as u8; SEALED_PIECE_LEN],
        ],
    }
}
fn vote(sh: [u8; 32], seat: u64, z: u64, hash: [u8; 32]) -> EscBody {
    EscBody::BeaconVote {
        setup_hash: sh,
        seat,
        z,
        hash,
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
    fn new(on: bool) -> Run {
        let g = genesis(on);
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
        begin_block(&mut self.s, &self.g, h, prev, ZC, &[], &[]).unwrap();
    }
    fn end(&mut self) {
        let hd = finish_block(&mut self.s);
        let esc: serde_json::Map<String, serde_json::Value> = self
            .s
            .escrows
            .iter()
            .map(|(k, r)| {
                (
                    hex::encode(k),
                    serde_json::json!(hex::encode(encode(&r.to_value()))),
                )
            })
            .collect();
        self.log.push(serde_json::json!({
            "height": hd.height,
            "prev": hex::encode(self.prev),
            "zc_tip": self.s.zc_tip,
            "msgs": std::mem::take(&mut self.block),
            "block_hash": hex::encode(zbond_gov_core::block_hash(&hd)),
            "state_root": hex::encode(state_root(&self.s)),
            "escrows": esc,
            "seat_keys": hex::encode(encode(&seat_keys_value(&self.s.seat_keys))),
            "seal_wait": self.s.seal_wait.len(),
        }));
    }
    fn empty(&mut self) {
        self.begin();
        self.end();
    }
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
}

fn scenario() -> Run {
    let mut r = Run::new(true);
    // h 1 (epoch 0): next-epoch keys; seals name their key epoch
    r.begin();
    r.msg(1, &key(0, 1, 0x41), 0, "seat 0 key for epoch 1");
    r.msg(
        1,
        &key(0, 1, 0x42),
        E_ESC_DUP,
        "seat 0 second key for epoch 1",
    );
    r.msg(
        2,
        &key(1, 2, 0x43),
        E_EPOCH,
        "key for epoch 2 in epoch 0 (only the next epoch)",
    );
    r.msg(2, &key(1, 0, 0x43), E_EPOCH, "key for the current epoch");
    r.msg(2, &key(0, 1, 0x43), E_ESC_SEAT, "key for another seat");
    let mut short = key(1, 1, 0x44);
    if let EscBody::SeatKey { ek, .. } = &mut short {
        ek.truncate(100);
    }
    r.msg(2, &short, E_ESC_FORM, "ek of the wrong length");
    let mut big = key(1, 1, 0x44);
    if let EscBody::SeatKey { ek, .. } = &mut big {
        ek[0] = 0xff;
        ek[1] = 0x0f; // first 12-bit coefficient 0xfff >= q = 3329
    }
    r.msg(2, &big, E_ESC_FORM, "ek coefficient not reduced mod q");
    let mut low = key(1, 1, 0x44);
    if let EscBody::SeatKey { x_pk, .. } = &mut low {
        *x_pk = [0; 32];
        x_pk[0] = 1;
        x_pk[31] = 0x80; // the point 1 with the top bit set
    }
    r.msg(2, &low, E_ESC_FORM, "X25519 key of small order");
    r.msg(2, &key(1, 1, 0x44), 0, "seat 1 key for epoch 1");
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 2, None),
        E_ESC_FORM,
        "seal without its key epoch",
    );
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 2, Some(1)),
        E_EPOCH,
        "seal to a future epoch",
    );
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 2, Some(0)),
        0,
        "buyer seal, epoch 0",
    );
    r.msg(
        SELLER,
        &seal(SH, 2, BUYER, 6, Some(0)),
        0,
        "seller seal, epoch 0: escrow",
    );
    r.msg(
        BUYER,
        &seal(SH2, 1, SELLER, 10, Some(0)),
        0,
        "a seal that never finds its pair",
    );
    r.end();
    // h 2: acks; nothing to rotate within the pieces' epoch; no beacon before a dispute
    r.begin();
    for (v, seat) in [(1, 0), (2, 1), (3, 2)] {
        r.msg(v, &ack(SH, seat), 0, "ack");
    }
    r.msg(
        1,
        &rot(SH, 0, 0),
        E_EPOCH,
        "re-seal into the pieces' own epoch",
    );
    r.msg(
        1,
        &vote(SH, 0, ZC + BEACON_K, hx()),
        E_ESC_STATE,
        "beacon vote without a dispute",
    );
    r.end();
    // h 3: dispute: z = zc_tip + beacon_k
    r.begin();
    r.msg(
        BUYER,
        &EscBody::Dispute {
            setup_hash: SH,
            by: 1,
            evidence: [7; 32],
        },
        0,
        "dispute: z = zc_tip + beacon_k",
    );
    r.end();
    assert_eq!(r.s.escrows[&SH].beacon.as_ref().unwrap().z, ZC + BEACON_K);
    // h 4 (epoch 1): the lottery waits; seats re-seal to their epoch-1 keys; votes split
    r.begin();
    assert!(
        r.s.escrows[&SH].arbiter.is_none(),
        "no draw before the beacon"
    );
    r.msg(1, &rot(SH, 0, 1), 0, "seat 0 re-seals to epoch 1");
    let mut again = rot(SH, 0, 1);
    if let EscBody::SealRotate { enc, .. } = &mut again {
        enc[0][0] ^= 1;
    }
    r.msg(1, &again, E_EPOCH, "second re-seal into the same epoch");
    r.msg(2, &rot(SH, 1, 2), E_EPOCH, "re-seal into a future epoch");
    let mut bad = rot(SH, 1, 1);
    if let EscBody::SealRotate { enc, .. } = &mut bad {
        enc[1].pop();
    }
    r.msg(2, &bad, E_ESC_FORM, "re-sealed piece of the wrong length");
    r.msg(2, &rot(SH, 0, 1), E_ESC_SEAT, "re-seal for another seat");
    r.msg(2, &rot(SH, 1, 1), 0, "seat 1 re-seals to epoch 1");
    r.msg(
        1,
        &vote(SH, 0, ZC + BEACON_K + 1, hx()),
        E_BEACON_Z,
        "vote for another height",
    );
    r.msg(1, &vote(SH, 0, ZC + BEACON_K, hx()), 0, "seat 0 votes X");
    r.msg(
        1,
        &vote(SH, 0, ZC + BEACON_K, HY),
        E_ESC_DUP,
        "seat 0 votes twice",
    );
    r.msg(
        2,
        &vote(SH, 1, ZC + BEACON_K, HY),
        0,
        "seat 1 votes Y (reorg view): no agreement yet",
    );
    r.msg(
        BUYER,
        &seal(SH4, 1, SELLER, 14, Some(0)),
        0,
        "seal to the last epoch's keys is accepted",
    );
    r.msg(
        SELLER,
        &seal(SH4, 2, BUYER, 18, Some(1)),
        0,
        "pair to the current epoch's keys: escrow",
    );
    r.msg(1, &key(0, 2, 0x45), 0, "seat 0 key for epoch 2");
    r.end();
    // h 5: t_seal equal votes fix the beacon
    r.begin();
    assert!(r.s.escrows[&SH].arbiter.is_none());
    r.msg(
        3,
        &vote(SH, 2, ZC + BEACON_K, hx()),
        0,
        "seat 2 votes X: beacon fixed",
    );
    r.end();
    // h 6: the lottery from H(v2, hash_z ‖ setup_hash)
    r.begin();
    let want = {
        let rr = h_parts(DOM_LOTTERY_V2, &[&hx(), &SH]);
        let x = u64::from_le_bytes(rr[..8].try_into().unwrap());
        idn(A[(x % 3) as usize])
    };
    assert_eq!(r.s.escrows[&SH].arbiter.map(|x| x.0), Some(want));
    r.msg(
        2,
        &vote(SH, 1, ZC + BEACON_K, hx()),
        E_ESC_STATE,
        "vote after the draw",
    );
    r.msg(
        1,
        &EscBody::Release {
            setup_hash: SH,
            seat: 0,
            enc: [vec![1; SEALED_PIECE_LEN], vec![2; SEALED_PIECE_LEN]],
        },
        0,
        "release from the re-sealed pieces (off-chain)",
    );
    r.end();
    r.empty(); // h 7
               // h 8 (epoch 2): the waiting epoch-0 seal is dropped (older than the last epoch); seats re-seal again
    r.begin();
    assert!(r.s.seal_wait.is_empty(), "stale waiting seal dropped");
    r.msg(1, &rot(SH, 0, 2), 0, "seat 0 re-seals to epoch 2");
    r.msg(
        3,
        &rot(SH, 2, 2),
        0,
        "seat 2 (genesis key still in effect) re-seals to epoch 2",
    );
    r.msg(
        BUYER,
        &seal(SH2, 1, SELLER, 30, Some(0)),
        E_EPOCH,
        "seal two epochs back",
    );
    for (v, seat) in [(1, 0), (2, 1)] {
        r.msg(
            v,
            &EscBody::Done {
                setup_hash: SH,
                seat,
                txid: [0xDD; 32],
            },
            0,
            "done vote",
        );
    }
    r.end();
    // h 9..11, then h 12 (epoch 3): the epoch-1 key of seat 0 is no longer in effect from epoch 2 on: pruned
    for _ in 9..12 {
        r.empty();
    }
    r.begin();
    assert_eq!(
        r.s.seat_keys[&0].keys().copied().collect::<Vec<_>>(),
        vec![2],
        "seat 0: only the key in effect from epoch 2"
    );
    assert_eq!(
        r.s.seat_keys[&1].keys().copied().collect::<Vec<_>>(),
        vec![1],
        "seat 1: its epoch-1 key is still the one in effect"
    );
    r.msg(3, &rot(SH, 2, 3), E_ESC_DONE, "no re-seal after EscrowDone");
    r.msg(
        2,
        &rot(SH4, 1, 3),
        E_ESC_NOT_ACKED,
        "re-seal of a seat that did not ack",
    );
    r.end();
    r
}

#[test]
fn beacon_and_epoch_rules() {
    let r = scenario();
    assert_eq!(
        seat_key(&r.g, &r.s, 0, 3).unwrap().0,
        vec![0x45; KEM_EK_LEN]
    );
    assert_eq!(
        seat_key(&r.g, &r.s, 1, 3).unwrap().0,
        vec![0x44; KEM_EK_LEN]
    );
    assert_eq!(seat_key(&r.g, &r.s, 2, 3).unwrap().0, vec![3; KEM_EK_LEN]);
    let rec = &r.s.escrows[&SH];
    assert_eq!(rec.piece_epoch(0), 2);
    assert_eq!(rec.piece_epoch(1), 1);
    assert_eq!(rec.piece_epoch(2), 2);
    let r4 = &r.s.escrows[&SH4];
    assert_eq!(r4.piece_epoch(0), 0, "older of the two seals' epochs");
    // genesis round trip of the new fields
    let g2 = Genesis::from_cbor(r.g.to_cbor()).unwrap();
    let c = g2.escrow.unwrap();
    assert_eq!((c.beacon_k, c.epoch_len), (Some(BEACON_K), Some(EPOCH_LEN)));
}

#[test]
fn without_the_options_new_messages_refused() {
    let mut r = Run::new(false);
    r.begin();
    r.msg(1, &key(0, 1, 0x41), E_ESC_CONFIG, "no epochs: SeatKey");
    r.msg(
        BUYER,
        &seal(SH, 1, SELLER, 2, Some(0)),
        E_ESC_FORM,
        "no epochs: seal with an epoch",
    );
    r.msg(BUYER, &seal(SH, 1, SELLER, 2, None), 0, "seal");
    r.msg(SELLER, &seal(SH, 2, BUYER, 6, None), 0, "seal");
    r.end();
    r.begin();
    r.msg(1, &ack(SH, 0), 0, "ack");
    r.msg(2, &ack(SH, 1), 0, "ack");
    r.msg(1, &rot(SH, 0, 1), E_ESC_CONFIG, "no epochs: SealRotate");
    r.msg(
        BUYER,
        &EscBody::Dispute {
            setup_hash: SH,
            by: 1,
            evidence: [7; 32],
        },
        0,
        "dispute",
    );
    r.msg(
        1,
        &vote(SH, 0, 1, hx()),
        E_ESC_CONFIG,
        "no beacon: BeaconVote",
    );
    r.end();
    r.begin();
    assert!(
        r.s.escrows[&SH].arbiter.is_some(),
        "v1 lottery at dispute + 1"
    );
    assert!(r.s.escrows[&SH].beacon.is_none());
    r.end();
}

#[test]
fn vector_stf_07() {
    let r = scenario();
    let v = serde_json::json!({
        "name": "stf-07-escrow-beacon-epochs",
        "file": "stf-07-escrow-beacon-epochs.json",
        "spec": "50-governance.md §15.14 (Zcash beacon of the lottery, D-94) and §15.15 (seat-key epochs, re-seal, D-93)",
        "note": "envelopes carry the dummy signature (STF vectors do not check signatures, §4.1); pieces are filler bytes of the right length (opaque to the STF); KEM keys are filler bytes that pass the SeatKey form check (12-bit coefficients < 3329, X25519 key not of small order, А-39.1); every header carries zc_tip 100; seat_keys = canonical State field 16 value after the block",
        "genesis": hex::encode(r.g.to_cbor()),
        "chain_id": hex::encode(r.g.chain_id()),
        "ids": {
            "validators": V.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "arbiters": A.iter().map(|i| hex::encode(idn(*i))).collect::<Vec<_>>(),
            "buyer": hex::encode(idn(BUYER)), "seller": hex::encode(idn(SELLER)),
        },
        "authors": "author n = identity of ed_pk = [n]*32, mldsa_pk = [n]*2592",
        "blocks": r.log,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/50-governance/stf-07-escrow-beacon-epochs.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        let have =
            std::fs::read_to_string(&path).expect("vector file (write with ZKF_WRITE_VECTORS=1)");
        assert_eq!(
            have, text,
            "stf-07 vector differs: regenerate with ZKF_WRITE_VECTORS=1"
        );
    }
}
