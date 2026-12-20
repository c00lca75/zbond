//! Deal escrow inside `zbondd` (cargo feature `zcash`; DC-1 §12, FE-1 §8d): a buyer, a seller and an arbiter — three
//! `zbondd` instances — run the per-deal FROST 2-of-3 escrow of `zbond-testnet` (Zcash regtest/testnet, Ironwood pool).
//! Every FROST message travels as a typed `kind = 6` message over the E2E DC-1 deal chat:
//! buyer ↔ seller over the deal's own session, each party ↔ arbiter over a **link session** (`link_deal`).
//!
//! What runs where (each in its own zbondd, with its own lightwalletd connection):
//! - the DKG: every party generates its own share ([`zbond_testnet::escrow_net`]); round-2 packages go only to their
//!   recipient; the setup is a deterministic function of the transcript; each party approves it in its console and
//!   only then acks it; the setup counts only when the three acks agree (same `setup_hash` and transcript hash);
//! - deposit: the buyer's member wallet in its zbondd home pays the escrow UA (console approval);
//! - an outcome: the requester (buyer "confirm receipt" → release; seller "agree refund" → refund; arbiter's ruling →
//!   either) builds the PCZT with its own lightwalletd, runs the signer policy on it, approves in its console and sends
//!   the PCZT (chunks), the request and its FROST round-1 commitments to the **beneficiary**; the beneficiary runs the
//!   policy on its own copy with its own lightwalletd, approves in its console, and answers with its round-1
//!   commitments and round-2 shares; the requester signs round 2, aggregates (verifying the shares under `rk`),
//!   extracts with full verification and broadcasts, then sends `ReleaseConfirm` (txid) to both others.
//!
//! Nothing that signs or moves money happens without `y <id>` in the console of the zbondd that holds the key.
//! FROST nonces live only in memory ([`zbond_testnet::frost_spend::SeatSession`]) and are consumed by one round 2;
//! the one-outcome-per-escrow journal is fsynced before any share leaves.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use pczt::Pczt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zbond_chat::{fmt_zec, hex32, write_atomic, Home, KIND_ESCROW, R};
use zbond_deal_chat::escrow::{self as em, Basis, EscMsg, Invite, Outcome as MO};
use zbond_testnet::escrow::{
    self as ze, Consent, EscrowJournal, EscrowSetup, Outcome as ZO, Prepared, Role, Ruling,
    SetupParams, SignerCtx, Status, Verified,
};
use zbond_testnet::escrow_net as en;
use zbond_testnet::frost_spend::{self, SeatSession, SpendToSign};
use zbond_testnet::lwd::{LightwalletdSource, LwdConfig};
use zbond_testnet::network::ZNet;
use zbond_testnet::sealed::{self as zs, DkgInputs, SeatKeys};
use zbond_testnet::spend::OwnedNote;
use zbond_testnet::wallet::MemberWallet;
use zbond_testnet::zcash_frost::{KeyPackage, SigningCommitments};

use crate::{node, safe_text, words, Action, Daemon};

mod appeal;
mod arbstake;

/// Confirmations a party requires of escrow notes (regtest bench value).
pub const MIN_CONF: u64 = 1;
/// How long a chain status answer is reused by the UI poll.
const STATUS_TTL: Duration = Duration::from_secs(3);
pub const WALLET_FILE: &str = "zcash.wallet.json";

fn s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn zo(o: MO) -> ZO {
    match o {
        MO::Release => ZO::Release,
        MO::Refund => ZO::Refund,
        MO::Compensate(d) => ZO::Compensate(d),
    }
}

fn role_of(seat: u8) -> Role {
    match seat {
        1 => Role::Buyer,
        2 => Role::Seller,
        _ => Role::Arbiter,
    }
}

pub fn seat_name(seat: u8) -> &'static str {
    role_of(seat).name()
}

/// `uregtest1abcd…wxyz`: what the console prints next to a full UA line.
pub fn short_ua(ua: &str) -> String {
    if ua.len() <= 24 {
        ua.to_string()
    } else {
        format!("{}…{}", &ua[..16], &ua[ua.len() - 8..])
    }
}

// ------------------------------------------------------------------------------------------- chain access

/// The party's own view of Zcash. Production: [`Lwd`] (own lightwalletd); tests: an offline fake.
pub trait Chain: Send + Sync {
    fn net(&self) -> ZNet;
    fn describe(&self) -> String;
    fn tip(&self) -> R<u64>;
    /// Own tip, consensus branch id at it, escrow's unspent notes with ≥ `min_conf`.
    fn own_view(&self, s: &EscrowSetup, min_conf: u64) -> R<(u64, u32, Vec<OwnedNote>)>;
    /// Coordinator: outcome PCZT over all escrow notes, proven.
    /// `arb`: the sealed arbiter's fee output (D-86), only for an outcome the arbiter signs.
    fn prepare(
        &self,
        s: &EscrowSetup,
        o: ZO,
        min_conf: u64,
        arb: Option<&ze::ArbFee>,
    ) -> R<Prepared>;
    fn status(&self, s: &EscrowSetup) -> R<Status>;
    /// D-85: Σ of `notes` that carry this setup's deposit memo (what the buyer paid in); 0 without a collateral.
    fn buyer_paid(&self, s: &EscrowSetup, notes: &[OwnedNote]) -> R<u64>;
    /// Extract (full verification) and broadcast; returns the txid (protocol byte order).
    fn broadcast(&self, signed: Pczt) -> R<[u8; 32]>;
    /// A mined outcome transaction checked from the chain (`Ok(None)` while unmined).
    /// `hint`: the announced outcome (a compensation whose buyer share was capped is recognized only with it).
    fn verify(
        &self,
        s: &EscrowSetup,
        txid: &[u8; 32],
        hint: Option<ZO>,
        arb: Option<&ze::ArbFee>,
    ) -> R<Option<Verified>>;
    fn wallet_balance(&self, w: &MemberWallet) -> R<u64>;
    fn wallet_send(
        &self,
        w: &MemberWallet,
        to: &orchard::Address,
        value: u64,
        memo: [u8; 512],
    ) -> R<[u8; 32]>;
    /// А-93: pays `value` zat from the wallet to the P2SH with script hash `h` (an arbiter's stake); the txid.
    fn stake_pay(&self, _w: &MemberWallet, _h: [u8; 20], _value: u64) -> R<[u8; 32]> {
        Err("this Zcash view cannot pay a stake".into())
    }
    /// A transaction by txid (encoding byte order), mined or in the mempool.
    fn raw_tx(&self, _txid: &[u8; 32]) -> R<Vec<u8>> {
        Err("this Zcash view cannot fetch transactions".into())
    }
    /// Own tip and the consensus branch of the next block (what a stake spend is signed under).
    fn next_branch(&self) -> R<(u64, zbond_testnet::stake::BranchId)> {
        Err("this Zcash view has no branch".into())
    }
    /// Broadcast a raw transaction; an identical one already in the mempool counts as sent.
    fn send_raw(&self, _raw: &[u8]) -> R<[u8; 32]> {
        Err("this Zcash view cannot broadcast".into())
    }
}

/// Own lightwalletd (one connection per call; the network check of `zbond-testnet` runs on each connect).
pub struct Lwd {
    pub url: String,
    pub net: ZNet,
}

impl Lwd {
    fn src(&self) -> R<LightwalletdSource> {
        LightwalletdSource::connect(&LwdConfig::new(&self.url, self.net)).map_err(s)
    }
}

impl Chain for Lwd {
    fn net(&self) -> ZNet {
        self.net
    }
    fn describe(&self) -> String {
        #[cfg(not(target_os = "wasi"))]
        let via = {
            let host = self
                .url
                .split("://")
                .nth(1)
                .unwrap_or("")
                .split(['/', ':'])
                .next()
                .unwrap_or("");
            match zbond_testnet::net::proxy_for(host) {
                Ok(Some(p)) if p.kind == zbond_testnet::net::ProxyKind::Socks5 => {
                    format!(
                        " through SOCKS5 {}:{} (lightwalletd does not see your IP)",
                        p.host, p.port
                    )
                }
                Ok(Some(p)) => format!(" through HTTP proxy {}:{}", p.host, p.port),
                _ => String::new(),
            }
        };
        #[cfg(target_os = "wasi")]
        let via = String::new();
        format!(
            "{} via lightwalletd {}{via}",
            self.net.name(),
            self.url.trim_start_matches("http://")
        )
    }
    fn tip(&self) -> R<u64> {
        Ok(self.src()?.latest().map_err(s)?.0)
    }
    fn own_view(&self, st: &EscrowSetup, min_conf: u64) -> R<(u64, u32, Vec<OwnedNote>)> {
        ze::own_view(&self.src()?, st, min_conf).map_err(s)
    }
    fn prepare(
        &self,
        st: &EscrowSetup,
        o: ZO,
        min_conf: u64,
        arb: Option<&ze::ArbFee>,
    ) -> R<Prepared> {
        ze::prepare(&self.src()?, st, o, min_conf, arb).map_err(s)
    }
    fn status(&self, st: &EscrowSetup) -> R<Status> {
        ze::status(&self.src()?, st).map_err(s)
    }
    fn buyer_paid(&self, st: &EscrowSetup, notes: &[OwnedNote]) -> R<u64> {
        if st.collateral == 0 {
            return Ok(0);
        }
        ze::buyer_paid(&self.src()?, st, notes).map_err(s)
    }
    fn broadcast(&self, signed: Pczt) -> R<[u8; 32]> {
        Ok(zbond_testnet::payout::broadcast(&self.src()?, signed)
            .map_err(s)?
            .0)
    }
    fn verify(
        &self,
        st: &EscrowSetup,
        txid: &[u8; 32],
        hint: Option<ZO>,
        arb: Option<&ze::ArbFee>,
    ) -> R<Option<Verified>> {
        match ze::verify_tx(&self.src()?, st, txid, hint, arb) {
            Ok(v) => Ok(Some(v)),
            Err(e) if e.to_string().contains("mempool") => Ok(None),
            Err(e) => Err(s(e)),
        }
    }
    fn wallet_balance(&self, w: &MemberWallet) -> R<u64> {
        Ok(w.notes(&self.src()?, 1)
            .map_err(s)?
            .0
            .iter()
            .map(OwnedNote::value)
            .sum())
    }
    fn wallet_send(
        &self,
        w: &MemberWallet,
        to: &orchard::Address,
        value: u64,
        memo: [u8; 512],
    ) -> R<[u8; 32]> {
        Ok(w.send(&self.src()?, to, value, memo, 1).map_err(s)?.txid)
    }
    fn stake_pay(&self, w: &MemberWallet, h: [u8; 20], value: u64) -> R<[u8; 32]> {
        Ok(w.send_p2sh(&self.src()?, h, value, 1).map_err(s)?.txid)
    }
    fn raw_tx(&self, txid: &[u8; 32]) -> R<Vec<u8>> {
        self.src()?.raw_transaction(txid).map_err(s)
    }
    fn next_branch(&self) -> R<(u64, zbond_testnet::stake::BranchId)> {
        zbond_testnet::stake::next_branch(&self.src()?, &self.net).map_err(s)
    }
    fn send_raw(&self, raw: &[u8]) -> R<[u8; 32]> {
        match self.src()?.send_transaction(raw) {
            Ok(t) => Ok(t),
            Err(e) if e.to_string().contains("already exists in mempool") => {
                let tx = zbond_testnet::lwd::parse_tx(raw).map_err(s)?;
                Ok(*tx.txid().as_ref())
            }
            Err(e) => Err(s(e)),
        }
    }
}

/// А-57.3: two independent chain views (e.g. two gateways run by different people). A note, a payment or a payout
/// counts only if BOTH see it, so one lying lightwalletd (a gateway run by the counterparty) cannot show a deposit
/// that is not on chain. A lying view can only hide things (the deal waits), never invent them.
pub struct Checked {
    pub a: Box<dyn Chain>,
    pub b: Box<dyn Chain>,
}

fn note_key(n: &OwnedNote) -> ([u8; 32], u16, [u8; 32]) {
    (n.txid, n.action_idx, n.cmx)
}

impl Chain for Checked {
    fn net(&self) -> ZNet {
        self.a.net()
    }
    fn describe(&self) -> String {
        format!(
            "{}, checked against {}",
            self.a.describe(),
            self.b.describe()
        )
    }
    fn tip(&self) -> R<u64> {
        Ok(self.a.tip()?.min(self.b.tip()?))
    }
    fn own_view(&self, st: &EscrowSetup, min_conf: u64) -> R<(u64, u32, Vec<OwnedNote>)> {
        let (ta, ba, na) = self.a.own_view(st, min_conf)?;
        let (tb, bb, nb) = self.b.own_view(st, min_conf)?;
        if ba != bb {
            return Err(format!(
                "the two chain views disagree on the consensus branch ({ba:#x} / {bb:#x})"
            ));
        }
        let keys: BTreeSet<_> = nb.iter().map(note_key).collect();
        let notes = na
            .into_iter()
            .filter(|n| keys.contains(&note_key(n)))
            .collect();
        Ok((ta.min(tb), ba, notes))
    }
    fn prepare(
        &self,
        st: &EscrowSetup,
        o: ZO,
        min_conf: u64,
        arb: Option<&ze::ArbFee>,
    ) -> R<Prepared> {
        // every note the PCZT spends must be in both views (the co-signers re-check with their own `own_view`)
        let p = self.a.prepare(st, o, min_conf, arb)?;
        let (_, _, agreed) = self.own_view(st, min_conf)?;
        let keys: BTreeSet<_> = agreed.iter().map(note_key).collect();
        if p.notes.iter().any(|n| !keys.contains(&note_key(n))) {
            return Err("a note of the payout is not seen by the second chain view yet".into());
        }
        Ok(p)
    }
    fn status(&self, st: &EscrowSetup) -> R<Status> {
        let sa = self.a.status(st)?;
        let sb = self.b.status(st)?;
        let notes = sa
            .notes
            .into_iter()
            .filter_map(|mut n| {
                let m = sb
                    .notes
                    .iter()
                    .find(|m| note_key(&m.note) == note_key(&n.note))?;
                n.confirmations = n.confirmations.min(m.confirmations);
                n.spent |= m.spent;
                n.deposit_memo &= m.deposit_memo;
                n.collateral_memo &= m.collateral_memo;
                Some(n)
            })
            .collect();
        Ok(Status {
            tip: sa.tip.min(sb.tip),
            notes,
        })
    }
    fn buyer_paid(&self, st: &EscrowSetup, notes: &[OwnedNote]) -> R<u64> {
        Ok(self
            .a
            .buyer_paid(st, notes)?
            .min(self.b.buyer_paid(st, notes)?))
    }
    fn broadcast(&self, signed: Pczt) -> R<[u8; 32]> {
        self.a.broadcast(signed)
    }
    fn verify(
        &self,
        st: &EscrowSetup,
        txid: &[u8; 32],
        hint: Option<ZO>,
        arb: Option<&ze::ArbFee>,
    ) -> R<Option<Verified>> {
        match (
            self.a.verify(st, txid, hint, arb)?,
            self.b.verify(st, txid, hint, arb)?,
        ) {
            (Some(x), Some(y)) if x.outcome == y.outcome && x.payouts == y.payouts => Ok(Some(x)),
            (Some(_), Some(_)) => Err("the two chain views disagree on the payout".into()),
            _ => Ok(None),
        }
    }
    fn wallet_balance(&self, w: &MemberWallet) -> R<u64> {
        Ok(self.a.wallet_balance(w)?.min(self.b.wallet_balance(w)?))
    }
    fn wallet_send(
        &self,
        w: &MemberWallet,
        to: &orchard::Address,
        value: u64,
        memo: [u8; 512],
    ) -> R<[u8; 32]> {
        self.a.wallet_send(w, to, value, memo)
    }
    fn stake_pay(&self, w: &MemberWallet, h: [u8; 20], value: u64) -> R<[u8; 32]> {
        self.a.stake_pay(w, h, value)
    }
    /// The funding transaction counts only if both views return the same bytes.
    fn raw_tx(&self, txid: &[u8; 32]) -> R<Vec<u8>> {
        let x = self.a.raw_tx(txid)?;
        if self.b.raw_tx(txid)? != x {
            return Err("the two Zcash views return different transactions for this txid".into());
        }
        Ok(x)
    }
    fn next_branch(&self) -> R<(u64, zbond_testnet::stake::BranchId)> {
        let (ta, ba) = self.a.next_branch()?;
        let (tb, bb) = self.b.next_branch()?;
        if ba != bb {
            return Err("the two Zcash views are on different network upgrades".into());
        }
        Ok((ta.min(tb), ba))
    }
    fn send_raw(&self, raw: &[u8]) -> R<[u8; 32]> {
        self.a.send_raw(raw)
    }
}

// ------------------------------------------------------------------------------------------- engine state

/// The coordinator's signing session: nonces in memory only (inside `seat`), consumed by one round 2.
struct SignSess {
    setup_hash: [u8; 32],
    sighash: [u8; 32],
    outcome: MO,
    cosigner: u8,
    pczt: Vec<u8>,
    spends: Vec<SpendToSign>,
    my_comms: Vec<SigningCommitments>,
    seat: Option<SeatSession>,
}

#[derive(Default)]
struct Mem {
    /// DKG round-1 secret + my package (until part 2).
    r1: BTreeMap<String, (en::DkgSecret1, Vec<u8>)>,
    /// DKG round-2 secret (until part 3) and my outgoing round-2 packages (until sent).
    r2: BTreeMap<String, en::DkgSecret2>,
    r2_out: BTreeMap<String, BTreeMap<u8, Vec<u8>>>,
    sign: BTreeMap<String, SignSess>,
}

pub struct Engine {
    pub chain: Box<dyn Chain>,
    mem: Mutex<Mem>,
    cache: Mutex<BTreeMap<String, (Instant, Value)>>,
}

impl Engine {
    pub fn new(chain: Box<dyn Chain>) -> Engine {
        Engine {
            chain,
            mem: Mutex::new(Mem::default()),
            cache: Mutex::new(BTreeMap::new()),
        }
    }
}

/// Public per-escrow record in the zbondd home (`escrow/<deal>.rec.json`; no secrets). The share is
/// `escrow/<deal>.share.json` (0600), the setup `escrow/<deal>.setup.json`, the journal `escrow/escrow-journal`.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Rec {
    pub deal: String,
    pub seat: u8,
    /// Buyer, one button: the amount (zat) the Create window showed as "pays by itself". The pump pays exactly
    /// this into the safe once the setup is agreed and verified by this app; `None` once paid (or never asked).
    #[serde(default)]
    pub prepay: Option<u64>,
    /// Why the automatic payment is waiting (e.g. not enough money), for the page.
    #[serde(default)]
    pub prepay_err: Option<String>,
    #[serde(default)]
    pub title: String,
    /// Chat IDs (hex) of buyer, seller, arbiter, as far as known.
    pub ids: [String; 3],
    pub joined: bool,
    /// My invite (buyer) or the invite I joined (hex body).
    pub invite: Option<String>,
    pub my_ua: Option<String>,
    pub setup_hash: Option<String>,
    pub transcript: Option<String>,
    pub acked: bool,
    #[serde(default)]
    pub funding: Vec<String>,
    #[serde(default)]
    pub requested: Vec<String>,
    #[serde(default)]
    pub cosigned: Vec<String>,
    pub result: Option<(String, String)>,
    pub ruling: Option<String>,
    #[serde(default)]
    pub events: Vec<String>,
    /// А-60.1 sealed arbiter seat (D-84): the forum chain (hex `chain_id`) whose validators hold seat 3; `None` = an
    /// arbiter named at setup (D-83, only without a node).
    #[serde(default)]
    pub forum: Option<String>,
    /// Current attempt of the two-dealer DKG (an odd-ỹ group key starts the next one).
    #[serde(default)]
    pub seal_try: u64,
    /// Hash of the `EscrowSeal` body the window showed and the person approved; the pump posts exactly that body.
    #[serde(default)]
    pub seal_ok: Option<String>,
    /// Message ids of my posts on the forum chain (the own replay decides whether they landed).
    #[serde(default)]
    pub seal_msg: Option<String>,
    #[serde(default)]
    pub idreg_msg: Option<String>,
    /// Phase B (А-60.3): my dispute statement the window approved (`DisputeOpen` evidence = its hash) and the
    /// message id of my `DisputeOpen` on the forum chain.
    #[serde(default)]
    pub dispute_ok: Option<String>,
    #[serde(default)]
    pub dispute_msg: Option<String>,
    /// А-62 (9): the drawn arbiter erased its seat-3 share once the outcome was mined in its own Zcash view; it is
    /// never rebuilt from the releases again.
    #[serde(default)]
    pub seat3_erased: bool,
}

impl Rec {
    fn note(&mut self, e: impl Into<String>) {
        let e = e.into();
        if self.events.last() != Some(&e) {
            self.events.push(e);
        }
        let n = self.events.len();
        if n > 30 {
            self.events.drain(..n - 30);
        }
    }
}

fn dir(h: &Home) -> PathBuf {
    h.dir.join("escrow")
}
/// This deal has a safe record on this device.
pub(crate) fn has_rec(h: &Home, deal: &str) -> bool {
    rec_path(h, deal).exists()
}
fn rec_path(h: &Home, deal: &str) -> PathBuf {
    dir(h).join(format!("{deal}.rec.json"))
}
fn setup_path(h: &Home, deal: &str) -> PathBuf {
    dir(h).join(format!("{deal}.setup.json"))
}
fn share_path(h: &Home, deal: &str) -> PathBuf {
    dir(h).join(format!("{deal}.share.json"))
}
/// Files of one attempt of the two-dealer DKG (`zbond_testnet::sealed` layout; secrets 0600, removed after it).
fn sealed_dir(h: &Home, deal: &str, attempt: u64) -> PathBuf {
    dir(h)
        .join(format!("{deal}.sealed"))
        .join(format!("try-{attempt}"))
}
/// The seat's `EscrowSeal` body file written by `dkg_finish` (public).
fn seal_file(h: &Home, rec: &Rec) -> PathBuf {
    sealed_dir(h, &rec.deal, rec.seal_try)
        .join(format!("{}.escrow-seal.json", role_of(rec.seat).name()))
}
/// Overwrites a secret file in place, syncs, unlinks (best effort, as `zbond_testnet::sealed`, А-39.4).
fn wipe(p: &std::path::Path) {
    if let (Ok(m), Ok(mut f)) = (
        std::fs::metadata(p),
        std::fs::OpenOptions::new().write(true).open(p),
    ) {
        use std::io::Write;
        let _ = f
            .write_all(&vec![0u8; m.len() as usize])
            .and_then(|_| f.sync_all());
    }
    let _ = std::fs::remove_file(p);
}
/// Wipes every secret of a DKG attempt directory and removes it.
fn wipe_dir(d: &std::path::Path) {
    if let Ok(rd) = std::fs::read_dir(d) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.contains("secret") || n.contains("share") {
                wipe(&e.path());
            }
        }
    }
    let _ = std::fs::remove_dir_all(d);
}
fn journal_path(h: &Home) -> PathBuf {
    dir(h).join("escrow-journal")
}
/// The Zcash network this zbondd runs on, set once at start (`--zcash-network`): a mainnet wallet is a file of its own,
/// so switching the network never mixes testnet notes with real ZEC (same seed, other keys per network).
static MAINNET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
/// Is the escrow on the Zcash mainnet (set once at start)?
pub fn is_mainnet() -> bool {
    MAINNET.get() == Some(&true)
}

pub fn set_mainnet(main: bool) {
    let _ = MAINNET.set(main);
}
pub const WALLET_FILE_MAIN: &str = "zcash.wallet.main.json";
impl Daemon {
    /// Can a safe use the sealed arbiter seat here? Not on a mainnet wallet while the forum chain watches another
    /// network (then a deal names its arbiter: see the gate in `escrow_route`).
    pub fn sealed_ok(&self) -> bool {
        !is_mainnet() || self.forum_zc_network().as_deref() == Some("main")
    }

    /// The Zcash network the forum chain's validators watch (`/status` → `zc_mode.network`), if the node says.
    pub(crate) fn forum_zc_network(&self) -> Option<String> {
        let cfg = self.node?;
        let v = crate::node::fetch(&cfg, "/status").ok()?;
        v.get("zc_mode")?
            .get("network")?
            .as_str()
            .map(str::to_string)
    }
}
fn wallet_path(h: &Home) -> PathBuf {
    if MAINNET.get() == Some(&true) {
        h.dir.join(WALLET_FILE_MAIN)
    } else {
        h.dir.join(WALLET_FILE)
    }
}

fn load_rec(h: &Home, deal: &str) -> Option<Rec> {
    std::fs::read(rec_path(h, deal))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
}
fn save_rec(h: &Home, r: &Rec) -> R<()> {
    write_atomic(
        &rec_path(h, &r.deal),
        &serde_json::to_vec_pretty(r).unwrap(),
    )
}
/// The pump's own changes onto the record as it is on disk now. The pump works on a snapshot for seconds (proving,
/// lightwalletd, the forum node) while a console approval or an API call may save the same record: writing the
/// snapshot back whole would undo that. Only the fields the pump changed are applied; a list both sides appended to
/// (notes, `cosigned`) keeps the other writer's entries and gets the pump's new tail.
fn save_rec_merged(h: &Home, before: &Value, after: &Rec) -> R<()> {
    let a = serde_json::to_value(after).map_err(s)?;
    let Some(now) = load_rec(h, &after.deal) else {
        return save_rec(h, after);
    };
    let cur = merge_rec_json(before, &a, serde_json::to_value(&now).map_err(s)?);
    let rec: Rec = serde_json::from_value(cur).map_err(s)?;
    save_rec(h, &rec)
}

/// See [`save_rec_merged`]: `cur` (on disk now) with the fields that changed from `before` to `a`.
fn merge_rec_json(before: &Value, a: &Value, mut cur: Value) -> Value {
    if let (Some(b), Some(a), Some(c)) = (before.as_object(), a.as_object(), cur.as_object_mut()) {
        for (k, av) in a {
            let bv = b.get(k).unwrap_or(&Value::Null);
            if av == bv {
                continue;
            }
            let merged = match (bv, av, c.get(k)) {
                (Value::Array(bl), Value::Array(al), Some(Value::Array(cl)))
                    if cl != bl && al.starts_with(bl) && cl.starts_with(bl) =>
                {
                    let mut m = cl.clone();
                    m.extend(al[bl.len()..].iter().cloned());
                    Value::Array(m)
                }
                _ => av.clone(),
            };
            c.insert(k.clone(), merged);
        }
    }
    cur
}

fn all_recs(h: &Home) -> Vec<Rec> {
    let Ok(rd) = std::fs::read_dir(dir(h)) else {
        return vec![];
    };
    let mut v: Vec<Rec> = rd
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".rec.json"))
        .filter_map(|e| {
            std::fs::read(e.path())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
        })
        .collect();
    v.sort_by(|a: &Rec, b: &Rec| a.deal.cmp(&b.deal));
    v
}
fn load_setup(h: &Home, deal: &str) -> Option<EscrowSetup> {
    ze::load_setup(&setup_path(h, deal)).ok()
}
fn load_wallet(h: &Home) -> Option<MemberWallet> {
    MemberWallet::load(&wallet_path(h)).ok()
}

/// А-62 (4): how far the forum chain's Zcash height may be ahead of my own lightwalletd (a block in flight).
const ZC_TIP_MARGIN: u64 = 2;

/// Title of a link chat a party of a sealed case opened to me, the arbiter its replay drew (accepted by itself).
const SEALED_LINK: &str = "escrow link: sealed case";

fn link(deal: &str, side: u8) -> R<String> {
    Ok(hex::encode(em::link_deal(
        &zbond_chat::chain_id(),
        &hex32(deal)?,
        side,
    )))
}

/// The chat (deal id) between `me` and `peer` for escrow `deal`, and my DC-1 direction in it.
fn channel(deal: &str, me: u8, peer: u8) -> R<(String, u8)> {
    Ok(match (me, peer) {
        (1, 2) => (deal.to_string(), 0),
        (2, 1) => (deal.to_string(), 1),
        (1 | 2, 3) => (link(deal, me)?, 0),
        (3, 1 | 2) => (link(deal, peer)?, 1),
        _ => return Err("no channel".into()),
    })
}

fn others(me: u8) -> [u8; 2] {
    match me {
        1 => [2, 3],
        2 => [1, 3],
        _ => [1, 2],
    }
}

/// The seats I exchange escrow messages with: both others, or only the other party when seat 3 is sealed (А-60.1:
/// no arbiter takes part before a dispute and none is told about the deal) until my own forum replay shows the
/// arbiter the chain drew (`ids[2]`, А-60.3).
fn peers(rec: &Rec) -> Vec<u8> {
    if rec.forum.is_some() && rec.seat != em::SEAT_ARBITER && rec.ids[2].is_empty() {
        vec![3 - rec.seat]
    } else {
        others(rec.seat).to_vec()
    }
}

/// The seats of the setup: the invite, joins, DKG and acks (the drawn arbiter of a sealed escrow takes no part).
fn dkg_peers(rec: &Rec) -> Vec<u8> {
    if rec.forum.is_some() && rec.seat != em::SEAT_ARBITER {
        vec![3 - rec.seat]
    } else {
        others(rec.seat).to_vec()
    }
}

/// The arbiter's record of a sealed case (А-60.3): no invite, no DKG; the setup came from a party and the own replay.
fn arbiter_case(rec: &Rec) -> bool {
    rec.seat == em::SEAT_ARBITER && rec.forum.is_some()
}

fn send_to(h: &Home, deal: &str, me: u8, peer: u8, m: &EscMsg) -> R<()> {
    let (ch, _) = channel(deal, me, peer)?;
    let body = m.encode().map_err(|e| e.name().to_string())?;
    h.send(&ch, KIND_ESCROW, &body)
}

/// Arbiter requests waiting for me: an accepted chat whose buyer sent an escrow `Invite` naming me as the
/// arbiter, whose chat id is that invite's buyer link (`link_deal(.., 1)`), and that I have not taken yet.
/// Returns (invite, link chat id).
pub(crate) fn find_cases(h: &Home) -> Vec<(Invite, String)> {
    let me = h.me.id();
    let declined = h.declined();
    let mut out = vec![];
    for d in h
        .deals()
        .into_iter()
        .filter(|d| d.role == "seller" && !declined.contains(&d.deal))
    {
        for l in h
            .log(&d.deal)
            .into_iter()
            .filter(|l| l.kind == KIND_ESCROW && l.d == 0)
        {
            let Some(Ok(EscMsg::Invite(i))) = hex::decode(&l.raw).ok().map(|b| EscMsg::parse(&b))
            else {
                continue;
            };
            let dh = hex::encode(i.deal32);
            if i.arbiter_id != me
                || hex::encode(i.buyer_id) != d.peer
                || i.seller_id == me
                || i.buyer_id == i.seller_id
                || link(&dh, 1).ok().as_deref() != Some(d.deal.as_str())
                || load_rec(h, &dh).is_some()
            {
                continue;
            }
            out.push((i, d.deal.clone()));
            break;
        }
    }
    out
}

// ------------------------------------------------------------------------------------------- transcript

/// One escrow message seen in my chats: `from` → `to` (one of them is me).
#[derive(Clone, Debug)]
pub struct Line {
    pub from: u8,
    pub to: u8,
    pub msg: EscMsg,
}

/// Everything the escrow chats say, checked against the channel it came on.
#[derive(Default, Debug)]
pub struct View {
    pub lines: Vec<Line>,
    pub errors: Vec<String>,
}

impl View {
    fn sent(&self, me: u8, to: u8, f: impl Fn(&EscMsg) -> bool) -> bool {
        self.lines
            .iter()
            .any(|l| l.from == me && l.to == to && f(&l.msg))
    }
    fn from(&self, seat: u8) -> impl Iterator<Item = &EscMsg> {
        self.lines
            .iter()
            .filter(move |l| l.from == seat)
            .map(|l| &l.msg)
    }
    fn invite(&self) -> Option<(Invite, Vec<u8>, [u8; 32])> {
        self.lines.iter().find_map(|l| match &l.msg {
            EscMsg::Invite(i) if l.from == 1 => {
                let b = l.msg.encode().ok()?;
                let id = em::esc_id(&zbond_chat::chain_id(), &b);
                Some((i.clone(), b, id))
            }
            _ => None,
        })
    }
    fn join(&self, seat: u8, esc: &[u8; 32]) -> Option<&EscMsg> {
        self.from(seat)
            .find(|m| matches!(m, EscMsg::Join { esc_id, .. } if esc_id == esc))
    }
    /// Round-1 packages by seat for `esc` (first one per seat; a different second one is equivocation).
    fn r1(&self, esc: &[u8; 32]) -> (BTreeMap<u8, Vec<u8>>, Vec<u8>) {
        let mut out: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
        let mut eq = vec![];
        for l in &self.lines {
            if let EscMsg::DkgRound1 {
                esc_id,
                seat,
                package,
            } = &l.msg
            {
                if esc_id != esc {
                    continue;
                }
                match out.get(seat) {
                    Some(p) if p != package => eq.push(*seat),
                    Some(_) => {}
                    None => {
                        out.insert(*seat, package.clone());
                    }
                }
            }
        }
        (out, eq)
    }
    fn r2_in(&self, esc: &[u8; 32], me: u8) -> BTreeMap<u8, Vec<u8>> {
        let mut out = BTreeMap::new();
        for l in &self.lines {
            if let EscMsg::DkgRound2 {
                esc_id,
                from,
                to,
                package,
            } = &l.msg
            {
                if esc_id == esc && *to == me && l.from != me {
                    out.entry(*from).or_insert_with(|| package.clone());
                }
            }
        }
        out
    }
    fn acks(&self, esc: &[u8; 32]) -> BTreeMap<u8, ([u8; 32], [u8; 32])> {
        let mut out = BTreeMap::new();
        for l in &self.lines {
            if let EscMsg::SetupAck {
                esc_id,
                seat,
                setup_hash,
                transcript_hash,
            } = &l.msg
            {
                if esc_id == esc {
                    out.entry(*seat).or_insert((*setup_hash, *transcript_hash));
                }
            }
        }
        out
    }
    /// The first message `pick` accepts from `from` (a sealed-DKG step of one attempt); a different second one is
    /// equivocation.
    fn first_from<T: PartialEq>(
        &self,
        from: u8,
        what: &str,
        pick: impl Fn(&EscMsg) -> Option<T>,
    ) -> Result<Option<T>, String> {
        let mut out: Option<T> = None;
        for l in self.lines.iter().filter(|l| l.from == from) {
            if let Some(x) = pick(&l.msg) {
                match &out {
                    Some(p) if *p != x => {
                        return Err(format!(
                            "the {} sent two different {what} (equivocation) — escrow aborted",
                            seat_name(from)
                        ))
                    }
                    Some(_) => {}
                    None => out = Some(x),
                }
            }
        }
        Ok(out)
    }
    fn chunks(&self) -> Vec<&EscMsg> {
        self.lines
            .iter()
            .map(|l| &l.msg)
            .filter(|m| matches!(m, EscMsg::PcztChunk { .. }))
            .collect()
    }
}

/// The announced outcome of `deal`'s escrow (`release`, `refund`, `compensate:D`), for the deal list: my own result
/// if I sent the payout, else the first `Done` a peer sent. Not a chain check (the escrow card shows that).
pub fn announced_outcome(h: &Home, deal: &str) -> Option<String> {
    let rec = load_rec(h, deal)?;
    if let Some((o, _)) = &rec.result {
        return Some(o.clone());
    }
    collect(h, &rec).lines.iter().find_map(|l| match &l.msg {
        EscMsg::Done { outcome, .. } => Some(outcome.name()),
        _ => None,
    })
}

/// Reads the escrow messages of `rec`'s chats from my local (already verified, decrypted) DC-1 logs. A message is
/// attributed to the seat of the channel it came on; a message that names another seat is rejected.
pub fn collect(h: &Home, rec: &Rec) -> View {
    let mut v = View::default();
    let mut rows: Vec<(u64, Line)> = vec![];
    for peer in peers(rec) {
        let Ok((ch, my_d)) = channel(&rec.deal, rec.seat, peer) else {
            continue;
        };
        let k_root = h
            .session(&ch)
            .ok()
            .flatten()
            .map(|s| zeroize::Zeroizing::new(*s.k_root()));
        for l in h.log(&ch).into_iter().filter(|l| l.kind == KIND_ESCROW) {
            let (from, to) = if l.d == my_d {
                (rec.seat, peer)
            } else {
                (peer, rec.seat)
            };
            let msg = match hex::decode(&l.raw).ok().map(|b| EscMsg::parse(&b)) {
                Some(Ok(m)) => m,
                _ => {
                    v.errors.push(format!(
                        "malformed escrow message #{} from the {} (E_DC_ESCROW) — ignored",
                        l.i,
                        seat_name(from)
                    ));
                    continue;
                }
            };
            if msg.claimed_seat().is_some_and(|c| c != from) {
                v.errors.push(format!(
                    "the {} sent a {} claiming to be the {} — rejected",
                    seat_name(from),
                    msg.name(),
                    seat_name(msg.claimed_seat().unwrap())
                ));
                continue;
            }
            let mut msg = msg;
            if let EscMsg::DkgRound2 {
                esc_id,
                from: f,
                to: t,
                package,
            } = &mut msg
            {
                if *t != to {
                    v.errors.push(format!(
                        "DkgRound2 addressed to the {} arrived on the channel to the {} — rejected",
                        seat_name(*t),
                        seat_name(to)
                    ));
                    continue;
                }
                // Opened in memory only; the log keeps the sealed form (А-41).
                match k_root
                    .as_ref()
                    .map(|k| em::open_dkg2(k, esc_id, *f, *t, package))
                {
                    Some(Ok(pt)) => *package = pt.to_vec(),
                    _ => {
                        v.errors.push(format!(
                            "DkgRound2 #{} from the {} does not open under this chat's key (E_DC_AEAD) — ignored",
                            l.i,
                            seat_name(from)
                        ));
                        continue;
                    }
                }
            }
            if let EscMsg::SealShare {
                esc_id,
                attempt,
                from: f,
                to: t,
                share,
            } = &mut msg
            {
                if *t != to {
                    v.errors.push(format!(
                        "SealShare addressed to the {} arrived on the channel to the {} — rejected",
                        seat_name(*t),
                        seat_name(to)
                    ));
                    continue;
                }
                match k_root
                    .as_ref()
                    .map(|k| em::open_share(k, esc_id, *attempt, *f, *t, share))
                {
                    Some(Ok(pt)) => *share = pt.to_vec(),
                    _ => {
                        v.errors.push(format!(
                            "SealShare #{} from the {} does not open under this chat's key (E_DC_AEAD) — ignored",
                            l.i,
                            seat_name(from)
                        ));
                        continue;
                    }
                }
            }
            rows.push((l.time, Line { from, to, msg }));
        }
    }
    rows.sort_by_key(|(t, _)| *t);
    v.lines = rows.into_iter().map(|(_, l)| l).collect();
    v
}

/// Escrow messages that belong to this deal's setup (post-setup messages name `setup_hash`).
fn for_setup(m: &EscMsg, sh: &[u8; 32]) -> bool {
    match m {
        EscMsg::FundingNotice { setup_hash, .. }
        | EscMsg::PcztChunk { setup_hash, .. }
        | EscMsg::OutcomeRequest { setup_hash, .. }
        | EscMsg::Round1 { setup_hash, .. }
        | EscMsg::Round2 { setup_hash, .. }
        | EscMsg::Done { setup_hash, .. }
        | EscMsg::Dispute { setup_hash, .. }
        | EscMsg::Ruling { setup_hash, .. }
        | EscMsg::SealedRuling { setup_hash, .. } => setup_hash == sh,
        _ => false,
    }
}

/// The setup counts when I approved it and both other seats acked the same setup and transcript hash.
fn agreed(rec: &Rec, v: &View, esc: &[u8; 32]) -> Result<bool, String> {
    let (Some(sh), Some(tr)) = (&rec.setup_hash, &rec.transcript) else {
        return Ok(false);
    };
    let (sh, tr) = (hex32(sh)?, hex32(tr)?);
    let acks = v.acks(esc);
    for o in dkg_peers(rec) {
        if let Some((a, t)) = acks.get(&o) {
            if *a != sh || *t != tr {
                return Err(format!(
                    "the {} acked a DIFFERENT setup ({}) — equivocation or tampering in the DKG: do not deposit",
                    seat_name(o),
                    words(a)
                ));
            }
        }
    }
    Ok(rec.acked && dkg_peers(rec).iter().all(|o| acks.contains_key(o)))
}

/// A request addressed to me (`for_me`) or sent by me, with everything needed to act on it.
#[derive(Clone, Debug)]
pub struct Request {
    pub from: u8,
    pub to: u8,
    pub outcome: MO,
    pub basis: Basis,
    pub pczt_hash: [u8; 32],
    pub ruling_sig: Option<[u8; 64]>,
    pub r1_sighash: Option<[u8; 32]>,
    pub r1_comms: Option<Vec<Vec<u8>>>,
}

fn last_request(v: &View, sh: &[u8; 32]) -> Option<Request> {
    let (i, l) = v.lines.iter().enumerate().rev().find(
        |(_, l)| matches!(&l.msg, EscMsg::OutcomeRequest { setup_hash, .. } if setup_hash == sh),
    )?;
    let EscMsg::OutcomeRequest {
        outcome,
        pczt_hash,
        basis,
        ruling_sig,
        ..
    } = &l.msg
    else {
        return None;
    };
    let r1 = v.lines[i..].iter().find_map(|x| match &x.msg {
        EscMsg::Round1 {
            setup_hash,
            sighash,
            seat,
            commitments,
        } if setup_hash == sh && *seat == l.from && x.from == l.from => {
            Some((*sighash, commitments.clone()))
        }
        _ => None,
    });
    Some(Request {
        from: l.from,
        to: l.to,
        outcome: *outcome,
        basis: *basis,
        pczt_hash: *pczt_hash,
        ruling_sig: *ruling_sig,
        r1_sighash: r1.as_ref().map(|x| x.0),
        r1_comms: r1.map(|x| x.1),
    })
}

// ------------------------------------------------------------------------------------------- actions

/// Escrow steps that move no money and sign no ruling: they may skip the window in "ask: money" mode.
pub(crate) fn low_risk(e: &EscAction) -> bool {
    matches!(
        e,
        EscAction::NewWallet
            | EscAction::Join { .. }
            | EscAction::ConfirmSetup { .. }
            | EscAction::Seal { .. }
    )
}

#[derive(Clone, Debug)]
pub enum EscAction {
    NewWallet,
    /// Pay `zat` from the member wallet to the unified address `to` (Orchard receiver), e.g. to take money out.
    WalletSend {
        to: String,
        zat: u64,
    },
    /// Buyer: create the escrow for the accepted terms with this arbiter (all zero = sealed seat, with a node).
    /// `seen` = the invite bytes shown.
    Create {
        deal: String,
        arbiter: [u8; 32],
        /// D-85 seller collateral (zat), 0 = none.
        collateral: u64,
        /// А-103 one button: this approval also pays the amount into the safe by itself once it is ready.
        pay: bool,
        seen: Option<Vec<u8>>,
    },
    /// Arbiter: take a deal (adds the two link chats). `join` = (esc_id, amount_zat) of the buyer's invite the
    /// window showed: then the same approval also joins that safe (А-58.6).
    Arbitrate {
        deal: [u8; 32],
        buyer: [u8; 32],
        seller: [u8; 32],
        title: String,
        join: Option<([u8; 32], u64)>,
    },
    /// Seller / arbiter: join the invite `seen` (esc_id) and start the DKG.
    Join {
        deal: String,
        seen: Option<[u8; 32]>,
    },
    /// Approve the setup derived from the DKG (then the ack is sent).
    ConfirmSetup {
        deal: String,
        seen: Option<[u8; 32]>,
    },
    /// Buyer: pay the deal amount; seller (D-85): pay the collateral. `seen` = setup hash shown.
    Deposit {
        deal: String,
        seen: Option<[u8; 32]>,
    },
    /// Sealed seat (А-60.1): post my `EscrowSeal` (and `IdRegister` once) on the forum chain. `seen` = seal body hash.
    Seal {
        deal: String,
        seen: Option<[u8; 32]>,
    },
    /// Sealed seat, phase B (А-60.3): my dispute statement to the other party (and the drawn arbiter), and
    /// `DisputeOpen` on the forum chain unless it is open already. `seen` = hash of the statement (= the evidence).
    Dispute {
        deal: String,
        reason: String,
        seen: Option<[u8; 32]>,
    },
    /// Requester: build the PCZT, check it, FROST round 1. `seen` = (PCZT bytes, sighash).
    Outcome {
        deal: String,
        outcome: MO,
        seen: Option<(Vec<u8>, [u8; 32])>,
    },
    /// Beneficiary: co-sign the request whose PCZT is `pczt_hash`; `seen` = sighash shown.
    Cosign {
        deal: String,
        pczt_hash: [u8; 32],
        seen: Option<[u8; 32]>,
    },
    /// Arbiter (D-86): my fee in ‱ of a deal, paid to my wallet (`ArbRegister`).
    ArbRegister {
        fee: u64,
    },
    /// Arbiter (D-87): pay my stake to its P2SH, locked for `blocks` Zcash blocks. `seen` = (refund_after, script
    /// hash) the window showed.
    StakeDeposit {
        zat: u64,
        blocks: u64,
        seen: Option<(u64, [u8; 20])>,
    },
    /// Arbiter: take the stake back after `refund_after` (CLTV).
    StakeRefund,
    /// А-110: appeal the ruling of my deal (publishes the deal chat for the voters).
    Appeal {
        deal: String,
    },
    /// А-110: accept an arbiter whose stake covers `cover` ‱ of my deal (≥ 5 000).
    Cover {
        deal: String,
        cover: u64,
    },
}

/// The arbiter this deal's escrow names, if a signed `Dispute` was opened in it (by me or by the other party);
/// only then may a party show its copy of the deal chat to that arbiter (DC-1 §6, doc 18). `None` for the arbiter
/// itself, before setup, or without a dispute.
pub(crate) fn dispute_arbiter(h: &Home, deal: &str) -> Option<[u8; 32]> {
    let rec = load_rec(h, deal)?;
    if rec.seat == em::SEAT_ARBITER {
        return None;
    }
    let sh = hex32(rec.setup_hash.as_deref()?).ok()?;
    let arb = hex32(&rec.ids[2]).ok()?;
    let me = h.me.id();
    if arb == me || arb == [0u8; 32] {
        return None;
    }
    let v = collect(h, &rec);
    v.lines
        .iter()
        .any(|l| matches!(l.msg, EscMsg::Dispute { .. }) && for_setup(&l.msg, &sh))
        .then_some(arb)
}

/// The arbiter's side of [`dispute_arbiter`]: a signed `Dispute` of this deal's escrow exists (any seat).
pub(crate) fn dispute_seen(h: &Home, deal: &str) -> bool {
    let Some(rec) = load_rec(h, deal) else {
        return false;
    };
    let Some(sh) = rec.setup_hash.as_deref().and_then(|x| hex32(x).ok()) else {
        return false;
    };
    collect(h, &rec)
        .lines
        .iter()
        .any(|l| matches!(l.msg, EscMsg::Dispute { .. }) && for_setup(&l.msg, &sh))
}

/// One message of a disclosed deal chat, as the arbiter reads it.
fn transcript_line(deal32: &[u8; 32], kind: u64, body: &[u8]) -> Option<String> {
    use zbond_deal_chat::typed::{parse_terms_msg, TermsMsg};
    Some(match kind {
        zbond_chat::KIND_TEXT => safe_text(&String::from_utf8_lossy(body)).0,
        zbond_chat::KIND_TERMS => match parse_terms_msg(deal32, body) {
            Ok(TermsMsg::Terms(t)) => format!(
                "Offers the price: {} ZEC for “{}”",
                fmt_zec(t.amount_zat),
                safe_text(&t.description).0
            ),
            Ok(TermsMsg::Accept { .. }) => "Agrees to the price".into(),
            Err(_) => "[invalid terms message]".into(),
        },
        zbond_chat::KIND_REP => "[shares a verifiable deal history]".into(),
        _ => return None,
    })
}

fn deal_arg(b: &Value) -> R<String> {
    Ok(hex::encode(hex32(
        b.get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?,
    )?))
}

impl Daemon {
    fn eng(&self) -> R<&Engine> {
        self.esc.as_ref().ok_or_else(|| {
            "escrow: start zbondd with --zcash-lightwalletd HOST:PORT --zcash-network regtest"
                .to_string()
        })
    }

    /// `/api/escrow*`, `/api/wallet*`.
    pub(crate) fn escrow_api(
        &self,
        method: &str,
        path: &str,
        body: &Value,
        query: &str,
    ) -> R<Value> {
        let q = |k: &str| {
            query.split('&').find_map(|kv| {
                kv.split_once('=')
                    .filter(|(a, _)| *a == k)
                    .map(|(_, v)| v.to_string())
            })
        };
        // A sealed arbiter seat, arbiter stakes and appeals are watched by the forum chain's validators on the forum
        // chain's own Zcash network: real ZEC put into a sealed safe that the validators cannot see could never be paid
        // out. A deal with a named arbiter is the three people's FROST 2-of-3 alone and needs no forum chain, so on a
        // mainnet wallet it runs (capped, D-100); only the forum-chain parts wait for a forum chain that watches mainnet.
        if MAINNET.get() == Some(&true)
            && method == "POST"
            && self.forum_zc_network().as_deref() != Some("main")
        {
            const CHAIN_ONLY: [&str; 8] = [
                "/api/escrow/seal",
                "/api/escrow/stake",
                "/api/escrow/stake-refund",
                "/api/escrow/arb-register",
                "/api/escrow/appeal",
                "/api/escrow/cover",
                "/api/escrow/sealed-case",
                "/api/escrow/verify-ruling",
            ];
            let named = ["arbiter", "arbiter_nick"].iter().any(|k| {
                body.get(*k)
                    .and_then(Value::as_str)
                    .is_some_and(|x| !x.trim().is_empty())
            });
            if CHAIN_ONLY.contains(&path) {
                return Err("on mainnet this needs a forum network whose validators watch the Zcash mainnet (this one watches the testnet): a sealed arbiter seat, arbiter stakes and appeals are testnet-only for now. Deals with a named arbiter work on mainnet".into());
            }
            if path == "/api/escrow/create" && !named {
                return Err("on mainnet, name the arbiter you both agreed on: an arbiter drawn by lot is watched by the forum chain, which watches the testnet".into());
            }
        }
        match (method, path) {
            ("GET", "/api/escrow") => self.escrow_view(&q("deal").unwrap_or_default()),
            ("GET", "/api/wallet") => self.wallet_view(),
            ("POST", "/api/wallet/new") => self.enqueue(Action::Escrow(EscAction::NewWallet)),
            ("POST", "/api/wallet/send") => {
                let to = body
                    .get("to")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let zat = body.get("zat").and_then(Value::as_u64).unwrap_or(0);
                if to.is_empty() || to.len() > 1024 || zat == 0 {
                    return Err("send: an address and an amount above zero".into());
                }
                self.enqueue(Action::Escrow(EscAction::WalletSend { to, zat }))
            }
            ("GET", "/api/escrow/stake") => self.stake_view(),
            // D-104: what stands behind a new sealed deal on this forum chain (the page shows it before the window)
            ("GET", "/api/escrow/cover") => Ok(match self.forum_stake()? {
                Some((fee_max, best)) => {
                    json!({ "staked": true, "fee_max_bp": fee_max, "best_zat": best, "best": fmt_zec(best) })
                }
                None => json!({ "staked": false, "best_zat": 0, "best": "0" }),
            }),
            ("POST", "/api/escrow/arb-register") => {
                let fee = body
                    .get("fee_bp")
                    .and_then(Value::as_u64)
                    .ok_or("missing fee_bp")?;
                self.enqueue(Action::Escrow(EscAction::ArbRegister { fee }))
            }
            ("POST", "/api/escrow/stake") => {
                let zat = body
                    .get("zat")
                    .and_then(Value::as_u64)
                    .ok_or("missing zat")?;
                let blocks = body
                    .get("blocks")
                    .and_then(Value::as_u64)
                    .ok_or("missing blocks")?;
                self.enqueue(Action::Escrow(EscAction::StakeDeposit {
                    zat,
                    blocks,
                    seen: None,
                }))
            }
            ("POST", "/api/escrow/stake-refund") => {
                self.enqueue(Action::Escrow(EscAction::StakeRefund))
            }
            ("POST", "/api/escrow/appeal") => {
                let deal = body
                    .get("deal")
                    .and_then(Value::as_str)
                    .ok_or("missing deal")?
                    .to_string();
                self.enqueue(Action::Escrow(EscAction::Appeal { deal }))
            }
            ("POST", "/api/escrow/cover") => {
                let deal = body
                    .get("deal")
                    .and_then(Value::as_str)
                    .ok_or("missing deal")?
                    .to_string();
                let cover = body
                    .get("cover")
                    .and_then(Value::as_u64)
                    .ok_or("missing cover")?;
                self.enqueue(Action::Escrow(EscAction::Cover { deal, cover }))
            }
            ("POST", "/api/escrow/create") => {
                // А-60.1: with a forum node the arbiter seat is sealed (no arbiter named); without one, name it
                let named = ["arbiter", "arbiter_nick"].iter().any(|k| {
                    body.get(*k)
                        .and_then(Value::as_str)
                        .is_some_and(|x| !x.is_empty())
                });
                let arbiter = if self.forum().is_some() && !named {
                    [0u8; 32]
                } else {
                    self.who(
                        body,
                        "arbiter",
                        "arbiter_nick",
                        "who is the arbiter? (nick or ID)",
                    )?
                };
                let collateral = match body.get("collateral_zat") {
                    None | Some(Value::Null) => 0,
                    Some(v) => v
                        .as_u64()
                        .filter(|c| *c <= em::MAX_ZAT)
                        .ok_or("collateral_zat: a whole number of zatoshi")?,
                };
                self.enqueue(Action::Escrow(EscAction::Create {
                    deal: deal_arg(body)?,
                    arbiter,
                    collateral,
                    pay: body.get("pay").and_then(Value::as_bool).unwrap_or(false),
                    seen: None,
                }))
            }
            ("POST", "/api/escrow/arbitrate") => {
                let g = |k: &str| {
                    hex32(
                        body.get(k)
                            .and_then(Value::as_str)
                            .ok_or(format!("missing {k}"))?,
                    )
                };
                let title = body
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .chars()
                    .take(200)
                    .collect();
                self.enqueue(Action::Escrow(EscAction::Arbitrate {
                    deal: g("deal")?,
                    buyer: self.who(
                        body,
                        "buyer",
                        "buyer_nick",
                        "who is the buyer? (nick or ID)",
                    )?,
                    seller: self.who(
                        body,
                        "seller",
                        "seller_nick",
                        "who is the seller? (nick or ID)",
                    )?,
                    title,
                    join: None,
                }))
            }
            ("GET", "/api/escrow/cases") => self.cases(),
            ("POST", "/api/escrow/case-decline") => self.case_decline(body),
            ("POST", "/api/escrow/disclose") => {
                let deal = deal_arg(body)?;
                let arb = {
                    let h = self.home.lock().unwrap();
                    dispute_arbiter(&h, &deal).ok_or("no dispute in this deal's safe")?
                };
                self.enqueue(Action::Disclose {
                    deal,
                    juror: arb,
                    seen: None,
                })
            }
            ("GET", "/api/escrow/appeal-case") => {
                self.appeal_case_view(&hex32(&q("setup").unwrap_or_default())?)
            }
            ("GET", "/api/escrow/transcript") => {
                self.transcript(&hex::encode(hex32(&q("deal").unwrap_or_default())?))
            }
            ("POST", "/api/escrow/case-accept") => {
                let l = body
                    .get("link")
                    .and_then(Value::as_str)
                    .ok_or("missing link")?
                    .to_string();
                let (inv, _) = {
                    let h = self.home.lock().unwrap();
                    find_cases(&h)
                        .into_iter()
                        .find(|(_, x)| *x == l)
                        .ok_or("no arbiter request in this chat")?
                };
                let title = {
                    let h = self.home.lock().unwrap();
                    let n = |id: &[u8; 32]| {
                        h.nick_of(id)
                            .map(|n| format!("@{n}"))
                            .unwrap_or_else(|| "?".into())
                    };
                    format!("Arbiter: {} ↔ {}", n(&inv.buyer_id), n(&inv.seller_id))
                };
                // The request carries the buyer's invite: one window takes the case and joins the safe.
                let id = em::esc_id(
                    &zbond_chat::chain_id(),
                    &EscMsg::Invite(inv.clone())
                        .encode()
                        .map_err(|_| "bad invite".to_string())?,
                );
                self.enqueue(Action::Escrow(EscAction::Arbitrate {
                    deal: inv.deal32,
                    buyer: inv.buyer_id,
                    seller: inv.seller_id,
                    title,
                    join: Some((id, inv.amount_zat)),
                }))
            }
            ("POST", "/api/escrow/join") => self.enqueue(Action::Escrow(EscAction::Join {
                deal: deal_arg(body)?,
                seen: None,
            })),
            ("POST", "/api/escrow/confirm-setup") => {
                self.enqueue(Action::Escrow(EscAction::ConfirmSetup {
                    deal: deal_arg(body)?,
                    seen: None,
                }))
            }
            ("POST", "/api/escrow/deposit") => self.enqueue(Action::Escrow(EscAction::Deposit {
                deal: deal_arg(body)?,
                seen: None,
            })),
            ("POST", "/api/escrow/seal") => self.enqueue(Action::Escrow(EscAction::Seal {
                deal: deal_arg(body)?,
                seen: None,
            })),
            ("POST", "/api/escrow/outcome") => {
                let o = body
                    .get("outcome")
                    .and_then(Value::as_str)
                    .and_then(MO::parse)
                    .ok_or("outcome must be release, refund or compensate:<damage zat>")?;
                self.enqueue(Action::Escrow(EscAction::Outcome {
                    deal: deal_arg(body)?,
                    outcome: o,
                    seen: None,
                }))
            }
            ("POST", "/api/escrow/cosign") => {
                let ph = hex32(
                    body.get("pczt_hash")
                        .and_then(Value::as_str)
                        .ok_or("missing pczt_hash")?,
                )?;
                self.enqueue(Action::Escrow(EscAction::Cosign {
                    deal: deal_arg(body)?,
                    pczt_hash: ph,
                    seen: None,
                }))
            }
            ("POST", "/api/escrow/dispute") => {
                let deal = deal_arg(body)?;
                let reason = body.get("reason").and_then(Value::as_str).unwrap_or("");
                let sealed = {
                    let h = self.home.lock().unwrap();
                    load_rec(&h, &deal).is_some_and(|r| r.forum.is_some())
                };
                if sealed {
                    // А-60.3: a chain post signed by my ID: approved in the window
                    if reason.len() > em::MAX_REASON {
                        return Err("reason: at most 500 bytes".into());
                    }
                    self.enqueue(Action::Escrow(EscAction::Dispute {
                        deal,
                        reason: reason.to_string(),
                        seen: None,
                    }))
                } else {
                    self.dispute(&deal, reason)
                }
            }
            ("POST", "/api/escrow/sealed-case") => self.import_case(body),
            ("POST", "/api/escrow/verify-ruling") => self.verify_ruling(body),
            _ => Err("no such escrow API".into()),
        }
    }

    /// Which escrow record a chat belongs to: the deal itself, or a link chat of one.
    fn resolve(&self, h: &Home, deal: &str) -> R<Rec> {
        let deal = hex::encode(hex32(deal)?);
        if let Some(r) = load_rec(h, &deal) {
            return Ok(r);
        }
        for r in all_recs(h) {
            if link(&r.deal, 1)? == deal || link(&r.deal, 2)? == deal {
                return Ok(r);
            }
        }
        // a buyer/seller deal without an escrow record yet
        let d = h.deal(&deal)?;
        let me = hex::encode(h.me.id());
        let mut ids = [String::new(), String::new(), String::new()];
        let seat = d.my_role() + 1;
        ids[(seat - 1) as usize] = me;
        ids[(2 - seat) as usize] = d.peer.clone();
        Ok(Rec {
            deal,
            seat,
            title: d.title,
            ids,
            ..Default::default()
        })
    }

    /// `link` info for `/api/deals`: is this chat an escrow link, and of which deal.
    pub(crate) fn link_info(&self, h: &Home, deal: &str) -> Value {
        for r in all_recs(h) {
            for side in [1u8, 2] {
                if link(&r.deal, side).ok().as_deref() == Some(deal) {
                    return json!({ "main": r.deal, "side": seat_name(side), "arbiter": r.seat == 3, "title": safe_text(&r.title).0 });
                }
            }
        }
        Value::Null
    }

    fn wallet_view(&self) -> R<Value> {
        let e = self.eng()?;
        let w = {
            let h = self.home.lock().unwrap();
            load_wallet(&h)
        };
        // А-58.2: the wallet is made the first time the app asks for it (no button, no window): making a key
        // moves no money, and every payment from it still needs the window
        let w = match w {
            Some(w) => w,
            None => {
                let tip = e.chain.tip()?;
                let h = self.home.lock().unwrap();
                if let Some(w) = load_wallet(&h) {
                    w
                } else if wallet_path(&h).exists() {
                    return Err("the wallet file exists but does not load".into());
                } else {
                    let w = MemberWallet::from_seed(e.chain.net(), &h.money_seed()?, tip);
                    w.save(&wallet_path(&h)).map_err(s)?;
                    w
                }
            }
        };
        let ua = w.ua().map_err(s)?;
        let key = format!("wallet:{ua}");
        if let Some(v) = self.cached(&key) {
            return Ok(v);
        }
        let bal = e.chain.wallet_balance(&w);
        let v = json!({ "exists": true, "network": e.chain.net().name(), "chain": e.chain.describe(), "ua": ua, "ua_short": short_ua(&ua),
                        "birthday": w.birthday, "balance_zat": bal.as_ref().ok(), "balance": bal.as_ref().ok().map(|b| fmt_zec(*b)),
                        "error": bal.err() });
        self.cache_put(&key, &v);
        Ok(v)
    }

    fn cached(&self, key: &str) -> Option<Value> {
        let e = self.esc.as_ref()?;
        let c = e.cache.lock().unwrap();
        c.get(key)
            .filter(|(t, _)| t.elapsed() < STATUS_TTL)
            .map(|(_, v)| v.clone())
    }
    fn cache_put(&self, key: &str, v: &Value) {
        if let Some(e) = &self.esc {
            e.cache
                .lock()
                .unwrap()
                .insert(key.to_string(), (Instant::now(), v.clone()));
        }
    }
    fn cache_clear(&self) {
        if let Some(e) = &self.esc {
            e.cache.lock().unwrap().clear();
        }
    }

    /// `seen`: number of escrow messages in the deal's chats; a new one (a FundingNotice, a Done) invalidates the cache.
    fn chain_status(&self, setup: &EscrowSetup, sh: &[u8; 32], seen: usize) -> Value {
        let key = format!("status:{}:{seen}", hex::encode(sh));
        if let Some(v) = self.cached(&key) {
            return v;
        }
        let Ok(e) = self.eng() else {
            return Value::Null;
        };
        let v = match e.chain.status(setup) {
            Ok(st) => {
                let notes: Vec<Value> = st
                    .notes
                    .iter()
                    .map(|n| json!({ "txid": zbond_testnet::txid_display(&n.note.txid), "height": n.note.height, "value": fmt_zec(n.note.value()),
                                     "value_zat": n.note.value(), "confirmations": n.confirmations, "spent": n.spent, "deposit_memo": n.deposit_memo }))
                    .collect();
                let paid: u64 = st
                    .notes
                    .iter()
                    .filter(|n| n.deposit_memo && !n.spent && n.confirmations >= MIN_CONF)
                    .map(|n| n.note.value())
                    .sum();
                json!({ "tip": st.tip, "notes": notes, "unspent_zat": st.unspent(MIN_CONF), "unspent": fmt_zec(st.unspent(MIN_CONF)),
                        "deposited": fmt_zec(st.deposited()), "spent": !st.notes.is_empty() && st.notes.iter().all(|n| n.spent),
                        "paid_zat": paid, "collateral_zat": st.collateral_unspent(MIN_CONF), "collateral": fmt_zec(st.collateral_unspent(MIN_CONF)) })
            }
            Err(err) => json!({ "error": err }),
        };
        self.cache_put(&key, &v);
        v
    }

    /// `GET /api/escrow/cases`: buyers asking me to be the arbiter (read-only).
    pub(crate) fn cases(&self) -> R<Value> {
        let h = self.home.lock().unwrap();
        let n = |id: &[u8; 32]| h.nick_of(id);
        let v: Vec<Value> = find_cases(&h)
            .into_iter()
            .map(|(i, l)| {
                json!({
                    "link": l,
                    "deal": hex::encode(i.deal32),
                    "buyer": hex::encode(i.buyer_id),
                    "seller": hex::encode(i.seller_id),
                    "buyer_nick": n(&i.buyer_id),
                    "seller_nick": n(&i.seller_id),
                    "amount_zat": i.amount_zat,
                    "amount": fmt_zec(i.amount_zat),
                })
            })
            .collect();
        Ok(json!({ "cases": v }))
    }

    /// `GET /api/escrow/transcript?deal=` (arbiter): the deal chat as each party disclosed it, verified and merged
    /// (DC-1 §6.4–6.5). Two copies that disagree are reported, not merged.
    pub(crate) fn transcript(&self, deal: &str) -> R<Value> {
        let h = self.home.lock().unwrap();
        let rec = load_rec(&h, deal).ok_or("no escrow for this deal")?;
        if rec.seat != em::SEAT_ARBITER {
            return Err("only the arbiter reads a disclosed chat".into());
        }
        let deal32 = hex32(&rec.deal)?;
        let parties = [hex32(&rec.ids[0])?, hex32(&rec.ids[1])?];
        let rep = match h.juror(&deal32, parties) {
            Ok(r) => r,
            Err(_) => {
                return Ok(
                    json!({ "shared_by": [], "messages": [], "conflict": false, "rejected": 0 }),
                )
            }
        };
        let mut by: Vec<&str> = rep
            .opened
            .iter()
            .map(|o| if o.1 == 0 { "buyer" } else { "seller" })
            .collect();
        by.sort();
        by.dedup();
        let mut all: Vec<_> = rep
            .merged
            .as_ref()
            .map(|t| t.messages.iter().flatten().collect())
            .unwrap_or_default();
        all.sort_by_key(|m| (m.time, m.d, m.i));
        // the proposer's own acceptance of its offer says nothing to a reader: shown once, as the offer
        let mut offered_by: Option<u8> = None;
        let mut msgs: Vec<(u64, u8, u64, String)> = vec![];
        for m in all {
            if m.kind == zbond_chat::KIND_TERMS {
                use zbond_deal_chat::typed::{parse_terms_msg, TermsMsg};
                match parse_terms_msg(&deal32, &m.body) {
                    Ok(TermsMsg::Terms(_)) => offered_by = Some(m.d),
                    Ok(TermsMsg::Accept { .. }) if offered_by == Some(m.d) => continue,
                    _ => {}
                }
            }
            if let Some(x) = transcript_line(&deal32, m.kind, &m.body) {
                msgs.push((m.time, m.d, m.i, x));
            }
        }
        let messages: Vec<Value> = msgs
            .into_iter()
            .map(|(time, d, i, text)| {
                json!({ "from": if d == 0 { "buyer" } else { "seller" }, "time": time, "i": i, "text": text })
            })
            .collect();
        Ok(json!({
            "shared_by": by, "messages": messages,
            "conflict": rep.equivocation.is_some(), "rejected": rep.rejected.len(),
        }))
    }

    /// `POST /api/escrow/case-decline {link}`: say no to being the arbiter. Local only: nothing is sent, the
    /// buyer sees no answer and picks someone else; the case and its chat disappear from my lists.
    pub(crate) fn case_decline(&self, b: &Value) -> R<Value> {
        let l1 = b
            .get("link")
            .and_then(Value::as_str)
            .ok_or("missing link")?;
        let h = self.home.lock().unwrap();
        let (inv, _) = find_cases(&h)
            .into_iter()
            .find(|(_, l)| l == l1)
            .ok_or("no such case")?;
        h.hide_deal(l1)?;
        // the seller's link chat to me for the same safe (opened when the seller joins): hidden as well
        h.hide_deal(&link(&hex::encode(inv.deal32), 2)?)?;
        Ok(json!({ "declined": l1 }))
    }

    /// `GET /api/escrow?deal=`: everything the escrow panel shows, computed here (read-only).
    pub(crate) fn escrow_view(&self, deal: &str) -> R<Value> {
        let e = self.eng()?;
        let (rec, v, setup, has_wallet, has_share, nicks) = {
            let h = self.home.lock().unwrap();
            let rec = self.resolve(&h, deal)?;
            let v = collect(&h, &rec);
            let setup = load_setup(&h, &rec.deal);
            (
                rec.clone(),
                v,
                setup,
                load_wallet(&h).is_some(),
                share_path(&h, &rec.deal).exists(),
                h.current_profiles(),
            )
        };
        // Lock order is `mem` before `home` (escrow_pump, exec_request): never take `mem` while holding `home`, or a
        // view and the pump deadlock each other (seen on a live walk: every API call then answered "busy").
        let sign_wait = self
            .esc
            .as_ref()
            .and_then(|e| e.mem.lock().ok().map(|m| m.sign.contains_key(&rec.deal)))
            .unwrap_or(false);
        let me = rec.seat;
        let mut errors = v.errors.clone();
        let invite = v.invite();
        let esc = invite.as_ref().map(|x| x.2);
        let inv_json = invite.as_ref().map(|(i, _, id)| {
            json!({ "esc_id": hex::encode(id), "fp": words(id), "amount": fmt_zec(i.amount_zat), "amount_zat": i.amount_zat,
                    "fee_cap_zat": i.fee_cap, "terms_fp": words(&i.terms_hash), "arbiter": hex::encode(i.arbiter_id),
                    "arbiter_nick": nicks.get(&i.arbiter_id).map(|x| x.0.nick.clone()),
                    "buyer_ua": i.buyer_ua, "birthday": i.birthday, "network": i.network,
                    "collateral_zat": i.collateral_zat, "collateral": fmt_zec(i.collateral_zat) })
        });
        let (r1, eq) = esc.map(|x| v.r1(&x)).unwrap_or_default();
        for s_ in eq {
            errors.push(format!(
                "the {} sent two different DKG round-1 packages (equivocation) — escrow aborted",
                seat_name(s_)
            ));
        }
        let joined: Vec<&str> = (1..=3u8)
            .filter(|s_| {
                *s_ == 1 && invite.is_some() || esc.is_some_and(|x| v.join(*s_, &x).is_some())
            })
            .map(seat_name)
            .collect();
        let acks = esc.map(|x| v.acks(&x)).unwrap_or_default();
        let is_agreed = match esc.map(|x| agreed(&rec, &v, &x)) {
            _ if arbiter_case(&rec) => setup.is_some(),
            Some(Ok(b)) => b,
            Some(Err(m)) => {
                errors.push(m);
                false
            }
            None => false,
        };
        let sh = rec.setup_hash.as_deref().and_then(|x| hex32(x).ok());
        let setup_json = setup.as_ref().map(|st| {
            json!({ "hash": rec.setup_hash, "fp": sh.map(|x| words(&x)), "escrow_ua": st.escrow_ua, "escrow_ua_short": short_ua(&st.escrow_ua),
                    "amount": fmt_zec(st.amount), "amount_zat": st.amount, "fee_cap_zat": st.fee_cap, "buyer_ua": st.buyer_ua,
                    "seller_ua": st.seller_ua, "birthday": st.birthday, "group_vk": hex::encode(st.group_vk),
                    "deposit_memo_fp": st.deposit_memo_hash().ok().map(|x| words(&x)),
                    "collateral_zat": st.collateral, "collateral": fmt_zec(st.collateral),
                    "collateral_memo_fp": (st.collateral > 0).then(|| st.collateral_memo_hash().ok().map(|x| words(&x))).flatten() })
        });
        let chain = match (&setup, sh) {
            (Some(st), Some(h_)) if is_agreed => self.chain_status(st, &h_, v.lines.len()),
            _ => Value::Null,
        };
        let msgs: Vec<&EscMsg> = sh
            .map(|h_| {
                v.lines
                    .iter()
                    .map(|l| &l.msg)
                    .filter(|m| for_setup(m, &h_))
                    .collect()
            })
            .unwrap_or_default();
        let disputes: Vec<Value> = msgs
            .iter()
            .filter_map(|m| match m {
                EscMsg::Dispute { seat, reason, .. } => {
                    Some(json!({ "by": seat_name(*seat), "reason": safe_text(reason).0 }))
                }
                _ => None,
            })
            .fold(vec![], |mut acc, d| {
                // one dispute travels to both other seats: show it once
                if !acc.contains(&d) {
                    acc.push(d);
                }
                acc
            });
        let ruling = msgs.iter().rev().find_map(|m| match m {
            EscMsg::Ruling { outcome, .. } | EscMsg::SealedRuling { outcome, .. } => {
                Some(outcome.name())
            }
            _ => None,
        });
        let done = v.lines.iter().rev().find_map(|l| match &l.msg {
            EscMsg::Done {
                setup_hash,
                outcome,
                txid,
            } if Some(*setup_hash) == sh => Some((*outcome, *txid, l.from)),
            _ => None,
        });
        let mut result = Value::Null;
        let mut final_phase = None;
        if let (Some((o, txid, by)), Some(st)) = (done, &setup) {
            let key = format!("verify:{}", hex::encode(txid));
            let ver = self.cached(&key).unwrap_or_else(|| {
                let r = match self.verify_any(st, &txid, Some(zo(o))) {
                    Ok(Some(x)) => {
                        // А-56: one receipt per payout output: opens that output only, for a third party
                        let net = e.chain.net();
                        let flag = if net == ZNet::Test { String::new() } else { format!(" --network {}", net.name()) };
                        let receipts: Vec<Value> = x.payouts.iter().zip(&x.receipts).map(|((act, who, val), ock)| json!({
                            "action": act, "to": who.trim_end_matches(" UA"), "value": fmt_zec(*val), "value_zat": val,
                            "cmd": format!("zbond-testnet{flag} receipt --txid {} --action {act} --ock {} --zat {val}", zbond_testnet::txid_display(&txid), hex::encode(ock)),
                        })).collect();
                        json!({ "mined": true, "height": x.height, "outcome": zo_name(x.outcome), "value": fmt_zec(x.value), "value_zat": x.value, "receipts": receipts })
                    }
                    Ok(None) => json!({ "mined": false }),
                    Err(err) => json!({ "mined": false, "error": err }),
                };
                self.cache_put(&key, &r);
                r
            });
            if ver["mined"] == json!(true) {
                if ver["outcome"] != json!(o.name()) {
                    errors.push(
                        "the announced outcome differs from the transaction found on chain".into(),
                    );
                } else {
                    final_phase = Some(match o {
                        MO::Release => "RELEASED",
                        MO::Refund => "REFUNDED",
                        MO::Compensate(_) => "COMPENSATED",
                    });
                }
            }
            result = json!({ "outcome": o.name(), "txid": zbond_testnet::txid_display(&txid), "by": seat_name(by), "chain": ver });
        }
        let req = sh.and_then(|h_| last_request(&v, &h_));
        let req_json = req.as_ref().map(|r| {
            let answered = r.r1_sighash.is_some_and(|sg| {
                v.lines.iter().any(|l| matches!(&l.msg, EscMsg::Round2 { sighash, seat, .. } if *sighash == sg && *seat == r.to))
            });
            json!({ "from": seat_name(r.from), "to": seat_name(r.to), "outcome": r.outcome.name(), "pczt_hash": hex::encode(r.pczt_hash),
                    "basis": match r.basis { Basis::ConfirmReceipt => "buyer confirms receipt", Basis::AgreeRefund => "seller agrees to refund", Basis::Ruling => "arbiter's ruling" },
                    "sighash_fp": r.r1_sighash.map(|x| words(&x)), "for_me": r.to == me, "mine": r.from == me, "answered": answered,
                    "i_cosigned": r.r1_sighash.is_some_and(|x| rec.cosigned.contains(&hex::encode(x))) })
        });
        let unspent = chain["unspent_zat"].as_u64().unwrap_or(0);
        let amount = setup.as_ref().map(|x| x.amount).unwrap_or(0);
        // D-85: with a seller collateral the escrow is funded once the collateral AND the buyer's own payment are in
        let collateral = setup.as_ref().map(|x| x.collateral).unwrap_or(0);
        let coll_in = chain["collateral_zat"].as_u64().unwrap_or(0) >= collateral;
        let paid_in = collateral == 0 || chain["paid_zat"].as_u64().unwrap_or(0) >= amount;
        let funded = is_agreed
            && amount > 0
            && unspent >= amount.saturating_add(collateral)
            && coll_in
            && paid_in;
        let aborted = errors
            .iter()
            .any(|x| x.contains("aborted") || x.contains("DIFFERENT setup"));
        let phase = if let Some(p) = final_phase {
            p
        } else if aborted {
            "FAILED"
        } else if invite.is_none() && !arbiter_case(&rec) {
            "NONE"
        } else if !is_agreed {
            "SETUP"
        } else if done.is_some() || req.as_ref().is_some_and(|r| r.r1_sighash.is_some()) && funded {
            "SIGNING"
        } else if funded {
            "FUNDED"
        } else {
            "FUNDING"
        };
        let pending_request = req
            .as_ref()
            .filter(|r| done.is_none() && r.r1_sighash.is_some());
        // a party has shown its copy of the deal chat to the arbiter (it may share again to add new messages)
        // А-60.1: the sealed seat as my own replay of the forum chain shows it (the UI shows the progress)
        let sealed = rec.forum.is_some();
        let seal_view = match (&setup, is_agreed && sealed) {
            (Some(st), true) => Some(self.seal_view(st)),
            _ => None,
        };
        let gate_ok = !sealed
            || seal_view
                .as_ref()
                .is_some_and(|x| x.as_ref().is_ok_and(|x| x.gate.is_none()));
        let forum_json = sealed.then(|| {
            let mut j = json!({ "chain_id": rec.forum, "dkg_attempt": rec.seal_try, "seal_approved": rec.seal_ok.is_some(),
                                "seal_msg": rec.seal_msg, "id_register_msg": rec.idreg_msg, "node": self.forum().map(|f| f.authority()) });
            match &seal_view {
                Some(Ok(x)) => {
                    let dealer = (me as usize).saturating_sub(1).min(1);
                    for (k, val) in [
                        ("height", json!(x.height)), ("t_seal", json!(x.t_seal)), ("validators", json!(x.validators)),
                        ("acks", json!(x.acks.len())), ("acks_seats", json!(x.acks)), ("naks", json!(x.naks)),
                        ("acks_needed", json!(x.need)), ("my_seal_on_chain", json!(x.seals[dealer])),
                        ("peer_seal_on_chain", json!(x.seals[1 - dealer])), ("opened", json!(x.opened)),
                        ("deposit_allowed", json!(x.gate.is_none())), ("wait", json!(x.gate)),
                        // А-60.3: dispute → lottery → releases, from the own replay
                        ("dispute_open", json!(x.dispute.is_some())),
                        ("dispute_by", json!(x.dispute.map(|d| seat_name(d.0 as u8)))),
                        ("dispute_height", json!(x.dispute.map(|d| d.1))),
                        ("beacon_z", json!(x.beacon.map(|b| b.0))), ("beacon_votes", json!(x.beacon.map(|b| b.1))),
                        ("arbiter", json!(x.arbiter.map(|a| hex::encode(a.0)))),
                        ("arbiter_is_me", json!(me == 3 && x.arbiter.is_some_and(|a| hex::encode(a.0) == rec.ids[2]))),
                        ("assigned_height", json!(x.arbiter.map(|a| a.1))),
                        ("releases", json!(x.releases.len())), ("releases_seats", json!(x.releases)),
                        ("releases_needed", json!(x.t_seal)), ("done_on_chain", json!(x.done)),
                        ("seat3_share", json!(me == 3 && has_share)),
                        ("my_dispute_approved", json!(rec.dispute_ok.is_some())), ("dispute_msg", json!(rec.dispute_msg)),
                    ] {
                        j[k] = val;
                    }
                }
                Some(Err(e)) => j["error"] = json!(e),
                None => {}
            }
            // А-110: appeal and stake cover of this case, from my own replay
            if let Some(Ok(sh)) = setup.as_ref().map(|st| st.setup_hash()) {
                j["appeal"] = self.appeal_view(&sh);
            }
            j
        });
        let shared = me != 3 && !disputes.is_empty() && {
            let h = self.home.lock().unwrap();
            hex32(&rec.ids[2]).is_ok_and(|a| h.disclosed(&rec.deal, &a))
        };
        let can = json!({
            "disclose": me != 3 && !disputes.is_empty() && done.is_none() && (!sealed || !rec.ids[2].is_empty()),
            "wallet": !has_wallet && me != 3,
            "create": me == 1 && invite.is_none() && has_wallet,
            "join": invite.is_some() && !rec.joined && me != 1 && (me == 3 || has_wallet),
            "confirm_setup": has_share && !rec.acked && setup.is_some(),
            // А-103: no pay button once I paid (it is on its way) or while my approved payment goes out by itself
            "deposit": me == 1 && is_agreed && gate_ok && !funded && done.is_none() && coll_in && (collateral == 0 || !paid_in)
                && rec.funding.is_empty() && rec.prepay.is_none(),
            "deposit_collateral": me == 2 && is_agreed && gate_ok && collateral > 0 && !coll_in && done.is_none() && rec.funding.is_empty(),
            "seal": sealed && is_agreed && rec.seal_ok.is_none() && me != 3,
            "wait_collateral": me == 1 && is_agreed && !coll_in && done.is_none(),
            "release": me == 1 && phase == "FUNDED" && pending_request.is_none(),
            "agree_refund": me == 2 && phase == "FUNDED" && pending_request.is_none(),
            // each side states its case once: the one who opens the dispute, then the other side's answer
            "dispute": me != 3 && is_agreed && done.is_none() && !disputes.iter().any(|d| d["by"] == seat_name(me))
                && (!sealed || rec.dispute_ok.is_none() && seal_view.as_ref().is_some_and(|x| x.as_ref().is_ok_and(|x| x.opened.is_some() && !x.done))),
            "rule": me == 3 && phase == "FUNDED" && !disputes.is_empty() && pending_request.is_none() && has_share,
            "cosign": pending_request.is_some_and(|r| r.to == me && !r.r1_sighash.is_some_and(|x| rec.cosigned.contains(&hex::encode(x)))),
        });
        Ok(json!({
            "available": true, "network": e.chain.net().name(), "chain_src": e.chain.describe(),
            "deal": rec.deal, "seat": me, "role": seat_name(me), "title": safe_text(&rec.title).0, "phase": phase, "prepay": rec.prepay.map(fmt_zec), "prepay_err": rec.prepay_err, "paid_tx": rec.funding.first(),
            "ids": { "buyer": rec.ids[0], "seller": rec.ids[1], "arbiter": rec.ids[2] },
            "joined_me": rec.joined, "invite": inv_json,
            "dkg": { "joined": joined, "round1": r1.keys().map(|x| seat_name(*x)).collect::<Vec<_>>(), "share": has_share,
                     "acks": acks.keys().map(|x| seat_name(*x)).collect::<Vec<_>>(), "my_ack": rec.acked },
            "setup": setup_json, "agreed": is_agreed, "chain": chain, "funded": funded,
            "funding": rec.funding, "request": req_json, "signing_session": sign_wait, "result": result,
            "sealed": sealed, "forum": forum_json,
            "disputes": disputes, "shared": shared, "ruling": ruling.or(rec.ruling.clone()), "errors": errors, "events": rec.events, "can": can,
        }))
    }

    fn dispute(&self, deal: &str, reason: &str) -> R<Value> {
        if reason.len() > em::MAX_REASON {
            return Err("reason: at most 500 bytes".into());
        }
        let h = self.home.lock().unwrap();
        let rec = load_rec(&h, deal).ok_or("no escrow for this deal")?;
        if rec.seat == 3 {
            return Err("only the buyer or the seller opens a dispute".into());
        }
        if rec.forum.is_some() {
            return Err("a sealed escrow's dispute is approved in the zbondd window".into());
        }
        let sh = hex32(rec.setup_hash.as_deref().ok_or("no escrow setup yet")?)?;
        let m = EscMsg::Dispute {
            setup_hash: sh,
            seat: rec.seat,
            reason: reason.to_string(),
        };
        for o in others(rec.seat) {
            send_to(&h, deal, rec.seat, o, &m)?;
        }
        Ok(json!({ "ok": true }))
    }

    // ------------------------------------------------------------------------------------- pump (on sync)

    /// Runs the automatic, non-signing protocol steps of every escrow: distribute the invite and joins, the DKG
    /// rounds (secrets in memory), part 3 (share saved 0600), acks after approval, and the coordinator's final round 2
    /// + aggregation + broadcast of an outcome that was approved in this console. Returns events for the UI.
    pub(crate) fn escrow_pump(&self) -> Vec<Value> {
        let Some(eng) = &self.esc else { return vec![] };
        let mut ev = vec![];
        self.arbiter_intake(&mut ev);
        self.stake_pump();
        let mut mem = eng.mem.lock().unwrap();
        let recs = {
            let h = self.home.lock().unwrap();
            all_recs(&h)
        };
        for mut rec in recs {
            let before = serde_json::to_value(&rec).unwrap_or(Value::Null);
            if let Err(e) = self.pump_one(eng, &mut mem, &mut rec, &mut ev) {
                rec.note(format!("error: {e}"));
            }
            if serde_json::to_value(&rec).unwrap_or(Value::Null) != before {
                let h = self.home.lock().unwrap();
                let _ = save_rec_merged(&h, &before, &rec);
                self.cache_clear();
            }
        }
        drop(mem);
        self.prepay_pump(&mut ev);
        // А-58.3: the beneficiary co-signs by itself. The request reaches it only with a valid basis (the buyer's
        // receipt, the seller's refund, the arbiter's signed ruling), the PCZT must pay exactly the formula to its own
        // address, and the journal refuses a second sighash: the same checks the window ran, minus a click that
        // could only delay money coming TO this person. A failed check leaves the request for the window.
        let deals: Vec<String> = {
            let h = self.home.lock().unwrap();
            all_recs(&h)
                .into_iter()
                .filter(|r| r.seat != em::SEAT_ARBITER)
                .map(|r| r.deal)
                .collect()
        };
        for deal in deals {
            match self.auto_cosign(&deal) {
                Ok(Some(msg)) => {
                    ev.push(json!({ "type": "escrow_cosigned", "deal": deal, "result": msg }))
                }
                Ok(None) => {}
                Err(e) => {
                    let h = self.home.lock().unwrap();
                    if let Some(mut rec) = load_rec(&h, &deal) {
                        rec.note(format!(
                            "automatic co-sign refused: {e} (use the button to review it)"
                        ));
                        let _ = save_rec(&h, &rec);
                    }
                }
            }
        }
        ev
    }

    /// See `escrow_pump`: `Ok(None)` when there is nothing for me to co-sign (or I tried this sighash already).
    /// One button (А-103): the buyer approved "pay N ZEC safely" in the Create window. Once the setup exists and is
    /// agreed, the payment runs the same checks as the Deposit window (agreed setup, gate, plan) and pays only if the
    /// amount is exactly the approved one. Nothing is asked again: the person already approved this payment.
    fn prepay_pump(&self, ev: &mut Vec<Value>) {
        let todo: Vec<(String, u64)> = {
            let h = self.home.lock().unwrap();
            all_recs(&h)
                .into_iter()
                .filter(|r| {
                    r.seat == 1 && r.funding.is_empty() && load_setup(&h, &r.deal).is_some()
                })
                .filter_map(|r| r.prepay.map(|v| (r.deal, v)))
                .collect()
        };
        for (deal, approved) in todo {
            let mut a = EscAction::Deposit {
                deal: deal.clone(),
                seen: None,
            };
            let res = self.escrow_display(&mut a).and_then(|_| {
                let EscAction::Deposit { seen, .. } = &a else {
                    unreachable!()
                };
                let e = self.eng()?;
                let setup = {
                    let h = self.home.lock().unwrap();
                    load_setup(&h, &deal).ok_or("no setup")?
                };
                let (value, _, _, _) = deposit_plan(e, &setup, 1)?;
                if value != approved {
                    return Err(format!(
                        "the safe asks {} ZEC, you approved {} ZEC: pay with the button instead",
                        fmt_zec(value),
                        fmt_zec(approved)
                    ));
                }
                let _ = seen;
                self.escrow_execute(&a)
            });
            let h = self.home.lock().unwrap();
            let Some(mut rec) = load_rec(&h, &deal) else {
                continue;
            };
            match res {
                Ok(msg) => {
                    rec.prepay = None;
                    rec.prepay_err = None;
                    rec.note(format!(
                        "paid by itself (approved when the safe was created): {msg}"
                    ));
                    ev.push(json!({ "type": "escrow_paid", "deal": deal, "result": msg }));
                }
                // not agreed yet / chain not ready: just wait; a reason a person can act on is shown
                Err(e) if e.contains("not agreed") || e.contains("no setup") => {}
                Err(e) => {
                    if rec.prepay_err.as_deref() != Some(e.as_str()) {
                        rec.prepay_err = Some(e);
                    } else {
                        continue;
                    }
                }
            }
            let _ = save_rec(&h, &rec);
            self.cache_clear();
        }
    }

    fn auto_cosign(&self, deal: &str) -> R<Option<String>> {
        let Ok((rec, setup, v, _)) = self.signing_ctx(deal) else {
            return Ok(None);
        };
        let sh = setup.setup_hash().map_err(s)?;
        let Some(req) = last_request(&v, &sh) else {
            return Ok(None);
        };
        let Some(sg) = req.r1_sighash else {
            return Ok(None);
        };
        let tried = format!("auto:{}", hex::encode(sg));
        if req.to != rec.seat
            || rec.cosigned.contains(&hex::encode(sg))
            || rec.cosigned.contains(&tried)
            || v.lines
                .iter()
                .any(|l| matches!(&l.msg, EscMsg::Done { setup_hash, .. } if *setup_hash == sh))
        {
            return Ok(None);
        }
        {
            // one automatic attempt per sighash; after a refusal the person decides in the window
            let h = self.home.lock().unwrap();
            let mut r = load_rec(&h, deal).ok_or("no escrow")?;
            r.cosigned.push(tried);
            save_rec(&h, &r)?;
        }
        let mut a = EscAction::Cosign {
            deal: deal.to_string(),
            pczt_hash: req.pczt_hash,
            seen: None,
        };
        self.escrow_display(&mut a)?;
        self.escrow_execute(&a).map(Some)
    }

    fn pump_one(&self, eng: &Engine, mem: &mut Mem, rec: &mut Rec, ev: &mut Vec<Value>) -> R<()> {
        let me = rec.seat;
        let deal = rec.deal.clone();
        let h = self.home.lock().unwrap();
        let v = collect(&h, rec);
        if arbiter_case(rec) {
            if rec.seat3_erased {
                return Ok(());
            }
            // А-60.3: the drawn arbiter of a sealed escrow: seat 3 from the validators' releases, then signing
            if let Err(e) = self.pump_reconstruct(&h, rec) {
                rec.note(format!("forum chain: {e}"));
            }
            drop(h);
            self.pump_finish(eng, mem, rec, &v, ev)?;
            return self.erase_seat3_when_mined(eng, rec, &v);
        }
        // 1. invite (buyer) and joins (seller, arbiter) reach both others
        if !rec.joined {
            return Ok(());
        }
        let inv_bytes = hex::decode(rec.invite.as_deref().ok_or("no invite")?).map_err(s)?;
        let esc = em::esc_id(&zbond_chat::chain_id(), &inv_bytes);
        let invite = EscMsg::parse(&inv_bytes).map_err(|e| e.name().to_string())?;
        let to = dkg_peers(rec);
        for &o in &to {
            if me == 1 && !v.sent(me, o, |m| matches!(m, EscMsg::Invite(_))) {
                let _ = send_to(&h, &deal, me, o, &invite);
            }
        }
        if me != 1 {
            let join = match me {
                2 => EscMsg::Join {
                    esc_id: esc,
                    seat: 2,
                    payout_ua: rec.my_ua.clone(),
                    ruling_key: None,
                },
                _ => EscMsg::Join {
                    esc_id: esc,
                    seat: 3,
                    payout_ua: None,
                    ruling_key: Some(self.ruling_key(&h)?.verifying_key().to_bytes()),
                },
            };
            for &o in &to {
                if !v.sent(me, o, |m| matches!(m, EscMsg::Join { .. })) {
                    let _ = send_to(&h, &deal, me, o, &join);
                }
            }
        }
        let has_share = share_path(&h, &deal).exists();
        if rec.forum.is_some() {
            // А-60.1: two-dealer DKG (seat 3 sealed); then acks, then my seal after the window approved it
            let EscMsg::Invite(inv) = &invite else {
                return Err("not an invite".into());
            };
            if !has_share {
                self.pump_sealed(&h, rec, &v, esc, inv, ev)?;
            }
            self.send_ack(&h, rec, &v, esc)?;
            if agreed(rec, &v, &esc)? {
                if let Err(e) = self.pump_seal(&h, rec) {
                    rec.note(format!("forum chain: {e}"));
                }
                // А-60.3: my DisputeOpen, then the case to the arbiter the chain draws
                if let Err(e) = self.pump_dispute(&h, rec) {
                    rec.note(format!("forum chain: {e}"));
                }
                if let Err(e) = self.pump_case(&h, rec, &v) {
                    rec.note(format!("arbiter: {e}"));
                }
            }
            drop(h);
            return self.pump_finish(eng, mem, rec, &v, ev);
        }
        let (r1, eq) = v.r1(&esc);
        if !eq.is_empty() {
            return Err(format!(
                "{} equivocated in DKG round 1 — escrow aborted",
                seat_name(eq[0])
            ));
        }
        // 2. DKG part 1 (once; secret in memory)
        if !has_share
            && !r1.contains_key(&me)
            && !mem.r1.contains_key(&deal)
            && !mem.r2.contains_key(&deal)
        {
            let (sec, pkg) = en::dkg_part1(me).map_err(s)?;
            mem.r1.insert(deal.clone(), (sec, pkg));
            rec.note("DKG round 1: my package generated (secret kept in memory)");
        }
        if let Some((_, pkg)) = mem.r1.get(&deal) {
            let m = EscMsg::DkgRound1 {
                esc_id: esc,
                seat: me,
                package: pkg.clone(),
            };
            for o in others(me) {
                if !v.sent(me, o, |x| matches!(x, EscMsg::DkgRound1 { .. })) {
                    let _ = send_to(&h, &deal, me, o, &m);
                }
            }
        } else if !has_share && r1.contains_key(&me) && !mem.r2.contains_key(&deal) {
            return Err("DKG interrupted (zbondd restarted between rounds; DKG secrets are memory-only): start a new escrow".into());
        }
        // 3. part 2 when all three round-1 packages and both joins are in
        let joins_ok =
            (me == 2 || v.join(2, &esc).is_some()) && (me == 3 || v.join(3, &esc).is_some());
        if mem.r1.contains_key(&deal) && (1..=3).all(|x| x == me || r1.contains_key(&x)) && joins_ok
        {
            let (sec, _) = mem.r1.remove(&deal).expect("checked");
            let oth: BTreeMap<u8, Vec<u8>> = r1
                .iter()
                .filter(|(k, _)| **k != me)
                .map(|(k, p)| (*k, p.clone()))
                .collect();
            let (s2, out) = en::dkg_part2(sec, &oth).map_err(|e| {
                format!("DKG part 2 refused a peer's round-1 package: {e} — escrow aborted")
            })?;
            mem.r2.insert(deal.clone(), s2);
            mem.r2_out.insert(deal.clone(), out);
            rec.note("DKG round 2: proofs of knowledge verified; one secret package per peer");
        }
        if let Some(out) = mem.r2_out.get(&deal) {
            let mut all = true;
            for (to, pkg) in out {
                if !v.sent(me, *to, |x| matches!(x, EscMsg::DkgRound2 { .. })) {
                    // Sealed under the k_root of the session it travels in (А-41): a juror who is shown
                    // this chat after a dispute gets message keys only and cannot read the package.
                    let Some(k_root) = channel(&deal, me, *to)
                        .ok()
                        .and_then(|(ch, _)| h.session(&ch).ok().flatten())
                        .map(|s| zeroize::Zeroizing::new(*s.k_root()))
                    else {
                        all = false;
                        continue;
                    };
                    let m = EscMsg::DkgRound2 {
                        esc_id: esc,
                        from: me,
                        to: *to,
                        package: em::seal_dkg2(&k_root, &esc, me, *to, pkg),
                    };
                    all &= send_to(&h, &deal, me, *to, &m).is_ok();
                }
            }
            if all {
                mem.r2_out.remove(&deal);
            }
        }
        // 4. part 3 → my share, the setup
        let r2_in = v.r2_in(&esc, me);
        if let (Some(s2), true) = (mem.r2.get(&deal), r2_in.len() == 2) {
            let oth: BTreeMap<u8, Vec<u8>> = r1
                .iter()
                .filter(|(k, _)| **k != me)
                .map(|(k, p)| (*k, p.clone()))
                .collect();
            let res = en::dkg_part3(s2, &oth, &r2_in);
            mem.r2.remove(&deal);
            let (kp, pkp) = res.map_err(|e| format!("DKG part 3: {e} — a peer's share does not match its commitment; escrow aborted"))?;
            let transcript = em::dkg_transcript(&esc, [&r1[&1], &r1[&2], &r1[&3]]);
            let setup = self.derive_setup(&v, &esc, &invite, pkp, &transcript, me, &kp)?;
            let sh = setup.setup_hash().map_err(s)?;
            std::fs::create_dir_all(dir(&h)).map_err(s)?;
            en::write_share(&share_path(&h, &deal), &setup, role_of(me), &kp).map_err(s)?;
            write_atomic(
                &setup_path(&h, &deal),
                serde_json::to_string_pretty(&setup.to_json().map_err(s)?)
                    .unwrap()
                    .as_bytes(),
            )?;
            rec.setup_hash = Some(hex::encode(sh));
            rec.transcript = Some(hex::encode(transcript));
            // А-58.1: no manual "confirm the safe". The amount, collateral and parties were approved in the window
            // at create/join; the setup is re-derived and checked here; the three acks carry setup_hash and any
            // difference aborts (А-42.7). The ack goes out by itself.
            rec.acked = true;
            rec.note(format!(
                "DKG done: my share (participant {me}) saved 0600; setup {} checked, ack sent",
                words(&sh)
            ));
            ev.push(json!({ "type": "escrow_setup", "deal": deal }));
        }
        // 5. ack after approval
        self.send_ack(&h, rec, &v, esc)?;
        drop(h);
        self.pump_finish(eng, mem, rec, &v, ev)
    }

    /// My `SetupAck` (once my setup is derived and approved) to the seats I talk to.
    fn send_ack(&self, h: &Home, rec: &Rec, v: &View, esc: [u8; 32]) -> R<()> {
        if rec.acked {
            if let (Some(sh), Some(tr)) = (&rec.setup_hash, &rec.transcript) {
                let m = EscMsg::SetupAck {
                    esc_id: esc,
                    seat: rec.seat,
                    setup_hash: hex32(sh)?,
                    transcript_hash: hex32(tr)?,
                };
                for o in dkg_peers(rec) {
                    if !v.sent(rec.seat, o, |x| matches!(x, EscMsg::SetupAck { .. })) {
                        let _ = send_to(h, &rec.deal, rec.seat, o, &m);
                    }
                }
            }
        }
        Ok(())
    }

    /// 6. coordinator: the beneficiary answered → my round 2, aggregate, broadcast.
    fn pump_finish(
        &self,
        eng: &Engine,
        mem: &mut Mem,
        rec: &mut Rec,
        v: &View,
        ev: &mut Vec<Value>,
    ) -> R<()> {
        let (me, deal) = (rec.seat, rec.deal.clone());
        if let Some(sess) = mem.sign.get(&deal) {
            type Pick = fn(&EscMsg) -> Option<(&[u8; 32], u8, &Vec<Vec<u8>>)>;
            let answer = |want: Pick| {
                v.lines
                    .iter()
                    .filter(|l| l.from == sess.cosigner)
                    .find_map(|l| {
                        want(&l.msg)
                            .filter(|(sg, seat, _)| **sg == sess.sighash && *seat == sess.cosigner)
                            .map(|x| x.2.clone())
                    })
            };
            let c1 = answer(|m| match m {
                EscMsg::Round1 {
                    sighash,
                    seat,
                    commitments,
                    ..
                } => Some((sighash, *seat, commitments)),
                _ => None,
            });
            let c2 = answer(|m| match m {
                EscMsg::Round2 {
                    sighash,
                    seat,
                    shares,
                    ..
                } => Some((sighash, *seat, shares)),
                _ => None,
            });
            for l in &v.lines {
                if let EscMsg::Round1 {
                    sighash,
                    seat,
                    setup_hash,
                    ..
                } = &l.msg
                {
                    if l.from == sess.cosigner
                        && *setup_hash == sess.setup_hash
                        && *sighash != sess.sighash
                        && *seat == sess.cosigner
                    {
                        rec.note(format!(
                            "ignored the {}'s Round1 for another sighash {}",
                            seat_name(*seat),
                            words(sighash)
                        ));
                    }
                }
            }
            if let (Some(c1), Some(c2)) = (c1, c2) {
                let mut sess = mem.sign.remove(&deal).expect("present");
                let setup = {
                    let h = self.home.lock().unwrap();
                    load_setup(&h, &deal).ok_or("setup missing")?
                };
                let r = finish(eng, &setup, me, &mut sess, &c1, &c2);
                match r {
                    Ok(txid) => {
                        let o = sess.outcome;
                        rec.result = Some((o.name(), hex::encode(txid)));
                        rec.note(format!(
                            "{} signed (FROST 2-of-3 under rk) and broadcast: tx {}",
                            o.name(),
                            zbond_testnet::txid_display(&txid)
                        ));
                        let h = self.home.lock().unwrap();
                        let m = EscMsg::Done {
                            setup_hash: sess.setup_hash,
                            outcome: o,
                            txid,
                        };
                        for x in peers(rec) {
                            let _ = send_to(&h, &deal, me, x, &m);
                        }
                        ev.push(json!({ "type": "escrow_broadcast", "deal": deal, "txid": zbond_testnet::txid_display(&txid) }));
                    }
                    Err(e) => {
                        return Err(format!(
                            "finishing the {} failed: {e} (nonces consumed; request again)",
                            sess.outcome.name()
                        ))
                    }
                }
            }
        }
        Ok(())
    }

    fn ruling_key(&self, h: &Home) -> R<ed25519_dalek::SigningKey> {
        let seed = hex32(&std::fs::read_to_string(h.dir.join("seed")).map_err(s)?)?;
        Ok(en::arbiter_key_from_seed(&seed))
    }

    #[allow(clippy::too_many_arguments)]
    fn derive_setup(
        &self,
        v: &View,
        esc: &[u8; 32],
        invite: &EscMsg,
        pkp: zbond_testnet::zcash_frost::PublicKeyPackage,
        transcript: &[u8; 32],
        me: u8,
        kp: &KeyPackage,
    ) -> R<EscrowSetup> {
        let EscMsg::Invite(i) = invite else {
            return Err("not an invite".into());
        };
        let seller_ua = match v.join(2, esc) {
            Some(EscMsg::Join {
                payout_ua: Some(u), ..
            }) => u.clone(),
            _ => return Err("no seller join".into()),
        };
        let arbiter_key = match v.join(3, esc) {
            Some(EscMsg::Join {
                ruling_key: Some(k),
                ..
            }) => *k,
            _ => return Err("no arbiter join".into()),
        };
        let net = self.eng()?.chain.net();
        if net.name() != i.network {
            return Err(format!(
                "invite is for {}, this zbondd runs {}",
                i.network,
                net.name()
            ));
        }
        let p = SetupParams {
            deal32: i.deal32,
            terms_hash: i.terms_hash,
            amount: i.amount_zat,
            // D-85: the seller's collateral named in the invite (0 = none); bound in the canonical setup
            collateral: i.collateral_zat,
            fee_cap: i.fee_cap,
            // D-86: the cap the buyer's invite names (0 = no arbiter fee; only a sealed escrow on a staked chain)
            arb_fee_cap: i.arb_fee_cap,
            birthday: i.birthday,
            seller_ua,
            buyer_ua: i.buyer_ua.clone(),
            arbiter_id: arbiter_key,
        };
        en::setup_from_dkg(net, p, pkp, transcript, Some((role_of(me), kp))).map_err(s)
    }

    // ------------------------------------------------------------------------------------- console (§5)

    /// Canonical rendering of an escrow action for the trusted window; fills `seen`.
    pub(crate) fn escrow_display(&self, a: &mut EscAction) -> R<String> {
        let e = self.eng()?;
        if matches!(
            a,
            EscAction::ArbRegister { .. } | EscAction::StakeDeposit { .. } | EscAction::StakeRefund
        ) {
            return self.stake_display(e, a);
        }
        if matches!(a, EscAction::Appeal { .. } | EscAction::Cover { .. }) {
            return self.appeal_display(e, a);
        }
        match a {
            EscAction::ArbRegister { .. }
            | EscAction::StakeDeposit { .. }
            | EscAction::StakeRefund
            | EscAction::Appeal { .. }
            | EscAction::Cover { .. } => unreachable!("stake and appeal actions are handled above"),
            EscAction::WalletSend { to, zat } => {
                let net = e.chain.net();
                zbond_testnet::treasury::decode_orchard_ua(&net, to).map_err(|x| {
                    format!(
                        "not a Zcash {} unified address with an Orchard receiver: {x}",
                        net.name()
                    )
                })?;
                let w = load_wallet(&self.home.lock().unwrap()).ok_or("no wallet yet")?;
                let bal = e.chain.wallet_balance(&w)?;
                if bal < *zat {
                    return Err(format!("not enough in the wallet: {} ZEC there, {} ZEC asked (plus the network fee)", zec(bal), zec(*zat)));
                }
                Ok(format!(
                    "SEND ZEC FROM MY WALLET{}\n  amount    {} ZEC (plus the network fee, from the same wallet)\n  to        {to}\n  network   {}\n  chain     {}\n  CHECK THE ADDRESS: a payment cannot be taken back",
                    if net == ZNet::Main { " — REAL MONEY (MAINNET)" } else { "" },
                    zec(*zat),
                    net.name(),
                    e.chain.describe()
                ))
            }
            EscAction::NewWallet => {
                let h = self.home.lock().unwrap();
                if load_wallet(&h).is_some() || wallet_path(&h).exists() {
                    return Err("a wallet already exists in this zbondd home".into());
                }
                Ok(format!(
                    "CREATE ZCASH MEMBER WALLET ({})\n  owner     {}\n  file      {} (secret spending key, 0600, never overwritten)\n  chain     {}\n  used for  escrow deposit (buyer) and payout / refund address",
                    e.chain.net().name(),
                    hex::encode(h.me.id()),
                    wallet_path(&h).display(),
                    e.chain.describe()
                ))
            }
            EscAction::Create {
                deal,
                arbiter,
                collateral,
                pay,
                seen,
            } => {
                let pay_line = if *pay {
                    "  PAYS BY ITSELF {AMT} ZEC from your wallet go into the safe once the seller joins and your app has checked\n             the safe's address: no second window\n"
                } else {
                    ""
                };
                let collateral = *collateral;
                let tip = e.chain.tip()?;
                // А-60.1: with a forum node the arbiter seat is sealed to its validators (no arbiter named)
                let forum = self.forum_for_create()?;
                if forum.is_none() && *arbiter == [0u8; 32] {
                    return Err(
                        "who is the arbiter? (without a forum node the parties name one)".into(),
                    );
                }
                let h = self.home.lock().unwrap();
                let d = h.deal(deal)?;
                if d.role != "buyer" {
                    return Err("only the buyer creates the escrow".into());
                }
                if load_rec(&h, deal).is_some() {
                    return Err("an escrow already exists for this deal".into());
                }
                let (st, _) = h.terms(deal)?;
                let Some((th, t, _, _)) = &st.current else {
                    return Err("no current terms".into());
                };
                if !st.both_accepted() {
                    return Err("both sides must accept the current terms first".into());
                }
                let w = load_wallet(&h).ok_or("create your Zcash wallet first")?;
                let me = h.me.id();
                let seller = hex32(&d.peer)?;
                let named = *arbiter;
                let arbiter = if forum.is_some() { [0u8; 32] } else { named };
                if forum.is_none() {
                    if arbiter == me || arbiter == seller {
                        return Err("the arbiter must be a third party".into());
                    }
                    h.peer_public(&arbiter)
                        .map_err(|e| format!("arbiter: {e}"))?;
                }
                // D-100: a mainnet deal holds at most MAINNET_DEAL_CAP_ZAT (amount + collateral); say so plainly
                // instead of the invite's generic refusal
                if e.chain.net() == ZNet::Main
                    && t.amount_zat.saturating_add(collateral)
                        > zbond_deal_chat::escrow::MAINNET_DEAL_CAP_ZAT
                {
                    return Err(format!(
                        "on the Zcash mainnet a deal holds at most {} ZEC with the seller's guarantee (unaudited code, D-100)",
                        zbond_deal_chat::escrow::MAINNET_DEAL_CAP_ZAT as f64 / 1e8
                    ));
                }
                let inv = Invite {
                    deal32: hex32(deal)?,
                    terms_hash: *th,
                    amount_zat: t.amount_zat,
                    fee_cap: ze::DEFAULT_FEE_CAP.min(t.amount_zat),
                    birthday: tip,
                    network: e.chain.net().name().to_string(),
                    buyer_id: me,
                    seller_id: seller,
                    arbiter_id: arbiter,
                    buyer_ua: w.ua().map_err(s)?,
                    nonce: zbond_chat::random32(),
                    collateral_zat: collateral,
                    forum: forum.map(|f| f.0),
                    // D-86: on a staked chain the drawn arbiter may take up to the chain's fee_max (its registered
                    // fee, fixed at the lottery); the seals carry this cap and the lottery draws only fees within it
                    arb_fee_cap: if forum.is_some() {
                        self.forum_stake()?.map_or(0, |x| x.0)
                    } else {
                        0
                    },
                };
                let b = EscMsg::Invite(inv.clone()).encode().map_err(|_| {
                    "amount + collateral exceeds the Zcash money supply".to_string()
                })?;
                *seen = Some(b.clone());
                let id = em::esc_id(&zbond_chat::chain_id(), &b);
                if let Some((cid, tseal, n)) = forum {
                    let ignored = if named != [0u8; 32] {
                        format!("\n             (the arbiter you named, {}…, is NOT used: with a forum node no arbiter is named)", &hex::encode(named)[..16])
                    } else {
                        String::new()
                    };
                    return Ok(format!(
                        "CREATE DEAL ESCROW — FROST 2-of-3 with a SEALED arbiter seat (D-84; you = buyer, seat 1), {} Ironwood\n  deal       {deal}\n  amount     {} ZEC ({} zatoshi) = the accepted terms\n  item       {}\n  deadline   {} (unix {})\n{}  terms      {}\n  seller     {}\n  arbiter    none named: seat 3 is sealed to the {n} validators of forum chain {}… (t_seal = {tseal});\n             the chain draws the arbiter only after a dispute; no arbiter can sign before a dispute{ignored}\n{}  your REFUND address (your zbondd wallet)\n             {}\n  fee cap    {} zat · birthday {tip}\n  invite     {}  [{}]\n  Next: you and the seller run a two-dealer DKG over the deal chat (nobody computes the arbiter's share); each of you seals its piece to the validators in a separate approval.",
                        e.chain.net().name(),
                        fmt_zec(t.amount_zat),
                        t.amount_zat,
                        crate::one_line(&t.description),
                        crate::utc_date(t.deadline),
                        t.deadline,
                        collateral_line(collateral, 1) + &pay_line.replace("{AMT}", &fmt_zec(t.amount_zat)),
                        words(th),
                        d.peer,
                        &hex::encode(cid)[..16],
                        self.stake_line(t.amount_zat, true, inv.arb_fee_cap)?,
                        inv.buyer_ua,
                        inv.fee_cap,
                        words(&id),
                        hex::encode(id)
                    ));
                }
                Ok(format!(
                    "CREATE DEAL ESCROW — FROST 2-of-3 (you = buyer, seat 1), {} Ironwood\n  deal       {deal}\n  amount     {} ZEC ({} zatoshi) = the accepted terms\n  item       {}\n  deadline   {} (unix {})\n{}  terms      {}\n  seller     {}\n  arbiter    {}  ({})\n{}  your REFUND address (your zbondd wallet)\n             {}\n  fee cap    {} zat · birthday {tip}\n  invite     {}  [{}]\n  Next: each party generates its own key share (DKG over the deal chat); you approve the resulting setup_hash.",
                    e.chain.net().name(),
                    fmt_zec(t.amount_zat),
                    t.amount_zat,
                    crate::one_line(&t.description),
                    crate::utc_date(t.deadline),
                    t.deadline,
                    collateral_line(collateral, 1) + &pay_line.replace("{AMT}", &fmt_zec(t.amount_zat)),
                    words(th),
                    d.peer,
                    hex::encode(arbiter),
                    h.nick_of(&arbiter).map(|n| format!("@{n}")).unwrap_or_else(|| "no directory profile".into()),
                    self.stake_line(t.amount_zat, false, 0)?,
                    inv.buyer_ua,
                    inv.fee_cap,
                    words(&id),
                    hex::encode(id)
                ))
            }
            EscAction::Arbitrate {
                deal,
                buyer,
                seller,
                title,
                join,
            } => {
                let h = self.home.lock().unwrap();
                let me = h.me.id();
                if buyer == seller || *buyer == me || *seller == me {
                    return Err("buyer, seller and arbiter must be three different IDs".into());
                }
                if load_rec(&h, &hex::encode(*deal)).is_some() {
                    return Err("this deal is already in your cases".into());
                }
                let cert = |id: &[u8; 32]| {
                    let n = h.nick_of(id).map(|n| format!("@{n}, ")).unwrap_or_default();
                    match h.peer_public(id) {
                        Ok(_) => format!("{n}AddrCert verified"),
                        Err(e) => format!("{n}AddrCert PROBLEM: {e}"),
                    }
                };
                let then = match join {
                    Some((id, amt)) => format!(
                        "  amount  {} ZEC ({amt} zatoshi) in the safe\n  adds two link chats (buyer ↔ you, seller ↔ you) and joins the buyer's safe as the arbiter (seat 3): your key share is made here; you can't move the money alone\n  invite  {}  [{}]",
                        fmt_zec(*amt),
                        words(id),
                        hex::encode(id)
                    ),
                    None => "  adds two link chats (buyer ↔ you, seller ↔ you); you join the escrow in a separate approval".into(),
                };
                Ok(format!(
                    "ACT AS ARBITER (seat 3) FOR A DEAL ESCROW\n  deal    {}\n  buyer   {} ({})\n  seller  {} ({})\n  title   {}\n{then}",
                    hex::encode(*deal),
                    hex::encode(*buyer),
                    cert(buyer),
                    hex::encode(*seller),
                    cert(seller),
                    crate::one_line(title)
                ))
            }
            EscAction::Join { deal, seen } => {
                let h = self.home.lock().unwrap();
                let rec = self.resolve(&h, deal)?;
                let v = collect(&h, &rec);
                let (inv, _, id) = v.invite().ok_or("no escrow invite yet")?;
                self.check_invite(&h, &rec, &inv)?;
                if rec.joined {
                    return Err("already joined".into());
                }
                *seen = Some(id);
                let mine = match rec.seat {
                    2 => format!(
                        "your PAYOUT address (your zbondd wallet)\n             {}",
                        load_wallet(&h)
                            .ok_or("create your Zcash wallet first")?
                            .ua()
                            .map_err(s)?
                    ),
                    _ => format!(
                        "your ruling key (Ed25519, from your chat seed) {}",
                        hex::encode(self.ruling_key(&h)?.verifying_key().to_bytes())
                    ),
                };
                let terms = if rec.seat == 2 {
                    "matches the current terms accepted by both"
                } else {
                    "not visible to the arbiter; bound in the setup both parties ack"
                };
                // The seller's price acceptance has no window of its own (А-58.5): show what is bought here.
                let cur = if rec.seat == 2 {
                    h.terms(&rec.deal)?.0.current
                } else {
                    None
                };
                let item = match cur {
                    Some((_, t, _, _)) => format!(
                        "  item       {}\n  deadline   {} (unix {})\n",
                        crate::one_line(&t.description),
                        crate::utc_date(t.deadline),
                        t.deadline
                    ),
                    _ => String::new(),
                };
                // D-86: the invite's arbiter-fee cap must be what this forum chain takes, or the seals are refused
                let fmax = if inv.forum.is_some() {
                    self.forum_stake()?.map(|x| x.0)
                } else {
                    None
                };
                match (fmax, inv.arb_fee_cap) {
                    (None, 0) => {}
                    (Some(m), c) if (1..=m).contains(&c) => {}
                    (None, _) => return Err("the invite names an arbiter fee, but this forum chain takes no arbiter stakes".into()),
                    (Some(m), c) => return Err(format!("the invite's arbiter fee cap ({c} ‱) is not within this forum chain's 1…{m} ‱")),
                }
                let stake_line =
                    self.stake_line(inv.amount_zat, inv.forum.is_some(), inv.arb_fee_cap)?;
                let (kind, arbiter_line, next) = match inv.forum {
                    Some(f) => {
                        let (_, tseal, n) = self.forum_for_create()?.ok_or("no forum node")?;
                        (
                            "FROST 2-of-3 with a SEALED arbiter seat (D-84)",
                            format!("none named: seat 3 is sealed to the {n} validators of forum chain {}… (t_seal = {tseal}),\n             checked against my own replay; the chain draws the arbiter only after a dispute;\n             no arbiter can sign before a dispute", &hex::encode(f)[..16]),
                            "Next: you and the buyer run a two-dealer DKG (nobody computes the arbiter's share); you seal your piece to the validators in a separate approval.",
                        )
                    }
                    None => (
                        "FROST 2-of-3",
                        hex::encode(inv.arbiter_id),
                        "Next: this zbondd generates its own key share (DKG); you approve the setup_hash.",
                    ),
                };
                Ok(format!(
                    "JOIN DEAL ESCROW as the {} (seat {}) — {kind}, {}\n  deal       {}\n  amount     {} ZEC ({} zatoshi)\n{}{item}  terms      {}  ({terms})\n  buyer      {}\n  seller     {}\n  arbiter    {arbiter_line}\n{stake_line}  buyer's refund address  {}\n  {mine}\n  invite     {}  [{}]\n  {next}",
                    seat_name(rec.seat),
                    rec.seat,
                    inv.network,
                    rec.deal,
                    fmt_zec(inv.amount_zat),
                    inv.amount_zat,
                    collateral_line(inv.collateral_zat, rec.seat),
                    words(&inv.terms_hash),
                    hex::encode(inv.buyer_id),
                    hex::encode(inv.seller_id),
                    inv.buyer_ua,
                    words(&id),
                    hex::encode(id)
                ))
            }
            EscAction::ConfirmSetup { deal, seen } => {
                let h = self.home.lock().unwrap();
                let rec = load_rec(&h, deal).ok_or("no escrow")?;
                let setup = load_setup(&h, deal).ok_or("the DKG has not finished")?;
                ze::load_share(&share_path(&h, deal), &setup, role_of(rec.seat)).map_err(s)?;
                let sh = setup.setup_hash().map_err(s)?;
                *seen = Some(sh);
                Ok(format!(
                    "APPROVE ESCROW SETUP (you = {}, participant {}) — compare the words with both other parties\n  setup      {}  [{}]\n  deal       {}\n  amount     {} ZEC ({} zat), fee cap {} zat\n{}  escrow UA  {}\n  buyer REFUND  {}\n  seller PAYOUT {}\n  arbiter ruling key {}\n  group key  {} (FROST 2-of-3: buyer=1, seller=2, arbiter=3; DKG run by the three zbondd)\n  my share   checked against the group (verifying share in the public package), file 0600\n  DKG transcript {}",
                    seat_name(rec.seat),
                    rec.seat,
                    words(&sh),
                    hex::encode(sh),
                    deal,
                    fmt_zec(setup.amount),
                    setup.amount,
                    setup.fee_cap,
                    collateral_line(setup.collateral, rec.seat),
                    setup.escrow_ua,
                    setup.buyer_ua,
                    setup.seller_ua,
                    match &setup.sealed {
                        Some(b) => format!("none: seat 3 sealed to the {} validators of forum chain {}…", b.n_v, &hex::encode(b.chain_id)[..16]),
                        None => hex::encode(setup.arbiter_id),
                    },
                    hex::encode(setup.group_vk),
                    rec.transcript.as_deref().map(|t| hex32(t).map(|x| words(&x)).unwrap_or_default()).unwrap_or_default()
                ))
            }
            EscAction::Deposit { deal, seen } => {
                let (rec, setup, w, v) = {
                    let h = self.home.lock().unwrap();
                    let rec = load_rec(&h, deal).ok_or("no escrow")?;
                    if let Some(t) = rec.funding.first() {
                        return Err(format!("you already paid into this safe (tx {t}): it shows up in a few minutes"));
                    }
                    let v = collect(&h, &rec);
                    (
                        rec,
                        load_setup(&h, deal).ok_or("no setup")?,
                        load_wallet(&h).ok_or("no wallet")?,
                        v,
                    )
                };
                let inv = v.invite().ok_or("no invite")?;
                if !agreed(&rec, &v, &inv.2)? {
                    return Err("the setup is not agreed by all parties yet".into());
                }
                // А-31.2 / А-60.1: a sealed escrow takes money only once my own replay shows it opened with a margin
                self.deposit_gate(&setup)?;
                let (value, dom, mh, what) = deposit_plan(e, &setup, rec.seat)?;
                let sh = setup.setup_hash().map_err(s)?;
                *seen = Some(sh);
                let bal = e.chain.wallet_balance(&w)?;
                // Say it before the window opens: with too little money the transaction cannot be built anyway.
                // MIN_FEE is ZIP-317's floor (2 logical actions × 5 000 zat); a real fee can be higher, and then the
                // build itself still refuses. This only refuses earlier: it never lets a payment through.
                const MIN_FEE: u64 = 10_000;
                if bal < value.saturating_add(MIN_FEE) {
                    return Err(format!(
                        "not enough money: this needs {} ZEC plus a tiny network fee, and your wallet has {} ZEC. Get coins on Home (Add money), then try again",
                        fmt_zec(value),
                        fmt_zec(bal)
                    ));
                }
                Ok(format!(
                    "{what} (moves money from your zbondd wallet)\n  amount     {} ZEC ({} zat) + network fee (ZIP-317, change back to you)\n  to escrow  {}\n             {}\n  memo       H({dom}, setup_hash) = {}  [{}]\n  setup      {}\n  wallet     {} · balance {} ZEC",
                    fmt_zec(value),
                    value,
                    short_ua(&setup.escrow_ua),
                    setup.escrow_ua,
                    words(&mh),
                    hex::encode(mh),
                    words(&sh),
                    short_ua(&w.ua().map_err(s)?),
                    fmt_zec(bal)
                ))
            }
            EscAction::Seal { deal, seen } => {
                let (rec, setup, v) = {
                    let h = self.home.lock().unwrap();
                    let rec = load_rec(&h, deal).ok_or("no escrow")?;
                    let v = collect(&h, &rec);
                    (
                        rec,
                        load_setup(&h, deal).ok_or("the DKG has not finished")?,
                        v,
                    )
                };
                let b = setup
                    .sealed
                    .as_ref()
                    .ok_or("this escrow has a named arbiter: nothing to seal")?;
                let inv = v.invite().ok_or("no invite")?;
                if !agreed(&rec, &v, &inv.2)? {
                    return Err("the setup is not agreed by both parties yet".into());
                }
                if rec.seal_ok.is_some() {
                    return Err("already approved: the seal is being posted".into());
                }
                let (body, bh, digest, len) = {
                    let h = self.home.lock().unwrap();
                    self.my_seal(&h, &rec)?
                };
                self.check_seal_keys(&body, &digest)?;
                let f = self.forum_ref()?;
                let me = self.home.lock().unwrap().me.id();
                let (height, registered) = f.with(|c| (c.height(), c.st.ids.contains_key(&me)))?;
                let epoch = match &body {
                    zbond_gov_core::escrow::EscBody::Seal { epoch: Some(e), .. } => {
                        format!("seat keys of epoch {e}")
                    }
                    _ => "the genesis seat keys".into(),
                };
                let sh = setup.setup_hash().map_err(s)?;
                *seen = Some(bh);
                Ok(format!(
                    "SEAL THE ARBITER'S KEY PIECE ON THE FORUM CHAIN (you = {}, dealer {})\n  fact       the arbiter's key piece is sealed to {} validators; no arbiter can sign before a dispute\n  committee  {} of {} validator seats release it, only to the arbiter the chain draws after a dispute\n  forum      chain {}… · {epoch}, from my own replay (height {height})\n  setup      {}  [{}]\n  deal       {deal}\n  amount     {} ZEC ({} zat)\n{}  posts      EscrowSeal ({len} bytes), signed by your zbondd ID {}…{}\n  node       {} (it can delay the post, not change it)\n  seal       {}  [{}]\n  Next: the validators check their pieces and ack; the deposit waits for {} acks (t_seal + 1) in my own replay.",
                    seat_name(rec.seat),
                    rec.seat,
                    b.n_v,
                    b.t_seal,
                    b.n_v,
                    &hex::encode(b.chain_id)[..16],
                    words(&sh),
                    hex::encode(sh),
                    fmt_zec(setup.amount),
                    setup.amount,
                    collateral_line(setup.collateral, rec.seat),
                    &hex::encode(me)[..16],
                    if registered { String::new() } else { "\n             first: IdRegister of your ID on the forum chain (public: links this ID to the chain, once)".into() },
                    f.authority(),
                    words(&bh),
                    hex::encode(bh),
                    (b.t_seal + 1).min(b.n_v)
                ))
            }
            EscAction::Dispute { deal, reason, seen } => {
                let (rec, setup, statement, ev) = self.dispute_statement(deal, reason)?;
                let b = setup.sealed.as_ref().ok_or("not a sealed escrow")?;
                let sh = setup.setup_hash().map_err(s)?;
                let sv = self.seal_view(&setup)?;
                if sv.opened.is_none() {
                    return Err("own replay: the escrow is not EscrowOpened on the forum chain: nothing to dispute there yet".into());
                }
                if sv.done {
                    return Err("own replay: the escrow is already done on the forum chain".into());
                }
                let _ = statement;
                let f = self.forum_ref()?;
                let me = self.home.lock().unwrap().me.id();
                let chain_line = match sv.dispute {
                    Some((by, hh)) => format!(
                        "  forum      the dispute is ALREADY OPEN on the forum chain (by the {}, height {hh}): only your statement is sent\n",
                        seat_name(by as u8)
                    ),
                    None => format!(
                        "  posts      DisputeOpen (setup {}, by the {}, evidence = H(this statement)), signed by your zbondd ID {}…\n             public on the forum chain: that this deal's escrow is disputed (not the reason)\n  node       {} (it can delay the post, not change it)\n",
                        words(&sh),
                        seat_name(rec.seat),
                        &hex::encode(me)[..16],
                        f.authority()
                    ),
                };
                let head = if sv.dispute.is_some() {
                    "SEND YOUR SIDE OF THE DISPUTE"
                } else {
                    "OPEN A DISPUTE"
                };
                *seen = Some(ev);
                Ok(format!(
                    "{} (sealed arbiter seat; you = {})\n  deal       {deal}\n  reason     {}\n{chain_line}  then       the chain draws ONE arbiter by lottery (seeded by a Zcash block hash); {} of {} validator seats\n             release the sealed seat-3 pieces only to it\n  arbiter    can sign only together with one of you, and only an outcome named in its signed ruling,\n             checked by each of you against your own replay of the forum chain\n  to         your statement goes to the {} now, and to the drawn arbiter once your replay shows it\n  statement  {}  [{}]",
                    head,
                    seat_name(rec.seat),
                    crate::one_line(reason),
                    b.t_seal,
                    b.n_v,
                    seat_name(3 - rec.seat),
                    words(&ev),
                    hex::encode(ev)
                ))
            }
            EscAction::Outcome {
                deal,
                outcome,
                seen,
            } => {
                let (rec, setup, v, kp) = self.signing_ctx(deal)?;
                let basis = match (rec.seat, *outcome) {
                    (1, MO::Release) => Basis::ConfirmReceipt,
                    (2, MO::Refund) => Basis::AgreeRefund,
                    (3, _) => Basis::Ruling,
                    _ => return Err(format!("the {} cannot request {} (it is in its own favour: the other side requests it)", seat_name(rec.seat), outcome.name())),
                };
                setup.check_outcome_allowed(zo(*outcome)).map_err(s)?;
                let sh = setup.setup_hash().map_err(s)?;
                if rec.seat == 3 && !v.lines.iter().any(|l| matches!(&l.msg, EscMsg::Dispute { setup_hash, .. } if *setup_hash == sh)) {
                    return Err("the arbiter rules only after a party opened a dispute".into());
                }
                if self
                    .esc
                    .as_ref()
                    .is_some_and(|x| x.mem.lock().unwrap().sign.contains_key(deal))
                {
                    return Err(
                        "a signing request of yours is already waiting for the other signer".into(),
                    );
                }
                let arb = if rec.seat == 3 {
                    self.arb_fee_of(&setup)?
                } else {
                    None
                };
                let prep = e
                    .chain
                    .prepare(&setup, zo(*outcome), MIN_CONF, arb.as_ref())?;
                let bytes = prep
                    .pczt
                    .clone()
                    .serialize()
                    .map_err(|x| format!("PCZT serialize: {x:?}"))?;
                let (pol, ap) = self.policy(&setup, &rec, &bytes, *outcome, true, rec.seat == 3)?;
                *seen = Some((bytes, ap.sighash));
                let _ = kp;
                let co = outcome.beneficiary();
                let head = match basis {
                    Basis::ConfirmReceipt => "BUYER: I CONFIRM RECEIPT OF THE GOODS → RELEASE THE ESCROW TO THE SELLER".to_string(),
                    Basis::AgreeRefund => "SELLER: I AGREE TO REFUND → RETURN THE ESCROW TO THE BUYER".to_string(),
                    Basis::Ruling => format!(
                        "ARBITER RULING: {} → sign the ruling ({}) and co-sign the payout to the {}",
                        outcome.name().to_uppercase(),
                        if setup.sealed.is_some() { "Ed25519 + ML-DSA-87 with your forum ID, the chain's assigned arbiter" } else { "Ed25519" },
                        seat_name(co)
                    ),
                };
                Ok(format!(
                    "{head}\n{}  FROST round 1 (signature share follows automatically only for THIS sighash, after the {} answers)\n{pol}\n  co-signer  the {} (beneficiary) checks its own copy and approves in its own zbondd\n  setup      {}",
                    self.people(&rec),
                    seat_name(co),
                    seat_name(co),
                    words(&sh)
                ))
            }
            EscAction::Cosign {
                deal,
                pczt_hash,
                seen,
            } => {
                let (rec, setup, v, _) = self.signing_ctx(deal)?;
                let sh = setup.setup_hash().map_err(s)?;
                let req = last_request(&v, &sh).ok_or("no signing request")?;
                let (bytes, sighash) = self.check_request(&rec, &setup, &v, &req, pczt_hash)?;
                let (pol, ap) =
                    self.policy(&setup, &rec, &bytes, req.outcome, false, req.from == 3)?;
                if ap.sighash != sighash {
                    return Err("sighash mismatch".into());
                }
                *seen = Some(sighash);
                let line = match (rec.seat, req.outcome) {
                    (2, MO::Release) => "the escrow is RELEASED TO YOU (seller payout address)".to_string(),
                    (1, MO::Refund) => "the escrow is REFUNDED TO YOU (buyer refund address)".to_string(),
                    (1, MO::Compensate(d)) => format!("COMPENSATION TO YOU: your payment back plus {} ZEC ({d} zat) out of the seller's collateral", fmt_zec(d)),
                    _ => "?".to_string(),
                };
                let basis = match req.basis {
                    Basis::ConfirmReceipt => "the BUYER CONFIRMED RECEIPT".to_string(),
                    Basis::AgreeRefund => "the SELLER AGREED TO REFUND".to_string(),
                    Basis::Ruling if setup.sealed.is_some() => format!("the ARBITER RULED {} (hybrid ruling verified under the keys of the arbiter MY OWN forum replay assigns)", req.outcome.name().to_uppercase()),
                    Basis::Ruling => format!("the ARBITER RULED {} (Ed25519 ruling verified under the setup's arbiter key)", req.outcome.name().to_uppercase()),
                };
                Ok(format!(
                    "CO-SIGN ESCROW {} (FROST rounds 1 + 2) — {line}\n{}  requested by the {}: {basis}\n{pol}\n  setup      {}",
                    req.outcome.name().to_uppercase(),
                    self.people(&rec),
                    seat_name(req.from),
                    words(&sh)
                ))
            }
        }
    }

    /// "  buyer  @alice\n  seller  @bob\n  arbiter  @judge\n" for a signing CONFIRM block (verified directory names; an ID
    /// prefix when someone has none), so the window can say who gets the money.
    fn people(&self, rec: &Rec) -> String {
        let h = self.home.lock().unwrap();
        let mut out = String::new();
        for (i, role) in ["buyer", "seller", "arbiter"].iter().enumerate() {
            let id = &rec.ids[i];
            if i == 2 && rec.forum.is_some() && id.is_empty() {
                out += &format!("  {role:<10} none yet: seat 3 sealed to the forum validators until a dispute\n");
                continue;
            }
            let name = hex32(id)
                .ok()
                .and_then(|b| h.nick_of(&b))
                .map(|n| format!("@{n}"))
                .unwrap_or_else(|| format!("{}…", id.get(..8).unwrap_or(id)));
            out += &format!("  {role:<10} {name}\n");
        }
        out
    }

    fn signing_ctx(&self, deal: &str) -> R<(Rec, EscrowSetup, View, KeyPackage)> {
        let h = self.home.lock().unwrap();
        let rec = load_rec(&h, deal).ok_or("no escrow")?;
        let setup = load_setup(&h, deal).ok_or("no setup")?;
        let v = collect(&h, &rec);
        // the drawn arbiter of a sealed escrow took no part in the setup: its case was checked against its replay
        if !arbiter_case(&rec) {
            let inv = v.invite().ok_or("no invite")?;
            if !agreed(&rec, &v, &inv.2)? {
                return Err("the setup is not agreed by all three parties".into());
            }
        }
        if rec.result.is_some() {
            return Err("this escrow already has a broadcast outcome".into());
        }
        let kp = ze::load_share(&share_path(&h, deal), &setup, role_of(rec.seat)).map_err(s)?;
        Ok((rec, setup, v, kp))
    }

    /// Co-signer: the request is for me (I am the outcome's beneficiary), its basis is allowed for the requester,
    /// a ruling verifies, the PCZT pieces hash to `pczt_hash`, and the requester's `Round1` is for the sighash of MY
    /// copy of the PCZT. Returns (PCZT bytes, sighash).
    fn check_request(
        &self,
        rec: &Rec,
        setup: &EscrowSetup,
        v: &View,
        req: &Request,
        want: &[u8; 32],
    ) -> R<(Vec<u8>, [u8; 32])> {
        if req.pczt_hash != *want {
            return Err("this is not the latest signing request".into());
        }
        if req.to != rec.seat || req.outcome.beneficiary() != rec.seat {
            return Err("this request is not addressed to me as the outcome's beneficiary".into());
        }
        if !req.basis.allows(req.from, req.outcome) {
            return Err(format!(
                "the {} cannot request {} on this basis",
                seat_name(req.from),
                req.outcome.name()
            ));
        }
        let sh = setup.setup_hash().map_err(s)?;
        if setup.sealed.is_some() && (req.from == em::SEAT_ARBITER || req.basis == Basis::Ruling) {
            self.check_sealed_request(setup, &sh, v, req)?;
        } else if req.basis == Basis::Ruling {
            let r = Ruling {
                setup_hash: sh,
                outcome: zo(req.outcome),
                sig: req.ruling_sig.ok_or("ruling signature missing")?,
            };
            r.verify(setup)?;
        }
        let chunks = v.chunks();
        let bytes = em::reassemble(&req.pczt_hash, chunks)
            .map_err(|_| "PCZT pieces are inconsistent (E_DC_ESCROW)".to_string())?
            .ok_or("PCZT not complete yet")?;
        let pczt = Pczt::parse(&bytes).map_err(|e| format!("PCZT parse: {e:?}"))?;
        let mine = frost_spend::sighash(&pczt).map_err(s)?;
        let theirs = req
            .r1_sighash
            .ok_or("the requester's Round1 has not arrived")?;
        if theirs != mine {
            return Err(format!(
                "REFUSED: the {}'s Round1 is for sighash {} but my own copy of the PCZT gives {} — not signing",
                seat_name(req.from),
                words(&theirs),
                words(&mine)
            ));
        }
        if rec.cosigned.contains(&hex::encode(mine)) {
            return Err("already co-signed this sighash".into());
        }
        Ok((bytes, mine))
    }

    /// The signer policy (`check_outcome`) on my own copy of the PCZT with my own lightwalletd view; dry run (journal
    /// untouched) for the window. Returns the WYSIWYS lines and the approval.
    fn policy(
        &self,
        setup: &EscrowSetup,
        rec: &Rec,
        bytes: &[u8],
        o: MO,
        requester: bool,
        arbiter_signs: bool,
    ) -> R<(String, ze::Approved)> {
        let e = self.eng()?;
        let pczt = Pczt::parse(bytes).map_err(|x| format!("PCZT parse: {x:?}"))?;
        let (tip, branch, notes) = e.chain.own_view(setup, MIN_CONF)?;
        let sh = setup.setup_hash().map_err(s)?;
        let consent = consent(rec.seat, o, requester, self, setup, &sh)?;
        let arb_fee = if arbiter_signs {
            self.arb_fee_of(setup)?
        } else {
            None
        };
        let paid = e.chain.buyer_paid(setup, &notes)?;
        let real = {
            let h = self.home.lock().unwrap();
            EscrowJournal::open(&journal_path(&h))?
        };
        if let Some(prev) = real.signed(&sh) {
            if prev != zo(o) {
                return Err(format!(
                    "REFUSED by the journal: you already signed {} for this escrow",
                    zo_name(prev)
                ));
            }
        }
        let ctx = SignerCtx {
            setup,
            outcome: zo(o),
            consent,
            zc_tip: tip,
            branch_id: branch,
            own_notes: &notes,
            buyer_paid: paid,
            arb_fee,
        };
        let ap = ze::check_outcome(&ctx, &pczt, &mut EscrowJournal::in_memory())
            .map_err(|r| format!("REFUSED by the signer policy: {r:?}"))?;
        let buyer = setup.buyer_addr().map_err(s)?;
        let mut outs = String::new();
        for (to, v) in setup
            .payouts(zo(o), ap.value, paid, arb_fee.as_ref())
            .map_err(s)?
        {
            let who = if to == buyer {
                "buyer refund address"
            } else if to == setup.seller_addr().map_err(s)? {
                "seller payout address"
            } else {
                "arbiter's fee (D-86)"
            };
            outs += &format!(
                "  payout     {} ZEC ({v} zat) → the {who}\n             {}\n",
                fmt_zec(v),
                zbond_testnet::treasury::encode_ua(&setup.net, &to).map_err(s)?
            );
        }
        let lines = format!(
            "  outcome    {}{}\n{outs}  total      {} ZEC ({} zat); fee {} zat; spends {} escrow note(s) = {} zat; no change\n  policy     PASSED on MY OWN copy of the PCZT with MY OWN lightwalletd (tip {tip}, branch {branch:08x}):\n             Ironwood only, all escrow notes, exactly the setup's payouts, memo H({}), fee ≤ cap {}, expiry ≤ tip+41\n  sighash    {}  [{}]",
            o.name().to_uppercase(),
            if setup.collateral > 0 {
                format!(" (seller collateral {} zat; buyer paid in {paid} zat)", setup.collateral)
            } else {
                String::new()
            },
            fmt_zec(ap.value),
            ap.value,
            ap.fee,
            notes.len(),
            ap.total_in,
            zo(o).domain(),
            setup.fee_cap,
            words(&ap.sighash),
            hex::encode(ap.sighash)
        );
        Ok((lines, ap))
    }

    fn check_invite(&self, h: &Home, rec: &Rec, inv: &Invite) -> R<()> {
        let me = h.me.id();
        if hex::encode(inv.deal32) != rec.deal {
            return Err("invite is for another deal".into());
        }
        match rec.seat {
            2 => {
                let d = h.deal(&rec.deal)?;
                if inv.seller_id != me || hex::encode(inv.buyer_id) != d.peer {
                    return Err("invite names other parties than this deal".into());
                }
                let (st, _) = h.terms(&rec.deal)?;
                let Some((th, t, _, _)) = &st.current else {
                    return Err("no current terms".into());
                };
                if !st.both_accepted() || *th != inv.terms_hash || t.amount_zat != inv.amount_zat {
                    return Err(
                        "invite does not match the current terms accepted by both (hash or amount)"
                            .into(),
                    );
                }
            }
            3 if inv.arbiter_id != me
                || hex::encode(inv.buyer_id) != rec.ids[0]
                || hex::encode(inv.seller_id) != rec.ids[1] =>
            {
                return Err(
                    "invite names other parties than the ones you agreed to arbitrate".into(),
                );
            }
            _ => {}
        }
        if inv.network != self.eng()?.chain.net().name() {
            return Err(format!(
                "invite is for {}, this zbondd runs {}",
                inv.network,
                self.eng()?.chain.net().name()
            ));
        }
        if let Some(f) = inv.forum {
            // А-60.1: the seat-3 pieces go to that chain's validators; my own replay must be of the same chain
            if rec.seat == em::SEAT_ARBITER {
                return Err("a sealed escrow has no arbiter at setup".into());
            }
            match self.forum_for_create()? {
                Some((cid, ..)) if cid == f => {}
                Some((cid, ..)) => {
                    return Err(format!(
                        "the invite seals the arbiter seat to forum chain {}…, but my node serves {}…",
                        &hex::encode(f)[..16],
                        &hex::encode(cid)[..16]
                    ))
                }
                None => {
                    return Err("the invite seals the arbiter seat to a forum chain: start zbondd with --node to check it".into())
                }
            }
        }
        Ok(())
    }

    pub(crate) fn escrow_execute(&self, a: &EscAction) -> R<String> {
        let e = self.eng()?;
        if matches!(
            a,
            EscAction::ArbRegister { .. } | EscAction::StakeDeposit { .. } | EscAction::StakeRefund
        ) {
            return self.stake_execute(e, a);
        }
        if matches!(a, EscAction::Appeal { .. } | EscAction::Cover { .. }) {
            return self.appeal_execute(e, a);
        }
        let r = match a {
            EscAction::ArbRegister { .. }
            | EscAction::StakeDeposit { .. }
            | EscAction::StakeRefund
            | EscAction::Appeal { .. }
            | EscAction::Cover { .. } => unreachable!("stake and appeal actions are handled above"),
            EscAction::WalletSend { to, zat } => {
                let net = e.chain.net();
                let addr = zbond_testnet::treasury::decode_orchard_ua(&net, to).map_err(s)?;
                let w = load_wallet(&self.home.lock().unwrap()).ok_or("no wallet yet")?;
                let mut memo = [0u8; 512];
                memo[0] = 0xF6; // ZIP-302: no memo
                let txid = e.chain.wallet_send(&w, &addr, *zat, memo)?;
                let mut t = txid;
                t.reverse();
                Ok(format!(
                    "sent {} ZEC to {}…: txid {}",
                    zec(*zat),
                    &to[..to.len().min(16)],
                    hex::encode(t)
                ))
            }
            EscAction::NewWallet => {
                let tip = e.chain.tip()?;
                let h = self.home.lock().unwrap();
                let w = MemberWallet::from_seed(e.chain.net(), &h.money_seed()?, tip);
                w.save(&wallet_path(&h)).map_err(s)?;
                Ok(format!(
                    "wallet created: {} (birthday {tip})",
                    w.ua().map_err(s)?
                ))
            }
            EscAction::Create {
                deal,
                arbiter,
                collateral: _,
                pay,
                seen,
            } => {
                let b = seen.clone().ok_or("not shown")?;
                let EscMsg::Invite(inv) = EscMsg::parse(&b).map_err(|e| e.name().to_string())?
                else {
                    return Err("invite".into());
                };
                let h = self.home.lock().unwrap();
                let (st, _) = h.terms(deal)?;
                if st.current.as_ref().map(|c| c.0) != Some(inv.terms_hash) || !st.both_accepted() {
                    return Err(
                        "the terms changed after the window showed them — request again".into(),
                    );
                }
                if let Some(f) = inv.forum {
                    // the chain the window showed is still the one of the own replay
                    drop(h);
                    if self.forum_for_create()?.map(|x| x.0) != Some(f) {
                        return Err(
                            "the forum chain changed after the window showed it — request again"
                                .into(),
                        );
                    }
                    let h = self.home.lock().unwrap();
                    let rec = Rec {
                        deal: deal.clone(),
                        seat: 1,
                        title: h.deal(deal)?.title,
                        ids: [
                            hex::encode(inv.buyer_id),
                            hex::encode(inv.seller_id),
                            String::new(),
                        ],
                        joined: true,
                        invite: Some(hex::encode(&b)),
                        my_ua: Some(inv.buyer_ua.clone()),
                        forum: Some(hex::encode(f)),
                        prepay: pay.then_some(inv.amount_zat),
                        ..Default::default()
                    };
                    std::fs::create_dir_all(dir(&h)).map_err(s)?;
                    save_rec(&h, &rec)?;
                    return Ok(format!(
                        "sealed escrow invite created ({}); no arbiter is told about this deal",
                        words(&em::esc_id(&zbond_chat::chain_id(), &b))
                    ));
                }
                let l1 = link(deal, 1)?;
                h.add_deal(&hex32(&l1)?, "buyer", arbiter, "escrow link: arbiter")?;
                h.open(&h.deal(&l1)?)?;
                let rec = Rec {
                    deal: deal.clone(),
                    seat: 1,
                    title: h.deal(deal)?.title,
                    ids: [
                        hex::encode(inv.buyer_id),
                        hex::encode(inv.seller_id),
                        hex::encode(inv.arbiter_id),
                    ],
                    joined: true,
                    invite: Some(hex::encode(&b)),
                    my_ua: Some(inv.buyer_ua.clone()),
                    prepay: pay.then_some(inv.amount_zat),
                    ..Default::default()
                };
                std::fs::create_dir_all(dir(&h)).map_err(s)?;
                save_rec(&h, &rec)?;
                Ok(format!(
                    "escrow invite created ({}); link chat to the arbiter opened",
                    words(&em::esc_id(&zbond_chat::chain_id(), &b))
                ))
            }
            EscAction::Arbitrate {
                deal,
                buyer,
                seller,
                title,
                join,
            } => {
                let h = self.home.lock().unwrap();
                let dh = hex::encode(deal);
                // A link chat may already be here (accepted as an invitation, `find_cases`).
                for (side, peer, t) in [
                    (1, buyer, "escrow link: buyer"),
                    (2, seller, "escrow link: seller"),
                ] {
                    let l = link(&dh, side)?;
                    match h.deal(&l) {
                        Ok(d) if d.role == "seller" && d.peer == hex::encode(peer) => {}
                        Ok(_) => return Err(format!("the {t} chat exists with another peer")),
                        Err(_) => h.add_deal(&hex32(&l)?, "seller", peer, t)?,
                    }
                }
                let me = hex::encode(h.me.id());
                let rec = Rec {
                    deal: dh.clone(),
                    seat: 3,
                    title: title.clone(),
                    ids: [hex::encode(buyer), hex::encode(seller), me],
                    ..Default::default()
                };
                std::fs::create_dir_all(dir(&h)).map_err(s)?;
                save_rec(&h, &rec)?;
                drop(h);
                let Some((id, _)) = join else {
                    return Ok("arbiter case added (two link chats)".into());
                };
                // Join exactly the invite the window showed; `Join` refuses any other (and re-runs check_invite).
                let mut j = EscAction::Join {
                    deal: dh,
                    seen: None,
                };
                self.escrow_display(&mut j)?;
                if !matches!(&j, EscAction::Join { seen: Some(x), .. } if x == id) {
                    return Err("arbiter case added, but the invite changed after the window showed it — join it separately".into());
                }
                let out = self.escrow_execute(&j)?;
                Ok(format!("arbiter case added; {out}"))
            }
            EscAction::Join { deal, seen } => {
                let h = self.home.lock().unwrap();
                let mut rec = self.resolve(&h, deal)?;
                let v = collect(&h, &rec);
                let (inv, b, id) = v.invite().ok_or("no invite")?;
                if Some(id) != *seen {
                    return Err(
                        "the invite changed after the window showed it — request again".into(),
                    );
                }
                self.check_invite(&h, &rec, &inv)?;
                rec.joined = true;
                rec.invite = Some(hex::encode(&b));
                rec.ids = [
                    hex::encode(inv.buyer_id),
                    hex::encode(inv.seller_id),
                    if inv.forum.is_some() {
                        String::new()
                    } else {
                        hex::encode(inv.arbiter_id)
                    },
                ];
                rec.forum = inv.forum.map(hex::encode);
                if rec.seat == 2 && inv.forum.is_some() {
                    rec.my_ua = Some(load_wallet(&h).ok_or("no wallet")?.ua().map_err(s)?);
                } else if rec.seat == 2 {
                    rec.my_ua = Some(load_wallet(&h).ok_or("no wallet")?.ua().map_err(s)?);
                    let l2 = link(&rec.deal, 2)?;
                    if h.deal(&l2).is_err() {
                        h.add_deal(
                            &hex32(&l2)?,
                            "buyer",
                            &inv.arbiter_id,
                            "escrow link: arbiter",
                        )?;
                        h.open(&h.deal(&l2)?)?;
                    }
                }
                std::fs::create_dir_all(dir(&h)).map_err(s)?;
                save_rec(&h, &rec)?;
                Ok(format!(
                    "joined escrow {} as the {}",
                    words(&id),
                    seat_name(rec.seat)
                ))
            }
            EscAction::ConfirmSetup { deal, seen } => {
                let h = self.home.lock().unwrap();
                let mut rec = load_rec(&h, deal).ok_or("no escrow")?;
                let setup = load_setup(&h, deal).ok_or("no setup")?;
                if Some(setup.setup_hash().map_err(s)?) != *seen {
                    return Err("the setup changed after the window showed it".into());
                }
                rec.acked = true;
                rec.note(format!(
                    "setup {} approved in the zbondd window; ack sent",
                    words(&seen.unwrap())
                ));
                save_rec(&h, &rec)?;
                Ok(format!("setup {} approved", words(&seen.unwrap())))
            }
            EscAction::Deposit { deal, seen } => {
                // one payment at a time: the "already paid" check and the broadcast cannot interleave with another
                // approval or with the automatic payment (А-103)
                static PAYING: std::sync::Mutex<()> = std::sync::Mutex::new(());
                let _one = PAYING.lock().unwrap_or_else(|p| p.into_inner());
                let (mut rec, setup, w) = {
                    let h = self.home.lock().unwrap();
                    // checked again at approval: two windows approved one after the other pay once
                    if let Some(t) = load_rec(&h, deal).and_then(|r| r.funding.first().cloned()) {
                        return Err(format!(
                            "already paid into this safe (tx {t}): not paid again"
                        ));
                    }
                    (
                        load_rec(&h, deal).ok_or("no escrow")?,
                        load_setup(&h, deal).ok_or("no setup")?,
                        load_wallet(&h).ok_or("no wallet")?,
                    )
                };
                let sh = setup.setup_hash().map_err(s)?;
                if Some(sh) != *seen {
                    return Err("the setup changed after the window showed it".into());
                }
                // the gate again, right before the money moves (the window may be old)
                self.deposit_gate(&setup)?;
                let (value, _, _, _) = deposit_plan(e, &setup, rec.seat)?;
                let memo = if rec.seat == 2 {
                    setup.collateral_memo().map_err(s)?
                } else {
                    setup.deposit_memo().map_err(s)?
                };
                let txid =
                    e.chain
                        .wallet_send(&w, &setup.escrow_addr().map_err(s)?, value, memo)?;
                let h = self.home.lock().unwrap();
                rec.funding.push(zbond_testnet::txid_display(&txid));
                rec.note(format!(
                    "{} broadcast: tx {}",
                    if rec.seat == 2 {
                        "collateral"
                    } else {
                        "deposit"
                    },
                    zbond_testnet::txid_display(&txid)
                ));
                save_rec(&h, &rec)?;
                for o in peers(&rec) {
                    let _ = send_to(
                        &h,
                        deal,
                        rec.seat,
                        o,
                        &EscMsg::FundingNotice {
                            setup_hash: sh,
                            txid,
                        },
                    );
                }
                Ok(format!(
                    "{} broadcast: {}",
                    if rec.seat == 2 {
                        "collateral"
                    } else {
                        "deposit"
                    },
                    zbond_testnet::txid_display(&txid)
                ))
            }
            EscAction::Seal { deal, seen } => {
                let h = self.home.lock().unwrap();
                let mut rec = load_rec(&h, deal).ok_or("no escrow")?;
                let (body, bh, digest, _) = self.my_seal(&h, &rec)?;
                if Some(bh) != *seen {
                    return Err("the seal changed after the window showed it".into());
                }
                drop(h);
                self.check_seal_keys(&body, &digest)?;
                let h = self.home.lock().unwrap();
                rec.seal_ok = Some(hex::encode(bh));
                rec.note(format!("seal {} approved in the zbondd window", words(&bh)));
                // post now (IdRegister first if needed); the pump retries and follows it on the own replay
                if let Err(e) = self.pump_seal(&h, &mut rec) {
                    rec.note(format!("forum chain: {e}"));
                }
                save_rec(&h, &rec)?;
                Ok(format!(
                    "seal {} approved; {}",
                    words(&bh),
                    rec.events.last().cloned().unwrap_or_default()
                ))
            }
            EscAction::Dispute { deal, reason, seen } => {
                let (mut rec, _, statement, ev) = self.dispute_statement(deal, reason)?;
                if Some(ev) != *seen {
                    return Err(
                        "the dispute changed after the window showed it — request again".into(),
                    );
                }
                let h = self.home.lock().unwrap();
                for o in peers(&rec) {
                    send_to(&h, deal, rec.seat, o, &statement)?;
                }
                rec.dispute_ok = Some(hex::encode(ev));
                rec.note(format!(
                    "dispute statement {} sent to the {}",
                    words(&ev),
                    if rec.ids[2].is_empty() {
                        seat_name(3 - rec.seat)
                    } else {
                        "other two seats"
                    }
                ));
                if let Err(e) = self.pump_dispute(&h, &mut rec) {
                    rec.note(format!("forum chain: {e}"));
                }
                save_rec(&h, &rec)?;
                Ok(format!(
                    "dispute approved; {}",
                    rec.events.last().cloned().unwrap_or_default()
                ))
            }
            EscAction::Outcome {
                deal,
                outcome,
                seen,
            } => self.exec_request(deal, *outcome, seen.as_ref()),
            EscAction::Cosign {
                deal,
                pczt_hash,
                seen,
            } => self.exec_cosign(deal, pczt_hash, seen.as_ref()),
        };
        self.cache_clear();
        r
    }

    /// Requester, after `y <id>`: the real journal + policy on the PCZT the window showed, FROST round 1 (nonces stay
    /// in memory), then PCZT chunks, the request, (a ruling) and my Round1 to the beneficiary.
    fn exec_request(&self, deal: &str, o: MO, seen: Option<&(Vec<u8>, [u8; 32])>) -> R<String> {
        let eng = self.eng()?;
        let (bytes, sighash) = seen.cloned().ok_or("not shown")?;
        let mut mem = eng.mem.lock().unwrap();
        if mem.sign.contains_key(deal) {
            return Err("a signing request is already waiting".into());
        }
        let (mut rec, setup, _, kp) = self.signing_ctx(deal)?;
        let ap = self.journal_check(&setup, &rec, &bytes, o, true, rec.seat == 3)?;
        if ap.sighash != sighash {
            return Err("sighash differs from the one shown".into());
        }
        let (seat, comms) = SeatSession::start(kp, ap.sighash, ap.spends.clone()).map_err(s)?;
        let sh = setup.setup_hash().map_err(s)?;
        let co = o.beneficiary();
        let mut out: Vec<(u8, EscMsg)> = vec![];
        let basis = match rec.seat {
            1 => Basis::ConfirmReceipt,
            2 => Basis::AgreeRefund,
            _ => Basis::Ruling,
        };
        let mut ruling_sig = None;
        if rec.seat == 3 && setup.sealed.is_some() {
            let r = self.sealed_ruling(&setup, o)?;
            sealed_ruling_ok(
                &setup,
                &sh,
                Some(&r),
                self.assigned_arbiter(&sh)?.as_ref(),
                zo(o),
            )?;
            ruling_sig = Some(r.ed_sig);
            for x in others(3) {
                out.push((
                    x,
                    EscMsg::SealedRuling {
                        setup_hash: sh,
                        outcome: o,
                        arbiter_id: r.arbiter_id,
                        ed_sig: r.ed_sig,
                        mldsa_sig: r.mldsa_sig.clone(),
                    },
                ));
            }
            rec.ruling = Some(o.name());
            // А-86 (§15.18): the outcome goes on the forum chain too (the losing party earns nothing from the
            // deal and has no say in arbiter elections for a year). Best effort: the payout does not wait for it.
            match self.post_ruled(&sh, zo(o).code()) {
                Ok(Some(m)) => rec.note(m),
                Ok(None) => {}
                Err(e) => rec.note(format!("forum chain: ArbRuled not posted: {e}")),
            }
        } else if rec.seat == 3 {
            let h = self.home.lock().unwrap();
            let r = Ruling::sign(&self.ruling_key(&h)?, sh, zo(o));
            r.verify(&setup)?;
            ruling_sig = Some(r.sig);
            for x in others(3) {
                out.push((
                    x,
                    EscMsg::Ruling {
                        setup_hash: sh,
                        outcome: o,
                        sig: r.sig,
                    },
                ));
            }
            rec.ruling = Some(o.name());
        }
        for c in em::chunks(&sh, &bytes).map_err(|e| e.name().to_string())? {
            out.push((co, c));
        }
        out.push((
            co,
            EscMsg::OutcomeRequest {
                setup_hash: sh,
                outcome: o,
                pczt_hash: em::pczt_hash(&bytes),
                basis,
                ruling_sig,
            },
        ));
        out.push((
            co,
            EscMsg::Round1 {
                setup_hash: sh,
                sighash,
                seat: rec.seat,
                commitments: en::ser_commitments(&comms).map_err(s)?,
            },
        ));
        let h = self.home.lock().unwrap();
        for (to, m) in &out {
            send_to(&h, deal, rec.seat, *to, m)?;
        }
        rec.requested.push(hex::encode(sighash));
        rec.note(format!(
            "{} requested; my Round1 sent to the {} (sighash {})",
            o.name(),
            seat_name(co),
            words(&sighash)
        ));
        save_rec(&h, &rec)?;
        mem.sign.insert(
            deal.to_string(),
            SignSess {
                setup_hash: sh,
                sighash,
                outcome: o,
                cosigner: co,
                pczt: bytes,
                spends: ap.spends,
                my_comms: comms,
                seat: Some(seat),
            },
        );
        Ok(format!(
            "{} requested, FROST round 1 sent to the {}",
            o.name(),
            seat_name(co)
        ))
    }

    /// Beneficiary, after `y <id>`: re-check the request and the policy (journal fsynced), rounds 1 and 2 at once
    /// (the requester's commitments are already here), reply with Round1 + Round2. Nonces never leave this call.
    fn exec_cosign(&self, deal: &str, ph: &[u8; 32], seen: Option<&[u8; 32]>) -> R<String> {
        let (mut rec, setup, v, kp) = self.signing_ctx(deal)?;
        let sh = setup.setup_hash().map_err(s)?;
        let req = last_request(&v, &sh).ok_or("no request")?;
        let (bytes, sighash) = self.check_request(&rec, &setup, &v, &req, ph)?;
        if Some(&sighash) != seen {
            return Err("the request changed after the window showed it — request again".into());
        }
        let ap = self.journal_check(&setup, &rec, &bytes, req.outcome, false, req.from == 3)?;
        if ap.sighash != sighash {
            return Err("sighash mismatch".into());
        }
        let theirs = en::de_commitments(req.r1_comms.as_deref().ok_or("no Round1")?).map_err(s)?;
        let (seat, mine) = SeatSession::start(kp, ap.sighash, ap.spends.clone()).map_err(s)?;
        let sets = en::commitment_sets((rec.seat, &mine), (req.from, &theirs)).map_err(s)?;
        let shares = seat.sign(&sets).map_err(s)?; // nonces consumed here
        let h = self.home.lock().unwrap();
        send_to(
            &h,
            deal,
            rec.seat,
            req.from,
            &EscMsg::Round1 {
                setup_hash: sh,
                sighash,
                seat: rec.seat,
                commitments: en::ser_commitments(&mine).map_err(s)?,
            },
        )?;
        send_to(
            &h,
            deal,
            rec.seat,
            req.from,
            &EscMsg::Round2 {
                setup_hash: sh,
                sighash,
                seat: rec.seat,
                shares: en::ser_shares(&shares),
            },
        )?;
        rec.cosigned.push(hex::encode(sighash));
        rec.note(format!(
            "co-signed {} (sighash {}); Round1 + Round2 sent to the {}",
            req.outcome.name(),
            words(&sighash),
            seat_name(req.from)
        ));
        save_rec(&h, &rec)?;
        Ok(format!(
            "co-signed {}: shares sent to the {}",
            req.outcome.name(),
            seat_name(req.from)
        ))
    }

    /// `check_outcome` for real: fresh own view, the journal file is appended and fsynced before any share leaves.
    fn journal_check(
        &self,
        setup: &EscrowSetup,
        rec: &Rec,
        bytes: &[u8],
        o: MO,
        requester: bool,
        arbiter_signs: bool,
    ) -> R<ze::Approved> {
        let e = self.eng()?;
        let pczt = Pczt::parse(bytes).map_err(|x| format!("PCZT parse: {x:?}"))?;
        let (tip, branch, notes) = e.chain.own_view(setup, MIN_CONF)?;
        let sh = setup.setup_hash().map_err(s)?;
        let consent = consent(rec.seat, o, requester, self, setup, &sh)?;
        let arb_fee = if arbiter_signs {
            self.arb_fee_of(setup)?
        } else {
            None
        };
        let mut j = {
            let h = self.home.lock().unwrap();
            std::fs::create_dir_all(dir(&h)).map_err(s)?;
            EscrowJournal::open(&journal_path(&h))?
        };
        let ctx = SignerCtx {
            setup,
            outcome: zo(o),
            consent,
            zc_tip: tip,
            branch_id: branch,
            own_notes: &notes,
            buyer_paid: e.chain.buyer_paid(setup, &notes)?,
            arb_fee,
        };
        ze::check_outcome(&ctx, &pczt, &mut j)
            .map_err(|r| format!("REFUSED by the signer policy: {r:?}"))
    }
}

// ------------------------------------------------------------------------------------------- sealed seat (А-60.1)

/// What my own replay of the forum chain says about a sealed escrow (D-84).
#[derive(Clone, Debug, Default)]
pub struct SealView {
    pub height: u64,
    pub t_seal: u64,
    pub validators: u64,
    /// ok-acks the client waits for before a deposit: `t_seal + 1` (all seats when n = t_seal + 1), А-31.2.
    pub need: u64,
    pub acks: Vec<u64>,
    pub naks: Vec<u64>,
    /// Dealer 1 / dealer 2 seal on chain (or waiting for the peer's, `seal_wait`).
    pub seals: [bool; 2],
    pub opened: Option<u64>,
    /// Why a deposit is not allowed yet (`None` = allowed).
    pub gate: Option<String>,
    /// Phase B (А-60.3): `DisputeOpen` (by seat, height), the lottery beacon (Zcash height z, votes), the assigned
    /// arbiter and its height, the validators' `ShareRelease`s, `EscrowDone` attested.
    pub dispute: Option<(u64, u64)>,
    pub beacon: Option<(u64, usize)>,
    pub arbiter: Option<([u8; 32], u64)>,
    pub releases: Vec<u64>,
    pub done: bool,
}

/// Facts of the forum chain needed to seal: genesis, `chain_id`, `t_seal`, the seat keys in effect for the next block.
struct SealCtx {
    genesis: zbond_gov_core::Genesis,
    seat_keys: Option<SeatKeys>,
    height: u64,
}

/// What the deposit gate checks (as `zbond escrow check-opened`), from the own replay only.
fn seal_view_of(c: &zbond_devnet::chain::Chain, setup: &EscrowSetup, me: &[u8; 32]) -> R<SealView> {
    let b = setup.sealed.as_ref().ok_or("not a sealed escrow")?;
    let cfg =
        c.g.escrow
            .as_ref()
            .ok_or("the forum chain has no escrow committee")?;
    if b.chain_id != c.cid {
        return Err("the setup is bound to another forum chain than the node's".into());
    }
    let sh = setup.setup_hash().map_err(s)?;
    let n = cfg.kem.len() as u64;
    let mut v = SealView {
        height: c.height(),
        t_seal: cfg.t_seal,
        validators: c.g.n_validators(),
        need: (cfg.t_seal + 1).min(n),
        ..Default::default()
    };
    let Some(r) = c.st.escrows.get(&sh) else {
        let mine = c.st.seal_wait.contains_key(&(sh, *me));
        let dealer = if *me == b.buyer_id { 0 } else { 1 };
        v.seals[dealer] = mine;
        v.gate = Some(format!(
            "own replay (forum height {}): the seals are not both on chain yet; do not deposit",
            c.height()
        ));
        return Ok(v);
    };
    v.seals = [r.seals[0].is_some(), r.seals[1].is_some()];
    v.acks = r.acks.clone();
    v.naks = r.naks.clone();
    v.opened = r.opened;
    v.dispute = r.dispute.map(|(by, _, hh)| (by, hh));
    v.beacon = r.beacon.as_ref().map(|b| (b.z, b.votes.len()));
    v.arbiter = r.arbiter;
    v.releases = r.releases.keys().copied().collect();
    v.done = r.done.is_some();
    let gate = || -> Result<(), String> {
        if r.buyer != b.buyer_id || r.seller != b.seller_id {
            return Err("on-chain parties differ from the setup".into());
        }
        for (i, sr) in r.seals.iter().enumerate() {
            let sr = sr
                .as_ref()
                .ok_or(format!("seal of dealer {} not on chain yet", i + 1))?;
            if sr.c != b.vss[i] {
                return Err(format!(
                    "seal of dealer {} commits to other coefficients than setup v2",
                    i + 1
                ));
            }
        }
        // zbondd seals name no arbiter; on a chain with arbiter stakes they carry the deal's (amount, arbiter fee cap),
        // which must be this setup's (without a stake config: no terms at all)
        let want = cfg
            .stake
            .as_ref()
            .map(|_| (setup.amount, setup.arb_fee_cap));
        if r.named.is_some()
            || (r.terms.is_some() && r.terms != want)
            || (want.is_none() && r.terms.is_some())
        {
            return Err(format!(
                "the seals on chain carry terms {:?} or a named arbiter that this setup does not (want {:?})",
                r.terms, want
            ));
        }
        if r.opened.is_none() {
            return Err(format!(
                "own replay: not EscrowOpened yet (acks {:?}, t_seal {}); do not deposit",
                r.acks, cfg.t_seal
            ));
        }
        if (r.acks.len() as u64) < v.need {
            return Err(format!(
                "own replay: EscrowOpened, but only {} of {n} validator seats acked ok (acks {:?}); the client waits for t_seal + 1 = {} (А-31.2 margin); do not deposit yet",
                r.acks.len(),
                r.acks,
                v.need
            ));
        }
        Ok(())
    };
    v.gate = gate().err();
    Ok(v)
}

impl Daemon {
    fn forum_ref(&self) -> R<&crate::forum_chain::Forum> {
        self.forum().ok_or_else(|| {
            "this escrow's arbiter seat is sealed to the forum chain: start zbondd with --node"
                .to_string()
        })
    }

    /// The own replay's view of a sealed escrow.
    pub(crate) fn seal_view(&self, setup: &EscrowSetup) -> R<SealView> {
        let me = self.home.lock().unwrap().me.id();
        self.forum_ref()?.with(|c| seal_view_of(c, setup, &me))?
    }

    /// The deposit gate of a sealed escrow: both seals commit to this setup, EscrowOpened, `t_seal + 1` ok-acks.
    fn deposit_gate(&self, setup: &EscrowSetup) -> R<()> {
        if setup.sealed.is_none() {
            return Ok(());
        }
        self.zc_tip_ok()?;
        match self.seal_view(setup)?.gate {
            None => Ok(()),
            Some(g) => Err(format!("REFUSED: {g}")),
        }
    }

    /// А-62 (4): the forum chain's view of Zcash may not run ahead of my own lightwalletd. The chain rules only
    /// keep `zc_tip` monotonic; a leader that jumps it forward could pick a beacon block that is already mined or
    /// make live stakes look expired. A deposit into a sealed escrow and co-signing a sealed ruling both refuse
    /// while the chain claims a Zcash height above my own tip plus [`ZC_TIP_MARGIN`].
    fn zc_tip_ok(&self) -> R<()> {
        let forum = self.forum_ref()?.with(|c| c.st.zc_tip)?;
        let own = self.eng()?.chain.tip()?;
        if forum > own + ZC_TIP_MARGIN {
            return Err(format!(
                "REFUSED: the forum chain claims Zcash height {forum}, but my own lightwalletd is at {own}: its view \
                 of Zcash runs ahead of the real chain, so its lottery and stake checks cannot be trusted now"
            ));
        }
        Ok(())
    }

    /// The forum chain a new escrow is sealed to (`None` without a node): its id, committee and the no-stake check.
    fn forum_for_create(&self) -> R<Option<([u8; 32], u64, u64)>> {
        let Some(f) = self.forum() else {
            return Ok(None);
        };
        f.with(|c| -> R<([u8; 32], u64, u64)> {
            let cfg = c.g.escrow.as_ref().ok_or(
                "the forum chain of --node has no validator committee for a sealed arbiter seat (genesis field 7)",
            )?;
            Ok((c.cid, cfg.t_seal, c.g.n_validators()))
        })?
        .map(Some)
    }

    /// D-86/D-87 of the forum chain: `(fee_max ‱, the largest free stake of an arbiter the lottery could draw)`;
    /// `None` for a chain without arbiter stakes.
    fn forum_stake(&self) -> R<Option<(u64, u64)>> {
        let Some(f) = self.forum() else {
            return Ok(None);
        };
        f.with(|c| {
            let sc = c.g.escrow.as_ref()?.stake.as_ref()?;
            let best = zbond_gov_core::escrow::arbiter_list(&c.g, &c.st)
                .iter()
                .filter(|(id, ..)| {
                    c.st.arbs
                        .get(id)
                        .and_then(|r| r.reg.as_ref())
                        .is_some_and(|(_, fee, _)| *fee <= sc.fee_max)
                })
                .map(|(id, ..)| zbond_gov_core::escrow::free_stake(&c.g, &c.st, id).0)
                .max()
                .unwrap_or(0);
            Some((sc.fee_max, best))
        })
    }

    /// D-104 in the window: does an arbiter's stake stand behind this deal?
    fn stake_line(&self, amount: u64, sealed: bool, cap: u64) -> R<String> {
        let none = "  ARBITER    no money guarantee: if the arbiter decides a dispute unfairly, nothing pays you back\n".to_string();
        if !sealed {
            return Ok(none);
        }
        Ok(match self.forum_stake()? {
            None => none,
            Some((_, best)) if best >= amount => format!(
                "  STAKE      only an arbiter whose free stake covers this deal can be drawn (largest free stake now {} ZEC);\n             two different rulings on one deal burn its stake\n  arb. fee   at most {} % of the deal, taken only when the arbiter rules on a dispute (D-86)\n",
                fmt_zec(best),
                cap as f64 / 100.0
            ),
            Some((_, best)) => format!(
                "  WARNING    no arbiter's free stake covers this deal (largest now {} ZEC): if the drawn arbiter rules unfairly, its stake pays back at most that (D-104)\n  arb. fee   at most {} % of the deal, taken only when the arbiter rules on a dispute (D-86)\n",
                fmt_zec(best),
                cap as f64 / 100.0
            ),
        })
    }

    fn seal_ctx(&self) -> R<SealCtx> {
        self.forum_ref()?.with(|c| -> R<SealCtx> {
            let cfg =
                c.g.escrow
                    .as_ref()
                    .ok_or("the forum chain has no escrow committee")?;
            // §15.15: the pieces go to the seat keys in effect for the next block, from the own replay
            let seat_keys = cfg.epoch_len.map(|l| {
                let e = (c.height() + 1) / l;
                SeatKeys {
                    epoch: e,
                    keys: zbond_gov_core::escrow::seat_keys_at(&c.g, &c.st, e),
                }
            });
            Ok(SealCtx {
                genesis: c.g.clone(),
                seat_keys,
                height: c.height(),
            })
        })?
    }

    /// The inputs both dealers pass to the DKG (identical on both sides, or the setups differ).
    fn sealed_inputs(&self, v: &View, esc: &[u8; 32], i: &Invite) -> R<DkgInputs> {
        let seller_ua = match v.join(2, esc) {
            Some(EscMsg::Join {
                payout_ua: Some(u), ..
            }) => u.clone(),
            _ => return Err("no seller join".into()),
        };
        let net = self.eng()?.chain.net();
        if net.name() != i.network {
            return Err(format!(
                "invite is for {}, this zbondd runs {}",
                i.network,
                net.name()
            ));
        }
        Ok(DkgInputs {
            net,
            params: SetupParams {
                deal32: i.deal32,
                terms_hash: i.terms_hash,
                amount: i.amount_zat,
                collateral: i.collateral_zat,
                fee_cap: i.fee_cap,
                arb_fee_cap: i.arb_fee_cap,
                birthday: i.birthday,
                seller_ua,
                buyer_ua: i.buyer_ua.clone(),
                arbiter_id: [0; 32],
            },
            chain_id: i.forum.ok_or("not a sealed invite")?,
            buyer_id: i.buyer_id,
            seller_id: i.seller_id,
        })
    }

    /// Two-dealer DKG of buyer and seller over the deal chat (`zbond_testnet::sealed` steps; files of the attempt in
    /// `escrow/<deal>.sealed/try-N`, secrets 0600): commit → (peer's commit) reveal → (peer's reveal) share →
    /// (peer's share) finish: my FROST share, setup v2, and my `EscrowSeal` body sealed to the validators' KEM keys
    /// from my own replay. Nobody computes seat 3's share.
    #[allow(clippy::too_many_arguments)]
    fn pump_sealed(
        &self,
        h: &Home,
        rec: &mut Rec,
        v: &View,
        esc: [u8; 32],
        inv: &Invite,
        ev: &mut Vec<Value>,
    ) -> R<()> {
        let (me, deal) = (rec.seat, rec.deal.clone());
        if me == em::SEAT_ARBITER {
            return Err("the arbiter takes no part in a sealed escrow".into());
        }
        if v.join(2, &esc).is_none() {
            return Ok(()); // the seller's payout address is part of the setup
        }
        let peer = 3 - me;
        let (role, prole) = (role_of(me), role_of(peer));
        let k = rec.seal_try;
        if k >= em::MAX_SEAL_ATTEMPTS {
            return Err("the two-dealer DKG gave an odd-ỹ key too often — escrow aborted".into());
        }
        let inp = self.sealed_inputs(v, &esc, inv)?;
        let ctx = inp.ctx();
        let d = sealed_dir(h, &deal, k);
        let ze_ = |e: zbond_testnet::Error| e.to_string();
        let pub_file = |r: Role, step: &str| d.join(format!("{}.dkg-{step}.json", r.name()));
        let read_hex = |p: &std::path::Path, key: &str| -> R<Vec<u8>> {
            let j: Value = serde_json::from_slice(&std::fs::read(p).map_err(s)?).map_err(s)?;
            hex::decode(j[key].as_str().unwrap_or("")).map_err(s)
        };
        let write_pub = |p: &std::path::Path, j: Value| -> R<()> {
            write_atomic(p, serde_json::to_string_pretty(&j).unwrap().as_bytes())
        };
        // the peer's steps for this attempt (first one each; a different second one aborts)
        let pc = v.first_from(peer, "SealCommit", |m| match m {
            EscMsg::SealCommit {
                esc_id,
                attempt,
                ctx,
                commit,
                ..
            } if *esc_id == esc && *attempt == k => Some((*ctx, *commit)),
            _ => None,
        })?;
        let pr = v.first_from(peer, "SealReveal", |m| match m {
            EscMsg::SealReveal {
                esc_id,
                attempt,
                reveal,
                ..
            } if *esc_id == esc && *attempt == k => Some(reveal.clone()),
            _ => None,
        })?;
        let ps = v.first_from(peer, "SealShare", |m| match m {
            EscMsg::SealShare {
                esc_id,
                attempt,
                to,
                share,
                ..
            } if *esc_id == esc && *attempt == k && *to == me => Some(share.clone()),
            _ => None,
        })?;
        let sent = |f: &dyn Fn(&EscMsg) -> bool| v.sent(me, peer, f);
        // 1. commit (a fresh polynomial for this attempt; the secret file is 0600)
        if !pub_file(role, "commit").exists() {
            std::fs::create_dir_all(&d).map_err(s)?;
            zs::dkg_start(&d, role, &inp).map_err(ze_)?;
            rec.note(format!(
                "sealed DKG attempt {k}: my polynomial committed (secret 0600 in this zbondd home)"
            ));
        }
        let commit: [u8; 32] = read_hex(&pub_file(role, "commit"), "commit")?
            .try_into()
            .map_err(|_| "commit file")?;
        if !sent(&|m| matches!(m, EscMsg::SealCommit { attempt, .. } if *attempt == k)) {
            let _ = send_to(
                h,
                &deal,
                me,
                peer,
                &EscMsg::SealCommit {
                    esc_id: esc,
                    attempt: k,
                    seat: me,
                    ctx,
                    commit,
                },
            );
        }
        // 2. reveal, only after the peer's commitment is here
        let Some((pctx, pcommit)) = pc else {
            return Ok(());
        };
        if pctx != ctx {
            return Err(format!(
                "the {} runs the DKG for another context (deal, terms, parties or forum chain differ) — escrow aborted",
                seat_name(peer)
            ));
        }
        let pcf = pub_file(prole, "commit");
        if !pcf.exists() {
            write_pub(
                &pcf,
                json!({"format": zs::DKG_PUBLIC_FORMAT, "step": "commit", "role": prole.name(), "seat": peer,
                                   "ctx": hex::encode(ctx), "commit": hex::encode(pcommit)}),
            )?;
        }
        if !pub_file(role, "reveal").exists() {
            zs::dkg_reveal(&d, role, &pcf).map_err(ze_)?;
        }
        let reveal = read_hex(&pub_file(role, "reveal"), "reveal")?;
        if !sent(&|m| matches!(m, EscMsg::SealReveal { attempt, .. } if *attempt == k)) {
            let _ = send_to(
                h,
                &deal,
                me,
                peer,
                &EscMsg::SealReveal {
                    esc_id: esc,
                    attempt: k,
                    seat: me,
                    reveal: reveal.clone(),
                },
            );
        }
        // 3. share for the peer, after its reveal checks against its commitment
        let Some(preveal) = pr else {
            return Ok(());
        };
        let prf = pub_file(prole, "reveal");
        if !prf.exists() {
            write_pub(
                &prf,
                json!({"format": zs::DKG_PUBLIC_FORMAT, "step": "reveal", "role": prole.name(), "seat": peer,
                                   "ctx": hex::encode(ctx), "reveal": hex::encode(&preveal)}),
            )?;
        }
        let mine_for_peer = d.join(format!(
            "{}.dkg-to-{}.share.json",
            role.name(),
            prole.name()
        ));
        if !mine_for_peer.exists() {
            if let Err(e) = zs::dkg_share(&d, role, &prf) {
                let e = e.to_string();
                if !e.contains("ODD_Y") {
                    return Err(format!("sealed DKG: {e} — escrow aborted"));
                }
                // both dealers see the same two reveals: both start attempt k+1. My reveal must have reached the
                // peer first, or it would wait for it forever.
                if !sent(&|m| matches!(m, EscMsg::SealReveal { attempt, .. } if *attempt == k)) {
                    return Ok(());
                }
                wipe_dir(&d);
                rec.seal_try = k + 1;
                rec.note(format!("sealed DKG attempt {k}: the group key has odd ỹ (Orchard needs even); both start attempt {}", k + 1));
                return Ok(());
            }
        }
        if !sent(&|m| matches!(m, EscMsg::SealShare { attempt, .. } if *attempt == k)) {
            let sh: [u8; 32] = read_hex(&mine_for_peer, "share")?
                .try_into()
                .map_err(|_| "share file")?;
            let sh = zeroize::Zeroizing::new(sh);
            let Some(k_root) = channel(&deal, me, peer)
                .ok()
                .and_then(|(ch, _)| h.session(&ch).ok().flatten())
                .map(|x| zeroize::Zeroizing::new(*x.k_root()))
            else {
                return Ok(());
            };
            let m = EscMsg::SealShare {
                esc_id: esc,
                attempt: k,
                from: me,
                to: peer,
                share: em::seal_share(&k_root, &esc, k, me, peer, &sh),
            };
            let _ = send_to(h, &deal, me, peer, &m);
        }
        // 4. finish once the peer's share is here (opened in memory by `collect`)
        let Some(pshare) = ps.map(zeroize::Zeroizing::new) else {
            return Ok(());
        };
        let psf = d.join(format!(
            "{}.dkg-to-{}.share.json",
            prole.name(),
            role.name()
        ));
        if !psf.exists() {
            zbond_testnet::treasury::write_new(
                &psf,
                serde_json::to_string_pretty(
                    &json!({"format": zs::DKG_PUBLIC_FORMAT, "step": "share", "role": prole.name(),
                    "to": role.name(), "ctx": hex::encode(ctx), "share": hex::encode(&*pshare)}),
                )
                .unwrap()
                .as_bytes(),
                0o600,
            )
            .map_err(ze_)?;
        }
        let sc = self.seal_ctx()?;
        let fin = zs::dkg_finish(&d, role, &psf, &prf, &sc.genesis, sc.seat_keys.as_ref())
            .map_err(|e| format!("sealed DKG finish: {e} — escrow aborted"))?;
        let sh = fin.setup.setup_hash().map_err(s)?;
        std::fs::create_dir_all(dir(h)).map_err(s)?;
        // my FROST share and the setup go where the classic escrow keeps them; the DKG secrets are wiped
        std::fs::rename(&fin.share_path, share_path(h, &deal)).map_err(s)?;
        write_atomic(
            &setup_path(h, &deal),
            serde_json::to_string_pretty(&fin.setup.to_json().map_err(s)?)
                .unwrap()
                .as_bytes(),
        )?;
        wipe(&psf);
        wipe(&mine_for_peer);
        let (r1, r2) = if me == 1 {
            (&reveal, &preveal)
        } else {
            (&preveal, &reveal)
        };
        let transcript = em::dkg_transcript(&esc, [&ctx, r1, r2]);
        rec.setup_hash = Some(hex::encode(sh));
        rec.transcript = Some(hex::encode(transcript));
        rec.acked = true;
        rec.note(format!(
            "sealed DKG done (attempt {k}): my share (participant {me}) saved 0600; setup v2 {} checked; seat 3 is computed by no one, its pieces are sealed to the {} validators (seat keys from my replay at forum height {}); ack sent",
            words(&sh),
            sc.genesis.n_validators(),
            sc.height
        ));
        ev.push(json!({ "type": "escrow_setup", "deal": deal, "sealed": true }));
        Ok(())
    }

    /// The `EscrowSeal` body of my seat (written by the DKG), its hash, and the seat-key digest it was sealed to.
    fn my_seal(
        &self,
        h: &Home,
        rec: &Rec,
    ) -> R<(
        zbond_gov_core::escrow::EscBody,
        [u8; 32],
        Option<String>,
        usize,
    )> {
        let p = seal_file(h, rec);
        let j: Value = serde_json::from_slice(
            &std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?,
        )
        .map_err(s)?;
        let raw = hex::decode(j["body_cbor"].as_str().unwrap_or("")).map_err(s)?;
        let (b, sh) = zs::load_seal(&p).map_err(|e| e.to_string())?;
        if Some(hex::encode(sh)) != rec.setup_hash {
            return Err("the seal file is for another setup".into());
        }
        Ok((
            b,
            *blake3::hash(&raw).as_bytes(),
            j["seat_keys_digest"].as_str().map(str::to_string),
            raw.len(),
        ))
    }

    /// А-39.3: post only a seal whose seat keys are the chain's keys of its epoch in my own replay.
    fn check_seal_keys(
        &self,
        b: &zbond_gov_core::escrow::EscBody,
        digest: &Option<String>,
    ) -> R<()> {
        self.forum_ref()?.with(|c| -> R<()> {
            let cfg = c.g.escrow.as_ref().ok_or("no escrow committee")?;
            if cfg.epoch_len.is_none() {
                return Ok(());
            }
            let zbond_gov_core::escrow::EscBody::Seal { epoch: Some(e), .. } = b else {
                return Err("seal without its key epoch on a chain with seat-key epochs".into());
            };
            let want = zbond_gov_core::escrow::seat_keys_digest(*e, &zbond_gov_core::escrow::seat_keys_at(&c.g, &c.st, *e));
            if digest.as_deref() != Some(hex::encode(want).as_str()) {
                return Err(format!("REFUSED: the seal is sealed to seat keys that are not the chain's keys of epoch {e} in my own replay (height {})", c.height()));
            }
            Ok(())
        })?
    }

    /// After the window approved it: `IdRegister` once (if my ID is not on the forum chain yet), then my `EscrowSeal`.
    /// The own replay decides what landed; the node's `/msg` answer only reports a rejection.
    fn pump_seal(&self, h: &Home, rec: &mut Rec) -> R<()> {
        let Some(ok) = rec.seal_ok.clone() else {
            return Ok(());
        };
        let f = self.forum_ref()?;
        let me = h.me.id();
        let sh = hex32(rec.setup_hash.as_deref().ok_or("no setup")?)?;
        let peer = hex32(&rec.ids[if rec.seat == 1 { 1 } else { 0 }])?;
        let (cid, registered, peer_registered, on_chain) = f.with(|c| {
            let on =
                c.st.escrows
                    .get(&sh)
                    .is_some_and(|r| r.seals[(rec.seat - 1) as usize].is_some())
                    || c.st.seal_wait.contains_key(&(sh, me));
            (
                c.cid,
                c.st.ids.contains_key(&me),
                c.st.ids.contains_key(&peer),
                on,
            )
        })?;
        if on_chain {
            return Ok(());
        }
        let posted = |id: &Option<String>| -> R<bool> {
            let Some(id) = id else { return Ok(false) };
            match f.msg_state(&hex32(id)?)? {
                node::MsgState::Pending | node::MsgState::Included(_) => Ok(true),
                node::MsgState::Rejected(c, n) => {
                    Err(format!("the forum chain rejected it: {n} (0x{c:04X})"))
                }
                node::MsgState::Unknown => Ok(false),
            }
        };
        if !registered {
            match posted(&rec.idreg_msg) {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                Err(e) => {
                    rec.idreg_msg = None;
                    return Err(format!("IdRegister: {e}"));
                }
            }
            let env = crate::forum_chain::id_register(&h.me, &cid);
            let id = f.submit(&env, &cid)?;
            rec.idreg_msg = Some(hex::encode(id));
            rec.note(format!(
                "forum chain: IdRegister of my ID posted via the node {} (once)",
                f.authority()
            ));
            return Ok(());
        }
        if !peer_registered && rec.seal_msg.is_none() {
            // the chain takes a seal only once the other dealer's ID is registered (E_ESC_DEALER otherwise); its
            // zbondd registers it when the other party approves its own seal: wait for that in my replay
            return Ok(());
        }
        match posted(&rec.seal_msg) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(e) => {
                rec.seal_ok = None; // the person decides again in the window
                rec.seal_msg = None;
                return Err(format!("EscrowSeal: {e}"));
            }
        }
        let (b, bh, digest, _) = self.my_seal(h, rec)?;
        if hex::encode(bh) != ok {
            return Err("the seal changed after the window approved it — not posted".into());
        }
        self.check_seal_keys(&b, &digest)?;
        let env = crate::forum_chain::sign_envelope(
            &h.me,
            &cid,
            zbond_gov_core::escrow::T_ESCROW_SEAL,
            b.to_value(),
        );
        let id = f.submit(&env, &cid)?;
        rec.seal_msg = Some(hex::encode(id));
        rec.note(format!(
            "forum chain: my EscrowSeal posted (msg {}); waiting for the validators' acks",
            &hex::encode(id)[..16]
        ));
        Ok(())
    }
}

// ------------------------------------------------------------------------------------------- sealed seat: dispute (А-60.3)

/// A message body in the own replay (as `zbond escrow collect` reads the validators' releases).
fn chain_body(
    c: &zbond_devnet::chain::Chain,
    id: &[u8; 32],
) -> Option<zbond_gov_core::escrow::EscBody> {
    for b in &c.blocks {
        for m in &b.msgs {
            let Ok(env) = zbond_gov_core::stf::Envelope::from_cbor(m) else {
                continue;
            };
            if env.msg_id(&c.cid) == *id {
                return zbond_gov_core::escrow::EscBody::parse(env.typ, &env.body).ok();
            }
        }
    }
    None
}

/// The arbiter my own replay shows as `ArbiterAssigned` for `sh`, with its registered forum keys; `None` before
/// the lottery (or if its keys are not in the state: then nothing it signs counts).
fn assigned_of(c: &zbond_devnet::chain::Chain, sh: &[u8; 32]) -> Option<zs::AssignedArbiter> {
    let r = c.st.escrows.get(sh)?;
    let (id, _) = r.arbiter?;
    let (ed_pk, mldsa_pk) = c.st.ids.get(&id).cloned()?;
    let (fee, payout) = r.arb_terms.clone().unwrap_or((0, String::new()));
    let slashed =
        c.st.arbs
            .get(&id)
            .and_then(|x| x.stake.as_ref())
            .is_some_and(|st| st.slashed.is_some());
    Some(zs::AssignedArbiter {
        id,
        ed_pk,
        mldsa_pk,
        fee,
        payout,
        slashed,
    })
}

/// The seat-3 request of a sealed escrow counts only with the hybrid ruling of the arbiter that MY OWN replay shows
/// as `ArbiterAssigned` (`zbond_testnet::sealed::consent`); before the lottery every seat-3 request is refused.
fn sealed_ruling_ok(
    setup: &EscrowSetup,
    sh: &[u8; 32],
    ruling: Option<&zs::SealedRuling>,
    assigned: Option<&zs::AssignedArbiter>,
    o: ZO,
) -> R<()> {
    if assigned.is_none() {
        return Err("REFUSED: no ArbiterAssigned for this escrow in my own forum replay: the arbiter seat is still sealed, so no seat-3 request or ruling counts".into());
    }
    zs::consent(setup, sh, ruling, assigned, o).map_err(|e| format!("REFUSED: {e}"))
}

/// A ruling v2 signed by a zbondd identity (Ed25519 + ML-DSA-87 over the digest, as `SealedRuling::sign`).
fn sign_sealed_ruling(
    me: &zbond_deal_chat::Party,
    setup: &EscrowSetup,
    o: MO,
) -> R<zs::SealedRuling> {
    let b = setup.sealed.as_ref().ok_or("not a sealed escrow")?;
    let sh = setup.setup_hash().map_err(s)?;
    let id = me.id();
    let d = zs::ruling_digest_v2(&sh, &b.chain_id, &id, zo(o));
    let sig = me.sign(&d);
    Ok(zs::SealedRuling {
        setup_hash: sh,
        outcome: zo(o),
        arbiter_id: id,
        ed_sig: sig.ed,
        mldsa_sig: sig.mldsa,
    })
}

fn sealed_ruling_of(m: &EscMsg) -> Option<zs::SealedRuling> {
    match m {
        EscMsg::SealedRuling {
            setup_hash,
            outcome,
            arbiter_id,
            ed_sig,
            mldsa_sig,
        } => Some(zs::SealedRuling {
            setup_hash: *setup_hash,
            outcome: zo(*outcome),
            arbiter_id: *arbiter_id,
            ed_sig: *ed_sig,
            mldsa_sig: mldsa_sig.clone(),
        }),
        _ => None,
    }
}

impl Daemon {
    /// `ArbiterAssigned` of `sh` in my own replay.
    fn assigned_arbiter(&self, sh: &[u8; 32]) -> R<Option<zs::AssignedArbiter>> {
        self.forum_ref()?.with(|c| assigned_of(c, sh))
    }

    /// D-86: the fee output of an outcome the sealed arbiter signs, from MY OWN replay's `ArbiterAssigned` snapshot
    /// (`None` for a setup without an arbiter fee cap, or before the lottery).
    fn arb_fee_of(&self, setup: &EscrowSetup) -> R<Option<ze::ArbFee>> {
        if setup.sealed.is_none() || setup.arb_fee_cap == 0 {
            return Ok(None);
        }
        let sh = setup.setup_hash().map_err(s)?;
        match self.assigned_arbiter(&sh)? {
            Some(a) => a.arb_fee(setup).map_err(s),
            None => Ok(None),
        }
    }

    /// A mined outcome: as the two parties' payout (no fee), or else as one the assigned arbiter signed (its fee).
    fn verify_any(
        &self,
        setup: &EscrowSetup,
        txid: &[u8; 32],
        hint: Option<ZO>,
    ) -> R<Option<Verified>> {
        let e = self.eng()?;
        let plain = e.chain.verify(setup, txid, hint, None);
        if let Ok(Some(v)) = &plain {
            return Ok(Some(v.clone()));
        }
        match self.arb_fee_of(setup).ok().flatten() {
            Some(f) => match e.chain.verify(setup, txid, hint, Some(&f)) {
                Ok(Some(v)) => Ok(Some(v)),
                other => plain.and(other),
            },
            None => plain,
        }
    }

    /// Has the forum chain taken message `id` (pending or included)? A rejection is an error.
    fn msg_posted(&self, id: &Option<String>) -> R<bool> {
        let Some(id) = id else { return Ok(false) };
        match self.forum_ref()?.msg_state(&hex32(id)?)? {
            node::MsgState::Pending | node::MsgState::Included(_) => Ok(true),
            node::MsgState::Rejected(c, n) => {
                Err(format!("the forum chain rejected it: {n} (0x{c:04X})"))
            }
            node::MsgState::Unknown => Ok(false),
        }
    }

    /// My dispute statement for `deal` (sealed escrow, buyer or seller) and its hash (the `DisputeOpen` evidence).
    fn dispute_statement(
        &self,
        deal: &str,
        reason: &str,
    ) -> R<(Rec, EscrowSetup, EscMsg, [u8; 32])> {
        if reason.len() > em::MAX_REASON {
            return Err("reason: at most 500 bytes".into());
        }
        let h = self.home.lock().unwrap();
        let rec = load_rec(&h, deal).ok_or("no escrow for this deal")?;
        if rec.seat == em::SEAT_ARBITER || rec.forum.is_none() {
            return Err(
                "only the buyer or the seller of a sealed escrow opens a dispute here".into(),
            );
        }
        let setup = load_setup(&h, deal).ok_or("no escrow setup yet")?;
        let v = collect(&h, &rec);
        let inv = v.invite().ok_or("no invite")?;
        if !agreed(&rec, &v, &inv.2)? {
            return Err("the setup is not agreed by both parties yet".into());
        }
        if rec.dispute_ok.is_some() {
            return Err("you already opened your dispute in this escrow".into());
        }
        if rec.result.is_some() {
            return Err("this escrow already has a broadcast outcome".into());
        }
        let sh = setup.setup_hash().map_err(s)?;
        let m = EscMsg::Dispute {
            setup_hash: sh,
            seat: rec.seat,
            reason: reason.to_string(),
        };
        let ev = zbond_gov_core::hash::h(
            "ZKF_EscEvid_v1",
            &m.encode().map_err(|e| e.name().to_string())?,
        );
        Ok((rec, setup, m, ev))
    }

    /// My `DisputeOpen` (after the window approved my statement), unless the chain shows a dispute already.
    fn pump_dispute(&self, h: &Home, rec: &mut Rec) -> R<()> {
        let Some(ok) = rec.dispute_ok.clone() else {
            return Ok(());
        };
        let f = self.forum_ref()?;
        let sh = hex32(rec.setup_hash.as_deref().ok_or("no setup")?)?;
        let (cid, open) = f.with(|c| {
            (
                c.cid,
                c.st.escrows.get(&sh).and_then(|r| r.dispute.map(|d| d.0)),
            )
        })?;
        if open.is_some() || self.msg_posted(&rec.dispute_msg)? {
            return Ok(());
        }
        let body = zbond_gov_core::escrow::EscBody::Dispute {
            setup_hash: sh,
            by: rec.seat as u64,
            evidence: hex32(&ok)?,
        };
        let env = crate::forum_chain::sign_envelope(&h.me, &cid, body.typ(), body.to_value());
        let id = f.submit(&env, &cid)?;
        rec.dispute_msg = Some(hex::encode(id));
        rec.note(format!(
            "forum chain: my DisputeOpen posted (msg {}); the chain draws the arbiter",
            &hex::encode(id)[..16]
        ));
        Ok(())
    }

    /// Once my own replay shows `ArbiterAssigned`: open the link chat to that arbiter (its published address must
    /// certify the assigned ID) and give it the case: the public setup v2 and my dispute statements.
    fn pump_case(&self, h: &Home, rec: &mut Rec, v: &View) -> R<()> {
        let sh = hex32(rec.setup_hash.as_deref().ok_or("no setup")?)?;
        let Some(a) = self.assigned_arbiter(&sh)? else {
            return Ok(());
        };
        let me = rec.seat;
        let l = link(&rec.deal, me)?;
        if rec.ids[2].is_empty() {
            if h.deal(&l).is_err() {
                h.add_deal(&hex32(&l)?, "buyer", &a.id, "escrow link: drawn arbiter")?;
            }
            let d = h.deal(&l)?;
            if d.peer != hex::encode(a.id) {
                return Err("the link chat to the arbiter exists with another peer".into());
            }
            if h.session(&l)?.is_none() {
                // DC-1 §1.1a: the arbiter's address certificate must be signed by the assigned ID
                h.open(&d)?;
            }
            rec.ids[2] = hex::encode(a.id);
            rec.note(format!(
                "forum chain: the lottery drew arbiter {}… (own replay); link chat opened, the case goes to it",
                &hex::encode(a.id)[..16]
            ));
            return Ok(());
        }
        if rec.ids[2] != hex::encode(a.id) {
            return Err("the arbiter in my record is not the one my own replay assigns — refusing to talk to it".into());
        }
        if !v.sent(me, 3, |x| matches!(x, EscMsg::SealedCase { .. })) {
            let setup = load_setup(h, &rec.deal).ok_or("no setup")?;
            let body = serde_json::to_vec(&setup.to_json().map_err(s)?).map_err(s)?;
            send_to(
                h,
                &rec.deal,
                me,
                3,
                &EscMsg::SealedCase {
                    seat: me,
                    setup: body,
                },
            )?;
            rec.note("the case (public setup v2) sent to the drawn arbiter");
        }
        let mine: Vec<EscMsg> = v
            .lines
            .iter()
            .filter(|l| {
                l.from == me
                    && matches!(&l.msg, EscMsg::Dispute { setup_hash, .. } if *setup_hash == sh)
            })
            .map(|l| l.msg.clone())
            .collect();
        let mut done: Vec<&EscMsg> = vec![];
        for m in &mine {
            if !done.contains(&m) && !v.sent(me, 3, |x| x == m) {
                send_to(h, &rec.deal, me, 3, m)?;
            }
            done.push(m);
        }
        Ok(())
    }

    /// Arbiter: take a sealed case (from a party's link chat, `link` = (seat, chat id, peer ID), or imported) only if
    /// my own replay shows `ArbiterAssigned` = me for its `setup_hash`, the parties and seals match the setup, and the
    /// escrow is not done. Stores the public setup and a seat-3 record (no share yet).
    fn take_case(
        &self,
        setup: &EscrowSetup,
        link_from: Option<(u8, String, [u8; 32])>,
    ) -> R<(String, [u8; 32])> {
        let e = self.eng()?;
        if setup.net.name() != e.chain.net().name() {
            return Err(format!(
                "the case is on {}, this zbondd runs {}",
                setup.net.name(),
                e.chain.net().name()
            ));
        }
        let b = setup
            .sealed
            .as_ref()
            .ok_or("not a sealed (v2) escrow setup")?;
        b.validate(setup).map_err(s)?;
        let sh = setup.setup_hash().map_err(s)?;
        let deal = hex::encode(setup.deal32);
        if let Some((seat, chat, peer)) = &link_from {
            let want = if *seat == em::SEAT_BUYER {
                b.buyer_id
            } else {
                b.seller_id
            };
            if *peer != want || link(&deal, *seat)? != *chat {
                return Err(
                    "the case came on a chat that is not this deal's link chat with that party"
                        .into(),
                );
            }
        }
        let me = self.home.lock().unwrap().me.id();
        let cid = self.forum_ref()?.with(|c| -> R<[u8; 32]> {
            if b.chain_id != c.cid {
                return Err("the setup is bound to another forum chain".into());
            }
            let r = c
                .st
                .escrows
                .get(&sh)
                .ok_or("own replay: this escrow is not on the forum chain")?;
            match r.arbiter {
                Some((a, _)) if a == me => {}
                Some(_) => return Err("REFUSED: own replay: the chain assigned another arbiter to this escrow".into()),
                None => return Err("REFUSED: own replay: no ArbiterAssigned for this escrow — the seat stays sealed and its pieces are released only to the arbiter the chain draws after a dispute".into()),
            }
            if r.done.is_some() {
                return Err("own replay: this escrow is done".into());
            }
            if r.buyer != b.buyer_id || r.seller != b.seller_id {
                return Err("on-chain parties differ from the setup".into());
            }
            for (i, sr) in r.seals.iter().enumerate() {
                if sr.as_ref().map(|x| x.c) != Some(b.vss[i]) {
                    return Err(format!(
                        "seal of dealer {} on chain does not commit to this setup",
                        i + 1
                    ));
                }
            }
            Ok(c.cid)
        })??;
        let h = self.home.lock().unwrap();
        if let Some(r) = load_rec(&h, &deal) {
            if r.seat == em::SEAT_ARBITER
                && r.setup_hash.as_deref() == Some(hex::encode(sh).as_str())
            {
                return Ok((deal, sh));
            }
            return Err("this deal already has another escrow record in this zbondd".into());
        }
        std::fs::create_dir_all(dir(&h)).map_err(s)?;
        write_atomic(
            &setup_path(&h, &deal),
            serde_json::to_string_pretty(&setup.to_json().map_err(s)?)
                .unwrap()
                .as_bytes(),
        )?;
        let mut rec = Rec {
            deal: deal.clone(),
            seat: em::SEAT_ARBITER,
            title: format!("sealed case {}", words(&sh)),
            ids: [
                hex::encode(b.buyer_id),
                hex::encode(b.seller_id),
                hex::encode(me),
            ],
            joined: true,
            setup_hash: Some(hex::encode(sh)),
            acked: true,
            forum: Some(hex::encode(cid)),
            ..Default::default()
        };
        rec.note(format!(
            "case taken: my own forum replay assigns me to setup {}",
            words(&sh)
        ));
        save_rec(&h, &rec)?;
        Ok((deal, sh))
    }

    /// `POST /api/escrow/sealed-case {setup}` (arbiter): take a case from its public setup JSON (same checks).
    pub(crate) fn import_case(&self, b: &Value) -> R<Value> {
        let j = match b.get("setup") {
            Some(Value::String(t)) => serde_json::from_str(t).map_err(s)?,
            Some(v) => v.clone(),
            None => return Err("missing setup".into()),
        };
        let setup = EscrowSetup::from_json(&j).map_err(s)?;
        let (deal, sh) = self.take_case(&setup, None)?;
        Ok(json!({ "deal": deal, "setup_hash": hex::encode(sh) }))
    }

    /// `POST /api/escrow/verify-ruling {deal, ruling}` (a party): does this hybrid ruling v2 count for my escrow, by
    /// my own replay's `ArbiterAssigned`? Read-only.
    pub(crate) fn verify_ruling(&self, b: &Value) -> R<Value> {
        let deal = deal_arg(b)?;
        let setup = {
            let h = self.home.lock().unwrap();
            load_setup(&h, &deal).ok_or("no setup")?
        };
        if setup.sealed.is_none() {
            return Err("not a sealed escrow".into());
        }
        let sh = setup.setup_hash().map_err(s)?;
        let j = match b.get("ruling") {
            Some(Value::String(t)) => serde_json::from_str(t).map_err(s)?,
            Some(v) => v.clone(),
            None => return Err("missing ruling".into()),
        };
        let r = zs::SealedRuling::from_json(&j).map_err(s)?;
        let a = self.assigned_arbiter(&sh)?;
        sealed_ruling_ok(&setup, &sh, Some(&r), a.as_ref(), r.outcome)?;
        Ok(json!({ "ok": true, "outcome": r.outcome.name(), "arbiter": hex::encode(r.arbiter_id) }))
    }

    /// `ArbRuled` of my case on the forum chain, when the chain elects arbiters (А-86) and it is not there yet.
    fn post_ruled(&self, sh: &[u8; 32], outcome: u8) -> R<Option<String>> {
        let f = self.forum_ref()?;
        let (cid, skip) = f.with(|c| {
            let off = c.g.escrow.as_ref().is_none_or(|e| e.elect.is_none());
            let done =
                c.st.escrows
                    .get(sh)
                    .is_none_or(|r| r.ruled.is_some() || r.done.is_some());
            (c.cid, off || done)
        })?;
        if skip {
            return Ok(None);
        }
        let body = zbond_gov_core::escrow::EscBody::ArbRuled {
            setup_hash: *sh,
            outcome: outcome as u64,
        };
        let env = crate::forum_chain::sign_envelope(
            &self.home.lock().unwrap().me,
            &cid,
            body.typ(),
            body.to_value(),
        );
        let id = f.submit(&env, &cid)?;
        Ok(Some(format!(
            "forum chain: ArbRuled posted (msg {})",
            &hex::encode(id)[..16]
        )))
    }

    /// My hybrid ruling v2 as the arbiter of a sealed escrow (signed by my zbondd identity = my forum ID).
    fn sealed_ruling(&self, setup: &EscrowSetup, o: MO) -> R<zs::SealedRuling> {
        sign_sealed_ruling(&self.home.lock().unwrap().me, setup, o)
    }

    /// Beneficiary of a seat-3 request in a sealed escrow: the arbiter's `SealedRuling` for exactly this request
    /// verifies under the keys of the arbiter MY replay assigns.
    fn check_sealed_request(
        &self,
        setup: &EscrowSetup,
        sh: &[u8; 32],
        v: &View,
        req: &Request,
    ) -> R<()> {
        let a = self.assigned_arbiter(sh)?;
        if a.is_none() {
            return sealed_ruling_ok(setup, sh, None, None, zo(req.outcome));
        }
        self.zc_tip_ok()?;
        let want = req.ruling_sig.ok_or("ruling signature missing")?;
        let r = v
            .lines
            .iter()
            .rev()
            .filter(|l| l.from == em::SEAT_ARBITER && for_setup(&l.msg, sh))
            .filter_map(|l| sealed_ruling_of(&l.msg))
            .find(|r| r.ed_sig == want)
            .ok_or("the arbiter's hybrid ruling for this request has not arrived")?;
        sealed_ruling_ok(setup, sh, Some(&r), a.as_ref(), zo(req.outcome))
    }

    /// А-62 (9): once the outcome of my sealed case is mined (my own Zcash view checks the txid I broadcast or a
    /// party announced against the setup), erase the seat-3 share and never rebuild it. Without the erasure the
    /// drawn arbiter and one party would keep 2 of 3 shares of the escrow address for good (a later payment to
    /// it). Erasure is best effort (overwrite, sync, unlink), as for the validators' old keys (А-39.4).
    fn erase_seat3_when_mined(&self, _eng: &Engine, rec: &mut Rec, v: &View) -> R<()> {
        let (path, setup) = {
            let h = self.home.lock().unwrap();
            (share_path(&h, &rec.deal), load_setup(&h, &rec.deal))
        };
        let Some(setup) = setup else { return Ok(()) };
        if !path.exists() {
            return Ok(());
        }
        let sh = setup.setup_hash().map_err(s)?;
        let announced = v.lines.iter().rev().find_map(|l| match &l.msg {
            EscMsg::Done {
                setup_hash,
                outcome,
                txid,
            } if *setup_hash == sh => Some((*outcome, *txid)),
            _ => None,
        });
        let mine = rec.result.as_ref().and_then(|(_, t)| hex32(t).ok());
        let Some((hint, txid)) = announced
            .map(|(o, t)| (Some(o), t))
            .or(mine.map(|t| (None, t)))
        else {
            return Ok(());
        };
        let Some(x) = self.verify_any(&setup, &txid, hint.map(zo))? else {
            return Ok(());
        };
        if let Ok(len) = std::fs::metadata(&path).map(|m| m.len()) {
            if let Ok(f) = std::fs::OpenOptions::new().write(true).open(&path) {
                use std::io::Write;
                let mut f = f;
                let _ = f.write_all(&vec![0u8; len as usize]);
                let _ = f.sync_all();
            }
        }
        std::fs::remove_file(&path).map_err(s)?;
        rec.seat3_erased = true;
        rec.note(format!(
            "outcome {} mined at height {}: seat-3 share erased (best effort); it is not rebuilt",
            zo_name(x.outcome),
            x.height
        ));
        Ok(())
    }

    /// Arbiter of a sealed case: once `t_seal` validators released their pieces to me, reconstruct seat 3
    /// (`[s_3]G = Y_3` against the setup's commitments) and keep it 0600 like any other share.
    fn pump_reconstruct(&self, h: &Home, rec: &mut Rec) -> R<()> {
        if share_path(h, &rec.deal).exists() {
            return Ok(());
        }
        let setup = load_setup(h, &rec.deal).ok_or("no setup")?;
        let b = setup.sealed.as_ref().ok_or("not a sealed escrow")?;
        let sh = setup.setup_hash().map_err(s)?;
        let me = h.me.id();
        type Rel = Vec<(u64, [Vec<u8>; 2])>;
        let (cid, t, pubs, rel) = self.forum_ref()?.with(
            |c| -> R<([u8; 32], u64, Vec<zbond_escrow_seal::SealPub>, Rel)> {
                let cfg =
                    c.g.escrow
                        .as_ref()
                        .ok_or("the forum chain has no escrow committee")?;
                let r = c
                    .st
                    .escrows
                    .get(&sh)
                    .ok_or("own replay: escrow not on chain")?;
                if r.arbiter.map(|x| x.0) != Some(me) {
                    return Err("REFUSED: own replay: I am not the assigned arbiter of this escrow (or none is assigned yet): nothing to collect".into());
                }
                let mut pubs = vec![];
                for (i, sr) in r.seals.iter().enumerate() {
                    let sr = sr
                        .as_ref()
                        .ok_or(format!("seal of dealer {} not on chain", i + 1))?;
                    if sr.c != b.vss[i] {
                        return Err(format!(
                            "seal of dealer {} commits to other coefficients than the setup",
                            i + 1
                        ));
                    }
                    pubs.push(
                        zbond_escrow_seal::SealPub::from_bytes(&sr.c, &sr.d)
                            .map_err(|e| format!("seal of dealer {}: {e:?}", i + 1))?,
                    );
                }
                let mut rel = vec![];
                for id in r.releases.values() {
                    if let Some(zbond_gov_core::escrow::EscBody::Release { seat, enc, .. }) =
                        chain_body(c, id)
                    {
                        rel.push((seat, enc));
                    }
                }
                Ok((c.cid, cfg.t_seal, pubs, rel))
            },
        )??;
        if (rel.len() as u64) < t {
            rec.note(format!(
                "waiting for the validators' releases of seat 3: {} of {t}",
                rel.len()
            ));
            return Ok(());
        }
        let pubs: [zbond_escrow_seal::SealPub; 2] = pubs.try_into().map_err(|_| "two seals")?;
        let gr = b.group().map_err(s)?;
        let (s3, rejected) =
            zbond_escrow_seal::arbiter_reconstruct(&h.me, &me, &cid, &sh, &gr, &pubs, t, &rel)
                .map_err(|e| {
                    format!(
                        "cannot reconstruct seat 3 from {} release(s): {e:?}",
                        rel.len()
                    )
                })?;
        let kp = zs::key_package(&setup, Role::Arbiter, &s3).map_err(s)?;
        en::write_share(&share_path(h, &rec.deal), &setup, Role::Arbiter, &kp).map_err(s)?;
        rec.note(format!(
            "seat 3 reconstructed from {} validator release(s) (rejected pieces {rejected:?}); [s_3]G = Y_3; share saved 0600",
            rel.len()
        ));
        Ok(())
    }

    /// Arbiter (with `--node`): accept the link chats that parties of a case MY replay assigns to me open, and take
    /// the `SealedCase` they send. No other invitation is touched: each live case brings one link chat from each of
    /// its parties, so a party's further invitation (say, a new deal of its own with me) waits for "Open chat" as usual.
    fn arbiter_intake(&self, ev: &mut Vec<Value>) {
        let Some(f) = self.forum() else { return };
        let me = self.home.lock().unwrap().me.id();
        // party ID -> my live (not done) cases with it; setup hashes of my cases that are done on chain
        let Ok((mine, done)) = f.with(|c| {
            let mut n: BTreeMap<String, usize> = BTreeMap::new();
            let mut done = BTreeSet::new();
            for (sh, r) in &c.st.escrows {
                if !r.arbiter.is_some_and(|a| a.0 == me) {
                    continue;
                }
                if r.done.is_some() {
                    done.insert(hex::encode(sh));
                    continue;
                }
                for p in [r.buyer, r.seller] {
                    *n.entry(hex::encode(p)).or_default() += 1;
                }
            }
            (n, done)
        }) else {
            return;
        };
        if mine.is_empty() {
            return;
        }
        let mut cases = vec![];
        {
            let h = self.home.lock().unwrap();
            // the link chats I already took, per party: those of a case done on chain no longer count; the others do,
            // also before their case arrived in them
            let closed: BTreeSet<String> = all_recs(&h)
                .iter()
                .filter(|r| {
                    r.seat == em::SEAT_ARBITER
                        && r.setup_hash.as_ref().is_some_and(|x| done.contains(x))
                })
                .flat_map(|r| [link(&r.deal, 1).ok(), link(&r.deal, 2).ok()])
                .flatten()
                .collect();
            let mut have: BTreeMap<String, usize> = BTreeMap::new();
            for d in h.deals() {
                if d.role == "seller" && d.title == SEALED_LINK && !closed.contains(&d.deal) {
                    *have.entry(d.peer).or_default() += 1;
                }
            }
            for (d, b) in h.invitations() {
                let Some(&n) = mine.get(&b) else { continue };
                if have.get(&b).copied().unwrap_or(0) >= n {
                    continue;
                }
                if let (Ok(d32), Ok(b32)) = (hex32(&d), hex32(&b)) {
                    if h.add_deal(&d32, "seller", &b32, SEALED_LINK).is_ok() {
                        *have.entry(b).or_default() += 1;
                        ev.push(json!({ "type": "escrow_case_link", "link": d }));
                    }
                }
            }
            let known: BTreeSet<String> = all_recs(&h)
                .iter()
                .filter(|r| r.seat == em::SEAT_ARBITER)
                .flat_map(|r| [link(&r.deal, 1).ok(), link(&r.deal, 2).ok()])
                .flatten()
                .collect();
            for d in h.deals().into_iter().filter(|d| {
                d.role == "seller" && mine.contains_key(&d.peer) && !known.contains(&d.deal)
            }) {
                let found = h
                    .log(&d.deal)
                    .into_iter()
                    .filter(|l| l.kind == KIND_ESCROW && l.d == 0)
                    .find_map(
                        |l| match hex::decode(&l.raw).ok().map(|b| EscMsg::parse(&b)) {
                            Some(Ok(EscMsg::SealedCase { seat, setup })) => Some((seat, setup)),
                            _ => None,
                        },
                    );
                if let Some((seat, setup)) = found {
                    cases.push((seat, d.deal.clone(), d.peer.clone(), setup));
                }
            }
        }
        for (seat, chat, peer, bytes) in cases {
            let r = serde_json::from_slice::<Value>(&bytes)
                .map_err(s)
                .and_then(|j| EscrowSetup::from_json(&j).map_err(s))
                .and_then(|st| self.take_case(&st, Some((seat, chat.clone(), hex32(&peer)?))));
            match r {
                Ok((deal, sh)) => ev.push(
                    json!({ "type": "escrow_case", "deal": deal, "setup_hash": hex::encode(sh) }),
                ),
                Err(e) => {
                    ev.push(json!({ "type": "escrow_case_refused", "link": chat, "error": e }))
                }
            }
        }
    }
}

/// The collateral line of a console window (empty without a collateral).
fn collateral_line(collateral: u64, seat: u8) -> String {
    if collateral == 0 {
        // the buyer is told before it pays: without a guarantee nothing of the seller's can compensate it
        return if seat == 1 {
            "  WARNING    no seller guarantee: if the seller cheats, nothing of the seller's can compensate you (ask for one\n             with the safe's \"Ask the seller for a guarantee\" before you set it up)\n".to_string()
        } else {
            String::new()
        };
    }
    let who = match seat {
        2 => "YOU (the seller) deposit it into the escrow before the buyer pays",
        1 => "the seller deposits it before you pay; you pay only once it is in the escrow",
        _ => "the seller deposits it before the buyer pays",
    };
    format!(
        "  collateral {} ZEC ({collateral} zat), D-85 seller collateral: {who};\n             returned to the seller on release or refund; only an arbiter ruling compensate:<damage> pays up to all of it to the buyer\n",
        fmt_zec(collateral)
    )
}

/// What a party deposits: (value, memo domain, memo hash, window title). The buyer pays the deal amount, and with a
/// collateral only once the seller's collateral is confirmed in the escrow (own lightwalletd); the seller pays the
/// collateral (D-85). Anyone else, or a seller without a collateral, deposits nothing.
fn deposit_plan(
    e: &Engine,
    setup: &EscrowSetup,
    seat: u8,
) -> R<(u64, &'static str, [u8; 32], &'static str)> {
    match seat {
        1 => {
            if setup.collateral > 0 {
                let have = e.chain.status(setup)?.collateral_unspent(MIN_CONF);
                if have < setup.collateral {
                    return Err(format!(
                        "the seller's collateral is not in the escrow yet: {have} of {} zat (≥ {MIN_CONF} conf) — pay only after it is",
                        setup.collateral
                    ));
                }
            }
            Ok((
                setup.amount,
                ze::DOM_DEPOSIT,
                setup.deposit_memo_hash().map_err(s)?,
                "DEPOSIT INTO THE ESCROW",
            ))
        }
        2 if setup.collateral > 0 => Ok((
            setup.collateral,
            ze::DOM_COLLATERAL,
            setup.collateral_memo_hash().map_err(s)?,
            "DEPOSIT YOUR SELLER COLLATERAL INTO THE ESCROW (D-85)",
        )),
        _ => {
            Err("only the buyer deposits (and the seller, when the escrow has a collateral)".into())
        }
    }
}

fn zo_name(o: ZO) -> String {
    o.name()
}

/// My consent for `o`: the requester's explicit line (buyer confirms receipt / seller agrees refund / arbiter's own
/// ruling); the beneficiary's outcome is in its favour.
fn consent(
    seat: u8,
    o: MO,
    requester: bool,
    d: &Daemon,
    setup: &EscrowSetup,
    sh: &[u8; 32],
) -> R<Consent> {
    Ok(match (seat, o) {
        (1, MO::Release) if requester => Consent::Buyer {
            confirms_receipt: true,
        },
        (1, MO::Refund | MO::Compensate(_)) => Consent::Buyer {
            confirms_receipt: false,
        },
        (2, MO::Refund) if requester => Consent::Seller {
            agrees_refund: true,
        },
        (2, MO::Release) => Consent::Seller {
            agrees_refund: false,
        },
        (3, _) if setup.sealed.is_some() => {
            // А-60.3: my hybrid ruling and the assignment of MY OWN replay (refused by the policy without one)
            let r = d.sealed_ruling(setup, o)?;
            Consent::ArbiterSealed {
                ruling: Some(r),
                assigned: d.assigned_arbiter(sh)?,
            }
        }
        (3, _) => {
            let h = d.home.lock().unwrap();
            let r = Ruling::sign(&d.ruling_key(&h)?, *sh, zo(o));
            r.verify(setup)?;
            Consent::Arbiter { ruling: Some(r) }
        }
        _ => {
            return Err(format!(
                "the {} does not sign {} here",
                seat_name(seat),
                o.name()
            ))
        }
    })
}

/// Requester's last step: my round 2 (consumes my nonces), aggregate both shares per spend under `rk` (each share is
/// verified by FROST), apply, extract with full verification, broadcast.
fn finish(
    eng: &Engine,
    setup: &EscrowSetup,
    me: u8,
    sess: &mut SignSess,
    c1: &[Vec<u8>],
    c2: &[Vec<u8>],
) -> R<[u8; 32]> {
    let seat = sess
        .seat
        .take()
        .ok_or("nonces already used (replayed Round2?)")?;
    let theirs = en::de_commitments(c1).map_err(s)?;
    let their_shares = en::de_shares(c2).map_err(s)?;
    let comms = en::commitment_sets((me, &sess.my_comms), (sess.cosigner, &theirs)).map_err(s)?;
    let mine = seat.sign(&comms).map_err(s)?;
    let shares = en::share_sets((me, &mine), (sess.cosigner, &their_shares)).map_err(s)?;
    let sigs = frost_spend::aggregate_all(&sess.sighash, &sess.spends, &comms, &shares, &setup.pkp)
        .map_err(s)?;
    let pczt = Pczt::parse(&sess.pczt).map_err(|e| format!("PCZT parse: {e:?}"))?;
    let signed = frost_spend::apply(pczt, &sess.sighash, &sess.spends, &sigs).map_err(s)?;
    eng.chain.broadcast(signed)
}

/// zat → "1.23456789" ZEC (trailing zeros dropped).
fn zec(zat: u64) -> String {
    let s = format!("{}.{:08}", zat / 100_000_000, zat % 100_000_000);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pump_save_keeps_a_concurrent_write() {
        let before = json!({"deal": "d", "dispute_ok": null, "result": null, "events": ["a"], "cosigned": []});
        // the pump appended a note and set its result
        let pump = json!({"deal": "d", "dispute_ok": null, "result": ["release", "t1"], "events": ["a", "pump"], "cosigned": []});
        // meanwhile a console approval saved a dispute and a co-sign mark
        let disk = json!({"deal": "d", "dispute_ok": "x", "result": null, "events": ["a", "console"], "cosigned": ["s1"]});
        let m = merge_rec_json(&before, &pump, disk);
        assert_eq!(m["dispute_ok"], "x", "the approval's field survives");
        assert_eq!(
            m["cosigned"],
            json!(["s1"]),
            "a field the pump did not touch is kept"
        );
        assert_eq!(
            m["result"],
            json!(["release", "t1"]),
            "the pump's own change is applied"
        );
        assert_eq!(
            m["events"],
            json!(["a", "console", "pump"]),
            "both appends are kept"
        );
    }

    #[test]
    fn channels_cover_every_pair() {
        let d = "11".repeat(32);
        assert_eq!(channel(&d, 1, 2).unwrap(), (d.clone(), 0));
        assert_eq!(channel(&d, 2, 1).unwrap(), (d.clone(), 1));
        assert_eq!(channel(&d, 1, 3).unwrap().0, channel(&d, 3, 1).unwrap().0);
        assert_eq!(channel(&d, 2, 3).unwrap().0, channel(&d, 3, 2).unwrap().0);
        assert_ne!(channel(&d, 1, 3).unwrap().0, channel(&d, 2, 3).unwrap().0);
        assert_eq!(channel(&d, 1, 3).unwrap().1, 0);
        assert_eq!(channel(&d, 3, 1).unwrap().1, 1);
        assert!(channel(&d, 1, 1).is_err());
    }

    /// A sealed (v2) setup from the two-dealer DKG in two temp dirs, bound to a demo forum genesis.
    fn sealed_setup() -> EscrowSetup {
        let (g, _) = zbond_devnet::keys::demo_genesis_full(
            "zbondd-sealed-unit",
            zbond_devnet::keys::demo_params(),
            zbond_devnet::keys::TREASURY_UFVK,
            zbond_devnet::keys::ANCHOR_IVK,
            "zbondd-unit",
            true,
        )
        .unwrap();
        let n = ZNet::Regtest(zbond_testnet::network::regtest_default());
        let ua = |seed: u8| {
            let a = orchard::keys::FullViewingKey::from(
                &orchard::keys::SpendingKey::from_bytes([seed; 32]).unwrap(),
            )
            .address_at(0u32, orchard::keys::Scope::External);
            zbond_testnet::treasury::encode_ua(&n, &a).unwrap()
        };
        let inp = DkgInputs {
            net: n,
            params: SetupParams {
                deal32: [0xD1; 32],
                terms_hash: [0x7E; 32],
                amount: 100_000_000,
                collateral: 0,
                fee_cap: 50_000,
                arb_fee_cap: 0,
                birthday: 120,
                seller_ua: ua(2),
                buyer_ua: ua(1),
                arbiter_id: [0; 32],
            },
            chain_id: g.chain_id(),
            buyer_id: [0x21; 32],
            seller_id: [0x22; 32],
        };
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base = std::env::temp_dir().join(format!("zbondd-sealed-{}-{t}", std::process::id()));
        for k in 0..64 {
            let (bd, sd) = (base.join(format!("b{k}")), base.join(format!("s{k}")));
            std::fs::create_dir_all(&bd).unwrap();
            std::fs::create_dir_all(&sd).unwrap();
            let (b, sl) = (Role::Buyer, Role::Seller);
            zs::dkg_start(&bd, b, &inp).unwrap();
            zs::dkg_start(&sd, sl, &inp).unwrap();
            zs::dkg_reveal(&bd, b, &sd.join("seller.dkg-commit.json")).unwrap();
            zs::dkg_reveal(&sd, sl, &bd.join("buyer.dkg-commit.json")).unwrap();
            if zs::dkg_share(&bd, b, &sd.join("seller.dkg-reveal.json")).is_err() {
                continue; // odd ỹ: both rerun
            }
            zs::dkg_share(&sd, sl, &bd.join("buyer.dkg-reveal.json")).unwrap();
            let c = zbond_devnet::chain::Chain::new(g.clone());
            let keys = SeatKeys {
                epoch: 0,
                keys: zbond_gov_core::escrow::seat_keys_at(&c.g, &c.st, 0),
            };
            let f = zs::dkg_finish(
                &bd,
                b,
                &sd.join("seller.dkg-to-buyer.share.json"),
                &sd.join("seller.dkg-reveal.json"),
                &g,
                Some(&keys),
            )
            .unwrap();
            let _ = std::fs::remove_dir_all(&base);
            return f.setup;
        }
        panic!("no even group key in 64 attempts");
    }

    fn assigned(p: &zbond_deal_chat::Party) -> zs::AssignedArbiter {
        zs::AssignedArbiter {
            id: p.id(),
            ed_pk: p.public().sig.ed_pk,
            mldsa_pk: p.public().sig.mldsa_pk.clone(),
            fee: 0,
            payout: String::new(),
            slashed: false,
        }
    }

    /// А-60.3 signer policy of a party asked to co-sign a seat-3 request of a sealed escrow.
    #[test]
    fn sealed_ruling_counts_only_from_the_assigned_arbiter() {
        let setup = sealed_setup();
        let sh = setup.setup_hash().unwrap();
        let judge = zbond_deal_chat::Party::from_seed(&[0x31; 32]);
        let other = zbond_deal_chat::Party::from_seed(&[0x32; 32]);
        let r = sign_sealed_ruling(&judge, &setup, MO::Refund).unwrap();
        // the zbondd identity's ruling is a valid v2 ruling of that forum ID
        r.verify(&setup, &assigned(&judge)).unwrap();
        // a SealedRuling message round-trips to the same ruling
        let m = EscMsg::SealedRuling {
            setup_hash: sh,
            outcome: MO::Refund,
            arbiter_id: r.arbiter_id,
            ed_sig: r.ed_sig,
            mldsa_sig: r.mldsa_sig.clone(),
        };
        let back = sealed_ruling_of(&EscMsg::parse(&m.encode().unwrap()).unwrap()).unwrap();
        assert_eq!(back, r);
        // before ArbiterAssigned: refused, whoever signed
        let e = sealed_ruling_ok(&setup, &sh, Some(&r), None, ZO::Refund).unwrap_err();
        assert!(e.contains("no ArbiterAssigned"), "{e}");
        // the assigned arbiter: the named outcome only
        sealed_ruling_ok(&setup, &sh, Some(&r), Some(&assigned(&judge)), ZO::Refund).unwrap();
        let e = sealed_ruling_ok(&setup, &sh, Some(&r), Some(&assigned(&judge)), ZO::Release)
            .unwrap_err();
        assert!(e.contains("names refund"), "{e}");
        // a ruling signed by a key that is not the assigned arbiter's
        let forged = sign_sealed_ruling(&other, &setup, MO::Refund).unwrap();
        let e = sealed_ruling_ok(
            &setup,
            &sh,
            Some(&forged),
            Some(&assigned(&judge)),
            ZO::Refund,
        )
        .unwrap_err();
        assert!(e.contains("not by the arbiter assigned"), "{e}");
        // the assigned arbiter's ID with another key's signatures
        let mut spoof = forged.clone();
        spoof.arbiter_id = judge.id();
        let e = sealed_ruling_ok(
            &setup,
            &sh,
            Some(&spoof),
            Some(&assigned(&judge)),
            ZO::Refund,
        )
        .unwrap_err();
        assert!(e.contains("does not verify"), "{e}");
        // no ruling at all
        assert!(sealed_ruling_ok(&setup, &sh, None, Some(&assigned(&judge)), ZO::Refund).is_err());
    }
}
