//! FROST 2 из 2 на RedPallas (`SpendAuthSig`) с адаптором — кошелёк сделки EP-1.
//!
//! ## Ключ
//! DKG — `reddsa::frost::redpallas::keys::dkg` (Pedersen DKG с proof of knowledge, RFC 9591
//! Appendix C / ZIP-312), `min_signers = max_signers = 2`. Trusted dealer не используется (`03` §7.2).
//! Ciphersuite `reddsa` после DKG приводит групповой ключ к чётному `ỹ` (`post_dkg`), как требует
//! вывод `ak` в Orchard; [`KeyShare::from_frost`] это перепроверяет.
//! Групповой ключ `ak = [s]G`, `s = λ₁·s₁ + λ₂·s₂`, доли `Y_i = [s_i]G`.
//!
//! ## Подпись (одна сессия = одна CET)
//! ```text
//! Раунд 1 (каждая сторона i, свежие одноразовые nonce):
//!   d_i, e_i ←$ F_q;  D_i = [d_i]G, E_i = [e_i]G;  seed_i ←$ {0,1}²⁵⁶
//!   → Round1Message{ id_i, D_i, E_i, seed_i }
//! Рандомизатор (ZIP-312: обе стороны вычисляют одинаково, конфиденциально):
//!   α  = H*_{"ZKF_EP1_AlphaRnd"}(enc(ak) ‖ Σ_sorted(id_j ‖ seed_j ‖ D_j ‖ E_j))
//!   rk = ak + [α]G            → строится tx, считается sighash M (здесь — заглушка)
//! Раунд 2 (точка исхода T = T_i оракула):
//!   L   = Σ_sorted(id_j ‖ D_j ‖ E_j)
//!   ρ_j = H*_{"ZKF_EP1_AdaptRho"}(enc(rk) ‖ enc(T) ‖ M ‖ L ‖ id_j)        ; binding factor
//!   R   = Σ (D_j + [ρ_j]E_j)
//!   R'  = R + T                                                             ; R' ≠ O
//!   c   = H*(enc(R') ‖ enc(rk) ‖ M)                                         ; H* RedPallas
//!   z_i = d_i + e_i·ρ_i + λ_i·s_i·c
//! Проверка доли:   [z_j]G == D_j + [ρ_j]E_j + [c·λ_j]Y_j
//! Агрегация:       ŝ = z₁ + z₂ + c·α   (α добавляется один раз, как в frost-rerandomized)
//! Предподпись:     (enc(R'), ŝ);  [ŝ]G == R + [c]rk   ⇔   adaptor::pre_verify(rk, M, T, ·)
//! ```
//! Дальше — те же `adapt`/`extract`, что у одиночной подписи ([`crate::adaptor`]).
//!
//! ### Отличия от RFC 9591 / frost-rerandomized
//! - В челлендж идёт `R + T`, а не `R` (суть адаптора).
//! - Binding factor связывает ещё `T` и `rk` (а значит и `α`): одна и та же пара nonce
//!   не может быть «переиспользована» под другую точку исхода без смены `ρ`.
//!   Используется собственный домен `"ZKF_EP1_AdaptRho"`, а не `H1` ciphersuite — это **не**
//!   совместимо по байтам с `frost-core` и не должно с ним смешиваться.
//! - `α` выводится из **обоих** seed и всех коммитментов (совместно, без координатора);
//!   в frost-rerandomized seed выбирает координатор. В 2 из 2 каждая сторона — сама себе
//!   координатор, поэтому seed вносят обе. Сторона, отправляющая раунд 1 последней, может
//!   перебрать свой seed и немного «выбрать» α — в ROM это ничего не даёт (α не секретен
//!   для подписантов), но отмечено в `SECURITY.md`.
//!
//! ### Nonce
//! [`SigningNonces`] не клонируется и поглощается [`sign_cet`] — повторно подписать теми же
//! nonce через API нельзя. Сессия на каждую CET и на каждый branch ID — новая.

use std::collections::BTreeMap;

use ff::Field;
use rand_core::{CryptoRng, RngCore};
use reddsa::frost::redpallas as rp;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::adaptor::{PreSignature, pre_verify, randomize_public};
use crate::curve::{
    Point, Scalar, SecretScalar, challenge, decode_nonidentity, decode_scalar, encode_point,
    hstar_with, mul_g,
};
use crate::{Error, Result, Sighash};

/// Идентификатор участника FROST.
pub type Identifier = rp::Identifier;

const RHO_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_AdaptRho";
const ALPHA_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_AlphaRnd";

fn id_bytes(id: &Identifier) -> [u8; 32] {
    let v = id.serialize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&v);
    out
}

fn id_scalar(id: &Identifier) -> Result<Scalar> {
    decode_scalar(&id_bytes(id))
}

fn bytes32(v: &[u8]) -> Result<[u8; 32]> {
    v.try_into().map_err(|_| Error::InvalidPoint)
}

fn frost_err(e: impl core::fmt::Display) -> Error {
    Error::Frost(e.to_string())
}

/// Доля ключа кошелька сделки у одной стороны (после DKG).
#[derive(Clone)]
pub struct KeyShare {
    identifier: Identifier,
    signing_share: SecretScalar,
    verifying_shares: BTreeMap<Identifier, Point>,
    ak: Point,
}

impl core::fmt::Debug for KeyShare {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("KeyShare")
            .field("identifier", &self.identifier)
            .field("ak", &encode_point(&self.ak))
            .finish_non_exhaustive()
    }
}

impl KeyShare {
    /// Из результата DKG `reddsa` (`KeyPackage` и `PublicKeyPackage`).
    ///
    /// Проверяет: ровно 2 участника, порог 2, `Y_i = [s_i]G`, `ak = Σ[λ_j]Y_j`, `ak` с чётным `ỹ`.
    pub fn from_frost(kp: &rp::keys::KeyPackage, pkp: &rp::keys::PublicKeyPackage) -> Result<Self> {
        if *kp.min_signers() != 2 || pkp.verifying_shares().len() != 2 {
            return Err(Error::InvalidParticipants);
        }
        let mut verifying_shares = BTreeMap::new();
        for (id, vs) in pkp.verifying_shares() {
            let p = decode_nonidentity(&bytes32(&vs.serialize().map_err(frost_err)?)?)?;
            verifying_shares.insert(*id, p);
        }
        let ak_enc = bytes32(&pkp.verifying_key().serialize().map_err(frost_err)?)?;
        let ak = decode_nonidentity(&ak_enc)?;
        if ak_enc[31] & 0x80 != 0 {
            return Err(Error::OddAk);
        }
        let mut ss = zeroize::Zeroizing::new([0u8; 32]);
        ss.copy_from_slice(&kp.signing_share().serialize());
        let signing_share = SecretScalar::from_bytes(&ss)?;
        let me = *kp.identifier();
        if verifying_shares.get(&me) != Some(&signing_share.public()) {
            return Err(Error::Frost(
                "signing share does not match verifying share".into(),
            ));
        }
        let ids: Vec<Identifier> = verifying_shares.keys().copied().collect();
        let mut sum = Point::identity();
        for id in &ids {
            sum += verifying_shares[id] * lagrange(id, &ids)?;
        }
        if sum != ak {
            return Err(Error::Frost(
                "verifying shares inconsistent with group key".into(),
            ));
        }
        Ok(Self {
            identifier: me,
            signing_share,
            verifying_shares,
            ak,
        })
    }

    /// Идентификатор этой стороны.
    pub fn identifier(&self) -> Identifier {
        self.identifier
    }

    /// Групповой ключ `ak` (нерандомизированный; в цепочке не появляется, там только `rk`).
    pub fn ak(&self) -> Point {
        self.ak
    }

    /// Публичные доли `Y_j` обеих сторон.
    pub fn verifying_shares(&self) -> &BTreeMap<Identifier, Point> {
        &self.verifying_shares
    }
}

/// Коэффициент Лагранжа `λ_i = Π_{j≠i} x_j / (x_j − x_i)` в точке 0.
fn lagrange(i: &Identifier, ids: &[Identifier]) -> Result<Scalar> {
    let xi = id_scalar(i)?;
    let mut num = Scalar::ONE;
    let mut den = Scalar::ONE;
    for j in ids {
        if j == i {
            continue;
        }
        let xj = id_scalar(j)?;
        num *= xj;
        den *= xj - xi;
    }
    let inv: Option<Scalar> = den.invert().into();
    Ok(num * inv.ok_or(Error::InvalidParticipants)?)
}

/// Локальный прогон DKG 2 из 2 (`reddsa::frost::redpallas::keys::dkg`) для двух сторон.
///
/// Сообщения раундов передаются в памяти. В `zbondd` то же самое идёт через аутентифицированный
/// канал между сторонами; пакеты раунда 2 — конфиденциально.
pub fn dkg_local_2of2<R: RngCore + CryptoRng>(rng: &mut R) -> Result<(KeyShare, KeyShare)> {
    use rp::keys::dkg;
    let id1 = Identifier::try_from(1u16).map_err(frost_err)?;
    let id2 = Identifier::try_from(2u16).map_err(frost_err)?;
    let (s1, p1) = dkg::part1(id1, 2, 2, &mut *rng).map_err(frost_err)?;
    let (s2, p2) = dkg::part1(id2, 2, 2, &mut *rng).map_err(frost_err)?;
    let r1_for_1 = BTreeMap::from([(id2, p2.clone())]);
    let r1_for_2 = BTreeMap::from([(id1, p1.clone())]);
    let (s1b, out1) = dkg::part2(s1, &r1_for_1).map_err(frost_err)?;
    let (s2b, out2) = dkg::part2(s2, &r1_for_2).map_err(frost_err)?;
    let r2_for_1 = BTreeMap::from([(id2, out2[&id1].clone())]);
    let r2_for_2 = BTreeMap::from([(id1, out1[&id2].clone())]);
    let (kp1, pkp1) = dkg::part3(&s1b, &r1_for_1, &r2_for_1).map_err(frost_err)?;
    let (kp2, pkp2) = dkg::part3(&s2b, &r1_for_2, &r2_for_2).map_err(frost_err)?;
    if pkp1 != pkp2 {
        return Err(Error::Frost("DKG views differ".into()));
    }
    Ok((
        KeyShare::from_frost(&kp1, &pkp1)?,
        KeyShare::from_frost(&kp2, &pkp2)?,
    ))
}

/// Публичные коммитменты nonce `(D_i, E_i)`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NonceCommitments {
    /// `D_i = [d_i]G` (hiding).
    pub hiding: Point,
    /// `E_i = [e_i]G` (binding).
    pub binding: Point,
}

/// Одноразовые секретные nonce раунда 1. Не `Clone`: поглощаются [`sign`]; затираются при удалении.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct SigningNonces {
    hiding: SecretScalar,
    binding: SecretScalar,
    #[zeroize(skip)]
    commitments: NonceCommitments,
}

/// Сообщение раунда 1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Round1Message {
    /// Отправитель.
    pub identifier: Identifier,
    /// `(D_i, E_i)`.
    pub commitments: NonceCommitments,
    /// Вклад в seed рандомизатора `α` (передаётся только второй стороне, конфиденциально).
    pub randomizer_seed: [u8; 32],
}

/// Раунд 1: свежие nonce и seed рандомизатора.
pub fn commit<R: RngCore + CryptoRng>(
    share: &KeyShare,
    rng: &mut R,
) -> (SigningNonces, Round1Message) {
    let hiding = SecretScalar::random(rng);
    let binding = SecretScalar::random(rng);
    let commitments = NonceCommitments {
        hiding: hiding.public(),
        binding: binding.public(),
    };
    let mut randomizer_seed = [0u8; 32];
    rng.fill_bytes(&mut randomizer_seed);
    (
        SigningNonces {
            hiding,
            binding,
            commitments,
        },
        Round1Message {
            identifier: share.identifier,
            commitments,
            randomizer_seed,
        },
    )
}

fn check_round1(
    ak_share: &KeyShare,
    msgs: &[Round1Message; 2],
) -> Result<BTreeMap<Identifier, Round1Message>> {
    let map: BTreeMap<Identifier, Round1Message> =
        msgs.iter().map(|m| (m.identifier, *m)).collect();
    if map.len() != 2
        || map
            .keys()
            .any(|id| !ak_share.verifying_shares.contains_key(id))
    {
        return Err(Error::InvalidParticipants);
    }
    for m in map.values() {
        if bool::from(m.commitments.hiding.is_identity())
            || bool::from(m.commitments.binding.is_identity())
        {
            return Err(Error::IdentityPoint);
        }
    }
    Ok(map)
}

use group::Group as _;

/// Совместный рандомизатор `α` (см. модульную документацию). Обе стороны получают одно значение.
pub fn derive_randomizer(share: &KeyShare, round1: &[Round1Message; 2]) -> Result<Scalar> {
    let map = check_round1(share, round1)?;
    let mut buf = Vec::with_capacity(32 + 2 * 128);
    buf.extend_from_slice(&encode_point(&share.ak));
    for (id, m) in &map {
        buf.extend_from_slice(&id_bytes(id));
        buf.extend_from_slice(&m.randomizer_seed);
        buf.extend_from_slice(&encode_point(&m.commitments.hiding));
        buf.extend_from_slice(&encode_point(&m.commitments.binding));
    }
    Ok(hstar_with(ALPHA_PERSONALIZATION, &[&buf]))
}

/// Пакет подписи одной CET: всё публичное, что нужно раунду 2 и агрегации.
#[derive(Clone, Debug)]
pub struct AdaptorSigningPackage {
    msg: Sighash,
    adaptor_point: Point,
    commitments: BTreeMap<Identifier, NonceCommitments>,
    alpha: Scalar,
    rk: Point,
    binding_factors: BTreeMap<Identifier, Scalar>,
    group_commitment: Point,
    r_prime_enc: [u8; 32],
    challenge: Scalar,
}

impl AdaptorSigningPackage {
    /// Собрать пакет из сообщений раунда 1, sighash и точки исхода `T`.
    pub fn new(
        share: &KeyShare,
        round1: &[Round1Message; 2],
        msg: Sighash,
        adaptor_point: Point,
    ) -> Result<Self> {
        if bool::from(adaptor_point.is_identity()) {
            return Err(Error::IdentityPoint);
        }
        let map = check_round1(share, round1)?;
        let alpha = derive_randomizer(share, round1)?;
        let rk = randomize_public(&share.ak, &alpha);
        let rk_enc = encode_point(&rk);
        let t_enc = encode_point(&adaptor_point);
        let mut list = Vec::with_capacity(2 * 96);
        for (id, m) in &map {
            list.extend_from_slice(&id_bytes(id));
            list.extend_from_slice(&encode_point(&m.commitments.hiding));
            list.extend_from_slice(&encode_point(&m.commitments.binding));
        }
        let mut binding_factors = BTreeMap::new();
        let mut r = Point::identity();
        for (id, m) in &map {
            let rho = hstar_with(
                RHO_PERSONALIZATION,
                &[&rk_enc, &t_enc, &msg, &list, &id_bytes(id)],
            );
            r += m.commitments.hiding + m.commitments.binding * rho;
            binding_factors.insert(*id, rho);
        }
        let r_prime = r + adaptor_point;
        if bool::from(r_prime.is_identity()) {
            return Err(Error::IdentityPoint);
        }
        let r_prime_enc = encode_point(&r_prime);
        let c = challenge(&r_prime_enc, &rk_enc, &msg);
        Ok(Self {
            msg,
            adaptor_point,
            commitments: map.into_iter().map(|(k, v)| (k, v.commitments)).collect(),
            alpha,
            rk,
            binding_factors,
            group_commitment: r,
            r_prime_enc,
            challenge: c,
        })
    }

    /// `α` этой сессии (секрет сторон: вместе с `rk` раскрывает `ak`).
    pub fn alpha(&self) -> Scalar {
        self.alpha
    }
    /// `rk = ak + [α]G` — ключ, под которым проверяется подпись траты.
    pub fn rk(&self) -> Point {
        self.rk
    }
    /// Подписываемое сообщение.
    pub fn msg(&self) -> &Sighash {
        &self.msg
    }
    /// Точка адаптора `T`.
    pub fn adaptor_point(&self) -> Point {
        self.adaptor_point
    }
    /// `R = Σ(D_j + [ρ_j]E_j)` (без `T`).
    pub fn group_commitment(&self) -> Point {
        self.group_commitment
    }
}

/// Доля предподписи `z_i`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SignatureShare {
    /// Автор.
    pub identifier: Identifier,
    /// `z_i = d_i + e_i·ρ_i + λ_i·s_i·c`.
    pub z: Scalar,
}

/// Раунд 2: доля предподписи. Поглощает nonce.
///
/// **Сырой путь, не в публичном API** (аудит А-1.3, EP-1 §5.2): приложение вызывает только
/// [`sign_cet`] — слой политики подписанта. Здесь без проверок выплат и точки: проверку tx
/// и пересчёт `T` делает вызывающий слой **до** этого вызова (PCZT, §5.2, §7).
pub(crate) fn sign_raw(
    share: &KeyShare,
    nonces: SigningNonces,
    pkg: &AdaptorSigningPackage,
) -> Result<SignatureShare> {
    let me = share.identifier;
    if pkg.commitments.get(&me) != Some(&nonces.commitments) {
        return Err(Error::InvalidParticipants);
    }
    let ids: Vec<Identifier> = pkg.commitments.keys().copied().collect();
    let lambda = lagrange(&me, &ids)?;
    let rho = pkg.binding_factors[&me];
    let z = nonces.hiding.expose()
        + nonces.binding.expose() * rho
        + lambda * share.signing_share.expose() * pkg.challenge;
    drop(nonces);
    Ok(SignatureShare { identifier: me, z })
}

/// Эталонные выплаты одной CET. Заполняется из `zbond_escrow_grid::payout(params, i)` в слое,
/// который видит обе библиотеки (SDK-фасад, тест-векторы): крейт адаптора сознательно не
/// зависит от сетки — он только сверяет «заявлено == эталон» (аудит А-1.3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ExpectedPayout {
    /// Покупателю.
    pub buyer: u64,
    /// Продавцу.
    pub seller: u64,
    /// Казне: γ (выход на приём γ).
    pub treasury: u64,
    /// Пулу суда (V_court).
    pub court_pool: u64,
    /// Комиссия сети (не выход).
    pub fee: u64,
}

/// Раунд 2 **через слой политики подписанта** (MUST, аудит А-1.3, EP-1 §5.2).
///
/// Единственный публичный путь к раунду 2. Подписать можно только CET, для которой:
///   1) `t_local` — точка исхода, пересчитанная стороной из `OracleAnnounce` (§6.3),
///      совпадает с точкой адаптора пакета (подменённый пакет с чужой `T` отвергается);
///   2) выплаты собранной tx (`claimed`) байт-в-байт совпадают с эталоном `expected`,
///      посчитанным локально из `payout(params, i)` (CET с чужими выходами не подписывается).
///
/// С sighash сторона разбирается до вызова (PCZT, §7): привязка доли к сообщению — в
/// челлендже пакета ([`AdaptorSigningPackage::new`]).
pub fn sign_cet(
    share: &KeyShare,
    nonces: SigningNonces,
    pkg: &AdaptorSigningPackage,
    t_local: Point,
    expected: ExpectedPayout,
    claimed: ExpectedPayout,
) -> Result<SignatureShare> {
    if t_local != pkg.adaptor_point() {
        return Err(Error::PolicyMismatch);
    }
    if claimed != expected {
        return Err(Error::PolicyMismatch);
    }
    sign_raw(share, nonces, pkg)
}

/// Проверка доли: `[z_j]G == D_j + [ρ_j]E_j + [c·λ_j]Y_j`.
pub fn verify_share(
    share_info: &KeyShare,
    pkg: &AdaptorSigningPackage,
    s: &SignatureShare,
) -> Result<()> {
    let bad = || Error::InvalidSignatureShare(id_bytes(&s.identifier).to_vec());
    let com = pkg.commitments.get(&s.identifier).ok_or_else(bad)?;
    let y = share_info
        .verifying_shares
        .get(&s.identifier)
        .ok_or_else(bad)?;
    let ids: Vec<Identifier> = pkg.commitments.keys().copied().collect();
    let lambda = lagrange(&s.identifier, &ids)?;
    let rho = pkg.binding_factors[&s.identifier];
    let rhs = com.hiding + com.binding * rho + y * (pkg.challenge * lambda);
    if mul_g(&s.z) == rhs {
        Ok(())
    } else {
        Err(bad())
    }
}

/// Агрегация: проверка обеих долей, `ŝ = z₁ + z₂ + c·α`, проверка предподписи.
pub fn aggregate(
    share_info: &KeyShare,
    pkg: &AdaptorSigningPackage,
    shares: &[SignatureShare; 2],
) -> Result<PreSignature> {
    if shares[0].identifier == shares[1].identifier {
        return Err(Error::InvalidParticipants);
    }
    let mut s_hat = pkg.challenge * pkg.alpha;
    for s in shares {
        verify_share(share_info, pkg, s)?;
        s_hat += s.z;
    }
    let pre = PreSignature {
        r_enc: pkg.r_prime_enc,
        s_hat,
    };
    pre_verify(&pkg.rk, &pkg.msg, &pkg.adaptor_point, &pre)?;
    Ok(pre)
}
