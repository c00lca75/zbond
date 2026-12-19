//! # zbond-escrow-grid
//!
//! Чистая детерминированная математика эскроу EP-1: сетка исходов, суммы выплат CET, залоги, комиссия ZIP-317,
//! округление решения коллегии к сетке и `log2_q16`. Без криптографии и ввода-вывода, только целые числа.
//!
//! Источники: `docs/functional/b-deals-escrow.md` §0, §2.2, §2.3, §2.6, §2.8; `docs/architecture/05-deposits-and-freeze.md` §3;
//! `docs/architecture/30-escrow-keyless-oracle-dlc.md` §2; `docs/spec/genesis-params.md` §7;
//! `docs/spec/data-structures.md` §14.9 (`outcome_idx`), §14.14 (`log2_q16`).
//!
//! Переполнение и выход за границы — всегда `Err`, не паника. Места, где документы неоднозначны, помечены
//! `EP-1 ОТКРЫТО` и перечислены в `NOTES.md`.

#![forbid(unsafe_code)]

mod error;
mod fee;
mod log2;
mod median;
mod outcome;
mod params;
mod payout;
mod zat;

pub use error::Error;
pub use fee::{CET_ACTIONS, ZIP317_GRACE_ACTIONS, ZIP317_MARGINAL_FEE, zip317_fee};
pub use log2::{V_REF, deal_weight_milli, log2_q16};
pub use median::{DI_MAX, XI_MAX, median_idx, round_half_even, round_to_grid};
pub use outcome::{LEVEL_MAX, Outcome, OutcomeIdx, RULINGS_PER_LEVEL, grid_len, grid_outcomes};
pub use params::{BP_DENOM, DealParams, Locks, Side, ceil_bp, seller_bond_q32};
pub use payout::{Payout, grid, payout};
pub use zat::{MAX_MONEY, Zat};

/// Результат операций крейта.
pub type Result<T> = core::result::Result<T, Error>;
