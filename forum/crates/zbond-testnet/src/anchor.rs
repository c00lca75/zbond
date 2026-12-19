//! Anchors of the devnet log in real Zcash (STF-50G §10 p. 4): the **anchor wallet** and the verifier's scan.
//!
//! The anchor wallet is a single-key wallet ([`crate::wallet::MemberWallet`], regtest/testnet only). Its UFVK is
//! fixed in the devnet genesis (`Genesis.treasury.anchor_ivk`, see the spec's §10 p. 4 addition), so anyone can scan
//! it. An anchor is a 0-zat Ironwood output to the wallet's own external address 0 with the binary memo
//! `H("ZKF_Anchor_v1", chain_id ‖ LE64(height) ‖ block_hash ‖ state_root) ‖ 0^480` (only a hash: invariant 9).
//!
//! **Authentication.** The anchor address is public, so anybody can pay it with any memo. An output counts as an
//! anchor only if its transaction is **authored by the anchor wallet**: one of its Ironwood actions reveals the
//! nullifier of a note of that wallet (computable only with the FVK's `nk`; spending needs the spending key). Outputs
//! to the address in other transactions are reported as unauthenticated and ignored. An output to any other
//! address is not seen at all (the external IVK does not decrypt it).
//!
//! The scan needs every note of the anchor wallet from the scan start on (their nullifiers), so the wallet must be
//! funded at or after the scan start (the treasury birthday in `zbond-verify`).

use std::collections::HashSet;

use orchard::keys::{FullViewingKey, PreparedIncomingViewingKey, Scope};
use orchard::note_encryption::IronwoodDomain;
use zcash_keys::keys::UnifiedFullViewingKey;
use zcash_note_encryption::try_note_decryption;

use crate::convert::BlockData;
use crate::lwd::{parse_tx, LightwalletdSource};
use crate::network::ZNet;
use crate::spend::{decrypt_owned, notes_in};
use crate::Error;

/// UFVK (ZIP-316, Orchard component only) of an anchor wallet's FVK on `net`; checked by decoding it back.
pub fn encode_ufvk(net: &ZNet, fvk: &FullViewingKey) -> Result<String, Error> {
    let s = UnifiedFullViewingKey::from_orchard_fvk(fvk.clone())
        .map_err(|e| Error::Keys(format!("UFVK: {e:?}")))?
        .encode(net)
        .map_err(|e| Error::Keys(format!("UFVK encode: {e:?}")))?;
    if crate::treasury::fvk_from_ufvk(net, &s)?.to_bytes() != fvk.to_bytes() {
        return Err(Error::Keys("UFVK round trip differs".into()));
    }
    Ok(s)
}

/// Anchor wallet FVK from the genesis string (a UFVK of `net`; any other network, mainnet included, is refused).
pub fn decode_ufvk(net: &ZNet, s: &str) -> Result<FullViewingKey, Error> {
    crate::treasury::fvk_from_ufvk(net, s)
}

/// One output to the anchor address found by the scan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Zcash height of the block that mined the transaction.
    pub height: u64,
    pub txid: [u8; 32],
    /// Transaction-local Ironwood action index.
    pub action_idx: u16,
    pub value: u64,
    /// The transaction spends a note of the anchor wallet (see the module note).
    pub authored: bool,
    /// Full 512-byte memo (authored outputs only; `None` for unauthenticated ones or an unparsable transaction).
    pub memo: Option<[u8; 512]>,
}

/// Pure part of the scan: outputs to the external address of `fvk` in `blocks`, with the authorship flag.
/// `blocks` must start at or before the first funding of the wallet (nullifiers of all its notes are needed).
pub fn scan_blocks(fvk: &FullViewingKey, blocks: &[BlockData]) -> Vec<Found> {
    let own_nfs: HashSet<[u8; 32]> = notes_in(fvk, blocks)
        .into_iter()
        .map(|n| n.nullifier)
        .collect();
    let mut out = vec![];
    for b in blocks {
        for t in &b.txs {
            let authored = t.ironwood.iter().any(|a| own_nfs.contains(&a.nullifier));
            for (i, a) in t.ironwood.iter().enumerate() {
                if let Some((note, Scope::External)) = decrypt_owned(fvk, a) {
                    out.push(Found {
                        height: b.height,
                        txid: t.txid,
                        action_idx: i as u16,
                        value: note.value().inner(),
                        authored,
                        memo: None,
                    });
                }
            }
        }
    }
    out
}

/// Full memo of Ironwood action `idx` of the raw transaction, decrypted with the external IVK of `fvk`.
pub fn full_memo(fvk: &FullViewingKey, raw: &[u8], idx: u16) -> Result<[u8; 512], Error> {
    let tx = parse_tx(raw)?;
    let bundle = tx
        .ironwood_bundle()
        .ok_or_else(|| Error::Malformed("no Ironwood bundle".into()))?;
    let action = bundle
        .actions()
        .get(usize::from(idx))
        .ok_or_else(|| Error::Malformed("action index out of range".into()))?;
    let ivk = PreparedIncomingViewingKey::new(&fvk.to_ivk(Scope::External));
    try_note_decryption(&IronwoodDomain::for_action(action), &ivk, action)
        .map(|(_, _, m)| m)
        .ok_or_else(|| Error::Malformed("full action does not decrypt".into()))
}

/// Scans `from ..= tip` through `src` for outputs to the anchor address; fetches the memo of authored ones.
/// Returns the outputs and the tip the scan ran to.
pub fn scan(
    src: &LightwalletdSource,
    fvk: &FullViewingKey,
    from: u64,
) -> Result<(Vec<Found>, u64), Error> {
    let (tip, _) = src.latest()?;
    if from > tip {
        return Ok((vec![], tip));
    }
    let blocks = src.blocks(from, tip)?;
    let mut found = scan_blocks(fvk, &blocks);
    for f in found.iter_mut().filter(|f| f.authored) {
        f.memo = match src.raw_transaction(&f.txid) {
            Ok(raw) => Some(full_memo(fvk, &raw, f.action_idx)?),
            Err(Error::UnsupportedBranch(_)) => None,
            Err(e) => return Err(e),
        };
    }
    Ok((found, tip))
}

#[cfg(test)]
mod tests {
    use super::*;
    use orchard::keys::SpendingKey;
    use orchard::note::{Note, NoteVersion, RandomSeed, Rho};
    use orchard::note_encryption::IronwoodNoteEncryption;
    use orchard::value::NoteValue;
    use zcash_client_backend::proto::compact_formats as pb;
    use zcash_note_encryption::Domain as _;

    /// An Ironwood output to `to` (external address 0 of that FVK) whose action spends nullifier `spent`.
    fn action(
        to: &FullViewingKey,
        value: u64,
        spent: [u8; 32],
        memo: [u8; 512],
    ) -> pb::CompactOrchardAction {
        let recipient = to.address_at(0u32, Scope::External);
        let rho = Rho::from_bytes(&spent).unwrap();
        let rseed = RandomSeed::from_bytes([0x5A; 32], &rho).unwrap();
        let note = Note::from_parts(
            recipient,
            NoteValue::from_raw(value),
            rho,
            rseed,
            NoteVersion::V3,
        )
        .unwrap();
        let cmx = orchard::note::ExtractedNoteCommitment::from(note.commitment());
        let enc = IronwoodNoteEncryption::new(None, note, memo);
        let epk = IronwoodDomain::epk_bytes(enc.epk());
        let ct = enc.encrypt_note_plaintext();
        pb::CompactOrchardAction {
            nullifier: spent.to_vec(),
            cmx: cmx.to_bytes().to_vec(),
            ephemeral_key: epk.0.to_vec(),
            ciphertext: ct.0[..52].to_vec(),
        }
    }

    fn block(h: u64, txs: Vec<(u8, Vec<pb::CompactOrchardAction>)>) -> BlockData {
        let vtx = txs
            .into_iter()
            .enumerate()
            .map(|(i, (id, a))| pb::CompactTx {
                index: i as u64 + 1,
                txid: vec![id; 32],
                ironwood_actions: a,
                ..Default::default()
            })
            .collect();
        BlockData::from_proto(&pb::CompactBlock {
            height: h,
            hash: vec![h as u8; 32],
            prev_hash: vec![h as u8 - 1; 32],
            vtx,
            ..Default::default()
        })
        .unwrap()
    }

    fn rho(b: u8) -> [u8; 32] {
        let mut r = [0u8; 32];
        r[0] = b;
        r
    }

    /// Funding → an authored anchor; a stranger's payment to the anchor address (unauthenticated); an anchor-shaped
    /// output to a foreign address (invisible).
    #[test]
    fn authorship_and_foreign_addresses() {
        let anchor = FullViewingKey::from(&SpendingKey::from_bytes([7; 32]).unwrap());
        let foreign = FullViewingKey::from(&SpendingKey::from_bytes([8; 32]).unwrap());
        let mut m = [0u8; 512];
        m[..32].copy_from_slice(&[0xAA; 32]);
        // h=10: funding of the anchor wallet by someone else
        let b10 = block(
            10,
            vec![(0x10, vec![action(&anchor, 50_000, rho(1), [0; 512])])],
        );
        let funding_nf = notes_in(&anchor, std::slice::from_ref(&b10))[0].nullifier;
        // h=11: the anchor wallet spends its note → anchor output (authored); also an anchor memo to a foreign address
        let b11 = block(
            11,
            vec![
                (0x11, vec![action(&anchor, 0, funding_nf, m)]),
                (0x12, vec![action(&foreign, 0, rho(2), m)]),
            ],
        );
        // h=12: a stranger pays the anchor address with the same memo (does not spend an anchor-wallet note)
        let b12 = block(12, vec![(0x13, vec![action(&anchor, 0, rho(3), m)])]);
        let f = scan_blocks(&anchor, &[b10, b11, b12]);
        assert_eq!(
            f.len(),
            3,
            "funding, authored anchor, stranger's output; the foreign-address one is not seen"
        );
        assert!(!f[0].authored && f[0].value == 50_000 && f[0].height == 10);
        assert!(f[1].authored && f[1].txid == [0x11; 32] && f[1].value == 0);
        assert!(
            !f[2].authored && f[2].txid == [0x13; 32],
            "anyone can pay the public address: not an anchor"
        );
        assert!(f.iter().all(|x| x.txid != [0x12; 32]));
    }

    #[test]
    fn ufvk_round_trip_and_network() {
        let fvk = FullViewingKey::from(&SpendingKey::from_bytes([7; 32]).unwrap());
        let net = crate::network::ZNet::Regtest(crate::network::regtest_default());
        let s = encode_ufvk(&net, &fvk).unwrap();
        assert!(s.starts_with(net.ufvk_prefix()));
        assert_eq!(decode_ufvk(&net, &s).unwrap().to_bytes(), fvk.to_bytes());
        assert!(decode_ufvk(&crate::network::ZNet::Test, &s).is_err());
        assert!(decode_ufvk(&net, "uivk1-zbond-devnet-anchors-MOCK").is_err());
    }
}
