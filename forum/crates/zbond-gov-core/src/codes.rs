//! Error codes (spec §11).

pub const E_DECODE: u16 = 0x0001;
pub const E_UNKNOWN_TYPE: u16 = 0x0003;
pub const E_RANGE: u16 = 0x0009;
pub const E_DUP_ZC: u16 = 0x0037;
pub const E_FEE_KIND: u16 = 0x0050;
pub const E_FEE_FUNDS: u16 = 0x0051;
pub const E_BANNED: u16 = 0x0070;
pub const E_NOT_REGISTERED: u16 = 0x0071;
pub const E_WINDOW: u16 = 0x0074;
pub const E_OVERFLOW: u16 = 0x0080;

pub const E_ID_MISMATCH: u16 = 0x0111;
pub const E_NAME_CHARSET: u16 = 0x0120;
pub const E_NAME_TAKEN: u16 = 0x0122;
pub const E_COMMIT_UNKNOWN: u16 = 0x0124;
pub const E_REVEAL_EARLY: u16 = 0x0126;
pub const E_REVEAL_LATE: u16 = 0x0127;
pub const E_ZC_TX_UNKNOWN: u16 = 0x0130;
pub const E_ZC_MEMO: u16 = 0x0131;

pub const E_PROP_KIND: u16 = 0x0540;
pub const E_PROP_BOND: u16 = 0x0541;
pub const E_PROP_METHOD: u16 = 0x0542;
pub const E_BUDGET: u16 = 0x0548;
pub const E_PROPOSAL_UNKNOWN: u16 = 0x0550;
pub const E_VOTE_METHOD: u16 = 0x0551;
pub const E_NO_NICK: u16 = 0x0552;
pub const E_NOT_ELIGIBLE: u16 = 0x0553;
pub const E_CHOICE: u16 = 0x0554;
pub const E_NO_COMMIT: u16 = 0x0556;
pub const E_COMMIT_MISMATCH: u16 = 0x0557;
pub const E_CONFIRM_SEAT: u16 = 0x0562;
pub const E_CONFIRM_DUP: u16 = 0x0563;
pub const E_CONFIRM_STATE: u16 = 0x0564;

pub const E_REPLAY: u16 = 0x05E1;
pub const E_BALLOT_FORM: u16 = 0x05E2;
pub const E_BALLOT_PROOF: u16 = 0x05E3;
pub const E_TALLY_MEMBER: u16 = 0x05E4;
pub const E_TALLY_DUP: u16 = 0x05E5;
pub const E_TALLY_PROOF: u16 = 0x05E6;
pub const E_SPEND_STATE: u16 = 0x05E7;
pub const E_ZC_VIEW: u16 = 0x05E8;
pub const E_BLOCK_LINK: u16 = 0x05E9;
pub const E_ROOT: u16 = 0x05EA;
pub const E_ID_EXISTS: u16 = 0x05EB;
pub const E_NAME_LIMIT: u16 = 0x05EC;
pub const E_REVOTE_LIMIT: u16 = 0x05ED;

// Sealed-arbiter escrow (D-84, spec §15). Range 0x05F0… of the slice.
pub const E_ESC_CONFIG: u16 = 0x05F0;
pub const E_ESC_UNKNOWN: u16 = 0x05F1;
pub const E_ESC_DEALER: u16 = 0x05F2;
pub const E_ESC_FORM: u16 = 0x05F3;
pub const E_ESC_SEAT: u16 = 0x05F4;
pub const E_ESC_DUP: u16 = 0x05F5;
pub const E_ESC_STATE: u16 = 0x05F6;
pub const E_ESC_NOT_PARTY: u16 = 0x05F7;
pub const E_ESC_NO_ARBITER: u16 = 0x05F8;
pub const E_ESC_DONE: u16 = 0x05F9;
pub const E_ESC_NOT_ACKED: u16 = 0x05FA;
// Arbiter fee and stake (D-86, D-87, spec §15.7–15.11).
pub const E_ESC_TERMS: u16 = 0x05FB;
pub const E_ARB_FEE: u16 = 0x05FC;
pub const E_ARB_NOT_ARBITER: u16 = 0x05FD;
pub const E_STAKE_UNKNOWN: u16 = 0x05FE;
pub const E_STAKE_DUP: u16 = 0x05FF;
pub const E_STAKE_LOW: u16 = 0x0600;
pub const E_SLASH_EVIDENCE: u16 = 0x0601;
// Named arbiter (D-25, D-31, spec §15.12).
pub const E_ARB_NOT_NAMED: u16 = 0x0602;
// Zcash beacon of the arbiter lottery (D-94, А-31.4, spec §15.14).
pub const E_BEACON_Z: u16 = 0x0608;
// Seat key epochs and re-seal (D-93, А-31.3, spec §15.15).
pub const E_EPOCH: u16 = 0x0609;
// Arbiter election by people with deals (А-80, spec §15.16).
pub const E_ARB_ELECT: u16 = 0x060A;
pub const E_ARB_REP: u16 = 0x060B;
/// А-84 (§15.17): a bind or vote STARK does not verify.
pub const E_REP_PROOF: u16 = 0x060C;
// CensorshipProof (А-100, `37` §5.2, §9).
pub const E_CENSOR_EARLY: u16 = 0x060D;
pub const E_CENSOR_RECEIPT: u16 = 0x060E;
pub const E_CENSOR_INCLUDED: u16 = 0x060F;
pub const E_CENSOR_INNER: u16 = 0x0610;
// `LogBatch`: the head of a gateway's append-only log on chain (А-112, `56` §3а step 3).
pub const E_LOG_SEQ: u16 = 0x0611;
