//! Суммы выплат CET по исходам (FB §2.3, `05` §3.5, `30` §2).
//!
//! ```text
//! own      = F₀' + R_app                         fee = 2·fee_half
//! to_b     = ⌈V·xi/10⌉       D = ⌈C·di/4⌉        γ_out = ⌈γ·(V − to_b)⌉
//! Court(L) = F₀' + Σ_{k=1..L} F_k               court_b = ⌊Court·(10−xi)/10⌋,  court_s = Court − court_b
//! buyer    = to_b + D + own − court_b
//! seller   = (V − to_b − γ_out) + (C − D) + own − court_s
//! release  = узел (0, 0) без оплаты суда;  default → продавцу = release,  default → покупателю = возврат вкладов
//! ```
//! Инвариант: `buyer + seller + treasury + court_pool + fee = L_b + L_s`, все выходы ≥ 0.

use crate::outcome::{Outcome, OutcomeIdx, grid_outcomes};
use crate::params::{DealParams, Side, ceil_bp};
use crate::{Error, Result, Zat};

/// Выходы одной CET. Получатели — по FB §2.3 `Payouts`: покупатель, продавец, казна (γ), пул суда (V_court), комиссия сети.
///
/// EP-1 ОТКРЫТО: genesis §2 делит γ «50 % казне / 50 % фонду разработки», но FB §2.3, `05` §3.5 и `GammaProof` (FB §2.8:
/// одна заметка на `treasury_fee_addr`, `V_proven = value·10⁴/γ`) задают **один** выход γ; пятый выход сломал бы и
/// 4 Actions / `fee_half`. Поэтому в CET один выход `treasury`, деление — внутри казны ([`Payout::gamma_split`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Payout {
    /// Покупателю.
    pub buyer: Zat,
    /// Продавцу.
    pub seller: Zat,
    /// Казне: γ (счёт приёма γ, `treasury_fee_addr`).
    pub treasury: Zat,
    /// Пулу суда (V_court): `Court(L)`.
    pub court_pool: Zat,
    /// Комиссия сети (не выход).
    pub fee: Zat,
}

impl Payout {
    /// Ненулевые выходы транзакции в фиксированном порядке (покупатель, продавец, казна, пул суда).
    /// Выход 0 зат не создаётся (FB §2.3: заменяется фиктивной заметкой при паддинге до 4 Actions).
    pub fn outputs(&self) -> impl Iterator<Item = Zat> {
        [self.buyer, self.seller, self.treasury, self.court_pool]
            .into_iter()
            .filter(|z| z.0 > 0)
    }

    /// `Σ выходов + fee`.
    pub fn total(&self) -> Result<Zat> {
        Zat::sum([
            self.buyer,
            self.seller,
            self.treasury,
            self.court_pool,
            self.fee,
        ])
    }

    /// Деление γ внутри казны: `(казне ⌈γ/2⌉, фонду разработки ⌊γ/2⌋)` по genesis §2 (50 / 50). Не выходы CET.
    ///
    /// EP-1 ОТКРЫТО: округление половины не задано; доли D-33/`21` §3.3 пересматриваются (20/40/40).
    pub fn gamma_split(&self) -> Result<(Zat, Zat)> {
        let t = self.treasury.mul_div_ceil(1, 2)?;
        Ok((t, self.treasury.checked_sub(t)?))
    }
}

/// Выплата CET для исхода. Проверяет параметры, инвариант суммы и порог пыли.
pub fn payout(p: &DealParams, o: Outcome) -> Result<Payout> {
    p.validate()?;
    let idx = o.idx(p.max_level)?;
    let r = payout_unchecked(p, o)?;
    check(p, idx, &r)?;
    Ok(r)
}

/// Все исходы сетки `(outcome_idx, выплата)` в порядке индекса (DS §14.9): 57 / 112 / 167.
pub fn grid(p: &DealParams) -> Result<Vec<(OutcomeIdx, Payout)>> {
    p.validate()?;
    grid_outcomes(p.max_level)?
        .into_iter()
        .map(|o| {
            let idx = o.idx(p.max_level)?;
            let r = payout_unchecked(p, o)?;
            check(p, idx, &r)?;
            Ok((idx, r))
        })
        .collect()
}

fn check(p: &DealParams, idx: OutcomeIdx, r: &Payout) -> Result<()> {
    if r.total()? != p.locks()?.total {
        return Err(Error::Invariant("Σ выходов + fee ≠ вход эскроу"));
    }
    let t = p.dust_threshold;
    if let Some(a) = r.outputs().find(|a| *a < t) {
        return Err(Error::Dust {
            idx: idx.0,
            amount: a.0,
            threshold: t.0,
        });
    }
    Ok(())
}

fn payout_unchecked(p: &DealParams, o: Outcome) -> Result<Payout> {
    let fee = p.fee()?;
    let own = p.own()?;
    let release = || -> Result<Payout> {
        let g = ceil_bp(p.v, p.gamma_bp)?;
        Ok(Payout {
            buyer: own,
            seller: p.v.checked_sub(g)?.checked_add(p.c)?.checked_add(own)?,
            treasury: g,
            court_pool: Zat::ZERO,
            fee,
        })
    };
    match o {
        Outcome::Release => release(),
        Outcome::Default => match p.default_to {
            // D-72 В-4: γ, если продавцу идёт V.
            Side::Seller => release(),
            Side::Buyer => Ok(Payout {
                buyer: p.v.checked_add(own)?,
                seller: p.c.checked_add(own)?,
                treasury: Zat::ZERO,
                court_pool: Zat::ZERO,
                fee,
            }),
        },
        Outcome::Ruling { xi, di, level } | Outcome::Settle { xi, di, level } => {
            // EP-1 ОТКРЫТО: Settle до начала суда — кооперативная tx вне сетки (FB §2.3); здесь Settle = CET узла
            // с оплатой суда Court(L) ≥ F₀' даже при level = 0 без фактического спора.
            let xi = u64::from(xi);
            let di = u64::from(di);
            let to_b = p.v.mul_div_ceil(xi, 10)?; // в пользу пострадавшего (`15` §2.4)
            let damage = p.c.mul_div_ceil(di, 4)?;
            let court = p.court(level)?;
            let court_b = court.mul_div_floor(10 - xi, 10)?; // ℓ_b = 1 − x
            let court_s = court.checked_sub(court_b)?; // ℓ_s = x
            let v_seller = p.v.checked_sub(to_b)?;
            let g = ceil_bp(v_seller, p.gamma_bp)?; // D-72 В-4: γ с доли продавца
            Ok(Payout {
                buyer: to_b
                    .checked_add(damage)?
                    .checked_add(own)?
                    .checked_sub(court_b)?,
                seller: v_seller
                    .checked_sub(g)?
                    .checked_add(p.c.checked_sub(damage)?)?
                    .checked_add(own)?
                    .checked_sub(court_s)?,
                treasury: g,
                court_pool: court,
                fee,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p1zec(max_level: u8) -> DealParams {
        DealParams::genesis(Zat(100_000_000), Zat(100_000_000), max_level).unwrap()
    }

    #[test]
    fn release_numbers() {
        let p = p1zec(0);
        let r = payout(&p, Outcome::Release).unwrap();
        // own = 2 000 000; γ = 500 000.
        assert_eq!(r.buyer, Zat(2_000_000));
        assert_eq!(
            r.seller,
            Zat(100_000_000 - 500_000 + 100_000_000 + 2_000_000)
        );
        assert_eq!(r.treasury, Zat(500_000));
        assert_eq!(r.court_pool, Zat(0));
        assert_eq!(r.fee, Zat(20_000));
        assert_eq!(r.gamma_split(), Ok((Zat(250_000), Zat(250_000))));
    }

    #[test]
    fn t19_xi10_di4_nonnegative() {
        // `51` T-19: при xi = 10, di = 4 продавцу 0 + 0 + (own − Court(L)).
        let p = p1zec(2);
        let r = payout(
            &p,
            Outcome::Ruling {
                xi: 10,
                di: 4,
                level: 0,
            },
        )
        .unwrap();
        assert_eq!(r.seller, Zat(16_000_000));
        assert_eq!(r.treasury, Zat(0));
        let r = payout(
            &p,
            Outcome::Ruling {
                xi: 10,
                di: 4,
                level: 2,
            },
        )
        .unwrap();
        assert_eq!(r.seller, Zat(0));
        assert_eq!(r.court_pool, Zat(18_000_000));
        assert_eq!(r.buyer, Zat(100_000_000 + 100_000_000 + 18_000_000));
    }

    #[test]
    fn ruling_split() {
        let p = p1zec(1);
        // xi = 3, di = 1, L = 1: to_b = 30 000 000, D = 25 000 000, Court = 8 000 000, court_b = 5 600 000.
        let r = payout(
            &p,
            Outcome::Ruling {
                xi: 3,
                di: 1,
                level: 1,
            },
        )
        .unwrap();
        let own = 8_000_000u64;
        assert_eq!(r.buyer, Zat(30_000_000 + 25_000_000 + own - 5_600_000));
        assert_eq!(r.treasury, Zat(350_000));
        assert_eq!(
            r.seller,
            Zat(70_000_000 - 350_000 + 75_000_000 + own - 2_400_000)
        );
        assert_eq!(
            payout(
                &p,
                Outcome::Settle {
                    xi: 3,
                    di: 1,
                    level: 1
                }
            ),
            Ok(r)
        );
    }

    #[test]
    fn default_paths() {
        let mut p = p1zec(0);
        assert_eq!(payout(&p, Outcome::Default), payout(&p, Outcome::Release));
        p.default_to = Side::Buyer;
        let r = payout(&p, Outcome::Default).unwrap();
        assert_eq!(
            (r.buyer, r.seller, r.treasury, r.court_pool),
            (Zat(102_000_000), Zat(102_000_000), Zat(0), Zat(0))
        );
    }

    #[test]
    fn odd_fee_rounds_up() {
        let mut p = p1zec(0);
        p.payout_fee = Zat(20_001);
        let r = payout(&p, Outcome::Release).unwrap();
        assert_eq!(r.fee, Zat(20_002));
    }

    #[test]
    fn dust_rejected() {
        let mut p = DealParams::genesis(Zat(1_000_000), Zat(1_000_000), 0).unwrap();
        // xi = 9: γ = ⌈0,005·100 000⌉ = 500 < 5 000.
        p.dust_threshold = Zat(5_000);
        assert_eq!(
            payout(
                &p,
                Outcome::Ruling {
                    xi: 9,
                    di: 0,
                    level: 0
                }
            ),
            Err(Error::Dust {
                idx: 45,
                amount: 500,
                threshold: 5_000
            })
        );
        assert!(matches!(grid(&p), Err(Error::Dust { .. })));
    }

    #[test]
    fn out_of_grid() {
        let p = p1zec(0);
        assert_eq!(
            payout(
                &p,
                Outcome::Ruling {
                    xi: 0,
                    di: 0,
                    level: 1
                }
            ),
            Err(Error::OutcomeOutOfGrid)
        );
        assert_eq!(
            payout(
                &p,
                Outcome::Ruling {
                    xi: 11,
                    di: 0,
                    level: 0
                }
            ),
            Err(Error::OutcomeOutOfGrid)
        );
    }

    #[test]
    fn grid_sizes() {
        for (ml, n) in [(0u8, 57usize), (1, 112), (2, 167)] {
            let g = grid(&p1zec(ml)).unwrap();
            assert_eq!(g.len(), n);
            assert_eq!(g[n - 2].1, payout(&p1zec(ml), Outcome::Release).unwrap());
        }
    }
}
