//! А-112 (`56` §3а, step 3): the head of a gateway's append-only log, on the forum chain. The relay of a gateway
//! is a journal written in shuffled batches; the gateway announces each batch here (`LogBatch`: its height, its
//! root, the hash of the batch before it) and the chain keeps only the last one per log (state field 19). The chain
//! never sees the batches: it is the notary that says which line is *the* log. A gateway can still delete or hold
//! back a blob, but then a client's receipt names a batch that the line on chain does not carry, and two different
//! batches at one height cannot both be on it. Undoing that takes the validators of the chain (`37`).

use std::collections::BTreeMap;

use crate::cbor::{umap_fields, Value};
use crate::codes::*;
use crate::hash::h_parts;
use crate::state::{Id, State};

/// `LogBatch` (0x00F0): "batch `height` of my log commits to `root` and follows the batch hashed `prev`".
pub const T_LOG_BATCH: u64 = 0x00F0;
pub const LOG_TYPES: [u64; 1] = [T_LOG_BATCH];

/// One announced batch. What `root` commits to is the log's own business (the relay: the names of the batch's blobs
/// and their number); the chain only chains the announcements.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub height: u64,
    pub root: [u8; 32],
    pub prev: [u8; 32],
}

impl Batch {
    /// Body `{0: height, 1: root, 2: prev}`.
    pub fn to_value(&self) -> Value {
        Value::umap(vec![
            (0, Value::Uint(self.height)),
            (1, Value::bytes(&self.root)),
            (2, Value::bytes(&self.prev)),
        ])
    }

    pub fn parse(v: &Value) -> Result<Self, u16> {
        let f = umap_fields(v, &[0, 1, 2], &[])?;
        Ok(Batch {
            height: f[&0].as_uint().ok_or(E_DECODE)?,
            root: f[&1].as_bytes_n::<32>().ok_or(E_DECODE)?,
            prev: f[&2].as_bytes_n::<32>().ok_or(E_DECODE)?,
        })
    }

    /// `H("ZKF_LogBlk_v1", BE64(height) ‖ root ‖ prev)`: what the next batch has to name as `prev`. The gateway
    /// that writes the journal computes the same over the same three fields (`zbond_webgate::log`).
    pub fn hash(&self) -> [u8; 32] {
        h_parts(
            "ZKF_LogBlk_v1",
            &[&self.height.to_be_bytes(), &self.root, &self.prev],
        )
    }
}

/// Per log owner: `(height of its last batch on chain, that batch's hash)`. State field 19, encoded only when
/// non-empty, so chains without logs keep their state roots.
pub type LogHeads = BTreeMap<Id, (u64, [u8; 32])>;

pub fn heads_value(m: &LogHeads) -> Value {
    Value::Map(
        m.iter()
            .map(|(id, (h, hash))| {
                (
                    Value::bytes(id),
                    Value::Array(vec![Value::Uint(*h), Value::bytes(hash)]),
                )
            })
            .collect(),
    )
}

/// The rule: the first batch of a log is height 1 and names 32 zero bytes as `prev`; every next one is exactly one
/// higher and names the hash of the batch before it. So a log on chain is one line: a second batch at a height
/// already taken, a skip, or a batch that rewrites what came before it is refused, whichever seat or path carries it.
pub fn apply(s: &mut State, owner: &Id, b: &Batch) -> Result<(), u16> {
    let next = match s.logs.get(owner) {
        None => b.height == 1 && b.prev == [0; 32],
        Some((h, hash)) => Some(b.height) == h.checked_add(1) && b.prev == *hash,
    };
    if !next {
        return Err(E_LOG_SEQ);
    }
    s.logs.insert(*owner, (b.height, b.hash()));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(height: u64, root: u8, prev: [u8; 32]) -> Batch {
        Batch {
            height,
            root: [root; 32],
            prev,
        }
    }

    #[test]
    fn body_round_trips_and_refuses_the_malformed() {
        let b = batch(7, 9, [5; 32]);
        assert_eq!(Batch::parse(&b.to_value()).unwrap(), b);
        for bad in [
            Value::umap(vec![(0, Value::Uint(7)), (1, Value::bytes(&[9; 32]))]), // no prev
            Value::umap(vec![
                (0, Value::Uint(7)),
                (1, Value::bytes(&[9; 31])), // short root
                (2, Value::bytes(&[5; 32])),
            ]),
            Value::umap(vec![
                (0, Value::text("7")), // height as text
                (1, Value::bytes(&[9; 32])),
                (2, Value::bytes(&[5; 32])),
            ]),
            Value::umap(vec![
                (0, Value::Uint(7)),
                (1, Value::bytes(&[9; 32])),
                (2, Value::bytes(&[5; 32])),
                (3, Value::Null), // a field of its own
            ]),
        ] {
            assert_eq!(Batch::parse(&bad), Err(E_DECODE), "{bad:?}");
        }
    }

    #[test]
    fn hash_is_over_the_raw_fields() {
        let a = batch(1, 1, [0; 32]);
        // not over the body's CBOR: a gateway that never encodes a message computes the same
        let raw = [&1u64.to_be_bytes()[..], &[1u8; 32][..], &[0u8; 32][..]].concat();
        assert_eq!(a.hash(), crate::hash::h("ZKF_LogBlk_v1", &raw));
        for other in [
            batch(2, 1, [0; 32]),
            batch(1, 2, [0; 32]),
            batch(1, 1, [1; 32]),
        ] {
            assert_ne!(a.hash(), other.hash());
        }
    }

    #[test]
    fn a_log_is_one_line() {
        let mut s = crate::test_support::empty_state();
        let me = [3; 32];
        // no first batch yet: a height other than 1, or a predecessor before the first batch
        for bad in [
            batch(2, 1, [0; 32]),
            batch(0, 1, [0; 32]),
            batch(1, 1, [7; 32]),
        ] {
            assert_eq!(apply(&mut s, &me, &bad), Err(E_LOG_SEQ));
        }
        assert!(s.logs.is_empty());
        let one = batch(1, 1, [0; 32]);
        apply(&mut s, &me, &one).unwrap();
        assert_eq!(s.logs.get(&me), Some(&(1, one.hash())));
        // the same height again, whatever the root: a fork
        assert_eq!(apply(&mut s, &me, &batch(1, 1, [0; 32])), Err(E_LOG_SEQ));
        assert_eq!(apply(&mut s, &me, &batch(1, 2, [0; 32])), Err(E_LOG_SEQ));
        // a skip
        assert_eq!(apply(&mut s, &me, &batch(3, 2, one.hash())), Err(E_LOG_SEQ));
        // the right height, a predecessor rewritten
        assert_eq!(apply(&mut s, &me, &batch(2, 2, [9; 32])), Err(E_LOG_SEQ));
        assert_eq!(s.logs.get(&me), Some(&(1, one.hash())));
        let two = batch(2, 2, one.hash());
        apply(&mut s, &me, &two).unwrap();
        assert_eq!(s.logs.get(&me), Some(&(2, two.hash())));
        // another owner's log is another line: its first batch is height 1 too
        let other = [4; 32];
        apply(&mut s, &other, &batch(1, 5, [0; 32])).unwrap();
        assert_eq!(s.logs.get(&other).unwrap().0, 1);
        assert_eq!(s.logs.get(&me), Some(&(2, two.hash())));
        // the top height cannot roll over into a batch 0
        s.logs.insert(me, (u64::MAX, [8; 32]));
        assert_eq!(
            apply(&mut s, &me, &batch(u64::MAX, 1, [8; 32])),
            Err(E_LOG_SEQ)
        );
        assert_eq!(s.logs.get(&me), Some(&(u64::MAX, [8; 32])));
    }
}
