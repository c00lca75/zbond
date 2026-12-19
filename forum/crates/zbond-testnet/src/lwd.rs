//! [`LightwalletdSource`]: `zbond_zcash_tx::chain::ChainSource` over a lightwalletd gRPC server, testnet only.
//!
//! The trait is synchronous: natively the transport (`rpc.rs`) owns a single-thread tokio runtime and blocks on each
//! call, so it must not be called from inside another tokio runtime (the devnet node and the CLI are plain threads);
//! in the web build (`wasm32-wasip1`) the same calls go as gRPC-web through the browser host.
//!
//! Guarantees to the layer:
//! - `connect` refuses mainnet everywhere (`chainName = "main"` or Sapling activation 419200); testnet needs
//!   `"test"` + Sapling 280000; regtest (Zebra reports `"test"` there too) needs the configured regtest Sapling
//!   activation and not 280000;
//! - `compact_blocks(from, to)` returns every height of the range or an error (never a partial range), pages of
//!   ≤ [`MAX_BLOCKS_PER_CALL`], each page height-checked and `prev_hash`-linked, also to cached neighbours
//!   (a mismatch drops the cache and reports `Reorg`);
//! - `full_tx` returns the transaction or an **error** (never `Ok(None)` for a transaction lightwalletd should
//!   have: a validator without the memo would disagree with the leader on `zc_in`), after checking that the bytes
//!   parse as a NU7 transaction with exactly the requested txid;
//! - `nullifier_spent` answers from an index of all Orchard/Ironwood nullifiers revealed from the floor height
//!   (treasury birthday) up to `tip − conf`;
//! - `anchor_at(h)` = root of `GetTreeState(h).ironwood` (the witness code re-checks it against its own tree);
//!   `broadcast` = `SendTransaction`, a non-zero `error_code` is an error.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use zbond_zcash_tx::chain::{ChainSource, CompactBlock, Nullifier, RawCompactAction, Txid};
use zbond_zcash_tx::TxError;
use zcash_client_backend::proto::compact_formats as pb;
use zcash_client_backend::proto::service as svc;

use crate::convert::{page_from_proto, BlockData};
use crate::network::ZNet;
use crate::rpc::Rpc;
use crate::{Error, MAX_BLOCKS_PER_CALL, MAX_SCAN_SPAN, NU7_BRANCH_HEX, NU8_BRANCH_HEX};

/// Deadline for one `GetBlockRange` page (≤ 1000 blocks), streaming included.
pub const PAGE_TIMEOUT: Duration = Duration::from_secs(120);
/// Tip answers are reused this long (the devnet asks twice per block).
pub const TIP_TTL: Duration = Duration::from_secs(3);
/// Compact blocks kept in memory.
pub const CACHE_BLOCKS: usize = 50_000;
/// Full transactions kept in memory.
pub const CACHE_TXS: usize = 256;

/// Connection settings.
#[derive(Clone, Debug)]
pub struct LwdConfig {
    pub url: String,
    /// Network the server must be on (testnet, or a configured local regtest).
    pub net: ZNet,
    /// Extra PEM trust roots (in addition to webpki roots and `SSL_CERT_FILE`).
    pub ca_file: Option<PathBuf>,
}

impl LwdConfig {
    pub fn new(url: &str, net: ZNet) -> Self {
        LwdConfig {
            url: url.to_string(),
            net,
            ca_file: None,
        }
    }
}

/// What `info` reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub chain_name: String,
    pub block_height: u64,
    pub estimated_height: u64,
    pub version: String,
    pub vendor: String,
    pub consensus_branch_id: String,
    pub sapling_activation_height: u64,
    pub zcashd_build: String,
    pub zcashd_subversion: String,
}

impl ServerInfo {
    pub fn from_proto(i: &svc::LightdInfo) -> Self {
        ServerInfo {
            chain_name: i.chain_name.clone(),
            block_height: i.block_height,
            estimated_height: i.estimated_height,
            version: i.version.clone(),
            vendor: i.vendor.clone(),
            consensus_branch_id: i.consensus_branch_id.clone(),
            sapling_activation_height: i.sapling_activation_height,
            zcashd_build: i.zcashd_build.clone(),
            zcashd_subversion: i.zcashd_subversion.clone(),
        }
    }

    /// NU7 rules in force at the tip (height ≥ the network's NU7 activation; a later upgrade such as NU8 keeps them).
    pub fn nu7_active(&self, net: &ZNet) -> bool {
        net.nu7_activation().is_some_and(|a| self.block_height >= a)
    }

    /// The tip's branch is exactly NU7.
    pub fn branch_is_nu7(&self) -> bool {
        self.consensus_branch_id
            .eq_ignore_ascii_case(NU7_BRANCH_HEX)
    }

    /// The tip's branch is one this adapter parses and signs for (NU7 or NU8, [`crate::SUPPORTED_BRANCHES`]).
    pub fn branch_supported(&self) -> bool {
        self.branch_is_nu7()
            || self
                .consensus_branch_id
                .eq_ignore_ascii_case(NU8_BRANCH_HEX)
    }
}

/// Sapling activation height of the Zcash mainnet: a server reporting it is refused on any network.
pub const MAINNET_SAPLING_ACTIVATION: u64 = 419_200;

/// The network gate: the server must be on `net`.
///
/// - testnet: `chainName = "test"` exactly and Sapling at 280 000;
/// - regtest: Zebra reports `chainName = "test"` on regtest too (`bip70_network_name`; `"regtest"` is accepted as
///   well), so regtest is told apart by its parameters: the reported Sapling activation must equal the configured
///   regtest one (default 1) and be neither the testnet's nor the mainnet's;
/// - mainnet (D-100): `chainName = "main"` and Sapling at 419 200, only for `--network main`; a test or regtest
///   adapter refuses a mainnet server.
pub fn check_network(net: &ZNet, i: &ServerInfo) -> Result<(), Error> {
    let main_like =
        i.chain_name == "main" || i.sapling_activation_height == MAINNET_SAPLING_ACTIVATION;
    // D-100: the mainnet only when it was chosen explicitly (`--network main`); a test or regtest adapter still
    // refuses a mainnet server, so a misconfigured gateway never moves real ZEC.
    if main_like && !matches!(net, ZNet::Main) {
        return Err(Error::Network(format!(
            "lightwalletd reports chain {:?} (Sapling at {}): the mainnet needs --network main",
            i.chain_name, i.sapling_activation_height
        )));
    }
    let name_ok = match net {
        ZNet::Main => i.chain_name == "main",
        ZNet::Test => i.chain_name == "test",
        ZNet::Regtest(_) => i.chain_name == "test" || i.chain_name == "regtest",
    };
    if !name_ok {
        return Err(Error::Network(format!(
            "lightwalletd reports chain {:?}; this adapter was started for {:?} — refusing",
            i.chain_name,
            net.chain_name()
        )));
    }
    let want = net.expected_sapling();
    if i.sapling_activation_height != want {
        return Err(Error::Network(format!(
            "Sapling activation {} is not the {}'s ({want}) — refusing",
            i.sapling_activation_height,
            net.name()
        )));
    }
    if matches!(net, ZNet::Regtest(_))
        && i.sapling_activation_height == crate::TESTNET_SAPLING_ACTIVATION
    {
        return Err(Error::Network(
            "server has the testnet's Sapling activation, not a regtest one — refusing".into(),
        ));
    }
    Ok(())
}

/// Parses raw bytes as a transaction under a supported branch (NU7 or NU8, [`crate::SUPPORTED_BRANCHES`]). A
/// v5/v6/v7 header with another branch id gives [`Error::UnsupportedBranch`]; the branch the library reads back must
/// be the header's.
pub fn parse_tx(raw: &[u8]) -> Result<zcash_primitives::transaction::Transaction, Error> {
    // v5/v6/v7 header: header ‖ nVersionGroupId ‖ nConsensusBranchId (LE) (ZIP 225 / 229 / 248)
    let b = raw
        .get(8..12)
        .ok_or_else(|| Error::Malformed("transaction shorter than a v5+ header".into()))?;
    let branch = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if !crate::supported_branch(branch) {
        return Err(Error::UnsupportedBranch(branch));
    }
    let id = zcash_protocol::consensus::BranchId::try_from(branch)
        .map_err(|_| Error::UnsupportedBranch(branch))?;
    let tx = zcash_primitives::transaction::Transaction::read(raw, id)
        .map_err(|e| Error::Malformed(format!("not a NU7/NU8 transaction: {e}")))?;
    if u32::from(tx.consensus_branch_id()) != branch {
        return Err(Error::Malformed(
            "transaction branch differs from its header".into(),
        ));
    }
    Ok(tx)
}

#[derive(Default)]
struct State {
    blocks: BTreeMap<u64, BlockData>,
    tip: Option<(u64, [u8; 32], Instant)>,
    txs: HashMap<Txid, Vec<u8>>,
    nf_floor: Option<u64>,
    nf_next: u64,
    nf_set: HashSet<Nullifier>,
    last_error: Option<String>,
}

/// lightwalletd as a `ChainSource` (testnet only).
pub struct LightwalletdSource {
    pub net: ZNet,
    rpc: Rpc,
    pub url: String,
    pub info: ServerInfo,
    /// Depth below the tip at which the nullifier index stops (reorg safety).
    pub nf_conf: u64,
    st: Mutex<State>,
}

impl LightwalletdSource {
    /// Connects, asks `GetLightdInfo` and applies [`check_network`].
    pub fn connect(cfg: &LwdConfig) -> Result<Self, Error> {
        let rpc = Rpc::connect(&cfg.url, cfg.ca_file.as_deref(), &cfg.net)?;
        let info = rpc.lightd_info()?;
        let info = ServerInfo::from_proto(&info);
        check_network(&cfg.net, &info)?;
        Ok(LightwalletdSource {
            net: cfg.net,
            rpc,
            url: cfg.url.clone(),
            info,
            nf_conf: 0,
            st: Mutex::new(State::default()),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Fresh `GetLightdInfo` (network gate applied again).
    pub fn refresh_info(&self) -> Result<ServerInfo, Error> {
        let i = self.rpc.lightd_info()?;
        let i = ServerInfo::from_proto(&i);
        check_network(&self.net, &i)?;
        Ok(i)
    }

    /// `GetLatestBlock`: `(height, hash)`; reused for [`TIP_TTL`].
    pub fn latest(&self) -> Result<(u64, [u8; 32]), Error> {
        if let Some((h, hash, at)) = self.state().tip {
            if at.elapsed() < TIP_TTL {
                return Ok((h, hash));
            }
        }
        let b = self.rpc.latest_block()?;
        let hash: [u8; 32] = b
            .hash
            .as_slice()
            .try_into()
            .map_err(|_| Error::Malformed("tip hash length".into()))?;
        let mut st = self.state();
        if let Some((old, _, _)) = st.tip {
            if b.height + 10 < old {
                return Err(Error::Malformed(format!(
                    "tip went back from {old} to {}",
                    b.height
                )));
            }
        }
        st.tip = Some((b.height, hash, Instant::now()));
        Ok((b.height, hash))
    }

    /// One page `from..=to` (≤ [`MAX_BLOCKS_PER_CALL`]) from the server, checked.
    fn fetch_page(&self, from: u64, to: u64) -> Result<Vec<BlockData>, Error> {
        debug_assert!(to >= from && to - from < MAX_BLOCKS_PER_CALL);
        let want = (to - from + 1) as usize;
        let req = svc::BlockRange {
            start: Some(svc::BlockId {
                height: from,
                hash: vec![],
            }),
            end: Some(svc::BlockId {
                height: to,
                hash: vec![],
            }),
            pool_types: vec![], // legacy default: all shielded pools (Sapling, Orchard, Ironwood)
        };
        let raw: Vec<pb::CompactBlock> = self.rpc.block_range(req, want, PAGE_TIMEOUT)?;
        page_from_proto(from, to, &raw)
    }

    /// Blocks `from..=to` (cache + paged fetch), every height present, linked.
    pub fn blocks(&self, from: u64, to: u64) -> Result<Vec<BlockData>, Error> {
        if from > to {
            return Err(Error::Other(format!("empty range {from}..={to}")));
        }
        if to - from >= MAX_SCAN_SPAN {
            return Err(Error::Other(format!(
                "range {from}..={to} exceeds {MAX_SCAN_SPAN} blocks (wrong birthday or cursor?)"
            )));
        }
        // missing heights → contiguous runs → pages
        let missing: Vec<u64> = {
            let st = self.state();
            (from..=to).filter(|h| !st.blocks.contains_key(h)).collect()
        };
        let mut runs: Vec<(u64, u64)> = vec![];
        for h in missing {
            if let Some((s, e)) = runs.last_mut() {
                if *e + 1 == h && h - *s < MAX_BLOCKS_PER_CALL {
                    *e = h;
                    continue;
                }
            }
            runs.push((h, h));
        }
        for (a, b) in runs {
            let page = self.fetch_page(a, b)?;
            let mut st = self.state();
            let first = &page[0];
            let last = &page[page.len() - 1];
            let below_ok = a
                .checked_sub(1)
                .and_then(|p| st.blocks.get(&p))
                .is_none_or(|p| p.hash == first.prev_hash);
            let above_ok = st
                .blocks
                .get(&(b + 1))
                .is_none_or(|n| n.prev_hash == last.hash);
            if !below_ok || !above_ok {
                st.blocks.clear();
                st.nf_set.clear();
                st.nf_next = st.nf_floor.unwrap_or(0);
                return Err(Error::Malformed(format!(
                    "chain changed around {a}..={b} (reorg): cache dropped"
                )));
            }
            for d in page {
                st.blocks.insert(d.height, d);
            }
            while st.blocks.len() > CACHE_BLOCKS {
                let k = *st.blocks.keys().next().unwrap();
                st.blocks.remove(&k);
            }
        }
        let st = self.state();
        (from..=to)
            .map(|h| {
                st.blocks
                    .get(&h)
                    .cloned()
                    .ok_or_else(|| Error::Other(format!("block {h} evicted")))
            })
            .collect()
    }

    /// The Ironwood compact action `idx` of `txid` at `height`.
    pub fn compact_action(
        &self,
        height: u64,
        txid: &[u8; 32],
        idx: u16,
    ) -> Result<RawCompactAction, Error> {
        let b = self.blocks(height, height)?;
        b[0].ironwood_action(txid, idx)
            .copied()
            .ok_or_else(|| Error::Malformed(format!("no Ironwood action {idx} of tx at {height}")))
    }

    /// `GetTransaction` → raw bytes, checked: parses as a NU7 transaction with exactly this txid.
    pub fn raw_transaction(&self, txid: &[u8; 32]) -> Result<Vec<u8>, Error> {
        if let Some(t) = self.state().txs.get(txid) {
            return Ok(t.clone());
        }
        let (data, _) = self.transaction_with_height(txid)?;
        let mut st = self.state();
        if st.txs.len() >= CACHE_TXS {
            st.txs.clear();
        }
        st.txs.insert(*txid, data.clone());
        Ok(data)
    }

    /// А-54.5: a transaction known to be mined at `height`, fetched together with every other transaction of that
    /// compact block, in block order. `GetTransaction` names the one transaction a client cares about: when the
    /// buyer, the seller and the arbiter each ask for the same escrow transaction, the server links all three. With
    /// the whole block fetched, it learns only "something in block `height`" (cover = the block's shielded txs).
    pub fn raw_transaction_at(&self, txid: &[u8; 32], height: u64) -> Result<Vec<u8>, Error> {
        let ids: Vec<[u8; 32]> = self.blocks(height, height)?[0]
            .txs
            .iter()
            .map(|t| t.txid)
            .collect();
        if !ids.contains(txid) {
            return Err(Error::Malformed(format!(
                "transaction is not in the compact block at {height}"
            )));
        }
        let mut out = None;
        for id in ids {
            let raw = self.raw_transaction(&id)?;
            if &id == txid {
                out = Some(raw);
            }
        }
        out.ok_or_else(|| Error::Malformed("transaction vanished from the block".into()))
    }

    /// А-54.5: the height at which `txid` was mined, searched in the compact blocks `from..=tip` (which a wallet
    /// downloads anyway: nothing names the transaction to the server); `None` = not in a block yet.
    pub fn mined_height(&self, txid: &[u8; 32], from: u64) -> Result<Option<u64>, Error> {
        let (tip, _) = self.latest()?;
        let from = from.max(tip.saturating_sub(MAX_SCAN_SPAN - 1));
        if from > tip {
            return Ok(None);
        }
        let mut a = from;
        while a <= tip {
            let b = tip.min(a + MAX_BLOCKS_PER_CALL - 1);
            for d in self.blocks(a, b)? {
                if d.txs.iter().any(|t| &t.txid == txid) {
                    return Ok(Some(d.height));
                }
            }
            a = b + 1;
        }
        Ok(None)
    }

    /// `GetTransaction` (not cached) → `(raw bytes, mined height)`; height 0 = in the mempool. Same checks as
    /// [`Self::raw_transaction`]: NU7 branch, parses, exactly this txid, not on a fork.
    pub fn transaction_with_height(&self, txid: &[u8; 32]) -> Result<(Vec<u8>, u64), Error> {
        let r = self.rpc.transaction(svc::TxFilter {
            block: None,
            index: 0,
            hash: txid.to_vec(),
        })?;
        if r.height == u64::MAX {
            return Err(Error::Malformed(
                "transaction is on a fork, not the main chain".into(),
            ));
        }
        let tx = parse_tx(&r.data)?;
        if tx.txid().as_ref() != txid {
            return Err(Error::Malformed(
                "GetTransaction returned a different txid".into(),
            ));
        }
        Ok((r.data, r.height))
    }

    /// `GetTreeState(height)`: the server's note commitment tree states at the end of block `height`.
    pub fn tree_state(&self, height: u64) -> Result<svc::TreeState, Error> {
        let t = self.rpc.tree_state(svc::BlockId {
            height,
            hash: vec![],
        })?;
        if t.height != height {
            return Err(Error::Malformed(format!(
                "GetTreeState({height}) answered for height {}",
                t.height
            )));
        }
        Ok(t)
    }

    /// The Ironwood note commitment tree at the end of block `height` (from `GetTreeState`), and the block hash
    /// the server says it belongs to (display order hex → protocol bytes).
    pub fn ironwood_tree(&self, height: u64) -> Result<(crate::spend::Tree, [u8; 32]), Error> {
        let t = self.tree_state(height)?;
        let tree = t
            .ironwood_tree()
            .map_err(|e| Error::Malformed(format!("GetTreeState({height}) Ironwood tree: {e}")))?;
        let mut hash: [u8; 32] = hex::decode(&t.hash)
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| Error::Malformed(format!("GetTreeState({height}) block hash")))?;
        hash.reverse();
        Ok((tree, hash))
    }

    /// `SendTransaction`: broadcasts a fully authorized NU7/NU8 transaction; returns its txid. The bytes are parsed
    /// first (supported branch, consistent txid), so only a well-formed transaction leaves this process.
    pub fn send_transaction(&self, raw: &[u8]) -> Result<[u8; 32], Error> {
        let tx = parse_tx(raw)?;
        let txid: [u8; 32] = *tx.txid().as_ref();
        let r = self.rpc.send_transaction(svc::RawTransaction {
            data: raw.to_vec(),
            height: 0,
        })?;
        if r.error_code != 0 {
            return Err(Error::Other(format!(
                "SendTransaction refused (code {}): {}",
                r.error_code, r.error_message
            )));
        }
        Ok(txid)
    }

    /// Starts the nullifier index at `floor` (treasury birthday: its notes cannot be spent earlier).
    pub fn set_nullifier_floor(&self, floor: u64) {
        let mut st = self.state();
        st.nf_floor = Some(floor);
        st.nf_next = floor;
        st.nf_set.clear();
    }

    /// Is `nf` revealed in a block from the floor up to `tip − nf_conf`?
    pub fn is_nullifier_revealed(&self, nf: &Nullifier) -> Result<bool, Error> {
        let (floor, next) = {
            let st = self.state();
            (
                st.nf_floor.ok_or_else(|| {
                    Error::Other("nullifier index has no floor (birthday)".into())
                })?,
                st.nf_next,
            )
        };
        let (tip, _) = self.latest()?;
        let upto = tip.saturating_sub(self.nf_conf);
        let mut h = next.max(floor);
        while h <= upto {
            let e = upto.min(h + MAX_BLOCKS_PER_CALL - 1);
            let bs = self.blocks(h, e)?;
            let mut st = self.state();
            for b in &bs {
                st.nf_set.extend(b.nullifiers());
            }
            st.nf_next = e + 1;
            h = e + 1;
        }
        Ok(self.state().nf_set.contains(nf))
    }

    /// Last transport/server error seen behind a `ChainSource` call (the trait's `TxError` has no text).
    pub fn take_last_error(&self) -> Option<String> {
        self.state().last_error.take()
    }

    fn note<T>(&self, r: Result<T, Error>) -> Result<T, TxError> {
        r.map_err(|e| {
            let reorg = matches!(&e, Error::Malformed(m) if m.contains("reorg"));
            self.state().last_error = Some(e.to_string());
            if reorg {
                TxError::Reorg
            } else {
                TxError::ScanSource
            }
        })
    }
}

impl ChainSource for LightwalletdSource {
    fn tip(&self) -> Result<u64, TxError> {
        self.note(self.latest().map(|(h, _)| h))
    }

    fn compact_blocks(&self, from: u64, to: u64) -> Result<Vec<CompactBlock>, TxError> {
        let bs = self.note(self.blocks(from, to))?;
        Ok(bs.iter().flat_map(BlockData::to_layer).collect())
    }

    fn broadcast(&self, tx: &[u8]) -> Result<Txid, TxError> {
        self.note(self.send_transaction(tx))
    }

    /// Ironwood anchor (tree root) at the end of block `height`, from `GetTreeState`.
    fn anchor_at(&self, height: u64) -> Result<[u8; 32], TxError> {
        self.note(
            self.ironwood_tree(height)
                .map(|(t, _)| crate::spend::anchor_of(&t).to_bytes()),
        )
    }

    fn nullifier_spent(&self, nf: &Nullifier) -> Result<bool, TxError> {
        self.note(self.is_nullifier_revealed(nf))
    }

    /// The transaction, or an error (transient: the scan is retried). One deterministic exception: a transaction
    /// under a branch outside [`crate::SUPPORTED_BRANCHES`] (an upgrade after NU8) gives `Ok(None)` = "memo unknown" — every validator
    /// running this code decides the same way, so `zc_in` agrees and the devnet keeps going; the output then counts
    /// as treasury income not bound to any message. The alternative (an error) would halt the devnet on the first
    /// such deposit. Decision for the architect (D-75 audit).
    fn full_tx(&self, txid: &Txid) -> Result<Option<Vec<u8>>, TxError> {
        match self.raw_transaction(txid) {
            Err(e @ Error::UnsupportedBranch(_)) => {
                eprintln!(
                    "zbond-testnet: memo of {} unavailable: {e}",
                    crate::txid_display(txid)
                );
                Ok(None)
            }
            r => self.note(r).map(Some),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(chain: &str, sapling: u64) -> ServerInfo {
        ServerInfo::from_proto(&svc::LightdInfo {
            chain_name: chain.into(),
            sapling_activation_height: sapling,
            block_height: 4_741_452,
            consensus_branch_id: "77190ad9".into(),
            ..Default::default()
        })
    }

    #[test]
    fn mainnet_only_when_asked_for() {
        // D-100
        let m = ZNet::Main;
        assert!(check_network(&m, &info("main", 419_200)).is_ok());
        assert!(
            check_network(&m, &info("test", 280_000)).is_err(),
            "a mainnet run refuses a testnet server"
        );
        assert!(
            check_network(&m, &info("main", 280_000)).is_err(),
            "wrong Sapling activation"
        );
        assert!(check_network(&m, &info("test", 419_200)).is_err());
        assert!(check_network(&m, &info("regtest", 1)).is_err());
        assert!(
            check_network(&m, &info("Main", 419_200)).is_err(),
            "exact match only"
        );
        assert_eq!(
            (m.ua_prefix(), m.ufvk_prefix(), m.name()),
            ("u1", "uview1", "main")
        );
        assert_eq!(m.expected_sapling(), 419_200);
        use zcash_protocol::consensus::{NetworkUpgrade, Parameters};
        assert_eq!(
            m.activation_height(NetworkUpgrade::Nu7).map(u32::from),
            Some(3_543_405)
        );
        assert_eq!(
            m.activation_height(NetworkUpgrade::Nu8).map(u32::from),
            Some(3_685_000)
        );
        let at = |h: u32| {
            u32::from(zcash_protocol::consensus::BranchId::for_height(
                &m,
                h.into(),
            ))
        };
        assert_eq!(
            (at(3_684_999), at(3_685_000)),
            (zbond_zcash_tx::BRANCH_ID_NU7, crate::BRANCH_ID_NU8)
        );
    }

    #[test]
    fn network_gate_refuses_mainnet() {
        let t = ZNet::Test;
        assert!(check_network(&t, &info("test", 280_000)).is_ok());
        let e = check_network(&t, &info("main", 419_200)).unwrap_err();
        assert!(
            matches!(e, Error::Network(ref m) if m.contains("\"main\"")),
            "{e}"
        );
        assert!(
            check_network(&t, &info("regtest", 1)).is_err(),
            "testnet run refuses a regtest server"
        );
        assert!(check_network(&t, &info("", 280_000)).is_err());
        assert!(
            check_network(&t, &info("Test", 280_000)).is_err(),
            "exact match only"
        );
        // a server claiming "test" with mainnet parameters is refused too
        assert!(check_network(&t, &info("test", 419_200)).is_err());
        // regtest only when asked for, never mainnet
        let r = ZNet::Regtest(crate::network::regtest_default());
        assert!(check_network(&r, &info("regtest", 1)).is_ok());
        // Zebra reports chainName "test" on regtest: told apart by the Sapling activation (1)
        assert!(check_network(&r, &info("test", 1)).is_ok());
        assert!(check_network(&r, &info("main", 419_200)).is_err());
        assert!(
            check_network(&r, &info("main", 1)).is_err(),
            "chainName main is refused whatever the heights"
        );
        assert!(
            check_network(&r, &info("test", 419_200)).is_err(),
            "mainnet Sapling height is refused"
        );
        assert!(
            check_network(&r, &info("test", 280_000)).is_err(),
            "a testnet server is not a regtest"
        );
        assert!(
            check_network(&r, &info("test", 2)).is_err(),
            "Sapling must be the configured regtest height"
        );
        assert!(
            check_network(&t, &info("test", 1)).is_err(),
            "a testnet run refuses a regtest server"
        );
    }

    #[test]
    fn nu7_flag() {
        let t = ZNet::Test;
        assert!(info("test", 280_000).nu7_active(&t));
        assert!(info("test", 280_000).branch_is_nu7());
        let mut i = info("test", 280_000);
        i.block_height = crate::NU7_TESTNET_ACTIVATION - 1;
        assert!(!i.nu7_active(&t));
        let mut i = info("test", 280_000);
        i.consensus_branch_id = "42e13092".into(); // NU8 on the testnet since 4 726 000
        assert!(i.nu7_active(&t) && !i.branch_is_nu7() && i.branch_supported());
        i.consensus_branch_id = "77190ad9".into();
        assert!(i.branch_supported());
        i.consensus_branch_id = "deadbeef".into();
        assert!(!i.branch_supported());
    }
}
