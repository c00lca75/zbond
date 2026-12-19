//! Deterministic mock of the Zcash side for the devnet demo (no network, no real Zcash code).
//!
//! Models what the slice needs from Zcash: shielded outputs to named "addresses" (the address string
//! doubles as its viewing key: the treasury UFVK and the anchor IVK from genesis, a recipient's
//! `watch` key), memo hashes, nullifiers/spends, and multi-output transactions (a payout and its
//! change must share a txid, spec §10 p. 3). The real escrow-layer view replaces it behind
//! [`TreasuryView`] later.
//!
//! Persistence: an append-only JSON-lines journal of operations (`pay`, `mine`, `spend`); replaying
//! the journal rebuilds the identical chain (txids come from a counter), so node restarts are
//! deterministic.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value as J};
use zbond_gov_core::hash::h_parts;
use zbond_gov_zcash::{Observed, TreasuryView, ViewError};

use crate::util::{hex32, opt_hex32, parse_hex32};

/// Mock fee of a treasury spend transaction, zat.
pub const MOCK_FEE: u64 = 1_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockOut {
    pub addr: String,
    pub value: u64,
    pub memo_hash: Option<[u8; 32]>,
    pub nullifier: [u8; 32],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockTx {
    pub txid: [u8; 32],
    pub height: u64,
    /// Nullifiers of the spent inputs.
    pub spends: Vec<[u8; 32]>,
    pub outs: Vec<MockOut>,
}

/// One requested output of a spend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutReq {
    pub addr: String,
    pub value: u64,
    pub memo_hash: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Pay(OutReq),
    Mine(u64),
    /// First journal entry only: the chain starts at this height instead of the caller's default (a mock that
    /// mirrors a real chain, e.g. regtest, where stake heights must compare with the same tip).
    Start(u64),
    /// Spend from `from`: the given outputs, then a change output back to `from` with
    /// `change_memo` (always present, possibly zero), fee [`MOCK_FEE`].
    Spend {
        from: String,
        outs: Vec<OutReq>,
        change_memo: Option<[u8; 32]>,
    },
}

#[derive(Clone, Debug, Default)]
pub struct MockZcash {
    pub tip: u64,
    pub txs: Vec<MockTx>,
    pub spent: BTreeSet<[u8; 32]>,
    counter: u64,
    journal: Option<PathBuf>,
}

fn out_req_json(o: &OutReq) -> J {
    json!({"addr": o.addr, "value": o.value, "memo_hash": opt_hex32(&o.memo_hash)})
}

fn out_req_from(j: &J) -> Result<OutReq, String> {
    Ok(OutReq {
        addr: j["addr"].as_str().ok_or("addr")?.to_string(),
        value: j["value"].as_u64().ok_or("value")?,
        memo_hash: match &j["memo_hash"] {
            J::Null => None,
            v => Some(parse_hex32(v.as_str().ok_or("memo_hash")?)?),
        },
    })
}

impl Op {
    pub fn to_json(&self) -> J {
        match self {
            Op::Pay(o) => json!({"op": "pay", "out": out_req_json(o)}),
            Op::Mine(n) => json!({"op": "mine", "n": n}),
            Op::Start(t) => json!({"op": "start", "tip": t}),
            Op::Spend {
                from,
                outs,
                change_memo,
            } => json!({
                "op": "spend", "from": from,
                "outs": outs.iter().map(out_req_json).collect::<Vec<_>>(),
                "change_memo": opt_hex32(change_memo),
            }),
        }
    }
    pub fn from_json(j: &J) -> Result<Op, String> {
        match j["op"].as_str() {
            Some("pay") => Ok(Op::Pay(out_req_from(&j["out"])?)),
            Some("mine") => Ok(Op::Mine(j["n"].as_u64().ok_or("n")?)),
            Some("start") => Ok(Op::Start(j["tip"].as_u64().ok_or("tip")?)),
            Some("spend") => Ok(Op::Spend {
                from: j["from"].as_str().ok_or("from")?.to_string(),
                outs: j["outs"]
                    .as_array()
                    .ok_or("outs")?
                    .iter()
                    .map(out_req_from)
                    .collect::<Result<_, _>>()?,
                change_memo: match &j["change_memo"] {
                    J::Null => None,
                    v => Some(parse_hex32(v.as_str().ok_or("change_memo")?)?),
                },
            }),
            _ => Err("unknown op".into()),
        }
    }
}

impl MockZcash {
    /// Fresh in-memory chain at Zcash height `tip`.
    pub fn new(tip: u64) -> Self {
        MockZcash {
            tip,
            ..Default::default()
        }
    }

    /// Opens (or creates) a journaled chain. Replays the journal if it exists.
    pub fn open(path: &Path, start_tip: u64) -> Result<Self, String> {
        let mut z = MockZcash::new(start_tip);
        if path.exists() {
            let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                let j: J = serde_json::from_str(line).map_err(|e| format!("zc journal: {e}"))?;
                z.apply(&Op::from_json(&j)?)?;
            }
        }
        z.journal = Some(path.to_path_buf());
        Ok(z)
    }

    /// Starts a fresh journaled chain at height `tip` (journal entry [`Op::Start`]). An existing journal keeps its
    /// own start: returns `Ok(false)` and changes nothing.
    pub fn start_at(&mut self, tip: u64) -> Result<bool, String> {
        let fresh = match &self.journal {
            Some(p) => std::fs::metadata(p).map(|m| m.len() == 0).unwrap_or(true),
            None => self.counter == 0 && self.txs.is_empty(),
        };
        if !fresh {
            return Ok(false);
        }
        self.exec(Op::Start(tip))?;
        Ok(true)
    }

    fn next_txid(&mut self) -> [u8; 32] {
        self.counter += 1;
        h_parts("zbondmock_txid", &[&self.counter.to_le_bytes()])
    }

    fn nullifier(txid: &[u8; 32], idx: u16) -> [u8; 32] {
        h_parts("zbondmock_nf", &[txid, &idx.to_le_bytes()])
    }

    /// Applies an operation and appends it to the journal. Returns the created tx, if any.
    pub fn exec(&mut self, op: Op) -> Result<Option<MockTx>, String> {
        let tx = self.apply(&op)?;
        if let Some(p) = &self.journal {
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .map_err(|e| e.to_string())?;
            writeln!(f, "{}", op.to_json()).map_err(|e| e.to_string())?;
            f.sync_data().map_err(|e| e.to_string())?;
        }
        Ok(tx)
    }

    fn apply(&mut self, op: &Op) -> Result<Option<MockTx>, String> {
        match op {
            Op::Mine(n) => {
                self.tip += n;
                Ok(None)
            }
            Op::Start(t) => {
                if self.counter != 0 || !self.txs.is_empty() {
                    return Err("zc journal: start after other operations".into());
                }
                self.tip = *t;
                Ok(None)
            }
            Op::Pay(o) => {
                let txid = self.next_txid();
                let tx = MockTx {
                    txid,
                    height: self.tip,
                    spends: vec![],
                    outs: vec![MockOut {
                        addr: o.addr.clone(),
                        value: o.value,
                        memo_hash: o.memo_hash,
                        nullifier: Self::nullifier(&txid, 0),
                    }],
                };
                self.txs.push(tx.clone());
                Ok(Some(tx))
            }
            Op::Spend {
                from,
                outs,
                change_memo,
            } => {
                let need = outs
                    .iter()
                    .try_fold(MOCK_FEE, |a, o| a.checked_add(o.value))
                    .ok_or("overflow")?;
                // Greedy coin selection over unspent outputs of `from`, oldest first.
                let mut inputs = vec![];
                let mut have = 0u64;
                for (_, o) in self.unspent(from) {
                    if have >= need {
                        break;
                    }
                    inputs.push(o.nullifier);
                    have += o.value;
                }
                if have < need {
                    return Err(format!(
                        "insufficient funds at {from}: have {have}, need {need}"
                    ));
                }
                let txid = self.next_txid();
                let mut v: Vec<MockOut> = outs
                    .iter()
                    .enumerate()
                    .map(|(i, o)| MockOut {
                        addr: o.addr.clone(),
                        value: o.value,
                        memo_hash: o.memo_hash,
                        nullifier: Self::nullifier(&txid, i as u16),
                    })
                    .collect();
                let ci = v.len() as u16;
                v.push(MockOut {
                    addr: from.clone(),
                    value: have - need,
                    memo_hash: *change_memo,
                    nullifier: Self::nullifier(&txid, ci),
                });
                for nf in &inputs {
                    self.spent.insert(*nf);
                }
                let tx = MockTx {
                    txid,
                    height: self.tip,
                    spends: inputs,
                    outs: v,
                };
                self.txs.push(tx.clone());
                Ok(Some(tx))
            }
        }
    }

    /// Unspent outputs of `addr`, oldest first: `(height, out)`.
    pub fn unspent(&self, addr: &str) -> Vec<(u64, MockOut)> {
        self.txs
            .iter()
            .flat_map(|t| t.outs.iter().map(move |o| (t.height, o.clone())))
            .filter(|(_, o)| o.addr == addr && !self.spent.contains(&o.nullifier))
            .collect()
    }

    pub fn balance(&self, addr: &str) -> u64 {
        self.unspent(addr).iter().map(|(_, o)| o.value).sum()
    }

    pub fn tx(&self, txid: &[u8; 32]) -> Option<&MockTx> {
        self.txs.iter().find(|t| &t.txid == txid)
    }

    /// All outputs to `addr` as scan results.
    pub fn observed(&self, addr: &str) -> Vec<Observed> {
        let mut v = vec![];
        for t in &self.txs {
            for (i, o) in t.outs.iter().enumerate() {
                if o.addr == addr {
                    v.push(Observed {
                        txid: t.txid,
                        action_idx: i as u16,
                        height: t.height,
                        value: o.value,
                        memo_hash: o.memo_hash,
                        nullifier: o.nullifier,
                    });
                }
            }
        }
        v
    }

    /// View of one address (the address string is its viewing key in the mock).
    pub fn view<'a>(&'a self, addr: &'a str) -> AddrView<'a> {
        AddrView { chain: self, addr }
    }

    /// Full dump for observers and `zbond-verify` (stands in for "scan the chain with the IVK").
    pub fn to_json(&self) -> J {
        json!({
            "tip": self.tip,
            "txs": self.txs.iter().map(|t| json!({
                "txid": hex32(&t.txid),
                "height": t.height,
                "spends": t.spends.iter().map(hex32).collect::<Vec<_>>(),
                "outs": t.outs.iter().map(|o| json!({
                    "addr": o.addr, "value": o.value, "memo_hash": opt_hex32(&o.memo_hash), "nullifier": hex32(&o.nullifier),
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        })
    }

    pub fn from_json(j: &J) -> Result<MockZcash, String> {
        let mut z = MockZcash::new(j["tip"].as_u64().ok_or("tip")?);
        for t in j["txs"].as_array().ok_or("txs")? {
            let spends: Vec<[u8; 32]> = t["spends"]
                .as_array()
                .ok_or("spends")?
                .iter()
                .map(|s| parse_hex32(s.as_str().unwrap_or("")))
                .collect::<Result<_, _>>()?;
            let mut outs = vec![];
            for o in t["outs"].as_array().ok_or("outs")? {
                outs.push(MockOut {
                    addr: o["addr"].as_str().ok_or("addr")?.to_string(),
                    value: o["value"].as_u64().ok_or("value")?,
                    memo_hash: match &o["memo_hash"] {
                        J::Null => None,
                        v => Some(parse_hex32(v.as_str().ok_or("memo")?)?),
                    },
                    nullifier: parse_hex32(o["nullifier"].as_str().ok_or("nf")?)?,
                });
            }
            for s in &spends {
                z.spent.insert(*s);
            }
            z.txs.push(MockTx {
                txid: parse_hex32(t["txid"].as_str().ok_or("txid")?)?,
                height: t["height"].as_u64().ok_or("height")?,
                spends,
                outs,
            });
        }
        z.counter = z.txs.len() as u64;
        Ok(z)
    }
}

/// [`TreasuryView`] over one address of the mock chain.
pub struct AddrView<'a> {
    chain: &'a MockZcash,
    addr: &'a str,
}

impl TreasuryView for AddrView<'_> {
    fn tip(&self) -> Result<u64, ViewError> {
        Ok(self.chain.tip)
    }
    fn min_conf(&self) -> u64 {
        0
    }
    fn outputs(&self, from: u64, to: u64) -> Result<Vec<Observed>, ViewError> {
        if to > self.chain.tip {
            return Err(ViewError::NotReady);
        }
        Ok(self
            .chain
            .observed(self.addr)
            .into_iter()
            .filter(|o| o.height >= from && o.height <= to)
            .collect())
    }
    fn is_spent(&self, nf: &[u8; 32]) -> Result<bool, ViewError> {
        Ok(self.chain.spent.contains(nf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_tip_is_journaled_once() {
        let dir = std::env::temp_dir().join(format!("zbond-mockzc-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("zc.jsonl");
        let mut z = MockZcash::open(&p, 1_000).unwrap();
        assert_eq!(z.start_at(807), Ok(true));
        z.exec(Op::Mine(3)).unwrap();
        // readers open with the default start and get the mirrored height from the journal
        let mut z2 = MockZcash::open(&p, 1_000).unwrap();
        assert_eq!(z2.tip, 810);
        // a restart keeps the journal's own start
        assert_eq!(z2.start_at(5), Ok(false));
        assert_eq!(z2.tip, 810);
        // start is only valid as the first entry
        let mut z3 = MockZcash::new(1);
        z3.exec(Op::Pay(OutReq {
            addr: "T".into(),
            value: 1,
            memo_hash: None,
        }))
        .unwrap();
        assert!(z3.exec(Op::Start(9)).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn journal_replay_is_identical() {
        let dir = std::env::temp_dir().join(format!("zbond-mockzc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("zc.jsonl");
        let mut z = MockZcash::open(&p, 100).unwrap();
        z.exec(Op::Pay(OutReq {
            addr: "T".into(),
            value: 50_000,
            memo_hash: Some([1; 32]),
        }))
        .unwrap();
        z.exec(Op::Mine(2)).unwrap();
        let tx = z
            .exec(Op::Spend {
                from: "T".into(),
                outs: vec![OutReq {
                    addr: "R".into(),
                    value: 10_000,
                    memo_hash: Some([2; 32]),
                }],
                change_memo: Some([3; 32]),
            })
            .unwrap()
            .unwrap();
        assert_eq!(tx.outs[1].value, 50_000 - 10_000 - MOCK_FEE);
        assert_eq!(z.balance("T"), 39_000);
        let z2 = MockZcash::open(&p, 100).unwrap();
        assert_eq!(z2.to_json(), z.to_json());
        let z3 = MockZcash::from_json(&z.to_json()).unwrap();
        assert_eq!(z3.to_json(), z.to_json());
        assert!(MockZcash::from_json(&z.to_json())
            .unwrap()
            .exec(Op::Spend {
                from: "T".into(),
                outs: vec![OutReq {
                    addr: "R".into(),
                    value: 1 << 40,
                    memo_hash: None
                }],
                change_memo: None
            })
            .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
