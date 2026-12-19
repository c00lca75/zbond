//! FROST 2-of-3 spend authorization of a treasury PCZT with the **rerandomized** key (step 2).
//!
//! An Orchard/Ironwood spend is authorized by a RedPallas SpendAuth signature over the shielded sighash under
//! `rk = ak + [α]·G` (protocol spec §4.15, §5.4.7), where `α` (`alpha`) is the spend's randomizer, chosen by the
//! PCZT builder and stored in the PCZT, and `ak` is the FROST group key (ZIP-312 key shape).
//!
//! Rerandomization (the construction of `frost-rerandomized`, written out so that the escrow layer's own
//! [`zbond_zcash_tx::frost::round1_commit`] / [`round2_sign`] / [`aggregate`] are used unchanged):
//! - each seat signs with the share `sᵢ' = sᵢ + α`; since the Lagrange coefficients of any signing set sum to 1,
//!   the aggregate is a signature under `s + α`, i.e. under `rk`;
//! - the coordinator aggregates with the public package shifted by `[α]·G` (verifying shares and group key), which
//!   lets FROST verify every share (cheater detection) against `Yᵢ + [α]·G`;
//! - every seat checks, before round 1, that the PCZT's `rk` equals `ak + [α]·G` for its own group key, and signs
//!   only the sighash it computed itself from the PCZT (after `policy_check`).
//!
//! `α` is fixed by the builder before round 1 (as in the Zcash Foundation's PCZT/FROST flow); it is public in the
//! PCZT and binds only the key, not the nonces. Nonces stay in memory and are consumed by round 2 (А-1.4).

use std::collections::BTreeMap;

use ff014::PrimeField;
use pczt::roles::signer::Signer;
use pczt::roles::verifier::{OrchardError, Verifier};
use pczt::Pczt;
use rand::rngs::OsRng;
use reddsa::frost::redpallas as rp;
use rp::keys::{SigningShare, VerifyingShare};
use rp::{Field, Group, PallasGroup, PallasScalarField};
use zbond_zcash_tx::frost::{
    self, KeyPackage, ParticipantId, PublicKeyPackage, SignatureShare, SigningCommitments,
    SigningNonces,
};

use crate::Error;

fn ferr(e: impl std::fmt::Display) -> Error {
    Error::Keys(format!("FROST: {e}"))
}

/// A spend of the PCZT that still needs its spend authorization signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpendToSign {
    /// Action index in the Ironwood bundle.
    pub action: usize,
    /// Spend randomizer `α` (canonical Pallas scalar, little-endian).
    pub alpha: [u8; 32],
    /// Randomized validating key `rk` the network will verify against.
    pub rk: [u8; 32],
}

/// Spends of the Ironwood bundle without a signature (dummy spends are signed by the IO Finalizer already).
pub fn spends_to_sign(pczt: &Pczt) -> Result<Vec<SpendToSign>, Error> {
    let mut out: Result<Vec<SpendToSign>, Error> = Ok(vec![]);
    Verifier::new(pczt.clone())
        .with_ironwood::<(), _>(|b| {
            let mut v = vec![];
            for (i, a) in b.actions().iter().enumerate() {
                let s = a.spend();
                if s.spend_auth_sig().is_some() {
                    continue;
                }
                match s.alpha() {
                    Some(alpha) => v.push(SpendToSign {
                        action: i,
                        alpha: alpha.to_repr(),
                        rk: <[u8; 32]>::from(s.rk()),
                    }),
                    None => {
                        out = Err(Error::Other(format!(
                            "action {i}: spend has no randomizer alpha (not IO-finalized)"
                        )));
                        return Ok(());
                    }
                }
            }
            if out.is_ok() {
                out = Ok(v);
            }
            Ok(())
        })
        .map_err(|e: OrchardError<()>| Error::Malformed(format!("PCZT Ironwood bundle: {e:?}")))?;
    out
}

/// Group key (`ak`) of a seat's key package.
pub fn vk_of(kp: &KeyPackage) -> Result<[u8; 32], Error> {
    kp.verifying_key()
        .serialize()
        .map_err(ferr)?
        .try_into()
        .map_err(|_| Error::Keys("group key length".into()))
}

fn scalar(b: &[u8; 32]) -> Result<<PallasScalarField as Field>::Scalar, Error> {
    PallasScalarField::deserialize(b).map_err(ferr)
}

fn point(b: &[u8]) -> Result<<PallasGroup as Group>::Element, Error> {
    let a: [u8; 32] = b
        .try_into()
        .map_err(|_| Error::Keys("point length".into()))?;
    PallasGroup::deserialize(&a).map_err(ferr)
}

/// `vk + [α]·G` (G = SpendAuth basepoint), encoded.
pub fn randomized_key(vk: &[u8; 32], alpha: &[u8; 32]) -> Result<[u8; 32], Error> {
    let p = point(vk)? + PallasGroup::generator() * scalar(alpha)?;
    PallasGroup::serialize(&p).map_err(ferr)
}

/// Key package of one seat for signing under `rk`: `s + α`, `Y + [α]·G`, `vk + [α]·G`. Use for ONE signing only.
pub fn randomize_key_package(kp: &KeyPackage, alpha: &[u8; 32]) -> Result<KeyPackage, Error> {
    let s: [u8; 32] = kp
        .signing_share()
        .serialize()
        .try_into()
        .map_err(|_| Error::Keys("share length".into()))?;
    let share = SigningShare::deserialize(&PallasScalarField::serialize(
        &(scalar(&s)? + scalar(alpha)?),
    ))
    .map_err(ferr)?;
    let vk = vk_of(kp)?;
    let rvk = rp::VerifyingKey::deserialize(&randomized_key(&vk, alpha)?).map_err(ferr)?;
    Ok(KeyPackage::new(
        *kp.identifier(),
        share,
        VerifyingShare::from(share),
        rvk,
        *kp.min_signers(),
    ))
}

/// Public key package shifted by `[α]·G` (for aggregation under `rk`) and the resulting `rk`.
pub fn randomize_public_package(
    pkp: &PublicKeyPackage,
    alpha: &[u8; 32],
) -> Result<(PublicKeyPackage, [u8; 32]), Error> {
    let a = PallasGroup::generator() * scalar(alpha)?;
    let mut shares = BTreeMap::new();
    for (id, y) in pkp.verifying_shares() {
        let p = point(&y.serialize().map_err(ferr)?)? + a;
        shares.insert(
            *id,
            VerifyingShare::deserialize(&PallasGroup::serialize(&p).map_err(ferr)?)
                .map_err(ferr)?,
        );
    }
    let vk = frost::verifying_key(pkp).map_err(ferr)?;
    let rk = randomized_key(&vk, alpha)?;
    let rvk = rp::VerifyingKey::deserialize(&rk).map_err(ferr)?;
    Ok((PublicKeyPackage::new(shares, rvk, pkp.min_signers()), rk))
}

/// One seat's FROST session for one PCZT whose policy check this seat has passed. Holds its nonces (memory only).
pub struct SeatSession {
    kp: KeyPackage,
    sighash: [u8; 32],
    spends: Vec<SpendToSign>,
    nonces: Option<Vec<SigningNonces>>,
}

impl SeatSession {
    /// Checks every spend's `rk = ak + [α]·G` for this seat's group key `ak` (so the seat knows which key it
    /// authorizes), then creates fresh round-1 nonces, one per spend.
    pub fn start(
        kp: KeyPackage,
        sighash: [u8; 32],
        spends: Vec<SpendToSign>,
    ) -> Result<(Self, Vec<SigningCommitments>), Error> {
        if spends.is_empty() {
            return Err(Error::Other("nothing to sign".into()));
        }
        let ak = vk_of(&kp)?;
        for s in &spends {
            if randomized_key(&ak, &s.alpha)? != s.rk {
                return Err(Error::Keys(format!(
                    "action {}: rk is not ak + [alpha]G of this treasury key — refusing",
                    s.action
                )));
            }
        }
        let (mut nonces, mut comms) = (vec![], vec![]);
        for _ in &spends {
            let (n, c) = frost::round1_commit(&kp, &mut OsRng);
            nonces.push(n);
            comms.push(c);
        }
        Ok((
            SeatSession {
                kp,
                sighash,
                spends,
                nonces: Some(nonces),
            },
            comms,
        ))
    }

    pub fn id(&self) -> ParticipantId {
        *self.kp.identifier()
    }

    /// Round 2: one signature share per spend over this seat's own sighash, with the rerandomized share.
    /// `commitments[k]` = all seats' round-1 commitments for spend `k` (must hold this seat's).
    pub fn sign(
        mut self,
        commitments: &[BTreeMap<ParticipantId, SigningCommitments>],
    ) -> Result<Vec<SignatureShare>, Error> {
        let nonces = self
            .nonces
            .take()
            .ok_or_else(|| Error::Keys("nonces already used".into()))?;
        if commitments.len() != self.spends.len() {
            return Err(Error::Keys("one commitment set per spend expected".into()));
        }
        let mut out = vec![];
        for ((s, n), c) in self.spends.iter().zip(nonces).zip(commitments) {
            if c.len() < usize::from(*self.kp.min_signers())
                || !c.contains_key(self.kp.identifier())
            {
                return Err(Error::Keys(
                    "commitment set below threshold or without this seat".into(),
                ));
            }
            let rkp = randomize_key_package(&self.kp, &s.alpha)?;
            out.push(frost::round2_sign(&self.sighash, c, n, &rkp).map_err(ferr)?);
        }
        Ok(out)
    }
}

/// Coordinator: aggregates the shares of each spend under its `rk` (verifying every share) and checks the result
/// with the plain RedPallas SpendAuth verifier, as a node would.
pub fn aggregate_all(
    sighash: &[u8; 32],
    spends: &[SpendToSign],
    commitments: &[BTreeMap<ParticipantId, SigningCommitments>],
    shares: &[BTreeMap<ParticipantId, SignatureShare>],
    pkp: &PublicKeyPackage,
) -> Result<Vec<[u8; 64]>, Error> {
    if commitments.len() != spends.len() || shares.len() != spends.len() {
        return Err(Error::Keys(
            "one commitment set and one share set per spend expected".into(),
        ));
    }
    let min = pkp.min_signers().unwrap_or(crate::treasury::MIN_SIGNERS);
    let mut out = vec![];
    for ((s, c), sh) in spends.iter().zip(commitments).zip(shares) {
        let (rpkp, rk) = randomize_public_package(pkp, &s.alpha)?;
        if rk != s.rk {
            return Err(Error::Keys(format!(
                "action {}: rk does not belong to the treasury key",
                s.action
            )));
        }
        let sig = frost::aggregate(sighash, c, sh, &rpkp, min).map_err(ferr)?;
        let b = frost::sig_to_bytes(&sig).map_err(ferr)?;
        frost::verify(s.rk, sighash, &b).map_err(|_| {
            Error::Keys(format!(
                "action {}: aggregate signature does not verify under rk",
                s.action
            ))
        })?;
        out.push(b);
    }
    Ok(out)
}

/// Applies the spend authorization signatures (the PCZT Signer verifies each against `rk` and its own sighash).
pub fn apply(
    pczt: Pczt,
    sighash: &[u8; 32],
    spends: &[SpendToSign],
    sigs: &[[u8; 64]],
) -> Result<Pczt, Error> {
    let mut s = Signer::new(pczt).map_err(|e| Error::Other(format!("signer: {e:?}")))?;
    if &s
        .shielded_sighash()
        .map_err(|e| Error::Other(format!("signer: {e:?}")))?
        != sighash
    {
        return Err(Error::Other(
            "PCZT sighash differs from the one signed".into(),
        ));
    }
    for (sp, sig) in spends.iter().zip(sigs) {
        s.apply_ironwood_signature(
            sp.action,
            orchard::primitives::redpallas::Signature::from(*sig),
        )
        .map_err(|e| Error::Other(format!("apply signature to action {}: {e:?}", sp.action)))?;
    }
    Ok(s.finish())
}

/// Shielded sighash of a PCZT (what every signer computes itself).
pub fn sighash(pczt: &Pczt) -> Result<[u8; 32], Error> {
    Signer::new(pczt.clone())
        .and_then(|s| s.shielded_sighash())
        .map_err(|e| Error::Other(format!("signer: {e:?}")))
}
