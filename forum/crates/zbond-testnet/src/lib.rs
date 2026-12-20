//! `zbond-testnet` — the forum's real Zcash adapter, steps 1–2 (operator approval, D-75 audit pending): the public
//! **testnet** or a local **regtest** ([`network::ZNet`]); mainnet is refused everywhere.
//!
//! What is here:
//! - [`net`]: gRPC channel to lightwalletd over TLS, through the `HTTPS_PROXY` (HTTP CONNECT) when one is set;
//! - [`lwd::LightwalletdSource`]: `zbond_zcash_tx::chain::ChainSource` over lightwalletd (`GetLightdInfo`,
//!   `GetLatestBlock`, `GetBlockRange` paged, `GetTransaction`, `GetTreeState`, `SendTransaction`), refusing mainnet;
//! - [`convert`]: proto `CompactBlock` → the escrow layer's compact types, with strict length/height checks;
//! - [`treasury`]: FROST 2-of-3 treasury keygen (local DKG of the escrow layer), Orchard FVK from the group key,
//!   testnet UFVK/UA (`utest1…`), key files;
//! - [`view::TestnetView`]: the devnet's `TreasuryView` = escrow `EscrowView<LightwalletdSource>` + note nullifier fix;
//! - [`memo`]: memo classification and the deposit memo helper (forum `FeePay` hash, ZIP-321 URI).
//!
//! - [`spend`] (step 2): own notes, Ironwood Merkle witness (tree state + compact blocks, size/root/anchor checked),
//!   ZIP-317 fee, PCZT build (NU7, tx v6), Halo2 proof, extraction with full verification;
//! - [`frost_spend`]: FROST 2-of-3 over a PCZT with the rerandomized key (α from the PCZT; each seat checks
//!   `rk = ak + [α]G` before round 1), aggregation verified under `rk`, signature application;
//! - [`payout`]: treasury payout PCZT (payout + change to the treasury, treasury OVK), broadcast, OVK recovery;
//! - [`wallet`]: a single-key member wallet (regtest/testnet) that pays binary forum memos;
//! - [`anchor`]: anchors of the devnet log (anchor wallet UFVK in genesis, authenticated scan for `zbond-verify`);
//! - [`escrow`]: per-deal FROST 2-of-3 escrow (buyer, seller, arbiter) with per-party signer policy and journal.
//! - [`sealed`] (D-84): the escrow with a SEALED arbiter seat — two-dealer DKG of buyer and seller, seat 3 shared
//!   to the forum validator committee, setup v2, seat-3 key package from the arbiter's reconstruction, hybrid ruling.
//! - [`escrow_net`]: the same escrow between three processes: distributed DKG, setup from the DKG transcript, FROST
//!   message encodings (used by `zbondd` over the DC-1 deal chat).
//! - [`stake`] (D-87): the arbiter's stake on Zcash — P2SH (arbiter ∧ committee, CLTV refund), pre-signed penalties,
//!   seat checks, offline evaluation with the consensus script interpreter.

#![forbid(unsafe_code)]

/// Whether a JSON record carries the expected `format` tag. The rebrand renamed the tags from `zkf-…` to `zbond-…`,
/// but records already on disk (server vaults, user backups, browser imports) still say `zkf-…`: accept both when
/// reading, always write the new tag. The tag is a local file marker, never hashed into the chain.
pub fn format_ok(want: &str, got: Option<&str>) -> bool {
    match got {
        Some(g) => {
            g == want
                || Some(g)
                    == want
                        .strip_prefix("zbond-")
                        .map(|rest| format!("zkf-{rest}"))
                        .as_deref()
        }
        None => false,
    }
}

pub mod anchor;
pub mod convert;
pub mod escrow;
pub mod escrow_net;
/// FROST types of the escrow layer, for crates that drive [`escrow_net`] without depending on it directly.
pub use zbond_zcash_tx::frost as zcash_frost;
pub mod frost_spend;
pub mod lwd;
pub mod memo;
#[cfg(not(target_os = "wasi"))]
pub mod net;
pub mod network;
pub mod payout;
#[cfg(not(target_os = "wasi"))]
pub mod price;
pub mod rpc;
pub mod sealed;
pub mod spend;
pub mod stake;
pub mod treasury;
pub mod view;
pub mod wallet;

/// Default lightwalletd for the testnet (ECC lightwalletd on Zebra; checked 2026-12-13).
pub const DEFAULT_LIGHTWALLETD: &str = "https://testnet.zec.rocks:443";

/// `LightdInfo.chainName` of the Zcash testnet. Anything else is refused (no mainnet in this crate).
pub const TESTNET_CHAIN_NAME: &str = "test";

/// Sapling activation height of the testnet: a second, independent network check on `GetLightdInfo`.
pub const TESTNET_SAPLING_ACTIVATION: u64 = 280_000;

/// NU7 activation on the testnet (re-exported from the escrow layer).
pub const NU7_TESTNET_ACTIVATION: u64 = zbond_zcash_tx::NU7_TESTNET_ACTIVATION;

/// Consensus branch ID of NU7 as lightwalletd prints it.
pub const NU7_BRANCH_HEX: &str = "77190ad9";

/// NU8 consensus branch ID (`zcash_protocol 0.12.0-pre.1`; testnet from [`NU8_TESTNET_ACTIVATION`]).
pub const BRANCH_ID_NU8: u32 = 0x42E1_3092;

/// Consensus branch ID of NU8 as lightwalletd prints it.
pub const NU8_BRANCH_HEX: &str = "42e13092";

/// NU8 activation on the testnet (`zcash_protocol 0.12.0-pre.1` `TestNetwork`).
pub const NU8_TESTNET_ACTIVATION: u64 = 4_726_000;

/// NU8 activation on the mainnet (ZIP 280; set here, `zcash_protocol 0.12.0-pre.1` has none).
pub const NU8_MAINNET_ACTIVATION: u64 = 3_685_000;

/// Consensus branches whose transactions this adapter parses, builds and signs: NU7 (regtest; testnet
/// 4 465 026..4 726 000) and NU8 (testnet from 4 726 000). Both use tx v6 with the same ZIP-229 sighash; only the
/// branch id committed in the header and the sighash differs. A later, unknown branch is refused.
pub const SUPPORTED_BRANCHES: [u32; 2] = [zbond_zcash_tx::BRANCH_ID_NU7, BRANCH_ID_NU8];

/// `branch` is one of [`SUPPORTED_BRANCHES`].
pub fn supported_branch(branch: u32) -> bool {
    SUPPORTED_BRANCHES.contains(&branch)
}

/// Blocks per `GetBlockRange` call (paging).
pub const MAX_BLOCKS_PER_CALL: u64 = 1_000;

/// Largest range one `compact_blocks` call accepts (≈ 2 months of 25 s blocks): a scan from height 0 by mistake
/// is refused instead of downloading the whole chain.
pub const MAX_SCAN_SPAN: u64 = 250_000;

/// Largest gRPC message accepted (a full transaction ≤ 2 MB block).
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

/// Default confirmations for the testnet devnet (`zbond genesis --treasury-public …`); the escrow layer's default is 24.
pub const TESTNET_DEFAULT_CONF: u64 = 3;

/// Error of this crate. Messages carry no key material.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The server is not on the Zcash testnet (mainnet or unknown chain) — refused.
    Network(String),
    /// Transport: connect, TLS, proxy, timeout, gRPC status.
    Transport(String),
    /// The server sent something malformed or inconsistent.
    Malformed(String),
    /// Keys / files.
    Keys(String),
    /// A transaction under a consensus branch outside [`SUPPORTED_BRANCHES`] (e.g. an upgrade after NU8).
    UnsupportedBranch(u32),
    /// Anything else (usage, unsupported in step 1).
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Network(s) => write!(f, "network check failed: {s}"),
            Error::Transport(s) => write!(f, "transport: {s}"),
            Error::Malformed(s) => write!(f, "malformed server data: {s}"),
            Error::Keys(s) => write!(f, "keys: {s}"),
            Error::UnsupportedBranch(b) => write!(
                f,
                "transaction is under consensus branch 0x{b:08X} ({}); this adapter parses and signs only NU7 and NU8",
                network::branch_name(&format!("{b:08x}"))
            ),
            Error::Other(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}

/// txid in the byte order explorers and wallets display (reversed protocol order).
pub fn txid_display(txid: &[u8; 32]) -> String {
    let mut r = *txid;
    r.reverse();
    hex::encode(r)
}

#[cfg(test)]
mod format_tests {
    use super::format_ok;

    #[test]
    fn accepts_the_pre_rebrand_tag() {
        assert!(format_ok(
            "zbond-testnet-treasury-v1",
            Some("zbond-testnet-treasury-v1")
        ));
        assert!(format_ok(
            "zbond-testnet-treasury-v1",
            Some("zkf-testnet-treasury-v1")
        ));
        assert!(format_ok(
            "zbond-escrow-seal-v1",
            Some("zkf-escrow-seal-v1")
        ));
        assert!(format_ok("zbond-seat-keys-v1", Some("zkf-seat-keys-v1")));
        assert!(!format_ok("zbond-testnet-treasury-v1", None));
        assert!(!format_ok(
            "zbond-testnet-treasury-v1",
            Some("zkf-escrow-share-v1")
        ));
        assert!(!format_ok("zbond-testnet-treasury-v1", Some("treasury")));
    }
}
