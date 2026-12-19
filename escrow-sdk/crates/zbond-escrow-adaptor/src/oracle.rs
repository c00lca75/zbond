//! Оракул исходов EP-1: ключ и nonce **на сделку**, точки исходов, аттестация, доказательство вины.
//!
//! ## Уравнения (одиночный оракул)
//! ```text
//! Ключ и nonce сделки:   x, k ←$ F_q*;   P = [x]G,   R_o = [k]G            ; G — генератор SpendAuth
//! Челлендж исхода i:     c_i = H*_{"ZKF_EP1_OracleCh"}(len‖"ZBOND EP-1 oracle" ‖ deal_id ‖ version ‖ grid_v ‖ i ‖ enc(R_o) ‖ enc(P))
//! Точка исхода:          T_i = R_o + [c_i]P                                 ; T_i ≠ O
//! Аттестация исхода i:   s_i = k + c_i·x;   проверка  [s_i]G == T_i
//! ```
//! `s_i` — это и есть секрет адаптора `t` для CET исхода `i`: `T_i` можно посчитать при подписании
//! CET (до решения), а `s_i` появляется только при аттестации.
//!
//! **Двойная аттестация** `i ≠ j` с одним `k`: `s_i − s_j = (c_i − c_j)·x` ⇒
//! `x = (s_i − s_j)/(c_i − c_j)`, затем `k = s_i − c_i·x`. Это и есть доказательство вины
//! ([`EquivocationProof`]); ключ сделки, а не общий ключ оракула (`p1` §3.2, вариант B).
//!
//! ## Два оракула (комитет И валидаторы) с делинеаризацией (`p1` §3.2 п.4, B §2.5)
//! ```text
//! μ_i = H*_{"ZKF_EP1_OracleMu"}(deal_id ‖ version ‖ grid_v ‖ i ‖ enc(R_c) ‖ enc(R_v) ‖ enc(P_c) ‖ enc(P_v))
//! T_i = T_c(i) + [μ_i]T_v(i),    t_i = s_c(i) + μ_i·s_v(i)
//! ```
//! Без `μ_i` второй оракул, выбрав `R_v` после `R_c`, мог бы погасить точку первого
//! («oracle-on-oracle rogue nonce»); с `μ_i` это требует контроля хэша. Commit–reveal `R_c`, `R_v`
//! в разных блоках — на уровне протокола цепочки (здесь не реализовано).
//!
//! ## Что не сделано
//! Порог (комитет 3/5, валидаторы 43/64, nonce из DKG по Stinson–Strobl/GJKR) — **TODO**.
//! В прототипе — одиночный [`LocalOracle`] за трейтом [`Oracle`] (`50` §3).

use std::collections::BTreeMap;

use ff::Field;
use group::Group as _;
use rand_core::{CryptoRng, RngCore};

use crate::curve::{
    Point, Scalar, SecretScalar, decode_nonidentity, encode_point, hstar_with, mul_g,
};
use crate::{Error, Result};

const CHALLENGE_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_OracleCh";
const MU_PERSONALIZATION: &[u8; 16] = b"ZKF_EP1_OracleMu";
/// Доменная строка челленджа исхода (входит в хэш с префиксом длины).
pub const ORACLE_DOMAIN: &[u8] = b"ZBOND EP-1 oracle";

/// Ссылка на сделку: идентификатор, версия контракта и версия сетки
/// (`51` T-12: у новой версии — свои точки; LR-02: `version` и `grid_v` — в челлендже).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub struct DealRef {
    /// `deal_id` (32 байта, каноническая форма — EP-1 §6.2, LR-02).
    pub deal_id: [u8; 32],
    /// Версия контракта сделки.
    pub version: u32,
    /// Версия сетки исходов (`grid_v`, DS `DealContract.20` / §14.9).
    pub grid_v: u32,
}

/// Объявление оракула для одной сделки: `(P, R_o)` и размер сетки исходов.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Announcement {
    /// Сделка.
    pub deal: DealRef,
    /// Число исходов сетки (57 при `max_level = 0`).
    pub n_outcomes: u32,
    /// `P = [x]G`.
    pub p: Point,
    /// `R_o = [k]G`.
    pub r: Point,
}

impl Announcement {
    /// Разбор из кодировок с проверкой (канонично, не `O`).
    pub fn from_encoded(
        deal: DealRef,
        n_outcomes: u32,
        p: &[u8; 32],
        r: &[u8; 32],
    ) -> Result<Self> {
        Ok(Self {
            deal,
            n_outcomes,
            p: decode_nonidentity(p)?,
            r: decode_nonidentity(r)?,
        })
    }

    fn check_index(&self, i: u32) -> Result<()> {
        if i < self.n_outcomes {
            Ok(())
        } else {
            Err(Error::OutcomeOutOfRange)
        }
    }

    /// `c_i`.
    pub fn outcome_challenge(&self, i: u32) -> Result<Scalar> {
        self.check_index(i)?;
        let dom_len = [ORACLE_DOMAIN.len() as u8];
        Ok(hstar_with(
            CHALLENGE_PERSONALIZATION,
            &[
                &dom_len,
                ORACLE_DOMAIN,
                &self.deal.deal_id,
                &self.deal.version.to_le_bytes(),
                &self.deal.grid_v.to_le_bytes(),
                &i.to_le_bytes(),
                &encode_point(&self.r),
                &encode_point(&self.p),
            ],
        ))
    }

    /// `T_i = R_o + [c_i]P` (≠ `O`).
    pub fn outcome_point(&self, i: u32) -> Result<Point> {
        let t = self.r + self.p * self.outcome_challenge(i)?;
        if bool::from(t.is_identity()) {
            return Err(Error::IdentityPoint);
        }
        Ok(t)
    }

    /// Все точки исходов `T_0 … T_{n−1}`.
    pub fn outcome_points(&self) -> Result<Vec<Point>> {
        (0..self.n_outcomes)
            .map(|i| self.outcome_point(i))
            .collect()
    }

    /// Проверка аттестации: та же сделка, `[s_i]G == T_i`.
    pub fn verify_attestation(&self, a: &Attestation) -> Result<()> {
        if a.deal != self.deal {
            return Err(Error::UnknownDeal);
        }
        if mul_g(&a.s) == self.outcome_point(a.outcome)? {
            Ok(())
        } else {
            Err(Error::InvalidAttestation)
        }
    }
}

/// Аттестация исхода: `s_i = k + c_i·x` — публичный скаляр, он же секрет адаптора CET `i`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Attestation {
    /// Сделка.
    pub deal: DealRef,
    /// Номер исхода.
    pub outcome: u32,
    /// `s_i`.
    pub s: Scalar,
}

/// Секреты оракула для одной сделки: `x`, `k`. Затираются при удалении. Не `Clone` (А-1.6):
/// копии секретов сделки в памяти — лишняя поверхность; передача — только по `&self`.
#[derive(Debug)]
pub struct DealOracleSecret {
    x: SecretScalar,
    k: SecretScalar,
}

impl DealOracleSecret {
    /// Свежие `x`, `k`.
    pub fn random<R: RngCore + CryptoRng>(rng: &mut R) -> Self {
        Self {
            x: SecretScalar::random(rng),
            k: SecretScalar::random(rng),
        }
    }

    /// Объявление `(P, R_o)` для сделки.
    pub fn announcement(&self, deal: DealRef, n_outcomes: u32) -> Announcement {
        Announcement {
            deal,
            n_outcomes,
            p: self.x.public(),
            r: self.k.public(),
        }
    }

    /// `s_i = k + c_i·x` **без** защиты от повторной аттестации. Защиту держит [`LocalOracle`]
    /// (и в рабочей версии — правило консенсуса «одна аттестация на (сделка, версия)»).
    pub fn sign_outcome(&self, ann: &Announcement, i: u32) -> Result<Attestation> {
        if ann.p != self.x.public() || ann.r != self.k.public() {
            return Err(Error::UnknownDeal);
        }
        let c = ann.outcome_challenge(i)?;
        Ok(Attestation {
            deal: ann.deal,
            outcome: i,
            s: self.k.expose() + c * self.x.expose(),
        })
    }
}

/// Доказательство вины: две корректные аттестации разных исходов одной сделки.
#[derive(Clone, Copy, Debug)]
pub struct EquivocationProof {
    /// Объявление.
    pub announcement: Announcement,
    /// Первая аттестация.
    pub a: Attestation,
    /// Вторая аттестация.
    pub b: Attestation,
}

impl EquivocationProof {
    /// Проверить и раскрыть ключ сделки: `(x, k)`; гарантирует `[x]G == P`, `[k]G == R_o`.
    pub fn verify_and_extract(&self) -> Result<(Scalar, Scalar)> {
        let ann = &self.announcement;
        ann.verify_attestation(&self.a)?;
        ann.verify_attestation(&self.b)?;
        if self.a.outcome == self.b.outcome {
            return Err(Error::NotEquivocation);
        }
        let ca = ann.outcome_challenge(self.a.outcome)?;
        let cb = ann.outcome_challenge(self.b.outcome)?;
        let inv: Option<Scalar> = (ca - cb).invert().into();
        let x = (self.a.s - self.b.s) * inv.ok_or(Error::NotEquivocation)?;
        let k = self.a.s - ca * x;
        if mul_g(&x) != ann.p || mul_g(&k) != ann.r {
            return Err(Error::NotEquivocation);
        }
        Ok((x, k))
    }
}

/// Объявления двух независимых оракулов одной сделки (комитет И валидаторы).
#[derive(Clone, Copy, Debug)]
pub struct CompositeAnnouncement {
    /// Комитет (`P_c`, `R_c`).
    pub committee: Announcement,
    /// Валидаторы (`P_v`, `R_v`).
    pub validators: Announcement,
}

impl CompositeAnnouncement {
    /// Объединить; сделка и сетка должны совпадать.
    pub fn new(committee: Announcement, validators: Announcement) -> Result<Self> {
        if committee.deal != validators.deal || committee.n_outcomes != validators.n_outcomes {
            return Err(Error::UnknownDeal);
        }
        Ok(Self {
            committee,
            validators,
        })
    }

    /// `μ_i`.
    pub fn mu(&self, i: u32) -> Result<Scalar> {
        self.committee.check_index(i)?;
        let (c, v) = (&self.committee, &self.validators);
        Ok(hstar_with(
            MU_PERSONALIZATION,
            &[
                &c.deal.deal_id,
                &c.deal.version.to_le_bytes(),
                &c.deal.grid_v.to_le_bytes(),
                &i.to_le_bytes(),
                &encode_point(&c.r),
                &encode_point(&v.r),
                &encode_point(&c.p),
                &encode_point(&v.p),
            ],
        ))
    }

    /// `T_i = T_c(i) + [μ_i]T_v(i)`.
    pub fn outcome_point(&self, i: u32) -> Result<Point> {
        let t =
            self.committee.outcome_point(i)? + self.validators.outcome_point(i)? * self.mu(i)?;
        if bool::from(t.is_identity()) {
            return Err(Error::IdentityPoint);
        }
        Ok(t)
    }

    /// `t_i = s_c + μ_i·s_v` после проверки обеих аттестаций одного исхода.
    pub fn combine(&self, ac: &Attestation, av: &Attestation) -> Result<Scalar> {
        if ac.outcome != av.outcome {
            return Err(Error::InvalidAttestation);
        }
        self.committee.verify_attestation(ac)?;
        self.validators.verify_attestation(av)?;
        Ok(ac.s + av.s * self.mu(ac.outcome)?)
    }
}

/// Сменный оракул (`50` §3). Методы берут `&mut self`: оракул хранит состояние
/// (секреты сделок и факт аттестации).
pub trait Oracle {
    /// Заранее: объявление (`P`, `R_o`) сделки для сетки из `n_outcomes` исходов.
    fn announce<R: RngCore + CryptoRng>(
        &mut self,
        deal: DealRef,
        n_outcomes: u32,
        rng: &mut R,
    ) -> Result<Announcement>;
    /// По итогу: скаляр исхода. Не более одной аттестации на сделку.
    fn attest(&mut self, deal: &DealRef, outcome: u32) -> Result<Attestation>;
}

/// Одиночный оракул в памяти (прототип). **TODO: порог** — комитет 3/5 и валидаторы 43/64,
/// пакетный DKG `(x_d, k_d)` на эпоху, частичные аттестации с атрибуцией.
#[derive(Default, Debug)]
pub struct LocalOracle {
    deals: BTreeMap<DealRef, (DealOracleSecret, Announcement, Option<u32>)>,
}

impl LocalOracle {
    /// Пустой оракул.
    pub fn new() -> Self {
        Self::default()
    }
}

impl Oracle for LocalOracle {
    fn announce<R: RngCore + CryptoRng>(
        &mut self,
        deal: DealRef,
        n_outcomes: u32,
        rng: &mut R,
    ) -> Result<Announcement> {
        if self.deals.contains_key(&deal) {
            return Err(Error::AlreadyAnnounced);
        }
        let sec = DealOracleSecret::random(rng);
        let ann = sec.announcement(deal, n_outcomes);
        ann.outcome_points()?; // все T_i ≠ O
        self.deals.insert(deal, (sec, ann, None));
        Ok(ann)
    }

    fn attest(&mut self, deal: &DealRef, outcome: u32) -> Result<Attestation> {
        let (sec, ann, done) = self.deals.get_mut(deal).ok_or(Error::UnknownDeal)?;
        if done.is_some() {
            return Err(Error::AlreadyAttested);
        }
        let a = sec.sign_outcome(ann, outcome)?;
        *done = Some(outcome);
        Ok(a)
    }
}
