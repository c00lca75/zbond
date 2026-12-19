//! Memo of a treasury deposit: classification, and the helper that tells a user what to put in a payment.
//!
//! Convention (escrow layer `memo.rs`, invariant 9): the memo is `h ‖ 0^480`, `h` a 32-byte forum hash, nothing
//! else. For a deposit that pays a fee or a bond, `h = H("ZKF_FeePay_v1", chain_id ‖ payer_id ‖ LE16(msg_type) ‖
//! context ‖ nonce)` (`zbond_gov_core::memo::fee_pay`); the message then carries `fee_ref = [txid, action_idx, nonce]`.

use zbond_gov_core::stf;
use zbond_zcash_tx::memo::{memo_from_hash, MemoHash, MEMO_LEN};

/// What a received memo is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoClass {
    /// `h ‖ 0^480`, `h ≠ 0`: a forum hash (matched by the state transition, or "unclaimed").
    Forum([u8; 32]),
    /// No memo: all zeros, or the ZIP-302 "no memo" `0xF6 ‖ 0^511`.
    Empty,
    /// Anything else (text, other formats) — not a forum payment binding.
    Other,
}

impl MemoClass {
    pub fn label(&self) -> String {
        match self {
            MemoClass::Forum(h) => format!("forum-hash {}", hex::encode(h)),
            MemoClass::Empty => "empty".into(),
            MemoClass::Other => "other (not a forum hash)".into(),
        }
    }
}

pub fn classify(memo: &[u8; MEMO_LEN]) -> MemoClass {
    if memo.iter().all(|b| *b == 0) || (memo[0] == 0xF6 && memo[1..].iter().all(|b| *b == 0)) {
        return MemoClass::Empty;
    }
    if memo[32..].iter().all(|b| *b == 0) {
        let mut h = [0u8; 32];
        h.copy_from_slice(&memo[..32]);
        return MemoClass::Forum(h);
    }
    MemoClass::Other
}

/// Which forum message the deposit pays for (`msg_type`, `context` of `FeePay`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Bond `B_p` of a `Proposal` (context = 0).
    ProposalBond,
    /// Fee `f_v` of a `VoteEnc` on `proposal` (method 3).
    VoteEnc([u8; 32]),
    /// Fee `f_v` of a `VoteCommit` on `proposal` (method 1).
    VoteCommit([u8; 32]),
}

impl Purpose {
    pub fn msg_type(&self) -> u16 {
        match self {
            Purpose::ProposalBond => stf::T_PROPOSAL as u16,
            Purpose::VoteEnc(_) => stf::T_VOTE_ENC as u16,
            Purpose::VoteCommit(_) => stf::T_VOTE_COMMIT as u16,
        }
    }
    pub fn context(&self) -> [u8; 32] {
        match self {
            Purpose::ProposalBond => [0; 32],
            Purpose::VoteEnc(p) | Purpose::VoteCommit(p) => *p,
        }
    }
}

/// The deposit memo: hash and the full 512 bytes.
pub fn fee_pay_memo(
    chain_id: &[u8; 32],
    payer: &[u8; 32],
    purpose: Purpose,
    nonce: &[u8; 32],
) -> ([u8; 32], [u8; MEMO_LEN]) {
    let h = zbond_gov_core::memo::fee_pay(
        chain_id,
        payer,
        purpose.msg_type(),
        &purpose.context(),
        nonce,
    );
    (h, memo_from_hash(&MemoHash(h)))
}

/// base64url without padding (RFC 4648 §5), as ZIP-321 `memo=` wants.
pub fn base64url(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        let k = c.len() + 1;
        for i in 0..k {
            out.push(A[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// `amount` zat as a ZEC decimal without trailing zeros (integer arithmetic only).
pub fn zec_decimal(zat: u64) -> String {
    let (w, f) = (zat / 100_000_000, zat % 100_000_000);
    if f == 0 {
        return w.to_string();
    }
    let s = format!("{f:08}");
    format!("{w}.{}", s.trim_end_matches('0'))
}

/// ZIP-321 payment URI. The memo parameter carries only the 32-byte hash: wallets pad it with zeros to 512 bytes,
/// which is exactly `h ‖ 0^480`.
pub fn zip321_uri(address: &str, amount_zat: u64, hash: &[u8; 32]) -> String {
    format!(
        "zcash:{address}?amount={}&memo={}",
        zec_decimal(amount_zat),
        base64url(hash)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification() {
        assert_eq!(classify(&[0; 512]), MemoClass::Empty);
        let mut no_memo = [0u8; 512];
        no_memo[0] = 0xF6;
        assert_eq!(
            classify(&no_memo),
            MemoClass::Empty,
            "ZIP-302 'no memo' is not a forum hash"
        );
        let h = [0xAB; 32];
        assert_eq!(classify(&memo_from_hash(&MemoHash(h))), MemoClass::Forum(h));
        let mut text = [0u8; 512];
        text[..40].copy_from_slice(&[b'x'; 40]);
        assert_eq!(classify(&text), MemoClass::Other);
        let mut tail = memo_from_hash(&MemoHash(h));
        tail[511] = 1;
        assert_eq!(classify(&tail), MemoClass::Other);
    }

    #[test]
    fn fee_pay_matches_forum_rule() {
        let (cid, payer, pid, nonce) = ([1; 32], [2; 32], [3; 32], [4; 32]);
        let (h, memo) = fee_pay_memo(&cid, &payer, Purpose::VoteEnc(pid), &nonce);
        assert_eq!(
            h,
            zbond_gov_core::memo::fee_pay(&cid, &payer, 0x0036, &pid, &nonce)
        );
        assert_eq!(&memo[..32], &h);
        assert!(memo[32..].iter().all(|b| *b == 0));
        assert_eq!(classify(&memo), MemoClass::Forum(h));
        // the forum's escrow adapter reads the same hash back
        assert_eq!(zbond_gov_zcash::escrow::hash_of(&memo), Some(h));
        let (hb, _) = fee_pay_memo(&cid, &payer, Purpose::ProposalBond, &nonce);
        assert_eq!(
            hb,
            zbond_gov_core::memo::fee_pay(&cid, &payer, 0x0030, &[0; 32], &nonce)
        );
    }

    #[test]
    fn uri_encoding() {
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(&[0xFB, 0xFF]), "-_8");
        assert_eq!(zec_decimal(100_000_000), "1");
        assert_eq!(zec_decimal(10_000), "0.0001");
        assert_eq!(zec_decimal(150_000_001), "1.50000001");
        assert_eq!(
            zip321_uri("utest1x", 50_000, &[0; 32]),
            format!("zcash:utest1x?amount=0.0005&memo={}", "A".repeat(43))
        );
    }
}
