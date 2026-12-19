//! Real Zcash side of the devnet (testnet or local regtest) behind `TreasuryView`: `zbond_testnet::view::TestnetView`
//! = the escrow layer's `EscrowView` over lightwalletd. Built with feature `testnet`; the mock stays the default.
//!
//! What binds the devnet to the real treasury: the genesis field `treasury_ufvk` holds the real UFVK. Every node,
//! `zbond-verify` and `zbond-signer` read it from genesis and scan with it through **their own** lightwalletd
//! connection (A-9.1); `treasury.public.json` must carry the same UFVK and gives the scan start (birthday).
//!
//! Step 2 (spending, [`step2`], feature `testnet`): member-wallet fee/bond payments with the binary `FeePay` memo,
//! the treasury payout (PCZT → each seat's own `policy_check` → FROST 2-of-3 with the rerandomized key →
//! broadcast), and the payout check of `zbond-verify`.
//!
//! Anchors (§10 p. 4, feature `testnet`): the genesis field `anchor_ivk` holds the UFVK of a single-key **anchor
//! wallet** (`zbond genesis --anchor-wallet FILE`); the leader (`zbond-node --anchor-wallet FILE`) sends each due anchor
//! as a 0-zat self-payment with the binary `Anchor` memo ([`step2::spawn_anchorer`]); `zbond-verify` scans that UFVK
//! through its own lightwalletd connection ([`scan_anchors`]) and checks the memos against its own replay.

use std::path::{Path, PathBuf};

use serde_json::{json, Value as J};
use zbond_gov_core::Genesis;
use zbond_gov_zcash::TreasuryView;

/// Message for the mock-only endpoints in real mode (the mock wallet, mock mining, the mock FROST payout).
pub const STEP2: &str = "real Zcash mode (testnet/regtest): the mock wallet, mock mining and the mock payout are disabled; \
fees/bonds are paid from a member wallet (<demo>/wallets/<user>.wallet.json, `zbond-testnet wallet`), the payout is a real \
FROST spend (`zbond execute`), deposits come from a real wallet (memo: `zbond-testnet memo-for`)";

/// File in the demo dir that tells `zbond` / `zbond-signer` to re-check with the real source.
pub const ZCASH_JSON: &str = "zcash.json";

/// The real Zcash view of one process.
pub struct RealZc {
    pub view: Box<dyn TreasuryView + Send>,
    /// Treasury birthday: scan start of the observer.
    pub birthday: u64,
    pub lightwalletd: String,
    pub network: String,
    /// Where it came from (the payout and the payout check open their own connections from it).
    pub spec: RealSpec,
}

/// Where to look: lightwalletd URL + the treasury's public file (or its key directory).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RealSpec {
    pub lightwalletd: String,
    pub treasury: PathBuf,
    pub ca_file: Option<PathBuf>,
}

impl RealSpec {
    /// From `--zcash lightwalletd=URL` and `--treasury-keys DIR|FILE` (or `--treasury-public FILE`).
    pub fn from_flags(
        zcash: Option<&str>,
        treasury: Option<&str>,
        ca_file: Option<&str>,
    ) -> Result<Option<RealSpec>, String> {
        match (zcash, treasury) {
            (None, None) => Ok(None),
            (Some(z), Some(t)) => {
                let url = z
                    .strip_prefix("lightwalletd=")
                    .ok_or("--zcash expects lightwalletd=URL (or omit it for the mock)")?;
                Ok(Some(RealSpec {
                    lightwalletd: url.to_string(),
                    treasury: PathBuf::from(t),
                    ca_file: ca_file.map(PathBuf::from),
                }))
            }
            (Some(_), None) => Err(
                "--zcash lightwalletd=URL needs --treasury-keys DIR (or --treasury-public FILE)"
                    .into(),
            ),
            (None, Some(_)) => {
                Err("--treasury-keys/--treasury-public needs --zcash lightwalletd=URL".into())
            }
        }
    }

    pub fn to_json(&self) -> J {
        json!({"lightwalletd": self.lightwalletd, "treasury_public": self.treasury, "ca_file": self.ca_file})
    }

    pub fn from_json(j: &J) -> Result<RealSpec, String> {
        Ok(RealSpec {
            lightwalletd: j["lightwalletd"]
                .as_str()
                .ok_or("zcash.json: lightwalletd")?
                .to_string(),
            treasury: PathBuf::from(
                j["treasury_public"]
                    .as_str()
                    .ok_or("zcash.json: treasury_public")?,
            ),
            ca_file: j["ca_file"].as_str().map(PathBuf::from),
        })
    }

    /// `<demo>/zcash.json`, if the demo dir was created for real Zcash.
    pub fn from_demo(demo: &Path) -> Result<Option<RealSpec>, String> {
        let p = demo.join(ZCASH_JSON);
        if !p.exists() {
            return Ok(None);
        }
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Self::from_json(&serde_json::from_str(&t).map_err(|e| e.to_string())?).map(Some)
    }
}

/// Does the genesis bind a real treasury (a ZIP-316 UFVK) rather than the mock placeholder?
pub fn genesis_is_real(g: &Genesis) -> bool {
    g.treasury_ufvk.starts_with("uview") && !g.treasury_ufvk.ends_with("-MOCK")
}

/// Checks mode consistency: real genesis ⇔ real source.
pub fn check_mode(g: &Genesis, real: bool) -> Result<(), String> {
    match (genesis_is_real(g), real) {
        (true, false) => Err("this genesis binds a real Zcash treasury: run with --zcash lightwalletd=URL --treasury-keys DIR".into()),
        (false, true) => Err("this genesis uses the mock treasury: drop --zcash (or create a genesis with `zbond genesis --treasury-public …`)".into()),
        _ => Ok(()),
    }
}

/// Opens the real view for genesis `g` (feature `testnet`).
#[cfg(feature = "testnet")]
pub fn open(spec: &RealSpec, g: &Genesis) -> Result<RealZc, String> {
    use zbond_testnet::lwd::LwdConfig;
    let public = zbond_testnet::treasury::load_public(&spec.treasury).map_err(|e| e.to_string())?;
    if public.ufvk != g.treasury_ufvk {
        return Err(format!(
            "{}: UFVK differs from genesis.treasury_ufvk — wrong treasury for this devnet",
            spec.treasury.display()
        ));
    }
    let cfg = LwdConfig {
        url: spec.lightwalletd.clone(),
        net: public.net,
        ca_file: spec.ca_file.clone(),
    };
    let conf = g.params.zc_conf.max(1);
    let view = zbond_testnet::view::TestnetView::connect(&cfg, &public, conf)
        .map_err(|e| e.to_string())?;
    Ok(RealZc {
        view: Box::new(view),
        birthday: public.birthday,
        lightwalletd: spec.lightwalletd.clone(),
        network: public.net.name().to_string(),
        spec: spec.clone(),
    })
}

#[cfg(not(feature = "testnet"))]
pub fn open(_spec: &RealSpec, _g: &Genesis) -> Result<RealZc, String> {
    Err("this binary was built without real Zcash support: cargo build -p zbond-devnet --features testnet".into())
}

/// UFVK from a treasury public file (for `zbond genesis --treasury-public`), checked (feature `testnet`).
#[cfg(feature = "testnet")]
pub fn treasury_ufvk(path: &Path) -> Result<(String, String), String> {
    let p = zbond_testnet::treasury::load_public(path).map_err(|e| e.to_string())?;
    Ok((p.ufvk, p.net.name().to_string()))
}

#[cfg(not(feature = "testnet"))]
pub fn treasury_ufvk(_path: &Path) -> Result<(String, String), String> {
    Err("built without feature `testnet`".into())
}

/// UFVK of an anchor wallet file for genesis `anchor_ivk` (feature `testnet`); the wallet must be on `network`.
#[cfg(feature = "testnet")]
pub fn anchor_ufvk(wallet: &Path, network: &str) -> Result<String, String> {
    let w = zbond_testnet::wallet::MemberWallet::load(wallet)
        .map_err(|e| format!("anchor wallet {}: {e}", wallet.display()))?;
    if w.net.name() != network {
        return Err(format!(
            "anchor wallet is for {}, the treasury for {network}",
            w.net.name()
        ));
    }
    w.ufvk().map_err(|e| e.to_string())
}

#[cfg(not(feature = "testnet"))]
pub fn anchor_ufvk(_wallet: &Path, _network: &str) -> Result<String, String> {
    Err("built without feature `testnet`".into())
}

/// `zbond-verify`, real mode: the verifier's own scan of the genesis anchor UFVK from the treasury birthday.
/// Returns the outputs to the anchor address, the Zcash tip of the scan and a description of the source.
#[cfg(feature = "testnet")]
pub fn scan_anchors(
    z: &RealZc,
    g: &Genesis,
) -> Result<(Vec<crate::verify::AnchorFound>, u64, String), String> {
    step2::scan_anchors(z, g)
}

#[cfg(not(feature = "testnet"))]
pub fn scan_anchors(
    _z: &RealZc,
    _g: &Genesis,
) -> Result<(Vec<crate::verify::AnchorFound>, u64, String), String> {
    Err("built without feature `testnet`, cannot scan real anchors".into())
}

/// Starts the anchor worker of a real-mode leader (feature `testnet`). Returns a line for the log.
#[cfg(feature = "testnet")]
pub fn spawn_anchorer(
    node: std::sync::Arc<std::sync::Mutex<crate::node::Node>>,
    wallet: &Path,
) -> Result<String, String> {
    step2::spawn_anchorer(node, wallet)
}

#[cfg(not(feature = "testnet"))]
pub fn spawn_anchorer(
    _node: std::sync::Arc<std::sync::Mutex<crate::node::Node>>,
    _wallet: &Path,
) -> Result<String, String> {
    Err("built without feature `testnet`".into())
}

/// Step 2: spending on the real chain (feature `testnet`).
#[cfg(feature = "testnet")]
pub mod step2 {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use zbond_gov_core::memo;
    use zbond_gov_core::state::PendingSpend;
    use zbond_gov_zcash::escrow::memo_for;
    use zbond_testnet::frost_spend::{aggregate_all, apply, spends_to_sign, SeatSession};
    use zbond_testnet::lwd::{LightwalletdSource, LwdConfig};
    use zbond_testnet::treasury::{self, TreasuryPublic};
    use zbond_testnet::wallet::MemberWallet;
    use zbond_testnet::{payout, txid_display};

    use super::RealSpec;
    use crate::client::Api;
    use crate::signer::TreasurySigner;

    /// Largest fee a treasury seat signs (P9): ZIP-317 for up to 10 logical actions.
    pub const FEE_MAX: u64 = 50_000;

    fn s(e: impl std::fmt::Display) -> String {
        e.to_string()
    }

    /// `<demo>/wallets/<user>.wallet.json`.
    pub fn wallet_path(demo: &Path, user: &str) -> PathBuf {
        demo.join("wallets").join(format!("{user}.wallet.json"))
    }

    pub fn public(spec: &RealSpec) -> Result<TreasuryPublic, String> {
        treasury::load_public(&spec.treasury).map_err(s)
    }

    pub fn connect(spec: &RealSpec, p: &TreasuryPublic) -> Result<LightwalletdSource, String> {
        LightwalletdSource::connect(&LwdConfig {
            url: spec.lightwalletd.clone(),
            net: p.net,
            ca_file: spec.ca_file.clone(),
        })
        .map_err(s)
    }

    /// Raw 43-byte Orchard receiver of a UA on the treasury's network (the `to` of a real `BudgetSpend`).
    pub fn recipient_raw(spec: &RealSpec, ua: &str) -> Result<[u8; 43], String> {
        let p = public(spec)?;
        let a = treasury::decode_orchard_ua(&p.net, ua).map_err(s)?;
        let fvk = p.fvk().map_err(s)?;
        if fvk.scope_for_address(&a).is_some() {
            return Err("the recipient is the treasury itself".into());
        }
        Ok(a.to_raw_address_bytes())
    }

    /// Pays `value` zat from `user`'s member wallet to the treasury with memo `h ‖ 0^480`. Returns `(txid, action)`.
    pub fn pay_fee(
        demo: &Path,
        spec: &RealSpec,
        user: &str,
        value: u64,
        memo_hash: [u8; 32],
    ) -> Result<([u8; 32], u16), String> {
        let p = public(spec)?;
        let wp = wallet_path(demo, user);
        let w = MemberWallet::load(&wp)
            .map_err(|e| format!("{user}: member wallet {}: {e}", wp.display()))?;
        let src = connect(spec, &p)?;
        let to = treasury::decode_orchard_ua(&p.net, &p.ua).map_err(s)?;
        let sent = w
            .send(&src, &to, value, memo_for(memo_hash), 1)
            .map_err(|e| format!("{user}: payment: {e}"))?;
        eprintln!(
            "zbond: {user}: paid {value} zat to the treasury, tx {} action {} (fee {})",
            txid_display(&sent.txid),
            sent.action_idx,
            sent.fee
        );
        Ok((sent.txid, sent.action_idx))
    }

    /// The signer's own view of the Zcash tip and the consensus branch at it (fresh `GetLightdInfo`).
    pub fn own_tip_branch(spec: &RealSpec, p: &TreasuryPublic) -> Result<(u64, u32), String> {
        let src = connect(spec, p)?;
        let info = src.refresh_info().map_err(s)?;
        let branch = u32::from_str_radix(&info.consensus_branch_id, 16)
            .map_err(|_| "consensus branch id")?;
        let (tip, _) = src.latest().map_err(s)?;
        Ok((tip, branch))
    }

    /// Real treasury payout of the approved decision `pid`. The coordinator (this CLI) builds and proves the PCZT;
    /// each seat in `signers` replays the chain itself, runs `policy_check` on its own state, journal and Zcash
    /// view, and only then takes part in FROST. Returns `(txid, change action index, log)`.
    pub fn execute(
        api: &dyn Api,
        demo: &Path,
        cid: &[u8; 32],
        pid: &[u8; 32],
        ps: &PendingSpend,
        signers: &str,
        min_conf: u64,
    ) -> Result<([u8; 32], u64, String), String> {
        let spec = RealSpec::from_demo(demo)?.ok_or("not a real-Zcash demo dir")?;
        let p = public(&spec)?;
        let src = connect(&spec, &p)?;
        let to_raw: [u8; 43] = ps
            .to
            .as_slice()
            .try_into()
            .map_err(|_| "decision recipient is not a 43-byte Orchard address")?;
        let to =
            Option::<orchard::Address>::from(orchard::Address::from_raw_address_bytes(&to_raw))
                .ok_or("decision recipient is not a valid Orchard address")?;
        let payout_memo = memo_for(memo::payout_to(cid, pid, ps.amount, &ps.to));
        let change_memo = memo_for(memo::change(cid, pid));
        let t0 = std::time::Instant::now();
        let prep = payout::prepare(&src, &p, &to, ps.amount, payout_memo, change_memo, min_conf)
            .map_err(|e| format!("payout PCZT: {e}"))?;
        let mut log = format!(
            "coordinator: PCZT built and proven in {:.1?}: {} treasury note(s) ({} zat), anchor at height {}, payout {} zat (action {}), change {} zat (action {}), fee {} zat, expiry {}\n",
            t0.elapsed(),
            prep.notes.len(),
            prep.notes.iter().map(|n| n.value()).sum::<u64>(),
            prep.anchor_height,
            ps.amount,
            prep.payout_action,
            prep.change_value,
            prep.change_action,
            prep.fee,
            prep.expiry_height
        );
        let spends = spends_to_sign(&prep.pczt).map_err(s)?;
        let dir = treasury::key_dir(&spec.treasury);
        let pkp = treasury::load_public_package(&dir, &p.group_vk).map_err(s)?;
        let mut sessions = vec![];
        let mut comms = vec![BTreeMap::new(); spends.len()];
        let mut sighash = None;
        for name in signers.split(',').filter(|x| !x.is_empty()) {
            let mut signer = TreasurySigner::open(demo, name)?;
            let h = signer.sync(api)?;
            // §7.3 on the seat's own replayed state BEFORE any FROST round
            let ap = signer
                .approve_real(pid, &prep.pczt)
                .map_err(|e| format!("{name}: {e}"))?;
            if sighash.is_some_and(|x| x != ap.sighash) {
                return Err(format!(
                    "{name}: computed a different sighash (PCZT mismatch); refusing"
                ));
            }
            sighash = Some(ap.sighash);
            let seat = u16::try_from(signer.seat + 1).map_err(|_| "seat")?;
            let kp = treasury::load_share(&dir, seat, &p.group_vk)
                .map_err(|e| format!("{name}: FROST share: {e}"))?;
            let (sess, c) = SeatSession::start(kp, ap.sighash, spends.clone())
                .map_err(|e| format!("{name}: {e}"))?;
            for (k, c) in c.into_iter().enumerate() {
                comms[k].insert(sess.id(), c);
            }
            log += &format!("{name}: own replay to height {h} verified; policy_check P1–P11 OK (fee {} zat); FROST round 1 (seat {seat})\n", ap.fee);
            sessions.push((name.to_string(), sess));
        }
        let sighash = sighash.ok_or("no signers")?;
        if sessions.len() < usize::from(treasury::MIN_SIGNERS) {
            return Err(format!(
                "{} signer(s) approved; the treasury needs {} of {} — cannot sign",
                sessions.len(),
                treasury::MIN_SIGNERS,
                treasury::SEATS
            ));
        }
        let mut shares = vec![BTreeMap::new(); spends.len()];
        for (name, sess) in sessions {
            let id = sess.id();
            for (k, sh) in sess
                .sign(&comms)
                .map_err(|e| format!("{name}: round 2: {e}"))?
                .into_iter()
                .enumerate()
            {
                shares[k].insert(id, sh);
            }
            log += &format!(
                "{name}: FROST round 2 share(s) over its own sighash with the rerandomized key\n"
            );
        }
        let sigs = aggregate_all(&sighash, &spends, &comms, &shares, &pkp).map_err(s)?;
        let signed = apply(prep.pczt, &sighash, &spends, &sigs).map_err(s)?;
        let (txid, raw) = payout::broadcast(&src, signed).map_err(|e| format!("broadcast: {e}"))?;
        log += &format!(
            "coordinator: {} spend-auth signature(s) aggregated and verified under rk; transaction verified (proof, signatures) and broadcast: {} bytes\nPAYOUT_TXID={}\n",
            sigs.len(),
            raw.len(),
            txid_display(&txid)
        );
        Ok((txid, prep.change_action as u64, log))
    }

    /// See [`super::scan_anchors`].
    pub fn scan_anchors(
        z: &super::RealZc,
        g: &zbond_gov_core::Genesis,
    ) -> Result<(Vec<crate::verify::AnchorFound>, u64, String), String> {
        let p = public(&z.spec)?;
        let fvk = zbond_testnet::anchor::decode_ufvk(&p.net, &g.anchor_ivk).map_err(|e| {
            format!(
                "genesis anchor_ivk is not an anchor-wallet UFVK on {}: {e}",
                p.net.name()
            )
        })?;
        let src = connect(&z.spec, &p)?;
        let (found, tip) = zbond_testnet::anchor::scan(&src, &fvk, p.birthday).map_err(s)?;
        let out = found
            .iter()
            .map(|f| crate::verify::AnchorFound {
                txid: f.txid,
                action_idx: f.action_idx,
                zc_height: f.height,
                authored: f.authored,
                memo_hash: match f.memo.map(|m| zbond_testnet::memo::classify(&m)) {
                    Some(zbond_testnet::memo::MemoClass::Forum(h)) => Some(h),
                    _ => None,
                },
            })
            .collect();
        let addr = treasury::encode_ua(
            &p.net,
            &fvk.address_at(0u32, orchard::keys::Scope::External),
        )
        .map_err(s)?;
        Ok((
            out,
            tip,
            format!(
                "own lightwalletd scan of the genesis anchor UFVK, address {}…, heights {}..={tip}",
                &addr[..24],
                p.birthday
            ),
        ))
    }

    /// Anchor worker of the real-mode leader: sends the head of `Node::anchor_queue` from the anchor wallet
    /// (0-zat self-payment, memo `Anchor ‖ 0^480`), waits until it is mined, pops it, sends the next. One
    /// transaction in flight at a time (the wallet's change must be mined before the next spend). An expired
    /// transaction is sent again; errors are logged and retried. The queue is not persisted (a restarted leader
    /// anchors from its restart on).
    pub fn spawn_anchorer(
        node: std::sync::Arc<std::sync::Mutex<crate::node::Node>>,
        wallet: &Path,
    ) -> Result<String, String> {
        let (spec, g_anchor) = {
            let n = node.lock().map_err(|_| "node lock")?;
            let r = n
                .real
                .as_ref()
                .ok_or("--anchor-wallet needs real Zcash mode (--zcash lightwalletd=URL)")?;
            if n.role != crate::node::Role::Leader {
                return Err("--anchor-wallet: only the leader anchors".into());
            }
            (r.spec.clone(), n.chain.g.anchor_ivk.clone())
        };
        let p = public(&spec)?;
        let w = MemberWallet::load(wallet)
            .map_err(|e| format!("anchor wallet {}: {e}", wallet.display()))?;
        if w.net != p.net {
            return Err(format!(
                "anchor wallet is for {}, the treasury for {}",
                w.net.name(),
                p.net.name()
            ));
        }
        if w.ufvk().map_err(s)? != g_anchor {
            return Err(
                "anchor wallet does not match genesis anchor_ivk (wrong wallet for this devnet)"
                    .into(),
            );
        }
        let ua = w.ua().map_err(s)?;
        let every = {
            let mut n = node.lock().map_err(|_| "node lock")?;
            n.anchor_queue = Some(vec![]);
            (n.cfg.anchor_every, n.chain.g.params.zc_conf.max(1))
        };
        let (every, conf) = every;
        std::thread::spawn(move || {
            let mut src: Option<LightwalletdSource> = None;
            // (devnet height, txid, expiry height, memo hash)
            let mut inflight: Option<(u64, [u8; 32], u64, [u8; 32])> = None;
            // А-30.6: mined anchors not yet buried by zc_conf blocks (what zbond-verify requires). One that a
            // reorganization drops goes back to the queue once its expiry has passed.
            let mut watch: Vec<(u64, [u8; 32], u64, [u8; 32])> = vec![];
            loop {
                std::thread::sleep(std::time::Duration::from_millis(1000));
                if src.is_none() {
                    match connect(&spec, &p) {
                        Ok(c) => src = Some(c),
                        Err(e) => {
                            eprintln!("zbond-node: anchor: lightwalletd: {e}");
                            continue;
                        }
                    }
                }
                let c = src.as_ref().unwrap();
                if !watch.is_empty() {
                    if let Ok((tip, _)) = c.latest() {
                        let mut keep = vec![];
                        for (h, txid, expiry, m) in watch.drain(..) {
                            match c.transaction_with_height(&txid) {
                                Ok((_, zh)) if zh > 0 && tip + 1 >= zh + conf => {
                                    eprintln!("zbond-node: anchor of devnet height {h} buried ({conf} confirmations): tx {}", txid_display(&txid));
                                }
                                Ok((_, zh)) if zh > 0 => keep.push((h, txid, expiry, m)),
                                _ if tip > expiry => {
                                    eprintln!("zbond-node: anchor of devnet height {h}: tx {} left the chain (reorganization) and expired, sending again", txid_display(&txid));
                                    let mut n = node.lock().unwrap_or_else(|e| e.into_inner());
                                    if let Some(q) = &mut n.anchor_queue {
                                        let at = q.iter().position(|x| x.0 > h).unwrap_or(q.len());
                                        q.insert(at, (h, m));
                                    }
                                }
                                _ => keep.push((h, txid, expiry, m)),
                            }
                        }
                        watch = keep;
                    }
                }
                if let Some((h, txid, expiry, m)) = inflight {
                    match c.transaction_with_height(&txid) {
                        Ok((_, zh)) if zh > 0 => {
                            let mut n = node.lock().unwrap_or_else(|e| e.into_inner());
                            if let Some(q) = &mut n.anchor_queue {
                                if q.first().is_some_and(|x| x.0 == h) {
                                    q.remove(0);
                                }
                            }
                            eprintln!("zbond-node: anchor of devnet height {h} mined at Zcash height {zh}: tx {}", txid_display(&txid));
                            watch.push((h, txid, expiry, m));
                            inflight = None;
                        }
                        _ => {
                            if c.latest().is_ok_and(|(tip, _)| tip > expiry) {
                                eprintln!("zbond-node: anchor of devnet height {h}: tx {} expired unmined, sending again", txid_display(&txid));
                                inflight = None;
                            }
                        }
                    }
                    continue;
                }
                let head = node
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .anchor_queue
                    .as_ref()
                    .and_then(|q| q.first().copied());
                let Some((h, m)) = head else { continue };
                match w.send_anchor(c, memo_for(m), 1) {
                    Ok(sent) => {
                        eprintln!(
                            "zbond-node: anchor of devnet height {h} sent: tx {} (fee {}, expiry {})",
                            txid_display(&sent.txid),
                            sent.fee,
                            sent.expiry_height
                        );
                        node.lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .anchors
                            .push((h, sent.txid));
                        inflight = Some((h, sent.txid, sent.expiry_height, m));
                    }
                    Err(e) => {
                        eprintln!("zbond-node: anchor of devnet height {h}: {e} (retrying)");
                        if matches!(e, zbond_testnet::Error::Transport(_)) {
                            src = None;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(3000));
                    }
                }
            }
        });
        Ok(format!(
            "anchor wallet {ua}: anchors every {every} devnet blocks and at every §9 event"
        ))
    }

    /// `zbond-verify`: the payout of an executed decision, checked against the real chain through `z`'s own
    /// connection. The change exec_ref names the transaction; with the treasury OVK (from the public UFVK) the
    /// verifier recovers its outputs: exactly one to the decision's recipient with the decision's amount and the
    /// `Payout` memo; the exec_ref output is the treasury's change with the `Change` memo; the tx is mined.
    pub fn check_payout(
        z: &super::RealZc,
        cid: &[u8; 32],
        pid: &[u8; 32],
        ps: &PendingSpend,
    ) -> Result<String, String> {
        let p = public(&z.spec)?;
        let src = connect(&z.spec, &p)?;
        let xr = ps.exec_ref.ok_or("executed without exec_ref")?;
        let txid: [u8; 32] = xr[..32].try_into().unwrap();
        let ci = u16::from_le_bytes([xr[32], xr[33]]) as usize;
        let (raw, h) = src.transaction_with_height(&txid).map_err(s)?;
        let (tip, _) = src.latest().map_err(s)?;
        if h == 0 || h > tip {
            return Err(format!("tx {} is not mined", txid_display(&txid)));
        }
        let rec = payout::recover_outputs(&p, &raw).map_err(s)?;
        let want = memo_for(memo::payout_to(cid, pid, ps.amount, &ps.to));
        let pay: Vec<_> = rec
            .iter()
            .filter(|r| r.recipient[..] == ps.to[..])
            .collect();
        let [one] = pay[..] else {
            return Err(format!(
                "{} outputs to the recipient (want exactly 1)",
                pay.len()
            ));
        };
        if one.value != ps.amount {
            return Err(format!(
                "recipient got {} zat, decision is {}",
                one.value, ps.amount
            ));
        }
        if one.memo != want {
            return Err("recipient output memo is not the Payout hash of this decision".into());
        }
        let ch = rec
            .iter()
            .find(|r| r.action == ci)
            .ok_or("exec_ref action is not an output of this tx to the treasury")?;
        if ch.memo != memo_for(memo::change(cid, pid))
            || p.fvk()
                .map_err(s)?
                .scope_for_address(
                    &Option::from(orchard::Address::from_raw_address_bytes(&ch.recipient))
                        .ok_or("change address")?,
                )
                .is_none()
        {
            return Err("exec_ref output is not the treasury change with the Change memo".into());
        }
        let others: u64 = rec
            .iter()
            .filter(|r| r.action != one.action && r.action != ci)
            .map(|r| r.value)
            .sum();
        if others != 0 {
            return Err(format!("{others} zat to other outputs"));
        }
        Ok(format!(
            "{} zat paid to the recipient with memo Payout in tx {} mined at height {h} (action {}), same tx as the change exec_ref (action {ci}, {} zat back to the treasury); recovered with the treasury OVK",
            ps.amount,
            txid_display(&txid),
            one.action,
            ch.value
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags() {
        assert_eq!(RealSpec::from_flags(None, None, None).unwrap(), None);
        let s = RealSpec::from_flags(
            Some("lightwalletd=https://testnet.zec.rocks:443"),
            Some("/k"),
            None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(s.lightwalletd, "https://testnet.zec.rocks:443");
        assert_eq!(RealSpec::from_json(&s.to_json()).unwrap(), s);
        assert!(RealSpec::from_flags(Some("https://x"), Some("/k"), None).is_err());
        assert!(RealSpec::from_flags(Some("lightwalletd=https://x"), None, None).is_err());
        assert!(RealSpec::from_flags(None, Some("/k"), None).is_err());
    }

    #[test]
    fn mock_genesis_is_not_real() {
        let (g, _) = crate::keys::demo_genesis("t", crate::keys::demo_params()).unwrap();
        assert!(!genesis_is_real(&g));
        assert!(check_mode(&g, false).is_ok());
        assert!(check_mode(&g, true).is_err());
    }
}
