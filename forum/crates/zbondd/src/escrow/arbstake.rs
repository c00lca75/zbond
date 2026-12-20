//! The arbiter's fee and stake from zbondd (D-86, D-87 = D-72 В-2, ES-1 §14; А-96).
//!
//! * **Fee** — `ArbRegister { payout, fee }`: my fee in ‱ of a deal (≤ the genesis `fee_max`), paid to my own zbondd
//!   wallet (the payout is its Ironwood UA).
//! * **Stake** — money moves only after the trusted window: the wallet pays `value` to
//!   `P2SH(redeem_stake(refund_after, arb_pk, t, committee))`, rebuilt here from the genesis; `arb_pk` is the stake key
//!   of my wallet ([`MemberWallet::stake_secret`], a money key, invariant 2). Once the funding transaction is visible
//!   to my own lightwalletd, the pump pre-signs the three penalties (10/50/100 %) and posts `StakeLock`; the seats
//!   check it on Zcash by themselves and answer `StakeAck` (А-93).
//! * **Refund** — after `refund_after` (CLTV) the stake goes back to the P2PKH of my stake key alone; the committee
//!   has no say on that branch.
//!
//! The pending stake (paid, `StakeLock` not yet in my replay) lives in `escrow/stake-pending.json`, so a restart
//! posts it again instead of losing the money's link to the chain.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use zbond_chat::{fmt_zec, write_atomic, Home, R};
use zbond_gov_core::escrow::{self as ge, EscBody, StakeCfg};
use zbond_testnet::stake::{self, Stake};
use zbond_testnet::wallet::MemberWallet;

use super::{dir, load_wallet, s, Engine, EscAction};
use crate::forum_chain::sign_envelope;
use crate::Daemon;

/// A paid stake whose `StakeLock` is posted again after this long without showing in my replay.
const RETRY: Duration = Duration::from_secs(60);

/// Paid, `StakeLock` not yet in my own replay.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Pending {
    /// Funding txid, encoding byte order (hex).
    txid: String,
    value: u64,
    refund_after: u64,
    /// Unix seconds of the last `StakeLock` post (0 = not yet).
    #[serde(default)]
    posted: u64,
    #[serde(default)]
    note: String,
}

fn pending_path(h: &Home) -> PathBuf {
    dir(h).join("stake-pending.json")
}
fn load_pending(h: &Home) -> Option<Pending> {
    serde_json::from_slice(&std::fs::read(pending_path(h)).ok()?).ok()
}
fn save_pending(h: &Home, p: &Pending) -> R<()> {
    std::fs::create_dir_all(dir(h)).map_err(s)?;
    write_atomic(&pending_path(h), &serde_json::to_vec_pretty(p).map_err(s)?).map_err(s)
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Display order of a txid (as explorers and RPC show it).
fn display_txid(t: &[u8; 32]) -> String {
    let mut x = *t;
    x.reverse();
    hex::encode(x)
}

/// The stake of `value` locked until `refund_after` with my wallet's key, from the genesis committee.
fn stake_of(
    sc: &StakeCfg,
    t: u64,
    w: &MemberWallet,
    txid: [u8; 32],
    vout: u32,
    value: u64,
    ra: u64,
) -> R<Stake> {
    Ok(Stake {
        txid,
        vout,
        value,
        refund_after: u32::try_from(ra).map_err(|_| "refund_after out of range")?,
        arb_pk: w.stake_public(),
        t: t as usize,
        committee: sc.committee.clone(),
    })
}

/// P2SH address encoding of the network (`t2…` / `t3…`).
fn p2sh_prefix(net: &zbond_testnet::network::ZNet) -> [u8; 2] {
    if net.name() == "main" {
        stake::P2SH_MAINNET
    } else {
        stake::P2SH_TESTNET
    }
}

/// What the forum chain says about me as an arbiter (own replay).
struct Mine {
    sc: StakeCfg,
    t: u64,
    zc_tip: u64,
    arbiter: bool,
    reg: Option<(String, u64)>,
    stake: Option<ge::StakeRec>,
    free: (u64, u64),
}

impl Daemon {
    /// The stake I can take back: the one my replay shows, or else one I paid whose `StakeLock` never made it
    /// (А-96: the money must not hang on a forum-chain message). `(stake, slashed, from_pending)`.
    fn refundable(&self, e: &Engine, m: &Mine, w: &MemberWallet) -> R<(Stake, bool, bool)> {
        if let Some(rec) = &m.stake {
            let st = stake_of(
                &m.sc,
                m.t,
                w,
                rec.txid,
                rec.vout as u32,
                rec.value,
                rec.refund_after,
            )?;
            if st.arb_pk.as_slice() != rec.arb_pk.as_slice() {
                return Err("this stake was locked with another wallet's key".into());
            }
            return Ok((st, rec.slashed.is_some(), false));
        }
        let p =
            load_pending(&self.home.lock().unwrap()).ok_or("you have no stake on this chain")?;
        let txid = zbond_chat::hex32(&p.txid)?;
        let raw = e
            .chain
            .raw_tx(&txid)
            .map_err(|x| format!("the stake payment is not visible on Zcash yet: {x}"))?;
        let tx = zbond_testnet::lwd::parse_tx(&raw).map_err(s)?;
        let probe = stake_of(&m.sc, m.t, w, txid, 0, p.value, p.refund_after)?;
        let outs = stake::outputs_to(&tx, &probe.script_pubkey().map_err(s)?);
        let [(vout, value)] = outs.as_slice() else {
            return Err("the stake payment has no single output to the stake address".into());
        };
        Ok((
            Stake {
                vout: *vout,
                value: *value,
                ..probe
            },
            false,
            true,
        ))
    }

    fn mine(&self) -> R<Mine> {
        let f = self.forum_ref()?;
        let me = self.home.lock().unwrap().me.id();
        f.with(|c| -> R<Mine> {
            let e =
                c.g.escrow
                    .as_ref()
                    .ok_or("the forum chain has no escrow committee")?;
            let sc = e.stake.clone().ok_or(
                "this forum chain takes no arbiter stakes (its genesis has no stake config)",
            )?;
            let r = c.st.arbs.get(&me);
            Ok(Mine {
                sc,
                t: e.t_seal,
                zc_tip: c.st.zc_tip,
                arbiter: ge::arbiter_of(&c.g, &c.st, &me).is_some(),
                reg: r
                    .and_then(|r| r.reg.as_ref())
                    .map(|(p, f, _)| (p.clone(), *f)),
                stake: r.and_then(|r| r.stake.clone()),
                free: ge::free_stake(&c.g, &c.st, &me),
            })
        })?
    }

    /// `GET /api/escrow/stake`: my fee and stake as the forum chain shows them, and the chain's rules.
    pub(crate) fn stake_view(&self) -> R<Value> {
        let Some(f) = self.forum() else {
            return Ok(
                json!({ "available": false, "why": "start zbondd with --node (the forum chain)" }),
            );
        };
        let has_cfg = f.with(|c| c.g.escrow.as_ref().is_some_and(|e| e.stake.is_some()))?;
        if !has_cfg {
            return Ok(
                json!({ "available": false, "why": "this forum chain takes no arbiter stakes" }),
            );
        }
        let m = self.mine()?;
        let e = self.eng()?;
        let (w, pend) = {
            let h = self.home.lock().unwrap();
            (load_wallet(&h), load_pending(&h))
        };
        let own_tip = e.chain.tip().ok();
        let st = m.stake.as_ref().map(|st| {
            let state = if st.slashed.is_some() {
                "slashed"
            } else if st.active.is_some() {
                if own_tip.is_some_and(|t| t >= st.refund_after) { "unlocked" } else { "active" }
            } else if st.naks.len() as u64 > (m.sc.committee.len() as u64).saturating_sub(m.t) {
                "refused"
            } else {
                "checking"
            };
            let mut t = [0u8; 32];
            t.copy_from_slice(&st.txid);
            json!({
                "value_zat": st.value, "value": fmt_zec(st.value), "refund_after": st.refund_after,
                "acks": st.acks.len(), "naks": st.naks.len(), "needed": m.t, "state": state,
                "txid": display_txid(&t), "blocks_left": own_tip.map(|x| st.refund_after.saturating_sub(x)),
            })
        });
        Ok(json!({
            "available": true,
            // the testnet and the mainnet stake are two separate deposits, each on its own network's forum chain
            "network": self.forum_zc_network(),
            "arbiter": m.arbiter,
            "rules": { "s_min_zat": m.sc.s_min, "s_min": fmt_zec(m.sc.s_min), "rho_bp": m.sc.rho, "fee_max_bp": m.sc.fee_max,
                       "min_lock": m.sc.min_lock, "committee": m.sc.committee.len(), "t": m.t },
            "zc_tip": m.zc_tip, "own_tip": own_tip,
            "reg": m.reg.as_ref().map(|(p, fee)| json!({ "fee_bp": fee, "payout": p,
                    "payout_mine": w.as_ref().and_then(|w| w.ua().ok()).is_some_and(|u| &u == p) })),
            "stake": st,
            "free_zat": m.free.0, "covered_zat": m.free.1,
            "pending": pend.clone().map(|p| json!({ "txid": p.txid, "value": fmt_zec(p.value), "value_zat": p.value,
                                             "refund_after": p.refund_after, "note": p.note })),
            "stake_pk": w.as_ref().map(|w| hex::encode(w.stake_public())),
            // CLTV passed: mine alone to take back (a stake the validators refused, or one never locked, too)
            "can_refund": own_tip.is_some_and(|t| match (&m.stake, &pend) {
                (Some(st), _) => st.slashed.is_none() && t >= st.refund_after,
                (None, Some(p)) => t >= p.refund_after,
                _ => false,
            }),
        }))
    }

    pub(crate) fn stake_display(&self, e: &Engine, a: &mut EscAction) -> R<String> {
        match a {
            EscAction::ArbRegister { fee } => {
                let m = self.mine()?;
                if !m.arbiter {
                    return Err("you are not an arbiter on this forum chain (stand first: Network → Elections)".into());
                }
                if *fee < 1 || *fee > m.sc.fee_max {
                    return Err(format!(
                        "the fee must be 0.01 % … {} % of a deal (this chain's maximum)",
                        bp(m.sc.fee_max)
                    ));
                }
                let w = load_wallet(&self.home.lock().unwrap())
                    .ok_or("your Zcash wallet is not made yet")?;
                Ok(format!(
                    "SET MY ARBITER FEE\n  fee      {} % of the deal, paid only when I rule on a dispute\n  paid to  my zbondd wallet {}\n  posts    ArbRegister, signed by my ID{}\n  no money moves",
                    bp(*fee),
                    w.ua().map_err(s)?,
                    m.reg.map(|(_, f)| format!(" (replaces my fee of {} %)", bp(f))).unwrap_or_default()
                ))
            }
            EscAction::StakeDeposit { zat, blocks, seen } => {
                let m = self.mine()?;
                if !m.arbiter {
                    return Err("you are not an arbiter on this forum chain (stand first: Network → Elections)".into());
                }
                if m.stake.is_some() {
                    return Err("you already have a stake on this chain (one per arbiter); take it back after it unlocks".into());
                }
                if load_pending(&self.home.lock().unwrap()).is_some() {
                    return Err("a stake payment of yours is still waiting for the chain".into());
                }
                if *zat < m.sc.s_min {
                    return Err(format!(
                        "the stake must be at least {} ZEC on this chain",
                        fmt_zec(m.sc.s_min)
                    ));
                }
                if *blocks < m.sc.min_lock {
                    return Err(format!(
                        "lock it for at least {} Zcash blocks",
                        m.sc.min_lock
                    ));
                }
                let w = load_wallet(&self.home.lock().unwrap())
                    .ok_or("your Zcash wallet is not made yet")?;
                let (tip, branch) = e.chain.next_branch()?;
                let ra = tip + *blocks;
                stake::branch_holds_until(
                    &e.chain.net(),
                    branch,
                    u32::try_from(ra).map_err(|_| "height")?,
                )
                .map_err(|x| format!("{x}; choose a shorter lock"))?;
                let st = stake_of(&m.sc, m.t, &w, [0; 32], 0, *zat, ra)?;
                let redeem = st.redeem().map_err(s)?;
                let addr = stake::p2sh_address(&redeem, p2sh_prefix(&e.chain.net()));
                *seen = Some((ra, stake::hash160(&redeem)));
                Ok(format!(
                    "DEPOSIT MY ARBITER STAKE (D-87) — {}\n  amount   {} ZEC ({zat} zatoshi) from my zbondd wallet, plus the network fee\n  to       {addr}\n           P2SH: it opens only for (a) me alone after Zcash block {ra} (about {blocks} blocks from now),\n           or (b) one of my 3 pre-signed penalties (10 / 50 / 100 %) co-signed by {} of the {} validator seats,\n           and only after the forum chain has proof that I signed two different rulings on one deal\n  public   the amount and this address are visible on Zcash (transparent); no message or deal is in it\n  then     my app pre-signs the penalties and posts StakeLock; the validators check it on Zcash by themselves\n  covers   deals up to my free stake ({} % of my open cases must stay covered)",
                    e.chain.describe(),
                    fmt_zec(*zat),
                    m.t,
                    m.sc.committee.len(),
                    bp(m.sc.rho)
                ))
            }
            EscAction::StakeRefund => {
                let m = self.mine()?;
                let w = load_wallet(&self.home.lock().unwrap())
                    .ok_or("your Zcash wallet is not made yet")?;
                let (st, slashed, _) = self.refundable(e, &m, &w)?;
                if slashed {
                    return Err(
                        "this stake was slashed: the penalty spent it, nothing to take back".into(),
                    );
                }
                let ra = st.refund_after as u64;
                let (tip, _) = e.chain.next_branch()?;
                if tip < ra {
                    return Err(format!(
                        "the stake unlocks after Zcash block {ra} ({} blocks from now)",
                        ra - tip
                    ));
                }
                let pk = w.stake_public();
                Ok(format!(
                    "TAKE MY ARBITER STAKE BACK\n  amount   {} ZEC minus the network fee {} zat\n  to       {} (the transparent address of my stake key, in my zbondd wallet)\n  note     after this I take no new case that needs a stake",
                    fmt_zec(st.value),
                    stake::FEE_T,
                    p2pkh_address(&pk, &e.chain.net())
                ))
            }
            _ => unreachable!("not a stake action"),
        }
    }

    pub(crate) fn stake_execute(&self, e: &Engine, a: &EscAction) -> R<String> {
        match a {
            EscAction::ArbRegister { fee } => {
                let f = self.forum_ref()?;
                let h = self.home.lock().unwrap();
                let w = load_wallet(&h).ok_or("your Zcash wallet is not made yet")?;
                let body = EscBody::ArbRegister {
                    payout: w.ua().map_err(s)?,
                    fee: *fee,
                };
                let cid = f.chain_id()?;
                let env = sign_envelope(&h.me, &cid, body.typ(), body.to_value());
                let id = f.submit(&env, &cid)?;
                Ok(format!(
                    "ArbRegister posted: fee {} % (msg {})",
                    bp(*fee),
                    &hex::encode(id)[..16]
                ))
            }
            EscAction::StakeDeposit {
                zat,
                blocks: _,
                seen,
            } => {
                let (ra, h20) = seen.ok_or("nothing was shown")?;
                let m = self.mine()?;
                let w = load_wallet(&self.home.lock().unwrap())
                    .ok_or("your Zcash wallet is not made yet")?;
                // what you see is what you pay: the same script hash again, from the same rules
                let st = stake_of(&m.sc, m.t, &w, [0; 32], 0, *zat, ra)?;
                if stake::hash160(&st.redeem().map_err(s)?) != h20 {
                    return Err("the stake address changed after the window showed it (new rules?) — request again".into());
                }
                if m.stake.is_some() || load_pending(&self.home.lock().unwrap()).is_some() {
                    return Err("a stake of yours is already on its way".into());
                }
                let txid = e.chain.stake_pay(&w, h20, *zat)?;
                let p = Pending {
                    txid: hex::encode(txid),
                    value: *zat,
                    refund_after: ra,
                    posted: 0,
                    note: "paid".into(),
                };
                save_pending(&self.home.lock().unwrap(), &p)?;
                self.stake_pump();
                Ok(format!(
                    "stake paid: {} ZEC, txid {}; StakeLock follows once Zcash shows the payment",
                    fmt_zec(*zat),
                    display_txid(&txid)
                ))
            }
            EscAction::StakeRefund => {
                let m = self.mine()?;
                let w = load_wallet(&self.home.lock().unwrap())
                    .ok_or("your Zcash wallet is not made yet")?;
                let (st, slashed, pending) = self.refundable(e, &m, &w)?;
                if slashed {
                    return Err("this stake was slashed".into());
                }
                let (tip, branch) = e.chain.next_branch()?;
                if tip < st.refund_after as u64 {
                    return Err("the stake is still locked".into());
                }
                let to = stake::p2pkh_script(&st.arb_pk);
                let raw = st.refund(&to, branch, &w.stake_secret()).map_err(s)?;
                st.eval_input(&raw, branch)
                    .map_err(|x| format!("own script check: {x}"))?;
                let t = e.chain.send_raw(&raw)?;
                if pending {
                    let _ = std::fs::remove_file(pending_path(&self.home.lock().unwrap()));
                }
                Ok(format!(
                    "stake refund sent: {} zat to {}, txid {}",
                    st.value - stake::FEE_T,
                    p2pkh_address(&st.arb_pk, &e.chain.net()),
                    display_txid(&t)
                ))
            }
            _ => unreachable!("not a stake action"),
        }
    }

    /// Posts `StakeLock` for a paid stake once my own lightwalletd shows the funding transaction; called on sync.
    pub(crate) fn stake_pump(&self) {
        let (Some(e), Some(f)) = (self.esc.as_ref(), self.forum()) else {
            return;
        };
        let Some(mut p) = load_pending(&self.home.lock().unwrap()) else {
            return;
        };
        let r = (|| -> R<Option<String>> {
            let m = self.mine()?;
            if let Some(st) = &m.stake {
                if hex::encode(st.txid) == p.txid {
                    let _ = std::fs::remove_file(pending_path(&self.home.lock().unwrap()));
                    return Ok(None);
                }
                return Err("another stake of yours is on chain".into());
            }
            if p.posted != 0 && now() < p.posted + RETRY.as_secs() {
                return Ok(Some(p.note.clone()));
            }
            let txid = zbond_chat::hex32(&p.txid)?;
            let raw = match e.chain.raw_tx(&txid) {
                Ok(r) => r,
                Err(_) => return Ok(Some("waiting for Zcash to show the payment".into())),
            };
            let tx = zbond_testnet::lwd::parse_tx(&raw).map_err(s)?;
            let w = load_wallet(&self.home.lock().unwrap()).ok_or("no wallet")?;
            let probe = stake_of(&m.sc, m.t, &w, txid, 0, p.value, p.refund_after)?;
            let outs = stake::outputs_to(&tx, &probe.script_pubkey().map_err(s)?);
            let [(vout, value)] = outs.as_slice() else {
                return Err(format!(
                    "{} outputs of the payment go to the stake address; need exactly one",
                    outs.len()
                ));
            };
            let st = Stake {
                vout: *vout,
                value: *value,
                ..probe
            };
            let (tip, branch) = e.chain.next_branch()?;
            if p.refund_after < tip + m.sc.min_lock {
                return Err(format!(
                    "the payment took too long: fewer than {} blocks left before it unlocks (block {}); take it back after that block and deposit again",
                    m.sc.min_lock, p.refund_after
                ));
            }
            stake::branch_holds_until(
                &e.chain.net(),
                branch,
                u32::try_from(p.refund_after).map_err(|_| "height")?,
            )
            .map_err(|x| {
                format!(
                    "{x}; take it back after block {} and deposit again",
                    p.refund_after
                )
            })?;
            let sk = w.stake_secret();
            let mut pens = vec![];
            for k in stake::PENALTY_PCTS {
                pens.push(st.penalty_template(k, branch, &sk).map_err(s)?);
            }
            let body = EscBody::StakeLock {
                txid,
                vout: *vout as u64,
                value: *value,
                refund_after: p.refund_after,
                arb_pk: st.arb_pk,
                penalties: pens.try_into().map_err(|_| "three penalties")?,
            };
            let h = self.home.lock().unwrap();
            let cid = f.chain_id()?;
            let env = sign_envelope(&h.me, &cid, body.typ(), body.to_value());
            f.submit(&env, &cid)?;
            Ok(Some(
                "StakeLock posted; the validators check it on Zcash".into(),
            ))
        })();
        match r {
            Ok(None) => {}
            Ok(Some(n)) => {
                if n.starts_with("StakeLock posted") {
                    p.posted = now();
                }
                p.note = n;
                let _ = save_pending(&self.home.lock().unwrap(), &p);
            }
            Err(x) => {
                p.note = format!("error: {x}");
                let _ = save_pending(&self.home.lock().unwrap(), &p);
            }
        }
    }
}

/// ‱ as a percent with up to two decimals.
fn bp(x: u64) -> String {
    let (a, b) = (x / 100, x % 100);
    if b == 0 {
        a.to_string()
    } else {
        format!("{a}.{b:02}").trim_end_matches('0').to_string()
    }
}

/// P2PKH address of my stake key, where a refund goes.
fn p2pkh_address(pk: &[u8; 33], net: &zbond_testnet::network::ZNet) -> String {
    stake::p2pkh_address(
        pk,
        if net.name() == "main" {
            stake::P2PKH_MAINNET
        } else {
            stake::P2PKH_TESTNET
        },
    )
}
