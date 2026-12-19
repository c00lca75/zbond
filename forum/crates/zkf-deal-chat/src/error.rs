//! Error codes (DC-1 §7). Client-side, not consensus.

use core::fmt;

pub const E_DC_FORMAT: u16 = 0x0D01;
pub const E_DC_KEM: u16 = 0x0D02;
pub const E_DC_AEAD: u16 = 0x0D03;
pub const E_DC_ROLE: u16 = 0x0D04;
pub const E_DC_PEER: u16 = 0x0D05;
pub const E_DC_SIG: u16 = 0x0D06;
pub const E_DC_DUP: u16 = 0x0D07;
pub const E_DC_UNKNOWN_TAG: u16 = 0x0D08;
pub const E_DC_REPLAY: u16 = 0x0D09;
pub const E_DC_KC: u16 = 0x0D0A;
pub const E_DC_PAD: u16 = 0x0D0B;
pub const E_DC_BIND: u16 = 0x0D0C;
pub const E_DC_GAP: u16 = 0x0D0D;
pub const E_DC_CHAIN: u16 = 0x0D0E;
pub const E_DC_ACK: u16 = 0x0D0F;
pub const E_DC_ANCHOR: u16 = 0x0D10;
pub const E_DC_NOT_DISPUTED: u16 = 0x0D11;
pub const E_DC_DISCLOSE: u16 = 0x0D12;
pub const E_DC_INCOMPLETE: u16 = 0x0D13;
pub const E_DC_TOO_LONG: u16 = 0x0D14;
pub const E_DC_EQUIVOCATION: u16 = 0x0D15;
pub const E_DC_TERMS: u16 = 0x0D16;
pub const E_DC_PROFILE: u16 = 0x0D17;
pub const E_DC_REP_CARD: u16 = 0x0D18;
pub const E_DC_REP_PARTY: u16 = 0x0D19;
pub const E_DC_REP_DUP: u16 = 0x0D1A;
pub const E_DC_REP_KEYS: u16 = 0x0D1B;
/// Escrow message (DC-1 §12) malformed or outside its field rules.
pub const E_DC_ESCROW: u16 = 0x0D1C;

/// A DC-1 error: the §7 code plus, where the spec asks for it, the direction/party and message index
/// (`E_DC_DISCLOSE`, `E_DC_INCOMPLETE`, `E_DC_EQUIVOCATION`, …).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DcError {
    pub code: u16,
    /// Direction / party role (0 = buyer, 1 = seller) the error refers to, if any.
    pub party: Option<u8>,
    /// Message index within that direction, if any.
    pub index: Option<u64>,
}

impl DcError {
    pub const fn new(code: u16) -> Self {
        DcError {
            code,
            party: None,
            index: None,
        }
    }
    pub const fn at(code: u16, party: u8, index: u64) -> Self {
        DcError {
            code,
            party: Some(party),
            index: Some(index),
        }
    }
    pub fn name(&self) -> &'static str {
        match self.code {
            E_DC_FORMAT => "E_DC_FORMAT",
            E_DC_KEM => "E_DC_KEM",
            E_DC_AEAD => "E_DC_AEAD",
            E_DC_ROLE => "E_DC_ROLE",
            E_DC_PEER => "E_DC_PEER",
            E_DC_SIG => "E_DC_SIG",
            E_DC_DUP => "E_DC_DUP",
            E_DC_UNKNOWN_TAG => "E_DC_UNKNOWN_TAG",
            E_DC_REPLAY => "E_DC_REPLAY",
            E_DC_KC => "E_DC_KC",
            E_DC_PAD => "E_DC_PAD",
            E_DC_BIND => "E_DC_BIND",
            E_DC_GAP => "E_DC_GAP",
            E_DC_CHAIN => "E_DC_CHAIN",
            E_DC_ACK => "E_DC_ACK",
            E_DC_ANCHOR => "E_DC_ANCHOR",
            E_DC_NOT_DISPUTED => "E_DC_NOT_DISPUTED",
            E_DC_DISCLOSE => "E_DC_DISCLOSE",
            E_DC_INCOMPLETE => "E_DC_INCOMPLETE",
            E_DC_TOO_LONG => "E_DC_TOO_LONG",
            E_DC_EQUIVOCATION => "E_DC_EQUIVOCATION",
            E_DC_TERMS => "E_DC_TERMS",
            E_DC_PROFILE => "E_DC_PROFILE",
            E_DC_REP_CARD => "E_DC_REP_CARD",
            E_DC_REP_PARTY => "E_DC_REP_PARTY",
            E_DC_REP_DUP => "E_DC_REP_DUP",
            E_DC_REP_KEYS => "E_DC_REP_KEYS",
            E_DC_ESCROW => "E_DC_ESCROW",
            _ => "E_DC_?",
        }
    }
}

impl From<u16> for DcError {
    fn from(code: u16) -> Self {
        DcError::new(code)
    }
}

impl fmt::Display for DcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (0x{:04X})", self.name(), self.code)?;
        if let Some(p) = self.party {
            write!(f, " party {p}")?;
        }
        if let Some(i) = self.index {
            write!(f, " index {i}")?;
        }
        Ok(())
    }
}

impl std::error::Error for DcError {}

pub type Result<T> = core::result::Result<T, DcError>;

pub(crate) fn err<T>(code: u16) -> Result<T> {
    Err(DcError::new(code))
}
