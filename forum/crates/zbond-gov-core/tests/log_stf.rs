//! А-112: `LogBatch` through the STF. A log on chain is one line; chains without logs keep their state roots.

mod common;
use common::*;
use zbond_gov_core::cbor::Value;
use zbond_gov_core::log::{Batch, T_LOG_BATCH};
use zbond_gov_core::*;

fn batch(height: u64, root: u8, prev: [u8; 32]) -> Batch {
    Batch {
        height,
        root: [root; 32],
        prev,
    }
}

fn env(net: &Net, who: &[u8; 32], b: &Batch) -> Vec<u8> {
    net.env(T_LOG_BATCH, who, b.to_value())
}

#[test]
fn a_log_is_one_line_on_chain() {
    let mut n = Net::new(test_params());
    let alice = user("alice").id;
    // no first batch yet
    assert_eq!(
        n.one(env(&n, &alice, &batch(2, 1, [0; 32]))),
        Err(E_LOG_SEQ)
    );
    assert_eq!(
        n.one(env(&n, &alice, &batch(1, 1, [7; 32]))),
        Err(E_LOG_SEQ)
    );
    assert!(n.st.logs.is_empty());
    let one = batch(1, 1, [0; 32]);
    n.one(env(&n, &alice, &one)).unwrap();
    assert_eq!(n.st.logs.get(&alice), Some(&(1, one.hash())));
    // the same height again with another root: a fork. Another message (its id differs), the same refusal.
    assert_eq!(
        n.one(env(&n, &alice, &batch(1, 2, [0; 32]))),
        Err(E_LOG_SEQ)
    );
    // the right height, the batch before it rewritten
    assert_eq!(
        n.one(env(&n, &alice, &batch(2, 2, [9; 32]))),
        Err(E_LOG_SEQ)
    );
    // a skip
    assert_eq!(
        n.one(env(&n, &alice, &batch(3, 2, one.hash()))),
        Err(E_LOG_SEQ)
    );
    // refused batches leave the head where it was
    assert_eq!(n.st.logs.get(&alice), Some(&(1, one.hash())));
    let two = batch(2, 2, one.hash());
    n.one(env(&n, &alice, &two)).unwrap();
    assert_eq!(n.st.logs.get(&alice), Some(&(2, two.hash())));
    // batch 1 again, byte for byte: a replay, as any message
    assert_eq!(n.one(env(&n, &alice, &one)), Err(E_REPLAY));
    assert_eq!(n.one(env(&n, &alice, &two)), Err(E_REPLAY));
    // another owner keeps another line, and it starts at 1 as well
    let bob = user("bob").id;
    let bs = batch(1, 7, [0; 32]);
    n.one(env(&n, &bob, &bs)).unwrap();
    assert_eq!(n.st.logs.get(&bob), Some(&(1, bs.hash())));
    assert_eq!(n.st.logs.get(&alice), Some(&(2, two.hash())));
    assert_eq!(n.st.logs.len(), 2);
}

#[test]
fn only_a_registered_unbanned_member_keeps_a_log() {
    let mut n = Net::new(test_params());
    let b = batch(1, 1, [0; 32]);
    // registered only by this very message type: a log by a stranger is not a log
    assert_eq!(
        n.one(env(&n, &user("stranger").id, &b)),
        Err(E_NOT_REGISTERED)
    );
    // dave is banned in the harness
    assert_eq!(n.one(env(&n, &user("dave").id, &b)), Err(E_BANNED));
    assert!(n.st.logs.is_empty());
}

#[test]
fn a_malformed_batch_is_refused_whole() {
    let mut n = Net::new(test_params());
    let alice = user("alice").id;
    for body in [
        Value::Null,
        Value::umap(vec![(0, Value::Uint(1)), (1, Value::bytes(&[1; 32]))]), // no prev
        Value::umap(vec![(0, Value::Uint(1)), (2, Value::bytes(&[0; 32]))]), // no root
        Value::umap(vec![
            // a short prev
            (0, Value::Uint(1)),
            (1, Value::bytes(&[1; 32])),
            (2, Value::bytes(&[0; 31])),
        ]),
        Value::umap(vec![
            // a field of its own
            (0, Value::Uint(1)),
            (1, Value::bytes(&[1; 32])),
            (2, Value::bytes(&[0; 32])),
            (3, Value::Uint(5)),
        ]),
        Value::umap(vec![
            // the height as text
            (0, Value::text("1")),
            (1, Value::bytes(&[1; 32])),
            (2, Value::bytes(&[0; 32])),
        ]),
    ] {
        assert_eq!(n.one(n.env(T_LOG_BATCH, &alice, body)), Err(E_DECODE));
    }
    assert!(n.st.logs.is_empty());
    // the type is known: a well-formed batch goes through the same path
    n.one(env(&n, &alice, &batch(1, 1, [0; 32]))).unwrap();
    assert_eq!(n.st.logs.len(), 1);
}

#[test]
fn the_head_is_written_only_once_a_log_exists() {
    // field 19 is written only when a log exists: the encoding of a state without logs is that of a state that
    // has no such field at all (every state before А-112), so its root does not move (the pinned roots of
    // `tests/vectors.rs` are replayed over the same code).
    let mut n = Net::new(test_params());
    n.nicks(&["alice", "bob"]);
    let Value::Map(fields) = n.st.to_value() else {
        panic!("state is a map");
    };
    assert!(fields.iter().all(|(k, _)| k.as_uint() != Some(19)));

    let alice = user("alice").id;
    let one = batch(1, 4, [0; 32]);
    n.one(env(&n, &alice, &one)).unwrap();
    let Value::Map(fields) = n.st.to_value() else {
        panic!("state is a map");
    };
    let (_, logs) = fields
        .iter()
        .find(|(k, _)| k.as_uint() == Some(19))
        .unwrap();
    assert_eq!(
        logs,
        &Value::Map(vec![(
            Value::bytes(&alice),
            Value::Array(vec![Value::Uint(1), Value::bytes(&one.hash())])
        )])
    );
    // taking the field away again is exactly the field the state gained: the rest of the encoding is not touched
    let mut without = fields.clone();
    without.retain(|(k, _)| k.as_uint() != Some(19));
    assert_eq!(without.len() + 1, fields.len());
}

#[test]
fn a_refused_batch_leaves_nothing_behind() {
    // two chains alike; one gets a refused batch in its next block, the other nothing: both end in the same state
    let alice = user("alice").id;
    let (mut a, mut b) = (Net::new(test_params()), Net::new(test_params()));
    let one = batch(1, 1, [0; 32]);
    a.one(env(&a, &alice, &one)).unwrap();
    b.one(env(&b, &alice, &one)).unwrap();
    for bad in [
        batch(1, 2, [0; 32]),
        batch(3, 2, one.hash()),
        batch(2, 2, [9; 32]),
    ] {
        assert_eq!(a.one(env(&a, &alice, &bad)), Err(E_LOG_SEQ));
        b.block(vec![]);
        assert_eq!(a.st.canonical(), b.st.canonical());
    }
}
