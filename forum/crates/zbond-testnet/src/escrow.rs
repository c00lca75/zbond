//! **Deal escrow** on real Zcash (regtest; Ironwood pool): FROST 2-of-3 between buyer (participant 1), seller (2)
//! and arbiter (3), one fresh group and one shielded address per deal (`docs/architecture/27-…` §1–2 in its
//! 2-of-3 form, §7; the D-40 DLC scheme stays the long-term default and is not here). Reuses the treasury
//! machinery: local DKG + FVK from the group key ([`crate::treasury::generate`]), note scan / witness / PCZT /
//! Halo2 ([`crate::spend`]), rerandomized FROST ([`crate::frost_spend`]).
//!
//! Flow:
//! 1. **Setup** ([`generate`]): DKG 2-of-3, escrow FVK (`ak` = group key) → escrow UA; a public [`EscrowSetup`]
//!    with a canonical encoding and `setup_hash = H_esc("ZKF_EscrowSetup_v1", enc)`; one share file per party.
//!    Every party checks the setup (UA derived from the group key, public package = group key) and that its own
//!    share belongs to that group ([`load_share`]).
//! 2. **Deposit**: the buyer pays `amount` to the escrow UA with memo `H_esc("ZKF_EscrowDeposit_v1", setup_hash)`.
//! 3. **Outcome** ([`build_outcome`]): any party (untrusted coordinator) builds a PCZT spending *all* escrow notes
//!    to exactly one recipient — the seller's payout UA (`release`) or the buyer's refund UA (`refund`) — minus the
//!    ZIP-317 fee, no change, memo `H_esc("ZKF_EscrowRelease_v1" | "ZKF_EscrowRefund_v1", setup_hash)`, outgoing
//!    ciphertext under the escrow OVK.
//! 4. **Signer policy** ([`check_outcome`]), per party, on its own copy of the PCZT and its own lightwalletd view,
//!    BEFORE FROST round 1 — see the function for the rules; then the one-outcome-per-deal journal
//!    ([`EscrowJournal`], fsync before any share is released).
//! 5. **FROST** ([`sign_outcome`]): the treasury's rerandomized 2-of-3 signing, aggregate verified under `rk`.
//!
//! Hash `H_esc(dom, x) = BLAKE2b-256(personal = "ZKF_EscrowH_v1" ‖ 0², LE8(|dom|) ‖ dom ‖ x)`: the domain names
//! here are longer than the 16-byte BLAKE2b personalization the forum's `H` uses, so they go length-prefixed
//! into the input under one escrow-wide personalization (distinct from every forum `H` domain).
//!
//! Bench simplifications (say so, do not hide): the DKG runs in one process (a trusted dealer in effect, as for
//! the treasury, А-24.3); `nk`/`rivk` of the escrow FVK come from that process too; the CLI coordinator runs the
//! signing parties in one process with their share files on one disk (each with its own PCZT copy, own
//! lightwalletd connection, own policy and journal).

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use ed25519_dalek::{
    Signature as EdSig, Signer as _, SigningKey as EdSigningKey, VerifyingKey as EdVerifyingKey,
};
use orchard::keys::{FullViewingKey, Scope};
use orchard::value::Sign;
use orchard::{Address, ValuePool};
use pczt::roles::verifier::{OrchardError, Verifier};
use pczt::Pczt;
use rand::RngCore;
use serde_json::{json, Value as J};
use zbond_zcash_tx::frost::{
    self, KeyPackage, ParticipantId, PublicKeyPackage, SignatureShare, SigningCommitments,
};
use zbond_zcash_tx::memo::{memo_from_hash, MemoHash};
use zcash_protocol::PoolType;

use crate::frost_spend::{self, SeatSession, SpendToSign};
use crate::lwd::LightwalletdSource;
use crate::network::ZNet;
use crate::spend::{self, Out, OwnedNote, Witnessed};
use crate::treasury::{self, TreasuryPublic};
use crate::Error;

pub const SETUP_FORMAT: &str = "zbond-testnet-escrow-setup-v1";
pub const SHARE_FORMAT: &str = "zbond-testnet-escrow-share-v1";
pub const ARBITER_KEY_FORMAT: &str = "zbond-testnet-escrow-arbiter-key-v1";
pub const RULING_FORMAT: &str = "zbond-testnet-escrow-ruling-v1";
pub const SETUP_FILE: &str = "escrow.setup.json";
/// Canonical encoding version byte of [`EscrowSetup::canonical`].
pub const SETUP_VERSION: u8 = 1;

pub const DOM_SETUP: &str = "ZKF_EscrowSetup_v1";
pub const DOM_DEPOSIT: &str = "ZKF_EscrowDeposit_v1";
pub const DOM_RELEASE: &str = "ZKF_EscrowRelease_v1";
pub const DOM_REFUND: &str = "ZKF_EscrowRefund_v1";
pub const DOM_RULING: &str = "ZKF_EscrowRuling_v1";
/// D-85: memo of the seller's collateral deposit into the deal escrow.
pub const DOM_COLLATERAL: &str = "ZKF_EscrowCollateral_v1";
/// D-85: memo of a compensation payout (`setup_hash ‖ LE64(damage)`).
pub const DOM_COMPENSATE: &str = "ZKF_EscrowCompensate_v1";
/// D-85: bit set in the canonical version byte when the setup carries a seller collateral (`LE64` appended).
pub const COLLATERAL_FLAG: u8 = 0x10;
/// D-86: memo of the arbiter's fee output (`setup_hash ‖ LE64(F)`).
pub const DOM_ARB_FEE: &str = "ZKF_EscrowArbFee_v1";
/// D-86: bit set in the canonical version byte when the setup carries an arbiter fee cap (`LE64` appended last).
pub const ARB_FEE_FLAG: u8 = 0x20;
/// Basis points in one.
pub const BP: u64 = 10_000;
/// BLAKE2b personalization of [`h_esc`] (14 bytes, zero-padded to 16).
pub const H_ESC_PERSONAL: &[u8; 14] = b"ZKF_EscrowH_v1";

/// Default and hard upper bound of the per-deal fee cap (zat).
pub const DEFAULT_FEE_CAP: u64 = 50_000;
pub const MAX_FEE_CAP: u64 = 1_000_000;
/// Largest `expiry − tip` a party accepts (target = tip + 1, so at most `tip + 1 + 40`; same rule as the treasury).
pub const MAX_EXPIRY_DELTA: u64 = 40;
/// Zcash `MAX_MONEY` (zat).
pub const MAX_MONEY: u64 = 21_000_000 * 100_000_000;

/// `H_esc(dom, x)` (module note).
pub fn h_esc(dom: &str, parts: &[&[u8]]) -> [u8; 32] {
    let d = dom.as_bytes();
    assert!(d.len() <= 255, "domain too long");
    let mut p = [0u8; 16];
    p[..H_ESC_PERSONAL.len()].copy_from_slice(H_ESC_PERSONAL);
    let mut st = blake2b_simd::Params::new()
        .hash_length(32)
        .personal(&p)
        .to_state();
    st.update(&[d.len() as u8]);
    st.update(d);
    for x in parts {
        st.update(x);
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(st.finalize().as_bytes());
    out
}

/// Party of a deal escrow; the FROST participant number is fixed by the role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    Buyer,
    Seller,
    Arbiter,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Buyer, Role::Seller, Role::Arbiter];

    pub fn seat(self) -> u16 {
        match self {
            Role::Buyer => 1,
            Role::Seller => 2,
            Role::Arbiter => 3,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Role::Buyer => "buyer",
            Role::Seller => "seller",
            Role::Arbiter => "arbiter",
        }
    }
    pub fn parse(s: &str) -> Result<Role, Error> {
        Role::ALL
            .into_iter()
            .find(|r| r.name() == s)
            .ok_or_else(|| Error::Other(format!("unknown role {s:?} (buyer|seller|arbiter)")))
    }
    pub fn id(self) -> Result<ParticipantId, Error> {
        frost::participant(self.seat()).map_err(|e| Error::Keys(e.to_string()))
    }
    pub fn share_file(self) -> String {
        format!("{}.share.json", self.name())
    }
}

/// What the escrow pays out (payout formula: [`EscrowSetup::payouts`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Outcome {
    /// All funds − fee → seller payout UA (deal amount and the seller's collateral back).
    Release,
    /// Without collateral: all funds − fee → buyer refund UA. With collateral (D-85): the deal amount → buyer,
    /// the rest − fee (the collateral) → seller.
    Refund,
    /// D-85, only under an arbiter ruling: the deal amount plus `damage` zat out of the seller's collateral →
    /// buyer, the rest − fee → seller. `0 < damage ≤ collateral`.
    Compensate(u64),
}

impl Outcome {
    pub fn code(self) -> u8 {
        match self {
            Outcome::Release => 1,
            Outcome::Refund => 2,
            Outcome::Compensate(_) => 3,
        }
    }
    /// Bytes an outcome contributes to ruling digests: `code` (release, refund) or `3 ‖ LE64(damage)`.
    pub fn encode(self) -> Vec<u8> {
        let mut v = vec![self.code()];
        if let Outcome::Compensate(d) = self {
            v.extend_from_slice(&d.to_le_bytes());
        }
        v
    }
    /// `release`, `refund`, `compensate:<damage zat>` (the form [`Self::parse`] reads).
    pub fn name(self) -> String {
        match self {
            Outcome::Release => "release".into(),
            Outcome::Refund => "refund".into(),
            Outcome::Compensate(d) => format!("compensate:{d}"),
        }
    }
    pub fn parse(s: &str) -> Result<Outcome, Error> {
        match s {
            "release" => Ok(Outcome::Release),
            "refund" => Ok(Outcome::Refund),
            _ => match s.strip_prefix("compensate:").map(str::parse::<u64>) {
                Some(Ok(d)) if d > 0 && d.to_string() == s["compensate:".len()..] => {
                    Ok(Outcome::Compensate(d))
                }
                _ => Err(Error::Other(format!(
                    "unknown outcome {s:?} (release|refund|compensate:<damage zat>, damage > 0)"
                ))),
            },
        }
    }
    pub fn domain(self) -> &'static str {
        match self {
            Outcome::Release => DOM_RELEASE,
            Outcome::Refund => DOM_REFUND,
            Outcome::Compensate(_) => DOM_COMPENSATE,
        }
    }
}

fn kerr(e: impl std::fmt::Display) -> Error {
    Error::Keys(e.to_string())
}

fn hex32(j: &J, k: &str) -> Result<[u8; 32], Error> {
    hex::decode(
        j[k].as_str()
            .ok_or_else(|| Error::Keys(format!("{k} missing")))?,
    )
    .ok()
    .and_then(|v| v.try_into().ok())
    .ok_or_else(|| Error::Keys(format!("{k}: 32-byte hex expected")))
}

fn lp(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
    out.extend_from_slice(b);
}

/// The public record of one deal escrow. All parties hold the same one; `setup_hash` names the deal's escrow.
#[derive(Clone, Debug)]
pub struct EscrowSetup {
    pub net: ZNet,
    pub deal32: [u8; 32],
    /// DC-1 v0.2 `terms_hash = H("ZKF_DcTerms_v1", chain_id ‖ Terms)` of the accepted terms (taken as input).
    pub terms_hash: [u8; 32],
    pub amount: u64,
    /// D-85: the seller's collateral (zat) that the seller deposits into the same escrow before the buyer pays;
    /// an arbiter's `compensate:<damage>` ruling pays the buyer out of it. 0 = no collateral (D-83/D-84 setups).
    pub collateral: u64,
    pub fee_cap: u64,
    /// D-86: ceiling of the arbiter's fee both parties agreed to, ‱ of the price (0 = no arbiter fee). Sealed only.
    pub arb_fee_cap: u64,
    pub birthday: u64,
    /// FROST group key = `ak` of the escrow FVK.
    pub group_vk: [u8; 32],
    pub ufvk: String,
    pub escrow_ua: String,
    pub pkp: PublicKeyPackage,
    pub seller_ua: String,
    pub buyer_ua: String,
    /// Ed25519 public key that signs rulings ([`Ruling`]). D-84 sealed setups: all zero (no arbiter at setup).
    pub arbiter_id: [u8; 32],
    /// D-84: the arbiter seat is sealed to the forum chain's validator committee ([`crate::sealed`]); `None` = D-83.
    pub sealed: Option<crate::sealed::SealedBinding>,
}

/// D-86: the assigned arbiter's fee (‱, snapshot at the lottery) and its payout receiver — present only for an
/// outcome the arbiter signs under its ruling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ArbFee {
    pub fee: u64,
    pub to: Address,
}

impl EscrowSetup {
    pub fn fvk(&self) -> Result<FullViewingKey, Error> {
        treasury::fvk_from_ufvk(&self.net, &self.ufvk)
    }
    pub fn escrow_addr(&self) -> Result<Address, Error> {
        Ok(self.fvk()?.address_at(0u32, Scope::External))
    }
    pub fn seller_addr(&self) -> Result<Address, Error> {
        treasury::decode_orchard_ua(&self.net, &self.seller_ua)
    }
    pub fn buyer_addr(&self) -> Result<Address, Error> {
        treasury::decode_orchard_ua(&self.net, &self.buyer_ua)
    }
    /// D-85: with a collateral, `release` and `compensate` need the buyer's own payment (`paid`, deposit-memo
    /// notes) to cover the price — no compensation for a buyer that did not pay.
    pub fn check_paid(&self, o: Outcome, paid: u64) -> Result<(), Error> {
        if self.collateral > 0
            && matches!(o, Outcome::Release | Outcome::Compensate(_))
            && paid < self.amount
        {
            return Err(Error::Other(format!(
                "the buyer paid {paid} zat with the deposit memo, less than the price {}",
                self.amount
            )));
        }
        Ok(())
    }

    /// An outcome this setup allows: `compensate` only with a collateral and `0 < damage ≤ collateral`.
    pub fn check_outcome_allowed(&self, o: Outcome) -> Result<(), Error> {
        match o {
            Outcome::Compensate(_) if self.collateral == 0 => Err(Error::Other(
                "compensation needs a seller collateral; this escrow has none".into(),
            )),
            Outcome::Compensate(d) if d == 0 || d > self.collateral => Err(Error::Other(format!(
                "damage {d} zat is outside (0, collateral {}]",
                self.collateral
            ))),
            _ => Ok(()),
        }
    }

    /// D-85 payout formula over `avail` = Σ spent escrow notes − fee and `paid` = Σ spent notes carrying THIS
    /// setup's deposit memo (what the buyer actually paid in, from the party's own scan; ignored without a
    /// collateral). Returns the non-zero outputs, buyer first:
    /// - `release`: seller ← avail;
    /// - `refund` without collateral: buyer ← avail (D-83 rule);
    /// - `refund` with collateral: buyer ← min(paid, avail), seller ← the rest (its collateral);
    /// - `compensate:d`: buyer ← min(paid + d, avail), seller ← the rest.
    ///
    /// The buyer gets back what it paid (plus the damage), never the seller's money without having paid: a
    /// compensation and a release with collateral also need `paid ≥ amount` ([`Self::check_paid`]). Notes
    /// without the deposit memo count as the seller's side.
    pub fn payouts(
        &self,
        o: Outcome,
        avail: u64,
        paid: u64,
        arb: Option<&ArbFee>,
    ) -> Result<Vec<(Address, u64)>, Error> {
        self.check_outcome_allowed(o)?;
        let (mut b, mut s) = match o {
            Outcome::Release => (0, avail),
            Outcome::Refund if self.collateral == 0 => (avail, 0),
            Outcome::Refund => {
                let b = avail.min(paid);
                (b, avail - b)
            }
            Outcome::Compensate(d) => {
                let b = avail.min(
                    paid.checked_add(d)
                        .ok_or_else(|| Error::Other("value overflow".into()))?,
                );
                (b, avail - b)
            }
        };
        // D-86 (ES-1 §13.1): the arbiter's fee F = ⌈P·fee/10 000⌉ out of the share of the party that gets the price.
        let mut f = 0;
        if let Some(a) = arb {
            let p = if self.collateral > 0 {
                paid.min(self.amount)
            } else {
                avail.min(self.amount)
            };
            let want = self.arb_fee(a.fee, p)?;
            let payer = if o == Outcome::Release {
                &mut s
            } else {
                &mut b
            };
            f = want.min(*payer);
            *payer -= f;
        }
        let mut out = vec![];
        if b > 0 {
            out.push((self.buyer_addr()?, b));
        }
        if s > 0 {
            out.push((self.seller_addr()?, s));
        }
        if f > 0 {
            let to = arb.expect("f > 0 only with an arbiter").to;
            if to == self.buyer_addr()?
                || to == self.seller_addr()?
                || self.fvk()?.scope_for_address(&to).is_some()
            {
                return Err(Error::Other(
                    "the arbiter's payout address is a party's or the escrow's".into(),
                ));
            }
            out.push((to, f));
        }
        if out.is_empty() {
            return Err(Error::Other("nothing to pay out".into()));
        }
        Ok(out)
    }

    /// D-86: `F = ⌈P · fee / 10 000⌉`; the fee must be within the setup's `arb_fee_cap`.
    pub fn arb_fee(&self, fee: u64, price: u64) -> Result<u64, Error> {
        if fee > self.arb_fee_cap {
            return Err(Error::Other(format!(
                "arbiter fee {fee} ‱ is above the agreed cap {} ‱",
                self.arb_fee_cap
            )));
        }
        Ok(((price as u128 * fee as u128).div_ceil(BP as u128)) as u64)
    }

    /// The memo of one payout output: the outcome memo, or for the arbiter's output `H_esc(ArbFee, setup_hash ‖ LE64(F))`.
    pub fn payout_memo(
        &self,
        o: Outcome,
        to: &Address,
        value: u64,
        arb: Option<&ArbFee>,
    ) -> Result<[u8; 512], Error> {
        if arb.is_some_and(|a| a.to == *to) {
            return Ok(memo_from_hash(&MemoHash(h_esc(
                DOM_ARB_FEE,
                &[&self.setup_hash()?, &value.to_le_bytes()],
            ))));
        }
        self.outcome_memo(o)
    }

    /// Canonical encoding (v1):
    /// `0x01 ‖ lp(network) ‖ lp(activations | "") ‖ deal32 ‖ terms_hash ‖ LE64(amount) ‖ LE64(fee_cap) ‖
    ///  LE64(birthday) ‖ group_vk ‖ fvk(96) ‖ lp(public_key_package) ‖ escrow_addr(43) ‖ seller_addr(43) ‖
    ///  buyer_addr(43) ‖ arbiter_id(32)`, `lp(x) = LE32(|x|) ‖ x`. Addresses are raw Orchard receivers (the UA
    /// strings are their encodings and are re-derived on load). D-85: with a collateral > 0 the version byte gets
    /// [`COLLATERAL_FLAG`] and `LE64(collateral)` is appended last (no collateral: encoding unchanged).
    pub fn canonical(&self) -> Result<Vec<u8>, Error> {
        let mut e = vec![SETUP_VERSION];
        let nj = self.net.to_json();
        lp(&mut e, nj["network"].as_str().unwrap_or("").as_bytes());
        lp(&mut e, nj["activations"].as_str().unwrap_or("").as_bytes());
        e.extend_from_slice(&self.deal32);
        e.extend_from_slice(&self.terms_hash);
        e.extend_from_slice(&self.amount.to_le_bytes());
        e.extend_from_slice(&self.fee_cap.to_le_bytes());
        e.extend_from_slice(&self.birthday.to_le_bytes());
        e.extend_from_slice(&self.group_vk);
        e.extend_from_slice(&self.fvk()?.to_bytes());
        lp(&mut e, &self.pkp.serialize().map_err(kerr)?);
        e.extend_from_slice(&self.escrow_addr()?.to_raw_address_bytes());
        e.extend_from_slice(&self.seller_addr()?.to_raw_address_bytes());
        e.extend_from_slice(&self.buyer_addr()?.to_raw_address_bytes());
        match &self.sealed {
            None => e.extend_from_slice(&self.arbiter_id),
            Some(b) => {
                e[0] = crate::sealed::SETUP_VERSION_SEALED;
                b.encode_into(&mut e);
            }
        }
        if self.collateral > 0 {
            e[0] |= COLLATERAL_FLAG;
            e.extend_from_slice(&self.collateral.to_le_bytes());
        }
        if self.arb_fee_cap > 0 {
            e[0] |= ARB_FEE_FLAG;
            e.extend_from_slice(&self.arb_fee_cap.to_le_bytes());
        }
        Ok(e)
    }

    pub fn setup_hash(&self) -> Result<[u8; 32], Error> {
        Ok(h_esc(DOM_SETUP, &[&self.canonical()?]))
    }

    pub fn deposit_memo_hash(&self) -> Result<[u8; 32], Error> {
        Ok(h_esc(DOM_DEPOSIT, &[&self.setup_hash()?]))
    }
    pub fn outcome_memo_hash(&self, o: Outcome) -> Result<[u8; 32], Error> {
        let sh = self.setup_hash()?;
        Ok(match o {
            Outcome::Compensate(d) => h_esc(o.domain(), &[&sh, &d.to_le_bytes()]),
            _ => h_esc(o.domain(), &[&sh]),
        })
    }
    pub fn collateral_memo_hash(&self) -> Result<[u8; 32], Error> {
        Ok(h_esc(DOM_COLLATERAL, &[&self.setup_hash()?]))
    }
    pub fn collateral_memo(&self) -> Result<[u8; 512], Error> {
        Ok(memo_from_hash(&MemoHash(self.collateral_memo_hash()?)))
    }
    /// 512-byte memo `h ‖ 0^480` (hashes only in memos, invariant 9).
    pub fn deposit_memo(&self) -> Result<[u8; 512], Error> {
        Ok(memo_from_hash(&MemoHash(self.deposit_memo_hash()?)))
    }
    pub fn outcome_memo(&self, o: Outcome) -> Result<[u8; 512], Error> {
        Ok(memo_from_hash(&MemoHash(self.outcome_memo_hash(o)?)))
    }

    /// The escrow seen through the treasury types (same key shape), for the scan/OVK helpers.
    pub fn as_treasury(&self) -> TreasuryPublic {
        TreasuryPublic {
            net: self.net,
            ua: self.escrow_ua.clone(),
            ufvk: self.ufvk.clone(),
            birthday: self.birthday,
            group_vk: self.group_vk,
        }
    }

    /// Every check a party runs on a setup it is given (also run by [`Self::from_json`]):
    /// UFVK of this network, `ak` = group key, UA = the FVK's address 0, the FROST public package is a 2-of-3
    /// package of exactly participants 1..3 with this group key, seller/buyer UAs decode on this network, differ
    /// from each other and from the escrow, amount > 0, 0 < fee cap ≤ min(MAX_FEE_CAP, amount), birthday ≥ NU7,
    /// arbiter id is an Ed25519 key.
    pub fn validate(&self) -> Result<(), Error> {
        let fvk = self.fvk()?;
        if fvk.to_bytes()[..32] != self.group_vk {
            return Err(Error::Keys(
                "escrow UFVK's ak is not the FROST group key".into(),
            ));
        }
        treasury::check_ua(
            &self.net,
            &self.escrow_ua,
            &fvk.address_at(0u32, Scope::External),
        )?;
        if frost::verifying_key(&self.pkp).map_err(kerr)? != self.group_vk {
            return Err(Error::Keys(
                "public key package belongs to another group key".into(),
            ));
        }
        if self.pkp.min_signers() != Some(treasury::MIN_SIGNERS) {
            return Err(Error::Keys("public key package is not 2-of-n".into()));
        }
        let ids: BTreeSet<ParticipantId> = self.pkp.verifying_shares().keys().copied().collect();
        let want: BTreeSet<ParticipantId> =
            Role::ALL.iter().map(|r| r.id()).collect::<Result<_, _>>()?;
        if ids != want {
            return Err(Error::Keys(
                "public key package participants are not exactly buyer=1, seller=2, arbiter=3"
                    .into(),
            ));
        }
        let (s, b) = (self.seller_addr()?, self.buyer_addr()?);
        if s == b {
            return Err(Error::Keys(
                "seller payout and buyer refund address are the same".into(),
            ));
        }
        if fvk.scope_for_address(&s).is_some() || fvk.scope_for_address(&b).is_some() {
            return Err(Error::Keys(
                "a payout address belongs to the escrow itself".into(),
            ));
        }
        if self.amount == 0
            || self.fee_cap == 0
            || self.fee_cap > MAX_FEE_CAP
            || self.fee_cap > self.amount
        {
            return Err(Error::Keys(
                "amount must be > 0 and 0 < fee cap ≤ min(1 000 000, amount)".into(),
            ));
        }
        if self
            .amount
            .checked_add(self.collateral)
            .is_none_or(|t| t > MAX_MONEY)
        {
            return Err(Error::Keys("amount + collateral exceeds MAX_MONEY".into()));
        }
        if self.arb_fee_cap > BP || (self.arb_fee_cap > 0 && self.sealed.is_none()) {
            return Err(Error::Keys(
                "arbiter fee cap: ≤ 10 000 ‱, and only for a sealed (D-84) escrow".into(),
            ));
        }
        let nu7 = self
            .net
            .nu7_activation()
            .ok_or_else(|| Error::Keys("NU7 is not active on this network".into()))?;
        if self.birthday < nu7 {
            return Err(Error::Keys(format!(
                "birthday {} is before NU7 activation {nu7}",
                self.birthday
            )));
        }
        match &self.sealed {
            None => {
                EdVerifyingKey::from_bytes(&self.arbiter_id)
                    .map_err(|_| Error::Keys("arbiter id is not an Ed25519 public key".into()))?;
            }
            Some(b) => b.validate(self)?,
        }
        Ok(())
    }

    pub fn to_json(&self) -> Result<J, Error> {
        let sh = self.setup_hash()?;
        let mut j = json!({
            "format": SETUP_FORMAT,
            "deal32": hex::encode(self.deal32),
            "terms_hash": hex::encode(self.terms_hash),
            "amount_zat": self.amount,
            "collateral_zat": self.collateral,
            "fee_cap_zat": self.fee_cap,
            "arb_fee_cap_bp": self.arb_fee_cap,
            "birthday": self.birthday,
            "group_vk": hex::encode(self.group_vk),
            "escrow_ufvk": self.ufvk,
            "escrow_ua": self.escrow_ua,
            "public_key_package": hex::encode(self.pkp.serialize().map_err(kerr)?),
            "seller_payout_ua": self.seller_ua,
            "buyer_refund_ua": self.buyer_ua,
            "arbiter_id": hex::encode(self.arbiter_id),
            "frost": {"min_signers": 2, "participants": {"buyer": 1, "seller": 2, "arbiter": 3}, "ciphersuite": "FROST(Pallas, BLAKE2b-512) / RedPallas SpendAuth, rerandomized", "dkg": "local (one process; bench)"},
            "setup_hash": hex::encode(sh),
            "memo_hashes": {
                "deposit": hex::encode(self.deposit_memo_hash()?),
                "release": hex::encode(self.outcome_memo_hash(Outcome::Release)?),
                "refund": hex::encode(self.outcome_memo_hash(Outcome::Refund)?),
                "collateral": hex::encode(self.collateral_memo_hash()?),
                "compensate": "H_esc(\"ZKF_EscrowCompensate_v1\", setup_hash ‖ LE64(damage))",
            },
            "note": "public escrow record. setup_hash = H_esc(\"ZKF_EscrowSetup_v1\", canonical encoding). Key shares are NOT here.",
        });
        for (k, v) in self.net.to_json().as_object().into_iter().flatten() {
            j[k] = v.clone();
        }
        if let Some(b) = &self.sealed {
            j["sealed"] = b.to_json();
            j["frost"]["dkg"] = json!("two-dealer DKG (buyer, seller); arbiter seat 3 sealed to the forum validator committee (D-84)");
            j["frost"]["participants"]["arbiter"] =
                json!("3 (sealed; assigned by lottery after DisputeOpen)");
        }
        Ok(j)
    }

    /// Parses, re-validates and checks the stored `setup_hash` against the recomputed one.
    pub fn from_json(j: &J) -> Result<Self, Error> {
        if !crate::format_ok(SETUP_FORMAT, j["format"].as_str()) {
            return Err(Error::Keys(format!("not a {SETUP_FORMAT} file")));
        }
        let s = |k: &str| {
            j[k].as_str()
                .map(str::to_string)
                .ok_or_else(|| Error::Keys(format!("{k} missing")))
        };
        let n = |k: &str| {
            j[k].as_u64()
                .ok_or_else(|| Error::Keys(format!("{k} missing")))
        };
        let pkp_raw = hex::decode(s("public_key_package")?)
            .map_err(|_| Error::Keys("public_key_package hex".into()))?;
        let e = EscrowSetup {
            net: ZNet::from_args(
                j["network"].as_str().unwrap_or(""),
                j["activations"].as_str(),
            )?,
            deal32: hex32(j, "deal32")?,
            terms_hash: hex32(j, "terms_hash")?,
            amount: n("amount_zat")?,
            collateral: j["collateral_zat"].as_u64().unwrap_or(0),
            fee_cap: n("fee_cap_zat")?,
            arb_fee_cap: j["arb_fee_cap_bp"].as_u64().unwrap_or(0),
            birthday: n("birthday")?,
            group_vk: hex32(j, "group_vk")?,
            ufvk: s("escrow_ufvk")?,
            escrow_ua: s("escrow_ua")?,
            pkp: PublicKeyPackage::deserialize(&pkp_raw)
                .map_err(|e| Error::Keys(format!("public_key_package: {e}")))?,
            seller_ua: s("seller_payout_ua")?,
            buyer_ua: s("buyer_refund_ua")?,
            arbiter_id: hex32(j, "arbiter_id")?,
            sealed: if j["sealed"].is_null() {
                None
            } else {
                Some(crate::sealed::SealedBinding::from_json(&j["sealed"])?)
            },
        };
        e.validate()?;
        if hex32(j, "setup_hash")? != e.setup_hash()? {
            return Err(Error::Keys(
                "setup_hash in the file differs from the recomputed one".into(),
            ));
        }
        Ok(e)
    }
}

/// Deal parameters of [`generate`].
#[derive(Clone, Debug)]
pub struct SetupParams {
    pub deal32: [u8; 32],
    pub terms_hash: [u8; 32],
    pub amount: u64,
    /// D-85 seller collateral (zat), 0 = none.
    pub collateral: u64,
    pub fee_cap: u64,
    /// D-86 arbiter fee cap (‱), 0 = none.
    pub arb_fee_cap: u64,
    pub birthday: u64,
    pub seller_ua: String,
    pub buyer_ua: String,
    pub arbiter_id: [u8; 32],
}

/// A fresh escrow in memory: the public setup and the three shares (role → key package).
pub struct Generated {
    pub setup: EscrowSetup,
    pub shares: Vec<(Role, KeyPackage)>,
}

impl Generated {
    pub fn share(&self, r: Role) -> KeyPackage {
        self.shares
            .iter()
            .find(|(x, _)| *x == r)
            .map(|(_, k)| k.clone())
            .expect("all three roles")
    }
}

/// Fresh 2-of-3 FROST group by local DKG (bench: one process), escrow FVK/UA, validated setup.
pub fn generate(net: ZNet, p: SetupParams) -> Result<Generated, Error> {
    let t = treasury::generate(net, p.birthday)?;
    let setup = EscrowSetup {
        net,
        deal32: p.deal32,
        terms_hash: p.terms_hash,
        amount: p.amount,
        collateral: p.collateral,
        fee_cap: p.fee_cap,
        arb_fee_cap: p.arb_fee_cap,
        birthday: p.birthday,
        group_vk: t.public.group_vk,
        ufvk: t.public.ufvk,
        escrow_ua: t.public.ua,
        pkp: t.pkp,
        seller_ua: p.seller_ua,
        buyer_ua: p.buyer_ua,
        arbiter_id: p.arbiter_id,
        sealed: None,
    };
    setup.validate()?;
    let mut shares = vec![];
    for (seat, kp) in t.shares {
        let role = Role::ALL
            .into_iter()
            .find(|r| r.seat() == seat)
            .ok_or_else(|| Error::Keys("seat".into()))?;
        check_share(&setup, role, &kp)?;
        shares.push((role, kp));
    }
    Ok(Generated { setup, shares })
}

/// A share belongs to this escrow and this role: identifier = the role's participant, group key = setup's,
/// verifying share = the public package's entry, threshold 2.
pub fn check_share(setup: &EscrowSetup, role: Role, kp: &KeyPackage) -> Result<(), Error> {
    if kp.identifier() != &role.id()? {
        return Err(Error::Keys(format!(
            "share is not participant {} ({})",
            role.seat(),
            role.name()
        )));
    }
    if frost_spend::vk_of(kp)? != setup.group_vk {
        return Err(Error::Keys(format!(
            "{} share belongs to another escrow (group key differs)",
            role.name()
        )));
    }
    if setup.pkp.verifying_shares().get(kp.identifier()) != Some(kp.verifying_share()) {
        return Err(Error::Keys(format!(
            "{} share's verifying share is not in this escrow's public package",
            role.name()
        )));
    }
    if kp.min_signers() != &treasury::MIN_SIGNERS {
        return Err(Error::Keys("share threshold is not 2".into()));
    }
    Ok(())
}

/// Writes `DIR/escrow.setup.json` (0644) and `DIR/{buyer,seller,arbiter}.share.json` (0600, `create_new`).
/// DIR must be new or empty (0700). In a real deal each share file goes to its party only.
pub fn write_dir(dir: &Path, g: &Generated) -> Result<(), Error> {
    if dir.exists() && std::fs::read_dir(dir).map_err(kerr)?.next().is_some() {
        return Err(Error::Keys(format!(
            "{} is not empty: refusing to overwrite escrow keys",
            dir.display()
        )));
    }
    std::fs::create_dir_all(dir).map_err(|e| Error::Keys(format!("{}: {e}", dir.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700)).map_err(kerr)?;
    }
    let sh = g.setup.setup_hash()?;
    for (role, kp) in &g.shares {
        let j = json!({
            "format": SHARE_FORMAT,
            "network": g.setup.net.name(),
            "role": role.name(),
            "participant": role.seat(),
            "setup_hash": hex::encode(sh),
            "group_vk": hex::encode(g.setup.group_vk),
            "key_package": hex::encode(kp.serialize().map_err(kerr)?),
            "warning": "SECRET: FROST signing share of ONE deal escrow. Only this party holds it; never commit, never send.",
        });
        treasury::write_new(
            &dir.join(role.share_file()),
            serde_json::to_string_pretty(&j).unwrap().as_bytes(),
            0o600,
        )?;
    }
    treasury::write_new(
        &dir.join(SETUP_FILE),
        serde_json::to_string_pretty(&g.setup.to_json()?)
            .unwrap()
            .as_bytes(),
        0o644,
    )
}

/// Loads `escrow.setup.json` from a file or a directory.
pub fn load_setup(path: &Path) -> Result<EscrowSetup, Error> {
    let p: PathBuf = if path.is_dir() {
        path.join(SETUP_FILE)
    } else {
        path.to_path_buf()
    };
    let t =
        std::fs::read_to_string(&p).map_err(|e| Error::Keys(format!("{}: {e}", p.display())))?;
    EscrowSetup::from_json(
        &serde_json::from_str(&t).map_err(|e| Error::Keys(format!("{}: {e}", p.display())))?,
    )
}

/// Loads a party's share file (must be 0600) and checks it against `setup`: setup hash, role, group, package.
pub fn load_share(path: &Path, setup: &EscrowSetup, role: Role) -> Result<KeyPackage, Error> {
    treasury::check_private(path)?;
    let t = std::fs::read_to_string(path)
        .map_err(|e| Error::Keys(format!("{}: {e}", path.display())))?;
    let j: J = serde_json::from_str(&t).map_err(kerr)?;
    if !crate::format_ok(SHARE_FORMAT, j["format"].as_str()) {
        return Err(Error::Keys(format!(
            "{}: not a {SHARE_FORMAT} file",
            path.display()
        )));
    }
    if j["role"].as_str() != Some(role.name()) {
        return Err(Error::Keys(format!(
            "{}: share of role {:?}, not {}",
            path.display(),
            j["role"],
            role.name()
        )));
    }
    if hex32(&j, "setup_hash")? != setup.setup_hash()? {
        return Err(Error::Keys(format!(
            "{}: share of another escrow (setup_hash differs)",
            path.display()
        )));
    }
    let raw = hex::decode(j["key_package"].as_str().unwrap_or(""))
        .map_err(|_| Error::Keys("key_package hex".into()))?;
    let kp = KeyPackage::deserialize(&raw).map_err(|e| Error::Keys(format!("key_package: {e}")))?;
    check_share(setup, role, &kp)?;
    Ok(kp)
}

// ------------------------------------------------------------------------------------------ arbiter ruling

/// `EscrowRuling { setup_hash, outcome }`, Ed25519-signed by the arbiter's identity key over
/// `H_esc("ZKF_EscrowRuling_v1", setup_hash ‖ outcome)`, outcome = [`Outcome::encode`] (release = 1, refund = 2,
/// compensate = `3 ‖ LE64(damage)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ruling {
    pub setup_hash: [u8; 32],
    pub outcome: Outcome,
    pub sig: [u8; 64],
}

pub fn ruling_digest(setup_hash: &[u8; 32], o: Outcome) -> [u8; 32] {
    h_esc(DOM_RULING, &[setup_hash, &o.encode()])
}

impl Ruling {
    pub fn sign(sk: &EdSigningKey, setup_hash: [u8; 32], outcome: Outcome) -> Ruling {
        Ruling {
            setup_hash,
            outcome,
            sig: sk.sign(&ruling_digest(&setup_hash, outcome)).to_bytes(),
        }
    }
    /// Valid for this setup: same setup hash, signature under the setup's arbiter id.
    pub fn verify(&self, setup: &EscrowSetup) -> Result<(), String> {
        if self.setup_hash != setup.setup_hash().map_err(|e| e.to_string())? {
            return Err("ruling is for another escrow".into());
        }
        let vk =
            EdVerifyingKey::from_bytes(&setup.arbiter_id).map_err(|_| "arbiter id".to_string())?;
        vk.verify_strict(
            &ruling_digest(&self.setup_hash, self.outcome),
            &EdSig::from_bytes(&self.sig),
        )
        .map_err(|_| "ruling signature does not verify under the setup's arbiter id".into())
    }
    pub fn to_json(&self) -> J {
        json!({"format": RULING_FORMAT, "setup_hash": hex::encode(self.setup_hash), "outcome": self.outcome.name(), "sig": hex::encode(self.sig)})
    }
    pub fn from_json(j: &J) -> Result<Ruling, Error> {
        if !crate::format_ok(RULING_FORMAT, j["format"].as_str()) {
            return Err(Error::Other(format!("not a {RULING_FORMAT} file")));
        }
        let sig: [u8; 64] = hex::decode(j["sig"].as_str().unwrap_or(""))
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| Error::Other("ruling sig: 64-byte hex expected".into()))?;
        Ok(Ruling {
            setup_hash: hex32(j, "setup_hash")?,
            outcome: Outcome::parse(j["outcome"].as_str().unwrap_or(""))?,
            sig,
        })
    }
}

/// New arbiter identity key file (0600, `create_new`); returns the public key.
pub fn new_arbiter_key(path: &Path) -> Result<[u8; 32], Error> {
    let mut b = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut b);
    let sk = EdSigningKey::from_bytes(&b);
    let pk = sk.verifying_key().to_bytes();
    let j = json!({"format": ARBITER_KEY_FORMAT, "secret": hex::encode(b), "public": hex::encode(pk),
                   "warning": "SECRET: arbiter identity key (signs escrow rulings). Never commit."});
    treasury::write_new(
        path,
        serde_json::to_string_pretty(&j).unwrap().as_bytes(),
        0o600,
    )?;
    Ok(pk)
}

pub fn load_arbiter_key(path: &Path) -> Result<EdSigningKey, Error> {
    treasury::check_private(path)?;
    let t = std::fs::read_to_string(path)
        .map_err(|e| Error::Keys(format!("{}: {e}", path.display())))?;
    let j: J = serde_json::from_str(&t).map_err(kerr)?;
    if !crate::format_ok(ARBITER_KEY_FORMAT, j["format"].as_str()) {
        return Err(Error::Keys(format!("not a {ARBITER_KEY_FORMAT} file")));
    }
    let sk = EdSigningKey::from_bytes(&hex32(&j, "secret")?);
    if sk.verifying_key().to_bytes() != hex32(&j, "public")? {
        return Err(Error::Keys(
            "arbiter key file: public key does not match the secret".into(),
        ));
    }
    Ok(sk)
}

// ------------------------------------------------------------------------------------------ journal

/// One-outcome-per-deal journal of a party (like the treasury's P10): lines `hex(setup_hash) outcome hex(sighash)`,
/// appended and fsynced **before** a signature share leaves the party. Once a party has a record for an escrow
/// with one outcome, it never signs the other outcome for that escrow. The same outcome may be signed again
/// (another sighash: e.g. the first transaction expired) — every such transaction pays the same recipient.
pub struct EscrowJournal {
    path: Option<PathBuf>,
    recs: Vec<([u8; 32], Outcome, [u8; 32])>,
}

impl EscrowJournal {
    pub fn in_memory() -> Self {
        EscrowJournal {
            path: None,
            recs: vec![],
        }
    }

    /// Opens (or starts) a journal file. A malformed line, or two outcomes for one escrow, is an error.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut recs = vec![];
        match std::fs::read_to_string(path) {
            Ok(t) => {
                for (n, line) in t.lines().enumerate() {
                    let f: Vec<&str> = line.split(' ').collect();
                    let h = |s: &str| {
                        hex::decode(s)
                            .ok()
                            .and_then(|v| <[u8; 32]>::try_from(v).ok())
                    };
                    let (Some(sh), Ok(o), Some(sg)) = (
                        f.first().and_then(|s| h(s)),
                        Outcome::parse(f.get(1).unwrap_or(&"")),
                        f.get(2).and_then(|s| h(s)),
                    ) else {
                        return Err(format!("{} line {}: bad record", path.display(), n + 1));
                    };
                    if f.len() != 3 {
                        return Err(format!("{} line {}: bad record", path.display(), n + 1));
                    }
                    if recs.iter().any(|(s, p, _)| *s == sh && *p != o) {
                        return Err(format!(
                            "{} line {}: two outcomes for one escrow",
                            path.display(),
                            n + 1
                        ));
                    }
                    recs.push((sh, o, sg));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        Ok(EscrowJournal {
            path: Some(path.to_path_buf()),
            recs,
        })
    }

    /// The outcome this party has signed for the escrow, if any.
    pub fn signed(&self, setup_hash: &[u8; 32]) -> Option<Outcome> {
        self.recs
            .iter()
            .find(|(s, _, _)| s == setup_hash)
            .map(|(_, o, _)| *o)
    }

    /// Refuses an outcome flip; otherwise appends + fsyncs the record (no-op for an identical record).
    pub fn record(
        &mut self,
        setup_hash: [u8; 32],
        o: Outcome,
        sighash: [u8; 32],
    ) -> Result<(), Refusal> {
        if let Some(prev) = self.signed(&setup_hash) {
            if prev != o {
                return Err(Refusal::OutcomeFlip(prev));
            }
        }
        if self.recs.contains(&(setup_hash, o, sighash)) {
            return Ok(());
        }
        if let Some(p) = &self.path {
            let j = |e: std::io::Error| Refusal::Journal(e.to_string());
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(p)
                .map_err(j)?;
            writeln!(
                f,
                "{} {} {}",
                hex::encode(setup_hash),
                o.name(),
                hex::encode(sighash)
            )
            .map_err(j)?;
            f.sync_all().map_err(j)?;
        }
        self.recs.push((setup_hash, o, sighash));
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------ outcome PCZT

/// What [`build_outcome`] produced (unproven) / [`prepare`] (proven).
pub struct Prepared {
    pub pczt: Pczt,
    pub outcome: Outcome,
    pub fee: u64,
    /// Value paid out in total (= Σ escrow notes − fee).
    pub value: u64,
    pub total_in: u64,
    /// Action of the first payout ([`EscrowSetup::payouts`] order: buyer first).
    pub recipient_action: usize,
    /// Every payout: (action, recipient, value), in [`EscrowSetup::payouts`] order.
    pub payouts: Vec<(usize, Address, u64)>,
    pub notes: Vec<OwnedNote>,
    pub anchor_height: u64,
    pub target_height: u64,
    pub expiry_height: u64,
}

/// Coordinator: the outcome PCZT over `notes` (all of them) with witnesses `w` (not proven). One output to the
/// outcome's recipient with everything minus the ZIP-317 fee, no change, outgoing ciphertext under the escrow OVK.
/// `paid`: Σ of `notes` with this setup's deposit memo ([`buyer_paid`]); only used with a collateral.
pub fn build_outcome(
    setup: &EscrowSetup,
    notes: &[OwnedNote],
    w: &Witnessed,
    o: Outcome,
    tip: u64,
    paid: u64,
    arb: Option<&ArbFee>,
) -> Result<Prepared, Error> {
    if notes.is_empty() {
        return Err(Error::Other("escrow has no confirmed unspent notes".into()));
    }
    let fvk = setup.fvk()?;
    setup.check_outcome_allowed(o)?;
    setup.check_paid(o, paid)?;
    let total: u64 = notes.iter().map(OwnedNote::value).sum();
    // ZIP-317 counts max(spends, outputs, 2) actions: one or two payouts cost the same; the arbiter's fee output
    // (D-86) may be a third, which can raise the fee — then the formula is evaluated again with that fee.
    let (_fee, value, pay) = outcome_plan(setup, total, notes.len(), o, paid, arb)?;
    let outs: Vec<Out> = pay
        .iter()
        .map(|(to, v)| {
            Ok(Out {
                to: *to,
                value: *v,
                memo: setup.payout_memo(o, to, *v, arb)?,
            })
        })
        .collect::<Result<_, Error>>()?;
    let b = spend::build_pczt_with(
        &setup.net,
        &fvk,
        notes,
        w,
        &outs,
        None,
        Some(fvk.to_ovk(Scope::External)),
        tip,
    )?;
    Ok(Prepared {
        pczt: b.pczt,
        outcome: o,
        fee: b.fee,
        value,
        total_in: total,
        recipient_action: b.output_actions[0],
        payouts: pay
            .iter()
            .zip(&b.output_actions)
            .map(|((to, v), a)| (*a, *to, *v))
            .collect(),
        notes: notes.to_vec(),
        anchor_height: w.anchor_height,
        target_height: b.target_height,
        expiry_height: b.expiry_height,
    })
}

/// Payout outputs `(recipient, zat)` of the formula.
pub type Payouts = Vec<(Address, u64)>;

/// Fee, value paid out and the payout formula for `n_notes` spent notes worth `total`: the ZIP-317 fee for
/// `max(n_notes, outputs, 2)` actions, where the outputs are the formula's own (two, or three with an arbiter fee).
pub fn outcome_plan(
    setup: &EscrowSetup,
    total: u64,
    n_notes: usize,
    o: Outcome,
    paid: u64,
    arb: Option<&ArbFee>,
) -> Result<(u64, u64, Payouts), Error> {
    let mut outs = 2;
    loop {
        let fee = spend::zip317_fee(n_notes, outs);
        if fee > setup.fee_cap {
            return Err(Error::Other(format!(
                "ZIP-317 fee {fee} zat exceeds the escrow fee cap {}",
                setup.fee_cap
            )));
        }
        let value = total.checked_sub(fee).filter(|v| *v > 0).ok_or_else(|| {
            Error::Other(format!(
                "escrow holds {total} zat, not more than the fee {fee}"
            ))
        })?;
        let pay = setup.payouts(o, value, paid, arb)?;
        if pay.len() <= outs {
            return Ok((fee, value, pay));
        }
        if outs == 3 {
            return Err(Error::Other(
                "payout formula gives more than three outputs".into(),
            ));
        }
        outs = 3;
    }
}

/// Coordinator over lightwalletd: all unspent escrow notes with ≥ `min_conf`, witness at the tip, build, prove.
pub fn prepare(
    src: &LightwalletdSource,
    setup: &EscrowSetup,
    o: Outcome,
    min_conf: u64,
    arb: Option<&ArbFee>,
) -> Result<Prepared, Error> {
    if src.net != setup.net {
        return Err(Error::Network(
            "escrow and lightwalletd are on different networks".into(),
        ));
    }
    let (notes, tip) = spend::unspent_notes(src, &setup.fvk()?, setup.birthday, min_conf)?;
    if notes.is_empty() {
        return Err(Error::Other(format!("escrow has no unspent notes with ≥ {min_conf} confirmations (not funded, or already spent)")));
    }
    let w = spend::witness(src, &notes, tip)?;
    let paid = buyer_paid(src, setup, &notes)?;
    let mut p = build_outcome(setup, &notes, &w, o, tip, paid, arb)?;
    p.pczt = spend::prove(p.pczt)?;
    Ok(p)
}

// ------------------------------------------------------------------------------------------ signer policy

/// Why a party consents to sign (its own decision, never the coordinator's).
#[derive(Clone, Debug)]
pub enum Consent {
    /// Buyer: `release` only with `confirms_receipt` (it chose to confirm receipt); `refund` is in its favour.
    Buyer { confirms_receipt: bool },
    /// Seller: `refund` only with `agrees_refund` (it chose to give the money back); `release` is in its favour.
    Seller { agrees_refund: bool },
    /// Arbiter: only the outcome named in a ruling signed by the setup's arbiter id for this escrow.
    Arbiter { ruling: Option<Ruling> },
    /// D-84 arbiter of a sealed escrow: only the outcome named in a hybrid ruling of the arbiter that the party's
    /// OWN replay of the forum chain shows as `ArbiterAssigned` for this setup (`assigned` = its ID and keys).
    ArbiterSealed {
        ruling: Option<crate::sealed::SealedRuling>,
        assigned: Option<crate::sealed::AssignedArbiter>,
    },
}

impl Consent {
    pub fn role(&self) -> Role {
        match self {
            Consent::Buyer { .. } => Role::Buyer,
            Consent::Seller { .. } => Role::Seller,
            Consent::Arbiter { .. } | Consent::ArbiterSealed { .. } => Role::Arbiter,
        }
    }
}

/// A party's own context: its decision and its own view of the chain (own lightwalletd, not the coordinator's).
pub struct SignerCtx<'a> {
    pub setup: &'a EscrowSetup,
    /// The outcome this party is asked, and agrees, to sign.
    pub outcome: Outcome,
    pub consent: Consent,
    /// Own tip and the consensus branch id at it.
    pub zc_tip: u64,
    pub branch_id: u32,
    /// Own list of the escrow's unspent notes (≥ the party's confirmations).
    pub own_notes: &'a [OwnedNote],
    /// D-85: Σ of `own_notes` carrying this setup's deposit memo — what the buyer paid in, from the party's OWN
    /// scan ([`buyer_paid`]; full memos via its own lightwalletd). Only used with a collateral (0 otherwise).
    pub buyer_paid: u64,
    /// D-86: `Some` iff the outcome is signed by the assigned arbiter under its ruling — its fee snapshot and payout
    /// receiver from the party's OWN replay of the forum chain (`arbiter.assigned.json`).
    pub arb_fee: Option<ArbFee>,
}

/// Why a party refuses (before FROST round 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Consent rule of the role not met (no confirmation / no ruling / bad ruling / ruling for another outcome).
    Consent(String),
    /// Data in another pool than Ironwood, or no Ironwood bundle.
    Pool,
    /// Branch id ≠ own, or expiry outside `(tip, tip + 1 + 40]`.
    Expiry,
    /// A spend that is not one of this escrow's own unspent notes (index, reason).
    Spend(usize, String),
    /// The PCZT does not spend exactly the escrow's unspent notes (own view).
    NotAllNotes,
    /// Release of an escrow holding less than the deal amount.
    Underfunded {
        total: u64,
        amount: u64,
    },
    /// An output's fields do not reproduce its `cmx` / `cv_net` (index).
    OutputUnverified(usize),
    /// A non-zero output to anyone but the outcome's recipient (index).
    ForeignOutput(usize),
    /// Not exactly one output to the recipient, or wrong value.
    Payout(String),
    /// Recipient output does not recover with the escrow OVK to the expected note and memo.
    Memo(usize),
    /// Negative value balance, above the cap, or above the conventional fee of the bundle.
    Fee(u64),
    /// This party already signed the other outcome for this escrow (journal).
    OutcomeFlip(Outcome),
    Journal(String),
    Malformed(String),
}

/// A PCZT this party approved: its own sighash and spends (from its own copy), recorded in its journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approved {
    pub sighash: [u8; 32],
    pub spends: Vec<SpendToSign>,
    pub recipient_action: usize,
    /// Total paid out (Σ payouts).
    pub value: u64,
    pub fee: u64,
    pub total_in: u64,
    /// (action, value) of every payout, in [`EscrowSetup::payouts`] order.
    pub payouts: Vec<(usize, u64)>,
}

fn consent_ok(ctx: &SignerCtx<'_>, setup_hash: &[u8; 32]) -> Result<(), Refusal> {
    match (&ctx.consent, ctx.outcome) {
        (Consent::Buyer { confirms_receipt: false }, Outcome::Release) => Err(Refusal::Consent("buyer signs release only after confirming receipt".into())),
        (Consent::Seller { agrees_refund: false }, Outcome::Refund) => Err(Refusal::Consent("seller signs refund only when it agrees to refund".into())),
        (Consent::Seller { .. }, Outcome::Compensate(_)) => {
            Err(Refusal::Consent("compensation out of the seller's collateral is paid only under an arbiter ruling (arbiter + buyer)".into()))
        }
        (Consent::Arbiter { .. }, _) if ctx.setup.sealed.is_some() => {
            Err(Refusal::Consent("sealed escrow (D-84): the arbiter signs only under ArbiterAssigned with a hybrid ruling".into()))
        }
        (Consent::ArbiterSealed { ruling, assigned }, o) => crate::sealed::consent(ctx.setup, setup_hash, ruling.as_ref(), assigned.as_ref(), o).map_err(Refusal::Consent),
        (Consent::Arbiter { ruling: None }, _) => Err(Refusal::Consent("arbiter signs only an outcome named in a signed ruling".into())),
        (Consent::Arbiter { ruling: Some(r) }, o) => {
            r.verify(ctx.setup).map_err(Refusal::Consent)?;
            if r.setup_hash != *setup_hash || r.outcome != o {
                return Err(Refusal::Consent(format!("the ruling names {}, not {}", r.outcome.name(), o.name())));
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The signer policy of one party, run on ITS OWN copy of the PCZT before FROST round 1:
/// - consent rule of its role ([`Consent`]) for the outcome it agreed to;
/// - Ironwood only (no transparent / Sapling / Orchard data); branch id = the one its own lightwalletd reports;
///   `tip < expiry ≤ tip + 1 + 40` (own tip);
/// - every spend without a signature: value present and > 0, `nullifier` and `rk` verify against the escrow FVK
///   (so `rk = ak + [α]G` of THIS group, `ak` = group key), and the nullifier is one of the party's own unspent
///   escrow notes with the same value; spends already signed (padding dummies) must carry value 0; the spent
///   nullifiers are exactly the party's own unspent set (everything is spent, nothing left behind);
/// - every action's output reproduces its `cmx` and `cv_net`; exactly one non-zero output, to the outcome's
///   recipient (seller payout UA / buyer refund UA), no other non-zero output (no change);
/// - that output recovers with the escrow OVK to the same recipient and value and to the memo
///   `H_esc(Release|Refund, setup_hash)`;
/// - fee = value balance ≥ 0, ≤ the setup's fee cap and ≤ the ZIP-317 conventional fee for the bundle's
///   action count; recipient value = Σ spent − fee; `release` also needs Σ spent ≥ the deal amount;
/// - then the journal (no outcome flip; fsync) and the party's own sighash and spend list.
pub fn check_outcome(
    ctx: &SignerCtx<'_>,
    pczt: &Pczt,
    journal: &mut EscrowJournal,
) -> Result<Approved, Refusal> {
    let setup = ctx.setup;
    let m = |e: Error| Refusal::Malformed(e.to_string());
    let setup_hash = setup.setup_hash().map_err(m)?;
    consent_ok(ctx, &setup_hash)?;
    if let Some(prev) = journal.signed(&setup_hash) {
        if prev != ctx.outcome {
            return Err(Refusal::OutcomeFlip(prev));
        }
    }
    if pczt.has_data_in_pool(PoolType::TRANSPARENT)
        || pczt.has_data_in_pool(PoolType::SAPLING)
        || pczt.has_data_in_pool(PoolType::ORCHARD)
        || !pczt.has_data_in_pool(PoolType::IRONWOOD)
    {
        return Err(Refusal::Pool);
    }
    let gl = pczt.global();
    let exp = u64::from(*gl.expiry_height());
    if *gl.consensus_branch_id() != ctx.branch_id
        || exp <= ctx.zc_tip
        || exp > ctx.zc_tip + 1 + MAX_EXPIRY_DELTA
    {
        return Err(Refusal::Expiry);
    }
    let fvk = setup.fvk().map_err(m)?;
    setup
        .check_outcome_allowed(ctx.outcome)
        .map_err(|e| Refusal::Consent(e.to_string()))?;
    if setup.collateral > 0 {
        let own_total = ctx.own_notes.iter().map(OwnedNote::value).sum::<u64>();
        if ctx.buyer_paid > own_total {
            return Err(Refusal::Malformed(
                "buyer_paid exceeds the escrow notes of my own view".into(),
            ));
        }
        if setup.check_paid(ctx.outcome, ctx.buyer_paid).is_err() {
            return Err(Refusal::Underfunded {
                total: ctx.buyer_paid,
                amount: setup.amount,
            });
        }
    }
    let mut found: Result<BundleCheck, Refusal> = Err(Refusal::Pool);
    let mut proof: Result<(), Refusal> = Err(Refusal::Pool);
    Verifier::new(pczt.clone())
        .with_ironwood::<(), _>(|b| {
            found = check_bundle(ctx, &fvk, b);
            if found.is_ok() {
                proof = check_proof(b);
            }
            Ok(())
        })
        .map_err(|e: OrchardError<()>| Refusal::Malformed(format!("{e:?}")))?;
    let (payouts, fee, total_in) = found?;
    let (recipient_action, value) = (payouts[0].0, payouts.iter().map(|p| p.1).sum());
    if ctx.outcome == Outcome::Release && total_in < setup.amount {
        return Err(Refusal::Underfunded {
            total: total_in,
            amount: setup.amount,
        });
    }
    // А-62 (7): last, after the cheap checks: a share is given only for a bundle whose Halo 2 proof verifies
    proof?;
    let sighash = frost_spend::sighash(pczt).map_err(m)?;
    let spends = frost_spend::spends_to_sign(pczt).map_err(m)?;
    if spends.is_empty() {
        return Err(Refusal::Malformed("nothing to sign".into()));
    }
    journal.record(setup_hash, ctx.outcome, sighash)?;
    Ok(Approved {
        sighash,
        spends,
        recipient_action,
        value,
        fee,
        total_in,
        payouts,
    })
}

/// А-62 (7), recommendation 1 of the review: the bundle's Halo 2 proof must verify against its own actions, anchor
/// and flags before a share is given. Proofs are not in the sighash, so a bad proof never let anyone take more than
/// the agreed outcome, but a share given for it was wasted: the outcome journal pins the outcome and the coordinator
/// had to come back. The anchor itself (a real Ironwood root) is checked by the network; a bogus one only stalls.
fn check_proof(b: &orchard::pczt::Bundle) -> Result<(), Refusal> {
    if *b.anchor_deferred() {
        return Err(Refusal::Malformed(
            "the anchor is deferred: no proof to check yet".into(),
        ));
    }
    let p = b.zkproof().as_ref().ok_or_else(|| {
        Refusal::Malformed("no Halo 2 proof in the PCZT: it is checked before any share".into())
    })?;
    let inst = b
        .actions()
        .iter()
        .map(|a| {
            orchard::circuit::Instance::from_parts(
                *b.anchor(),
                a.cv_net().clone(),
                *a.spend().nullifier(),
                a.spend().rk().clone(),
                *a.output().cmx(),
                *b.flags(),
            )
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| Refusal::Malformed("an action has an identity rk".into()))?;
    p.verify(spend::verifying_key(), &inst)
        .map_err(|e| Refusal::Malformed(format!("the Halo 2 proof does not verify: {e:?}")))
}

/// What [`check_bundle`] found: payouts (action, value) in formula order, fee, Σ spent.
type BundleCheck = (Vec<(usize, u64)>, u64, u64);

fn check_bundle(
    ctx: &SignerCtx<'_>,
    fvk: &FullViewingKey,
    b: &orchard::pczt::Bundle,
) -> Result<BundleCheck, Refusal> {
    let m = |e: Error| Refusal::Malformed(e.to_string());
    let mut parties = vec![
        ctx.setup.buyer_addr().map_err(m)?,
        ctx.setup.seller_addr().map_err(m)?,
    ];
    parties.extend(ctx.arb_fee.map(|a| a.to));
    if b.bundle_version().value_pool() != ValuePool::Ironwood {
        return Err(Refusal::Pool);
    }
    let own: BTreeMap<[u8; 32], u64> = ctx
        .own_notes
        .iter()
        .map(|n| (n.nullifier, n.value()))
        .collect();
    let mut spent = BTreeSet::new();
    let mut total_in = 0u64;
    let mut paid = vec![];
    for (i, a) in b.actions().iter().enumerate() {
        let s = a.spend();
        let v = s
            .value()
            .ok_or_else(|| Refusal::Spend(i, "spend value missing".into()))?
            .inner();
        if s.spend_auth_sig().is_some() {
            if v != 0 {
                return Err(Refusal::Spend(
                    i,
                    "pre-signed spend with value (not a padding dummy)".into(),
                ));
            }
        } else {
            if v == 0 {
                return Err(Refusal::Spend(i, "zero-value spend to sign".into()));
            }
            s.verify_nullifier(Some(fvk))
                .map_err(|e| Refusal::Spend(i, format!("nullifier: {e:?}")))?;
            s.verify_rk(Some(fvk)).map_err(|e| {
                Refusal::Spend(i, format!("rk is not ak + [alpha]G of this escrow: {e:?}"))
            })?;
            let nf = s.nullifier().to_bytes();
            if own.get(&nf) != Some(&v) {
                return Err(Refusal::Spend(
                    i,
                    "not one of the escrow's unspent notes in my own view".into(),
                ));
            }
            if !spent.insert(nf) {
                return Err(Refusal::Spend(i, "note spent twice".into()));
            }
            total_in = total_in
                .checked_add(v)
                .ok_or_else(|| Refusal::Malformed("value overflow".into()))?;
        }
        let out = a.output();
        out.verify_note_commitment(s)
            .map_err(|_| Refusal::OutputUnverified(i))?;
        a.verify_cv_net()
            .map_err(|_| Refusal::OutputUnverified(i))?;
        let (Some(rcpt), Some(ov)) = (out.recipient(), out.value()) else {
            return Err(Refusal::OutputUnverified(i));
        };
        if ov.inner() == 0 {
            continue;
        }
        if !parties.contains(rcpt) {
            return Err(Refusal::ForeignOutput(i));
        }
        paid.push((i, *rcpt, ov.inner()));
    }
    if spent != own.keys().copied().collect::<BTreeSet<_>>() {
        return Err(Refusal::NotAllNotes);
    }
    let (fee, sign) = b.value_sum().magnitude_sign();
    let conventional = spend::zip317_fee(b.actions().len(), b.actions().len());
    if matches!(sign, Sign::Negative) || fee > ctx.setup.fee_cap || fee > conventional {
        return Err(Refusal::Fee(fee));
    }
    let avail = total_in
        .checked_sub(fee)
        .filter(|v| *v > 0)
        .ok_or_else(|| {
            Refusal::Payout(format!(
                "escrow notes {total_in} zat do not cover the fee {fee}"
            ))
        })?;
    // D-85: the outputs are exactly the payout formula's, one per recipient (no split, no extra output).
    let want = ctx
        .setup
        .payouts(ctx.outcome, avail, ctx.buyer_paid, ctx.arb_fee.as_ref())
        .map_err(|e| Refusal::Payout(e.to_string()))?;
    if paid.len() != want.len() {
        return Err(Refusal::Payout(format!(
            "{} payout outputs, the formula gives {}",
            paid.len(),
            want.len()
        )));
    }
    let ovk = fvk.to_ovk(Scope::External);
    let mut out = vec![];
    for (to, v) in &want {
        let [(p, _, pv)] = paid
            .iter()
            .filter(|(_, r, _)| r == to)
            .copied()
            .collect::<Vec<_>>()[..]
        else {
            return Err(Refusal::Payout(
                "not exactly one output per recipient of the payout formula".into(),
            ));
        };
        if pv != *v {
            return Err(Refusal::Payout(format!(
                "output {p} pays {pv} zat, the formula gives {v} (Σ notes {total_in} − fee {fee})"
            )));
        }
        let memo = ctx
            .setup
            .payout_memo(ctx.outcome, to, pv, ctx.arb_fee.as_ref())
            .map_err(m)?;
        match b.actions()[p].recover_output_with_ovk(&ovk, *b.bundle_version()) {
            Ok(Some((note, addr, mm)))
                if addr == *to && note.value().inner() == pv && mm == memo =>
            {
                out.push((p, pv))
            }
            _ => return Err(Refusal::Memo(p)),
        }
    }
    Ok((out, fee, total_in))
}

// ------------------------------------------------------------------------------------------ FROST signing

/// One signing party: its share, its own context (decision + view) and its journal.
pub struct Party<'a> {
    pub kp: KeyPackage,
    pub ctx: SignerCtx<'a>,
    pub journal: &'a mut EscrowJournal,
}

/// Signing failed: a party refused (before round 1), or FROST/application failed.
#[derive(Debug)]
pub enum SignError {
    Refused(Role, Refusal),
    Frost(Error),
}

impl std::fmt::Display for SignError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SignError::Refused(r, x) => write!(f, "{} refuses: {x:?}", r.name()),
            SignError::Frost(e) => write!(f, "FROST: {e}"),
        }
    }
}

/// Coordinator + parties (bench: one process). Each party gets its OWN copy of the PCZT (serialized and parsed
/// again), runs [`check_outcome`] on it, and only then starts a [`SeatSession`] with its own sighash and its own
/// spend list (А-25.12). Round 2, aggregation under each `rk` (shares verified), application to the coordinator's
/// PCZT (the Signer role re-checks each signature against the PCZT's own sighash). Returns the signed PCZT.
pub fn sign_outcome(
    pczt: &Pczt,
    setup: &EscrowSetup,
    parties: Vec<Party<'_>>,
) -> Result<(Pczt, Vec<Approved>), SignError> {
    let fe = SignError::Frost;
    let bytes = pczt
        .clone()
        .serialize()
        .map_err(|e| fe(Error::Other(format!("PCZT serialize: {e:?}"))))?;
    let mut sessions = vec![];
    let mut approvals = vec![];
    for p in parties {
        let role = p.ctx.consent.role();
        if !std::ptr::eq(p.ctx.setup, setup)
            && p.ctx.setup.setup_hash().ok() != setup.setup_hash().ok()
        {
            return Err(SignError::Refused(
                role,
                Refusal::Consent("context of another escrow".into()),
            ));
        }
        check_share(setup, role, &p.kp)
            .map_err(|e| SignError::Refused(role, Refusal::Consent(e.to_string())))?;
        let own =
            Pczt::parse(&bytes).map_err(|e| fe(Error::Malformed(format!("PCZT parse: {e:?}"))))?;
        let a = check_outcome(&p.ctx, &own, p.journal).map_err(|r| SignError::Refused(role, r))?;
        let (s, c) = SeatSession::start(p.kp, a.sighash, a.spends.clone()).map_err(fe)?;
        sessions.push((s, c));
        approvals.push(a);
    }
    let first = approvals
        .first()
        .ok_or_else(|| fe(Error::Other("no signing party".into())))?
        .clone();
    if approvals
        .iter()
        .any(|a| a.sighash != first.sighash || a.spends != first.spends)
    {
        return Err(fe(Error::Other(
            "parties computed different sighashes / spend lists".into(),
        )));
    }
    let n = first.spends.len();
    let mut comms: Vec<BTreeMap<ParticipantId, SigningCommitments>> = vec![BTreeMap::new(); n];
    for (s, c) in &sessions {
        for (k, c) in c.iter().enumerate() {
            comms[k].insert(s.id(), *c);
        }
    }
    let mut shares: Vec<BTreeMap<ParticipantId, SignatureShare>> = vec![BTreeMap::new(); n];
    for (s, _) in sessions {
        let id = s.id();
        for (k, sh) in s.sign(&comms).map_err(fe)?.into_iter().enumerate() {
            shares[k].insert(id, sh);
        }
    }
    let sigs =
        frost_spend::aggregate_all(&first.sighash, &first.spends, &comms, &shares, &setup.pkp)
            .map_err(fe)?;
    let signed =
        frost_spend::apply(pczt.clone(), &first.sighash, &first.spends, &sigs).map_err(fe)?;
    Ok((signed, approvals))
}

/// D-85: Σ of `notes` whose full memo (own `GetTransaction`, decrypted with the escrow IVK) is this setup's deposit
/// memo — what the buyer paid in. 0 without a collateral (not needed, no extra queries).
pub fn buyer_paid(
    src: &LightwalletdSource,
    setup: &EscrowSetup,
    notes: &[OwnedNote],
) -> Result<u64, Error> {
    if setup.collateral == 0 {
        return Ok(0);
    }
    let fvk = setup.fvk()?;
    let want = setup.deposit_memo()?;
    let mut paid = 0u64;
    for n in notes {
        if full_memo(src, &fvk, n)? == want {
            paid = paid
                .checked_add(n.value())
                .ok_or_else(|| Error::Malformed("value overflow".into()))?;
        }
    }
    Ok(paid)
}

/// A party's own view over its own lightwalletd: tip, branch id at the tip (`GetLightdInfo`), and the escrow's
/// unspent notes with ≥ `min_conf` confirmations.
pub fn own_view(
    src: &LightwalletdSource,
    setup: &EscrowSetup,
    min_conf: u64,
) -> Result<(u64, u32, Vec<OwnedNote>), Error> {
    if src.net != setup.net {
        return Err(Error::Network(
            "escrow and lightwalletd are on different networks".into(),
        ));
    }
    let info = src.refresh_info()?;
    let branch = u32::from_str_radix(&info.consensus_branch_id, 16)
        .map_err(|_| Error::Malformed("consensus branch id".into()))?;
    let (notes, tip) = spend::unspent_notes(src, &setup.fvk()?, setup.birthday, min_conf)?;
    Ok((tip, branch, notes))
}

// ------------------------------------------------------------------------------------------ status / verify

/// One note received by the escrow.
#[derive(Clone, Debug)]
pub struct EscrowNote {
    pub note: OwnedNote,
    pub confirmations: u64,
    pub spent: bool,
    /// Full memo (`GetTransaction` + decryption with the escrow IVK) equals the deposit memo of this setup.
    pub deposit_memo: bool,
    /// D-85: the memo is this setup's collateral memo (the seller's collateral).
    pub collateral_memo: bool,
}

/// Escrow status from the escrow FVK: every received note since the birthday, confirmations, spent or not.
pub struct Status {
    pub tip: u64,
    pub notes: Vec<EscrowNote>,
}

impl Status {
    pub fn unspent(&self, min_conf: u64) -> u64 {
        self.notes
            .iter()
            .filter(|n| !n.spent && n.confirmations >= min_conf)
            .map(|n| n.note.value())
            .sum()
    }
    pub fn deposited(&self) -> u64 {
        self.notes
            .iter()
            .filter(|n| n.deposit_memo)
            .map(|n| n.note.value())
            .sum()
    }
    /// Unspent collateral-memo notes with ≥ `min_conf` confirmations (D-85).
    pub fn collateral_unspent(&self, min_conf: u64) -> u64 {
        self.notes
            .iter()
            .filter(|n| n.collateral_memo && !n.spent && n.confirmations >= min_conf)
            .map(|n| n.note.value())
            .sum()
    }
}

pub fn status(src: &LightwalletdSource, setup: &EscrowSetup) -> Result<Status, Error> {
    let fvk = setup.fvk()?;
    let (tip, _) = src.latest()?;
    if setup.birthday > tip {
        return Ok(Status { tip, notes: vec![] });
    }
    let blocks = src.blocks(setup.birthday, tip)?;
    let revealed: BTreeSet<[u8; 32]> = blocks.iter().flat_map(|b| b.nullifiers()).collect();
    let want = setup.deposit_memo()?;
    let coll = setup.collateral_memo()?;
    let mut out = vec![];
    for n in spend::notes_in(&fvk, &blocks) {
        let memo = full_memo(src, &fvk, &n)?;
        out.push(EscrowNote {
            confirmations: tip + 1 - n.height,
            spent: revealed.contains(&n.nullifier),
            deposit_memo: memo == want,
            collateral_memo: setup.collateral > 0 && memo == coll,
            note: n,
        });
    }
    Ok(Status { tip, notes: out })
}

fn full_memo(
    src: &LightwalletdSource,
    fvk: &FullViewingKey,
    n: &OwnedNote,
) -> Result<[u8; 512], Error> {
    use orchard::keys::PreparedIncomingViewingKey;
    use orchard::note_encryption::IronwoodDomain;
    let tx = crate::lwd::parse_tx(&src.raw_transaction_at(&n.txid, n.height)?)?;
    let b = tx
        .ironwood_bundle()
        .ok_or_else(|| Error::Malformed("no Ironwood bundle".into()))?;
    let a = b
        .actions()
        .get(usize::from(n.action_idx))
        .ok_or_else(|| Error::Malformed("action index".into()))?;
    let ivk = PreparedIncomingViewingKey::new(&fvk.to_ivk(n.scope));
    zcash_note_encryption::try_note_decryption(&IronwoodDomain::for_action(a), &ivk, a)
        .map(|(_, _, m)| m)
        .ok_or_else(|| {
            Error::Malformed("escrow note does not decrypt in the full transaction".into())
        })
}

/// A mined outcome transaction checked from the chain: recovered with the escrow OVK, its non-zero outputs are
/// exactly the payout formula's for one outcome (buyer and/or seller, each with that outcome's memo).
#[derive(Clone, Debug)]
pub struct Verified {
    pub outcome: Outcome,
    pub height: u64,
    /// Total paid out.
    pub value: u64,
    /// Action of the first payout.
    pub action: usize,
    /// (action, recipient label, value) of every payout: "buyer refund UA", "seller payout UA", "arbiter fee UA".
    pub payouts: Vec<(usize, &'static str, u64)>,
    /// А-56: the payout receipt key (per-output OCK) of each entry of `payouts`, same order.
    pub receipts: Vec<[u8; 32]>,
}

/// `hint`: the outcome the caller expects (needed only for a compensation whose buyer share was capped).
/// `arb`: the assigned arbiter's fee and receiver (D-86) when the caller has it; outcomes with and without the fee
/// output are tried.
pub fn verify_tx(
    src: &LightwalletdSource,
    setup: &EscrowSetup,
    txid: &[u8; 32],
    hint: Option<Outcome>,
    arb: Option<&ArbFee>,
) -> Result<Verified, Error> {
    // А-54.5: mined or not from compact blocks, then the whole block's transactions: never this txid alone
    let Some(height) = src.mined_height(txid, setup.birthday)? else {
        return Err(Error::Other(format!("transaction is in no block since the escrow birthday {} (still in the mempool, or not this escrow's)", setup.birthday)));
    };
    let raw = src.raw_transaction_at(txid, height)?;
    let rec = crate::payout::recover_outputs(&setup.as_treasury(), &raw)?;
    let valued: Vec<_> = rec.iter().filter(|r| r.value > 0).collect();
    if valued.is_empty() || valued.len() > 3 {
        return Err(Error::Other(format!(
            "{} non-zero outputs recovered with the escrow OVK, one to three expected",
            valued.len()
        )));
    }
    let avail: u64 = valued.iter().map(|r| r.value).sum();
    let buyer = setup.buyer_addr()?.to_raw_address_bytes();
    // D-85: what the buyer had paid = deposit-memo notes this transaction spends (its nullifiers).
    let paid = if setup.collateral > 0 {
        let tx = crate::lwd::parse_tx(&raw)?;
        let nfs: BTreeSet<[u8; 32]> = tx
            .ironwood_bundle()
            .map(|b| {
                b.actions()
                    .iter()
                    .map(|a| a.nullifier().to_bytes())
                    .collect()
            })
            .unwrap_or_default();
        status(src, setup)?
            .notes
            .iter()
            .filter(|n| n.deposit_memo && nfs.contains(&n.note.nullifier))
            .map(|n| n.note.value())
            .sum()
    } else {
        0
    };
    // Candidate outcomes: release, refund, and (with a collateral) the compensation the buyer's share implies.
    let mut cands = vec![Outcome::Release, Outcome::Refund];
    if let Some(b) = valued.iter().find(|r| r.recipient == buyer) {
        if let Some(d) = b
            .value
            .checked_sub(if setup.collateral > 0 {
                paid
            } else {
                setup.amount
            })
            .filter(|d| *d > 0)
        {
            cands.push(Outcome::Compensate(d));
        }
    }
    cands.extend(hint);
    // With an arbiter fee output the buyer's share is net of the fee: also try the compensation it implies.
    if let (Some(a), Some(b)) = (arb, valued.iter().find(|r| r.recipient == buyer)) {
        let price = if setup.collateral > 0 {
            paid.min(setup.amount)
        } else {
            avail.min(setup.amount)
        };
        let f = setup.arb_fee(a.fee, price).unwrap_or(0);
        if let Some(d) = (b.value + f)
            .checked_sub(if setup.collateral > 0 {
                paid
            } else {
                setup.amount
            })
            .filter(|d| *d > 0)
        {
            cands.push(Outcome::Compensate(d));
        }
    }
    for o in cands {
        if setup.check_paid(o, paid).is_err() {
            continue;
        }
        for a in [None, arb] {
            let Ok(want) = setup.payouts(o, avail, paid, a) else {
                continue;
            };
            let mut got = vec![];
            for (to, v) in &want {
                let raw_to = to.to_raw_address_bytes();
                let memo = setup.payout_memo(o, to, *v, a)?;
                let label = if raw_to == buyer {
                    "buyer refund UA"
                } else if a.is_some_and(|a| a.to == *to) {
                    "arbiter fee UA"
                } else {
                    "seller payout UA"
                };
                if let [r] = valued
                    .iter()
                    .filter(|r| r.recipient == raw_to)
                    .collect::<Vec<_>>()[..]
                {
                    if r.value == *v && r.memo == memo {
                        got.push((r.action, label, r.value));
                    }
                }
            }
            if got.len() == want.len() && want.len() == valued.len() {
                let receipts = got
                    .iter()
                    .map(|(act, _, _)| crate::payout::receipt_ock(&setup.as_treasury(), &raw, *act))
                    .collect::<Result<_, _>>()?;
                return Ok(Verified {
                    outcome: o,
                    height,
                    value: avail,
                    action: got[0].0,
                    payouts: got,
                    receipts,
                });
            }
        }
    }
    Err(Error::Other(
        "the recovered outputs match no payout formula of this escrow (recipients, values or memo)"
            .into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_names_roundtrip() {
        for o in [
            Outcome::Release,
            Outcome::Refund,
            Outcome::Compensate(1),
            Outcome::Compensate(250_000),
        ] {
            assert_eq!(Outcome::parse(&o.name()).unwrap(), o);
        }
        for bad in [
            "compensate:0",
            "compensate:",
            "compensate:+5",
            "compensate:05",
            "compensate:-1",
            "Compensate:5",
            "split",
        ] {
            assert!(Outcome::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(
            Outcome::Compensate(0x0102).encode(),
            vec![3, 2, 1, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(Outcome::Refund.encode(), vec![2]);
    }

    #[test]
    fn h_esc_domains_separate() {
        let x = [7u8; 32];
        let all = [
            DOM_SETUP,
            DOM_DEPOSIT,
            DOM_RELEASE,
            DOM_REFUND,
            DOM_RULING,
            DOM_COLLATERAL,
            DOM_COMPENSATE,
        ]
        .map(|d| h_esc(d, &[&x]));
        let set: BTreeSet<_> = all.iter().collect();
        assert_eq!(set.len(), 7);
        // length prefix: moving a byte between domain and data changes the hash
        assert_ne!(h_esc("ab", &[b"c"]), h_esc("a", &[b"bc"]));
        // fixed vector (BLAKE2b-256, personal "ZKF_EscrowH_v1\0\0", input 0x02 "ab" "c")
        let mut p = [0u8; 16];
        p[..14].copy_from_slice(H_ESC_PERSONAL);
        let want = blake2b_simd::Params::new()
            .hash_length(32)
            .personal(&p)
            .hash(b"\x02abc");
        assert_eq!(&h_esc("ab", &[b"c"])[..], want.as_bytes());
    }
}
