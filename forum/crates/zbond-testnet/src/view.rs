//! The devnet's treasury view on the real testnet: `EscrowView<LightwalletdSource>` (escrow scanner, memo from
//! the full transaction) with one correction, plus a detailed scan for the CLI.
//!
//! **Correction — note nullifier.** `zbond_zcash_tx::scan::Scanner` reports `ConfirmedPayment.nullifier` = the
//! nullifier field of the compact *action*, i.e. the nullifier of the note that action **spends** (for a fresh
//! output it equals `ρ` of the new note). The nullifier of the **received** note is `DeriveNullifier(nk, ρ, ψ, cm)`
//! and needs the FVK's `nk`, which the IVK-only scanner does not have. With a real chain, `is_spent(action nf)`
//! is true at once (that nullifier is revealed by the very action that paid the treasury), so the node would mark
//! every deposit `zc_spent` in the next block. [`TestnetView`] re-decrypts the same compact action with the
//! treasury FVK and replaces the nullifier by `note.nullifier(fvk)`. Reported to the escrow team (finding for
//! `scan.rs`); `escrow-sdk/` is not modified here.

use orchard::keys::{FullViewingKey, PreparedIncomingViewingKey, Scope};
use orchard::note_encryption::{CompactAction, IronwoodDomain, OrchardDomain};
use zbond_gov_zcash::escrow::EscrowView;
use zbond_gov_zcash::{Observed, TreasuryView, ViewError};
use zbond_zcash_tx::chain::RawCompactAction;
use zbond_zcash_tx::keys::Ivk;
use zbond_zcash_tx::scan::Scanner;
use zcash_note_encryption::{try_compact_note_decryption, try_note_decryption, EphemeralKeyBytes};

use crate::lwd::{LightwalletdSource, LwdConfig};
use crate::memo::{classify, MemoClass};
use crate::treasury::TreasuryPublic;
use crate::Error;

/// `TreasuryView` of the devnet on the Zcash testnet.
pub struct TestnetView {
    pub inner: EscrowView<LightwalletdSource>,
    fvk: FullViewingKey,
    pub birthday: u64,
}

fn compact(a: &RawCompactAction) -> Option<CompactAction> {
    let nf = Option::from(orchard::note::Nullifier::from_bytes(&a.nullifier))?;
    let cmx = Option::from(orchard::note::ExtractedNoteCommitment::from_bytes(&a.cmx))?;
    Some(CompactAction::from_parts(
        nf,
        cmx,
        EphemeralKeyBytes(a.ephemeral_key),
        a.enc_ciphertext,
    ))
}

/// Trial-decrypts a compact Ironwood action with `fvk` (external scope) → `(value, note nullifier)`.
pub fn decrypt_ironwood(fvk: &FullViewingKey, a: &RawCompactAction) -> Option<(u64, [u8; 32])> {
    let action = compact(a)?;
    let ivk = PreparedIncomingViewingKey::new(&fvk.to_ivk(Scope::External));
    let (note, _) =
        try_compact_note_decryption(&IronwoodDomain::for_compact_action(&action), &ivk, &action)?;
    Some((note.value().inner(), note.nullifier(fvk).to_bytes()))
}

/// Same for the Orchard pool (diagnostics only: the forum counts Ironwood).
pub fn decrypt_orchard(fvk: &FullViewingKey, a: &RawCompactAction) -> Option<u64> {
    let action = compact(a)?;
    let ivk = PreparedIncomingViewingKey::new(&fvk.to_ivk(Scope::External));
    try_compact_note_decryption(&OrchardDomain::for_compact_action(&action), &ivk, &action)
        .map(|(n, _)| n.value().inner())
}

impl TestnetView {
    /// Connects to lightwalletd (testnet gate), scans with the treasury's IVK from `public`, confirmations `conf`.
    pub fn connect(cfg: &LwdConfig, public: &TreasuryPublic, conf: u64) -> Result<Self, Error> {
        if cfg.net != public.net {
            return Err(Error::Network(format!(
                "treasury is for {:?}, the source for {:?}",
                public.net.name(),
                cfg.net.name()
            )));
        }
        let fvk = public.fvk()?;
        let mut src = LightwalletdSource::connect(cfg)?;
        src.nf_conf = conf;
        src.set_nullifier_floor(public.birthday);
        Ok(TestnetView {
            inner: EscrowView {
                scanner: Scanner::new(Ivk::from_fvk(&fvk)),
                source: src,
                conf,
            },
            fvk,
            birthday: public.birthday,
        })
    }

    pub fn source(&self) -> &LightwalletdSource {
        &self.inner.source
    }

    fn err(&self, e: ViewError) -> ViewError {
        match (e, self.source().take_last_error()) {
            (ViewError::NotReady, Some(m)) => ViewError::Source(m),
            (e, _) => e,
        }
    }

    /// Nullifier of the received note behind `o` (see the module note).
    pub fn note_nullifier(&self, o: &Observed) -> Result<[u8; 32], Error> {
        let a = self
            .source()
            .compact_action(o.height, &o.txid, o.action_idx)?;
        if a.nullifier != o.nullifier {
            return Err(Error::Malformed(
                "scanner output does not match the compact action".into(),
            ));
        }
        let (value, nf) = decrypt_ironwood(&self.fvk, &a).ok_or_else(|| {
            Error::Malformed("treasury FVK does not decrypt the scanner's output".into())
        })?;
        if value != o.value {
            return Err(Error::Malformed(
                "value differs between IVK and FVK decryption".into(),
            ));
        }
        Ok(nf)
    }

    /// Detailed scan of `from..=to` for the CLI (no confirmation filter; the caller shows confirmations).
    pub fn scan_detailed(&self, from: u64, to: u64) -> Result<Vec<Received>, Error> {
        let src = self.source();
        let ps = self
            .inner
            .scanner
            .scan_confirmed(src, from, to, 0)
            .map_err(|e| {
                Error::Other(format!(
                    "{e}: {}",
                    src.take_last_error().unwrap_or_default()
                ))
            })?;
        let mut out = vec![];
        for p in ps {
            let o = Observed {
                txid: p.txid,
                action_idx: p.action_idx,
                height: p.height,
                value: p.value,
                memo_hash: p.memo_hash.map(|m| m.0),
                nullifier: p.nullifier,
            };
            let nf = self.note_nullifier(&o)?;
            let memo = match self.full_memo_at(&p.txid, p.action_idx, p.height) {
                Ok(m) => Some(classify(&m)),
                Err(Error::UnsupportedBranch(_)) => None,
                Err(e) => return Err(e),
            };
            out.push(Received {
                pool: "ironwood",
                height: p.height,
                txid: p.txid,
                action_idx: p.action_idx,
                value: p.value,
                memo,
                layer_memo_hash: o.memo_hash,
                nullifier: Some(nf),
            });
        }
        // Orchard pool: diagnostic only (not counted by the forum)
        for b in src.blocks(from, to)? {
            for t in &b.txs {
                for (i, a) in t.orchard.iter().enumerate() {
                    if let Some(v) = decrypt_orchard(&self.fvk, a) {
                        out.push(Received {
                            pool: "orchard",
                            height: b.height,
                            txid: t.txid,
                            action_idx: i as u16,
                            value: v,
                            memo: None,
                            layer_memo_hash: None,
                            nullifier: None,
                        });
                    }
                }
            }
        }
        out.sort_by_key(|r| (r.height, r.txid, r.action_idx));
        Ok(out)
    }

    /// Full memo of the Ironwood action `idx` of `txid` (`GetTransaction` + full decryption with the IVK).
    pub fn full_memo(&self, txid: &[u8; 32], idx: u16) -> Result<[u8; 512], Error> {
        self.memo_of(&self.source().raw_transaction(txid)?, idx)
    }

    /// [`Self::full_memo`] of a transaction mined at `height`, fetched with its whole block (А-54.5).
    pub fn full_memo_at(&self, txid: &[u8; 32], idx: u16, height: u64) -> Result<[u8; 512], Error> {
        self.memo_of(&self.source().raw_transaction_at(txid, height)?, idx)
    }

    fn memo_of(&self, raw: &[u8], idx: u16) -> Result<[u8; 512], Error> {
        let tx = crate::lwd::parse_tx(raw)?;
        let bundle = tx
            .ironwood_bundle()
            .ok_or_else(|| Error::Malformed("no Ironwood bundle".into()))?;
        let action = bundle
            .actions()
            .get(usize::from(idx))
            .ok_or_else(|| Error::Malformed("action index out of range".into()))?;
        let ivk = PreparedIncomingViewingKey::new(&self.fvk.to_ivk(Scope::External));
        try_note_decryption(&IronwoodDomain::for_action(action), &ivk, action)
            .map(|(_, _, memo)| memo)
            .ok_or_else(|| Error::Malformed("full action does not decrypt".into()))
    }

    /// Is the note nullifier revealed on chain (index up to `tip − conf`)?
    pub fn spent(&self, nf: &[u8; 32]) -> Result<bool, Error> {
        self.source().is_nullifier_revealed(nf)
    }
}

/// One received note (CLI report).
#[derive(Clone, Debug)]
pub struct Received {
    pub pool: &'static str,
    pub height: u64,
    pub txid: [u8; 32],
    pub action_idx: u16,
    pub value: u64,
    /// Ironwood only (the forum's pool); `None` = memo unavailable (transaction under a branch the stack cannot parse).
    pub memo: Option<MemoClass>,
    /// What the escrow layer itself reports as memo hash (for comparison).
    pub layer_memo_hash: Option<[u8; 32]>,
    pub nullifier: Option<[u8; 32]>,
}

impl TreasuryView for TestnetView {
    fn tip(&self) -> Result<u64, ViewError> {
        let _ = self.source().take_last_error();
        self.inner.tip().map_err(|e| self.err(e))
    }
    fn min_conf(&self) -> u64 {
        self.inner.min_conf()
    }
    fn outputs(&self, from: u64, to: u64) -> Result<Vec<Observed>, ViewError> {
        let _ = self.source().take_last_error();
        let mut v = self.inner.outputs(from, to).map_err(|e| self.err(e))?;
        for o in &mut v {
            o.nullifier = self
                .note_nullifier(o)
                .map_err(|e| ViewError::Source(e.to_string()))?;
        }
        Ok(v)
    }
    fn is_spent(&self, nf: &[u8; 32]) -> Result<bool, ViewError> {
        let _ = self.source().take_last_error();
        self.inner.is_spent(nf).map_err(|e| self.err(e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use orchard::keys::SpendingKey;
    use orchard::note::{Note, NoteVersion, RandomSeed, Rho};
    use orchard::note_encryption::IronwoodNoteEncryption;
    use orchard::value::NoteValue;
    use prost::Message;
    use zbond_zcash_tx::chain::MockSource;
    use zcash_client_backend::proto::compact_formats as pb;
    use zcash_note_encryption::Domain as _;

    /// A real Ironwood V3 output to `fvk`, as lightwalletd would serve it (proto bytes).
    fn pb_payment(
        fvk: &FullViewingKey,
        value: u64,
        rho0: u8,
        memo: [u8; 512],
    ) -> pb::CompactOrchardAction {
        let recipient = fvk.address_at(0u32, Scope::External);
        let mut rb = [0u8; 32];
        rb[0] = rho0;
        let rho = Rho::from_bytes(&rb).unwrap();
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
        let enc = IronwoodNoteEncryption::new(Some(fvk.to_ovk(Scope::External)), note, memo);
        let epk = IronwoodDomain::epk_bytes(enc.epk());
        let ct = enc.encrypt_note_plaintext();
        pb::CompactOrchardAction {
            nullifier: rho.to_bytes().to_vec(),
            cmx: cmx.to_bytes().to_vec(),
            ephemeral_key: epk.0.to_vec(),
            ciphertext: ct.0[..52].to_vec(),
        }
    }

    /// Fixture bytes → conversion → escrow scanner: tx-local indices and the note-nullifier correction.
    #[test]
    fn proto_fixture_through_escrow_scanner() {
        let treasury = FullViewingKey::from(&SpendingKey::from_bytes([1; 32]).unwrap());
        let stranger = FullViewingKey::from(&SpendingKey::from_bytes([2; 32]).unwrap());
        let h = 4_700_000u64;
        let tx = |index: u64, txid: u8, acts: Vec<pb::CompactOrchardAction>| pb::CompactTx {
            index,
            txid: vec![txid; 32],
            ironwood_actions: acts,
            ..Default::default()
        };
        let block = pb::CompactBlock {
            height: h,
            hash: vec![0xB1; 32],
            prev_hash: vec![0xB0; 32],
            vtx: vec![
                tx(
                    1,
                    0x21,
                    vec![
                        pb_payment(&stranger, 5, 1, [0; 512]),
                        pb_payment(&stranger, 6, 2, [0; 512]),
                    ],
                ),
                tx(
                    2,
                    0x22,
                    vec![
                        pb_payment(&stranger, 7, 3, [0; 512]),
                        pb_payment(&treasury, 123_456, 4, [0; 512]),
                    ],
                ),
            ],
            ..Default::default()
        };
        let wire = block.encode_to_vec();
        let d = crate::convert::BlockData::from_proto(
            &pb::CompactBlock::decode(wire.as_slice()).unwrap(),
        )
        .unwrap();
        let mut src = MockSource::new();
        for b in d.to_layer() {
            // MockSource keys blocks by height; feed the treasury's tx block (the split is what LightwalletdSource returns)
            if b.ironwood_actions.iter().any(|a| a.txid == [0x22; 32]) {
                src.push_block(b);
            }
        }
        src.set_tip(h + 3);
        let ps = Scanner::new(Ivk::from_fvk(&treasury))
            .scan_confirmed(&src, h, h, 3)
            .unwrap();
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].txid, [0x22; 32]);
        assert_eq!(
            ps[0].action_idx, 1,
            "transaction-local index (block-wide it would be 3)"
        );
        assert_eq!(ps[0].value, 123_456);
        // the layer reports the action's (spent) nullifier = ρ of the new note …
        let mut rho = [0u8; 32];
        rho[0] = 4;
        assert_eq!(ps[0].nullifier, rho);
        // … the treasury note's own nullifier differs; TestnetView uses this one
        let a = d.ironwood_action(&[0x22; 32], 1).unwrap();
        let (v, nf) = decrypt_ironwood(&treasury, a).unwrap();
        assert_eq!(v, 123_456);
        assert_ne!(nf, rho);
        assert!(decrypt_ironwood(&stranger, a).is_none());
        assert!(
            decrypt_orchard(&treasury, a).is_none(),
            "Ironwood note does not open in the Orchard domain"
        );
    }
}
