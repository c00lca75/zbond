//! `zbond-devnet`: hackathon devnet for the governance slice STF-50G
//! (`docs/spec/state-transition/50-governance.md`, `docs/requirements/hackathon-plan.md`).
//!
//! - [`node`]: leader (timer-driven block production, mempool, certificate by the devnet validator
//!   keys present) and observers (follow a URL or a data dir read-only);
//! - [`api`] + [`http`]: tiny JSON API on 127.0.0.1 (Host header checked);
//! - [`cli`] + [`client`]: the `zbond` demo commands (real hybrid signatures, fees via the mock wallet);
//! - [`ui`]: read-only web dashboard served by every node at `GET /`;
//! - [`verify`]: `zbond-verify` (§10) with text and static HTML reports;
//! - [`mockzc`]: deterministic, journaled mock of the Zcash side behind `TreasuryView`.
//!
//! The state transition is `zbond-gov-core` (not reimplemented here); nothing in the STF touches the
//! network.

#![forbid(unsafe_code)]

#[cfg(feature = "cli")]
pub mod api;
pub mod block;
pub mod chain;
#[cfg(feature = "cli")]
pub mod cli;
#[cfg(feature = "cli")]
pub mod client;
#[cfg(feature = "cli")]
pub mod escrow;
#[cfg(feature = "cli")]
pub mod http;
#[cfg(feature = "cli")]
pub mod keys;
#[cfg(feature = "cli")]
pub mod mockzc;
#[cfg(feature = "cli")]
pub mod node;
#[cfg(feature = "cli")]
pub mod signer;
#[cfg(feature = "cli")]
pub mod ui;
pub mod util;
#[cfg(feature = "cli")]
pub mod verify;
#[cfg(feature = "cli")]
pub mod zcreal;

/// Reads verification inputs from a directory: `genesis.cbor`, `blocks.cbor` and the mock chain as
/// `zc.json` (dump, written by `zbond-verify --save`) or `zc.jsonl` (a node's journal).
#[cfg(feature = "cli")]
pub fn load_inputs_dir(dir: &std::path::Path, anchor_every: u64) -> Result<verify::Inputs, String> {
    let rd =
        |n: &str| std::fs::read(dir.join(n)).map_err(|e| format!("{}: {e}", dir.join(n).display()));
    let genesis = rd(node::GENESIS_FILE)?;
    let log = if dir.join(node::BLOCKS_FILE).exists() {
        rd(node::BLOCKS_FILE)?
    } else {
        vec![]
    };
    let zc = if dir.join("zc.json").exists() {
        let j: serde_json::Value =
            serde_json::from_slice(&rd("zc.json")?).map_err(|e| e.to_string())?;
        mockzc::MockZcash::from_json(&j)?
    } else {
        let mut z = mockzc::MockZcash::open(&dir.join(node::ZC_FILE), node::ZC_START_TIP)?;
        z.detach_journal();
        z
    };
    Ok(verify::Inputs {
        genesis,
        log,
        zc,
        anchor_every,
        real: None,
    })
}

/// Downloads verification inputs from a node. With `real_mode` the node's mock dump is not fetched: the caller
/// attaches its own real Zcash view (`Inputs::real`).
#[cfg(feature = "cli")]
pub fn fetch_inputs(
    url: &str,
    anchor_every: u64,
    real_mode: bool,
) -> Result<verify::Inputs, String> {
    let g = http::call(url, "GET", "/genesis", None)?;
    let genesis =
        hex::decode(g["genesis"].as_str().ok_or("genesis")?).map_err(|e| e.to_string())?;
    let mut log = vec![];
    let mut from = 1u64;
    loop {
        let r = http::call(url, "GET", &format!("/blocks?from={from}&limit=200"), None)?;
        let bs = r["blocks"].as_array().ok_or("blocks")?;
        if bs.is_empty() {
            break;
        }
        for b in bs {
            log.extend(hex::decode(b.as_str().unwrap_or("")).map_err(|e| e.to_string())?);
        }
        from += bs.len() as u64;
    }
    let zc = if real_mode {
        mockzc::MockZcash::default()
    } else {
        mockzc::MockZcash::from_json(&http::call(url, "GET", "/zc/chain", None)?)?
    };
    Ok(verify::Inputs {
        genesis,
        log,
        zc,
        anchor_every,
        real: None,
    })
}

/// Writes inputs to `dir` in the `load_inputs_dir` layout.
#[cfg(feature = "cli")]
pub fn save_inputs(inp: &verify::Inputs, dir: &std::path::Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(node::GENESIS_FILE), &inp.genesis).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(node::BLOCKS_FILE), &inp.log).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("zc.json"), inp.zc.to_json().to_string()).map_err(|e| e.to_string())
}
