//! STF scenarios: happy paths for methods 1 and 3, every reachable error code of §5–§7,
//! header checks, quorum failure, spam bond burn, TallyFailed refund, quarter cap.

mod common;

use common::*;
use zbond_gov_core::ballot::{self, Choice};
use zbond_gov_core::cbor::{encode, Value};
use zbond_gov_core::group::encode_point;
use zbond_gov_core::memo;
use zbond_gov_core::state::{Ballot, Params};
use zbond_gov_core::stf::{self, FeeRef};
use zbond_gov_core::*;

const AMOUNT: u64 = 50_000;

/// Treasury funded, nicks alice/bob/carol/eve at h = 2, proposal by alice at h = 3
/// (vote 4..8, reveal 8..11, tally at 11, not_before 13).
fn setup(method: u64) -> (Net, [u8; 32]) {
    setup_with(test_params(), method)
}

fn setup_with(p: Params, method: u64) -> (Net, [u8; 32]) {
    let mut net = Net::new(p);
    net.fund_treasury(10_000_000);
    net.nicks(&["alice", "bob", "carol", "eve"]);
    let pid = net.propose("alice", AMOUNT, method).expect("proposal");
    (net, pid)
}

// ---------------------------------------------------------------------------------------------
// happy paths

#[test]
fn method1_happy_path_to_spend_executed() {
    let (mut net, pid) = setup(1);
    let pr = net.st.props[&pid].clone();
    assert_eq!(
        (
            pr.vote_start,
            pr.end,
            pr.reveal_end,
            pr.snapshot,
            pr.eligible
        ),
        (4, 8, 11, 2, 4)
    );
    assert_eq!(net.balance("alice"), 0);
    let msgs = vec![
        net.vote1("alice", &pid, 1),
        net.vote1("bob", &pid, 1),
        net.vote1("carol", &pid, 0),
    ];
    for r in net.block(msgs) {
        r.unwrap();
    }
    assert_eq!(net.st.props[&pid].commits, 3);
    net.until(8);
    let msgs = vec![
        net.reveal1("alice", &pid, 1),
        net.reveal1("bob", &pid, 1),
        net.reveal1("carol", &pid, 0),
    ];
    for r in net.block(msgs) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]); // h = 11: tally
    let pr = &net.st.props[&pid];
    assert_eq!((pr.result, pr.yes, pr.no, pr.abstain), (1, 2, 1, 0));
    assert_eq!(net.balance("alice"), 100_000, "bond refunded");
    assert!(net.st.ballots.is_empty());
    assert_eq!(net.st.pending[&pid].not_before, 13);
    let v0 = net.validators[0].id;
    let v1 = net.validators[1].id;
    let m = vec![net.confirm(0, &v0, &pid), net.confirm(1, &v1, &pid)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.block(vec![]); // h = 13: decision
    assert_eq!(net.st.pending[&pid].status, 1);
    assert_eq!(net.st.treasury.reserved, AMOUNT);
    assert_eq!(net.st.treasury.spent_q, AMOUNT);
    // change output seen by the treasury scan
    let ch = net.zc_out(9_000_000, Some(memo::change(&net.cid, &pid)));
    let m = net.spend_executed(&v0, &pid, ch.0, ch.1);
    net.one(m).unwrap();
    let ps = &net.st.pending[&pid];
    assert_eq!(ps.status, 2);
    assert_eq!(ps.exec_ref, Some(stf::zk(&ch.0, 0)));
    assert_eq!(net.st.treasury.reserved, 0);
}

#[test]
fn method3_happy_path_with_revote_to_spend_executed() {
    let (mut net, pid) = setup(3);
    let msgs = vec![
        net.vote3("alice", &pid, Choice::Yes, true),
        net.vote3("bob", &pid, Choice::No, true),
        net.vote3("carol", &pid, Choice::Yes, true),
        net.vote3("eve", &pid, Choice::Abstain, true),
    ];
    for r in net.block(msgs) {
        r.unwrap();
    }
    // bob changes his mind: free replacement
    let bal_before = net.balance("bob");
    let m = net.vote3("bob", &pid, Choice::Yes, false);
    net.one(m).unwrap();
    assert_eq!(net.balance("bob"), bal_before);
    assert!(matches!(
        net.st.ballots[&ballot_key(&pid, "bob")],
        Ballot::Enc { n: 1, .. }
    ));
    assert_eq!(net.st.props[&pid].commits, 4);
    net.until(8);
    let m = vec![net.tally_share(3, &pid), net.tally_share(1, &pid)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]);
    let pr = &net.st.props[&pid];
    assert_eq!((pr.result, pr.yes, pr.no, pr.abstain), (1, 3, 0, 1));
    assert_eq!(net.balance("alice"), 100_000);
    assert!(net.st.ballots.is_empty());
    let (v0, v2) = (net.validators[0].id, net.validators[2].id);
    let m = vec![net.confirm(2, &v2, &pid), net.confirm(0, &v0, &pid)];
    for r in net.block(m) {
        r.unwrap();
    }
    assert_eq!(net.st.pending[&pid].confirms, vec![0, 2]);
    net.block(vec![]);
    assert_eq!(net.st.pending[&pid].status, 1);
    let ch = net.zc_out(1, Some(memo::change(&net.cid, &pid)));
    let m = net.spend_executed(&v2, &pid, ch.0, ch.1);
    net.one(m).unwrap();
    assert_eq!(net.st.pending[&pid].status, 2);
}

fn ballot_key(pid: &[u8; 32], name: &str) -> [u8; 64] {
    let mut k = [0u8; 64];
    k[..32].copy_from_slice(pid);
    k[32..].copy_from_slice(&name_key(name));
    k
}

// ---------------------------------------------------------------------------------------------
// outcomes

#[test]
fn quorum_failure_burns_bond() {
    let (mut net, pid) = setup(1);
    let m = net.vote1("alice", &pid, 1);
    net.one(m).unwrap();
    net.until(11);
    net.block(vec![]);
    let pr = &net.st.props[&pid];
    assert_eq!(pr.result, 3);
    assert_eq!(net.balance("alice"), 0, "bond burned");
    assert!(net.st.ballots.is_empty());
    assert!(net.st.pending.is_empty());
}

#[test]
fn spam_burns_bond() {
    let (mut net, pid) = setup(1);
    let m = vec![
        net.vote1("alice", &pid, 0),
        net.vote1("bob", &pid, 0),
        net.vote1("carol", &pid, 2),
    ];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(8);
    let m = vec![net.reveal1("alice", &pid, 0), net.reveal1("bob", &pid, 0)]; // carol does not reveal
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]);
    let pr = &net.st.props[&pid];
    assert_eq!((pr.result, pr.yes, pr.no, pr.abstain), (2, 0, 2, 1));
    assert_eq!(net.balance("alice"), 0, "spam: bond burned");
}

#[test]
fn rejected_but_not_spam_refunds_bond() {
    let (mut net, pid) = setup(1);
    let m = vec![net.vote1("alice", &pid, 1), net.vote1("bob", &pid, 0)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(8);
    let m = vec![net.reveal1("alice", &pid, 1), net.reveal1("bob", &pid, 0)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]);
    assert_eq!(net.st.props[&pid].result, 2);
    assert_eq!(net.balance("alice"), 100_000);
}

#[test]
fn tally_failed_refunds_bond() {
    let (mut net, pid) = setup(3);
    let m = vec![
        net.vote3("alice", &pid, Choice::Yes, true),
        net.vote3("bob", &pid, Choice::Yes, true),
    ];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(8);
    let m = net.tally_share(2, &pid); // only 1 of t = 2
    net.one(m).unwrap();
    net.until(11);
    net.block(vec![]);
    let pr = &net.st.props[&pid];
    assert_eq!(pr.result, 4);
    assert_eq!((pr.yes, pr.no, pr.abstain), (0, 0, 0));
    assert_eq!(net.balance("alice"), 100_000, "result 4 refunds the bond");
    assert!(net.st.pending.is_empty());
}

#[test]
fn few_confirms_not_approved() {
    let (mut net, pid) = setup(1);
    let m = vec![net.vote1("alice", &pid, 1), net.vote1("bob", &pid, 1)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(8);
    let m = vec![net.reveal1("alice", &pid, 1), net.reveal1("bob", &pid, 1)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]);
    let v0 = net.validators[0].id;
    let m = net.confirm(0, &v0, &pid);
    net.one(m).unwrap();
    net.block(vec![]);
    assert_eq!(net.st.pending[&pid].status, 3);
    assert_eq!(net.st.treasury.reserved, 0);
}

fn pass_and_confirm(net: &mut Net, pid: &[u8; 32], voters: &[&str]) {
    let m: Vec<_> = voters.iter().map(|v| net.vote1(v, pid, 1)).collect();
    for r in net.block(m) {
        r.unwrap();
    }
    let st = net.st.props[pid].clone();
    net.until(st.end);
    let m: Vec<_> = voters.iter().map(|v| net.reveal1(v, pid, 1)).collect();
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(st.reveal_end);
    net.block(vec![]);
    assert_eq!(net.st.props[pid].result, 1);
    let (v0, v1) = (net.validators[0].id, net.validators[1].id);
    let m = vec![net.confirm(0, &v0, pid), net.confirm(1, &v1, pid)];
    for r in net.block(m) {
        r.unwrap();
    }
}

#[test]
fn quarter_cap() {
    // base ≈ 10.2M; cap 10 %: 600k + 600k > 10 % of (base + spent_q)
    let mut net = Net::new(test_params());
    net.fund_treasury(10_000_000);
    net.nicks(&["alice", "bob", "carol"]);
    let p1 = net.propose("alice", 600_000, 1).unwrap(); // h=3
    let p2 = net.propose("bob", 600_000, 1).unwrap(); // h=4
    let m: Vec<_> = ["alice", "bob", "carol"]
        .iter()
        .flat_map(|v| [net.vote1(v, &p1, 1)])
        .collect();
    for r in net.block(m) {
        r.unwrap();
    } // h=5
    let m: Vec<_> = ["alice", "bob", "carol"]
        .iter()
        .map(|v| net.vote1(v, &p2, 1))
        .collect();
    for r in net.block(m) {
        r.unwrap();
    } // h=6
    net.until(9);
    let m: Vec<_> = ["alice", "bob", "carol"]
        .iter()
        .flat_map(|v| [net.reveal1(v, &p1, 1), net.reveal1(v, &p2, 1)])
        .collect();
    for r in net.block(m) {
        r.unwrap();
    } // h=9
    net.until(11);
    net.block(vec![]); // h=11: p1 tallied
    let (v0, v1) = (net.validators[0].id, net.validators[1].id);
    let m = vec![net.confirm(0, &v0, &p1), net.confirm(1, &v1, &p1)];
    for r in net.block(m) {
        r.unwrap();
    } // h=12: p2 tallied
    let m = vec![net.confirm(0, &v0, &p2), net.confirm(1, &v1, &p2)];
    for r in net.block(m) {
        r.unwrap();
    } // h=13: p1 decided
    assert_eq!(net.st.pending[&p1].status, 1, "first within cap");
    net.block(vec![]); // h=14: p2 decided
    assert_eq!(net.st.pending[&p2].status, 3, "second exceeds quarter cap");
    assert_eq!(net.st.treasury.spent_q, 600_000);
    assert_eq!(net.st.treasury.quarter, 0);
}

#[test]
fn amount_above_base_not_approved() {
    let mut net = Net::new(test_params());
    net.fund_treasury(100_000);
    net.nicks(&["alice", "bob", "carol"]);
    let pid = net.propose("alice", 10_000_000, 1).unwrap();
    pass_and_confirm(&mut net, &pid, &["alice", "bob"]);
    net.block(vec![]);
    assert_eq!(net.st.pending[&pid].status, 3);
}

// ---------------------------------------------------------------------------------------------
// envelope / common errors

#[test]
fn envelope_errors_and_replay() {
    let mut net = Net::new(test_params());
    let alice = user("alice");
    let m = net.name_commit(&alice, "alice", [1; 32]);
    net.one(m.clone()).unwrap();
    assert_eq!(net.one(m.clone()), Err(E_REPLAY));
    assert_eq!(net.one(m[..m.len() - 1].to_vec()), Err(E_DECODE));
    // unknown type
    let u = net.env(0x0031, &alice.id, Value::umap(vec![]));
    assert_eq!(net.one(u), Err(E_UNKNOWN_TYPE));
    // body: extra key / missing key / wrong length
    let b = net.env(
        stf::T_NAME_COMMIT,
        &alice.id,
        Value::umap(vec![(0, Value::bytes(&[2; 32])), (1, Value::Null)]),
    );
    assert_eq!(net.one(b), Err(E_DECODE));
    let b = net.env(stf::T_NAME_COMMIT, &alice.id, Value::umap(vec![]));
    assert_eq!(net.one(b), Err(E_DECODE));
    let b = net.env(
        stf::T_NAME_COMMIT,
        &alice.id,
        Value::umap(vec![(0, Value::bytes(&[2; 31]))]),
    );
    assert_eq!(net.one(b), Err(E_DECODE));
    // envelope shape: sig not [bstr, bstr]
    let bad = encode(&Value::Array(vec![
        Value::Uint(stf::T_NAME_COMMIT),
        Value::bytes(&alice.id),
        Value::umap(vec![(0, Value::bytes(&[3; 32]))]),
        Value::Array(vec![Value::bytes(&[0; 64])]),
    ]));
    assert_eq!(net.one(bad), Err(E_DECODE));
    // non-canonical envelope (non-minimal uint) rejected
    let mut nc = m.clone();
    assert_eq!(nc[0], 0x84);
    nc.splice(1..2, [0x19, 0x01, 0x00]); // type 0x0100 was encoded as 0x19 0x01 0x00 already
    assert!(net.one(nc).is_err());
    // replay check comes before the type check: replayed unknown-type is impossible to construct,
    // but replay before common preconditions: banned dave's accepted message cannot exist; fine.
    // not registered / banned
    let stranger = user("stranger");
    let s = net.name_commit(&stranger, "stranger", [1; 32]);
    assert_eq!(net.one(s), Err(E_NOT_REGISTERED));
    let dave = user("dave");
    let d = net.name_commit(&dave, "dave", [1; 32]);
    assert_eq!(net.one(d), Err(E_BANNED));
}

#[test]
fn id_register() {
    let mut net = Net::new(test_params());
    let z = user("zoe");
    let body = Value::umap(vec![(0, Value::bytes(&z.ed)), (1, Value::bytes(&z.ml))]);
    let bad = net.env(stf::T_ID_REGISTER, &[9; 32], body.clone());
    assert_eq!(net.one(bad), Err(E_ID_MISMATCH));
    let ok = net.env(stf::T_ID_REGISTER, &z.id, body.clone());
    net.one(ok).unwrap();
    assert!(net.st.ids.contains_key(&z.id));
    // same keys, different envelope bytes (sig differs → same MsgId → replay); use a genesis ID instead
    let a = user("alice");
    let again = net.env(
        stf::T_ID_REGISTER,
        &a.id,
        Value::umap(vec![(0, Value::bytes(&a.ed)), (1, Value::bytes(&a.ml))]),
    );
    assert_eq!(net.one(again), Err(E_ID_EXISTS));
    // mldsa_pk wrong size → schema
    let short = net.env(
        stf::T_ID_REGISTER,
        &z.id,
        Value::umap(vec![
            (0, Value::bytes(&z.ed)),
            (1, Value::bytes(&z.ml[..100])),
        ]),
    );
    assert_eq!(net.one(short), Err(E_DECODE));
    // banned dave's keys can still be registered? dave is in genesis → E_ID_EXISTS (no ban check)
    let d = user("dave");
    let m = net.env(
        stf::T_ID_REGISTER,
        &d.id,
        Value::umap(vec![(0, Value::bytes(&d.ed)), (1, Value::bytes(&d.ml))]),
    );
    assert_eq!(net.one(m), Err(E_ID_EXISTS));
}

#[test]
fn names() {
    let mut net = Net::with_committee(
        Params {
            name_ttl: 3,
            ..test_params()
        },
        2,
        3,
    );
    let (alice, bob, eve) = (user("alice"), user("bob"), user("eve"));
    let ca = net.name_commit(&alice, "alice", [1; 32]);
    let cid_a = net.msg_id_of(&ca);
    let cb = net.name_commit(&bob, "bob_1", [1; 32]);
    let cid_b = net.msg_id_of(&cb);
    let ce = net.name_commit(&eve, "alice", [1; 32]);
    let cid_e = net.msg_id_of(&ce);
    let cx = net.name_commit(&eve, "Eve", [1; 32]);
    let cid_x = net.msg_id_of(&cx);
    // reveal in the same block as the commit → early
    let early = net.name_reveal(&alice, "alice", [1; 32], cid_a);
    let r = net.block(vec![ca, cb, ce, cx, early]);
    assert_eq!(r[4], Err(E_REVEAL_EARLY));
    // h = 2
    let r = net.block(vec![
        net.name_reveal(&bob, "alice", [1; 32], cid_a),
        net.name_reveal(&alice, "alice", [1; 32], [0; 32]),
        net.name_reveal(&alice, "alice", [2; 32], cid_a),
        net.name_reveal(&eve, "Eve", [1; 32], cid_x),
        net.name_reveal(&alice, "al", [1; 32], cid_a),
        net.name_reveal(&alice, &"a".repeat(25), [1; 32], cid_a),
    ]);
    assert_eq!(
        r,
        vec![
            Err(E_COMMIT_UNKNOWN),
            Err(E_COMMIT_UNKNOWN),
            Err(E_COMMIT_MISMATCH),
            Err(E_NAME_CHARSET),
            Err(E_NAME_CHARSET),
            Err(E_NAME_CHARSET)
        ]
    );
    net.block(vec![]);
    net.one(net.name_reveal(&alice, "alice", [1; 32], cid_a))
        .unwrap(); // h = 4 ≤ 1 + 3
    assert_eq!(
        net.one(net.name_reveal(&eve, "alice", [1; 32], cid_e)),
        Err(E_REVEAL_LATE)
    ); // h = 5
    net.block(vec![]);
    let _ = cid_b;
    // fresh net for TAKEN / LIMIT
    let mut net = Net::new(test_params());
    let c1 = net.name_commit(&alice, "alice", [1; 32]);
    let c2 = net.name_commit(&eve, "alice", [1; 32]);
    let c3 = net.name_commit(&alice, "alice2", [1; 32]);
    let (i1, i2, i3) = (net.msg_id_of(&c1), net.msg_id_of(&c2), net.msg_id_of(&c3));
    net.block(vec![c1, c2, c3]);
    net.one(net.name_reveal(&alice, "alice", [1; 32], i1))
        .unwrap();
    assert_eq!(
        net.one(net.name_reveal(&eve, "alice", [1; 32], i2)),
        Err(E_NAME_TAKEN)
    );
    assert_eq!(
        net.one(net.name_reveal(&alice, "alice2", [1; 32], i3)),
        Err(E_NAME_LIMIT)
    );
    assert_eq!(net.st.names[&name_key("alice")].owner, alice.id);
    assert!(!net.st.ncommits.contains_key(&i1));
}

// ---------------------------------------------------------------------------------------------
// proposal + fees

#[test]
fn proposal_errors() {
    let mut net = Net::new(test_params());
    net.nicks(&["alice"]);
    let alice = user("alice");
    let bob = user("bob");
    let bp = net.g.params.b_p;
    let prop = |net: &mut Net, who: &User, body: Value| {
        let m = net.env(stf::T_PROPOSAL, &who.id, body);
        net.one(m)
    };
    let f = net.fee(&bob.id, 0x30, &[0; 32], bp);
    let b = net.proposal_body(1, b"to", 1, Some(&f));
    assert_eq!(prop(&mut net, &bob, b), Err(E_NO_NICK));

    let base = |net: &Net| net.proposal_body(1, b"to", 1, None);
    let with = |v: Value, k: u64, x: Value| -> Value {
        let mut m: Vec<(Value, Value)> = v.as_map().unwrap().to_vec();
        m.retain(|(kk, _)| kk.as_uint() != Some(k));
        m.push((Value::Uint(k), x));
        Value::Map(m)
    };
    let b0 = base(&net);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 1, Value::text(""))),
        Err(E_RANGE)
    );
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 1, Value::text("a\nb"))),
        Err(E_RANGE)
    );
    assert_eq!(
        prop(
            &mut net,
            &alice,
            with(b0.clone(), 1, Value::text("a\u{85}b"))
        ),
        Err(E_RANGE)
    );
    assert_eq!(
        prop(
            &mut net,
            &alice,
            with(b0.clone(), 1, Value::text(&"x".repeat(141)))
        ),
        Err(E_RANGE)
    );
    assert_eq!(
        prop(
            &mut net,
            &alice,
            with(b0.clone(), 2, Value::text(&"x".repeat(2001)))
        ),
        Err(E_RANGE)
    );
    assert_eq!(
        prop(
            &mut net,
            &alice,
            with(b0.clone(), 6, Value::text(&"x".repeat(513)))
        ),
        Err(E_RANGE)
    );
    // UTF-8 (non-control) is fine for the range rule: next failure is the fee
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 1, Value::text("Казна"))),
        Err(E_FEE_FUNDS)
    );
    // kind
    let k7 = Value::Array(vec![Value::Uint(7), Value::Uint(1), Value::bytes(b"to")]);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 0, k7)),
        Err(E_PROP_KIND)
    );
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 0, Value::Uint(6))),
        Err(E_PROP_KIND)
    );
    let kshape = Value::Array(vec![
        Value::Uint(6),
        Value::bytes(b"1"),
        Value::bytes(b"to"),
    ]);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 0, kshape)),
        Err(E_PROP_KIND)
    );
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 4, Value::Uint(2))),
        Err(E_PROP_METHOD)
    );
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 3, Value::Uint(bp - 1))),
        Err(E_PROP_BOND)
    );
    let k =
        |a: u64, to: &[u8]| Value::Array(vec![Value::Uint(6), Value::Uint(a), Value::bytes(to)]);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 0, k(0, b"to"))),
        Err(E_BUDGET)
    );
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 0, k(1, b""))),
        Err(E_BUDGET)
    );
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 0, k(1, &[1; 257]))),
        Err(E_BUDGET)
    );
    // fee: unknown output
    let fake = FeeRef {
        txid: [9; 32],
        action_idx: 0,
        nonce: [0; 32],
    };
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 5, fake.to_value())),
        Err(E_ZC_TX_UNKNOWN)
    );
    let big = FeeRef {
        txid: [9; 32],
        action_idx: 70_000,
        nonce: [0; 32],
    };
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 5, big.to_value())),
        Err(E_RANGE)
    );
    // fee: memo of someone else / wrong type
    let f = net.fee(&bob.id, 0x30, &[0; 32], bp);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 5, f.to_value())),
        Err(E_ZC_MEMO)
    );
    let f = net.fee(&alice.id, 0x33, &[0; 32], bp);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 5, f.to_value())),
        Err(E_ZC_MEMO)
    );
    // fee: insufficient
    let f = net.fee(&alice.id, 0x30, &[0; 32], bp - 1);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 5, f.to_value())),
        Err(E_FEE_FUNDS)
    );
    // fee schema: FeeRef of wrong shape
    let bad = Value::Array(vec![Value::bytes(&[1; 32]), Value::Uint(0)]);
    assert_eq!(
        prop(&mut net, &alice, with(b0.clone(), 5, bad)),
        Err(E_DECODE)
    );
    // ok with overpayment → balance; then reuse the output → DUP_ZC
    let f = net.fee(&alice.id, 0x30, &[0; 32], bp + 123);
    let body = with(b0.clone(), 5, f.to_value());
    prop(&mut net, &alice, body).unwrap();
    assert_eq!(net.balance("alice"), 123);
    let body2 = with(with(b0.clone(), 5, f.to_value()), 1, Value::text("other"));
    assert_eq!(prop(&mut net, &alice, body2), Err(E_DUP_ZC));
    // pay from balance
    let f = net.fee(&alice.id, 0x30, &[0; 32], bp * 3);
    let body = with(with(b0.clone(), 5, f.to_value()), 1, Value::text("third"));
    prop(&mut net, &alice, body).unwrap();
    assert_eq!(net.balance("alice"), 2 * bp + 123);
    let body = with(b0.clone(), 1, Value::text("from balance"));
    prop(&mut net, &alice, body).unwrap();
    assert_eq!(net.balance("alice"), bp + 123);
    // E_NO_NICK is checked after common preconditions: banned dave → BANNED
    let dave = user("dave");
    assert_eq!(prop(&mut net, &dave, b0.clone()), Err(E_BANNED));
}

// ---------------------------------------------------------------------------------------------
// method 1 votes

#[test]
fn vote_method1_errors() {
    let mut net = Net::with_committee(
        Params {
            r_max: 2,
            ..test_params()
        },
        2,
        3,
    );
    net.fund_treasury(10_000_000);
    net.nicks(&["alice", "bob", "carol", "eve"]);
    let pid = net.propose("alice", AMOUNT, 1).unwrap(); // h=3; vote [4,8), reveal [8,11)
    let (alice, bob) = (user("alice"), user("bob"));
    let fv = net.g.params.f_v;
    // h = 4
    let p3 = net.propose("bob", AMOUNT, 3).unwrap();
    // h = 5
    let f_unknown = net.fee(&alice.id, 0x33, &[1; 32], fv);
    let wrong_ctx = net.fee(&alice.id, 0x33, &[0; 32], fv);
    let low = net.fee(&alice.id, 0x33, &pid, fv - 1);
    let f = net.fee(&alice.id, 0x33, &pid, fv);
    let f2 = net.fee(&alice.id, 0x33, &pid, fv);
    let r = net.block(vec![
        net.vote_commit(&alice, "alice", &[1; 32], 1, [1; 32], Some(&f_unknown)),
        net.vote_commit(&alice, "alice", &p3, 1, [1; 32], None),
        net.vote_commit(&alice, "bob", &pid, 1, [1; 32], None),
        net.vote_commit(&alice, "nobody", &pid, 1, [1; 32], None),
        net.vote_commit(&alice, "alice", &pid, 1, [1; 32], None),
        net.vote_commit(&alice, "alice", &pid, 1, [1; 32], Some(&wrong_ctx)),
        net.vote_commit(&alice, "alice", &pid, 1, [1; 32], Some(&low)),
        net.vote_commit(&alice, "alice", &pid, 1, [1; 32], Some(&f)),
        net.vote_commit(&bob, "bob", &pid, 1, [1; 32], Some(&f)), // reused output
        net.vote_commit(&alice, "alice", &pid, 0, [1; 32], Some(&f2)),
        net.vote_commit(&alice, "alice", &pid, 0, [1; 32], None),
        net.vote_commit(&alice, "alice", &pid, 2, [1; 32], None),
        net.vote_commit(&alice, "alice", &pid, 1, [3; 32], None),
    ]);
    assert_eq!(
        r.iter().map(|x| x.err().unwrap_or(0)).collect::<Vec<_>>(),
        vec![
            E_PROPOSAL_UNKNOWN,
            E_VOTE_METHOD,
            E_NO_NICK,
            E_NO_NICK,
            E_FEE_FUNDS,
            E_ZC_MEMO,
            E_FEE_FUNDS,
            0,
            E_DUP_ZC,
            E_FEE_KIND,
            0,
            0,
            E_REVOTE_LIMIT
        ]
    );
    assert_eq!(net.st.props[&pid].commits, 1);
    assert!(matches!(
        net.st.ballots[&ballot_key(&pid, "alice")],
        Ballot::Commit { n: 2, .. }
    ));
    net.until(8);
    // h = 8 = end: voting closed, reveal open
    let fb = net.fee(&bob.id, 0x33, &pid, fv);
    let r = net.block(vec![
        net.vote_commit(&bob, "bob", &pid, 1, [1; 32], Some(&fb)),
        net.vote_reveal(&bob, "bob", &pid, 1, [1; 32]),
        net.vote_reveal(&alice, "alice", &pid, 3, [1; 32]),
        net.vote_reveal(&alice, "alice", &pid, 1, [1; 32]), // last commit was choice 2
        net.vote_reveal(&alice, "alice", &pid, 2, [1; 32]),
        net.vote_reveal(&alice, "alice", &pid, 2, [1; 32]),
        net.vote_reveal(&alice, "alice", &pid, 2, [2; 32]),
    ]);
    assert_eq!(
        r.iter().map(|x| x.err().unwrap_or(0)).collect::<Vec<_>>(),
        vec![
            E_WINDOW,
            E_NO_COMMIT,
            E_CHOICE,
            E_COMMIT_MISMATCH,
            0,
            E_REPLAY,
            E_NO_COMMIT
        ]
    );
    assert_eq!(net.st.props[&pid].abstain, 1);
}

#[test]
fn window_edges_method1() {
    let (mut net, pid) = setup(1); // h=3: vote [4,8), reveal [8,11)
    let alice = user("alice");
    // h = 3 (same block as proposal): too early
    let early = net.vote1("alice", &pid, 1);
    let r = net.block(vec![early.clone()]); // h=4 → in window. Build a too-early case instead:
    assert!(r[0].is_ok());
    // reveal before end
    assert_eq!(net.one(net.reveal1("alice", &pid, 1)), Err(E_WINDOW)); // h=5
    net.until(11);
    // h = 11: tally happened at begin; reveal after reveal_end
    assert_eq!(net.one(net.reveal1("alice", &pid, 1)), Err(E_WINDOW));
    let _ = alice;
    // before vote_start: a proposal and a vote in the same block
    let mut net = Net::new(test_params());
    net.fund_treasury(1_000_000);
    net.nicks(&["alice", "bob"]);
    let a = user("alice");
    let f = net.fee(&a.id, 0x30, &[0; 32], net.g.params.b_p);
    let pm = net.env(
        stf::T_PROPOSAL,
        &a.id,
        net.proposal_body(1, b"x", 1, Some(&f)),
    );
    let pid = net.msg_id_of(&pm);
    let vote = net.vote1("bob", &pid, 1);
    let r = net.block(vec![pm, vote]);
    assert!(r[0].is_ok());
    assert_eq!(r[1], Err(E_WINDOW));
}

#[test]
fn not_eligible_after_snapshot() {
    let (mut net, pid) = setup(1); // snapshot = 2
    net.nicks(&["frank"]); // since = 5 > 2  (h=4 commit, h=5 reveal)
    let m = net.vote1("frank", &pid, 1);
    assert_eq!(net.one(m), Err(E_NOT_ELIGIBLE));
}

#[test]
fn banned_cannot_vote() {
    let (mut net, pid) = setup(1);
    let dave = user("dave");
    let m = net.vote_commit(&dave, "alice", &pid, 1, [1; 32], None);
    assert_eq!(net.one(m), Err(E_BANNED));
}

// ---------------------------------------------------------------------------------------------
// method 3

#[test]
fn vote_enc_errors() {
    let (mut net, pid) = setup_with(
        Params {
            r_max: 1,
            ..test_params()
        },
        3,
    );
    let alice = user("alice");
    let pk = *net.g.committee_pk();
    let nk = name_key("alice");
    let enc = |net: &Net, b: &ballot::EncBallot| {
        net.env(
            stf::T_VOTE_ENC,
            &alice.id,
            net.vote_enc_body(&pid, "alice", b, None),
        )
    };
    let mut b_point = ballot::make_ballot_rand(&pk, &net.cid, &pid, &nk, Choice::Yes);
    b_point.ct[0] = [0xFF; 32];
    let mut b_scalar = ballot::make_ballot_rand(&pk, &net.cid, &pid, &nk, Choice::Yes);
    b_scalar.proof[200..232].copy_from_slice(&[0xFF; 32]);
    let b_copy = ballot::make_ballot_rand(&pk, &net.cid, &pid, &name_key("bob"), Choice::Yes);
    let rand: [_; 9] = core::array::from_fn(|i| zbond_gov_core::group::Scalar::from(10 + i as u64));
    let r = zbond_gov_core::group::Scalar::from(5u64);
    let b_11 = ballot::make_ballot_raw(&pk, &net.cid, &pid, &nk, (1, 1), (1, 1, 1), &r, &r, &rand);
    let mut b_short = ballot::make_ballot_rand(&pk, &net.cid, &pid, &nk, Choice::Yes);
    b_short.proof.pop();
    let msgs = vec![
        enc(&net, &b_point),
        enc(&net, &b_scalar),
        enc(&net, &b_copy),
        enc(&net, &b_11),
        enc(&net, &b_short),
        net.vote3("alice", &pid, Choice::Yes, false), // valid but unpaid: proofs checked before pay
        net.vote3("alice", &pid, Choice::Yes, true),
        net.vote3("alice", &pid, Choice::No, true),
        net.vote3("alice", &pid, Choice::No, false),
        net.vote3("alice", &pid, Choice::Abstain, false),
        net.vote_commit(&alice, "alice", &pid, 1, [1; 32], None),
    ];
    let r = net.block(msgs);
    assert_eq!(
        r.iter().map(|x| x.err().unwrap_or(0)).collect::<Vec<_>>(),
        vec![
            E_BALLOT_FORM,
            E_BALLOT_FORM,
            E_BALLOT_PROOF,
            E_BALLOT_PROOF,
            E_DECODE,
            E_FEE_FUNDS,
            0,
            E_FEE_KIND,
            0,
            E_REVOTE_LIMIT,
            E_VOTE_METHOD
        ]
    );
    // a fee output for the failed paid revote stays unused
    assert_eq!(net.st.props[&pid].commits, 1);
}

#[test]
fn tally_share_errors() {
    let (mut net, pid) = setup(3);
    let m = vec![
        net.vote3("alice", &pid, Choice::Yes, true),
        net.vote3("bob", &pid, Choice::No, true),
    ];
    for r in net.block(m) {
        r.unwrap();
    }
    // before end
    let s = net.tally_share(1, &pid);
    assert_eq!(net.one(s), Err(E_WINDOW));
    net.until(8);
    // all in one block (h = 8)
    let (sa_y, sa_n) = stf::proposal_sums(&net.st, &pid).unwrap();
    let (d, pf) = ballot::tally_share_rand(&net.cid, &pid, 1, &net.shares[0], &sa_y, &sa_n);
    let (m1, m2) = (net.members[0].id, net.members[1].id);
    let alice = user("alice");
    let (d2, pf2) = ballot::tally_share_rand(&net.cid, &pid, 2, &net.shares[0], &sa_y, &sa_n);
    let (d3, pf3) = ballot::tally_share_rand(&net.cid, &pid, 2, &net.shares[1], &sa_y, &sa_n);
    let mut badpf = pf3;
    badpf[63] = 0xFF;
    let (d4, pf4) = ballot::tally_share_rand(&net.cid, &pid, 1, &net.shares[0], &sa_y, &sa_n);
    let r = net.block(vec![
        net.tally_share_raw(&m2, 1, &pid, d, &pf),
        net.tally_share_raw(&m2, 9, &pid, d, &pf),
        net.tally_share_raw(&alice.id, 1, &pid, d, &pf),
        net.tally_share_raw(&m2, 2, &pid, d2, &pf2),
        net.tally_share_raw(&m2, 2, &pid, [d3[1], d3[0]], &pf3),
        net.tally_share_raw(&m2, 2, &pid, [[0xFF; 32], d3[1]], &pf3),
        net.tally_share_raw(&m2, 2, &pid, d3, &badpf),
        net.tally_share_raw(&m2, 2, &pid, d3, &pf3[..63]),
        net.tally_share_raw(&m1, 1, &pid, d, &pf),
        net.tally_share_raw(&m1, 1, &pid, d4, &pf4),
    ]);
    assert_eq!(
        r[..8],
        [
            Err(E_TALLY_MEMBER),
            Err(E_TALLY_MEMBER),
            Err(E_TALLY_MEMBER),
            Err(E_TALLY_PROOF),
            Err(E_TALLY_PROOF),
            Err(E_BALLOT_FORM),
            Err(E_BALLOT_FORM),
            Err(E_DECODE)
        ]
    );
    assert!(r[8].is_ok());
    assert_eq!(r[9], Err(E_TALLY_DUP));
    // unknown proposal / method 1
    assert_eq!(
        net.one(net.tally_share_raw(&m1, 1, &[5; 32], d, &pf)),
        Err(E_PROPOSAL_UNKNOWN)
    );
}

#[test]
fn tally_share_on_method1_proposal() {
    let (mut net, pid) = setup(1);
    let m1 = net.members[0].id;
    let d = [encode_point(&zbond_gov_core::group::gen()); 2];
    assert_eq!(
        net.one(net.tally_share_raw(&m1, 1, &pid, d, &[0; 64])),
        Err(E_VOTE_METHOD)
    );
}

// ---------------------------------------------------------------------------------------------
// confirm / spend

#[test]
fn confirm_and_spend_errors() {
    let (mut net, pid) = setup(1);
    let (v0, v1, v2) = (
        net.validators[0].id,
        net.validators[1].id,
        net.validators[2].id,
    );
    let alice = user("alice");
    // no pending yet (h = 4)
    let m = vec![
        net.confirm(0, &v0, &pid),
        net.confirm(1, &v0, &pid),
        net.confirm(3, &v0, &pid),
        net.confirm(0, &alice.id, &pid),
        net.spend_executed(&v0, &pid, [1; 32], 0),
        net.spend_executed(&alice.id, &pid, [1; 32], 0),
        net.vote1("alice", &pid, 1),
        net.vote1("bob", &pid, 1),
    ];
    let r = net.block(m);
    assert_eq!(
        r[..6],
        [
            Err(E_CONFIRM_STATE),
            Err(E_CONFIRM_SEAT),
            Err(E_CONFIRM_SEAT),
            Err(E_CONFIRM_SEAT),
            Err(E_SPEND_STATE),
            Err(E_CONFIRM_SEAT)
        ]
    );
    assert!(r[6].is_ok() && r[7].is_ok());
    net.until(8);
    let m = vec![net.reveal1("alice", &pid, 1), net.reveal1("bob", &pid, 1)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]); // h=11 tallied
    net.one(net.confirm(0, &v0, &pid)).unwrap(); // h=12
                                                 // identical (proposal, seat) bodies give identical MsgIds → replay fires before CONFIRM_DUP
    assert_eq!(net.one(net.confirm(0, &v0, &pid)), Err(E_REPLAY)); // h=13
    assert_eq!(net.one(net.confirm(1, &v1, &pid)), Err(E_CONFIRM_STATE)); // h=14 ≥ not_before
                                                                          // h=13: decided with 1 confirm → status 3
    assert_eq!(net.st.pending[&pid].status, 3);
    assert_eq!(
        net.one(net.spend_executed(&v1, &pid, [1; 32], 0)),
        Err(E_SPEND_STATE)
    );
    let _ = v2;
}

#[test]
fn confirm_dup_check() {
    // With signatures outside the MsgId, a second confirm of the same seat has the same MsgId and hits
    // E_REPLAY first, so E_CONFIRM_DUP is unreachable through envelopes; exercise it on the state.
    let (mut net, pid) = setup(1);
    let m = vec![net.vote1("alice", &pid, 1), net.vote1("bob", &pid, 1)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(8);
    let m = vec![net.reveal1("alice", &pid, 1), net.reveal1("bob", &pid, 1)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]);
    let v0 = net.validators[0].id;
    // insert seat 0 manually (as if confirmed) and then confirm seat 0 for real
    net.st.pending.get_mut(&pid).unwrap().confirms.push(0);
    assert_eq!(net.one(net.confirm(0, &v0, &pid)), Err(E_CONFIRM_DUP));
}

#[test]
fn spend_executed_errors() {
    let (mut net, pid) = setup(1);
    let m = vec![net.vote1("alice", &pid, 1), net.vote1("bob", &pid, 1)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(8);
    let m = vec![net.reveal1("alice", &pid, 1), net.reveal1("bob", &pid, 1)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.until(11);
    net.block(vec![]);
    let (v0, v1) = (net.validators[0].id, net.validators[1].id);
    let m = vec![net.confirm(0, &v0, &pid), net.confirm(1, &v1, &pid)];
    for r in net.block(m) {
        r.unwrap();
    }
    net.block(vec![]); // h=13 approved
    assert_eq!(net.st.pending[&pid].status, 1);
    assert_eq!(
        net.one(net.spend_executed(&v0, &pid, [1; 32], 0)),
        Err(E_ZC_TX_UNKNOWN)
    );
    assert_eq!(
        net.one(net.spend_executed(&v0, &pid, [1; 32], 65_536)),
        Err(E_RANGE)
    );
    let wrong = net.zc_out(5, Some(memo::change(&net.cid, &[0; 32])));
    assert_eq!(
        net.one(net.spend_executed(&v0, &pid, wrong.0, wrong.1)),
        Err(E_ZC_MEMO)
    );
    let nomemo = net.zc_out(5, None);
    assert_eq!(
        net.one(net.spend_executed(&v0, &pid, nomemo.0, nomemo.1)),
        Err(E_ZC_MEMO)
    );
    // a used output (alice's fee) → DUP_ZC
    let used = *net.st.zc_pool.iter().find(|(_, o)| o.used).unwrap().0;
    let txid: [u8; 32] = used[..32].try_into().unwrap();
    let idx = u16::from_le_bytes([used[32], used[33]]) as u64;
    assert_eq!(
        net.one(net.spend_executed(&v0, &pid, txid, idx)),
        Err(E_DUP_ZC)
    );
    let ch = net.zc_out(5, Some(memo::change(&net.cid, &pid)));
    net.one(net.spend_executed(&v1, &pid, ch.0, ch.1)).unwrap();
    assert_eq!(
        net.one(net.spend_executed(&v0, &pid, ch.0, ch.1)),
        Err(E_SPEND_STATE)
    );
}

// ---------------------------------------------------------------------------------------------
// header

#[test]
fn header_checks() {
    let mut net = Net::new(test_params());
    net.block(vec![]);
    let g = net.g.clone();
    let st0 = net.st.clone();
    let prev = net.st.prev_hash;
    let mut s = net.st.clone();
    assert_eq!(
        begin_block(&mut s, &g, 3, prev, 1002, &[], &[]),
        Err(E_BLOCK_LINK)
    );
    assert_eq!(
        begin_block(&mut s, &g, 2, [0; 32], 1002, &[], &[]),
        Err(E_BLOCK_LINK)
    );
    assert_eq!(
        begin_block(&mut s, &g, 2, prev, 1000, &[], &[]),
        Err(E_ZC_VIEW)
    ); // zc_tip decreased
    let z = |t: u8, i: u64, hgt: u64| ZcIn {
        txid: [t; 32],
        action_idx: i,
        height: hgt,
        value: 1,
        memo_hash: None,
    };
    assert_eq!(
        begin_block(&mut s, &g, 2, prev, 1002, &[z(1, 0, 1001)], &[]),
        Err(E_ZC_VIEW)
    ); // not confirmed
    assert_eq!(
        begin_block(&mut s, &g, 2, prev, 1002, &[z(1, 70_000, 1000)], &[]),
        Err(E_RANGE)
    );
    assert_eq!(
        begin_block(
            &mut s,
            &g,
            2,
            prev,
            1002,
            &[z(2, 0, 1000), z(1, 0, 1000)],
            &[]
        ),
        Err(E_ZC_VIEW)
    );
    assert_eq!(
        begin_block(
            &mut s,
            &g,
            2,
            prev,
            1002,
            &[z(1, 0, 1000), z(1, 0, 1000)],
            &[]
        ),
        Err(E_ZC_VIEW)
    );
    // zk order: idx 256 (00 01) sorts before idx 1 (01 00)
    assert_eq!(
        begin_block(
            &mut s,
            &g,
            2,
            prev,
            1002,
            &[z(1, 1, 1000), z(1, 256, 1000)],
            &[]
        ),
        Err(E_ZC_VIEW)
    );
    assert_eq!(
        begin_block(&mut s, &g, 2, prev, 1002, &[], &[([1; 32], 0)]),
        Err(E_ZC_VIEW)
    ); // unknown spent
       // received and spent in the same block → accepted (spec §4.2 п. 4 v0.1.1: checked after ingestion)
    let mut s2 = s.clone();
    begin_block(
        &mut s2,
        &g,
        2,
        prev,
        1002,
        &[z(1, 0, 1000)],
        &[([1; 32], 0)],
    )
    .unwrap();
    assert!(s2.zc_pool.values().all(|o| o.spent));
    assert_eq!(s, st0, "failed begin_block leaves the state unchanged");
    begin_block(
        &mut s,
        &g,
        2,
        prev,
        1002,
        &[z(1, 256, 1000), z(1, 1, 1000)],
        &[],
    )
    .unwrap();
    let hd = finish_block(&mut s);
    let prev = block_hash(&hd);
    assert_eq!(
        begin_block(&mut s.clone(), &g, 3, prev, 1003, &[z(1, 1, 1000)], &[]),
        Err(E_ZC_VIEW)
    ); // already in pool
       // spent must be strictly ascending by zk: zk(·,256) = ‖00 01 < zk(·,1) = ‖01 00
    assert_eq!(
        begin_block(
            &mut s.clone(),
            &g,
            3,
            prev,
            1003,
            &[],
            &[([1; 32], 1), ([1; 32], 256)]
        ),
        Err(E_ZC_VIEW)
    );
    begin_block(
        &mut s,
        &g,
        3,
        prev,
        1003,
        &[],
        &[([1; 32], 256), ([1; 32], 1)],
    )
    .unwrap();
    assert_eq!(s.zc_pool.values().filter(|o| o.spent).count(), 2);
    let hd = finish_block(&mut s);
    let prev = block_hash(&hd);
    assert_eq!(
        begin_block(&mut s.clone(), &g, 4, prev, 1004, &[], &[([1; 32], 1)]),
        Err(E_ZC_VIEW)
    ); // already spent
    begin_block(&mut s, &g, 4, prev, 1004, &[], &[]).unwrap();
}

#[test]
fn apply_block_root_check() {
    let mut net = Net::new(test_params());
    let alice = user("alice");
    let m = net.name_commit(&alice, "alice", [1; 32]);
    // compute the real header on a copy
    let mut s = net.st.clone();
    let prev = s.prev_hash;
    begin_block(&mut s, &net.g, 1, prev, 1001, &[], &[]).unwrap();
    apply_msg(&mut s, &net.g, &m).unwrap();
    let hd = finish_block(&mut s);
    let mut bad = hd.clone();
    bad.state_root = [0; 32];
    let before = net.st.clone();
    assert_eq!(
        apply_block(&mut net.st, &net.g, &bad, std::slice::from_ref(&m)),
        Err(E_ROOT)
    );
    assert_eq!(net.st, before);
    let mut bad = hd.clone();
    bad.msgs_root = msgs_root(&[]);
    assert_eq!(
        apply_block(&mut net.st, &net.g, &bad, std::slice::from_ref(&m)),
        Err(E_ROOT)
    );
    // a failing message invalidates the block
    assert_eq!(
        apply_block(&mut net.st, &net.g, &hd, &[m.clone(), m.clone()]),
        Err(E_REPLAY)
    );
    assert_eq!(
        apply_block(&mut net.st, &net.g, &hd, &[m]),
        Ok(block_hash(&hd))
    );
    assert_eq!(net.st.height, 1);
}

#[test]
fn genesis_checks() {
    use zbond_gov_core::state::{Committee, Member};
    let net = Net::new(test_params());
    let g = &net.g;
    let rebuild = |ids: Vec<([u8; 32], Vec<u8>)>,
                   vals: Vec<[u8; 32]>,
                   c: Committee,
                   banned: Vec<[u8; 32]>| {
        Genesis::build(g.params.clone(), ids, vals, c, banned, "u", "a", "n").map(|_| ())
    };
    let ok = rebuild(
        g.ids.clone(),
        g.validators.clone(),
        g.committee.clone(),
        g.banned.clone(),
    );
    assert_eq!(ok, Ok(()));
    // roundtrip of bytes and chain_id
    let g2 = Genesis::from_cbor(g.to_cbor()).unwrap();
    assert_eq!(chain_id(&g2), chain_id(g));
    // duplicate id
    let mut ids = g.ids.clone();
    ids.push(ids[0].clone());
    assert_eq!(
        rebuild(ids, g.validators.clone(), g.committee.clone(), vec![]),
        Err(E_RANGE)
    );
    // validator not registered
    assert_eq!(
        rebuild(g.ids.clone(), vec![[1; 32]], g.committee.clone(), vec![]),
        Err(E_RANGE)
    );
    // bad member index order
    let mut c = g.committee.clone();
    c.members.swap(0, 1);
    assert_eq!(
        rebuild(g.ids.clone(), g.validators.clone(), c, vec![]),
        Err(E_RANGE)
    );
    // t out of range
    let mut c = g.committee.clone();
    c.t = 4;
    assert_eq!(
        rebuild(g.ids.clone(), g.validators.clone(), c.clone(), vec![]),
        Err(E_RANGE)
    );
    c.t = 0;
    assert_eq!(
        rebuild(g.ids.clone(), g.validators.clone(), c, vec![]),
        Err(E_RANGE)
    );
    // inconsistent share
    let mut c = g.committee.clone();
    c.members[2] = Member {
        pk_i: encode_point(
            &(zbond_gov_core::group::gen() * zbond_gov_core::group::Scalar::from(3u64)),
        ),
        ..c.members[2].clone()
    };
    assert_eq!(
        rebuild(g.ids.clone(), g.validators.clone(), c, vec![]),
        Err(E_RANGE)
    );
    // identity pk
    let c = Committee {
        pk: [0; 32],
        ..g.committee.clone()
    };
    assert_eq!(
        rebuild(g.ids.clone(), g.validators.clone(), c, vec![]),
        Err(E_RANGE)
    );
    // banned unsorted
    let mut b = vec![[2; 32], [1; 32]];
    assert_eq!(
        rebuild(
            g.ids.clone(),
            g.validators.clone(),
            g.committee.clone(),
            b.clone()
        ),
        Err(E_RANGE)
    );
    b.sort();
    assert_eq!(
        rebuild(g.ids.clone(), g.validators.clone(), g.committee.clone(), b),
        Ok(())
    );
    // params missing a field
    let mut v = zbond_gov_core::cbor::decode(g.to_cbor()).unwrap();
    if let Value::Map(m) = &mut v {
        if let Value::Map(pm) = &mut m[0].1 {
            pm.pop();
        }
    }
    assert_eq!(Genesis::from_cbor(&encode(&v)).err(), Some(E_DECODE));
    // committee consistency also for t = 3 of 5
    let n5 = Net::with_committee(test_params(), 3, 5);
    assert_eq!(n5.g.committee.members.len(), 5);
}
