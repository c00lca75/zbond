//! Пороговый FROST t-из-n на RedPallas (SpendAuth) — подписание трат казны/оракула.
//!
//! Отрицаемость/адапторность не нужна: это обычные FROST-траты (казна демо 2 из 3; основная
//! сеть — D-74: 43/64 ∧ 3/5). Криптография — нативный FROST `reddsa 0.5.2` (frost-core 3.0.0,
//! RFC 9591), порогово-универсальный: ограничение «2 из 2» было только в адапторном крейте.
//!
//! Инвариант 6: движение денег — по порогу независимых ключей. Сырых трат одним ключом
//! в публичном API нет: подпись всегда через [`round2_sign`] + [`aggregate`].
//! Nonce раунда 1 — только в памяти (А-1.4); [`SigningNonces`] поглощается раундом 2.
//!
//! Message = sighash сборки (32 Б). Подписанты обязаны получить **канонически одинаковый**
//! PCZT: расхождение полей даёт разные sighash и незашиваемую долю → [`TxError::PcztMismatch`]
//! у агрегатора (проверка verify на стороне каждой доли — при сборке PCZT, 16.12).

use std::collections::BTreeMap;

use reddsa::frost::redpallas as rp;
use rp::rand_core::{CryptoRng, RngCore};

use crate::error::TxError;

/// Ciphersuite FROST(Pallas, BLAKE2b-512).
pub type FrostSig = rp::frost::Signature<rp::PallasBlake2b512>;
pub type ParticipantId = rp::Identifier;
pub type KeyPackage = rp::keys::KeyPackage;
pub type PublicKeyPackage = rp::keys::PublicKeyPackage;
pub type SigningNonces = rp::round1::SigningNonces;
pub type SigningCommitments = rp::round1::SigningCommitments;
pub type SignatureShare = rp::round2::SignatureShare;

fn frost_err(e: impl core::fmt::Display) -> TxError {
    TxError::Frost(e.to_string())
}

fn id_bytes(id: &ParticipantId) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(&id.serialize());
    out
}

/// Порог: `1 ≤ min_signers ≤ participants`. Демо казны — 2 из 3; основная сеть — D-74.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Threshold {
    pub min_signers: u16,
    pub participants: u16,
}

impl Threshold {
    pub fn new(min_signers: u16, participants: u16) -> Result<Self, TxError> {
        if min_signers == 0 || participants == 0 || min_signers > participants {
            return Err(TxError::Threshold);
        }
        Ok(Threshold {
            min_signers,
            participants,
        })
    }

    /// Демо-конфигурация казны хакатона (упрощение D-74 — см. `zcash-tx-api.md` §8).
    pub fn demo_2_of_3() -> Self {
        Threshold {
            min_signers: 2,
            participants: 3,
        }
    }
}

/// Локальный DKG t-из-n (тесты и демо: пакеты раундов передаются в памяти; в `zbondd` —
/// по аутентифицированному каналу). Валидирует: порог, состав, чётность ỹ группового ключа.
pub fn dkg_local<R: RngCore + CryptoRng>(
    threshold: Threshold,
    ids: &[ParticipantId],
    rng: &mut R,
) -> Result<(Vec<KeyPackage>, PublicKeyPackage), TxError> {
    if ids.len() != usize::from(threshold.participants) {
        return Err(TxError::Threshold);
    }
    let mut r1_packages: BTreeMap<ParticipantId, rp::keys::dkg::round1::Package> = BTreeMap::new();
    let mut secrets = Vec::new();
    for id in ids {
        let (secret, pkg) = rp::keys::dkg::part1(
            *id,
            threshold.participants,
            threshold.min_signers,
            &mut *rng,
        )
        .map_err(frost_err)?;
        secrets.push((id, secret));
        r1_packages.insert(*id, pkg);
    }
    let mut r2_secrets = Vec::new();
    let mut r2_packages: BTreeMap<
        ParticipantId,
        BTreeMap<ParticipantId, rp::keys::dkg::round2::Package>,
    > = BTreeMap::new();
    for (id, secret) in &secrets {
        let others: BTreeMap<_, _> = r1_packages
            .iter()
            .filter(|(k, _)| **k != **id)
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        let (s2, out) = rp::keys::dkg::part2(secret.clone(), &others).map_err(frost_err)?;
        r2_secrets.push((**id, s2));
        r2_packages.insert(**id, out);
    }
    let mut key_packages = Vec::new();
    let mut pubkey_package: Option<PublicKeyPackage> = None;
    for (id, s2) in &r2_secrets {
        let received: BTreeMap<_, _> = r2_packages
            .iter()
            .filter(|(k, _)| **k != *id)
            .map(|(k, v)| (*k, v[id].clone()))
            .collect();
        // part2/part3 ждут пакеты ТОЛЬКО других участников (max_signers − 1, frost-core dkg)
        let r1_others: BTreeMap<_, _> = r1_packages
            .iter()
            .filter(|(k, _)| **k != *id)
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        let (kp, pkp) = rp::keys::dkg::part3(s2, &r1_others, &received).map_err(frost_err)?;
        pubkey_package = Some(
            pubkey_package.map_or(Ok(pkp.clone()), |p: PublicKeyPackage| {
                if p == pkp {
                    Ok(p)
                } else {
                    Err(TxError::Frost("DKG views differ".into()))
                }
            })?,
        );
        key_packages.push(kp);
    }
    let pkp = pubkey_package.ok_or(TxError::Threshold)?;

    // Чётность ỹ группового ключа — требование Orchard/Ironwood (как в адапторном крейте).
    let vk = pkp.verifying_key().serialize().map_err(frost_err)?;
    if vk[31] & 0x80 != 0 {
        return Err(TxError::Frost("group key has odd y".into()));
    }
    // Согласованность порога и состава.
    if usize::from(threshold.min_signers) > key_packages.len() {
        return Err(TxError::Threshold);
    }
    Ok((key_packages, pkp))
}

/// Раунд 1: свежие nonce и коммитменты. `SigningNonces` — только в памяти (А-1.4).
pub fn round1_commit<R: RngCore + CryptoRng>(
    kp: &KeyPackage,
    rng: &mut R,
) -> (SigningNonces, SigningCommitments) {
    rp::round1::commit(kp.signing_share(), rng)
}

/// Раунд 2: доля подписи участника по sighash `msg` и пакету коммитментов (≥ t участников).
pub fn round2_sign(
    msg: &[u8],
    commitments: &BTreeMap<ParticipantId, SigningCommitments>,
    nonces: SigningNonces,
    kp: &KeyPackage,
) -> Result<SignatureShare, TxError> {
    let pkg = rp::SigningPackage::new(commitments.clone(), msg);
    rp::round2::sign(&pkg, &nonces, kp).map_err(frost_err)
}

/// Агрегация ≥ t долей в подпись. Меньше порога — ошибка FROST (`Threshold`).
pub fn aggregate(
    msg: &[u8],
    commitments: &BTreeMap<ParticipantId, SigningCommitments>,
    shares: &BTreeMap<ParticipantId, SignatureShare>,
    pkp: &PublicKeyPackage,
    min_signers: u16,
) -> Result<FrostSig, TxError> {
    if shares.len() < usize::from(min_signers) {
        return Err(TxError::Threshold);
    }
    let pkg = rp::SigningPackage::new(commitments.clone(), msg);
    rp::aggregate(&pkg, shares, pkp).map_err(frost_err)
}

/// Подпись → 64 Б сетевого формата `enc(R) ‖ I2LEOSP_256(z)`.
pub fn sig_to_bytes(sig: &FrostSig) -> Result<[u8; 64], TxError> {
    let v = sig.serialize().map_err(frost_err)?;
    v.try_into().map_err(|_| TxError::Decode)
}

/// Штатная проверка `reddsa` (то, что делает нода): `vk.verify(msg, sig)`.
pub fn verify(rk: [u8; 32], msg: &[u8], sig64: &[u8; 64]) -> Result<(), TxError> {
    let vk = reddsa::VerificationKey::<reddsa::orchard::SpendAuth>::try_from(rk)
        .map_err(|_| TxError::Decode)?;
    vk.verify(msg, &reddsa::Signature::from(*sig64))
        .map_err(|_| TxError::Decode)
}

/// Байты группового ключа (валидационный ключ rk трат казны).
pub fn verifying_key(pkp: &PublicKeyPackage) -> Result<[u8; 32], TxError> {
    pkp.verifying_key().serialize().map_err(frost_err).map(|v| {
        let mut out = [0u8; 32];
        out.copy_from_slice(&v);
        out
    })
}

/// Идентификатор из u16 (демо/тесты; в DKG реальных участников — из ключей).
pub fn participant(n: u16) -> Result<ParticipantId, TxError> {
    ParticipantId::try_from(n).map_err(|_| TxError::Threshold)
}

/// Хэш идентификатора для логов (не секрет).
pub fn participant_bytes(id: &ParticipantId) -> [u8; 32] {
    id_bytes(id)
}
