//! Spending real Ironwood notes (step 2): find own notes, Merkle witness + anchor, PCZT build, Halo2 proof,
//! transaction extraction. Shared by the treasury payout (FROST 2-of-3, [`crate::frost_spend`]) and the
//! single-key member wallet ([`crate::wallet`]).
//!
//! **Witness and anchor.** The Ironwood note commitment tree is rebuilt locally from lightwalletd data:
//! `GetTreeState(h₀ − 1)` gives the tree frontier just before the first note to spend (height `h₀`); every
//! Ironwood `cmx` of the compact blocks `h₀ ..= H` is appended in block / transaction / action order, and an
//! incremental witness is started at each note being spent (checked: the leaf is that note's `cmx`). Checks:
//! - after each block the tree size equals the block's `chainMetadata.ironwoodCommitmentTreeSize` (when reported);
//! - the final root equals the root of `GetTreeState(H)` (the anchor is the chain's own tree root at `H`);
//! - every Merkle path recomputes that root from its note's `cmx`.
//!
//! A server that drops or reorders a commitment cannot make these agree; the PCZT Prover checks each witness
//! against the anchor once more, and zebrad checks the anchor against its own tree.
//!
//! Note selection: largest first until `amount + ZIP-317 fee` is covered; notes need `min_conf` confirmations and
//! an unrevealed nullifier (all Ironwood/Orchard nullifiers from the scan start to the tip are checked).

use std::sync::OnceLock;

use incrementalmerkletree::frontier::CommitmentTree;
use incrementalmerkletree::witness::IncrementalWitness;
use orchard::keys::{FullViewingKey, OutgoingViewingKey, PreparedIncomingViewingKey, Scope};
use orchard::note::{ExtractedNoteCommitment, Note};
use orchard::note_encryption::{CompactAction, IronwoodDomain};
use orchard::tree::{MerkleHashOrchard, MerklePath};
use orchard::Address;
use pczt::roles::creator::Creator;
use pczt::roles::io_finalizer::IoFinalizer;
use pczt::roles::prover::Prover;
use pczt::roles::tx_extractor::TransactionExtractor;
use pczt::Pczt;
use rand::RngCore;
use rand_chacha_010::rand_core::SeedableRng;
use rand_chacha_010::ChaCha20Rng;
use zbond_zcash_tx::chain::RawCompactAction;
use zcash_note_encryption::{try_compact_note_decryption, EphemeralKeyBytes};
use zcash_primitives::transaction::builder::{BuildConfig, Builder, BundlePadding, PcztResult};
use zcash_primitives::transaction::fees::zip317;
use zcash_protocol::consensus::BlockHeight;
use zcash_protocol::memo::MemoBytes;
use zcash_protocol::value::Zatoshis;

use crate::convert::BlockData;
use crate::lwd::LightwalletdSource;
use crate::network::ZNet;
use crate::Error;

/// Ironwood note commitment tree (Orchard-shaped, depth 32).
pub type Tree = CommitmentTree<MerkleHashOrchard, 32>;
pub type Witness = IncrementalWitness<MerkleHashOrchard, 32>;

/// Expiry delta of every spend built here (blocks after the target height). The treasury signers accept at most
/// 40 (`PolicyCtx::max_expiry_delta`, А-16.2).
pub const EXPIRY_DELTA: u32 = 20;

pub fn anchor_of(t: &Tree) -> orchard::Anchor {
    orchard::Anchor::from(t.root())
}

/// Fresh ChaCha20 (rand_core 0.10, as orchard/pczt want) seeded from the OS RNG.
pub fn rng() -> ChaCha20Rng {
    let mut seed = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut seed);
    ChaCha20Rng::from_seed(seed)
}

/// Halo2 proving key of the post-NU6.3 circuit (Orchard and Ironwood share it), built once per process.
pub fn proving_key() -> &'static orchard::circuit::ProvingKey {
    static PK: OnceLock<orchard::circuit::ProvingKey> = OnceLock::new();
    PK.get_or_init(|| {
        orchard::circuit::ProvingKey::build(
            orchard::bundle::BundleVersion::ironwood_v3().circuit_version(),
        )
    })
}

/// Verifying key of the same circuit (the Transaction Extractor verifies proof and signatures before output).
pub fn verifying_key() -> &'static orchard::circuit::VerifyingKey {
    static VK: OnceLock<orchard::circuit::VerifyingKey> = OnceLock::new();
    VK.get_or_init(|| {
        orchard::circuit::VerifyingKey::build(
            orchard::bundle::BundleVersion::ironwood_v3().circuit_version(),
        )
    })
}

/// An Ironwood note received by `fvk` (either scope).
#[derive(Clone, Debug)]
pub struct OwnedNote {
    pub height: u64,
    pub txid: [u8; 32],
    /// Index of the action inside the transaction's Ironwood bundle.
    pub action_idx: u16,
    pub note: Note,
    pub scope: Scope,
    pub cmx: [u8; 32],
    /// Nullifier of this note (`DeriveNullifier` with the FVK's `nk`).
    pub nullifier: [u8; 32],
}

impl OwnedNote {
    pub fn value(&self) -> u64 {
        self.note.value().inner()
    }

    pub fn note_scope(&self) -> Scope {
        self.scope
    }
}

fn compact(a: &RawCompactAction) -> Option<CompactAction> {
    let nf = Option::from(orchard::note::Nullifier::from_bytes(&a.nullifier))?;
    let cmx = Option::from(ExtractedNoteCommitment::from_bytes(&a.cmx))?;
    Some(CompactAction::from_parts(
        nf,
        cmx,
        EphemeralKeyBytes(a.ephemeral_key),
        a.enc_ciphertext,
    ))
}

/// Trial-decrypts one compact Ironwood action with both scopes of `fvk`.
pub fn decrypt_owned(fvk: &FullViewingKey, a: &RawCompactAction) -> Option<(Note, Scope)> {
    let action = compact(a)?;
    for scope in [Scope::External, Scope::Internal] {
        let ivk = PreparedIncomingViewingKey::new(&fvk.to_ivk(scope));
        if let Some((note, _)) =
            try_compact_note_decryption(&IronwoodDomain::for_compact_action(&action), &ivk, &action)
        {
            return Some((note, scope));
        }
    }
    None
}

/// Notes of `fvk` in `blocks` (both scopes; Ironwood only).
pub fn notes_in(fvk: &FullViewingKey, blocks: &[BlockData]) -> Vec<OwnedNote> {
    let mut out = vec![];
    for b in blocks {
        for t in &b.txs {
            for (i, a) in t.ironwood.iter().enumerate() {
                if let Some((note, scope)) = decrypt_owned(fvk, a) {
                    out.push(OwnedNote {
                        height: b.height,
                        txid: t.txid,
                        action_idx: i as u16,
                        nullifier: note.nullifier(fvk).to_bytes(),
                        cmx: a.cmx,
                        note,
                        scope,
                    });
                }
            }
        }
    }
    out
}

/// Unspent notes of `fvk` received in `from ..= tip − min_conf + 1` (at least `min_conf` confirmations), whose
/// nullifier is not revealed in any block `from ..= tip`.
pub fn unspent_notes(
    src: &LightwalletdSource,
    fvk: &FullViewingKey,
    from: u64,
    min_conf: u64,
) -> Result<(Vec<OwnedNote>, u64), Error> {
    let (tip, _) = src.latest()?;
    if from > tip {
        return Ok((vec![], tip));
    }
    let blocks = src.blocks(from, tip)?;
    let revealed: std::collections::HashSet<[u8; 32]> =
        blocks.iter().flat_map(|b| b.nullifiers()).collect();
    let last_ok = (tip + 1).saturating_sub(min_conf.max(1));
    let notes = notes_in(fvk, &blocks)
        .into_iter()
        .filter(|n| n.height <= last_ok && !revealed.contains(&n.nullifier))
        .collect();
    Ok((notes, tip))
}

/// Anchor + one Merkle path per spent note.
#[derive(Clone, Debug)]
pub struct Witnessed {
    pub anchor: orchard::Anchor,
    pub anchor_height: u64,
    pub paths: Vec<MerklePath>,
}

/// Merkle witnesses of `notes` at the end of block `anchor_height` (see the module note for the checks).
pub fn witness(
    src: &LightwalletdSource,
    notes: &[OwnedNote],
    anchor_height: u64,
) -> Result<Witnessed, Error> {
    let h0 = notes
        .iter()
        .map(|n| n.height)
        .min()
        .ok_or_else(|| Error::Other("no notes to witness".into()))?;
    if notes.iter().any(|n| n.height > anchor_height) {
        return Err(Error::Other("a note is above the anchor height".into()));
    }
    let mut tree: Tree = if h0 > 1 {
        src.ironwood_tree(h0 - 1)?.0
    } else {
        Tree::empty()
    };
    let blocks = src.blocks(h0, anchor_height)?;
    let mut ws: Vec<Option<Witness>> = vec![None; notes.len()];
    for b in &blocks {
        for t in &b.txs {
            for (i, a) in t.ironwood.iter().enumerate() {
                let cmx = Option::<ExtractedNoteCommitment>::from(
                    ExtractedNoteCommitment::from_bytes(&a.cmx),
                )
                .ok_or_else(|| {
                    Error::Malformed(format!("block {}: non-canonical cmx", b.height))
                })?;
                let leaf = MerkleHashOrchard::from_cmx(&cmx);
                tree.append(leaf)
                    .map_err(|_| Error::Malformed("Ironwood tree is full".into()))?;
                for w in ws.iter_mut().flatten() {
                    w.append(leaf)
                        .map_err(|_| Error::Malformed("witness is full".into()))?;
                }
                for (k, n) in notes.iter().enumerate() {
                    if n.txid == t.txid && usize::from(n.action_idx) == i && n.height == b.height {
                        if n.cmx != a.cmx
                            || ExtractedNoteCommitment::from(n.note.commitment()).to_bytes()
                                != a.cmx
                        {
                            return Err(Error::Malformed(
                                "note commitment differs from the chain's cmx".into(),
                            ));
                        }
                        ws[k] = Some(
                            Witness::from_tree(tree.clone())
                                .ok_or_else(|| Error::Malformed("empty tree".into()))?,
                        );
                    }
                }
            }
        }
        if let Some(size) = b.ironwood_tree_size.filter(|s| *s != 0) {
            if tree.size() as u64 != u64::from(size) {
                return Err(Error::Malformed(format!(
                    "block {}: rebuilt Ironwood tree has {} leaves, the server's chainMetadata says {size}",
                    b.height,
                    tree.size()
                )));
            }
        }
    }
    let (server_tree, _) = src.ironwood_tree(anchor_height)?;
    let anchor = anchor_of(&tree);
    if anchor_of(&server_tree) != anchor || server_tree.size() != tree.size() {
        return Err(Error::Malformed(format!(
            "Ironwood anchor at {anchor_height}: rebuilt tree differs from GetTreeState"
        )));
    }
    let mut paths = Vec::with_capacity(notes.len());
    for (w, n) in ws.into_iter().zip(notes) {
        let w = w.ok_or_else(|| {
            Error::Malformed(format!(
                "note {}:{} not found in blocks {h0}..={anchor_height}",
                crate::txid_display(&n.txid),
                n.action_idx
            ))
        })?;
        let p: MerklePath = w
            .path()
            .ok_or_else(|| Error::Malformed("witness path".into()))?
            .into();
        if p.root(ExtractedNoteCommitment::from(n.note.commitment())) != anchor {
            return Err(Error::Malformed(
                "Merkle path does not reach the anchor".into(),
            ));
        }
        paths.push(p);
    }
    Ok(Witnessed {
        anchor,
        anchor_height,
        paths,
    })
}

/// One output of a spend.
#[derive(Clone, Debug)]
pub struct Out {
    pub to: Address,
    pub value: u64,
    pub memo: [u8; 512],
}

/// What [`build_pczt`] produced.
pub struct Built {
    pub pczt: Pczt,
    pub fee: u64,
    /// Action index (in the Ironwood bundle) of each requested output, in order; the change output is last.
    pub output_actions: Vec<usize>,
    pub target_height: u64,
    pub expiry_height: u64,
}

/// Marginal fee per logical action that this adapter pays: the pre-ZIP-2009 5 000 zat. From the NU7 height the
/// conventional ZIP-317 fee is 1 000 zat/action (ZIP 2009, `zip317::marginal_fee` of `zcash_primitives` 0.32);
/// paying more is valid, keeps the signers' fee cap (`FEE_MAX`) and every fixed fee in the tests unchanged.
pub const MARGINAL_FEE: u64 = 5_000;

/// ZIP-317 fee of an Ironwood-only transaction with `spends` spends and `outputs` outputs.
pub fn zip317_fee(spends: usize, outputs: usize) -> u64 {
    MARGINAL_FEE * (spends.max(outputs).max(zip317::GRACE_ACTIONS) as u64)
}

/// The builder's fee rule matching [`zip317_fee`] (fixed marginal fee, standard grace actions and P2PKH sizes).
fn fee_rule() -> zip317::FeeRule {
    zip317::FeeRule::non_standard(
        Zatoshis::const_from_u64(MARGINAL_FEE),
        zip317::GRACE_ACTIONS,
        zip317::P2PKH_STANDARD_INPUT_SIZE,
        zip317::P2PKH_STANDARD_OUTPUT_SIZE,
    )
    .expect("non-zero P2PKH sizes")
}

/// Chooses notes (largest first) covering `need(n_spends)`; returns them and the fee.
pub fn select(
    mut notes: Vec<OwnedNote>,
    amount: u64,
    outputs: usize,
) -> Result<(Vec<OwnedNote>, u64), Error> {
    notes.sort_by_key(|n| std::cmp::Reverse(n.value()));
    let mut chosen = vec![];
    let mut total = 0u64;
    for n in notes {
        total = total
            .checked_add(n.value())
            .ok_or_else(|| Error::Other("value overflow".into()))?;
        chosen.push(n);
        let fee = zip317_fee(chosen.len(), outputs);
        if total >= amount.saturating_add(fee) {
            return Ok((chosen, fee));
        }
    }
    Err(Error::Other(format!(
        "insufficient confirmed funds: {total} zat in unspent notes, need {amount} + fee"
    )))
}

/// Builds the PCZT: spends `notes` (with `w`), pays `outs`, sends the rest minus the ZIP-317 fee to `change`
/// (with `change_memo`); outgoing ciphertexts under `ovk`. Target height `tip + 1`, expiry `+ EXPIRY_DELTA`,
/// consensus branch of `net` at the target (NU7 on the local regtest, NU8 on the testnet from 4 726 000; tx v6 for
/// both). IO-finalized, not proven.
#[allow(clippy::too_many_arguments)]
pub fn build_pczt(
    net: &ZNet,
    fvk: &FullViewingKey,
    notes: &[OwnedNote],
    w: &Witnessed,
    outs: &[Out],
    change: &Address,
    change_memo: [u8; 512],
    ovk: Option<OutgoingViewingKey>,
    tip: u64,
) -> Result<Built, Error> {
    build_pczt_with(
        net,
        fvk,
        notes,
        w,
        outs,
        Some((change, change_memo)),
        ovk,
        tip,
    )
}

/// [`build_pczt`] with an optional change output. `change = None`: the outputs must take everything except the
/// ZIP-317 fee (`Σ notes = Σ outs + fee`, checked) — the escrow outcomes, which spend the whole escrow.
#[allow(clippy::too_many_arguments)]
pub fn build_pczt_with(
    net: &ZNet,
    fvk: &FullViewingKey,
    notes: &[OwnedNote],
    w: &Witnessed,
    outs: &[Out],
    change: Option<(&Address, [u8; 512])>,
    ovk: Option<OutgoingViewingKey>,
    tip: u64,
) -> Result<Built, Error> {
    build_pczt_t(net, fvk, notes, w, outs, &[], change, ovk, tip)
}

/// ZIP-317 fee of an Ironwood transaction that also pays `t_outs` P2SH/P2PKH outputs (each 1 logical action:
/// ≤ 34 bytes, ZIP-317 `P2PKH_STANDARD_OUTPUT_SIZE`).
pub fn zip317_fee_t(spends: usize, outputs: usize, t_outs: usize) -> u64 {
    // the builder counts the Ironwood bundle padded to at least 2 actions (BundlePadding::DEFAULT): with one spend
    // and the change only, a stake output made the plan 1 action short ("ZIP-317 fee mismatch")
    let iw = spends.max(outputs);
    let iw = if iw == 0 { 0 } else { iw.max(2) };
    MARGINAL_FEE * ((t_outs + iw).max(zip317::GRACE_ACTIONS) as u64)
}

/// [`build_pczt_with`] plus transparent outputs `(script hash of a P2SH, value)` (А-93: an arbiter's stake on Zcash
/// is a P2SH output, ES-1 §14). The transparent outputs come before the Ironwood ones in nothing that matters here:
/// the stake is found by its script, not by index.
#[allow(clippy::too_many_arguments)]
pub fn build_pczt_t(
    net: &ZNet,
    fvk: &FullViewingKey,
    notes: &[OwnedNote],
    w: &Witnessed,
    outs: &[Out],
    t_outs: &[([u8; 20], u64)],
    change: Option<(&Address, [u8; 512])>,
    ovk: Option<OutgoingViewingKey>,
    tip: u64,
) -> Result<Built, Error> {
    let target = tip + 1;
    let target_h =
        BlockHeight::from_u32(u32::try_from(target).map_err(|_| Error::Other("height".into()))?);
    let expiry = target_h + EXPIRY_DELTA;
    let cfg = BuildConfig::Standard {
        sapling_anchor: None,
        orchard_anchor: None,
        ironwood_anchor: Some(w.anchor),
        orchard_padding: BundlePadding::DEFAULT,
        ironwood_padding: BundlePadding::DEFAULT,
    };
    let mut b = Builder::new(*net, target_h, cfg).with_expiry_height(expiry);
    let be = |e: zcash_primitives::transaction::builder::Error<zip317::FeeError>| {
        Error::Other(format!("builder: {e}"))
    };
    let total: u64 = notes.iter().map(OwnedNote::value).sum();
    for (n, p) in notes.iter().zip(&w.paths) {
        b.add_ironwood_spend::<zip317::FeeError>(fvk.clone(), n.note, p.clone())
            .map_err(be)?;
    }
    let zat =
        |v: u64| Zatoshis::from_u64(v).map_err(|_| Error::Other(format!("{v} zat out of range")));
    let memo =
        |m: &[u8; 512]| MemoBytes::from_bytes(m).map_err(|e| Error::Other(format!("memo: {e:?}")));
    let paid: u64 =
        outs.iter().map(|o| o.value).sum::<u64>() + t_outs.iter().map(|t| t.1).sum::<u64>();
    let fee = zip317_fee_t(
        notes.len(),
        outs.len() + usize::from(change.is_some()),
        t_outs.len(),
    );
    let change_value = total
        .checked_sub(paid)
        .and_then(|v| v.checked_sub(fee))
        .ok_or_else(|| Error::Other(format!("notes {total} zat < outputs {paid} + fee {fee}")))?;
    for (h, v) in t_outs {
        b.add_transparent_output(
            &transparent::address::TransparentAddress::ScriptHash(*h),
            zat(*v)?,
        )
        .map_err(|e| Error::Other(format!("transparent output: {e:?}")))?;
    }
    for o in outs {
        b.add_ironwood_output::<zip317::FeeError>(ovk.clone(), o.to, zat(o.value)?, memo(&o.memo)?)
            .map_err(be)?;
    }
    match change {
        Some((to, m)) => b
            .add_ironwood_output::<zip317::FeeError>(ovk, *to, zat(change_value)?, memo(&m)?)
            .map_err(be)?,
        None if change_value != 0 => {
            return Err(Error::Other(format!(
                "no change output, but {change_value} zat would be left unspent"
            )))
        }
        None => {}
    }
    let rule = fee_rule();
    let builder_fee = u64::from(
        b.get_fee(&rule)
            .map_err(|e| Error::Other(format!("fee: {e:?}")))?,
    );
    if builder_fee != fee {
        return Err(Error::Other(format!(
            "ZIP-317 fee mismatch: builder {builder_fee}, plan {fee}"
        )));
    }
    let PcztResult {
        pczt_parts,
        ironwood_meta,
        ..
    } = b.build_for_pczt(rng(), &rule).map_err(be)?;
    let output_actions = (0..outs.len() + usize::from(change.is_some()))
        .map(|i| {
            ironwood_meta
                .output_action_index(i)
                .ok_or_else(|| Error::Other("output index".into()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let pczt = Creator::build_from_parts(pczt_parts)
        .ok_or_else(|| Error::Other("PCZT: incompatible tx version".into()))?;
    let pczt = IoFinalizer::new(pczt)
        .finalize_io(rng())
        .map_err(|e| Error::Other(format!("IO finalizer: {e:?}")))?;
    Ok(Built {
        pczt,
        fee,
        output_actions,
        target_height: target,
        expiry_height: u64::from(u32::from(expiry)),
    })
}

/// Halo2 proof of the Ironwood bundle (the Prover re-checks every witness against the anchor).
pub fn prove(pczt: Pczt) -> Result<Pczt, Error> {
    Ok(Prover::new(pczt)
        .create_ironwood_proof(rng(), proving_key())
        .map_err(|e| Error::Other(format!("prover: {e:?}")))?
        .finish())
}

/// Binding signature, full verification (proof, spend-auth and binding signatures) and serialization.
pub fn extract(pczt: Pczt) -> Result<(Vec<u8>, [u8; 32]), Error> {
    let tx = TransactionExtractor::new(pczt)
        .with_orchard(verifying_key())
        .extract(rng())
        .map_err(|e| Error::Other(format!("extractor: {e:?}")))?;
    let mut raw = vec![];
    tx.write(&mut raw)
        .map_err(|e| Error::Other(format!("serialize: {e}")))?;
    Ok((raw, *tx.txid().as_ref()))
}
