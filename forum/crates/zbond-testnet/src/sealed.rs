//! D-84 deal escrow with a **sealed arbiter seat** (`docs/architecture/53-…`, `docs/spec/escrow/ES-1.md`).
//!
//! Same Zcash side as D-83 ([`crate::escrow`]: FROST 2-of-3 in Ironwood, coordinator PCZT, per-party signer policy,
//! one-outcome journal), but:
//! - the FROST group comes from a **two-dealer DKG of buyer and seller only** ([`zbond_escrow_seal`]); nobody holds
//!   seat 3 — its share `s_3 = f_1(3) + f_2(3)` is Feldman-shared to the forum validator committee and sealed under
//!   their PQ KEM keys (`EscrowSeal` on the forum chain);
//! - the setup is **v2**: the D-83 `arbiter_id` is replaced by a [`SealedBinding`] (forum `chain_id`, both forum
//!   IDs, the four Feldman commitments, committee threshold/size), so `setup_hash` binds the commitments every
//!   validator checks its piece against;
//! - the arbiter is assigned on the forum chain by lottery after `DisputeOpen`; its seat-3 key package is built from
//!   its reconstruction ([`key_package`]) and its ruling is a **hybrid** Ed25519 + ML-DSA-87 signature
//!   ([`SealedRuling`]) checked against the forum keys of the assigned arbiter (closes А-27.3).
//!
//! Bench flow of the DKG between two processes is in [`dkg_start`] … [`dkg_finish`] (files; in a product the
//! messages go over the DC-1 deal chat, the share to the peer under the chat's encryption).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use reddsa::frost::redpallas as rp;
use serde_json::{json, Value as J};
use zbond_escrow_seal::{self as es, Dealer, Group, Reveal, Scalar};
use zbond_gov_core::cbor::{encode, Value};
use zbond_gov_core::escrow::EscBody;
use zbond_gov_core::sig::{verify_ed25519, verify_mldsa87, HybridKey};
use zbond_gov_core::state::identity_id;
use zbond_gov_core::Genesis;
use zbond_zcash_tx::frost::{self, KeyPackage, PublicKeyPackage};

use crate::escrow::{check_share, h_esc, EscrowSetup, Outcome, Role, SetupParams};
use crate::network::ZNet;
use crate::treasury;
use crate::Error;

/// Version byte of the canonical setup encoding with a sealed seat.
pub const SETUP_VERSION_SEALED: u8 = 2;
pub const DOM_RULING_V2: &str = "ZKF_EscrowRuling_v2";
pub const RULING_V2_FORMAT: &str = "zbond-testnet-escrow-ruling-v2";
pub const DKG_SECRET_FORMAT: &str = "zbond-escrow-sealed-dkg-secret-v1";
pub const DKG_PUBLIC_FORMAT: &str = "zbond-escrow-sealed-dkg-v1";
pub const SEAL_FORMAT: &str = "zbond-escrow-seal-v1";
pub const SEAT3_FORMAT: &str = "zbond-escrow-seat3-v1";

fn kerr(e: impl std::fmt::Display) -> Error {
    Error::Keys(e.to_string())
}
fn h32(j: &J, k: &str) -> Result<[u8; 32], Error> {
    hex::decode(
        j[k].as_str()
            .ok_or_else(|| Error::Keys(format!("{k} missing")))?,
    )
    .ok()
    .and_then(|v| v.try_into().ok())
    .ok_or_else(|| Error::Keys(format!("{k}: 32-byte hex expected")))
}

/// What a v2 setup binds instead of an arbiter key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedBinding {
    /// Forum chain whose committee holds seat 3 and whose lottery assigns the arbiter.
    pub chain_id: [u8; 32],
    pub buyer_id: [u8; 32],
    pub seller_id: [u8; 32],
    /// `[[C_10, C_11], [C_20, C_21]]`.
    pub vss: [[[u8; 32]; 2]; 2],
    pub t_seal: u64,
    pub n_v: u64,
}

impl SealedBinding {
    /// Appended to the v2 canonical encoding in place of `arbiter_id`:
    /// `chain_id ‖ buyer_id ‖ seller_id ‖ C_10 ‖ C_11 ‖ C_20 ‖ C_21 ‖ LE64(t_seal) ‖ LE64(n_v)`.
    pub fn encode_into(&self, e: &mut Vec<u8>) {
        e.extend_from_slice(&self.chain_id);
        e.extend_from_slice(&self.buyer_id);
        e.extend_from_slice(&self.seller_id);
        for d in &self.vss {
            for c in d {
                e.extend_from_slice(c);
            }
        }
        e.extend_from_slice(&self.t_seal.to_le_bytes());
        e.extend_from_slice(&self.n_v.to_le_bytes());
    }

    pub fn group(&self) -> Result<Group, Error> {
        Group::from_bytes(&self.vss).map_err(kerr)
    }

    /// v2 checks: no arbiter key; distinct parties; `1 ≤ t ≤ n`; the commitments' group key is the setup's group key
    /// (even ỹ) and the public package's verifying shares are exactly `Y_1, Y_2, Y_3` of the commitments.
    pub fn validate(&self, s: &EscrowSetup) -> Result<(), Error> {
        if s.arbiter_id != [0u8; 32] {
            return Err(Error::Keys("sealed setup carries an arbiter key (must be none: the arbiter is assigned after a dispute)".into()));
        }
        if self.buyer_id == self.seller_id || self.t_seal == 0 || self.t_seal > self.n_v {
            return Err(Error::Keys(
                "sealed binding: buyer = seller or bad committee threshold".into(),
            ));
        }
        let gr = self.group()?;
        if es::enc_p(&gr.group_key()) != s.group_vk {
            return Err(Error::Keys(
                "sealed binding: Feldman commitments do not give the escrow's group key".into(),
            ));
        }
        if pkp_from_group(&gr)? != s.pkp {
            return Err(Error::Keys(
                "sealed binding: public key package differs from Y_1, Y_2, Y_3 of the commitments"
                    .into(),
            ));
        }
        Ok(())
    }

    pub fn to_json(&self) -> J {
        json!({
            "chain_id": hex::encode(self.chain_id),
            "buyer_id": hex::encode(self.buyer_id),
            "seller_id": hex::encode(self.seller_id),
            "vss": self.vss.iter().map(|d| d.iter().map(hex::encode).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "t_seal": self.t_seal,
            "n_validators": self.n_v,
            "note": "D-84: seat 3 is sealed to the forum validator committee; the arbiter is drawn after DisputeOpen",
        })
    }

    pub fn from_json(j: &J) -> Result<SealedBinding, Error> {
        let v = j["vss"]
            .as_array()
            .filter(|a| a.len() == 2)
            .ok_or_else(|| Error::Keys("sealed.vss".into()))?;
        let mut vss = [[[0u8; 32]; 2]; 2];
        for (i, d) in v.iter().enumerate() {
            let d = d
                .as_array()
                .filter(|a| a.len() == 2)
                .ok_or_else(|| Error::Keys("sealed.vss".into()))?;
            for (k, c) in d.iter().enumerate() {
                vss[i][k] = hex::decode(c.as_str().unwrap_or(""))
                    .ok()
                    .and_then(|x| x.try_into().ok())
                    .ok_or_else(|| Error::Keys("sealed.vss hex".into()))?;
            }
        }
        Ok(SealedBinding {
            chain_id: h32(j, "chain_id")?,
            buyer_id: h32(j, "buyer_id")?,
            seller_id: h32(j, "seller_id")?,
            vss,
            t_seal: j["t_seal"]
                .as_u64()
                .ok_or_else(|| Error::Keys("sealed.t_seal".into()))?,
            n_v: j["n_validators"]
                .as_u64()
                .ok_or_else(|| Error::Keys("sealed.n_validators".into()))?,
        })
    }
}

/// FROST public key package `{1: Y_1, 2: Y_2, 3: Y_3}`, group key `Y`, 2-of-3.
pub fn pkp_from_group(gr: &Group) -> Result<PublicKeyPackage, Error> {
    let mut shares = BTreeMap::new();
    for j in 1..=3u16 {
        let vs =
            rp::keys::VerifyingShare::deserialize(&es::enc_p(&gr.verifying_share(u64::from(j))))
                .map_err(kerr)?;
        shares.insert(frost::participant(j).map_err(kerr)?, vs);
    }
    let vk = rp::VerifyingKey::deserialize(&es::enc_p(&gr.group_key())).map_err(kerr)?;
    Ok(PublicKeyPackage::new(
        shares,
        vk,
        Some(treasury::MIN_SIGNERS),
    ))
}

/// FROST key package of `role` from its scalar share, checked against the setup (identifier, group key, verifying
/// share in the public package, threshold).
pub fn key_package(setup: &EscrowSetup, role: Role, s: &Scalar) -> Result<KeyPackage, Error> {
    let id = role.id()?;
    let ss = rp::keys::SigningShare::deserialize(&es::enc_s(s)).map_err(kerr)?;
    let vs = *setup
        .pkp
        .verifying_shares()
        .get(&id)
        .ok_or_else(|| Error::Keys("no verifying share".into()))?;
    let kp = KeyPackage::new(
        id,
        ss,
        vs,
        *setup.pkp.verifying_key(),
        treasury::MIN_SIGNERS,
    );
    if rp::keys::VerifyingShare::from(ss) != vs {
        return Err(Error::Keys(format!(
            "{} share does not match Y_{} of the escrow",
            role.name(),
            role.seat()
        )));
    }
    check_share(setup, role, &kp)?;
    Ok(kp)
}

/// The setup both parties derive by themselves after the DKG (as `escrow_net::setup_from_dkg`): `ak` = `Y`,
/// `nk`/`rivk` from the DKG transcript, `arbiter_id = 0`, sealed binding.
pub fn setup_from_sealed(
    net: ZNet,
    p: SetupParams,
    gr: &Group,
    transcript: &[u8; 32],
    binding: SealedBinding,
) -> Result<EscrowSetup, Error> {
    use orchard::keys::Scope;
    use zcash_keys::keys::UnifiedFullViewingKey;
    let pkp = pkp_from_group(gr)?;
    let group_vk = frost::verifying_key(&pkp).map_err(kerr)?;
    let fvk = crate::escrow_net::fvk_from_transcript(&group_vk, transcript)?;
    let ufvk = UnifiedFullViewingKey::from_orchard_fvk(fvk.clone())
        .map_err(|e| Error::Keys(format!("UFVK: {e:?}")))?
        .encode(&net)
        .map_err(|e| Error::Keys(format!("UFVK encode: {e:?}")))?;
    let escrow_ua = treasury::encode_ua(&net, &fvk.address_at(0u32, Scope::External))?;
    let setup = EscrowSetup {
        net,
        deal32: p.deal32,
        terms_hash: p.terms_hash,
        amount: p.amount,
        collateral: p.collateral,
        fee_cap: p.fee_cap,
        arb_fee_cap: p.arb_fee_cap,
        birthday: p.birthday,
        group_vk,
        ufvk,
        escrow_ua,
        pkp,
        seller_ua: p.seller_ua,
        buyer_ua: p.buyer_ua,
        arbiter_id: [0; 32],
        sealed: Some(binding),
    };
    setup.validate()?;
    Ok(setup)
}

/// The forum identity and keys of the arbiter a party's OWN forum replay shows as `ArbiterAssigned`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignedArbiter {
    pub id: [u8; 32],
    pub ed_pk: [u8; 32],
    pub mldsa_pk: Vec<u8>,
    /// D-86: snapshot of its fee (‱) and payout UA at the lottery (`EscrowRec.12`); 0 / "" without a stake config.
    pub fee: u64,
    pub payout: String,
    /// D-87: its stake was slashed (`StakeSlash` accepted) in the party's replay — its rulings are refused.
    pub slashed: bool,
}

pub const ASSIGNED_FORMAT: &str = "zbond-escrow-assigned-v1";

impl AssignedArbiter {
    pub fn to_json(&self, setup_hash: &[u8; 32], height: u64) -> J {
        json!({"format": ASSIGNED_FORMAT, "setup_hash": hex::encode(setup_hash), "assigned_height": height,
               "arbiter_id": hex::encode(self.id), "ed_pk": hex::encode(self.ed_pk), "mldsa_pk": hex::encode(&self.mldsa_pk),
               "fee_bp": self.fee, "payout_ua": self.payout, "slashed": self.slashed})
    }
    /// D-86: the fee output of an outcome this arbiter signs (`None` without a fee snapshot). A payout UA without
    /// an Orchard receiver on this network forfeits the fee (`None`, same for every party: they decode the same
    /// string): an arbiter must not be able to block the deal's outcomes with an unusable address (А-34.3).
    pub fn arb_fee(&self, setup: &EscrowSetup) -> Result<Option<crate::escrow::ArbFee>, Error> {
        if self.fee == 0 {
            return Ok(None);
        }
        let Ok(to) = treasury::decode_orchard_ua(&setup.net, &self.payout) else {
            return Ok(None);
        };
        setup.arb_fee(self.fee, 0)?;
        Ok(Some(crate::escrow::ArbFee { fee: self.fee, to }))
    }
    /// Reads the file and checks that the keys hash to the id and that it is for `setup_hash`.
    pub fn from_json(j: &J, setup_hash: &[u8; 32]) -> Result<AssignedArbiter, Error> {
        if !crate::format_ok(ASSIGNED_FORMAT, j["format"].as_str()) {
            return Err(Error::Other(format!("not a {ASSIGNED_FORMAT} file")));
        }
        if h32(j, "setup_hash")? != *setup_hash {
            return Err(Error::Other("assignment is for another escrow".into()));
        }
        let a = AssignedArbiter {
            id: h32(j, "arbiter_id")?,
            ed_pk: h32(j, "ed_pk")?,
            mldsa_pk: hex::decode(j["mldsa_pk"].as_str().unwrap_or(""))
                .map_err(|_| Error::Other("mldsa_pk".into()))?,
            fee: j["fee_bp"].as_u64().unwrap_or(0),
            payout: j["payout_ua"].as_str().unwrap_or("").to_string(),
            slashed: j["slashed"].as_bool().unwrap_or(false),
        };
        if identity_id(&a.ed_pk, &a.mldsa_pk) != a.id {
            return Err(Error::Other(
                "assigned arbiter keys do not hash to its id".into(),
            ));
        }
        Ok(a)
    }
}

/// D-84 ruling: hybrid signature (Ed25519 + ML-DSA-87, as forum envelopes) over
/// `H_esc("ZKF_EscrowRuling_v2", setup_hash ‖ chain_id ‖ arbiter_id ‖ outcome_code)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SealedRuling {
    pub setup_hash: [u8; 32],
    pub outcome: Outcome,
    pub arbiter_id: [u8; 32],
    pub ed_sig: [u8; 64],
    pub mldsa_sig: Vec<u8>,
}

pub fn ruling_digest_v2(
    setup_hash: &[u8; 32],
    chain_id: &[u8; 32],
    arbiter_id: &[u8; 32],
    o: Outcome,
) -> [u8; 32] {
    h_esc(
        DOM_RULING_V2,
        &[setup_hash, chain_id, arbiter_id, &o.encode()],
    )
}

impl SealedRuling {
    pub fn sign(
        key: &HybridKey,
        setup: &EscrowSetup,
        outcome: Outcome,
    ) -> Result<SealedRuling, Error> {
        use ed25519_dalek::Signer as _;
        use ml_dsa::signature::Signer as _;
        let b = setup
            .sealed
            .as_ref()
            .ok_or_else(|| Error::Other("not a sealed escrow".into()))?;
        let sh = setup.setup_hash()?;
        let d = ruling_digest_v2(&sh, &b.chain_id, &key.id(), outcome);
        Ok(SealedRuling {
            setup_hash: sh,
            outcome,
            arbiter_id: key.id(),
            ed_sig: key.ed.sign(&d).to_bytes(),
            mldsa_sig: key.ml.sign(&d).encode().to_vec(),
        })
    }

    pub fn verify(&self, setup: &EscrowSetup, a: &AssignedArbiter) -> Result<(), String> {
        let b = setup.sealed.as_ref().ok_or("not a sealed escrow")?;
        if self.setup_hash != setup.setup_hash().map_err(|e| e.to_string())? {
            return Err("ruling is for another escrow".into());
        }
        if self.arbiter_id != a.id || identity_id(&a.ed_pk, &a.mldsa_pk) != a.id {
            return Err("ruling is not by the arbiter assigned on the forum chain".into());
        }
        let d = ruling_digest_v2(
            &self.setup_hash,
            &b.chain_id,
            &self.arbiter_id,
            self.outcome,
        );
        if !verify_ed25519(&a.ed_pk, &d, &self.ed_sig)
            || !verify_mldsa87(&a.mldsa_pk, &d, &self.mldsa_sig)
        {
            return Err(
                "hybrid ruling signature does not verify under the assigned arbiter's forum keys"
                    .into(),
            );
        }
        Ok(())
    }

    pub fn to_json(&self) -> J {
        json!({"format": RULING_V2_FORMAT, "setup_hash": hex::encode(self.setup_hash), "outcome": self.outcome.name(),
               "arbiter_id": hex::encode(self.arbiter_id), "ed_sig": hex::encode(self.ed_sig), "mldsa_sig": hex::encode(&self.mldsa_sig)})
    }

    pub fn from_json(j: &J) -> Result<SealedRuling, Error> {
        if !crate::format_ok(RULING_V2_FORMAT, j["format"].as_str()) {
            return Err(Error::Other(format!("not a {RULING_V2_FORMAT} file")));
        }
        let ed: [u8; 64] = hex::decode(j["ed_sig"].as_str().unwrap_or(""))
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| Error::Other("ed_sig".into()))?;
        let ml = hex::decode(j["mldsa_sig"].as_str().unwrap_or(""))
            .map_err(|_| Error::Other("mldsa_sig".into()))?;
        Ok(SealedRuling {
            setup_hash: h32(j, "setup_hash")?,
            outcome: Outcome::parse(j["outcome"].as_str().unwrap_or(""))?,
            arbiter_id: h32(j, "arbiter_id")?,
            ed_sig: ed,
            mldsa_sig: ml,
        })
    }
}

/// Consent rule of the arbiter of a sealed escrow (inside `check_outcome`).
pub fn consent(
    setup: &EscrowSetup,
    setup_hash: &[u8; 32],
    r: Option<&SealedRuling>,
    a: Option<&AssignedArbiter>,
    o: Outcome,
) -> Result<(), String> {
    if setup.sealed.is_none() {
        return Err("not a sealed escrow".into());
    }
    let a = a.ok_or("no ArbiterAssigned for this escrow in my own forum replay: the arbiter seat is still sealed")?;
    if a.slashed {
        return Err("the assigned arbiter's stake was slashed (StakeSlash in my own forum replay): its rulings are refused".into());
    }
    let r = r.ok_or("arbiter signs only an outcome named in its hybrid ruling")?;
    r.verify(setup, a)?;
    if r.setup_hash != *setup_hash || r.outcome != o {
        return Err(format!(
            "the ruling names {}, not {}",
            r.outcome.name(),
            o.name()
        ));
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------ DKG between processes

/// Deal parameters both parties pass to [`dkg_start`] (identical on both sides, or the setups differ).
#[derive(Clone, Debug)]
pub struct DkgInputs {
    pub net: ZNet,
    pub params: SetupParams,
    pub chain_id: [u8; 32],
    pub buyer_id: [u8; 32],
    pub seller_id: [u8; 32],
}

impl DkgInputs {
    pub fn ctx(&self) -> [u8; 32] {
        es::ctx_hash(
            &self.chain_id,
            &self.params.deal32,
            &self.params.terms_hash,
            &self.buyer_id,
            &self.seller_id,
        )
    }
    fn to_json(&self) -> J {
        let mut j = json!({
            "deal32": hex::encode(self.params.deal32), "terms_hash": hex::encode(self.params.terms_hash),
            "amount_zat": self.params.amount, "collateral_zat": self.params.collateral, "fee_cap_zat": self.params.fee_cap, "arb_fee_cap_bp": self.params.arb_fee_cap, "birthday": self.params.birthday,
            "seller_payout_ua": self.params.seller_ua, "buyer_refund_ua": self.params.buyer_ua,
            "chain_id": hex::encode(self.chain_id), "buyer_id": hex::encode(self.buyer_id), "seller_id": hex::encode(self.seller_id),
        });
        for (k, v) in self.net.to_json().as_object().into_iter().flatten() {
            j[k] = v.clone();
        }
        j
    }
    fn from_json(j: &J) -> Result<DkgInputs, Error> {
        let s = |k: &str| {
            j[k].as_str()
                .map(str::to_string)
                .ok_or_else(|| Error::Keys(format!("{k} missing")))
        };
        let n = |k: &str| {
            j[k].as_u64()
                .ok_or_else(|| Error::Keys(format!("{k} missing")))
        };
        Ok(DkgInputs {
            net: ZNet::from_args(
                j["network"].as_str().unwrap_or(""),
                j["activations"].as_str(),
            )?,
            params: SetupParams {
                deal32: h32(j, "deal32")?,
                terms_hash: h32(j, "terms_hash")?,
                amount: n("amount_zat")?,
                collateral: j["collateral_zat"].as_u64().unwrap_or(0),
                fee_cap: n("fee_cap_zat")?,
                arb_fee_cap: j["arb_fee_cap_bp"].as_u64().unwrap_or(0),
                birthday: n("birthday")?,
                seller_ua: s("seller_payout_ua")?,
                buyer_ua: s("buyer_refund_ua")?,
                arbiter_id: [0; 32],
            },
            chain_id: h32(j, "chain_id")?,
            buyer_id: h32(j, "buyer_id")?,
            seller_id: h32(j, "seller_id")?,
        })
    }
}

fn dealer_seat(role: Role) -> Result<u8, Error> {
    match role {
        Role::Buyer => Ok(1),
        Role::Seller => Ok(2),
        Role::Arbiter => Err(Error::Other(
            "the arbiter takes no part in the sealed DKG (D-84)".into(),
        )),
    }
}
fn peer_of(role: Role) -> Role {
    if role == Role::Buyer {
        Role::Seller
    } else {
        Role::Buyer
    }
}
fn secret_path(dir: &Path, role: Role) -> PathBuf {
    dir.join(format!("{}.dkg-secret.json", role.name()))
}
fn read_json(p: &Path) -> Result<J, Error> {
    serde_json::from_str(
        &std::fs::read_to_string(p).map_err(|e| Error::Keys(format!("{}: {e}", p.display())))?,
    )
    .map_err(|e| Error::Keys(format!("{}: {e}", p.display())))
}
/// Rewrites a secret file in place (0600, temp + rename).
fn write_secret(p: &Path, j: &J) -> Result<(), Error> {
    let tmp = p.with_extension("tmp");
    let _ = std::fs::remove_file(&tmp);
    treasury::write_new(
        &tmp,
        serde_json::to_string_pretty(j).unwrap().as_bytes(),
        0o600,
    )?;
    std::fs::rename(&tmp, p).map_err(kerr)
}
fn write_public(p: &Path, j: &J) -> Result<(), Error> {
    let _ = std::fs::remove_file(p);
    treasury::write_new(
        p,
        serde_json::to_string_pretty(j).unwrap().as_bytes(),
        0o644,
    )
}
fn load_dealer(dir: &Path, role: Role) -> Result<(J, DkgInputs, Dealer), Error> {
    let p = secret_path(dir, role);
    treasury::check_private(&p)?;
    let j = read_json(&p)?;
    if !crate::format_ok(DKG_SECRET_FORMAT, j["format"].as_str())
        || j["role"].as_str() != Some(role.name())
    {
        return Err(Error::Keys(format!(
            "{}: not a {DKG_SECRET_FORMAT} file of {}",
            p.display(),
            role.name()
        )));
    }
    let inp = DkgInputs::from_json(&j["inputs"])?;
    let sec = hex::decode(j["secret"].as_str().unwrap_or("")).map_err(kerr)?;
    let d = Dealer::from_secret_bytes(dealer_seat(role)?, inp.ctx(), &sec).map_err(kerr)?;
    Ok((j, inp, d))
}

/// Step 1: fresh polynomial; secret file `R.dkg-secret.json` (0600) and the public commitment `R.dkg-commit.json`.
/// Starting over (odd ỹ rerun) replaces the previous secret.
pub fn dkg_start(dir: &Path, role: Role, inp: &DkgInputs) -> Result<[u8; 32], Error> {
    std::fs::create_dir_all(dir).map_err(kerr)?;
    let seat = dealer_seat(role)?;
    let d = Dealer::new(seat, inp.ctx(), &mut rand::rngs::OsRng).map_err(kerr)?;
    let j = json!({
        "format": DKG_SECRET_FORMAT, "role": role.name(), "seat": seat, "inputs": inp.to_json(), "ctx": hex::encode(inp.ctx()),
        "secret": hex::encode(&d.secret_bytes()[..]), "peer_commit": null,
        "warning": "SECRET: this party's DKG polynomial (D-84). Deleted by `finish`. Never commit, never send.",
    });
    write_secret(&secret_path(dir, role), &j)?;
    let c = d.commit();
    write_public(
        &dir.join(format!("{}.dkg-commit.json", role.name())),
        &json!({"format": DKG_PUBLIC_FORMAT, "step": "commit", "role": role.name(), "seat": seat, "ctx": hex::encode(inp.ctx()), "commit": hex::encode(c)}),
    )?;
    Ok(c)
}

fn read_public(p: &Path, step: &str, role: Role, ctx: &[u8; 32]) -> Result<J, Error> {
    let j = read_json(p)?;
    if !crate::format_ok(DKG_PUBLIC_FORMAT, j["format"].as_str())
        || j["step"].as_str() != Some(step)
        || j["role"].as_str() != Some(role.name())
    {
        return Err(Error::Keys(format!(
            "{}: not the {step} of the {}",
            p.display(),
            role.name()
        )));
    }
    if h32(&j, "ctx")? != *ctx {
        return Err(Error::Keys(format!(
            "{}: DKG of another deal context (deal, terms, forum chain or parties differ)",
            p.display()
        )));
    }
    Ok(j)
}

/// Step 2: records the peer's commitment (received BEFORE any reveal) and publishes the own reveal.
pub fn dkg_reveal(dir: &Path, role: Role, peer_commit: &Path) -> Result<PathBuf, Error> {
    let (mut j, inp, d) = load_dealer(dir, role)?;
    let pc = read_public(peer_commit, "commit", peer_of(role), &inp.ctx())?;
    j["peer_commit"] = json!(hex::encode(h32(&pc, "commit")?));
    write_secret(&secret_path(dir, role), &j)?;
    let out = dir.join(format!("{}.dkg-reveal.json", role.name()));
    write_public(
        &out,
        &json!({"format": DKG_PUBLIC_FORMAT, "step": "reveal", "role": role.name(), "seat": d.seat, "ctx": hex::encode(inp.ctx()), "reveal": hex::encode(d.reveal.to_bytes())}),
    )?;
    Ok(out)
}

fn peer_reveal(j: &J, inp: &DkgInputs, role: Role, p: &Path) -> Result<Reveal, Error> {
    let pc: [u8; 32] = h32(j, "peer_commit")
        .map_err(|_| Error::Keys("no peer commitment recorded: run `reveal` first".into()))?;
    let pr = read_public(p, "reveal", peer_of(role), &inp.ctx())?;
    let rv = Reveal::from_bytes(
        dealer_seat(peer_of(role))?,
        &hex::decode(pr["reveal"].as_str().unwrap_or("")).map_err(kerr)?,
    )
    .map_err(kerr)?;
    es::verify_reveal(&inp.ctx(), &rv, &pc).map_err(kerr)?;
    Ok(rv)
}

/// Step 3: checks the peer's reveal (= its earlier commitment, PoK), refuses an odd-ỹ group key (start over), and
/// writes the share for the peer `R.dkg-to-P.share.json` (0600; in a product it goes over the deal chat).
pub fn dkg_share(dir: &Path, role: Role, peer_reveal_file: &Path) -> Result<PathBuf, Error> {
    let (j, inp, d) = load_dealer(dir, role)?;
    let rv = peer_reveal(&j, &inp, role, peer_reveal_file)?;
    Group::new(&d.reveal, &rv).map_err(|e| match e {
        es::SealError::OddY => {
            Error::Other("ODD_Y: the group key has odd y; both parties start the DKG over".into())
        }
        e => kerr(e),
    })?;
    let peer = peer_of(role);
    let out = dir.join(format!("{}.dkg-to-{}.share.json", role.name(), peer.name()));
    let _ = std::fs::remove_file(&out);
    treasury::write_new(
        &out,
        serde_json::to_string_pretty(&json!({
            "format": DKG_PUBLIC_FORMAT, "step": "share", "role": role.name(), "to": peer.name(), "ctx": hex::encode(inp.ctx()),
            "share": hex::encode(es::enc_s(&d.share_for(u64::from(peer.seat())))),
            "warning": "SECRET: f_i(j) for the peer only (bench file; in a product under the deal chat's encryption).",
        }))
        .unwrap()
        .as_bytes(),
        0o600,
    )?;
    Ok(out)
}

/// Result of [`dkg_finish`].
pub struct Finished {
    pub setup: EscrowSetup,
    pub seal: EscBody,
    pub seal_path: PathBuf,
    pub share_path: PathBuf,
}

/// Step 4: checks the peer's share, derives the escrow setup v2 (identical on both sides), writes the own FROST key
/// package `R.share.json` and `escrow.setup.json`, sub-shares `f_R(3)` to the committee of `forum` (KEM keys and
/// threshold from its genesis field 7) into `R.escrow-seal.json` (the `EscrowSeal` body), and deletes the DKG
/// secret (the polynomial is no longer needed; only the FROST share stays).
/// The seats' KEM keys in effect for one epoch (§15.15), from a party's own replay (`zbond escrow seat-keys`).
#[derive(Clone, Debug)]
pub struct SeatKeys {
    pub epoch: u64,
    pub keys: Vec<(Vec<u8>, [u8; 32])>,
}

impl SeatKeys {
    /// Reads a `zbond-seat-keys-v1` file for the chain `chain_id`.
    pub fn load(p: &Path, chain_id: &[u8; 32]) -> Result<SeatKeys, Error> {
        let j = read_json(p)?;
        if !crate::format_ok("zbond-seat-keys-v1", j["format"].as_str()) {
            return Err(Error::Keys(format!(
                "{}: not a zbond-seat-keys-v1 file",
                p.display()
            )));
        }
        if j["chain_id"].as_str() != Some(hex::encode(chain_id).as_str()) {
            return Err(Error::Keys(format!(
                "{}: seat keys of another forum chain",
                p.display()
            )));
        }
        let epoch = j["epoch"]
            .as_u64()
            .ok_or_else(|| Error::Keys("seat keys: epoch".into()))?;
        let mut keys = vec![];
        for k in j["keys"]
            .as_array()
            .ok_or_else(|| Error::Keys("seat keys: keys".into()))?
        {
            let ek = hex::decode(k["ek"].as_str().unwrap_or("")).map_err(kerr)?;
            let x = h32(k, "x_pk")?;
            if !zbond_gov_core::escrow::kem_addr_ok(&ek, &x) {
                return Err(Error::Keys(
                    "seat keys: not a valid KEM address (ML-KEM-1024 ek + X25519 key)".into(),
                ));
            }
            keys.push((ek, x));
        }
        Ok(SeatKeys { epoch, keys })
    }
}

pub fn dkg_finish(
    dir: &Path,
    role: Role,
    peer_share: &Path,
    peer_reveal_file: &Path,
    forum: &Genesis,
    seat_keys: Option<&SeatKeys>,
) -> Result<Finished, Error> {
    let (j, inp, d) = load_dealer(dir, role)?;
    if forum.chain_id() != inp.chain_id {
        return Err(Error::Keys(
            "forum genesis is not the chain named in the DKG inputs".into(),
        ));
    }
    let cfg = forum
        .escrow
        .as_ref()
        .ok_or_else(|| Error::Keys("forum genesis has no escrow committee (field 7)".into()))?;
    // §15.15 (D-93): with seat-key epochs the pieces go to the keys in effect now (from the party's own replay)
    let (kem, epoch) = match (cfg.epoch_len, seat_keys) {
        (None, None) => (cfg.kem.clone(), None),
        (Some(_), Some(k)) if k.keys.len() == cfg.kem.len() => (k.keys.clone(), Some(k.epoch)),
        (Some(_), Some(_)) => return Err(Error::Keys("seat keys: one key per validator seat".into())),
        (Some(_), None) => return Err(Error::Keys("this forum chain rotates its seat keys (EscrowCfg.6): pass --seat-keys FILE from `zbond escrow seat-keys`".into())),
        (None, Some(_)) => return Err(Error::Keys("this forum chain has no seat-key epochs: drop --seat-keys".into())),
    };
    let rv = peer_reveal(&j, &inp, role, peer_reveal_file)?;
    let gr = Group::new(&d.reveal, &rv).map_err(kerr)?;
    treasury::check_private(peer_share)?;
    let ps = read_public(peer_share, "share", peer_of(role), &inp.ctx())?;
    if ps["to"].as_str() != Some(role.name()) {
        return Err(Error::Keys(
            "peer share is addressed to another seat".into(),
        ));
    }
    let from_peer = es::dec_s(&h32(&ps, "share")?).map_err(kerr)?;
    let mine = es::party_share(&d, &gr, &from_peer).map_err(kerr)?;
    let (r1, r2) = if d.seat == 1 {
        (&d.reveal, &rv)
    } else {
        (&rv, &d.reveal)
    };
    let binding = SealedBinding {
        chain_id: inp.chain_id,
        buyer_id: inp.buyer_id,
        seller_id: inp.seller_id,
        vss: gr.to_bytes(),
        t_seal: cfg.t_seal,
        n_v: forum.n_validators(),
    };
    let setup = setup_from_sealed(
        inp.net,
        inp.params.clone(),
        &gr,
        &Group::transcript(&inp.ctx(), r1, r2),
        binding,
    )?;
    let kp = key_package(&setup, role, &mine)?;
    let sh = setup.setup_hash()?;
    let share_path = dir.join(role.share_file());
    crate::escrow_net::write_share(&share_path, &setup, role, &kp)?;
    let sp = dir.join(crate::escrow::SETUP_FILE);
    let _ = std::fs::remove_file(&sp);
    treasury::write_new(
        &sp,
        serde_json::to_string_pretty(&setup.to_json()?)
            .unwrap()
            .as_bytes(),
        0o644,
    )?;
    let peer_id = if role == Role::Buyer {
        inp.seller_id
    } else {
        inp.buyer_id
    };
    // D-86/D-87: with a stake config the seal carries the deal's terms (price, arbiter fee cap) for the lottery.
    let terms = match &cfg.stake {
        Some(_) if setup.arb_fee_cap == 0 => return Err(Error::Keys("this forum chain takes staked arbiters for a fee: set an arbiter fee cap (--arb-fee-cap)".into())),
        Some(_) => Some((setup.amount, setup.arb_fee_cap)),
        None => None,
    };
    let mut seal = es::build_seal(
        &d,
        &gr,
        &peer_id,
        &inp.chain_id,
        &sh,
        cfg.t_seal,
        &kem,
        terms,
        &mut rand::rngs::OsRng,
    )
    .map_err(kerr)?;
    if let EscBody::Seal { epoch: e, .. } = &mut seal {
        *e = epoch;
    }
    let body = encode(&seal.to_value());
    // А-39.3: the seat keys came from a file; record their digest so the poster checks them against its own replay.
    let keys_digest = epoch.map(|e| hex::encode(zbond_gov_core::escrow::seat_keys_digest(e, &kem)));
    let seal_path = dir.join(format!("{}.escrow-seal.json", role.name()));
    write_public(
        &seal_path,
        &json!({"format": SEAL_FORMAT, "setup_hash": hex::encode(sh), "dealer": d.seat, "chain_id": hex::encode(inp.chain_id),
                "body_cbor": hex::encode(&body), "bytes": body.len(), "seat_keys_digest": keys_digest,
                "note": "EscrowSeal body (STF-50G §15.3): Feldman commitments + KEM-sealed pieces of f_i(3) for each validator seat"}),
    )?;
    // The polynomial is not needed any more: remove the secret (best effort: overwrite, then unlink).
    let spath = secret_path(dir, role);
    // А-39.4: overwrite in place (no truncation), sync, unlink
    if let (Ok(m), Ok(mut f)) = (
        std::fs::metadata(&spath),
        std::fs::OpenOptions::new().write(true).open(&spath),
    ) {
        use std::io::Write;
        let _ = f
            .write_all(&vec![0u8; m.len() as usize])
            .and_then(|_| f.sync_all());
    }
    let _ = std::fs::remove_file(&spath);
    let _ = Value::Null;
    Ok(Finished {
        setup,
        seal,
        seal_path,
        share_path,
    })
}

/// Reads an `R.escrow-seal.json` back to the `EscrowSeal` body.
pub fn load_seal(p: &Path) -> Result<(EscBody, [u8; 32]), Error> {
    let j = read_json(p)?;
    if !crate::format_ok(SEAL_FORMAT, j["format"].as_str()) {
        return Err(Error::Keys(format!(
            "{}: not a {SEAL_FORMAT} file",
            p.display()
        )));
    }
    let raw = hex::decode(j["body_cbor"].as_str().unwrap_or("")).map_err(kerr)?;
    let v = zbond_gov_core::cbor::decode(&raw)
        .map_err(|c| Error::Keys(format!("seal body 0x{c:04X}")))?;
    let b = EscBody::parse(zbond_gov_core::escrow::T_ESCROW_SEAL, &v)
        .map_err(|c| Error::Keys(format!("seal body 0x{c:04X}")))?;
    Ok((b, h32(&j, "setup_hash")?))
}
