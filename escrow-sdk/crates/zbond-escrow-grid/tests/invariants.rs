//! Инварианты сетки EP-1 на случайных V и параметрах (proptest).

use core::result::Result;
use proptest::prelude::*;
use zbond_escrow_grid::*;

/// Часть V, которая идёт продавцу в исходе.
fn seller_share_of_v(p: &DealParams, o: Outcome) -> u64 {
    match o {
        Outcome::Release => p.v.0,
        Outcome::Default => match p.default_to {
            Side::Seller => p.v.0,
            Side::Buyer => 0,
        },
        Outcome::Ruling { xi, .. } | Outcome::Settle { xi, .. } => {
            p.v.0 - p.v.mul_div_ceil(u64::from(xi), 10).unwrap().0
        }
    }
}

/// Проверка всех инвариантов для успешно построенной сетки.
fn assert_grid_invariants(p: &DealParams, g: &[(OutcomeIdx, Payout)]) -> Result<(), TestCaseError> {
    let total = p.locks().unwrap().total;
    prop_assert_eq!(g.len() as u32, grid_len(p.max_level).unwrap());
    for (i, (idx, r)) in g.iter().enumerate() {
        prop_assert_eq!(idx.0, i as u32);
        let o = Outcome::from_idx(*idx, p.max_level).unwrap();
        // 1. Σ выходов + комиссия = вход эскроу.
        prop_assert_eq!(r.total().unwrap(), total);
        // 2. Комиссия покрывает ZIP-317 для 4 Actions; выходов ≤ 4.
        prop_assert!(r.fee >= zip317_fee(CET_ACTIONS).unwrap());
        prop_assert!(r.outputs().count() <= 4);
        // 3. γ — только если продавцу идёт часть V, и тогда ровно ⌈γ·share⌉.
        let share = seller_share_of_v(p, o);
        prop_assert_eq!(r.treasury, ceil_bp(Zat(share), p.gamma_bp).unwrap());
        if share == 0 {
            prop_assert_eq!(r.treasury, Zat(0));
        }
        if share > 0 && p.gamma_bp > 0 {
            prop_assert!(r.treasury.0 > 0);
        }
        prop_assert!(r.treasury.0 <= share);
        // 4. Пул суда: Court(L) для решений, 0 для release/default.
        match o.node() {
            Some((_, _, level)) => prop_assert_eq!(r.court_pool, p.court(level).unwrap()),
            None => prop_assert_eq!(r.court_pool, Zat(0)),
        }
        // 5. Порог пыли.
        for a in r.outputs() {
            prop_assert!(a >= p.dust_threshold);
        }
        // 6. payout() согласован с grid(); Settle = Ruling того же узла.
        prop_assert_eq!(payout(p, o).unwrap(), *r);
        if let Some((xi, di, level)) = o.node() {
            prop_assert_eq!(payout(p, Outcome::Settle { xi, di, level }).unwrap(), *r);
        }
    }
    Ok(())
}

fn side() -> impl Strategy<Value = Side> {
    prop_oneof![Just(Side::Buyer), Just(Side::Seller)]
}

prop_compose! {
    /// Реалистичные параметры: границы genesis §7.
    fn realistic()(
        v in 1u64..=10_000_000_000_000,
        c_pct in 5u64..=300,
        phi0_bp in 50u64..=1_000,
        f_min in 10_000u64..=10_000_000,
        max_level in 0u8..=2,
        gamma_bp in 0u64..=1_000,
        fee_extra in 0u64..=10_000,
        default_to in side(),
        category in 0u8..=3,
    ) -> DealParams {
        DealParams {
            v: Zat(v),
            c: Zat(v).mul_div_ceil(c_pct, 100).unwrap(),
            category, phi0_bp, f_min: Zat(f_min), max_level, gamma_bp,
            payout_fee: Zat(20_000 + fee_extra),
            default_to, dust_threshold: Zat(0),
        }
    }
}

prop_compose! {
    /// Любые значения, включая крайние: проверка «Err, а не паника».
    fn wild()(
        v in any::<u64>(), c in any::<u64>(), phi0_bp in any::<u64>(), f_min in any::<u64>(),
        max_level in any::<u8>(), gamma_bp in any::<u64>(), payout_fee in any::<u64>(),
        default_to in side(), category in any::<u8>(), dust in any::<u64>(),
    ) -> DealParams {
        DealParams {
            v: Zat(v), c: Zat(c), category, phi0_bp, f_min: Zat(f_min), max_level, gamma_bp,
            payout_fee: Zat(payout_fee), default_to, dust_threshold: Zat(dust),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn realistic_grid_holds(p in realistic()) {
        let g = grid(&p).unwrap();
        assert_grid_invariants(&p, &g)?;
    }

    /// Порог пыли 5 000 зат (= marginal_fee ZIP-317) соблюдается при V ≥ 0,1 ZEC, C ≥ 5 % V, f_min ≥ 5 000
    /// и γ = 0 или ≥ 50 б.п. Ниже — `Err(Dust)` (см. `dust_errors_are_real`).
    #[test]
    fn no_dust_above_0_1_zec(
        p in realistic(),
        v in 10_000_000u64..=10_000_000_000_000,
        gamma in prop_oneof![Just(0u64), 50u64..=1_000],
    ) {
        let mut p = p;
        let c_ratio = p.c.0 as u128 * 100 / p.v.0 as u128; // ≥ 5
        p.v = Zat(v);
        p.c = Zat(v).mul_div_ceil(c_ratio.max(5) as u64, 100).unwrap();
        p.gamma_bp = gamma;
        p.dust_threshold = Zat(ZIP317_MARGINAL_FEE);
        let g = grid(&p).unwrap();
        assert_grid_invariants(&p, &g)?;
    }

    /// Если сетка отвергнута из-за пыли — указанный выход действительно ненулевой и меньше порога.
    #[test]
    fn dust_errors_are_real(p in realistic(), dust in 0u64..=1_000_000) {
        let mut p = p;
        p.dust_threshold = Zat(dust);
        match grid(&p) {
            Ok(g) => assert_grid_invariants(&p, &g)?,
            Err(Error::Dust { idx, amount, threshold }) => {
                prop_assert!(amount > 0 && amount < threshold);
                let o = Outcome::from_idx(OutcomeIdx(idx), p.max_level).unwrap();
                let mut q = p;
                q.dust_threshold = Zat(0);
                let r = payout(&q, o).unwrap();
                prop_assert!(r.outputs().any(|a| a.0 == amount));
            }
            Err(e) => prop_assert!(false, "неожиданная ошибка {e:?}"),
        }
    }

    /// Произвольные параметры: только Ok с инвариантами или Err, без паник.
    #[test]
    fn wild_never_panics(p in wild()) {
        if let Ok(g) = grid(&p) {
            assert_grid_invariants(&p, &g)?;
        }
        for i in 0..170u32 {
            if let Ok(o) = Outcome::from_idx(OutcomeIdx(i), p.max_level.min(2)) {
                let _ = payout(&p, o);
            }
        }
    }

    /// Медиана: лежит между min и max голосов; при нечётном n — один из голосов; сдвиг ⅓ голосов в край не уводит
    /// за границы честного большинства.
    #[test]
    fn median_bounds(votes in prop::collection::vec(0u8..=10, 1..=21)) {
        let m = median_idx(&votes, XI_MAX).unwrap();
        let lo = *votes.iter().min().unwrap();
        let hi = *votes.iter().max().unwrap();
        prop_assert!(lo <= m && m <= hi);
        if votes.len() % 2 == 1 {
            prop_assert!(votes.contains(&m));
        }
        let mut s = votes.clone();
        s.sort_unstable();
        prop_assert_eq!(median_idx(&s, XI_MAX).unwrap(), m);
    }

    #[test]
    fn log2_monotone_and_close(a in 65_536u64..=u64::MAX, b in 65_536u64..=u64::MAX) {
        let (x, y) = if a <= b { (a, b) } else { (b, a) };
        prop_assert!(log2_q16(x).unwrap() <= log2_q16(y).unwrap());
        // Целая часть равна позиции старшего бита (x в Q16).
        let l = log2_q16(x).unwrap();
        prop_assert_eq!(l >> 16, 63 - u64::from(x.leading_zeros()) - 16);
    }

    #[test]
    fn idx_roundtrip(ml in 0u8..=2, xi in 0u8..=10, di in 0u8..=4, lv in 0u8..=2) {
        let o = Outcome::Ruling { xi, di, level: lv };
        match o.idx(ml) {
            Ok(i) => {
                prop_assert!(lv <= ml);
                prop_assert_eq!(i.0, 55 * u32::from(lv) + 5 * u32::from(xi) + u32::from(di));
                prop_assert_eq!(Outcome::from_idx(i, ml).unwrap(), o);
            }
            Err(e) => { prop_assert!(lv > ml); prop_assert_eq!(e, Error::OutcomeOutOfGrid); }
        }
    }
}

/// Полный перебор малых V (1..=300 зат) и всех max_level / default_to: инварианты без порога пыли.
#[test]
fn exhaustive_small_v() {
    for v in 1..=300u64 {
        for ml in 0..=2u8 {
            for d in [Side::Buyer, Side::Seller] {
                let mut p = DealParams::genesis(Zat(v), Zat(v.div_ceil(2)), ml).unwrap();
                p.default_to = d;
                let g = grid(&p).unwrap();
                let total = p.locks().unwrap().total;
                assert!(g.iter().all(|(_, r)| r.total().unwrap() == total));
            }
        }
    }
}
