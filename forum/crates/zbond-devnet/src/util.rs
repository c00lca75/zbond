//! Small helpers: hex, error-code names.

pub fn hex32(b: &[u8; 32]) -> String {
    hex::encode(b)
}

/// txid in the byte order explorers and wallets display (reversed protocol order).
pub fn txid_display(txid: &[u8; 32]) -> String {
    let mut r = *txid;
    r.reverse();
    hex::encode(r)
}

pub fn opt_hex32(b: &Option<[u8; 32]>) -> serde_json::Value {
    match b {
        Some(x) => serde_json::Value::String(hex::encode(x)),
        None => serde_json::Value::Null,
    }
}

pub fn parse_hex32(s: &str) -> Result<[u8; 32], String> {
    let v = hex::decode(s).map_err(|e| format!("hex: {e}"))?;
    v.try_into().map_err(|_| "expected 32 bytes".to_string())
}

pub fn parse_hex34(s: &str) -> Result<[u8; 34], String> {
    let v = hex::decode(s).map_err(|e| format!("hex: {e}"))?;
    v.try_into().map_err(|_| "expected 34 bytes".to_string())
}

/// Node-level rejection: hybrid signature invalid (not an STF code; checked before `apply_msg`).
pub const E_SIG: u16 = 0xFFFF;

/// Human-readable name of a rejection code (spec §11).
pub fn code_name(c: u16) -> &'static str {
    use zbond_gov_core::codes::*;
    match c {
        E_DECODE => "E_DECODE",
        E_UNKNOWN_TYPE => "E_UNKNOWN_TYPE",
        E_RANGE => "E_RANGE",
        E_DUP_ZC => "E_DUP_ZC",
        E_FEE_KIND => "E_FEE_KIND",
        E_FEE_FUNDS => "E_FEE_FUNDS",
        E_BANNED => "E_BANNED",
        E_NOT_REGISTERED => "E_NOT_REGISTERED",
        E_WINDOW => "E_WINDOW",
        E_OVERFLOW => "E_OVERFLOW",
        E_ID_MISMATCH => "E_ID_MISMATCH",
        E_NAME_CHARSET => "E_NAME_CHARSET",
        E_NAME_TAKEN => "E_NAME_TAKEN",
        E_COMMIT_UNKNOWN => "E_COMMIT_UNKNOWN",
        E_REVEAL_EARLY => "E_REVEAL_EARLY",
        E_REVEAL_LATE => "E_REVEAL_LATE",
        E_ZC_TX_UNKNOWN => "E_ZC_TX_UNKNOWN",
        E_ZC_MEMO => "E_ZC_MEMO",
        E_PROP_KIND => "E_PROP_KIND",
        E_PROP_BOND => "E_PROP_BOND",
        E_PROP_METHOD => "E_PROP_METHOD",
        E_BUDGET => "E_BUDGET",
        E_PROPOSAL_UNKNOWN => "E_PROPOSAL_UNKNOWN",
        E_VOTE_METHOD => "E_VOTE_METHOD",
        E_NO_NICK => "E_NO_NICK",
        E_NOT_ELIGIBLE => "E_NOT_ELIGIBLE",
        E_CHOICE => "E_CHOICE",
        E_NO_COMMIT => "E_NO_COMMIT",
        E_COMMIT_MISMATCH => "E_COMMIT_MISMATCH",
        E_CONFIRM_SEAT => "E_CONFIRM_SEAT",
        E_CONFIRM_DUP => "E_CONFIRM_DUP",
        E_CONFIRM_STATE => "E_CONFIRM_STATE",
        E_REPLAY => "E_REPLAY",
        E_BALLOT_FORM => "E_BALLOT_FORM",
        E_BALLOT_PROOF => "E_BALLOT_PROOF",
        E_TALLY_MEMBER => "E_TALLY_MEMBER",
        E_TALLY_DUP => "E_TALLY_DUP",
        E_TALLY_PROOF => "E_TALLY_PROOF",
        E_SPEND_STATE => "E_SPEND_STATE",
        E_ZC_VIEW => "E_ZC_VIEW",
        E_BLOCK_LINK => "E_BLOCK_LINK",
        E_ROOT => "E_ROOT",
        E_ID_EXISTS => "E_ID_EXISTS",
        E_NAME_LIMIT => "E_NAME_LIMIT",
        E_REVOTE_LIMIT => "E_REVOTE_LIMIT",
        E_SIG => "E_SIG (hybrid signature invalid)",
        _ => zbond_gov_core::escrow::code_name(c).unwrap_or("E_?"),
    }
}
