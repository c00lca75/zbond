//! Treasury payout (step 2), coordinator side: select treasury notes, witness + anchor, build the Ironwood-only
//! PCZT (one payout output with the forum `Payout` memo, one change output back to the treasury address with the
//! `Change` memo, ZIP-317 fee, expiry `tip + 1 + EXPIRY_DELTA`, NU7 or NU8 branch, tx v6), prove it; after the seats' FROST
//! signatures: extract (full verification) and broadcast.
//!
//! The coordinator is not trusted: every seat runs `policy_check` (P1–P11) on the PCZT against its own replayed
//! devnet state and its own Zcash view before any FROST round ([`crate::frost_spend`]).
//!
//! Outgoing ciphertexts are encrypted to the treasury OVK, so anyone holding the treasury UFVK (published in the
//! devnet genesis) can recover the payout output and check recipient, amount and memo (`zbond-verify`).

use orchard::keys::Scope;
use orchard::Address;
use pczt::Pczt;

use crate::lwd::LightwalletdSource;
use crate::spend::{self, Out, OwnedNote};
use crate::treasury::TreasuryPublic;
use crate::Error;

/// A proven, unsigned payout.
pub struct PreparedPayout {
    pub pczt: Pczt,
    pub fee: u64,
    pub payout_action: usize,
    pub change_action: usize,
    pub change_value: u64,
    pub notes: Vec<OwnedNote>,
    pub anchor_height: u64,
    pub target_height: u64,
    pub expiry_height: u64,
}

/// Builds and proves the payout of `amount` to `to` from the treasury `public` (notes with ≥ `min_conf`).
pub fn prepare(
    src: &LightwalletdSource,
    public: &TreasuryPublic,
    to: &Address,
    amount: u64,
    payout_memo: [u8; 512],
    change_memo: [u8; 512],
    min_conf: u64,
) -> Result<PreparedPayout, Error> {
    if src.net != public.net {
        return Err(Error::Network(
            "treasury and lightwalletd are on different networks".into(),
        ));
    }
    let fvk = public.fvk()?;
    if fvk.scope_for_address(to).is_some() {
        return Err(Error::Other(
            "payout recipient is the treasury itself".into(),
        ));
    }
    let (notes, tip) = spend::unspent_notes(src, &fvk, public.birthday, min_conf)?;
    let (chosen, _) = spend::select(notes, amount, 2)?;
    let w = spend::witness(src, &chosen, tip)?;
    let change_addr = fvk.address_at(0u32, Scope::External);
    let built = spend::build_pczt(
        &public.net,
        &fvk,
        &chosen,
        &w,
        &[Out {
            to: *to,
            value: amount,
            memo: payout_memo,
        }],
        &change_addr,
        change_memo,
        Some(fvk.to_ovk(Scope::External)),
        tip,
    )?;
    let total: u64 = chosen.iter().map(OwnedNote::value).sum();
    let pczt = spend::prove(built.pczt)?;
    Ok(PreparedPayout {
        pczt,
        fee: built.fee,
        payout_action: built.output_actions[0],
        change_action: built.output_actions[1],
        change_value: total - amount - built.fee,
        notes: chosen,
        anchor_height: w.anchor_height,
        target_height: built.target_height,
        expiry_height: built.expiry_height,
    })
}

/// Extracts the signed PCZT (proof and every signature verified) and broadcasts it; returns `(txid, raw)`.
pub fn broadcast(src: &LightwalletdSource, signed: Pczt) -> Result<([u8; 32], Vec<u8>), Error> {
    let (raw, txid) = spend::extract(signed)?;
    let sent = src.send_transaction(&raw)?;
    if sent != txid {
        return Err(Error::Malformed("broadcast txid differs".into()));
    }
    Ok((txid, raw))
}

/// One output of a mined payout as recovered with the treasury OVK.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovered {
    pub action: usize,
    pub recipient: [u8; 43],
    pub value: u64,
    pub memo: [u8; 512],
}

/// Recovers every output of `tx` encrypted to the treasury OVK (the payout and the change).
pub fn recover_outputs(public: &TreasuryPublic, raw: &[u8]) -> Result<Vec<Recovered>, Error> {
    use orchard::note_encryption::IronwoodDomain;
    let tx = crate::lwd::parse_tx(raw)?;
    let ovk = public.fvk()?.to_ovk(Scope::External);
    let b = tx
        .ironwood_bundle()
        .ok_or_else(|| Error::Malformed("no Ironwood bundle".into()))?;
    let mut out = vec![];
    for (i, a) in b.actions().iter().enumerate() {
        let domain = IronwoodDomain::for_action(a);
        if let Some((note, addr, memo)) = zcash_note_encryption::try_output_recovery_with_ovk(
            &domain,
            &ovk,
            a,
            a.cv_net(),
            &a.encrypted_note().out_ciphertext,
        ) {
            out.push(Recovered {
                action: i,
                recipient: addr.to_raw_address_bytes(),
                value: note.value().inner(),
                memo,
            });
        }
    }
    Ok(out)
}

/// Payout receipt (А-56): the per-output outgoing cipher key `ock = PRF^ock(ovk, cv_net, cmx, epk)` of action
/// `action` of `raw`. Whoever holds the OVK (treasury or escrow FVK) hands `(txid, action, ock)` to a third party,
/// who opens that ONE output — recipient, value, memo — and nothing else: no viewing key, no other output, no
/// nullifier (spend status stays hidden). Refused unless the action really is an output under this OVK.
pub fn receipt_ock(public: &TreasuryPublic, raw: &[u8], action: usize) -> Result<[u8; 32], Error> {
    use orchard::note_encryption::IronwoodDomain;
    use zcash_note_encryption::{Domain, EphemeralKeyBytes};
    let tx = crate::lwd::parse_tx(raw)?;
    let ovk = public.fvk()?.to_ovk(Scope::External);
    let b = tx
        .ironwood_bundle()
        .ok_or_else(|| Error::Malformed("no Ironwood bundle".into()))?;
    let a = b
        .actions()
        .get(action)
        .ok_or_else(|| Error::Other(format!("no action {action} in this transaction")))?;
    let ock = IronwoodDomain::derive_ock(
        &ovk,
        a.cv_net(),
        &a.cmx().to_bytes(),
        &EphemeralKeyBytes(a.encrypted_note().epk_bytes),
    );
    let ock = ock.0;
    open_receipt(raw, action, &ock)?;
    Ok(ock)
}

/// Opens a payout receipt: decrypts action `action` of `raw` with `ock` (ChaCha20-Poly1305 of the out-ciphertext →
/// `pk_d`, `esk`), then the note with `esk`; the note commitment `cmx` and `epk = [esk]·g_d` are re-checked, so the
/// recipient, value and memo are those the chain committed to. Fails for a wrong key, action or transaction.
pub fn open_receipt(raw: &[u8], action: usize, ock: &[u8; 32]) -> Result<Recovered, Error> {
    use orchard::note_encryption::IronwoodDomain;
    let tx = crate::lwd::parse_tx(raw)?;
    let b = tx
        .ironwood_bundle()
        .ok_or_else(|| Error::Malformed("no Ironwood bundle".into()))?;
    let a = b
        .actions()
        .get(action)
        .ok_or_else(|| Error::Other(format!("no action {action} in this transaction")))?;
    let domain = IronwoodDomain::for_action(a);
    let (note, addr, memo) = zcash_note_encryption::try_output_recovery_with_ock(
        &domain,
        &zcash_note_encryption::OutgoingCipherKey(*ock),
        a,
        &a.encrypted_note().out_ciphertext,
    )
    .ok_or_else(|| Error::Other("the receipt key does not open this output".into()))?;
    Ok(Recovered {
        action,
        recipient: addr.to_raw_address_bytes(),
        value: note.value().inner(),
        memo,
    })
}
