//! Deal escrow between **three separate processes** (`zbondd` instances talking over the DC-1 deal chat, DC-1 §12):
//! a real distributed FROST DKG (each party generates its own share; nothing leaves a party but its round packages),
//! the escrow setup as a deterministic function of the DKG transcript, and byte encodings of the FROST signing
//! messages. The transport, the console approvals and the state machine are in `zbondd`; the signer policy
//! ([`crate::escrow::check_outcome`]) and the rerandomized signing ([`crate::frost_spend::SeatSession`]) are reused.
//!
//! DKG (RFC 9591 / frost-core `keys::dkg`, ciphersuite FROST(Pallas, BLAKE2b-512) of `reddsa` 0.5.2):
//! 1. [`dkg_part1`]: secret polynomial, commitment + proof of knowledge → round-1 package, broadcast to both others;
//! 2. [`dkg_part2`]: checks both proofs of knowledge, one round-2 package (a secret share) per recipient;
//! 3. [`dkg_part3`]: checks each received share against its sender's commitment, outputs the key package and the
//!    public key package. `reddsa`'s `post_dkg` negates every share if the group key has odd ỹ (all parties compute
//!    the same parity from the same transcript), so an even-ỹ key comes out without rerunning; it is checked again.
//!
//! Setup ([`setup_from_dkg`]): `ak` = group key; `nk`, `rivk` are derived from the DKG transcript hash
//! (`H_esc("ZKF_EscrowDkgFvk_v1", transcript ‖ ctr ‖ label)`, 254 bits), so every party computes the same FVK, UFVK
//! and UA with no proposer. A party could grind its round-1 package to bias `nk`/`rivk`; that only changes the
//! viewing key (which all three hold anyway), never spend authority (`ak` comes from all three shares).

use std::collections::BTreeMap;

use orchard::keys::{FullViewingKey, Scope};
use reddsa::frost::redpallas as rp;
use zbond_zcash_tx::frost::{
    self, KeyPackage, ParticipantId, PublicKeyPackage, SignatureShare, SigningCommitments,
};
use zcash_keys::keys::UnifiedFullViewingKey;

use crate::escrow::{check_share, h_esc, EscrowSetup, Role, SetupParams};
use crate::network::ZNet;
use crate::treasury;
use crate::Error;

pub const DOM_DKG_FVK: &str = "ZKF_EscrowDkgFvk_v1";
pub const DOM_ARBITER_KEY: &str = "ZKF_EscrowArbiterKey_v1";

fn ferr(e: impl std::fmt::Display) -> Error {
    Error::Keys(format!("FROST DKG: {e}"))
}

fn pid(seat: u8) -> Result<ParticipantId, Error> {
    frost::participant(u16::from(seat)).map_err(ferr)
}

fn seat_of(id: &ParticipantId) -> Result<u8, Error> {
    (1..=3u8)
        .find(|s| pid(*s).ok().as_ref() == Some(id))
        .ok_or_else(|| Error::Keys("participant outside 1..3".into()))
}

/// Round-1 secret of this party (memory only; never serialized by this crate).
pub struct DkgSecret1(rp::keys::dkg::round1::SecretPackage);
/// Round-2 secret of this party (memory only).
pub struct DkgSecret2(rp::keys::dkg::round2::SecretPackage);

impl std::fmt::Debug for DkgSecret1 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DkgSecret1(..)")
    }
}
impl std::fmt::Debug for DkgSecret2 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DkgSecret2(..)")
    }
}

/// Part 1 for `seat` (1 buyer, 2 seller, 3 arbiter): 2-of-3. Returns the secret and the round-1 package bytes.
pub fn dkg_part1(seat: u8) -> Result<(DkgSecret1, Vec<u8>), Error> {
    let (s, p) = rp::keys::dkg::part1(
        pid(seat)?,
        treasury::SEATS,
        treasury::MIN_SIGNERS,
        rand::rngs::OsRng,
    )
    .map_err(ferr)?;
    Ok((DkgSecret1(s), p.serialize().map_err(ferr)?))
}

fn r1_map(
    others: &BTreeMap<u8, Vec<u8>>,
) -> Result<BTreeMap<ParticipantId, rp::keys::dkg::round1::Package>, Error> {
    others
        .iter()
        .map(|(s, b)| {
            Ok((
                pid(*s)?,
                rp::keys::dkg::round1::Package::deserialize(b).map_err(ferr)?,
            ))
        })
        .collect()
}

/// Part 2: `others` = the two other seats' round-1 packages. Verifies their proofs of knowledge; returns the
/// round-2 secret and one round-2 package per recipient seat (each must go to that seat only).
pub fn dkg_part2(
    secret: DkgSecret1,
    others: &BTreeMap<u8, Vec<u8>>,
) -> Result<(DkgSecret2, BTreeMap<u8, Vec<u8>>), Error> {
    if others.len() != 2 {
        return Err(Error::Keys(
            "DKG part 2 needs the round-1 packages of exactly the two other seats".into(),
        ));
    }
    let (s2, out) = rp::keys::dkg::part2(secret.0, &r1_map(others)?).map_err(ferr)?;
    let mut pk = BTreeMap::new();
    for (id, p) in out {
        pk.insert(seat_of(&id)?, p.serialize().map_err(ferr)?);
    }
    Ok((DkgSecret2(s2), pk))
}

/// Part 3: `r1_others` as in part 2, `r2_received` = the round-2 packages the two other seats sent to me.
/// Verifies each share against its sender's commitment. Returns my key package and the group's public package.
pub fn dkg_part3(
    secret: &DkgSecret2,
    r1_others: &BTreeMap<u8, Vec<u8>>,
    r2_received: &BTreeMap<u8, Vec<u8>>,
) -> Result<(KeyPackage, PublicKeyPackage), Error> {
    if r1_others.len() != 2 || r2_received.len() != 2 || r1_others.keys().ne(r2_received.keys()) {
        return Err(Error::Keys(
            "DKG part 3 needs round-1 and round-2 packages of the same two other seats".into(),
        ));
    }
    let r2: BTreeMap<ParticipantId, rp::keys::dkg::round2::Package> = r2_received
        .iter()
        .map(|(s, b)| {
            Ok((
                pid(*s)?,
                rp::keys::dkg::round2::Package::deserialize(b).map_err(ferr)?,
            ))
        })
        .collect::<Result<_, Error>>()?;
    let (kp, pkp) = rp::keys::dkg::part3(&secret.0, &r1_map(r1_others)?, &r2).map_err(ferr)?;
    let vk = frost::verifying_key(&pkp).map_err(ferr)?;
    if vk[31] & 0x80 != 0 {
        return Err(Error::Keys(
            "DKG produced a group key with odd y (Orchard needs ỹ = 0): start the escrow over"
                .into(),
        ));
    }
    Ok((kp, pkp))
}

/// 254-bit value of `H_esc(DOM_DKG_FVK, transcript ‖ ctr ‖ label)` (canonical in both Pallas fields).
fn derive_254(transcript: &[u8; 32], ctr: u8, label: &[u8]) -> [u8; 32] {
    let mut b = h_esc(DOM_DKG_FVK, &[transcript, &[ctr], label]);
    b[31] &= 0x3F;
    b
}

/// FVK with `ak` = `group_vk` and `nk`, `rivk` derived from the DKG transcript (retried on the negligible invalid case).
pub fn fvk_from_transcript(
    group_vk: &[u8; 32],
    transcript: &[u8; 32],
) -> Result<FullViewingKey, Error> {
    for ctr in 0..16u8 {
        let mut raw = [0u8; 96];
        raw[..32].copy_from_slice(group_vk);
        raw[32..64].copy_from_slice(&derive_254(transcript, ctr, b"nk"));
        raw[64..].copy_from_slice(&derive_254(transcript, ctr, b"rivk"));
        if let Some(fvk) = FullViewingKey::from_bytes(&raw) {
            if fvk.to_bytes()[..32] != group_vk[..] {
                return Err(Error::Keys("FVK ak differs from the group key".into()));
            }
            return Ok(fvk);
        }
    }
    Err(Error::Keys(
        "group key is not a valid spend validating key".into(),
    ))
}

/// The escrow setup every party derives by itself after the DKG (`p.birthday` etc. come from the invite and joins).
/// Validated like any setup; `my` (role, key package) is checked to belong to it.
pub fn setup_from_dkg(
    net: ZNet,
    p: SetupParams,
    pkp: PublicKeyPackage,
    transcript: &[u8; 32],
    my: Option<(Role, &KeyPackage)>,
) -> Result<EscrowSetup, Error> {
    let group_vk = frost::verifying_key(&pkp).map_err(ferr)?;
    let fvk = fvk_from_transcript(&group_vk, transcript)?;
    let ufvk = UnifiedFullViewingKey::from_orchard_fvk(fvk.clone())
        .map_err(|e| Error::Keys(format!("UFVK: {e:?}")))?
        .encode(&net)
        .map_err(|e| Error::Keys(format!("UFVK encode: {e:?}")))?;
    let addr = fvk.address_at(0u32, Scope::External);
    let ua = treasury::encode_ua(&net, &addr)?;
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
        escrow_ua: ua,
        pkp,
        seller_ua: p.seller_ua,
        buyer_ua: p.buyer_ua,
        arbiter_id: p.arbiter_id,
        sealed: None,
    };
    setup.validate()?;
    if let Some((r, kp)) = my {
        check_share(&setup, r, kp)?;
    }
    Ok(setup)
}

/// Arbiter's Ed25519 ruling key, derived from its chat identity seed (domain-separated; never used for anything else).
pub fn arbiter_key_from_seed(seed: &[u8; 32]) -> ed25519_dalek::SigningKey {
    ed25519_dalek::SigningKey::from_bytes(&h_esc(DOM_ARBITER_KEY, &[seed]))
}

/// Writes a key package to a new secret file (0600, never overwritten) and reads it back checked against `setup`.
pub fn write_share(
    path: &std::path::Path,
    setup: &EscrowSetup,
    role: Role,
    kp: &KeyPackage,
) -> Result<(), Error> {
    check_share(setup, role, kp)?;
    let j = serde_json::json!({
        "format": crate::escrow::SHARE_FORMAT,
        "network": setup.net.name(),
        "role": role.name(),
        "participant": role.seat(),
        "setup_hash": hex::encode(setup.setup_hash()?),
        "group_vk": hex::encode(setup.group_vk),
        "key_package": hex::encode(kp.serialize().map_err(ferr)?),
        "dkg": "distributed (zbondd over the DC-1 deal chat); this share was generated in this zbondd only",
        "warning": "SECRET: FROST signing share of ONE deal escrow. Only this party holds it; never commit, never send.",
    });
    treasury::write_new(
        path,
        serde_json::to_string_pretty(&j).unwrap().as_bytes(),
        0o600,
    )
}

pub fn ser_commitments(c: &[SigningCommitments]) -> Result<Vec<Vec<u8>>, Error> {
    c.iter().map(|x| x.serialize().map_err(ferr)).collect()
}
pub fn de_commitments(c: &[Vec<u8>]) -> Result<Vec<SigningCommitments>, Error> {
    c.iter()
        .map(|x| SigningCommitments::deserialize(x).map_err(ferr))
        .collect()
}
pub fn ser_shares(s: &[SignatureShare]) -> Vec<Vec<u8>> {
    s.iter().map(|x| x.serialize()).collect()
}
pub fn de_shares(s: &[Vec<u8>]) -> Result<Vec<SignatureShare>, Error> {
    s.iter()
        .map(|x| SignatureShare::deserialize(x).map_err(ferr))
        .collect()
}

/// Per-spend commitment maps of a two-signer session (`a` and `b` = (seat, one commitment per spend)).
pub fn commitment_sets(
    a: (u8, &[SigningCommitments]),
    b: (u8, &[SigningCommitments]),
) -> Result<Vec<BTreeMap<ParticipantId, SigningCommitments>>, Error> {
    if a.1.len() != b.1.len() || a.0 == b.0 {
        return Err(Error::Keys(
            "two signers with one commitment per spend each expected".into(),
        ));
    }
    let (ia, ib) = (pid(a.0)?, pid(b.0)?);
    Ok(a.1
        .iter()
        .zip(b.1)
        .map(|(x, y)| BTreeMap::from([(ia, *x), (ib, *y)]))
        .collect())
}

/// Per-spend share maps of a two-signer session.
pub fn share_sets(
    a: (u8, &[SignatureShare]),
    b: (u8, &[SignatureShare]),
) -> Result<Vec<BTreeMap<ParticipantId, SignatureShare>>, Error> {
    if a.1.len() != b.1.len() || a.0 == b.0 {
        return Err(Error::Keys(
            "two signers with one share per spend each expected".into(),
        ));
    }
    let (ia, ib) = (pid(a.0)?, pid(b.0)?);
    Ok(a.1
        .iter()
        .zip(b.1)
        .map(|(x, y)| BTreeMap::from([(ia, *x), (ib, *y)]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three parties run the DKG with only serialized packages between them; all get the same public package,
    /// shares that fit it, and a 2-of-3 signature verifies under the group key.
    #[test]
    fn distributed_dkg_three_parties() {
        let mut s1 = BTreeMap::new();
        let mut r1 = BTreeMap::new();
        for seat in 1..=3u8 {
            let (s, p) = dkg_part1(seat).unwrap();
            s1.insert(seat, s);
            r1.insert(seat, p);
        }
        let others = |me: u8, m: &BTreeMap<u8, Vec<u8>>| {
            m.iter()
                .filter(|(k, _)| **k != me)
                .map(|(k, v)| (*k, v.clone()))
                .collect::<BTreeMap<_, _>>()
        };
        let mut s2 = BTreeMap::new();
        let mut inbox: BTreeMap<u8, BTreeMap<u8, Vec<u8>>> = BTreeMap::new();
        for seat in 1..=3u8 {
            let (s, out) = dkg_part2(s1.remove(&seat).unwrap(), &others(seat, &r1)).unwrap();
            s2.insert(seat, s);
            for (to, p) in out {
                inbox.entry(to).or_default().insert(seat, p);
            }
        }
        let mut kps = BTreeMap::new();
        let mut pkps = vec![];
        for seat in 1..=3u8 {
            let (kp, pkp) = dkg_part3(&s2[&seat], &others(seat, &r1), &inbox[&seat]).unwrap();
            kps.insert(seat, kp);
            pkps.push(pkp);
        }
        assert!(pkps.iter().all(|p| p == &pkps[0]));
        // a tampered round-2 share is caught by its recipient
        let mut bad = inbox[&1].clone();
        let other = inbox[&3][&2].clone();
        bad.insert(2, other);
        assert!(dkg_part3(&s2[&1], &others(1, &r1), &bad).is_err());
        // 1 + 3 sign
        let msg = [7u8; 32];
        let mut comms = BTreeMap::new();
        let mut nonces = vec![];
        for s in [1u8, 3] {
            let (n, c) = frost::round1_commit(&kps[&s], &mut rand::rngs::OsRng);
            comms.insert(*kps[&s].identifier(), c);
            nonces.push((s, n));
        }
        let mut shares = BTreeMap::new();
        for (s, n) in nonces {
            shares.insert(
                *kps[&s].identifier(),
                frost::round2_sign(&msg, &comms, n, &kps[&s]).unwrap(),
            );
        }
        let sig = frost::aggregate(&msg, &comms, &shares, &pkps[0], 2).unwrap();
        let vk = frost::verifying_key(&pkps[0]).unwrap();
        frost::verify(vk, &msg, &frost::sig_to_bytes(&sig).unwrap()).unwrap();
        assert_eq!(vk[31] & 0x80, 0, "even ỹ");
        // the FVK is a function of (group key, transcript)
        let t = [5u8; 32];
        assert_eq!(
            fvk_from_transcript(&vk, &t).unwrap().to_bytes(),
            fvk_from_transcript(&vk, &t).unwrap().to_bytes()
        );
        assert_ne!(
            fvk_from_transcript(&vk, &t).unwrap().to_bytes(),
            fvk_from_transcript(&vk, &[6; 32]).unwrap().to_bytes()
        );
    }

    #[test]
    fn arbiter_key_is_domain_separated() {
        let a = arbiter_key_from_seed(&[1; 32]);
        assert_ne!(a.to_bytes(), [1u8; 32]);
        assert_eq!(a.to_bytes(), arbiter_key_from_seed(&[1; 32]).to_bytes());
    }
}
