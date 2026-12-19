//! Memo hashes for Zcash outputs (§4.3, §7.2, §10).

use crate::hash::h_parts;

/// `H("ZKF_FeePay_v1", chain_id ‖ author ‖ LE16(msg_type) ‖ context ‖ nonce)`.
pub fn fee_pay(
    chain_id: &[u8; 32],
    payer_id: &[u8; 32],
    msg_type: u16,
    context: &[u8; 32],
    nonce: &[u8; 32],
) -> [u8; 32] {
    h_parts(
        "ZKF_FeePay_v1",
        &[chain_id, payer_id, &msg_type.to_le_bytes(), context, nonce],
    )
}

/// `H("ZKF_RcptAddr_v1", addr)`.
pub fn rcpt_addr(addr: &[u8]) -> [u8; 32] {
    h_parts("ZKF_RcptAddr_v1", &[addr])
}

/// `H("ZKF_Payout_v1", chain_id ‖ proposal ‖ LE64(amount) ‖ recipient_hash)`,
/// with `recipient_hash = H("ZKF_RcptAddr_v1", to)`.
pub fn payout(
    chain_id: &[u8; 32],
    proposal: &[u8; 32],
    amount: u64,
    recipient_hash: &[u8; 32],
) -> [u8; 32] {
    h_parts(
        "ZKF_Payout_v1",
        &[chain_id, proposal, &amount.to_le_bytes(), recipient_hash],
    )
}

/// Payout memo from the raw recipient address `to`.
pub fn payout_to(chain_id: &[u8; 32], proposal: &[u8; 32], amount: u64, to: &[u8]) -> [u8; 32] {
    payout(chain_id, proposal, amount, &rcpt_addr(to))
}

/// `H("ZKF_Change_v1", chain_id ‖ proposal)`.
pub fn change(chain_id: &[u8; 32], proposal: &[u8; 32]) -> [u8; 32] {
    h_parts("ZKF_Change_v1", &[chain_id, proposal])
}

/// `H("ZKF_Anchor_v1", chain_id ‖ LE64(height) ‖ block_hash ‖ state_root)`.
pub fn anchor(
    chain_id: &[u8; 32],
    height: u64,
    block_hash: &[u8; 32],
    state_root: &[u8; 32],
) -> [u8; 32] {
    h_parts(
        "ZKF_Anchor_v1",
        &[chain_id, &height.to_le_bytes(), block_hash, state_root],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::h;

    #[test]
    fn layouts() {
        let c = [1u8; 32];
        let mut v = c.to_vec();
        v.extend_from_slice(&[2; 32]);
        v.extend_from_slice(&[0x36, 0x00]);
        v.extend_from_slice(&[3; 32]);
        v.extend_from_slice(&[4; 32]);
        assert_eq!(
            fee_pay(&c, &[2; 32], 0x0036, &[3; 32], &[4; 32]),
            h("ZKF_FeePay_v1", &v)
        );
        assert_eq!(
            payout_to(&c, &[2; 32], 5, b"addr"),
            payout(&c, &[2; 32], 5, &rcpt_addr(b"addr"))
        );
        assert_ne!(change(&c, &[2; 32]), change(&c, &[3; 32]));
        let _ = anchor(&c, 30, &[5; 32], &[6; 32]);
    }
}
