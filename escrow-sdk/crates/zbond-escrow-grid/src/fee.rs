//! Комиссия сети ZIP-317 (conventional fee).

use crate::{Error, Result, Zat};

/// `marginal_fee` ZIP-317 (Rev. 1, Active): 5 000 зат за логическое действие.
///
/// EP-1 ОТКРЫТО: ZIP-2009 (Proposed) снижает `marginal_fee` до 1 000 зат; применяется ли — не решено
/// (`docs/research/storage-and-treasury-payments.md`). Берём действующее значение — оно больше (консервативно:
/// CET не окажется ниже порога ретрансляции).
pub const ZIP317_MARGINAL_FEE: u64 = 5_000;

/// `grace_actions` ZIP-317.
pub const ZIP317_GRACE_ACTIONS: u32 = 2;

/// Число Actions каждой CET: все выплаты дополнены до 4 (`05` §3.2, `30` §2, `p1` §6 п. 4).
pub const CET_ACTIONS: u32 = 4;

/// `zip317_fee(n) = marginal_fee · max(grace_actions, n)`.
pub fn zip317_fee(logical_actions: u32) -> Result<Zat> {
    let n = u64::from(logical_actions.max(ZIP317_GRACE_ACTIONS));
    ZIP317_MARGINAL_FEE
        .checked_mul(n)
        .map(Zat)
        .ok_or(Error::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        assert_eq!(zip317_fee(0), Ok(Zat(10_000)));
        assert_eq!(zip317_fee(1), Ok(Zat(10_000)));
        assert_eq!(zip317_fee(2), Ok(Zat(10_000)));
        assert_eq!(zip317_fee(4), Ok(Zat(20_000)));
        assert_eq!(zip317_fee(u32::MAX), Ok(Zat(5_000 * u64::from(u32::MAX))));
    }
}
