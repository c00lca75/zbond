//! lightwalletd protobuf (`cash.z.wallet.sdk.rpc.CompactBlock`, ZIP-307) → the escrow layer's compact types.
//!
//! Strict: every hash/txid/field must have its exact length, compact ciphertext exactly 52 bytes, the page
//! must be exactly the heights asked for in order, and `prev_hash` must link consecutive blocks. Anything else
//! is [`Error::Malformed`] — the caller does not scan a partial or inconsistent page.
//!
//! **One layer `CompactBlock` per transaction.** `zbond_zcash_tx::scan::Scanner` numbers `action_idx` by the
//! position of the action in `CompactBlock::ironwood_actions` and then uses that index inside the *transaction's*
//! Ironwood bundle to decrypt the memo (`parse_and_decrypt_memo`). With several transactions per block the two
//! differ. Emitting one `CompactBlock` per transaction (same height) makes the index transaction-local, which is
//! also what the forum's `zk = txid ‖ LE16(action_idx)` means. Heights without Ironwood actions still yield one
//! empty block, so "every height present" holds for the layer.

use zbond_zcash_tx::chain::{CompactBlock, RawCompactAction};
use zcash_client_backend::proto::compact_formats as pb;

use crate::Error;

/// One compact transaction with its shielded actions (both pools; the forum counts Ironwood only).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TxData {
    pub index: u64,
    pub txid: [u8; 32],
    pub ironwood: Vec<RawCompactAction>,
    /// Orchard-pool actions: not counted by the forum (new payments to Orchard receivers land in Ironwood
    /// after NU6.3); kept for nullifiers and diagnostics.
    pub orchard: Vec<RawCompactAction>,
}

/// One validated compact block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockData {
    pub height: u64,
    pub hash: [u8; 32],
    pub prev_hash: [u8; 32],
    pub txs: Vec<TxData>,
    /// `chainMetadata.ironwoodCommitmentTreeSize`: Ironwood note commitment tree size at the END of this block,
    /// when the server reports it (used to check the witness built from compact blocks).
    pub ironwood_tree_size: Option<u32>,
}

fn arr32(b: &[u8], what: &str) -> Result<[u8; 32], Error> {
    b.try_into()
        .map_err(|_| Error::Malformed(format!("{what}: {} bytes, expected 32", b.len())))
}

fn action(txid: [u8; 32], a: &pb::CompactOrchardAction) -> Result<RawCompactAction, Error> {
    Ok(RawCompactAction {
        txid,
        nullifier: arr32(&a.nullifier, "nullifier")?,
        cmx: arr32(&a.cmx, "cmx")?,
        ephemeral_key: arr32(&a.ephemeral_key, "ephemeralKey")?,
        enc_ciphertext: a.ciphertext.as_slice().try_into().map_err(|_| {
            Error::Malformed(format!(
                "compact ciphertext: {} bytes, expected 52",
                a.ciphertext.len()
            ))
        })?,
    })
}

impl BlockData {
    pub fn from_proto(b: &pb::CompactBlock) -> Result<Self, Error> {
        let mut txs = Vec::with_capacity(b.vtx.len());
        let mut last_index = None;
        for t in &b.vtx {
            if last_index.is_some_and(|l| t.index <= l) {
                return Err(Error::Malformed(format!(
                    "block {}: tx indices not ascending",
                    b.height
                )));
            }
            last_index = Some(t.index);
            let txid = arr32(&t.txid, "txid")?;
            txs.push(TxData {
                index: t.index,
                txid,
                ironwood: t
                    .ironwood_actions
                    .iter()
                    .map(|a| action(txid, a))
                    .collect::<Result<_, _>>()?,
                orchard: t
                    .actions
                    .iter()
                    .map(|a| action(txid, a))
                    .collect::<Result<_, _>>()?,
            });
        }
        Ok(BlockData {
            height: b.height,
            hash: arr32(&b.hash, "block hash")?,
            prev_hash: arr32(&b.prev_hash, "prev_hash")?,
            txs,
            ironwood_tree_size: b
                .chain_metadata
                .as_ref()
                .map(|m| m.ironwood_commitment_tree_size),
        })
    }

    /// Layer blocks: one per transaction with Ironwood actions; one empty block if there is none.
    pub fn to_layer(&self) -> Vec<CompactBlock> {
        let mut out: Vec<CompactBlock> = self
            .txs
            .iter()
            .filter(|t| !t.ironwood.is_empty())
            .map(|t| CompactBlock {
                height: self.height,
                ironwood_actions: t.ironwood.clone(),
                branch_hash: self.hash,
            })
            .collect();
        if out.is_empty() {
            out.push(CompactBlock {
                height: self.height,
                ironwood_actions: vec![],
                branch_hash: self.hash,
            });
        }
        out
    }

    /// Every nullifier revealed in this block (Orchard and Ironwood actions).
    pub fn nullifiers(&self) -> impl Iterator<Item = [u8; 32]> + '_ {
        self.txs.iter().flat_map(|t| {
            t.ironwood
                .iter()
                .chain(t.orchard.iter())
                .map(|a| a.nullifier)
        })
    }

    /// The Ironwood action `idx` of transaction `txid`.
    pub fn ironwood_action(&self, txid: &[u8; 32], idx: u16) -> Option<&RawCompactAction> {
        self.txs
            .iter()
            .find(|t| &t.txid == txid)
            .and_then(|t| t.ironwood.get(usize::from(idx)))
    }
}

/// Converts and checks a page: exactly heights `from..=to`, in order, `prev_hash` linked.
pub fn page_from_proto(
    from: u64,
    to: u64,
    blocks: &[pb::CompactBlock],
) -> Result<Vec<BlockData>, Error> {
    let want = to
        .checked_sub(from)
        .and_then(|d| d.checked_add(1))
        .ok_or_else(|| Error::Malformed("empty range".into()))?;
    if blocks.len() as u64 != want {
        return Err(Error::Malformed(format!(
            "asked {want} blocks {from}..={to}, got {}",
            blocks.len()
        )));
    }
    let mut out: Vec<BlockData> = Vec::with_capacity(blocks.len());
    for (i, b) in blocks.iter().enumerate() {
        let h = from + i as u64;
        if b.height != h {
            return Err(Error::Malformed(format!(
                "expected height {h}, got {}",
                b.height
            )));
        }
        let d = BlockData::from_proto(b)?;
        if let Some(prev) = out.last() {
            if d.prev_hash != prev.hash {
                return Err(Error::Malformed(format!(
                    "block {h}: prev_hash does not link to block {} (reorg mid-page?)",
                    h - 1
                )));
            }
        }
        out.push(d);
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use prost::Message;

    pub fn pb_action(seed: u8) -> pb::CompactOrchardAction {
        pb::CompactOrchardAction {
            nullifier: vec![seed; 32],
            cmx: vec![seed ^ 1; 32],
            ephemeral_key: vec![seed ^ 2; 32],
            ciphertext: vec![seed ^ 3; 52],
        }
    }

    pub fn pb_block(height: u64, prev: [u8; 32], txs: Vec<pb::CompactTx>) -> pb::CompactBlock {
        let mut hash = [0u8; 32];
        hash[..8].copy_from_slice(&height.to_le_bytes());
        hash[31] = 0xB1;
        pb::CompactBlock {
            height,
            hash: hash.to_vec(),
            prev_hash: prev.to_vec(),
            vtx: txs,
            ..Default::default()
        }
    }

    pub fn pb_tx(
        index: u64,
        txid: u8,
        ironwood: Vec<pb::CompactOrchardAction>,
        orchard: Vec<pb::CompactOrchardAction>,
    ) -> pb::CompactTx {
        pb::CompactTx {
            index,
            txid: vec![txid; 32],
            ironwood_actions: ironwood,
            actions: orchard,
            ..Default::default()
        }
    }

    /// Fixture bytes as they come off the wire → decode → convert.
    #[test]
    fn wire_bytes_to_layer_blocks() {
        let b = pb_block(
            4_700_000,
            [9; 32],
            vec![
                pb_tx(0, 0x10, vec![], vec![]),
                pb_tx(
                    3,
                    0x11,
                    vec![pb_action(1), pb_action(2)],
                    vec![pb_action(7)],
                ),
                pb_tx(5, 0x12, vec![pb_action(3)], vec![]),
            ],
        );
        let bytes = b.encode_to_vec();
        let decoded = pb::CompactBlock::decode(bytes.as_slice()).unwrap();
        let d = BlockData::from_proto(&decoded).unwrap();
        assert_eq!(d.height, 4_700_000);
        assert_eq!(d.prev_hash, [9; 32]);
        assert_eq!(d.txs.len(), 3);
        assert_eq!(d.txs[1].ironwood[1].nullifier, [2; 32]);
        assert_eq!(d.txs[1].ironwood[1].enc_ciphertext, [2 ^ 3; 52]);
        assert_eq!(d.txs[1].ironwood[1].txid, [0x11; 32]);
        let layer = d.to_layer();
        // one per tx with Ironwood actions → tx-local action indices for the escrow scanner
        assert_eq!(layer.len(), 2);
        assert_eq!(layer[0].ironwood_actions.len(), 2);
        assert_eq!(layer[1].ironwood_actions[0].txid, [0x12; 32]);
        assert!(layer
            .iter()
            .all(|l| l.height == 4_700_000 && l.branch_hash == d.hash));
        assert_eq!(
            d.nullifiers().count(),
            4,
            "Orchard nullifiers are indexed too"
        );
        assert_eq!(
            d.ironwood_action(&[0x12; 32], 0).unwrap().nullifier,
            [3; 32]
        );
        assert!(d.ironwood_action(&[0x12; 32], 1).is_none());
        // empty block still present for the layer
        let e = BlockData::from_proto(&pb_block(5, [0; 32], vec![])).unwrap();
        assert_eq!(e.to_layer().len(), 1);
    }

    #[test]
    fn malformed_fields_rejected() {
        let mut a = pb_action(1);
        a.ciphertext.push(0); // 53 bytes
        assert!(
            BlockData::from_proto(&pb_block(1, [0; 32], vec![pb_tx(0, 1, vec![a], vec![])]))
                .is_err()
        );
        let mut a = pb_action(1);
        a.cmx.pop();
        assert!(
            BlockData::from_proto(&pb_block(1, [0; 32], vec![pb_tx(0, 1, vec![], vec![a])]))
                .is_err()
        );
        let mut t = pb_tx(0, 1, vec![], vec![]);
        t.txid = vec![1; 31];
        assert!(BlockData::from_proto(&pb_block(1, [0; 32], vec![t])).is_err());
        let mut b = pb_block(1, [0; 32], vec![]);
        b.hash.clear();
        assert!(BlockData::from_proto(&b).is_err());
        // duplicate / descending tx index
        assert!(BlockData::from_proto(&pb_block(
            1,
            [0; 32],
            vec![pb_tx(2, 1, vec![], vec![]), pb_tx(2, 2, vec![], vec![])]
        ))
        .is_err());
    }

    #[test]
    fn page_checks() {
        let b1 = pb_block(10, [0; 32], vec![]);
        let h1: [u8; 32] = b1.hash.clone().try_into().unwrap();
        let b2 = pb_block(11, h1, vec![]);
        assert_eq!(
            page_from_proto(10, 11, &[b1.clone(), b2.clone()])
                .unwrap()
                .len(),
            2
        );
        assert!(
            page_from_proto(10, 12, &[b1.clone(), b2.clone()]).is_err(),
            "short page"
        );
        assert!(
            page_from_proto(10, 11, &[b2.clone(), b1.clone()]).is_err(),
            "out of order"
        );
        let forked = pb_block(11, [7; 32], vec![]);
        assert!(
            page_from_proto(10, 11, &[b1, forked]).is_err(),
            "prev_hash must link"
        );
        assert!(page_from_proto(11, 10, &[]).is_err());
    }
}
