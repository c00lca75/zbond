//! А-80…А-82 (spec §15.16): arbiters elected and removed by a secret ballot of people with completed deals, each
//! ballot weighted by the reputation formula (`36` §1.1); only the committee's threshold tally reveals the sums.

use zbond_gov_core::ballot::{make_ballot_rand, tally_share_rand, Choice};
use zbond_gov_core::codes::*;
use zbond_gov_core::escrow::*;
use zbond_gov_core::group::{decode_point, encode_point, gen, Scalar};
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
const V: [u8; 3] = [1, 2, 3];
const A: [u8; 3] = [11, 12, 13];
// people 31..39; 30 has no deals
const P: [u8; 10] = [30, 31, 32, 33, 34, 35, 36, 37, 38, 39];
const WINDOW: u64 = 5;

fn genesis(elect: Option<ElectCfg>) -> Genesis {
    genesis_with(elect, None)
}

fn genesis_with(elect: Option<ElectCfg>, stake: Option<StakeCfg>) -> Genesis {
    let all: Vec<u8> = V.iter().chain(A.iter()).chain(P.iter()).copied().collect();
    let cfg = EscrowCfg {
        t_seal: 2,
        kem: V.iter().map(|i| (vec![*i; KEM_EK_LEN], [*i; 32])).collect(),
        arbiters: A
            .iter()
            .map(|i| (idn(*i), vec![*i; KEM_EK_LEN], [*i; 32]))
            .collect(),
        stake,
        t_case: None,
        beacon_k: None,
        epoch_len: None,
        elect,
    };
    Genesis::build_with_escrow(
        Params::default(),
        all.iter().map(|i| (ed(*i), ml(*i))).collect(),
        V.iter().map(|i| idn(*i)).collect(),
        Committee {
            t: 1,
            pk: encode_point(&(gen() * Scalar::from(9u64))),
            members: vec![Member {
                index: 1,
                id: idn(1),
                pk_i: encode_point(&(gen() * Scalar::from(9u64))),
            }],
        },
        vec![],
        "uview-test",
        "uivk-test",
        "zkf-elect-test",
        Some(&cfg),
    )
    .unwrap()
}

/// A completed escrow between `a` and `b` at height `h` (as `EscrowDone` leaves it; the lifecycle itself is
/// covered by `escrow_stf.rs`).
fn deal(s: &mut State, k: u8, a: u8, b: u8, h: u64) {
    s.escrows.insert(
        [k; 32],
        EscrowRec {
            buyer: idn(a),
            seller: idn(b),
            opened: Some(h),
            done: Some(([k; 32], h)),
            ..Default::default()
        },
    );
}

struct Run {
    g: Genesis,
    s: State,
}

impl Run {
    fn block(&mut self) {
        let h = self.s.height + 1;
        let prev = self.s.prev_hash;
        begin_block(&mut self.s, &self.g, h, prev, 0, &[], &[]).unwrap();
    }
    fn end(&mut self) {
        finish_block(&mut self.s);
    }
    fn msg(&mut self, who: u8, b: &EscBody, want: u16, note: &str) {
        let env = unsigned_envelope(b.typ(), idn(who), b.to_value()).to_cbor();
        let got = apply_msg(&mut self.s, &self.g, &env).err().unwrap_or(0);
        assert_eq!(got, want, "{note}: got 0x{got:04X}, want 0x{want:04X}");
    }
}

fn stand(i: u8) -> EscBody {
    EscBody::ArbStand {
        ek: vec![i; KEM_EK_LEN],
        x_pk: [i; 32],
    }
}
/// The same stand with another `x_pk` (an identical envelope would be a replay).
fn stand2(i: u8) -> EscBody {
    EscBody::ArbStand {
        ek: vec![i; KEM_EK_LEN],
        x_pk: [i ^ 0xFF; 32],
    }
}
fn recall(a: u8) -> EscBody {
    EscBody::ArbRecall { arbiter: idn(a) }
}

impl Run {
    fn poll(&self, t: u8) -> &Poll {
        self.s.arbs[&idn(t)].poll.as_ref().unwrap()
    }
    /// A real encrypted ballot of `who` on the open vote about `t`.
    fn ballot(&self, who: u8, t: u8, c: Choice) -> EscBody {
        let pid = self.poll(t).id(&idn(t));
        let b = make_ballot_rand(
            self.g.committee_pk(),
            &self.g.chain_id(),
            &pid,
            &idn(who),
            c,
        );
        EscBody::ArbVote {
            target: idn(t),
            ct: b.ct,
            proof: b.proof,
        }
    }
    /// The committee's (t = 1, secret 9) decryption share of the vote about `t`.
    fn tally(&self, t: u8) -> EscBody {
        let p = self.poll(t);
        let pt = |x: &[u8; 32]| decode_point(x).unwrap();
        let (d, proof) = tally_share_rand(
            &self.g.chain_id(),
            &p.id(&idn(t)),
            1,
            &Scalar::from(9u64),
            &pt(&p.sums[0]),
            &pt(&p.sums[2]),
        );
        EscBody::ArbTally {
            target: idn(t),
            member: 1,
            d,
            proof,
        }
    }
    fn until(&mut self, h: u64) {
        while self.s.height < h {
            self.block();
            self.end();
        }
    }
}

fn run(elect: Option<ElectCfg>) -> Run {
    let g = genesis(elect);
    let mut s = State::genesis(&g);
    // 31 dealt with 32 and 33 (two counterparties); 34..38 each with two different people; 39 twice with 38 only
    deal(&mut s, 1, 31, 32, 0);
    deal(&mut s, 2, 33, 31, 0);
    deal(&mut s, 3, 34, 35, 0);
    deal(&mut s, 4, 36, 34, 0);
    deal(&mut s, 5, 35, 36, 0);
    deal(&mut s, 6, 37, 38, 0);
    deal(&mut s, 7, 38, 32, 0);
    deal(&mut s, 8, 37, 33, 0);
    deal(&mut s, 9, 39, 38, 0);
    deal(&mut s, 10, 38, 39, 0);
    Run { g, s }
}

/// 2 counterparties to stand or vote; 3 points of yes weight (each deal here = 1 point, 10 tenths); 5 blocks.
fn cfg() -> ElectCfg {
    ElectCfg {
        deals: 2,
        quorum: 3,
        window: WINDOW,
        min_zat: None,
        probation: None,
        zk: false,
        cold: false,
    }
}

#[test]
fn weight_is_the_reputation_formula() {
    let r = run(None);
    // no terms → V = 0.1 ZEC → 1 point per deal; 39's second deal with 38 counts ½ (k = 2)
    assert_eq!(vote_weight(&r.s, &idn(31), 0, None), 20);
    assert_eq!(vote_weight(&r.s, &idn(39), 0, None), 15);
    assert_eq!(vote_weight(&r.s, &idn(30), 0, None), 0);
    let mut s = r.s.clone();
    s.escrows.get_mut(&[1; 32]).unwrap().terms = Some((100_000_000, 100)); // 1 ZEC: 3.459 points
    assert_eq!(vote_weight(&s, &idn(31), 0, None), 44);
    // a year later the pluses are halved
    assert_eq!(
        vote_weight(&s, &idn(31), zbond_gov_core::rep::HALF_LIFE, None),
        22
    );
    // a whale is capped at 40 points
    for k in 0..30u8 {
        s.escrows.insert(
            [200 + (k % 50); 32],
            EscrowRec {
                buyer: idn(31),
                seller: idn(100 + k),
                done: Some(([0; 32], 0)),
                terms: Some((150_000_000, 100)),
                ..Default::default()
            },
        );
    }
    assert_eq!(vote_weight(&s, &idn(31), 0, None), 400);
}

#[test]
fn secret_weighted_election() {
    let mut r = run(Some(cfg()));
    assert_eq!(
        deal_rep(&r.s, &idn(39), 0),
        1,
        "two deals with one person: one counterparty"
    );
    r.block();
    r.msg(30, &stand(30), E_ARB_REP, "no deals: cannot stand");
    r.msg(39, &stand(39), E_ARB_REP, "one counterparty: cannot stand");
    r.msg(
        11,
        &stand(11),
        E_ARB_ELECT,
        "a genesis arbiter does not stand",
    );
    let bad = EscBody::ArbStand {
        ek: vec![1; 5],
        x_pk: [1; 32],
    };
    r.msg(31, &bad, E_ESC_FORM, "KEM key of the wrong length");
    r.msg(31, &stand(31), 0, "31 stands");
    r.msg(
        31,
        &stand2(31),
        E_ARB_ELECT,
        "not again while the vote is open",
    );
    let b = r.ballot(31, 31, Choice::Yes);
    r.msg(31, &b, E_ARB_ELECT, "no vote for oneself");
    let b = r.ballot(32, 31, Choice::Yes);
    r.msg(32, &b, E_ARB_ELECT, "a deal partner does not vote");
    let b = r.ballot(30, 31, Choice::Yes);
    r.msg(30, &b, E_ARB_REP, "no deals: no vote");
    let b = r.ballot(39, 31, Choice::Yes);
    r.msg(39, &b, E_ARB_REP, "one counterparty: no vote");
    // a ballot made for another voter (its proofs bind the voter's ID) is refused
    let mut b = r.ballot(35, 31, Choice::Yes);
    r.msg(34, &b, E_BALLOT_PROOF, "ballot of another voter");
    if let EscBody::ArbVote { proof, .. } = &mut b {
        proof.truncate(10);
    }
    r.msg(35, &b, E_BALLOT_FORM, "malformed proof");
    let b = r.ballot(34, 31, Choice::Yes);
    r.msg(34, &b, 0, "34 yes (secret)");
    let b2 = r.ballot(34, 31, Choice::No);
    r.msg(34, &b2, E_ESC_DUP, "one ballot per person");
    let b = r.ballot(35, 31, Choice::Yes);
    r.msg(35, &b, 0, "35 yes");
    r.end();
    // the chain stores only who voted, their weights and encrypted sums
    let p = r.poll(31).clone();
    assert_eq!(p.voters.len(), 2);
    assert_eq!(p.total(), 40);
    // deals completed after the vote opened give no ballot
    r.block();
    let hh = r.s.height;
    deal(&mut r.s, 20, 30, 32, hh);
    deal(&mut r.s, 21, 30, 33, hh);
    let b = r.ballot(30, 31, Choice::Yes);
    r.msg(30, &b, E_ARB_REP, "deals after the opening do not count");
    let b = r.ballot(36, 31, Choice::Yes);
    r.msg(36, &b, 0, "36 yes");
    let b = r.ballot(37, 31, Choice::No);
    r.msg(37, &b, 0, "37 no");
    let t = r.tally(31);
    r.msg(1, &t, E_WINDOW, "no tally while the vote is open");
    r.end();
    r.until(1 + WINDOW - 1);
    r.block();
    let b = r.ballot(38, 31, Choice::Yes);
    r.msg(38, &b, E_WINDOW, "ballot after the window");
    let t = r.tally(31);
    r.msg(2, &t, E_TALLY_MEMBER, "not the committee member");
    let mut bad_t = r.tally(31);
    if let EscBody::ArbTally { d, .. } = &mut bad_t {
        d[0] = encode_point(&gen());
    }
    r.msg(1, &bad_t, E_TALLY_PROOF, "a wrong decryption share");
    r.msg(1, &t, 0, "the committee decrypts the sums only");
    let res = r.poll(31).result.unwrap();
    assert_eq!(
        (res.0, res.1),
        (60, 20),
        "yes 3 voters × 2 points, no 1 × 2 points"
    );
    assert_eq!(
        arbiter_list(&r.g, &r.s).len(),
        3,
        "serves from the next block"
    );
    r.end();
    r.block();
    let l = arbiter_list(&r.g, &r.s);
    assert_eq!(l.len(), 4, "6 ≥ 3 points and ≥ ⅔: elected");
    assert_eq!(l[3], (idn(31), vec![31; KEM_EK_LEN], [31; 32]));
    r.msg(
        31,
        &stand2(31),
        E_ARB_ELECT,
        "an elected arbiter does not stand again",
    );
    // 37 stands and loses: yes 4 points, no 4 points < ⅔
    r.msg(37, &stand(37), 0, "37 stands");
    r.end();
    r.block();
    for (v, c) in [
        (34, Choice::Yes),
        (35, Choice::Yes),
        (31, Choice::No),
        (36, Choice::No),
    ] {
        let b = r.ballot(v, 37, c);
        r.msg(v, &b, 0, "ballot");
    }
    let b = r.ballot(32, 37, Choice::Abstain);
    r.msg(32, &b, 0, "an abstention counts in neither sum");
    r.end();
    let stood = r.poll(37).h;
    r.until(stood + WINDOW - 1);
    r.block();
    let t = r.tally(37);
    r.msg(1, &t, 0, "tally");
    let res = r.poll(37).result.unwrap();
    assert_eq!((res.0, res.1), (40, 40));
    r.end();
    r.until(r.s.height + 2);
    assert_eq!(
        arbiter_list(&r.g, &r.s).len(),
        4,
        "4 of 8 points < ⅔: not elected"
    );
    r.block();
    r.msg(37, &stand2(37), 0, "37 may stand again");
    r.end();
}

#[test]
fn without_elect_config_nothing_changes() {
    let mut r = run(None);
    r.block();
    r.msg(
        31,
        &stand(31),
        E_ESC_CONFIG,
        "no election without EscrowCfg.7",
    );
    r.msg(34, &recall(11), E_ESC_CONFIG, "no recall either");
    r.end();
    let c = cfg();
    let mut e = r.g.escrow.clone().unwrap();
    let old = zbond_gov_core::cbor::encode(&e.to_value());
    e.elect = Some(c.clone());
    let new = zbond_gov_core::cbor::encode(&e.to_value());
    assert_ne!(old, new);
    let back = EscrowCfg::from_value(&zbond_gov_core::cbor::decode(&new).unwrap()).unwrap();
    assert_eq!(back.elect, Some(c));
    let _ = state_root(&State::genesis(&r.g));
}

fn drawn(r: &Run, who: u8) -> bool {
    (0..64u8).any(|k| {
        let mut s = r.s.clone();
        let sh = [200 - k; 32];
        s.escrows.insert(
            sh,
            EscrowRec {
                buyer: idn(32),
                seller: idn(33),
                opened: Some(1),
                ..Default::default()
            },
        );
        lottery(&r.g, &s, &[k; 32], &sh) == Some(idn(who))
    })
}

#[test]
fn secret_recall_removes_an_arbiter() {
    let mut r = run(Some(cfg()));
    assert!(drawn(&r, 11), "a genesis arbiter is in the draw");
    r.block();
    r.msg(30, &recall(11), E_ARB_REP, "no deals: cannot open a recall");
    r.msg(34, &recall(31), E_ARB_NOT_ARBITER, "not an arbiter");
    r.msg(34, &recall(11), 0, "34 opens a recall of 11");
    r.msg(35, &recall(11), E_ARB_ELECT, "one vote at a time");
    for v in [34, 35, 36] {
        let b = r.ballot(v, 11, Choice::Yes);
        r.msg(v, &b, 0, "remove");
    }
    r.end();
    assert!(drawn(&r, 11), "still serves while the vote runs");
    r.until(1 + WINDOW - 1);
    r.block();
    let t = r.tally(11);
    r.msg(1, &t, 0, "tally");
    r.end();
    r.block();
    r.end();
    assert!(recalled(&r.g, &r.s, &idn(11)));
    assert!(!drawn(&r, 11), "a removed arbiter takes no new case");
    assert_eq!(
        arbiter_list(&r.g, &r.s).len(),
        3,
        "the list keeps its indices"
    );
    r.block();
    r.msg(37, &recall(11), E_ARB_ELECT, "already removed");
    r.end();
}

#[test]
fn elected_arbiter_is_drawn_and_keeps_its_index() {
    let mut r = run(Some(cfg()));
    r.block();
    r.msg(31, &stand(31), 0, "31 stands");
    r.end();
    r.block();
    for v in [34, 35, 36] {
        let b = r.ballot(v, 31, Choice::Yes);
        r.msg(v, &b, 0, "yes");
    }
    r.end();
    r.until(1 + WINDOW);
    r.block();
    let t = r.tally(31);
    r.msg(1, &t, 0, "tally");
    r.end();
    r.block();
    r.end();
    let l1 = arbiter_list(&r.g, &r.s);
    assert_eq!(l1.len(), 4);
    r.block();
    r.msg(34, &stand(34), 0, "34 stands later");
    r.end();
    r.block();
    for v in [32, 37, 38] {
        let b = r.ballot(v, 34, Choice::Yes);
        r.msg(v, &b, 0, "yes");
    }
    r.end();
    let stood = r.poll(34).h;
    r.until(stood + WINDOW);
    r.block();
    let t = r.tally(34);
    r.msg(1, &t, 0, "tally");
    r.end();
    r.block();
    r.end();
    let l2 = arbiter_list(&r.g, &r.s);
    assert_eq!(
        &l2[..l1.len()],
        &l1[..],
        "append-only: earlier indices unchanged"
    );
    assert_eq!(l2[4].0, idn(34));
    assert!(
        drawn(&r, 34) || drawn(&r, 31),
        "an elected arbiter is in the draw"
    );
}

#[test]
fn dust_deals_do_not_count_with_min_zat() {
    let mut c = cfg();
    c.min_zat = Some(1_000_000);
    let mut r = run(Some(c));
    r.block();
    r.msg(
        31,
        &stand(31),
        E_ARB_REP,
        "deals without an amount do not count",
    );
    r.end();
    for (k, amt) in [(1u8, 999_999u64), (2, 1_000_000)] {
        r.s.escrows.get_mut(&[k; 32]).unwrap().terms = Some((amt, 100));
    }
    assert_eq!(deal_rep_min(&r.s, &idn(31), r.s.height, Some(1_000_000)), 1);
    r.s.escrows.get_mut(&[1; 32]).unwrap().terms = Some((1_000_000, 100));
    r.block();
    r.msg(
        31,
        &stand2(31),
        0,
        "two counterparties with big enough deals",
    );
    r.end();
}

/// Vector `stf-08-arb-elect-weights.json` (§15.16): escrows of a small deterministic market and, for every person,
/// `deal_rep` and `vote_weight` at several heights and `min_zat`; plus pass/fail of tallied votes. Checked
/// independently by `docs/spec/tools/check_arb_elect.py`.
#[test]
fn vector_stf_08_weights() {
    let r = run(None);
    let mut s = r.s.clone();
    s.escrows.clear();
    // xorshift: deterministic, no dependency
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let mut esc = vec![];
    for k in 0..60u64 {
        let a = 40 + (next() % 8) as u8;
        let mut b = 40 + (next() % 8) as u8;
        if b == a {
            b = 40 + ((b - 40 + 1) % 8);
        }
        let dh = next() % (3 * zbond_gov_core::rep::HALF_LIFE);
        let amount = match next() % 4 {
            0 => None,
            1 => Some(next() % 20_000_000),
            2 => Some(next() % 300_000_000),
            _ => Some(next() % 50_000_000_000),
        };
        let done = next() % 5 != 0;
        let mut sh = [0u8; 32];
        sh[..8].copy_from_slice(&k.to_le_bytes());
        s.escrows.insert(
            sh,
            EscrowRec {
                buyer: idn(a),
                seller: idn(b),
                opened: Some(dh),
                done: done.then_some(([0; 32], dh)),
                terms: amount.map(|v| (v, 100)),
                ..Default::default()
            },
        );
        esc.push(serde_json::json!({
            "setup_hash": hex::encode(sh), "buyer": a, "seller": b, "done_h": if done { serde_json::json!(dh) } else { serde_json::Value::Null },
            "amount": amount,
        }));
    }
    let mut q = vec![];
    for who in 40..48u8 {
        for at in [
            0,
            zbond_gov_core::rep::HALF_LIFE,
            2 * zbond_gov_core::rep::HALF_LIFE + 7,
            4 * zbond_gov_core::rep::HALF_LIFE,
        ] {
            for mz in [None, Some(10_000_000u64)] {
                q.push(serde_json::json!({
                    "who": who, "at": at, "min_zat": mz,
                    "deal_rep": deal_rep_min(&s, &idn(who), at, mz),
                    "weight": vote_weight(&s, &idn(who), at, mz),
                }));
            }
        }
    }
    let e = cfg();
    let mut polls = vec![];
    for (y, n) in [
        (0u64, 0u64),
        (30, 0),
        (29, 0),
        (30, 15),
        (30, 16),
        (60, 30),
        (60, 31),
        (400, 199),
    ] {
        let p = Poll {
            result: Some((y, n, 1)),
            ..Default::default()
        };
        polls.push(serde_json::json!({"yes": y, "no": n, "quorum_points": e.quorum, "passed": p.passed(&e)}));
    }
    let v = serde_json::json!({
        "name": "stf-08-arb-elect-weights",
        "spec": "50-governance.md §15.16 (А-80…А-82), 36 §1.1, data-structures §14.14",
        "note": "person n = identity_id([n]*32, [n]*2592); weight in tenths of a point; escrows without done_h are not completed",
        "half_life": zbond_gov_core::rep::HALF_LIFE,
        "v_ref": zbond_gov_core::rep::V_REF,
        "ids": (40..48u8).map(|i| (i.to_string(), serde_json::json!(hex::encode(idn(i))))).collect::<serde_json::Map<_, _>>(),
        "escrows": esc,
        "queries": q,
        "polls": polls,
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../docs/spec/test-vectors/50-governance/stf-08-arb-elect-weights.json");
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("ZKF_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    } else {
        let have =
            std::fs::read_to_string(&path).expect("vector file (run with ZKF_WRITE_VECTORS=1)");
        assert_eq!(have, text, "stf-08-arb-elect-weights.json is stale");
    }
}

#[test]
fn probation_needs_a_full_stake() {
    let mut e = cfg();
    e.probation = Some(2);
    let sc = StakeCfg {
        s_min: 1_000,
        rho: 2_000,
        fee_max: 500,
        committee: V
            .iter()
            .map(|i| {
                let mut k = [*i; 33];
                k[0] = 2;
                k
            })
            .collect(),
        min_lock: 10,
    };
    let g = genesis_with(Some(e), Some(sc));
    let mut s = State::genesis(&g);
    s.height = 100;
    // 31 is elected (serves from 50); 11 is a genesis arbiter; both with the same live stake of 30 % of the deal
    s.arbs.entry(idn(31)).or_default().elected = Some((vec![31; KEM_EK_LEN], [31; 32], 50));
    for a in [31u8, 11] {
        let r = s.arbs.entry(idn(a)).or_default();
        r.reg = Some(("u1x".into(), 100, 1));
        r.stake = Some(StakeRec {
            value: 300_000,
            refund_after: 1_000_000,
            active: Some(1),
            ..Default::default()
        });
    }
    let sh = [0xAB; 32];
    s.escrows.insert(
        sh,
        EscrowRec {
            buyer: idn(32),
            seller: idn(33),
            opened: Some(90),
            terms: Some((1_000_000, 200)),
            ..Default::default()
        },
    );
    assert!(on_probation(&g, &s, &idn(31)));
    assert!(
        !on_probation(&g, &s, &idn(11)),
        "genesis arbiters have no probation"
    );
    // А-110 (§15.21): with an election config every case needs 100 % unless both parties accept less (≥ 50 %);
    // probation and ρ no longer lower or raise it
    assert!(!can_take(&g, &s, &idn(11), &sh), "30 % < 100 %");
    assert!(!can_take(&g, &s, &idn(31), &sh), "30 % < 100 %");
    let set = |s: &mut State, a: u8, v: u64| {
        s.arbs
            .get_mut(&idn(a))
            .unwrap()
            .stake
            .as_mut()
            .unwrap()
            .value = v;
    };
    set(&mut s, 31, 1_000_000);
    assert!(can_take(&g, &s, &idn(31), &sh), "a full stake");
    set(&mut s, 31, 600_000);
    set(&mut s, 11, 600_000);
    assert!(
        !can_take(&g, &s, &idn(11), &sh),
        "60 %: not without consent"
    );
    s.escrows.get_mut(&sh).unwrap().cover = [Some(5_000), None];
    assert!(
        !can_take(&g, &s, &idn(11), &sh),
        "one party's consent is not enough"
    );
    s.escrows.get_mut(&sh).unwrap().cover = [Some(5_000), Some(7_000)];
    assert!(
        !can_take(&g, &s, &idn(11), &sh),
        "the stricter of the two counts: 60 % < 70 %"
    );
    s.escrows.get_mut(&sh).unwrap().cover = [Some(5_000), Some(5_000)];
    assert!(
        can_take(&g, &s, &idn(11), &sh),
        "both accept 50 %: 60 % is enough"
    );
    assert!(
        can_take(&g, &s, &idn(31), &sh),
        "consent applies on probation too"
    );
    assert_eq!(s.escrows[&sh].cover_need(), 5_000);
}

// ---------------------------------------------------------------- А-84: zero-knowledge ballots (§15.17)

fn zcfg() -> ElectCfg {
    ElectCfg { zk: true, ..cfg() }
}
fn sec(i: u8) -> zbond_zkrep::Dg {
    zk_secret(&[i; 32])
}

#[test]
fn zero_knowledge_election() {
    let mut r = run(Some(zcfg()));
    r.block();
    for i in 31..=39u8 {
        r.msg(i, &zk_key_body(&sec(i)), 0, "RepKey");
    }
    r.msg(
        31,
        &zk_key_body(&sec(99)),
        E_ESC_DUP,
        "one key per ID, forever",
    );
    // a bind proven with another secret than the registered key is refused
    let e34 = zk_unbound(&r.g, &r.s, &idn(34));
    assert_eq!(e34.len(), 2);
    let forged = zk_bind_body(&r.g, &r.s, &idn(34), &sec(35), &e34[0]).unwrap();
    r.msg(34, &forged, E_REP_PROOF, "bind under someone else's key");
    for i in 31..=39u8 {
        for e in zk_unbound(&r.g, &r.s, &idn(i)) {
            let b = zk_bind_body(&r.g, &r.s, &idn(i), &sec(i), &e).unwrap();
            r.msg(i, &b, 0, "RepBind");
        }
    }
    assert_eq!(r.s.zkrep.leaves.len(), 20, "10 deals, 2 parties each");
    let again = zk_bind_body(&r.g, &r.s, &idn(34), &sec(34), &e34[0]).unwrap();
    r.msg(34, &again, E_ESC_DUP, "a deal binds once");
    r.msg(31, &stand(31), 0, "31 stands (2 counterparties)");
    r.end();
    r.block();
    assert!(r.poll(31).rep.is_some(), "the poll keeps the tree snapshot");
    r.msg(
        34,
        &r.ballot(34, 31, Choice::Yes),
        E_ARB_ELECT,
        "open ballots are off",
    );

    let anon = 30; // a throwaway ID submits every ballot: the author says nothing about the voter
    let vote = |r: &Run, i: u8, c: Choice| zk_vote_body(&r.g, &r.s, &idn(i), &sec(i), &idn(31), c);
    // the target and its partners cannot even build a proof
    for i in [31u8, 32, 33] {
        assert_eq!(vote(&r, i, Choice::Yes).err(), Some(E_ARB_ELECT), "{i}");
    }
    // one counterparty (two deals with 38): proof is fine, the chain wants 2 distinct counterparties
    let b39 = vote(&r, 39, Choice::Yes).unwrap();
    r.msg(anon, &b39, E_ARB_REP, "39 has one counterparty");
    // a larger weight than proven
    let mut b35 = vote(&r, 35, Choice::Yes).unwrap();
    if let EscBody::ArbVoteZk { wsum, .. } = &mut b35 {
        *wsum += 1000;
    }
    r.msg(anon, &b35, E_REP_PROOF, "inflated weight");
    // a proof seen in the mempool cannot carry another choice: the ballot is bound into the STARK
    let b36 = vote(&r, 36, Choice::No).unwrap();
    let mut stolen = b36.clone();
    if let EscBody::ArbVoteZk { ct, proof, nu, .. } = &mut stolen {
        let pid = r.poll(31).id(&idn(31));
        let fresh = make_ballot_rand(r.g.committee_pk(), &r.g.chain_id(), &pid, nu, Choice::Yes);
        *ct = fresh.ct;
        *proof = fresh.proof;
    }
    r.msg(anon, &stolen, E_REP_PROOF, "front-run with another choice");
    let b34 = vote(&r, 34, Choice::Yes).unwrap();
    r.msg(anon, &b34, 0, "34 yes");
    r.msg(
        anon,
        &vote(&r, 34, Choice::No).unwrap(),
        E_ESC_DUP,
        "one ballot per member",
    );
    r.msg(anon, &vote(&r, 35, Choice::Yes).unwrap(), 0, "35 yes");
    r.msg(anon, &b36, 0, "36 no");
    r.msg(anon, &vote(&r, 37, Choice::Yes).unwrap(), 0, "37 yes");
    r.msg(
        anon,
        &vote(&r, 38, Choice::Abstain).unwrap(),
        0,
        "38 abstains",
    );
    let p = r.poll(31);
    assert_eq!(p.voters.len(), 5);
    for i in 31..=39u8 {
        assert!(!p.voters.contains_key(&idn(i)), "no voter ID on the chain");
    }
    // weights by the formula: 20 each, 38 has 3 counterparties and two deals with 39: 10 + 10 + 10 + 5
    let mut ws: Vec<u64> = p.voters.values().copied().collect();
    ws.sort();
    assert_eq!(ws, vec![20, 20, 20, 20, 35]);
    r.end();
    r.until(r.poll(31).h + WINDOW);
    r.block();
    r.msg(1, &r.tally(31), 0, "tally");
    r.end();
    assert_eq!(r.poll(31).result.map(|x| (x.0, x.1)), Some((60, 20)));
    r.block();
    r.end();
    assert!(
        arbiter_of(&r.g, &r.s, &idn(31)).is_some(),
        "31 elected by anonymous members"
    );
    // the state root covers the reputation tree
    let mut s2 = r.s.clone();
    s2.zkrep.leaves.pop();
    assert_ne!(state_root(&s2), state_root(&r.s));
}

// ---------------------------------------------------------------- А-86: a lost ruling costs the say (§15.18, D-50)

/// A disputed escrow between buyer `a` and seller `b`, assigned to arbiter `arb` (not yet done).
fn disputed(s: &mut State, k: u8, a: u8, b: u8, arb: u8) {
    s.escrows.insert(
        [k; 32],
        EscrowRec {
            buyer: idn(a),
            seller: idn(b),
            opened: Some(0),
            dispute: Some((1, [k; 32], 0)),
            arbiter: Some((idn(arb), 0)),
            ..Default::default()
        },
    );
}
fn ruled(k: u8, outcome: u64) -> EscBody {
    EscBody::ArbRuled {
        setup_hash: [k; 32],
        outcome,
    }
}

#[test]
fn lost_ruling_costs_the_say() {
    let mut r = run(Some(cfg()));
    disputed(&mut r.s, 20, 34, 37, 11); // 34 buys from 37; arbiter 11 rules
    disputed(&mut r.s, 21, 35, 38, 12);
    r.block();
    r.msg(
        12,
        &ruled(20, 2),
        E_ARB_NOT_ARBITER,
        "only the assigned arbiter",
    );
    r.msg(37, &ruled(20, 1), E_ARB_NOT_ARBITER, "not a party either");
    r.msg(11, &ruled(20, 4), E_ESC_FORM, "outcome 1..3");
    r.msg(11, &ruled(22, 2), E_ESC_UNKNOWN, "no such escrow");
    r.msg(11, &ruled(20, 2), 0, "refund: the seller 37 lost");
    r.msg(11, &ruled(20, 1), E_ESC_DUP, "one ruling per case");
    let h = r.s.height;
    assert_eq!(r.s.escrows[&[20; 32]].ruled, Some((2, h)));
    assert_eq!(loser(&r.s.escrows[&[20; 32]]), Some(idn(37)));
    // the payout is attested; a ruling after it is refused
    r.s.escrows.get_mut(&[20; 32]).unwrap().done = Some(([20; 32], h));
    r.s.escrows.get_mut(&[21; 32]).unwrap().done = Some(([21; 32], h));
    r.msg(12, &ruled(21, 1), E_ESC_DONE, "after EscrowDone");
    // the winner gains the deal, the loser does not; the loser has no say for a year
    assert_eq!(deal_rep(&r.s, &idn(34), h), 3, "35, 36 and now 37");
    assert_eq!(
        deal_rep(&r.s, &idn(37), h),
        2,
        "38 and 33: the lost deal does not count"
    );
    let w = |r: &Run, i: u8| vote_weight(&r.s, &idn(i), h, None);
    assert_eq!(w(&r, 37), 20, "two points, the lost deal earns nothing");
    assert!(lost_recently(&r.s, &idn(37), h));
    assert!(!lost_recently(&r.s, &idn(34), h));
    assert!(!lost_recently(
        &r.s,
        &idn(37),
        h + zbond_gov_core::rep::HALF_LIFE
    ));
    r.msg(37, &stand(37), E_ARB_REP, "a recent loser cannot stand");
    r.msg(37, &recall(12), E_ARB_REP, "nor call a removal vote");
    r.msg(31, &stand(31), 0, "31 stands");
    r.end();
    r.block();
    r.msg(37, &r.ballot(37, 31, Choice::Yes), E_ARB_REP, "nor vote");
    r.msg(34, &r.ballot(34, 31, Choice::Yes), 0, "the winner votes");
}

#[test]
fn lost_ruling_excludes_from_zero_knowledge_ballots() {
    let mut r = run(Some(zcfg()));
    disputed(&mut r.s, 20, 34, 37, 11);
    r.block();
    r.msg(11, &ruled(20, 1), 0, "release: the buyer 34 lost");
    let h = r.s.height;
    r.s.escrows.get_mut(&[20; 32]).unwrap().done = Some(([20; 32], h));
    for i in 31..=39u8 {
        r.msg(i, &zk_key_body(&sec(i)), 0, "RepKey");
        let todo = zk_unbound(&r.g, &r.s, &idn(i));
        if i == 34 {
            assert!(!todo.contains(&[20; 32]), "the lost deal makes no leaf");
        }
        if i == 37 {
            assert!(todo.contains(&[20; 32]), "the winner's deal does");
        }
        for e in todo {
            let b = zk_bind_body(&r.g, &r.s, &idn(i), &sec(i), &e).unwrap();
            r.msg(i, &b, 0, "RepBind");
        }
    }
    r.msg(31, &stand(31), 0, "31 stands");
    r.end();
    r.block();
    let vote = |r: &Run, i: u8| zk_vote_body(&r.g, &r.s, &idn(i), &sec(i), &idn(31), Choice::Yes);
    assert_eq!(
        vote(&r, 34).err(),
        Some(E_ARB_ELECT),
        "the loser is on the exclusion list"
    );
    let ok = vote(&r, 35).unwrap();
    r.msg(30, &ok, 0, "others vote as before");
    // a forged proof without the exclusion cannot pass: the verifier rebuilds the list from the state
    assert_eq!(
        zk_exclusions(&r.s, &idn(31), r.poll(31).h).len(),
        4,
        "31, its partners 32 and 33, and 34"
    );
}

/// А-92 (§15.19): cold start — while nobody can vote, a stand admits its author at once; once someone can vote, the
/// normal election is back; with no arbiter left it opens again.
#[test]
fn cold_start_admits_at_once_while_nobody_can_vote() {
    let c = ElectCfg {
        cold: true,
        ..cfg()
    };
    // no deals at all: nobody can vote
    let g = genesis(Some(c.clone()));
    let mut r = Run {
        s: State::genesis(&g),
        g,
    };
    r.block();
    r.msg(30, &stand(30), 0, "cold: 30 (no deals) stands");
    r.msg(30, &stand2(30), E_ARB_ELECT, "already admitted");
    r.end();
    let a = &r.s.arbs[&idn(30)];
    assert_eq!(a.cold, Some(1));
    assert!(a.poll.is_none());
    r.block();
    r.end();
    assert!(arbiter_of(&r.g, &r.s, &idn(30)).is_some());
    assert!(drawn(&r, 30), "it serves from the next block");
    assert!(on_probation(&r.g, &r.s, &idn(30)), "covers 100 % for good");

    // with people who can vote the cold rule is off: a stand needs deals and a vote
    let mut r = run(Some(c.clone()));
    assert!(!cold_open(&r.g, &r.s, &c, 1));
    r.block();
    r.msg(
        30,
        &stand(30),
        E_ARB_REP,
        "voters exist: no deals, no stand",
    );
    r.msg(31, &stand(31), 0, "31 stands for a vote");
    r.end();
    assert!(r.s.arbs[&idn(31)].elected.is_none() && r.s.arbs[&idn(31)].cold.is_none());

    // the flag off: nothing changes (no deals, still no stand)
    let g = genesis(Some(cfg()));
    let mut r = Run {
        s: State::genesis(&g),
        g,
    };
    r.block();
    r.msg(30, &stand(30), E_ARB_REP, "cold off: needs deals");
    r.end();

    // every arbiter banned or recalled: open again even with voters
    let mut r = run(Some(c.clone()));
    for a in A {
        r.s.arbs.entry(idn(a)).or_default().recalled = Some(0);
    }
    assert!(cold_open(&r.g, &r.s, &c, 1));
    r.block();
    r.msg(30, &stand(30), 0, "no arbiter left: cold again");
    r.end();

    // the flag round-trips in the genesis config
    let v = zbond_gov_core::cbor::encode(&c.to_value());
    assert_eq!(
        ElectCfg::from_value(&zbond_gov_core::cbor::decode(&v).unwrap()).unwrap(),
        c
    );
}

/// А-93 (D-104): with the cold rule and a stake config, a case nobody's stake covers still gets the arbiter with the
/// largest live stake; without the cold rule it waits as before.
#[test]
fn uncovered_case_goes_to_the_largest_stake() {
    let sc = StakeCfg {
        s_min: 1_000,
        rho: 2_000,
        fee_max: 500,
        committee: V
            .iter()
            .map(|i| {
                let mut k = [*i; 33];
                k[0] = 2;
                k
            })
            .collect(),
        min_lock: 10,
    };
    let sh = [0xAB; 32];
    let world = |cold: bool| {
        let g = genesis_with(Some(ElectCfg { cold, ..cfg() }), Some(sc.clone()));
        let mut s = State::genesis(&g);
        s.height = 100;
        s.escrows.insert(
            sh,
            EscrowRec {
                buyer: idn(32),
                seller: idn(33),
                opened: Some(90),
                terms: Some((100_000_000, 200)),
                ..Default::default()
            },
        );
        (g, s)
    };
    let (g, mut s) = world(true);
    // nobody has a stake: some registry arbiter is drawn all the same
    let a = lottery(&g, &s, &[7; 32], &sh).expect("cold: a case never waits for a stake");
    assert!(A.iter().any(|i| idn(*i) == a));
    // 12 holds a live stake far below the deal: it is the largest, so it is drawn whatever the seed
    let r = s.arbs.entry(idn(12)).or_default();
    r.reg = Some(("u1x".into(), 100, 1));
    r.stake = Some(StakeRec {
        value: 2_000,
        refund_after: 1_000_000,
        active: Some(1),
        ..Default::default()
    });
    assert!(
        !can_take(&g, &s, &idn(12), &sh),
        "2 000 zat do not cover 1 ZEC"
    );
    for k in 0..16u8 {
        assert_eq!(lottery(&g, &s, &[k; 32], &sh), Some(idn(12)));
    }
    assert_eq!(free_stake(&g, &s, &idn(12)), (2_000, 2_000));
    // a fee above the deal's cap keeps it out
    s.arbs.get_mut(&idn(12)).unwrap().reg = Some(("u1x".into(), 300, 1));
    assert_ne!(lottery(&g, &s, &[1; 32], &sh), Some(idn(12)));
    // cold rule off: no stake, no arbiter (as before)
    let (g, s) = world(false);
    assert_eq!(lottery(&g, &s, &[7; 32], &sh), None);
}

// ---------------------------------------------------------------- А-110: appeal, court payout, stake cover (§15.20, §15.21)

fn stake_cfg() -> StakeCfg {
    StakeCfg {
        s_min: 1_000,
        rho: 2_000,
        fee_max: 500,
        committee: V
            .iter()
            .map(|i| {
                let mut k = [*i; 33];
                k[0] = 2;
                k
            })
            .collect(),
        min_lock: 10,
    }
}

fn appeal(k: u8) -> EscBody {
    let mut pk = [7u8; 33];
    pk[0] = 3;
    EscBody::ArbAppeal {
        setup_hash: [k; 32],
        payout_pk: pk,
        evidence: [0xEE; 32],
    }
}

#[test]
fn upheld_appeal_slashes_removes_and_owes_the_victim() {
    let mut r = run(Some(cfg()));
    r.g = genesis_with(Some(cfg()), Some(stake_cfg()));
    for a in [11u8, 12] {
        r.s.arbs.entry(idn(a)).or_default().stake = Some(StakeRec {
            value: 2_000_000,
            refund_after: 1_000_000,
            active: Some(0),
            ..Default::default()
        });
    }
    // 34 buys 1 ZEC from 37; arbiter 11 releases to the seller (the collusion the appeal is for).
    // 30 buys from 33; arbiter 12 refunds; the appeal of 33 will fail.
    disputed(&mut r.s, 20, 34, 37, 11);
    disputed(&mut r.s, 22, 30, 33, 12);
    for k in [20u8, 22] {
        r.s.escrows.get_mut(&[k; 32]).unwrap().terms = Some((1_000_000, 200));
    }
    r.block();
    r.msg(
        34,
        &appeal(20),
        E_ESC_STATE,
        "no ruling and no payout yet: nothing to appeal",
    );
    r.msg(11, &ruled(20, 1), 0, "release: the buyer 34 lost");
    r.msg(12, &ruled(22, 2), 0, "refund: the seller 33 lost");
    r.msg(
        37,
        &appeal(20),
        E_ESC_NOT_PARTY,
        "the winner does not appeal",
    );
    r.msg(30, &appeal(20), E_ESC_NOT_PARTY, "nor an outsider");
    let mut bad = appeal(20);
    if let EscBody::ArbAppeal { payout_pk, .. } = &mut bad {
        payout_pk[0] = 4;
    }
    r.msg(34, &bad, E_ESC_FORM, "a compressed secp256k1 key");
    r.msg(34, &appeal(20), 0, "34 appeals");
    let mut again = appeal(20);
    if let EscBody::ArbAppeal { evidence, .. } = &mut again {
        evidence[0] = 1;
    }
    r.msg(34, &again, E_ESC_DUP, "one appeal per case");
    r.msg(33, &appeal(22), 0, "33 appeals too");
    assert_eq!(r.poll(11).kind, POLL_APPEAL);
    assert_eq!(r.poll(11).case, Some([20; 32]));
    let pay = |seat: u64| EscBody::CourtPaySig {
        setup_hash: [20; 32],
        seat,
        sig: vec![0x30; 71],
    };
    r.msg(1, &pay(0), E_ESC_STATE, "nothing owed before the tally");
    r.msg(
        34,
        &r.ballot(34, 11, Choice::Yes),
        E_ARB_REP,
        "the appellant lost: no say",
    );
    for v in [35, 36] {
        let b = r.ballot(v, 11, Choice::Yes);
        r.msg(v, &b, 0, "overturn");
    }
    let b = r.ballot(38, 12, Choice::No);
    r.msg(38, &b, 0, "uphold the ruling of 12");
    r.end();
    r.until(1 + WINDOW - 1);
    r.block();
    for t in [11u8, 12] {
        let m = r.tally(t);
        r.msg(1, &m, 0, "tally");
    }
    r.end();
    r.block();
    // upheld: removed, slashed in full, the court owes the deal amount, the colluding winner lost the deal
    assert!(recalled(&r.g, &r.s, &idn(11)));
    assert!(r.s.arbs[&idn(11)].stake.as_ref().unwrap().slashed.is_some());
    let ap = r.s.escrows[&[20; 32]].appeal.clone().unwrap();
    assert!(ap.upheld());
    assert_eq!(ap.owed, 1_000_000);
    assert_eq!(loser(&r.s.escrows[&[20; 32]]), Some(idn(37)));
    let h = r.s.height;
    assert!(
        !lost_recently(&r.s, &idn(34), h),
        "the victim keeps its say"
    );
    assert!(lost_recently(&r.s, &idn(37), h), "the colluder loses it");
    // not upheld: nothing changes for 12
    assert!(!recalled(&r.g, &r.s, &idn(12)));
    assert!(r.s.arbs[&idn(12)].stake.as_ref().unwrap().slashed.is_none());
    let ap = r.s.escrows[&[22; 32]].appeal.clone().unwrap();
    assert_eq!((ap.upheld(), ap.owed), (false, 0));
    assert_eq!(loser(&r.s.escrows[&[22; 32]]), Some(idn(33)));
    // the court payout is signed by validator seats only, once each
    r.msg(34, &pay(0), E_ESC_SEAT, "not a validator");
    r.msg(1, &pay(1), E_ESC_SEAT, "not this validator's seat");
    r.msg(1, &pay(0), 0, "seat 0 signs");
    let mut other = pay(0);
    if let EscBody::CourtPaySig { sig, .. } = &mut other {
        sig[1] = 1;
    }
    r.msg(1, &other, E_ESC_DUP, "once per seat");
    r.msg(2, &pay(1), 0, "seat 1 signs");
    let pay22 = EscBody::CourtPaySig {
        setup_hash: [22; 32],
        seat: 2,
        sig: vec![0x30; 71],
    };
    r.msg(3, &pay22, E_ESC_STATE, "a failed appeal owes nothing");
    r.end();
    assert_eq!(
        r.s.escrows[&[20; 32]].appeal.as_ref().unwrap().sigs.len(),
        2
    );
}

#[test]
fn appeal_window_closes() {
    let mut r = run(Some(cfg()));
    r.g = genesis_with(Some(cfg()), Some(stake_cfg()));
    disputed(&mut r.s, 20, 34, 37, 11);
    r.block();
    r.msg(11, &ruled(20, 1), 0, "release");
    r.end();
    r.until(1 + WINDOW * APPEAL_WINDOW_MULT - 1);
    r.block();
    r.msg(34, &appeal(20), E_WINDOW, "too late");
    r.end();
}

#[test]
fn cover_consent_of_both_parties() {
    let mut r = run(Some(cfg()));
    r.g = genesis_with(Some(cfg()), Some(stake_cfg()));
    r.s.escrows.insert(
        [20; 32],
        EscrowRec {
            buyer: idn(34),
            seller: idn(37),
            opened: Some(0),
            terms: Some((1_000_000, 200)),
            ..Default::default()
        },
    );
    let cc = |c: u64| EscBody::CoverConsent {
        setup_hash: [20; 32],
        cover: c,
    };
    r.block();
    assert_eq!(
        r.s.escrows[&[20; 32]].cover_need(),
        10_000,
        "100 % by default"
    );
    r.msg(
        30,
        &cc(5_000),
        E_ESC_NOT_PARTY,
        "only the buyer or the seller",
    );
    r.msg(34, &cc(4_999), E_ESC_FORM, "50 % at least");
    r.msg(34, &cc(5_000), 0, "the buyer accepts 50 %");
    r.msg(34, &cc(6_000), E_ESC_DUP, "once");
    assert_eq!(
        r.s.escrows[&[20; 32]].cover_need(),
        10_000,
        "one party is not enough"
    );
    r.msg(37, &cc(8_000), 0, "the seller accepts 80 %");
    assert_eq!(
        r.s.escrows[&[20; 32]].cover_need(),
        8_000,
        "the stricter one"
    );
    r.s.escrows.get_mut(&[20; 32]).unwrap().arbiter = Some((idn(11), 1));
    r.s.escrows.get_mut(&[20; 32]).unwrap().cover = [None, None];
    r.msg(
        34,
        &cc(5_001),
        E_ESC_STATE,
        "not once an arbiter is assigned",
    );
    r.end();
}

/// The dispute tree end to end in the state machine (А-86, А-110): every branch after a buyer's dispute.
///
/// * 2.1 → 2.1.1.1: the arbiter refunds, the seller appeals, the collegium overturns: the arbiter is removed and
///   slashed in full, the court owes the seller the deal amount, the buyer (who lied) loses the deal's reputation.
/// * 2.1 → 2.1.1.2: the arbiter refunds, the seller appeals, the collegium upholds: the seller keeps the penalty
///   (loses the deal's reputation and its say for a year), the arbiter is untouched.
/// * 2.2 → 2.2.1.1: the arbiter releases, the buyer appeals, the collegium upholds: final.
/// * 2.2 → 2.2.1.2 is `upheld_appeal_slashes_removes_and_owes_the_victim`.
/// * The collegium's decision is final: no second appeal, whatever its result. The arbiter itself cannot appeal.
#[test]
fn appeal_tree_every_branch() {
    let mut r = run(Some(cfg()));
    r.g = genesis_with(Some(cfg()), Some(stake_cfg()));
    for a in [11u8, 12, 13] {
        r.s.arbs.entry(idn(a)).or_default().stake = Some(StakeRec {
            value: 2_000_000,
            refund_after: 1_000_000,
            active: Some(0),
            ..Default::default()
        });
    }
    disputed(&mut r.s, 40, 31, 32, 11); // 2.1.1.1: 31 buys from 32
    disputed(&mut r.s, 41, 34, 37, 12); // 2.1.1.2: 34 buys from 37
    disputed(&mut r.s, 42, 36, 33, 13); // 2.2.1.1: 36 buys from 33
    for k in [40u8, 41, 42] {
        r.s.escrows.get_mut(&[k; 32]).unwrap().terms = Some((1_000_000, 200));
    }
    r.block();
    r.msg(11, &ruled(40, 2), 0, "2.1: refund, the seller 32 lost");
    r.msg(12, &ruled(41, 2), 0, "2.1: refund, the seller 37 lost");
    r.msg(13, &ruled(42, 1), 0, "2.2: release, the buyer 36 lost");
    assert_eq!(loser(&r.s.escrows[&[40; 32]]), Some(idn(32)));
    assert_eq!(loser(&r.s.escrows[&[42; 32]]), Some(idn(36)));
    r.msg(
        11,
        &appeal(40),
        E_ESC_NOT_PARTY,
        "the arbiter does not appeal its own case",
    );
    r.msg(
        31,
        &appeal(40),
        E_ESC_NOT_PARTY,
        "the buyer won 40: no appeal",
    );
    r.msg(32, &appeal(40), 0, "2.1.1: the seller 32 appeals");
    r.msg(37, &appeal(41), 0, "2.1.1: the seller 37 appeals");
    r.msg(36, &appeal(42), 0, "2.2.1: the buyer 36 appeals");
    for (t, c) in [(11u8, Choice::Yes), (12, Choice::No), (13, Choice::No)] {
        for v in [35u8, 38, if t == 12 { 33 } else { 34 }] {
            let b = r.ballot(v, t, c);
            r.msg(v, &b, 0, "the collegium votes");
        }
    }
    r.end();
    r.until(1 + WINDOW - 1);
    r.block();
    for t in [11u8, 12, 13] {
        let m = r.tally(t);
        r.msg(1, &m, 0, "tally");
    }
    r.end();
    r.block();
    let h = r.s.height;

    // 2.1.1.1: overturned for the seller
    let ap = r.s.escrows[&[40; 32]].appeal.clone().unwrap();
    assert!(ap.upheld(), "the collegium sided with the seller");
    assert_eq!(
        ap.owed, 1_000_000,
        "the court owes the seller the deal amount"
    );
    assert!(recalled(&r.g, &r.s, &idn(11)), "the arbiter is removed");
    assert!(
        r.s.arbs[&idn(11)].stake.as_ref().unwrap().slashed.is_some(),
        "and slashed in full"
    );
    assert_eq!(
        loser(&r.s.escrows[&[40; 32]]),
        Some(idn(31)),
        "the buyer who lied loses the deal"
    );
    assert!(lost_recently(&r.s, &idn(31), h) && !lost_recently(&r.s, &idn(32), h));

    // 2.1.1.2: the refund stands; the seller keeps the reputation penalty
    let ap = r.s.escrows[&[41; 32]].appeal.clone().unwrap();
    assert_eq!((ap.upheld(), ap.owed), (false, 0));
    assert!(!recalled(&r.g, &r.s, &idn(12)));
    assert!(r.s.arbs[&idn(12)].stake.as_ref().unwrap().slashed.is_none());
    assert_eq!(loser(&r.s.escrows[&[41; 32]]), Some(idn(37)));
    assert!(
        lost_recently(&r.s, &idn(37), h),
        "the seller loses its say for a year"
    );

    // 2.2.1.1: the release stands
    let ap = r.s.escrows[&[42; 32]].appeal.clone().unwrap();
    assert_eq!((ap.upheld(), ap.owed), (false, 0));
    assert!(!recalled(&r.g, &r.s, &idn(13)));
    assert_eq!(loser(&r.s.escrows[&[42; 32]]), Some(idn(36)));

    // the collegium is final: no second round, for the loser of either outcome
    // (new evidence each time, so it is a new message and not a replay)
    let again = |k: u8| {
        let mut a = appeal(k);
        if let EscBody::ArbAppeal { evidence, .. } = &mut a {
            evidence[0] = 1;
        }
        a
    };
    r.block();
    r.msg(37, &again(41), E_ESC_DUP, "2.1.1.2 is final");
    r.msg(36, &again(42), E_ESC_DUP, "2.2.1.1 is final");
    r.msg(
        31,
        &again(40),
        E_ESC_DUP,
        "2.1.1.1 is final for the buyer too",
    );
    r.end();
}

/// The seller's guarantee (collateral): the arbiter can compensate the buyer from it (outcome 3), and that ruling
/// counts against the seller like a refund.
#[test]
fn compensation_from_the_guarantee_is_a_seller_loss() {
    let mut r = run(Some(cfg()));
    disputed(&mut r.s, 43, 34, 37, 11);
    r.block();
    r.msg(
        11,
        &ruled(43, 3),
        0,
        "compensate the buyer from the seller's guarantee",
    );
    r.end();
    assert_eq!(loser(&r.s.escrows[&[43; 32]]), Some(idn(37)));
}
