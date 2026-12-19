//! `grid.json`: параметры сделки, залоги и выплаты всех исходов сетки; граничные случаи пыли (`NOTES.md` §7).

use serde_json::{Value, json};
use zbond_escrow_grid::{DealParams, Error, Side, Zat, grid};

use crate::gen_oracle::outcome_label;
use crate::header;

/// 1 ZEC в зат.
pub const ZEC: u64 = 100_000_000;

/// Наборы параметров: `(имя, параметры)`.
pub fn param_sets() -> Vec<(&'static str, DealParams)> {
    let g = |v: u64, c: u64, ml: u8| DealParams::genesis(Zat(v), Zat(c), ml).expect("params");
    let mut s4 = g(10 * ZEC, 15 * ZEC, 0);
    s4.default_to = Side::Buyer;
    s4.validate().expect("s4");
    vec![
        (
            "V = 0.01 ZEC, C = V, max_level = 0",
            g(ZEC / 100, ZEC / 100, 0),
        ),
        (
            "V = 0.1 ZEC, C = 10% V, max_level = 1",
            g(ZEC / 10, ZEC / 100, 1),
        ),
        ("V = 1 ZEC, C = V, max_level = 2", g(ZEC, ZEC, 2)),
        (
            "V = 10 ZEC, C = 150% V, max_level = 0, default_to = buyer",
            s4,
        ),
        (
            "V = 1000 ZEC, C = V, max_level = 2",
            g(1000 * ZEC, 1000 * ZEC, 2),
        ),
        (
            "V = 1 ZEC + 7 zat, C = ceil(1.5 V), max_level = 1 (rounding)",
            g(ZEC + 7, 150_000_011, 1),
        ),
    ]
}

/// Граничные случаи пыли: `(имя, параметры)`.
pub fn dust_sets() -> Vec<(&'static str, DealParams)> {
    let d = |v: u64, c: u64, ml: u8, thr: u64, gamma: u64| {
        let mut p = DealParams::genesis(Zat(v), Zat(c), ml).expect("params");
        p.dust_threshold = Zat(thr);
        p.gamma_bp = gamma;
        p.validate().expect("dust params");
        p
    };
    vec![
        (
            "NOTES §7: V = 0.01 ZEC, threshold 5000 → γ(xi=9) = 500 is dust",
            d(1_000_000, 1_000_000, 0, 5_000, 50),
        ),
        (
            "NOTES §7: V = 1000 zat, threshold 5000 → γ = 5 zat is dust",
            d(1_000, 1_000, 0, 5_000, 50),
        ),
        (
            "V = 1000 zat, threshold 0 (genesis: check off) → γ = 1..5 zat outputs allowed",
            d(1_000, 1_000, 0, 0, 50),
        ),
        (
            "NOTES §7 boundary: V = 0.1 ZEC, C = 5% V, threshold 5000 → no dust",
            d(10_000_000, 500_000, 0, 5_000, 50),
        ),
        (
            "V = 9 998 010, C = ceil(5% V): γ(xi=9) = ceil(999 801·50/10⁴) = 5000 → no dust",
            d(9_998_010, 499_901, 0, 5_000, 50),
        ),
        (
            "V = 9 998 009, C = ceil(5% V): γ(xi=9) = 4999 → dust",
            d(9_998_009, 499_901, 0, 5_000, 50),
        ),
        (
            "V = 0.01 ZEC, γ = 0, threshold 5000 → treasury output is never created",
            d(1_000_000, 1_000_000, 0, 5_000, 0),
        ),
        (
            "V = 0.1 ZEC, C = V, max_level = 2, threshold 5000",
            d(10_000_000, 10_000_000, 2, 5_000, 50),
        ),
    ]
}

fn params_json(p: &DealParams) -> Value {
    json!({
        "v": p.v.0,
        "c": p.c.0,
        "category": p.category,
        "phi0_bp": p.phi0_bp,
        "f_min": p.f_min.0,
        "max_level": p.max_level,
        "gamma_bp": p.gamma_bp,
        "payout_fee": p.payout_fee.0,
        "default_to": match p.default_to { Side::Seller => "seller", Side::Buyer => "buyer" },
        "dust_threshold": p.dust_threshold.0,
    })
}

fn derived_json(p: &DealParams) -> Value {
    let l = p.locks().expect("locks");
    json!({
        "fee_half": p.fee_half().expect("fh").0,
        "fee": p.fee().expect("fee").0,
        "f0_prime": p.f0_prime().expect("f0p").0,
        "f0": p.f0().expect("f0").0,
        "f_k": (1..=p.max_level).map(|k| p.f_k(k).expect("fk").0).collect::<Vec<_>>(),
        "r_app": p.r_app().expect("r_app").0,
        "own": p.own().expect("own").0,
        "court": (0..=p.max_level).map(|l| p.court(l).expect("court").0).collect::<Vec<_>>(),
        "locks": {"buyer": l.buyer.0, "seller": l.seller.0, "total": l.total.0},
    })
}

/// Сгенерировать `grid.json`.
pub fn generate() -> Value {
    let mut h = header(
        "grid.json",
        "grid",
        "Deal parameters, locks and CET payouts for every outcome (zbond-escrow-grid; formulas FB §2.2–2.3, \
         outcome_idx DS §14.9; ambiguities resolved as in crates/zbond-escrow-grid/NOTES.md). Integers only. \
         The grid uses no randomness; the seed is recorded for uniformity.",
    );
    let sets: Vec<Value> = param_sets()
        .into_iter()
        .map(|(name, p)| {
            let rows: Vec<Value> = grid(&p)
                .expect("grid")
                .into_iter()
                .map(|(idx, r)| {
                    let o = zbond_escrow_grid::Outcome::from_idx(idx, p.max_level).expect("o");
                    let (gt, gf) = r.gamma_split().expect("split");
                    json!({
                        "idx": idx.0,
                        "outcome": outcome_label(o),
                        "buyer": r.buyer.0,
                        "seller": r.seller.0,
                        "treasury": r.treasury.0,
                        "court_pool": r.court_pool.0,
                        "fee": r.fee.0,
                        "gamma_split": [gt.0, gf.0],
                    })
                })
                .collect();
            json!({
                "name": name,
                "params": params_json(&p),
                "derived": derived_json(&p),
                "n_outcomes": rows.len(),
                "payouts": rows,
            })
        })
        .collect();
    h.insert("sets".into(), json!(sets));
    let dust: Vec<Value> = dust_sets()
        .into_iter()
        .map(|(name, p)| {
            let result = match grid(&p) {
                Ok(rows) => {
                    let min = rows
                        .iter()
                        .flat_map(|(_, r)| r.outputs().collect::<Vec<_>>())
                        .min()
                        .expect("outputs");
                    json!({"ok": true, "n_outcomes": rows.len(), "min_nonzero_output": min.0})
                }
                Err(Error::Dust { idx, amount, threshold }) => json!({
                    "ok": false, "error": "Dust", "idx": idx, "amount": amount, "threshold": threshold,
                }),
                Err(e) => panic!("unexpected {e:?}"),
            };
            json!({"name": name, "params": params_json(&p), "result": result})
        })
        .collect();
    h.insert(
        "dust".into(),
        json!({
            "rule": "NOTES.md §7: dust_threshold > 0 → any non-zero output < threshold is Err(Dust); grid() reports the first one \
                     in outcome_idx order, outputs ordered buyer, seller, treasury, court_pool. Zero outputs are not created.",
            "cases": dust,
        }),
    );
    Value::Object(h)
}
