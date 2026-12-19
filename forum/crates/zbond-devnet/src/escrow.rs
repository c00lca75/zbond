//! `zbond escrow …` — D-84, запечатанное место арбитра на цепочке форума (`docs/architecture/53-…`, спец §15
//! `50-governance.md`, `docs/spec/escrow/ES-1.md`).
//!
//! Каждый участник решает **по своему воспроизведению** цепочки, а не по статусу ноды:
//! - валидатор (`ack`, `release`, `done`) — через [`TreasurySigner`] (полная проверка блоков, в режиме настоящего
//!   Zcash — и полей Zcash по своему скану); `SealAck(ok)` — только если свои куски открываются и сходятся с
//!   коммитментами; `ShareRelease` — только если в своём состоянии есть `ArbiterAssigned`, сделка не закрыта и своё
//!   место подтвердило печать;
//! - сторона и арбитр (`seal`, `dispute`, `status`, `collect`, `rule`, `check-opened`) — через [`Chain`] с проверкой
//!   сертификатов, подписей, STF и корней (без своего скана Zcash: эскроу-сообщения от него не зависят).
//!
//! `--unchecked` у `release` пропускает свои проверки, чтобы показать, что STF отвергает выдачу без спора
//! (живой негативный сценарий); правильный валидатор так не делает.

use std::path::Path;

use serde_json::{json, Value as J};
use zbond_escrow_seal as es;
use zbond_gov_core::cbor::decode;
use zbond_gov_core::escrow::{EscBody, EscrowRec, T_ESCROW_SEAL};
use zbond_gov_core::state::{Id, MsgId};
use zbond_gov_core::stf::Envelope;
use zbond_gov_core::Genesis;

use crate::block::split_log;
use crate::chain::Chain;
use crate::cli::Args;
use crate::client::{signed_env, submit_wait, Api};
use crate::keys::{self, KeyFile};
use crate::signer::TreasurySigner;
use crate::util::{hex32, parse_hex32};

pub const USAGE: &str = "\
zbond escrow … (D-84 sealed arbiter seat; genesis --escrow-sealed). Every actor decides from its OWN replay.
  seal --user U --seal FILE [--arbiter arbiterK]
                                               post <role>.escrow-seal.json (zbond-testnet escrow sealed-dkg finish);
                                               --arbiter: the arbiter both parties chose (§15.12; both seals must name it)
  ack --validator validatorK --setup HASH      open own pieces, check them against the commitments; SealAck(ok|nak)
  auto --validator validatorK [--lightwalletd URL [--network regtest|testnet]]
                                               demo loop, one pass: ack new seals, vote the beacon, release to
                                               the assigned arbiter (from own replay)
  status --setup HASH [--user U]               lifecycle from own replay: sealing/opened/disputed/assigned/released/done
  dispute --user U --setup HASH [--evidence HEX32]
                                               DisputeOpen (buyer or seller); the arbiter is drawn at the next block
  release --validator validatorK --setup HASH [--unchecked [--to arbiterK]]
                                               ShareRelease: own pieces re-sealed to the assigned arbiter's KEM key;
                                               only with ArbiterAssigned in own replay (--unchecked: skip own checks)
  done --validator validatorK --setup HASH --txid HEX [--lightwalletd URL]
                                               EscrowDone vote (t_seal equal votes close the escrow); with
                                               --lightwalletd only for a tx the own Zcash node mined zc_conf deep
D-93 seat-key epochs (EscrowCfg.6, §15.15): forward secrecy of the sealed pieces
  seat-keys --user U --out FILE                own replay: the seats' KEM keys in effect for the current epoch
                                               (dealers seal to them: zbond-testnet … sealed-dkg finish --seat-keys FILE)
  seat-key --validator validatorK              new random KEM key for the next epoch (local, 0600) → SeatKey
  rotate --validator validatorK                re-seal own pieces of every open acked escrow to the current epoch's key
  forget --validator validatorK --before E     destroy own epoch keys < E (refused while an open escrow needs one)
  open-check --validator validatorK --setup HASH [--from-seals]
                                               can this seat still open its pieces (latest rotation, or the seals)?
  (feature testnet)
  check-opened --user U --setup-dir DIR        party: EscrowOpened in own replay, t_seal + 1 ok-acks (А-31.2) and both seals' commitments = setup v2
  collect --arbiter arbiterK --setup-dir DIR   assigned arbiter: decrypt the released pieces, reconstruct s_3 with
                                               [s_3]G = Y_3 → DIR/arbiter.share.json (0600) + DIR/arbiter.assigned.json
  rule --arbiter arbiterK --setup-dir DIR --outcome release|refund|compensate:ZAT --out FILE
                                               hybrid (Ed25519 + ML-DSA-87) ruling v2
  beacon --validator validatorK --setup HASH --lightwalletd URL [--network regtest|testnet]
                                               D-94 (§15.14): once own Zcash tip ≥ z + zc_conf, vote the hash of block z;
                                               the first call journals the own tip: if block z existed already, STALE
                                               (the seat abstains, А-38.1), so call it early (NOT_YET)
D-86/D-87 (genesis --escrow-stake): the arbiter's fee and its stake on Zcash
  arb-register --arbiter arbiterK --payout UA --fee BP
                                               ArbRegister: payout address and fee in ‱ of the deal (≤ fee_max)
  stake-status [--arbiter arbiterK]            registrations and stakes from own replay (STAKE=active|pending|slashed|none)
  arbiters [--setup HASH] [--json]             catalog from own replay: fee, stake, refund margin, open cases, slashed;
                                               with --setup: who can take this deal now (fee ≤ cap, stake, capacity)
  arb-accept --arbiter arbiterK --setup HASH   the named arbiter's consent at its registered fee (§15.12, ArbAccept)
А-80 (§15.16): arbiters elected by people with completed deals
  arb-stand --as NAME                          ArbStand: stand for election (needs `deals` completed deals with distinct people)
  arb-vote --as NAME --target NAME|ID (--yes|--no|--abstain)
                                               secret ArbVote (А-82): encrypted to the tally committee, weighted by the
                                               reputation formula; only people with `deals` completed deals
  arb-tally --member validatorK --target NAME|ID
                                               after the window: the member's decryption share; at t shares the result
  arb-recall --as NAME --arbiter arbiterK|NAME|ID
                                               ArbRecall (А-81): opens a secret vote on removing an arbiter
  ruled --arbiter arbiterK|NAME --setup HEX --outcome release|refund|compensate
                                               ArbRuled (А-86): the assigned arbiter states the outcome; the losing
                                               party earns nothing from the deal and has no say in elections for a year
  elections [--json]                           votes: who stands or may be removed, voters, weight, tallied result
  (feature testnet; Zcash: --lightwalletd URL [--network regtest|testnet])
  stake-addr --arbiter arbiterK --refund-after H
                                               P2SH(redeem_stake) to fund (ES-1 §14.1)
  stake-lock --arbiter arbiterK --txid HEX --refund-after H --lightwalletd URL
                                               find the funded output, pre-sign penalties 10/50/100 %; StakeLock
  stake-ack --validator validatorK --arbiter arbiterK --lightwalletd URL
                                               seat check (ES-1 §14.5) by own lightwalletd and own replay; StakeAck(ok|nak)
  slash --user U --ruling FILE --ruling FILE   two different rulings of the assigned arbiter on one deal → StakeSlash
  slash-sign --validator validatorK --arbiter arbiterK
                                               only with StakeSlash accepted in own replay: sign pen_100; StakeSlashSig
  slash-broadcast --arbiter arbiterK --lightwalletd URL
                                               assemble pen_100 with t_seal seat signatures (seat order) and broadcast
  stake-refund --arbiter arbiterK --lightwalletd URL [--force]
                                               after refund_after: the arbiter alone takes the stake back (CLTV)
";

/// `arbiterK` → its registry id (the validators name an arbiter by registry index, not by key file).
fn arbiter_id(g: &Genesis, name: &str) -> Result<Id, String> {
    let cfg = g.escrow.as_ref().ok_or("no escrow config")?;
    // А-93: an arbiter outside the genesis registry (elected, cold start) by its 64-hex ID
    if name.len() == 64 {
        if let Ok(id) = parse_hex32(name) {
            return Ok(id);
        }
    }
    name.strip_prefix("arbiter")
        .and_then(|k| k.parse::<usize>().ok())
        .and_then(|k| cfg.arbiters.get(k))
        .map(|a| a.0)
        .ok_or_else(|| format!("{name} is not in the genesis arbiter registry"))
}

/// `arbiterK (id…)` for an arbiter id.
fn arbiter_label(g: &Genesis, id: &Id) -> String {
    let k = g
        .escrow
        .as_ref()
        .and_then(|e| e.arbiters.iter().position(|a| a.0 == *id));
    match k {
        Some(k) => format!("{} ({}…)", keys::arbiter_name(k as u64), &hex32(id)[..12]),
        None => hex32(id)[..16].to_string(),
    }
}

/// The arbiter catalog (own replay): what a party sees before naming an arbiter. With `sh`: whether each can take
/// that deal now (§15.12: fee ≤ the deal's cap and `can_take`), the deal's named arbiter and its consent.
pub fn catalog(c: &Chain, sh: Option<&[u8; 32]>) -> J {
    let g = &c.g;
    let Some(cfg) = g.escrow.as_ref() else {
        return json!({"arbiters": []});
    };
    let min_lock = cfg.stake.as_ref().map_or(0, |s| s.min_lock);
    // §15.13: a case older than t_case blocks no longer holds the arbiter's capacity
    let (h, t_case) = (c.st.height, cfg.t_case);
    use zbond_gov_core::escrow::case_open;
    let deal = sh.and_then(|h| c.st.escrows.get(h).map(|r| (h, r)));
    let mut out = vec![];
    for (k, (id, ..)) in zbond_gov_core::escrow::arbiter_list(g, &c.st)
        .iter()
        .enumerate()
    {
        let r = c.st.arbs.get(id);
        let reg = r.and_then(|r| r.reg.as_ref());
        let st = r.and_then(|r| r.stake.as_ref());
        let open =
            c.st.escrows
                .values()
                .filter(|e| e.arbiter.is_some_and(|(x, _)| x == *id) && case_open(e, h, t_case))
                .count();
        let open_zat: u64 =
            c.st.escrows
                .values()
                .filter(|e| e.arbiter.is_some_and(|(x, _)| x == *id) && case_open(e, h, t_case))
                .map(|e| e.terms.map_or(0, |t| t.0))
                .sum();
        let cases =
            c.st.escrows
                .values()
                .filter(|e| e.arbiter.is_some_and(|(x, _)| x == *id))
                .count();
        let state = match st {
            None => "no stake",
            Some(s) if s.slashed.is_some() => "slashed",
            Some(s) if s.active.is_some() => {
                if s.refund_after < c.st.zc_tip.saturating_add(min_lock) {
                    "expiring"
                } else {
                    "active"
                }
            }
            Some(_) => "pending",
        };
        let can = deal.map(|(h, d)| {
            let fee_ok = match (reg, d.terms) {
                (Some((_, fee, _)), Some((_, cap))) => *fee <= cap,
                _ => cfg.stake.is_none(),
            };
            fee_ok && zbond_gov_core::escrow::can_take(g, &c.st, id, h)
        });
        out.push(json!({
            "name": if k < cfg.arbiters.len() { keys::arbiter_name(k as u64) } else { format!("elected {}", &hex32(id)[..12]) },
            "nick": nick(c, id),
            "elected": k >= cfg.arbiters.len(),
            "recalled": zbond_gov_core::escrow::recalled(g, &c.st, id),
            "id": hex32(id),
            "fee_bp": reg.map(|x| x.1),
            "payout": reg.map(|x| x.0.clone()),
            "stake_zat": st.map(|s| s.value),
            "refund_after": st.map(|s| s.refund_after),
            "margin": st.map(|s| s.refund_after as i64 - c.st.zc_tip as i64),
            "acks": st.map(|s| s.acks.len()),
            "state": state,
            "slashed_at": st.and_then(|s| s.slashed.map(|x| x.0)),
            "open_cases": open,
            "open_zat": open_zat,
            "cases": cases,
            "can_take": can,
        }));
    }
    let deal_j = deal.map(|(h, d)| {
        json!({
            "setup_hash": hex32(h),
            "amount_zat": d.terms.map(|t| t.0),
            "arb_fee_cap_bp": d.terms.map(|t| t.1),
            "phase": d.phase(cfg.t_seal),
            "named": d.named.as_ref().map(|(n, acc)| json!({
                "name": seat_name(c, n),
                "nick": nick(c, n),
                "consent": acc.as_ref().map(|(fee, _, h)| json!({"fee_bp": fee, "height": h})),
            })),
            "assigned": d.arbiter.map(|(x, h)| json!({"name": seat_name(c, &x), "nick": nick(c, &x), "height": h,
                "by": if d.named.as_ref().is_some_and(|(n, acc)| *n == x && acc.is_some()) { "parties" } else { "lottery" }})),
            "fee_bp": d.arb_terms.as_ref().map(|t| t.0),
        })
    });
    json!({
        "height": c.height(),
        "zc_tip": c.st.zc_tip,
        "min_lock": min_lock,
        "rho_bp": cfg.stake.as_ref().map(|s| s.rho),
        "s_min_zat": cfg.stake.as_ref().map(|s| s.s_min),
        "arbiters": out,
        "deal": deal_j,
    })
}

/// А-80…А-82 (§15.16): arbiter votes from own replay. Ballots are secret: only who voted, their weights and, after
/// the committee's tally, the weighted sums are known.
pub fn elections(c: &Chain) -> J {
    let Some(e) = c.g.escrow.as_ref().and_then(|e| e.elect.as_ref()) else {
        return json!({"polls": [], "elect": null});
    };
    let h = c.st.height;
    let mut out = vec![];
    for (id, r) in &c.st.arbs {
        let Some(p) = r.poll.as_ref() else { continue };
        let until = p.h + e.window;
        let status = match (h >= until, p.result, p.passed(e), p.kind) {
            (false, ..) => "voting",
            (true, None, ..) => "waiting for the committee's tally",
            (true, Some(_), true, 0) => "elected",
            (true, Some(_), false, 0) => "not elected",
            (true, Some(_), true, _) => "removed",
            (true, Some(_), false, _) => "stays",
        };
        out.push(json!({
            "target": hex32(id),
            "kind": if p.kind == 0 { "stand" } else { "recall" },
            "opened": p.h,
            "until": until,
            "voters": p.voters.len(),
            "weight": p.total(),
            "yes": p.result.map(|x| x.0),
            "no": p.result.map(|x| x.1),
            "status": status,
        }));
    }
    json!({
        "elect": {"deals": e.deals, "quorum_points": e.quorum, "window": e.window, "min_zat": e.min_zat},
        "polls": out,
    })
}

/// A key file name, an `arbiterK` of the genesis registry or a hex ID.
fn who_id(demo: &Path, g: &Genesis, n: &str) -> Result<Id, String> {
    arbiter_id(g, n)
        .or_else(|_| parse_hex32(n))
        .or_else(|_| KeyFile::load(demo, n).map(|k| k.key().id()))
}

/// One line per registry arbiter: registration, stake and its state.
fn stake_lines(c: &Chain) -> String {
    if c.g.escrow.is_none() {
        return String::new();
    }
    let mut o = String::new();
    for (k, (id, ..)) in zbond_gov_core::escrow::arbiter_list(&c.g, &c.st)
        .iter()
        .enumerate()
    {
        let r = c.st.arbs.get(id);
        let reg = r
            .and_then(|r| r.reg.as_ref())
            .map(|(ua, fee, h)| {
                format!("fee {fee} bp, payout {}… (h {h})", &ua[..ua.len().min(20)])
            })
            .unwrap_or_else(|| "not registered".into());
        let st = match r.and_then(|r| r.stake.as_ref()) {
            None => "no stake".into(),
            Some(s) => format!(
                "stake {} zat refund_after {} acks {:?} naks {:?} {}",
                s.value,
                s.refund_after,
                s.acks,
                s.naks,
                match (s.slashed, s.active) {
                    (Some((h, _)), _) => format!("SLASHED at {h} ({} seat sigs)", s.sigs.len()),
                    (None, Some(h)) => format!("active at {h}"),
                    (None, None) => "pending".into(),
                }
            ),
        };
        o += &format!("  arbiter{k}: {reg}; {st}\n");
    }
    o
}

/// Own replay without a Zcash view: certificates, envelope signatures, STF, roots, block hashes.
pub fn replay(api: &dyn Api, g: &Genesis) -> Result<Chain, String> {
    let mut c = Chain::new(g.clone());
    loop {
        let from = c.height() + 1;
        let r = api.call("GET", &format!("/blocks?from={from}&limit=200"), None)?;
        let mut log = vec![];
        for b in r["blocks"].as_array().ok_or("blocks")? {
            log.extend(hex::decode(b.as_str().unwrap_or("")).map_err(|e| e.to_string())?);
        }
        if log.is_empty() {
            return Ok(c);
        }
        for b in split_log(&log)? {
            if b.header.height > c.height() {
                c.apply_checked(b, None)
                    .map_err(|e| format!("own replay REJECTED the node's chain: {e}"))?;
            }
        }
    }
}

/// The body of an applied escrow message, found in the replayed blocks by its id.
pub fn find_body(c: &Chain, id: &MsgId) -> Option<(u64, EscBody, u64)> {
    for b in &c.blocks {
        for m in &b.msgs {
            let Ok(env) = Envelope::from_cbor(m) else {
                continue;
            };
            if env.msg_id(&c.cid) == *id {
                return EscBody::parse(env.typ, &env.body)
                    .ok()
                    .map(|x| (env.typ, x, b.header.height));
            }
        }
    }
    None
}

/// Public parts and own-encrypted pieces of both seals.
pub type SealParts = ([es::SealPub; 2], [Vec<Vec<u8>>; 2]);

pub fn seal_parts(c: &Chain, rec: &EscrowRec) -> Result<SealParts, String> {
    let mut pubs = vec![];
    let mut encs = vec![];
    for (i, s) in rec.seals.iter().enumerate() {
        let s = s
            .as_ref()
            .ok_or(format!("seal of dealer {} not on chain yet", i + 1))?;
        let Some((_, EscBody::Seal { c: cc, d, enc, .. }, _)) = find_body(c, &s.msg) else {
            return Err("seal message not found in own replay".into());
        };
        pubs.push(
            es::SealPub::from_bytes(&cc, &d)
                .map_err(|e| format!("seal of dealer {}: {e:?}", i + 1))?,
        );
        encs.push(enc);
    }
    let [p1, p2]: [es::SealPub; 2] = pubs.try_into().map_err(|_| "two seals")?;
    let [e1, e2]: [Vec<Vec<u8>>; 2] = encs.try_into().map_err(|_| "two seals")?;
    Ok(([p1, p2], [e1, e2]))
}

fn rec<'a>(c: &'a Chain, sh: &[u8; 32]) -> Result<&'a EscrowRec, String> {
    c.st.escrows.get(sh).ok_or_else(|| {
        // А-31.7: a seal waits until the peer it names seals back; show who is waiting for whom
        let waiting: Vec<String> =
            c.st.seal_wait
                .iter()
                .filter(|((k, _), _)| k == sh)
                .map(|((_, a), w)| {
                    format!(
                        "{} (dealer {}) waits for {}",
                        seat_name(c, a),
                        w.dealer,
                        seat_name(c, &w.peer)
                    )
                })
                .collect();
        if waiting.is_empty() {
            format!("escrow {} unknown in own replay", &hex32(sh)[..16])
        } else {
            format!(
                "escrow {}: the peer's seal is not on chain yet ({})",
                &hex32(sh)[..16],
                waiting.join("; ")
            )
        }
    })
}

/// The member's nickname on the forum chain, if it has one (shown instead of the genesis seat name).
fn nick(c: &Chain, id: &Id) -> Option<String> {
    let st = &c.st;
    st.id_name
        .get(id)
        .and_then(|k| st.names.get(k))
        .map(|r| r.name.clone())
}

fn seat_name(c: &Chain, id: &Id) -> String {
    let n =
        c.g.escrow
            .as_ref()
            .and_then(|e| e.arbiters.iter().position(|a| a.0 == *id));
    match n {
        Some(i) => keys::arbiter_name(i as u64),
        None => hex32(id)[..16].to_string(),
    }
}

/// Human-readable lifecycle of one escrow (also used by `zbond-verify`).
pub fn describe(c: &Chain, sh: &[u8; 32], r: &EscrowRec) -> String {
    let t = c.g.escrow.as_ref().map(|e| e.t_seal).unwrap_or(0);
    let mut o = format!("escrow {}: phase {}\n", hex32(sh), r.phase(t));
    for (i, s) in r.seals.iter().enumerate() {
        match s.as_ref().and_then(|s| find_body(c, &s.msg)) {
            Some((_, _, h)) => o += &format!("  EscrowSeal dealer {} at height {h}\n", i + 1),
            None => o += &format!("  EscrowSeal dealer {}: missing\n", i + 1),
        }
    }
    o += &format!(
        "  SealAck ok seats {:?}, nak seats {:?}; EscrowOpened {:?} (t_seal {t})\n",
        r.acks, r.naks, r.opened
    );
    if let Some((by, ev, h)) = r.dispute {
        o += &format!(
            "  DisputeOpen by {} at height {h}, evidence {}\n",
            if by == 1 { "buyer" } else { "seller" },
            &hex32(&ev)[..16]
        );
    }
    if let Some((a, h)) = r.arbiter {
        o += &format!(
            "  ArbiterAssigned {} ({}) at height {h}\n",
            seat_name(c, &a),
            hex32(&a)
        );
    }
    for (seat, id) in &r.releases {
        let h = find_body(c, id).map(|x| x.2).unwrap_or(0);
        o += &format!("  ShareRelease seat {seat} at height {h}\n");
    }
    if !r.done_votes.is_empty() {
        o += &format!(
            "  EscrowDone votes {:?}\n",
            r.done_votes.keys().collect::<Vec<_>>()
        );
    }
    if let Some((tx, h)) = r.done {
        o += &format!("  done at height {h}, txid {}\n", hex32(&tx));
    }
    o
}

/// Lifecycle consistency of every escrow in a replayed state (for `zbond-verify`). Empty = consistent.
pub fn check_lifecycle(c: &Chain) -> Vec<String> {
    let mut bad = vec![];
    let t = c.g.escrow.as_ref().map(|e| e.t_seal).unwrap_or(0);
    for (sh, r) in &c.st.escrows {
        let s = &hex32(sh)[..16];
        if r.opened.is_some() && (r.acks.len() as u64) < t {
            bad.push(format!("{s}: opened with fewer than t_seal acks"));
        }
        if r.dispute.is_some() && r.opened.is_none() {
            bad.push(format!("{s}: dispute before EscrowOpened"));
        }
        if let Some((a, ah)) = r.arbiter {
            match r.dispute {
                None => bad.push(format!("{s}: arbiter without dispute")),
                Some((_, _, dh)) => {
                    if ah <= dh {
                        bad.push(format!("{s}: arbiter assigned at {ah}, dispute at {dh}"));
                    }
                    // re-run the lottery from the replayed hash of block ah − 1 (the dispute block, or a later one when
                    // nobody could take the case at first, А-34.25). Without a stake config the eligible set depends
                    // only on genesis and the parties, so the draw happens at dh + 1; with one (§15.11) it depends on
                    // the state at block ah (stakes, fees, open cases), which the full replay already recomputes and
                    // checks against every header's state_root — here only the stake and fee of the drawn arbiter are
                    // checked.
                    let prev = c
                        .roots
                        .get((ah as usize).saturating_sub(2))
                        .map(|x| x.0)
                        .unwrap_or([0; 32]);
                    match c.g.escrow.as_ref().and_then(|e| e.stake.as_ref()) {
                        None => {
                            // §15.14: with the Zcash beacon the draw is at the block after the beacon was fixed
                            let expect = match &r.beacon {
                                Some(b) => b.fixed.map(|x| x.1 + 1),
                                None => Some(dh + 1),
                            };
                            if Some(ah) != expect {
                                bad.push(format!("{s}: arbiter assigned at {ah}, dispute at {dh}"));
                            }
                            let mut st = c.st.clone();
                            st.escrows.get_mut(sh).expect("own key").arbiter = None;
                            if zbond_gov_core::escrow::lottery(&c.g, &st, &prev, sh) != Some(a) {
                                bad.push(format!("{s}: assigned arbiter differs from the lottery"));
                            }
                        }
                        Some(_) => {
                            let ar = c.st.arbs.get(&a);
                            let staked = ar
                                .and_then(|x| x.stake.as_ref())
                                .and_then(|st| st.active)
                                .is_some_and(|h| h < ah);
                            let fee_ok = matches!((&r.arb_terms, r.terms), (Some((fee, _)), Some((_, cap))) if *fee <= cap);
                            if !staked || !fee_ok {
                                bad.push(format!("{s}: assigned arbiter had no accepted stake or its fee exceeds the cap"));
                            }
                            // §15.12: the parties' arbiter, when assigned, works at the fee it consented to
                            if let Some((n, Some((cfee, _, _)))) = &r.named {
                                if *n == a && r.arb_terms.as_ref().map(|x| x.0) != Some(*cfee) {
                                    bad.push(format!("{s}: the parties' arbiter is assigned at another fee than its ArbAccept"));
                                }
                            }
                        }
                    }
                    if a == r.buyer || a == r.seller {
                        bad.push(format!("{s}: a party is the arbiter"));
                    }
                    let named_here = matches!(&r.named, Some((n, Some(_))) if *n == a);
                    if c.g.escrow.as_ref().is_some_and(|e| e.beacon_k.is_some()) && !named_here {
                        match r.beacon.as_ref().and_then(|b| b.fixed) {
                            Some((_, fh)) if fh < ah => {}
                            _ => {
                                bad.push(format!("{s}: lottery before the Zcash beacon was fixed"))
                            }
                        }
                    }
                }
            }
        }
        for (seat, id) in &r.releases {
            let h = find_body(c, id).map(|x| x.2).unwrap_or(0);
            match r.arbiter {
                Some((_, ah)) if h >= ah => {}
                _ => bad.push(format!(
                    "{s}: ShareRelease of seat {seat} at {h} before ArbiterAssigned"
                )),
            }
            if !r.acks.contains(seat) {
                bad.push(format!("{s}: ShareRelease of seat {seat} that did not ack"));
            }
            if let Some((_, dh)) = r.done {
                if h > dh {
                    bad.push(format!("{s}: ShareRelease after EscrowDone"));
                }
            }
        }
    }
    bad
}

/// `zbond-verify` section: one line per escrow and a lifecycle check.
pub fn report(r: &mut crate::verify::Report, c: &Chain) {
    use crate::verify::Level;
    let t = c.g.escrow.as_ref().map(|e| e.t_seal).unwrap_or(0);
    for (sh, e) in &c.st.escrows {
        let arb = e
            .arbiter
            .map(|(a, h)| {
                let by = match &e.named {
                    Some((n, Some(_))) if *n == a => " (chosen by the parties)",
                    Some(_) => {
                        " (lottery; the parties' arbiter did not consent or could not take it)"
                    }
                    None => " (lottery)",
                };
                format!(", arbiter {} at {h}{by}", seat_name(c, &a))
            })
            .unwrap_or_default();
        r.push(
            Level::Ok,
            "escrow",
            format!(
                "{}…: {} (acks {:?}, releases {:?}{arb})",
                &hex32(sh)[..16],
                e.phase(t),
                e.acks,
                e.releases.keys().collect::<Vec<_>>()
            ),
        );
    }
    if c.g.escrow.as_ref().is_some_and(|e| e.stake.is_some()) {
        for l in stake_lines(c).lines() {
            r.push(Level::Ok, "escrow stake", l.trim().to_string());
        }
    }
    let bad = check_lifecycle(c);
    if bad.is_empty() {
        r.push(Level::Ok, "escrow lifecycle", format!("{} escrow(s): opened ⇐ t_seal acks, dispute ⇐ opened, arbiter = the parties' consenting arbiter (§15.12) or the lottery ({}), ShareRelease only after ArbiterAssigned by an acked seat, none after done", c.st.escrows.len(), if c.g.escrow.as_ref().is_some_and(|e| e.beacon_k.is_some()) { "seeded by the hash of Zcash block z fixed by t_seal seats, §15.14" } else { "block_hash(dispute)" }));
    } else {
        for b in bad {
            r.push(Level::Fail, "escrow lifecycle", b);
        }
    }
}

/// Directory of a validator's own epoch KEM keys (§15.15): `<demo>/kem-epochs/<name>/epoch-<E>.seed`. A key is a
/// random 32-byte seed; deleting the file destroys it (the genesis key of the demo is derived from the key file).
fn epoch_dir(demo: &Path, name: &str) -> std::path::PathBuf {
    demo.join("kem-epochs").join(name)
}

/// Own epoch keys, newest first.
fn epoch_keys(demo: &Path, name: &str) -> Vec<(u64, zbond_deal_chat::Party)> {
    let mut v = vec![];
    if let Ok(rd) = std::fs::read_dir(epoch_dir(demo, name)) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            let Some(ep) = n
                .strip_prefix("epoch-")
                .and_then(|x| x.strip_suffix(".seed"))
                .and_then(|x| x.parse::<u64>().ok())
            else {
                continue;
            };
            // А-39.5: only canonical names, so `forget` removes exactly the file it read
            if n != format!("epoch-{ep}.seed") {
                continue;
            }
            if let Ok(seed) = std::fs::read(e.path()) {
                if let Ok(seed) = <[u8; 32]>::try_from(seed.as_slice()) {
                    v.push((ep, zbond_deal_chat::Party::from_seed(&seed)));
                }
            }
        }
    }
    v.sort_by_key(|b| std::cmp::Reverse(b.0));
    v
}

/// Every KEM key a seat holds: its epoch keys (newest first), then its genesis key. `min_epoch`: only epoch keys of
/// that epoch or later (`forget` checks what remains); the genesis key counts as epoch 0.
fn own_parties(demo: &Path, kf: &KeyFile, min_epoch: u64) -> Vec<(String, zbond_deal_chat::Party)> {
    let mut v: Vec<(String, zbond_deal_chat::Party)> = epoch_keys(demo, &kf.name)
        .into_iter()
        .filter(|(e, _)| *e >= min_epoch)
        .map(|(e, p)| (format!("epoch-{e} key"), p))
        .collect();
    if min_epoch == 0 {
        v.push(("genesis key".into(), keys::kem_party(kf)));
    }
    v
}

/// Opens this seat's two pieces of `r` with its own keys: those of its latest `SealRotate` (§15.15) or, without one,
/// those of the two seals. Returns the pieces and which key opened them.
fn open_own(
    demo: &Path,
    kf: &KeyFile,
    c: &Chain,
    r: &EscrowRec,
    sh: &[u8; 32],
    seat: u64,
    from_seals: bool,
) -> Result<([es::Scalar; 2], String), String> {
    open_own_with(demo, kf, c, r, sh, seat, from_seals, 0)
}

#[allow(clippy::too_many_arguments)]
fn open_own_with(
    demo: &Path,
    kf: &KeyFile,
    c: &Chain,
    r: &EscrowRec,
    sh: &[u8; 32],
    seat: u64,
    from_seals: bool,
    min_epoch: u64,
) -> Result<([es::Scalar; 2], String), String> {
    let cid = c.g.chain_id();
    let (pubs, encs) = seal_parts(c, r)?;
    let parties = own_parties(demo, kf, min_epoch);
    let rot = match r.rotations.get(&seat) {
        Some((e, id)) if !from_seals => match find_body(c, id) {
            Some((_, EscBody::SealRotate { enc, .. }, _)) => Some((*e, enc)),
            _ => return Err("SealRotate message not found in own replay".into()),
        },
        _ => None,
    };
    let mut out = [es::Scalar::from(0u64); 2];
    let mut used = vec![];
    for i in 0..2usize {
        let dealer = i as u8 + 1;
        let hit = parties.iter().find_map(|(label, p)| {
            let res = match &rot {
                Some((e, enc)) => {
                    es::open_rotated_piece(p, &cid, sh, dealer, seat, *e, &pubs[i], &enc[i])
                }
                None => es::open_seal_piece(
                    p,
                    &cid,
                    sh,
                    dealer,
                    seat,
                    &pubs[i],
                    &encs[i][seat as usize],
                ),
            };
            res.ok().map(|x| (x, label.clone()))
        });
        let Some((x, label)) = hit else {
            return Err(format!(
                "no own key opens the piece of dealer {dealer} ({}; its key destroyed or never held)",
                match &rot {
                    Some((e, _)) => format!("re-sealed in epoch {e}"),
                    None => "as sealed".into(),
                }
            ));
        };
        out[i] = x;
        used.push(label);
    }
    used.dedup();
    let what = match rot {
        Some((e, _)) => format!("re-sealed pieces of epoch {e}, {}", used.join(" + ")),
        None => format!("sealed pieces, {}", used.join(" + ")),
    };
    Ok((out, what))
}

/// А-38.1: `(own Zcash tip at the seat's first sight of the dispute, recorded now?)`; the record is written once
/// (`<demo>/beacon-journal/<validator>/<setup_hash>`) and never overwritten.
#[cfg_attr(not(feature = "testnet"), allow(dead_code))]
fn beacon_journal(demo: &Path, name: &str, sh: &[u8; 32], tip: u64) -> Result<(u64, bool), String> {
    let p = demo.join("beacon-journal").join(name).join(hex32(sh));
    match std::fs::read_to_string(&p) {
        Ok(t) => t
            .trim()
            .parse::<u64>()
            .map(|v| (v, false))
            .map_err(|_| format!("{}: corrupt beacon journal", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            write_secret(&p, format!("{tip}\n").as_bytes())?;
            Ok((tip, true))
        }
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

/// One escrow of `zbond escrow rotate`: re-seal this seat's pieces to the epoch-`e` key, check, submit.
#[allow(clippy::too_many_arguments)]
fn rotate_one(
    demo: &Path,
    api: &dyn Api,
    kf: &KeyFile,
    s: &TreasurySigner,
    cid: &[u8; 32],
    sh: &[u8; 32],
    e: u64,
    ek: &[u8],
    x: &[u8; 32],
    mine: &(u64, zbond_deal_chat::Party),
) -> Result<String, String> {
    let sh = *sh;
    let cid = *cid;
    let (ek, x) = (ek.to_vec(), *x);
    let r = &s.chain.st.escrows[&sh];
    let (pieces, from) = open_own(demo, kf, &s.chain, r, &sh, s.seat, false)?;
    let enc = es::reseal_own(
        &pieces,
        &ek,
        &x,
        &cid,
        &sh,
        s.seat,
        e,
        &mut rand_core::OsRng,
    )
    .map_err(|err| format!("{err:?}"))?;
    // the old key is destroyed later: check now that the new ciphertexts open with the new key
    let back = es::open_rotated(
        &mine.1,
        &cid,
        &sh,
        s.seat,
        e,
        &seal_parts(&s.chain, r)?.0,
        [&enc[0], &enc[1]],
    )
    .map_err(|err| format!("re-sealed pieces do not open: {err:?}"))?;
    if back != pieces {
        return Err("re-sealed pieces differ".into());
    }
    let body = EscBody::SealRotate {
        setup_hash: sh,
        seat: s.seat,
        epoch: e,
        enc,
    };
    let (_, h) = submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
    Ok(format!(
        "{}: SealRotate {}… seat {} → epoch-{} key (from {from}) included at height {h}\n",
        s.name,
        &hex32(&sh)[..16],
        s.seat,
        mine.0
    ))
}

fn write_secret(p: &Path, b: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    // А-39.6: write a temporary file, then link it to the name (atomic create: the name never holds a partial record)
    let mut nonce = [0u8; 8];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let tmp = p.with_extension(format!("tmp-{}", hex::encode(nonce)));
    use std::io::Write;
    let r = o
        .open(&tmp)
        .and_then(|mut f| f.write_all(b).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::hard_link(&tmp, p));
    let _ = std::fs::remove_file(&tmp);
    r.map_err(|e| format!("{}: {e}", p.display()))
}

/// А-39.4: best-effort destruction of a secret file: overwrite it in place with zeros (no truncation), sync, unlink.
/// A copy-on-write or journaling file system, an SSD's remapping or a backup may still keep the old bytes.
pub(crate) fn wipe_file(p: &Path) -> Result<(), String> {
    use std::io::Write;
    let len = std::fs::metadata(p)
        .map_err(|e| format!("{}: {e}", p.display()))?
        .len();
    if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(p) {
        let _ = f
            .write_all(&vec![0u8; len as usize])
            .and_then(|_| f.sync_all());
    }
    std::fs::remove_file(p).map_err(|e| format!("{}: {e}", p.display()))
}

fn setup_arg(a: &Args) -> Result<[u8; 32], String> {
    parse_hex32(a.req("setup")?)
}

fn validator(demo: &Path, api: &dyn Api, name: &str) -> Result<(TreasurySigner, KeyFile), String> {
    let mut s = TreasurySigner::open(demo, name)?;
    s.sync(api)?;
    let kf = KeyFile::load(demo, name)?;
    Ok((s, kf))
}

pub fn run(api: &dyn Api, demo: &Path, g: &Genesis, a: &Args) -> Result<String, String> {
    let cfg = g
        .escrow
        .as_ref()
        .ok_or("this devnet genesis has no escrow config (zbond genesis --escrow-sealed)")?;
    let cid = g.chain_id();
    let cmd: Vec<&str> = a.pos.iter().skip(1).map(|s| s.as_str()).collect();
    match cmd.as_slice() {
        ["seal"] => {
            let kf = KeyFile::load(demo, a.req("user")?)?;
            let f = a.req("seal")?;
            let j: J =
                serde_json::from_str(&std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?)
                    .map_err(|e| e.to_string())?;
            if !matches!(
                j["format"].as_str(),
                Some("zbond-escrow-seal-v1") | Some("zkf-escrow-seal-v1")
            ) {
                return Err(format!("{f}: not a zbond-escrow-seal-v1 file"));
            }
            let raw =
                hex::decode(j["body_cbor"].as_str().unwrap_or("")).map_err(|e| e.to_string())?;
            let v = decode(&raw).map_err(|c| format!("seal body 0x{c:04X}"))?;
            let mut b =
                EscBody::parse(T_ESCROW_SEAL, &v).map_err(|c| format!("seal body 0x{c:04X}"))?;
            if cfg.epoch_len.is_some() {
                // А-39.3: the dealer sealed to seat keys read from a file; post only if they are the keys the chain
                // has for the seal's epoch in our own replay (a forged keys file would route the pieces elsewhere).
                let EscBody::Seal { epoch: Some(e), .. } = &b else {
                    return Err("seal without its key epoch on a chain with seat-key epochs".into());
                };
                let c = replay(api, g)?;
                let want = zbond_gov_core::escrow::seat_keys_digest(
                    *e,
                    &zbond_gov_core::escrow::seat_keys_at(g, &c.st, *e),
                );
                if j["seat_keys_digest"].as_str() != Some(hex32(&want).as_str()) {
                    return Err(format!("{f}: REFUSED: sealed to seat keys that are not the chain's keys of epoch {e} in own replay (height {}); get them with `zbond escrow seat-keys` from your own node", c.height()));
                }
            }
            if let (Some(n), EscBody::Seal { named, terms, .. }) = (a.opt("arbiter"), &mut b) {
                if terms.is_none() {
                    return Err("--arbiter needs a stake config (genesis --escrow-stake)".into());
                }
                *named = Some(arbiter_id(g, n)?);
            }
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, T_ESCROW_SEAL, b.to_value()),
            )?;
            let chosen = match &b {
                EscBody::Seal {
                    named: Some(id), ..
                } => {
                    format!("; arbiter chosen by the parties: {}", arbiter_label(g, id))
                }
                _ => "; arbiter: the chain's lottery".into(),
            };
            Ok(format!(
                "{}: EscrowSeal for {} included at height {h} ({} bytes CBOR){chosen}\n",
                kf.name,
                hex32(&b.setup_hash().unwrap_or_default()),
                raw.len()
            ))
        }
        ["ack"] => {
            let sh = setup_arg(a)?;
            let (s, kf) = validator(demo, api, a.req("validator")?)?;
            let r = rec(&s.chain, &sh)?;
            if r.acks.contains(&s.seat) || r.naks.contains(&s.seat) {
                return Err(format!(
                    "{}: own replay: seat {} already answered the seals",
                    s.name, s.seat
                ));
            }
            let res = open_own(demo, &kf, &s.chain, r, &sh, s.seat, true);
            let ok = res.is_ok();
            let body = EscBody::Ack {
                setup_hash: sh,
                seat: s.seat,
                ok,
            };
            let (_, h) = submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
            Ok(format!(
                "{}: own pieces of seat {} {}; SealAck({}) included at height {h}\n",
                s.name,
                s.seat,
                match &res {
                    Ok((_, k)) => format!("open and match both dealers' commitments ({k})"),
                    Err(e) => format!("REFUSED: {e}"),
                },
                if ok { "ok" } else { "nak" }
            ))
        }
        ["status"] => {
            let c = replay(api, g)?;
            let sh = setup_arg(a)?;
            let r = rec(&c, &sh)?;
            let mut o = describe(&c, &sh, r);
            if let Some(u) = a.opt("user") {
                o = format!("{u}'s own replay (height {}):\n{o}", c.height());
            }
            o += &format!("PHASE={}\n", r.phase(cfg.t_seal));
            if let Some((ar, _)) = r.arbiter {
                o += &format!("ARBITER={}\n", seat_name(&c, &ar));
            }
            if let Some(bc) = &r.beacon {
                o += &format!("BEACON_Z={}\n", bc.z);
                o += &format!("BEACON_VOTES={}\n", bc.votes.len());
                if let Some((hz, fh)) = bc.fixed {
                    o += &format!("BEACON={} (fixed at height {fh})\n", hex32(&hz));
                }
            }
            if !r.rotations.is_empty() {
                let v: Vec<String> = r
                    .rotations
                    .iter()
                    .map(|(k, (e, _))| format!("{k}:{e}"))
                    .collect();
                o += &format!("ROTATIONS={}\n", v.join(","));
            }
            if let Some((n, acc)) = &r.named {
                o += &format!(
                    "NAMED={}\nCONSENT={}\n",
                    seat_name(&c, n),
                    if acc.is_some() { "yes" } else { "no" }
                );
            }
            Ok(o)
        }
        ["dispute"] => {
            let kf = KeyFile::load(demo, a.req("user")?)?;
            let sh = setup_arg(a)?;
            let c = replay(api, g)?;
            let r = rec(&c, &sh)?;
            let me = kf.key().id();
            let by = match a.opt("by") {
                Some("buyer") => 1,
                Some("seller") => 2,
                _ if me == r.buyer => 1,
                _ if me == r.seller => 2,
                _ => 1,
            };
            let evidence = match a.opt("evidence") {
                Some(e) => parse_hex32(e)?,
                None => zbond_gov_core::hash::h("ZKF_DemoEvid_v1", &sh),
            };
            let body = EscBody::Dispute {
                setup_hash: sh,
                by,
                evidence,
            };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            // §15.12: a named arbiter that consented and can take the case is assigned without the lottery;
            // checked on our replay before the dispute block (the hook re-checks at height h + 1).
            let beacon = cfg
                .beacon_k
                .map(|_| {
                    let z = replay(api, g)
                        .ok()
                        .and_then(|c2| c2.st.escrows.get(&sh).and_then(|r| r.beacon.clone()))
                        .map(|b| b.z.to_string())
                        .unwrap_or("?".into());
                    (z.clone(), format!("the lottery waits for the hash of Zcash block {z} (§15.14: t_seal seats vote it, zbond escrow beacon)"))
                });
            let how = match zbond_gov_core::escrow::named_arbiter(g, &c.st, &sh) {
                Some((n, fee, _)) => format!(
                    "the parties' arbiter {} (consented at {fee} bp) is assigned at height {} if it can still take the case, else the lottery draws from block_hash({h})",
                    arbiter_label(g, &n),
                    h + 1
                ),
                None => match &beacon {
                    Some((_, w)) => w.clone(),
                    None => format!("the arbiter is drawn from block_hash({h}) at height {}", h + 1),
                },
            };
            let zl = beacon
                .map(|(z, _)| format!("BEACON_Z={z}\n"))
                .unwrap_or_default();
            Ok(format!(
                "{}: DisputeOpen included at height {h}; {how}\n{zl}",
                kf.name
            ))
        }
        ["release"] => {
            let sh = setup_arg(a)?;
            let (s, kf) = validator(demo, api, a.req("validator")?)?;
            let unchecked = a.flag("unchecked");
            let r = rec(&s.chain, &sh)?;
            let assigned = r.arbiter.map(|x| x.0);
            if !unchecked {
                if r.done.is_some() {
                    return Err(format!(
                        "{}: own replay: escrow is done; refusing to release",
                        s.name
                    ));
                }
                if assigned.is_none() {
                    return Err(format!(
                        "{}: own replay: no ArbiterAssigned for this escrow; the seat stays sealed",
                        s.name
                    ));
                }
                if !r.acks.contains(&s.seat) {
                    return Err(format!(
                        "{}: own replay: this seat did not ack the seals; nothing to release",
                        s.name
                    ));
                }
                if r.releases.contains_key(&s.seat) {
                    return Err(format!("{}: own replay: already released", s.name));
                }
            }
            let target = match (assigned, a.opt("to")) {
                (Some(x), None) => x,
                (_, Some(n)) => KeyFile::load(demo, n)?.key().id(),
                (None, None) => cfg.arbiters[0].0,
            };
            if !unchecked && Some(target) != assigned {
                return Err("release goes only to the assigned arbiter".into());
            }
            let (_, ek, x_pk) =
                zbond_gov_core::escrow::arbiter_of(&s.chain.g, &s.chain.st, &target)
                    .ok_or("target is not an arbiter (genesis or elected)")?;
            let (pieces, from) = open_own(demo, &kf, &s.chain, r, &sh, s.seat, false)
                .map_err(|e| format!("{}: own pieces do not open: {e}", s.name))?;
            let enc = es::release_to_arbiter(
                &pieces,
                &ek,
                &x_pk,
                &target,
                &cid,
                &sh,
                s.seat,
                &mut rand_core::OsRng,
            )
            .map_err(|e| format!("{e:?}"))?;
            let body = EscBody::Release {
                setup_hash: sh,
                seat: s.seat,
                enc,
            };
            let (_, h) = submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
            Ok(format!(
                "{}: ShareRelease of seat {} to {} included at height {h} (from {from})\n",
                s.name,
                s.seat,
                seat_name(&s.chain, &target)
            ))
        }
        ["done"] => {
            let sh = setup_arg(a)?;
            let (s, _) = validator(demo, api, a.req("validator")?)?;
            let r = rec(&s.chain, &sh)?;
            if r.done.is_some() {
                return Err(format!("{}: own replay: already done", s.name));
            }
            let mut txid = parse_hex32(a.req("txid")?)?;
            txid.reverse(); // display order → internal byte order (as zbond-testnet prints TXID)
                            // А-31.9: with --lightwalletd the seat votes only for a txid its OWN Zcash node has mined zc_conf deep
                            // (the escrow FVK is not the validators', so the spend itself is not matched to this escrow).
            let seen = match a.opt("lightwalletd") {
                Some(_) => done_tx_check(a, &txid, g.params.zc_conf)?,
                None => String::new(),
            };
            let body = EscBody::Done {
                setup_hash: sh,
                seat: s.seat,
                txid,
            };
            let (_, h) = submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
            Ok(format!(
                "{}: EscrowDone vote included at height {h}{seen}\n",
                s.name
            ))
        }
        ["arb-register"] => {
            let kf = KeyFile::load(demo, a.req("arbiter")?)?;
            let fee: u64 = a.req("fee")?.parse().map_err(|_| "--fee: ‱ of the deal")?;
            let payout = a.req("payout")?.to_string();
            let body = EscBody::ArbRegister {
                payout: payout.clone(),
                fee,
            };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            Ok(format!(
                "{}: ArbRegister fee {fee} bp, payout {}… included at height {h}\n",
                kf.name,
                &payout[..payout.len().min(24)]
            ))
        }
        ["arb-stand"] => {
            let kf = KeyFile::load(demo, a.req("as")?)?;
            let p = keys::kem_party(&kf);
            let body = EscBody::ArbStand {
                ek: p.public().ek.clone(),
                x_pk: p.public().x_pk,
            };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            let w = g
                .escrow
                .as_ref()
                .and_then(|e| e.elect.as_ref())
                .map_or(0, |e| e.window);
            Ok(format!(
                "{}: ArbStand included at height {h}; people with completed deals vote until height {}\n",
                kf.name,
                h + w
            ))
        }
        ["arb-vote"] => {
            // А-82: an ElGamal ballot under the tally committee's key with its proofs; nobody but the committee's
            // threshold tally of the weighted sums ever learns a choice.
            let kf = KeyFile::load(demo, a.req("as")?)?;
            let target = who_id(demo, g, a.req("target")?)?;
            let ch = match (a.flag("yes"), a.flag("no"), a.flag("abstain")) {
                (true, false, false) => zbond_gov_core::ballot::Choice::Yes,
                (false, true, false) => zbond_gov_core::ballot::Choice::No,
                (false, false, true) => zbond_gov_core::ballot::Choice::Abstain,
                _ => return Err("give one of --yes, --no, --abstain".into()),
            };
            let c = replay(api, g)?;
            if g.escrow
                .as_ref()
                .and_then(|e| e.elect.as_ref())
                .is_some_and(|e| e.zk)
            {
                // А-84 (§15.17): a STARK proves the right and the weight; a throwaway ID submits it.
                let body = zbond_gov_core::escrow::zk_vote_body(
                    g,
                    &c.st,
                    &kf.key().id(),
                    &keys::rep_secret(&kf),
                    &target,
                    ch,
                )
                .map_err(|e| {
                    format!(
                        "{}: cannot vote: {}",
                        kf.name,
                        zbond_gov_core::escrow::code_name(e).unwrap_or("?")
                    )
                })?;
                let (w, slots) = match &body {
                    EscBody::ArbVoteZk { wsum, slots, .. } => (wsum.min(&40_000) / 100, *slots),
                    _ => unreachable!(),
                };
                let anon = keys::anon_key(
                    &kf,
                    &c.st.arbs[&target].poll.as_ref().expect("poll").id(&target),
                );
                let reg = zbond_gov_core::cbor::Value::umap(vec![
                    (0, zbond_gov_core::cbor::Value::bytes(&anon.ed_pk())),
                    (1, zbond_gov_core::cbor::Value::bytes(&anon.mldsa_pk())),
                ]);
                if !c.st.ids.contains_key(&anon.id()) {
                    submit_wait(
                        api,
                        &signed_env(&anon, &cid, zbond_gov_core::stf::T_ID_REGISTER, reg),
                    )?;
                }
                let (_, h) =
                    submit_wait(api, &signed_env(&anon, &cid, body.typ(), body.to_value()))?;
                return Ok(format!(
                    "{}: zero-knowledge ArbVoteZk on {}… included at height {h} (weight {w}, {slots} deals; \
                     submitted by throwaway ID {}…)\n",
                    kf.name,
                    &hex32(&target)[..12],
                    &hex32(&anon.id())[..12]
                ));
            }
            let p =
                c.st.arbs
                    .get(&target)
                    .and_then(|r| r.poll.as_ref())
                    .ok_or("no vote about this ID in own replay")?;
            let b = zbond_gov_core::ballot::make_ballot_rand(
                g.committee_pk(),
                &cid,
                &p.id(&target),
                &kf.key().id(),
                ch,
            );
            let body = EscBody::ArbVote {
                target,
                ct: b.ct,
                proof: b.proof,
            };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            Ok(format!(
                "{}: secret ArbVote on {}… included at height {h}\n",
                kf.name,
                &hex32(&target)[..12]
            ))
        }
        ["arb-tally"] => {
            let kf = KeyFile::load(demo, a.req("member")?)?;
            let idx = kf.member.ok_or("not a tally committee member")?;
            let share = kf.share_scalar().ok_or("no committee share")?;
            let target = who_id(demo, g, a.req("target")?)?;
            let c = replay(api, g)?;
            let p =
                c.st.arbs
                    .get(&target)
                    .and_then(|r| r.poll.as_ref())
                    .ok_or("no vote about this ID in own replay")?;
            let pt = |x: &[u8; 32]| {
                zbond_gov_core::group::decode_point(x).map_err(|_| "bad sum point".to_string())
            };
            let (d, proof) = zbond_gov_core::ballot::tally_share_rand(
                &cid,
                &p.id(&target),
                idx,
                &share,
                &pt(&p.sums[0])?,
                &pt(&p.sums[2])?,
            );
            let body = EscBody::ArbTally {
                target,
                member: idx,
                d,
                proof,
            };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            Ok(format!(
                "{}: ArbTally share {idx} for {}… included at height {h}\n",
                kf.name,
                &hex32(&target)[..12]
            ))
        }
        ["rep-bind"] => {
            // А-84 (§15.17): register the reputation key once and bind every completed deal to it.
            let kf = KeyFile::load(demo, a.req("as")?)?;
            let sec = keys::rep_secret(&kf);
            let me = kf.key().id();
            let c = replay(api, g)?;
            let mut o = String::new();
            if !c.st.zkrep.keys.contains_key(&me) {
                let body = zbond_gov_core::escrow::zk_key_body(&sec);
                let (_, h) = submit_wait(
                    api,
                    &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
                )?;
                o += &format!("{}: RepKey included at height {h}\n", kf.name);
            }
            let todo = zbond_gov_core::escrow::zk_unbound(g, &c.st, &me);
            for e in &todo {
                let body =
                    zbond_gov_core::escrow::zk_bind_body(g, &c.st, &me, &sec, e).map_err(|x| {
                        format!(
                            "bind: {}",
                            zbond_gov_core::escrow::code_name(x).unwrap_or("?")
                        )
                    })?;
                let (_, h) = submit_wait(
                    api,
                    &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
                )?;
                o += &format!(
                    "{}: RepBind of deal {}… included at height {h}\n",
                    kf.name,
                    &hex32(e)[..12]
                );
            }
            if todo.is_empty() {
                o += &format!("{}: no completed deal left to bind\n", kf.name);
            }
            Ok(o)
        }
        ["arb-recall"] => {
            let kf = KeyFile::load(demo, a.req("as")?)?;
            let an = a.req("arbiter")?;
            let arbiter = who_id(demo, g, an)?;
            let body = EscBody::ArbRecall { arbiter };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            Ok(format!(
                "{}: ArbRecall opened a secret vote on removing {}… at height {h}\n",
                kf.name,
                &hex32(&arbiter)[..12]
            ))
        }
        ["ruled"] => {
            // А-86 (§15.18): the assigned arbiter states the outcome of its case before the payout is attested.
            let kf = KeyFile::load(demo, a.req("arbiter")?)?;
            let sh = setup_arg(a)?;
            let outcome = match a.req("outcome")? {
                "release" => 1,
                "refund" => 2,
                "compensate" => 3,
                _ => return Err("--outcome release|refund|compensate".into()),
            };
            let body = EscBody::ArbRuled {
                setup_hash: sh,
                outcome,
            };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            Ok(format!(
                "{}: ArbRuled ({}) included at height {h}; the losing party earns nothing from this deal and has no say in arbiter elections for a year\n",
                kf.name,
                a.req("outcome")?
            ))
        }
        ["elections"] => {
            let c = replay(api, g)?;
            let el = elections(&c);
            if a.flag("json") {
                return Ok(serde_json::to_string_pretty(&el).unwrap() + "\n");
            }
            let mut o = format!("arbiter votes (own replay, height {}):\n", c.height());
            for x in el["polls"].as_array().unwrap() {
                o += &format!(
                    "  {} {} opened h {} until h {}: {} voters, weight {} -> yes {} no {} -> {}\n",
                    x["kind"].as_str().unwrap_or(""),
                    &x["target"].as_str().unwrap_or("")[..12],
                    x["opened"],
                    x["until"],
                    x["voters"],
                    x["weight"],
                    x["yes"],
                    x["no"],
                    x["status"].as_str().unwrap_or("")
                );
            }
            Ok(o)
        }
        ["arbiters"] => {
            let c = replay(api, g)?;
            let sh = a.opt("setup").map(parse_hex32).transpose()?;
            let cat = catalog(&c, sh.as_ref());
            if a.flag("json") {
                return Ok(serde_json::to_string_pretty(&cat).unwrap() + "\n");
            }
            let mut o = format!(
                "arbiters (own replay, height {}, Zcash tip {}):\n",
                c.height(),
                c.st.zc_tip
            );
            for x in cat["arbiters"].as_array().unwrap() {
                o += &format!(
                    "  {:<9} fee {:>5}  stake {:>12}  margin {:>6}  open {}  {}{}\n",
                    x["name"].as_str().unwrap_or(""),
                    x["fee_bp"]
                        .as_u64()
                        .map(|f| format!("{f} bp"))
                        .unwrap_or("—".into()),
                    x["stake_zat"]
                        .as_u64()
                        .map(|v| format!("{v} zat"))
                        .unwrap_or("—".into()),
                    x["margin"]
                        .as_i64()
                        .map(|m| m.to_string())
                        .unwrap_or("—".into()),
                    x["open_cases"],
                    x["state"].as_str().unwrap_or(""),
                    match x["can_take"].as_bool() {
                        Some(true) => "  ✓ can take this deal",
                        Some(false) => "  ✗ cannot take this deal",
                        None => "",
                    }
                );
            }
            Ok(o)
        }
        ["auto"] => {
            // Demo validator loop (one pass; call it every few seconds): from own replay, do what this seat owes.
            let name = a.req("validator")?;
            let seat = KeyFile::load(demo, name)?
                .seat
                .ok_or(format!("{name} is not a validator seat"))?;
            let c = replay(api, g)?;
            let mut out = String::new();
            for (sh, r) in &c.st.escrows {
                if r.done.is_some() {
                    continue;
                }
                let hx = hex32(sh);
                let mut todo: Vec<(&str, Vec<(String, String)>)> = vec![];
                if r.seals.iter().all(Option::is_some)
                    && !r.acks.contains(&seat)
                    && !r.naks.contains(&seat)
                {
                    todo.push(("ack", vec![]));
                }
                if r.dispute.is_some() && r.arbiter.is_none() && cfg.beacon_k.is_some() {
                    if let Some(l) = a.opt("lightwalletd") {
                        if !r
                            .beacon
                            .as_ref()
                            .is_some_and(|b| b.votes.contains_key(&seat))
                        {
                            let mut o = vec![("lightwalletd".to_string(), l.to_string())];
                            if let Some(n) = a.opt("network") {
                                o.push(("network".into(), n.into()));
                            }
                            todo.push(("beacon", o));
                        }
                    }
                }
                if r.arbiter.is_some() && !r.releases.contains_key(&seat) {
                    todo.push(("release", vec![]));
                }
                for (cmd, extra) in todo {
                    let mut opts = vec![
                        ("validator".to_string(), name.to_string()),
                        ("setup".to_string(), hx.clone()),
                    ];
                    opts.extend(extra);
                    let sub = Args {
                        pos: vec!["escrow".into(), cmd.into()],
                        opts,
                        flags: vec![],
                    };
                    match run(api, demo, g, &sub) {
                        Ok(m) => {
                            out += &format!(
                                "{} {cmd}: {}\n",
                                &hx[..12],
                                m.lines().next().unwrap_or("")
                            )
                        }
                        Err(e) => out += &format!("{} {cmd}: {e}\n", &hx[..12]),
                    }
                }
            }
            // А-93: every stake on chain this seat has not answered yet: check it on Zcash, StakeAck(ok|nak)
            if let (Some(_), Some(l)) = (cfg.stake.as_ref(), a.opt("lightwalletd")) {
                for (id, r) in &c.st.arbs {
                    let Some(st) = r.stake.as_ref() else { continue };
                    if st.acks.contains(&seat) || st.naks.contains(&seat) || st.slashed.is_some() {
                        continue;
                    }
                    let mut opts = vec![
                        ("validator".to_string(), name.to_string()),
                        ("arbiter".to_string(), hex32(id)),
                        ("lightwalletd".to_string(), l.to_string()),
                    ];
                    if let Some(n) = a.opt("network") {
                        opts.push(("network".into(), n.into()));
                    }
                    let sub = Args {
                        pos: vec!["escrow".into(), "stake-ack".into()],
                        opts,
                        flags: vec![],
                    };
                    let hx = hex32(id);
                    match run(api, demo, g, &sub) {
                        // "not mined yet": try again on the next pass instead of a nak
                        Err(e) => out += &format!("stake {} : {e}\n", &hx[..12]),
                        Ok(m) => {
                            out += &format!(
                                "stake {}: {}\n",
                                &hx[..12],
                                m.lines().next().unwrap_or("")
                            )
                        }
                    }
                }
            }
            // А-110: the seat's other duties, each from its own replay: its committee share of a vote whose window
            // closed (elections, recalls, appeals), its signature under the pen_100 of a slashed stake and under the
            // court payout of an upheld appeal, and sending them once enough seats signed.
            let me = KeyFile::load(demo, name)?;
            let lw: Vec<(String, String)> = a
                .opt("lightwalletd")
                .map(|l| ("lightwalletd".to_string(), l.to_string()))
                .into_iter()
                .chain(
                    a.opt("network")
                        .map(|n| ("network".to_string(), n.to_string())),
                )
                .collect();
            let mut duty = |cmd: &str,
                            mut opts: Vec<(String, String)>,
                            tag: &str|
             -> Result<String, String> {
                opts.extend(lw.iter().cloned());
                let sub = Args {
                    pos: vec!["escrow".into(), cmd.into()],
                    opts,
                    flags: vec![],
                };
                let r = run(api, demo, g, &sub);
                match &r {
                    Ok(m) => out += &format!("{tag} {cmd}: {}\n", m.lines().next().unwrap_or("")),
                    Err(e) => out += &format!("{tag} {cmd}: {e}\n",),
                }
                r
            };
            if let (Some(e), Some(idx)) = (cfg.elect.as_ref(), me.member) {
                for (id, r) in &c.st.arbs {
                    let Some(p) = r.poll.as_ref() else { continue };
                    if p.result.is_none()
                        && c.st.height + 1 >= p.h.saturating_add(e.window)
                        && !p.shares.contains_key(&idx)
                    {
                        let hx = hex32(id);
                        let _ = duty(
                            "arb-tally",
                            vec![
                                ("member".into(), name.to_string()),
                                ("target".into(), hx.clone()),
                            ],
                            &hx[..12],
                        );
                    }
                }
            }
            if cfg.stake.is_some() {
                let sent =
                    |what: &str, hx: &str| demo.join(format!("{name}.{what}-sent-{}", &hx[..16]));
                for (id, r) in &c.st.arbs {
                    let Some(st) = r.stake.as_ref().filter(|st| st.slashed.is_some()) else {
                        continue;
                    };
                    let hx = hex32(id);
                    let o = vec![
                        ("validator".into(), name.to_string()),
                        ("arbiter".into(), hx.clone()),
                    ];
                    if !st.sigs.contains_key(&seat) {
                        let _ = duty("slash-sign", o, &hx[..12]);
                    } else if st.sigs.len() as u64 >= cfg.t_seal
                        && !lw.is_empty()
                        && !sent("pen", &hx).exists()
                        && duty("slash-broadcast", o, &hx[..12]).is_ok()
                    {
                        let _ = std::fs::write(sent("pen", &hx), b"");
                    }
                }
                for (sh, r) in &c.st.escrows {
                    let Some(ap) = r.appeal.as_ref().filter(|ap| ap.upheld() && ap.owed > 0) else {
                        continue;
                    };
                    let hx = hex32(sh);
                    let o = vec![
                        ("validator".into(), name.to_string()),
                        ("setup".into(), hx.clone()),
                    ];
                    if !ap.sigs.contains_key(&seat) {
                        let _ = duty("court-sign", o, &hx[..12]);
                    } else if ap.sigs.len() as u64 >= cfg.t_seal
                        && !lw.is_empty()
                        && !sent("court", &hx).exists()
                        && duty("court-broadcast", o, &hx[..12]).is_ok()
                    {
                        let _ = std::fs::write(sent("court", &hx), b"");
                    }
                }
            }
            Ok(out)
        }
        ["arb-accept"] => {
            let name = a.req("arbiter")?;
            let kf = KeyFile::load(demo, name)?;
            let sh = setup_arg(a)?;
            let c = replay(api, g)?;
            let r = rec(&c, &sh)?;
            let me = arbiter_id(g, name)?;
            match &r.named {
                Some((n, _)) if *n != me => {
                    return Err(format!(
                        "{name}: own replay: the parties named {}, not me",
                        seat_name(&c, n)
                    ))
                }
                None => {
                    return Err(format!(
                        "{name}: own replay: this deal has no named arbiter (lottery)"
                    ))
                }
                Some((_, Some(_))) => {
                    return Err(format!("{name}: own replay: consent already on chain"))
                }
                Some(_) => {}
            }
            if r.dispute.is_some() {
                return Err(format!(
                    "{name}: own replay: the dispute is already open; consent comes before it"
                ));
            }
            let fee =
                c.st.arbs
                    .get(&me)
                    .and_then(|x| x.reg.as_ref())
                    .map(|x| x.1)
                    .ok_or_else(|| format!("{name}: not registered (arb-register first)"))?;
            let cap = r.terms.map_or(0, |t| t.1);
            if fee > cap {
                return Err(format!(
                    "{name}: my fee {fee} bp is above this deal's cap {cap} bp"
                ));
            }
            if !zbond_gov_core::escrow::can_take(g, &c.st, &me, &sh) {
                eprintln!("{name}: WARNING: my stake cannot back this deal now; at the dispute the lottery takes over unless that changes");
            }
            let body = EscBody::ArbAccept {
                setup_hash: sh,
                fee,
            };
            let (_, h) = submit_wait(
                api,
                &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
            )?;
            Ok(format!(
                "{name}: ArbAccept for {} at {fee} bp included at height {h}; the fee is fixed for this deal\nCONSENT=yes\n",
                &hex32(&sh)[..16]
            ))
        }
        ["seat-keys"] => {
            let c = replay(api, g)?;
            let l = cfg
                .epoch_len
                .ok_or("this chain has no seat-key epochs (EscrowCfg.6)")?;
            // the seal is included at a later height: name the epoch of the next block (the STF also takes the last)
            let e = (c.height() + 1) / l;
            let keys = zbond_gov_core::escrow::seat_keys_at(g, &c.st, e);
            let j = json!({"format": "zbond-seat-keys-v1", "chain_id": hex32(&cid), "epoch": e,
                           "height": c.height(),
                           "keys": keys.iter().map(|(ek, x)| json!({"ek": hex::encode(ek), "x_pk": hex32(x)})).collect::<Vec<_>>()});
            let out = a.req("out")?;
            std::fs::write(out, serde_json::to_string_pretty(&j).unwrap())
                .map_err(|e| format!("{out}: {e}"))?;
            let fresh = (0..g.n_validators())
                .filter(|v| {
                    c.st.seat_keys
                        .get(v)
                        .is_some_and(|m| m.range(..=e).next_back().is_some())
                })
                .count();
            Ok(format!(
                "seat keys of epoch {e} from own replay (height {}): {fresh} of {} seats on a rotated key, the rest on genesis keys → {out}\nEPOCH={e}\n",
                c.height(),
                g.n_validators()
            ))
        }
        ["seat-key"] => {
            let (s, kf) = validator(demo, api, a.req("validator")?)?;
            let l = cfg
                .epoch_len
                .ok_or("this chain has no seat-key epochs (EscrowCfg.6)")?;
            let e = (s.chain.height() + 1) / l + 1;
            let mut seed = [0u8; 32];
            rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut seed);
            let p = zbond_deal_chat::Party::from_seed(&seed);
            let path = epoch_dir(demo, &kf.name).join(format!("epoch-{e}.seed"));
            write_secret(&path, &seed)?;
            let body = EscBody::SeatKey {
                seat: s.seat,
                epoch: e,
                ek: p.public().ek.clone(),
                x_pk: p.public().x_pk,
            };
            match submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value())) {
                Ok((_, h)) => Ok(format!(
                    "{}: SeatKey of seat {} for epoch {e} included at height {h}; its decryption key stays in {} (0600)\nSEAT_KEY_EPOCH={e}\n",
                    s.name,
                    s.seat,
                    path.display()
                )),
                // А-39.7: drop the new key only if the chain refused the SeatKey; after a timeout it may still be
                // included, and its pieces would then be sealed to a key nobody holds.
                Err(err) if err.contains(" rejected: ") => {
                    let _ = wipe_file(&path);
                    Err(err)
                }
                Err(err) => Err(format!(
                    "{err}; the new key stays in {} in case the SeatKey is still included",
                    path.display()
                )),
            }
        }
        ["rotate"] => {
            let (s, kf) = validator(demo, api, a.req("validator")?)?;
            let l = cfg
                .epoch_len
                .ok_or("this chain has no seat-key epochs (EscrowCfg.6)")?;
            let e = (s.chain.height() + 1) / l;
            let (ek, x) =
                zbond_gov_core::escrow::seat_key(g, &s.chain.st, s.seat, e).ok_or("no seat key")?;
            let mine = epoch_keys(demo, &kf.name)
                .into_iter()
                .find(|(_, p)| p.public().ek == ek && p.public().x_pk == x)
                .ok_or(format!(
                    "{}: the key in effect for epoch {e} is not an own epoch key (zbond escrow seat-key first, then wait for epoch {e})",
                    s.name
                ))?;
            let mut o = String::new();
            let mut n = 0;
            let todo: Vec<[u8; 32]> = s
                .chain
                .st
                .escrows
                .iter()
                .filter(|(_, r)| {
                    r.done.is_none() && r.acks.contains(&s.seat) && r.piece_epoch(s.seat) < e
                })
                .map(|(k, _)| *k)
                .collect();
            let mut failed = vec![];
            for sh in todo {
                // А-39.8: one escrow that fails does not stop the others; all failures are reported, exit non-zero
                match rotate_one(demo, api, &kf, &s, &cid, &sh, e, &ek, &x, &mine) {
                    Ok(line) => {
                        o += &line;
                        n += 1;
                    }
                    Err(err) => {
                        o += &format!("{}: {}…: FAILED: {err}\n", s.name, &hex32(&sh)[..16]);
                        failed.push(hex32(&sh)[..16].to_string());
                    }
                }
            }
            o += &format!("ROTATED={n}\nEPOCH={e}\n");
            if !failed.is_empty() {
                return Err(format!("{o}ROTATE_FAILED={}\n", failed.join(",")));
            }
            Ok(o)
        }
        ["forget"] => {
            let (s, kf) = validator(demo, api, a.req("validator")?)?;
            let before: u64 = a
                .req("before")?
                .parse()
                .map_err(|_| "--before: an epoch number")?;
            let l = cfg
                .epoch_len
                .ok_or("this chain has no seat-key epochs (EscrowCfg.6)")?;
            // А-39.9: never the keys in effect for the last, current or next epoch: seals in flight and waiting
            // seals (§15.13, kept for cur and cur − 1) are sealed to them, and the STF still accepts seals to cur − 1.
            let cur = (s.chain.height() + 1) / l;
            if before > cur && !a.flag("force") {
                return Err(format!(
                    "{}: --before {before} is past the current epoch {cur}",
                    s.name
                ));
            }
            let live: Vec<u64> = (cur.saturating_sub(1)..=cur + 1)
                .filter_map(|e| {
                    s.chain
                        .st
                        .seat_keys
                        .get(&s.seat)
                        .and_then(|m| m.range(..=e).next_back().map(|(k, _)| *k))
                })
                .collect();
            if let Some(k) = live.iter().find(|k| **k < before) {
                return Err(format!(
                    "{}: the epoch-{k} key is in effect for epoch {} … {}: it cannot be destroyed yet",
                    s.name,
                    cur.saturating_sub(1),
                    cur + 1
                ));
            }
            // refuse while an escrow this seat may still have to open sits under an older key: every escrow not done
            // that the seat did not refuse (acked, or not answered yet)
            let mine_open = |r: &EscrowRec| r.done.is_none() && !r.naks.contains(&s.seat);
            let need: Vec<String> = s
                .chain
                .st
                .escrows
                .iter()
                .filter(|(_, r)| mine_open(r) && r.piece_epoch(s.seat) < before)
                .map(|(k, _)| hex32(k)[..16].to_string())
                .collect();
            if !need.is_empty() && !a.flag("force") {
                return Err(format!(
                    "{}: open escrow(s) {} still under keys older than epoch {before}: zbond escrow rotate first",
                    s.name,
                    need.join(", ")
                ));
            }
            // and every such escrow must still open with the keys that remain
            if !a.flag("force") {
                for (sh, r) in &s.chain.st.escrows {
                    if mine_open(r) {
                        let from_seals = !r.acks.contains(&s.seat);
                        open_own_with(demo, &kf, &s.chain, r, sh, s.seat, from_seals, before)
                            .map_err(|e| {
                                format!(
                                    "{}: {}… would not open without the old keys: {e}",
                                    s.name,
                                    &hex32(sh)[..16]
                                )
                            })?;
                    }
                }
            }
            let mut gone = vec![];
            for (e, _) in epoch_keys(demo, &kf.name) {
                if e < before {
                    let p = epoch_dir(demo, &kf.name).join(format!("epoch-{e}.seed"));
                    wipe_file(&p)?;
                    gone.push(e.to_string());
                }
            }
            Ok(format!(
                "{}: destroyed own epoch key(s) [{}] (< epoch {before}); pieces sealed to them cannot be opened any more\nFORGOTTEN={}\n",
                s.name,
                gone.join(", "),
                gone.len()
            ))
        }
        ["open-check"] => {
            let sh = setup_arg(a)?;
            let (s, kf) = validator(demo, api, a.req("validator")?)?;
            let r = rec(&s.chain, &sh)?;
            match open_own(demo, &kf, &s.chain, r, &sh, s.seat, a.flag("from-seals")) {
                Ok((_, from)) => Ok(format!(
                    "{}: own pieces of seat {} open ({from})\nOPENS=yes\n",
                    s.name, s.seat
                )),
                Err(e) => Err(format!("{}: {e}", s.name)),
            }
        }
        ["stake-status"] => {
            let c = replay(api, g)?;
            let mut o = format!(
                "arbiters (own replay, height {}):\n{}",
                c.height(),
                stake_lines(&c)
            );
            if let Some(n) = a.opt("arbiter") {
                let id = arbiter_id(g, n)?;
                let s = c.st.arbs.get(&id).and_then(|r| r.stake.as_ref());
                let state = match s {
                    None => "none",
                    Some(s) if s.slashed.is_some() => "slashed",
                    Some(s) if s.active.is_some() => "active",
                    Some(_) => "pending",
                };
                o += &format!("STAKE={state}\n");
                if let Some(s) = s {
                    o += &format!("SLASH_SIGS={}\n", s.sigs.len());
                }
            }
            Ok(o)
        }
        #[cfg(feature = "testnet")]
        ["check-opened"]
        | ["beacon"]
        | ["collect"]
        | ["rule"]
        | ["stake-addr"]
        | ["stake-lock"]
        | ["stake-ack"]
        | ["slash"]
        | ["slash-sign"]
        | ["slash-broadcast"]
        | ["court-sign"]
        | ["court-broadcast"]
        | ["stake-refund"] => real::run(api, demo, g, a, cmd[0]),
        #[cfg(not(feature = "testnet"))]
        ["check-opened"]
        | ["beacon"]
        | ["collect"]
        | ["rule"]
        | ["stake-addr"]
        | ["stake-lock"]
        | ["stake-ack"]
        | ["slash"]
        | ["slash-sign"]
        | ["slash-broadcast"]
        | ["court-sign"]
        | ["court-broadcast"]
        | ["stake-refund"] => Err("build zbond with --features testnet".into()),
        _ => Ok(USAGE.to_string()),
    }
}

#[cfg(feature = "testnet")]
fn done_tx_check(a: &Args, txid: &[u8; 32], conf: u64) -> Result<String, String> {
    real::tx_mined(a, txid, conf)
}

#[cfg(not(feature = "testnet"))]
fn done_tx_check(_: &Args, _: &[u8; 32], _: u64) -> Result<String, String> {
    Err("--lightwalletd: build zbond with --features testnet".into())
}

#[cfg(feature = "testnet")]
mod real {
    use super::*;
    use zbond_testnet::escrow::{load_setup, EscrowSetup, Outcome, Role};
    use zbond_testnet::sealed::{self, AssignedArbiter, SealedRuling};

    fn setup(a: &Args) -> Result<(std::path::PathBuf, EscrowSetup, [u8; 32]), String> {
        let d = std::path::PathBuf::from(a.req("setup-dir")?);
        let s = load_setup(&d).map_err(|e| e.to_string())?;
        if s.sealed.is_none() {
            return Err("not a sealed (v2) escrow setup".into());
        }
        let sh = s.setup_hash().map_err(|e| e.to_string())?;
        Ok((d, s, sh))
    }

    pub fn run(
        api: &dyn Api,
        demo: &Path,
        g: &Genesis,
        a: &Args,
        cmd: &str,
    ) -> Result<String, String> {
        let cid = g.chain_id();
        let cfg = g.escrow.as_ref().expect("checked");
        match cmd {
            "beacon" => {
                // §15.14 (D-94): the seat votes the hash of Zcash block z as its OWN lightwalletd sees it, only once its
                // own tip is zc_conf blocks past z (a reorg of z after the vote would split the votes).
                let sh = setup_arg(a)?;
                let (s, _) = validator(demo, api, a.req("validator")?)?;
                let r = rec(&s.chain, &sh)?;
                if r.done.is_some() || r.arbiter.is_some() {
                    return Err(format!(
                        "{}: own replay: the arbiter is already assigned or the escrow is done",
                        s.name
                    ));
                }
                let bc = r.beacon.as_ref().ok_or(format!(
                    "{}: own replay: no open dispute with a beacon",
                    s.name
                ))?;
                if bc.votes.contains_key(&s.seat) {
                    return Err(format!("{}: own replay: already voted", s.name));
                }
                let (src, _) = lwd(a)?;
                let (tip, _) = src.latest().map_err(|e| format!("lightwalletd: {e}"))?;
                // А-38.1 journal: the seat's own Zcash tip when it FIRST saw this dispute, written once. If block z
                // already existed then, its hash could be known before the dispute (a leader keeping zc_tip stale), so
                // the seat abstains for good. A node daemon records this at the dispute's block; the CLI records it at
                // the seat's first `beacon` call, which therefore has to come early (it answers NOT_YET).
                // А-39.6: a node behind the chain's own Zcash view at the dispute is lagging: do not journal its tip
                // (a later, synced call would otherwise read as STALE or, worse, a low tip be recorded as "first sight")
                let at_dispute = bc.z.saturating_sub(cfg.beacon_k.unwrap_or(0));
                if tip < at_dispute {
                    return Err(format!(
                        "{}: own Zcash tip {tip} is behind the chain's Zcash tip {at_dispute} at the dispute: own node lags, sync it first (nothing recorded)",
                        s.name
                    ));
                }
                let (seen, first) = beacon_journal(demo, &s.name, &sh, tip)?;
                if seen >= bc.z {
                    return Err(format!(
                        "{}: STALE: own Zcash tip was {seen} ≥ z {} when this seat first saw the dispute{}; block z may \
                         have been known before it: the seat does not vote (А-38.1)",
                        s.name,
                        bc.z,
                        if first { " (now)" } else { "" }
                    ));
                }
                let conf = g.params.zc_conf;
                if tip < bc.z.saturating_add(conf) {
                    return Err(format!(
                        "{}: own Zcash tip {tip} < z {} + zc_conf {conf}: wait (NOT_YET)",
                        s.name, bc.z
                    ));
                }
                let blk = src
                    .blocks(bc.z, bc.z)
                    .map_err(|e| format!("lightwalletd: {e}"))?;
                let hz = blk.first().ok_or("lightwalletd: no block z")?.hash;
                let body = EscBody::BeaconVote {
                    setup_hash: sh,
                    seat: s.seat,
                    z: bc.z,
                    hash: hz,
                };
                let (_, h) =
                    submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
                let mut disp = hz;
                disp.reverse();
                Ok(format!(
                    "{}: BeaconVote z={} hash {} (own Zcash tip {tip}) included at height {h}\nBEACON_HASH={}\n",
                    s.name,
                    bc.z,
                    hex32(&disp),
                    hex32(&disp)
                ))
            }
            "check-opened" => {
                let kf = KeyFile::load(demo, a.req("user")?)?;
                let (_, s, sh) = setup(a)?;
                let b = s.sealed.as_ref().unwrap();
                if b.chain_id != cid {
                    return Err("setup is bound to another forum chain".into());
                }
                let c = replay(api, g)?;
                let r = rec(&c, &sh)?;
                if r.buyer != b.buyer_id || r.seller != b.seller_id {
                    return Err("on-chain parties differ from the setup".into());
                }
                let (pubs, _) = seal_parts(&c, r)?;
                let gr = b.group().map_err(|e| e.to_string())?;
                for (i, p) in pubs.iter().enumerate() {
                    let want = gr.to_bytes()[i];
                    if [es::enc_p(&p.c[0]), es::enc_p(&p.c[1])] != want {
                        return Err(format!(
                            "seal of dealer {} commits to other coefficients than setup v2",
                            i + 1
                        ));
                    }
                }
                // D-86/D-87: the lottery runs on the seals' terms; they must be this setup's price and arbiter fee cap.
                let want_terms = cfg.stake.as_ref().map(|_| (s.amount, s.arb_fee_cap));
                if r.terms != want_terms {
                    return Err(format!(
                        "seal terms {:?} differ from the setup's (amount, arb_fee_cap) {:?}",
                        r.terms, want_terms
                    ));
                }
                if r.opened.is_none() {
                    return Err(format!("{}: own replay: not EscrowOpened yet (acks {:?}, t_seal {}); do not deposit", kf.name, r.acks, cfg.t_seal));
                }
                // А-31.2: the chain opens at t_seal ok-acks, but one lying `ok` plus one silent seat would leave the arbiter
                // below t_seal. The party's own client waits for a margin: t_seal + 1 ok-acks (all seats when n = t_seal + 1).
                let need = (cfg.t_seal + 1).min(cfg.kem.len() as u64);
                if (r.acks.len() as u64) < need {
                    return Err(format!(
                        "{}: own replay: EscrowOpened, but only {} of {} validator seats acked ok (acks {:?}); the client waits for t_seal + 1 = {need} (А-31.2 margin); do not deposit yet",
                        kf.name,
                        r.acks.len(),
                        cfg.kem.len(),
                        r.acks
                    ));
                }
                // §15.12, А-35.7: a deal with a named arbiter waits for its consent, or the party agrees to the lottery.
                if let Some((n, None)) = &r.named {
                    if !a.flag("lottery-ok") {
                        return Err(format!(
                            "{}: own replay: the named arbiter {} has not consented yet; without consent the chain's lottery picks the arbiter. Wait for ArbAccept, or pass --lottery-ok; do not deposit",
                            kf.name,
                            seat_name(&c, n)
                        ));
                    }
                }
                Ok(format!(
                    "{}: own replay: EscrowOpened at height {}; both seals commit to setup v2 coefficients; acks {:?}\nOPENED=yes\n",
                    kf.name,
                    r.opened.unwrap(),
                    r.acks
                ))
            }
            "collect" => {
                let kf = KeyFile::load(demo, a.req("arbiter")?)?;
                let me = kf.key().id();
                let (dir, s, sh) = setup(a)?;
                let c = replay(api, g)?;
                let r = rec(&c, &sh)?;
                let (aid, ah) = r
                    .arbiter
                    .ok_or("own replay: no ArbiterAssigned for this escrow")?;
                if aid != me {
                    return Err(format!(
                        "own replay: the assigned arbiter is {}, not {}",
                        seat_name(&c, &aid),
                        kf.name
                    ));
                }
                let (pubs, _) = seal_parts(&c, r)?;
                let mut rel = vec![];
                for id in r.releases.values() {
                    if let Some((_, EscBody::Release { seat, enc, .. }, _)) = find_body(&c, id) {
                        rel.push((seat, enc));
                    }
                }
                let gr = s
                    .sealed
                    .as_ref()
                    .unwrap()
                    .group()
                    .map_err(|e| e.to_string())?;
                let (s3, rejected) = es::arbiter_reconstruct(
                    &keys::kem_party(&kf),
                    &me,
                    &cid,
                    &sh,
                    &gr,
                    &pubs,
                    cfg.t_seal,
                    &rel,
                )
                .map_err(|e| {
                    format!(
                        "cannot reconstruct seat 3 ({} release(s) on chain): {e:?}",
                        rel.len()
                    )
                })?;
                let kp = sealed::key_package(&s, Role::Arbiter, &s3).map_err(|e| e.to_string())?;
                let sp = dir.join(Role::Arbiter.share_file());
                zbond_testnet::escrow_net::write_share(&sp, &s, Role::Arbiter, &kp)
                    .map_err(|e| e.to_string())?;
                let (ed, ml) =
                    c.st.ids
                        .get(&me)
                        .cloned()
                        .ok_or("arbiter id not registered")?;
                let (fee, payout) = r.arb_terms.clone().unwrap_or((0, String::new()));
                let slashed =
                    c.st.arbs
                        .get(&me)
                        .and_then(|x| x.stake.as_ref())
                        .is_some_and(|st| st.slashed.is_some());
                let asg = AssignedArbiter {
                    id: me,
                    ed_pk: ed,
                    mldsa_pk: ml,
                    fee,
                    payout,
                    slashed,
                };
                let ap = dir.join("arbiter.assigned.json");
                std::fs::write(
                    &ap,
                    serde_json::to_string_pretty(&asg.to_json(&sh, ah)).unwrap(),
                )
                .map_err(|e| e.to_string())?;
                Ok(format!(
                    "{}: assigned at height {ah} (own replay); {} release(s), rejected pieces {:?}; s_3 reconstructed, [s_3]G = Y_3\n  seat-3 share {} (0600), assignment {}\n",
                    kf.name,
                    rel.len(),
                    rejected,
                    sp.display(),
                    ap.display()
                ))
            }
            "rule" => {
                let kf = KeyFile::load(demo, a.req("arbiter")?)?;
                let (_, s, _) = setup(a)?;
                let o = Outcome::parse(a.req("outcome")?).map_err(|e| e.to_string())?;
                let r = SealedRuling::sign(&kf.key(), &s, o).map_err(|e| e.to_string())?;
                let out = a.req("out")?;
                std::fs::write(out, serde_json::to_string_pretty(&r.to_json()).unwrap())
                    .map_err(|e| e.to_string())?;
                Ok(format!(
                    "{}: ruling v2 {} → {out} (Ed25519 + ML-DSA-87)\n",
                    kf.name,
                    o.name()
                ))
            }
            "stake-addr" | "stake-lock" | "stake-ack" | "slash" | "slash-sign"
            | "slash-broadcast" | "stake-refund" => stake_cmd(api, demo, g, a, cmd),
            _ => unreachable!(),
        }
    }

    use zbond_gov_core::escrow::{RulingEv, StakeCfg, StakeRec};
    use zbond_testnet::lwd::{parse_tx, LightwalletdSource, LwdConfig};
    use zbond_testnet::network::ZNet;
    use zbond_testnet::stake::{self, Stake};

    /// А-31.9: `txid` (internal order) is mined on the own Zcash node at least `conf` deep.
    pub fn tx_mined(a: &Args, txid: &[u8; 32], conf: u64) -> Result<String, String> {
        let (src, _) = lwd(a)?;
        let (_, h) = src
            .transaction_with_height(txid)
            .map_err(|e| format!("own Zcash node does not know this txid: {e}"))?;
        let (tip, _) = src.latest().map_err(|e| format!("lightwalletd: {e}"))?;
        if h == 0 || tip + 1 < h + conf.max(1) {
            return Err(format!(
                "the outcome tx is not {conf} deep on the own Zcash node yet (mined at {h}, tip {tip}): no vote"
            ));
        }
        Ok(format!(" (own Zcash node: tx mined at {h}, tip {tip})"))
    }

    fn lwd(a: &Args) -> Result<(LightwalletdSource, ZNet), String> {
        let net = ZNet::from_args(
            a.opt("network").unwrap_or("regtest"),
            a.opt("regtest-activations"),
        )
        .map_err(|e| e.to_string())?;
        let src = LightwalletdSource::connect(&LwdConfig::new(a.req("lightwalletd")?, net))
            .map_err(|e| format!("lightwalletd: {e}"))?;
        Ok((src, net))
    }

    fn stake_cfg(g: &Genesis) -> Result<(&StakeCfg, usize), String> {
        let e = g.escrow.as_ref().ok_or("no escrow config")?;
        let sc = e
            .stake
            .as_ref()
            .ok_or("this genesis has no stake config (zbond genesis --escrow-stake)")?;
        Ok((sc, e.t_seal as usize))
    }

    fn stake_from(
        g: &Genesis,
        txid: [u8; 32],
        vout: u64,
        value: u64,
        refund_after: u64,
        arb_pk: &[u8],
    ) -> Result<Stake, String> {
        let (sc, t) = stake_cfg(g)?;
        Ok(Stake {
            txid,
            vout: u32::try_from(vout).map_err(|_| "vout")?,
            value,
            refund_after: u32::try_from(refund_after).map_err(|_| "refund_after")?,
            arb_pk: arb_pk.try_into().map_err(|_| "arb_pk is not 33 bytes")?,
            t,
            committee: sc.committee.clone(),
        })
    }

    fn stake_rec<'a>(c: &'a Chain, id: &Id) -> Result<&'a StakeRec, String> {
        c.st.arbs
            .get(id)
            .and_then(|r| r.stake.as_ref())
            .ok_or_else(|| "own replay: this arbiter has no StakeLock".into())
    }

    /// `(Stake, penalty templates)` of an arbiter, from own replay.
    fn stake_on_chain(c: &Chain, id: &Id) -> Result<(Stake, [Vec<u8>; 3]), String> {
        let r = stake_rec(c, id)?;
        let Some((_, EscBody::StakeLock { penalties, .. }, _)) = find_body(c, &r.msg) else {
            return Err("StakeLock message not found in own replay".into());
        };
        Ok((
            stake_from(&c.g, r.txid, r.vout, r.value, r.refund_after, &r.arb_pk)?,
            penalties,
        ))
    }

    /// `SendTransaction`, idempotent: stake spends are deterministic (RFC 6979 ECDSA), so a copy sent earlier — e.g.
    /// a refund sent before `refund_after`, which zebrad refuses with "locked" yet keeps in its mempool — comes back
    /// as "already exists in mempool". That is the same txid, already broadcast: success.
    fn broadcast(src: &LightwalletdSource, raw: &[u8]) -> Result<[u8; 32], String> {
        match src.send_transaction(raw) {
            Ok(t) => Ok(t),
            Err(e) if e.to_string().contains("already exists in mempool") => {
                let tx = parse_tx(raw).map_err(|e| e.to_string())?;
                Ok(*tx.txid().as_ref())
            }
            Err(e) => Err(e.to_string()),
        }
    }

    fn display(txid: &[u8; 32]) -> String {
        let mut t = *txid;
        t.reverse();
        hex::encode(t)
    }

    fn stake_cmd(
        api: &dyn Api,
        demo: &Path,
        g: &Genesis,
        a: &Args,
        cmd: &str,
    ) -> Result<String, String> {
        let cid = g.chain_id();
        let (sc, t) = stake_cfg(g)?;
        match cmd {
            "stake-addr" => {
                let kf = KeyFile::load(demo, a.req("arbiter")?)?;
                let ra: u64 = a
                    .req("refund-after")?
                    .parse()
                    .map_err(|_| "--refund-after: Zcash height")?;
                let st = stake_from(g, [0; 32], 0, 0, ra, &keys::stake_public(&kf))?;
                let r = st.redeem().map_err(|e| e.to_string())?;
                Ok(format!(
                    "{}: redeem_stake {} bytes (arbiter ∧ {t}-of-{} committee, CLTV refund at {ra})\nSTAKE_ADDR={}\nREDEEM={}\n",
                    kf.name,
                    r.len(),
                    sc.committee.len(),
                    stake::p2sh_address(&r, stake::P2SH_TESTNET),
                    hex::encode(&r)
                ))
            }
            "stake-lock" => {
                let kf = KeyFile::load(demo, a.req("arbiter")?)?;
                let ra: u64 = a
                    .req("refund-after")?
                    .parse()
                    .map_err(|_| "--refund-after: Zcash height")?;
                let mut txid = parse_hex32(a.req("txid")?)?;
                txid.reverse(); // display → internal order
                let (src, net) = lwd(a)?;
                let me = kf.key().id();
                if replay(api, g)?
                    .st
                    .arbs
                    .get(&me)
                    .is_some_and(|r| r.stake.is_some())
                {
                    return Err(format!(
                        "{}: own replay: a StakeLock is already on chain (one stake per arbiter)",
                        kf.name
                    ));
                }
                // refund_after first: it is part of the redeem script, so another value is another address.
                let (tip, branch) = stake::next_branch(&src, &net).map_err(|e| e.to_string())?;
                if ra < tip + sc.min_lock {
                    return Err(format!(
                        "refund_after {ra} < tip {tip} + min_lock {}: the seats would nak",
                        sc.min_lock
                    ));
                }
                stake::branch_holds_until(
                    &net,
                    branch,
                    u32::try_from(ra).map_err(|_| "refund_after")?,
                )
                .map_err(|e| format!("{e}; the seats would nak"))?;
                let sk = keys::stake_secret(&kf);
                let probe = stake_from(g, txid, 0, 0, ra, &keys::stake_public(&kf))?;
                let raw = src.raw_transaction(&txid).map_err(|e| e.to_string())?;
                let tx = parse_tx(&raw).map_err(|e| e.to_string())?;
                let outs =
                    stake::outputs_to(&tx, &probe.script_pubkey().map_err(|e| e.to_string())?);
                let [(vout, value)] = outs.as_slice() else {
                    return Err(format!(
                        "{} outputs of this transaction pay to the stake address; need exactly one",
                        outs.len()
                    ));
                };
                let st = Stake {
                    vout: *vout,
                    value: *value,
                    ..probe
                };
                let mut pens = vec![];
                for k in stake::PENALTY_PCTS {
                    pens.push(
                        st.penalty_template(k, branch, &sk)
                            .map_err(|e| e.to_string())?,
                    );
                }
                let body = EscBody::StakeLock {
                    txid,
                    vout: *vout as u64,
                    value: *value,
                    refund_after: ra,
                    arb_pk: st.arb_pk,
                    penalties: pens.try_into().expect("three"),
                };
                let (_, h) = submit_wait(
                    api,
                    &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
                )?;
                Ok(format!(
                    "{}: StakeLock {} zat at {}:{vout} (refund_after {ra}, penalties 10/50/100 % pre-signed under branch {:?}) included at height {h}\n",
                    kf.name,
                    value,
                    &display(&txid)[..16],
                    branch
                ))
            }
            "stake-ack" => {
                let (s, _) = validator(demo, api, a.req("validator")?)?;
                let an = a.req("arbiter")?;
                let id = arbiter_id(g, an)?;
                let r = stake_rec(&s.chain, &id)?;
                if r.acks.contains(&s.seat) || r.naks.contains(&s.seat) {
                    return Err(format!(
                        "{}: own replay: seat {} already answered this stake",
                        s.name, s.seat
                    ));
                }
                let (st, pens) = stake_on_chain(&s.chain, &id)?;
                let (src, net) = lwd(a)?;
                let check = || -> Result<String, String> {
                    let (raw, mined) = src
                        .transaction_with_height(&st.txid)
                        .map_err(|e| format!("funding tx: {e}"))?;
                    if mined == 0 {
                        return Err("funding transaction is not mined yet".into());
                    }
                    let tx = parse_tx(&raw).map_err(|e| e.to_string())?;
                    stake::check_funding_tx(&st, &tx).map_err(|e| e.to_string())?;
                    let (tip, branch) =
                        stake::next_branch(&src, &net).map_err(|e| e.to_string())?;
                    if (st.refund_after as u64) < tip + sc.min_lock {
                        return Err(format!(
                            "refund_after {} < own tip {tip} + min_lock {}",
                            st.refund_after, sc.min_lock
                        ));
                    }
                    stake::branch_holds_until(&net, branch, st.refund_after)
                        .map_err(|e| e.to_string())?;
                    for (k, p) in stake::PENALTY_PCTS.iter().zip(&pens) {
                        st.check_penalty_template(*k, branch, p)
                            .map_err(|e| format!("pen_{k}: {e}"))?;
                    }
                    Ok(format!("funding output mined at {mined}, P2SH rebuilt from own genesis, refund_after ≥ tip {tip} + {}, no known network upgrade by refund_after, pen_10/50/100 = templates with a valid arbiter signature", sc.min_lock))
                };
                let res = check();
                // А-93: not mined yet or lightwalletd unreachable is no verdict: answer later, never nak for it
                if let Err(e) = &res {
                    if e.starts_with("funding tx:")
                        || e.starts_with("funding transaction is not mined yet")
                    {
                        return Err(format!("{}: stake of {an}: {e}; no StakeAck yet", s.name));
                    }
                }
                let ok = res.is_ok();
                let body = EscBody::StakeAck {
                    arbiter: id,
                    seat: s.seat,
                    ok,
                };
                let (_, h) =
                    submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
                Ok(format!(
                    "{}: stake of {an}: {}; StakeAck({}) included at height {h}\n",
                    s.name,
                    match &res {
                        Ok(m) => m.clone(),
                        Err(e) => format!("REFUSED: {e}"),
                    },
                    if ok { "ok" } else { "nak" }
                ))
            }
            "slash" => {
                let kf = KeyFile::load(demo, a.req("user")?)?;
                let files: Vec<&str> = a
                    .opts
                    .iter()
                    .filter(|(k, _)| k == "ruling")
                    .map(|(_, v)| v.as_str())
                    .collect();
                let [f1, f2] = files.as_slice() else {
                    return Err("give exactly two --ruling FILE".into());
                };
                let read = |f: &str| -> Result<SealedRuling, String> {
                    let j: J = serde_json::from_str(
                        &std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?,
                    )
                    .map_err(|e| format!("{f}: {e}"))?;
                    SealedRuling::from_json(&j).map_err(|e| format!("{f}: {e}"))
                };
                let (r1, r2) = (read(f1)?, read(f2)?);
                if r1.setup_hash != r2.setup_hash {
                    return Err("the two rulings are about different deals".into());
                }
                let ev = |r: &SealedRuling| RulingEv {
                    outcome: r.outcome.encode(),
                    ed_sig: r.ed_sig,
                    mldsa_sig: r.mldsa_sig.clone(),
                };
                let body = EscBody::StakeSlash {
                    setup_hash: r1.setup_hash,
                    ev: [ev(&r1), ev(&r2)],
                };
                let (_, h) = submit_wait(
                    api,
                    &signed_env(&kf.key(), &cid, body.typ(), body.to_value()),
                )?;
                Ok(format!(
                    "{}: StakeSlash ({} vs {} on {}…) included at height {h}\n",
                    kf.name,
                    r1.outcome.name(),
                    r2.outcome.name(),
                    &hex32(&r1.setup_hash)[..16]
                ))
            }
            "slash-sign" => {
                let (s, kf) = validator(demo, api, a.req("validator")?)?;
                let an = a.req("arbiter")?;
                let id = arbiter_id(g, an)?;
                let r = stake_rec(&s.chain, &id)?;
                if r.slashed.is_none() {
                    return Err(format!(
                        "{}: own replay: {an} is not slashed; refusing to sign a penalty",
                        s.name
                    ));
                }
                if r.sigs.contains_key(&s.seat) {
                    return Err(format!(
                        "{}: own replay: seat {} already signed",
                        s.name, s.seat
                    ));
                }
                let (st, pens) = stake_on_chain(&s.chain, &id)?;
                let branch = stake::branch_of(&pens[2]).map_err(|e| e.to_string())?;
                st.check_penalty_template(100, branch, &pens[2])
                    .map_err(|e| format!("pen_100: {e}"))?;
                let h = st.penalty_sighash(100, branch).map_err(|e| e.to_string())?;
                let sig = stake::sign(&keys::stake_secret(&kf), &h);
                let body = EscBody::StakeSlashSig {
                    arbiter: id,
                    seat: s.seat,
                    sig,
                };
                let (_, hh) =
                    submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
                Ok(format!(
                    "{}: seat {} signed pen_100 of {an} (sighash {}…); StakeSlashSig included at height {hh}\n",
                    s.name,
                    s.seat,
                    &hex::encode(h)[..16]
                ))
            }
            "slash-broadcast" => {
                let c = replay(api, g)?;
                let an = a.req("arbiter")?;
                let id = arbiter_id(g, an)?;
                let r = stake_rec(&c, &id)?;
                if r.slashed.is_none() {
                    return Err(format!("own replay: {an} is not slashed"));
                }
                let (st, pens) = stake_on_chain(&c, &id)?;
                let branch = stake::branch_of(&pens[2]).map_err(|e| e.to_string())?;
                let sigs: Vec<(usize, Vec<u8>)> = r
                    .sigs
                    .iter()
                    .map(|(v, s)| (*v as usize, s.clone()))
                    .collect();
                let raw = st
                    .assemble_penalty(100, branch, &pens[2], &sigs)
                    .map_err(|e| e.to_string())?;
                st.eval_input(&raw, branch)
                    .map_err(|e| format!("own script check: {e}"))?;
                let (src, _) = lwd(a)?;
                let txid = broadcast(&src, &raw)?;
                let court = stake::redeem_court(st.t, &st.committee).map_err(|e| e.to_string())?;
                let (x, _) = stake::penalty_amounts(st.value, 100).map_err(|e| e.to_string())?;
                Ok(format!(
                    "pen_100 of {an}: {} seat signatures in seat order + the arbiter's pre-signature; script accepted by own interpreter; broadcast\nPENALTY_TXID={}\nCOURT_ADDR={}\nCOURT_ZAT={x}\n",
                    st.t,
                    display(&txid),
                    stake::p2sh_address(&court, stake::P2SH_TESTNET)
                ))
            }
            // А-110 (§15.20): the court pool's payout to an upheld appellant, from the court output of pen_100
            "court-sign" | "court-broadcast" => {
                let sh = setup_arg(a)?;
                let signer = if cmd == "court-sign" {
                    Some(validator(demo, api, a.req("validator")?)?)
                } else {
                    None
                };
                let own;
                let c = match &signer {
                    Some((s, _)) => &s.chain,
                    None => {
                        own = replay(api, g)?;
                        &own
                    }
                };
                let r = rec(c, &sh)?;
                let ap = r
                    .appeal
                    .as_ref()
                    .filter(|ap| ap.upheld() && ap.owed > 0)
                    .ok_or("own replay: no upheld appeal owes anything in this case")?;
                let (aid, _) = r.arbiter.ok_or("own replay: no arbiter in this case")?;
                let (st, pens) = stake_on_chain(c, &aid)?;
                let branch = stake::branch_of(&pens[2]).map_err(|e| e.to_string())?;
                let cs = st
                    .court_spend(branch, ap.payout_pk, ap.owed)
                    .map_err(|e| e.to_string())?;
                if let Some((s, kf)) = &signer {
                    if ap.sigs.contains_key(&s.seat) {
                        return Err(format!(
                            "{}: own replay: seat {} already signed",
                            s.name, s.seat
                        ));
                    }
                    let h = cs.sighash(branch).map_err(|e| e.to_string())?;
                    let sig = stake::sign(&keys::stake_secret(kf), &h);
                    let body = EscBody::CourtPaySig {
                        setup_hash: sh,
                        seat: s.seat,
                        sig,
                    };
                    let (_, hh) =
                        submit_wait(api, &signed_env(s.key(), &cid, body.typ(), body.to_value()))?;
                    return Ok(format!(
                        "{}: seat {} signed the court payout of {} zat (sighash {}…); CourtPaySig included at height {hh}\n",
                        s.name,
                        s.seat,
                        cs.amount,
                        &hex::encode(h)[..16]
                    ));
                }
                let sigs: Vec<(usize, Vec<u8>)> = ap
                    .sigs
                    .iter()
                    .map(|(v, s)| (*v as usize, s.clone()))
                    .collect();
                let raw = cs.assemble(branch, &sigs).map_err(|e| e.to_string())?;
                cs.eval_input(&raw, branch)
                    .map_err(|e| format!("own script check: {e}"))?;
                let (src, _) = lwd(a)?;
                let txid = broadcast(&src, &raw)?;
                Ok(format!(
                    "court payout: {} zat to {} (pen_100 {}); broadcast\nCOURT_PAY_TXID={}\n",
                    cs.amount,
                    stake::p2pkh_address(&ap.payout_pk, stake::P2PKH_TESTNET),
                    display(&cs.pen_txid),
                    display(&txid)
                ))
            }
            "stake-refund" => {
                let kf = KeyFile::load(demo, a.req("arbiter")?)?;
                let c = replay(api, g)?;
                let id = kf.key().id();
                if stake_rec(&c, &id)?.slashed.is_some() {
                    return Err(format!("{}: own replay: this stake is slashed; pen_100 spends its output, nothing to refund", kf.name));
                }
                let (st, _) = stake_on_chain(&c, &id)?;
                let (src, net) = lwd(a)?;
                let (tip, branch) = stake::next_branch(&src, &net).map_err(|e| e.to_string())?;
                // A height lock time is final in a block above it: the refund can enter block refund_after + 1.
                if tip < st.refund_after as u64 && !a.flag("force") {
                    return Err(format!(
                        "next block {} ≤ refund_after {}: the network refuses the refund (CLTV)",
                        tip + 1,
                        st.refund_after
                    ));
                }
                let sk = keys::stake_secret(&kf);
                let to = stake::p2pkh_script(&keys::stake_public(&kf));
                let raw = st.refund(&to, branch, &sk).map_err(|e| e.to_string())?;
                st.eval_input(&raw, branch)
                    .map_err(|e| format!("own script check: {e}"))?;
                let txid = broadcast(&src, &raw)?;
                Ok(format!(
                    "{}: refund {} zat (stake − fee) to own P2PKH, lock_time {}; broadcast\nREFUND_TXID={}\n",
                    kf.name,
                    st.value - stake::FEE_T,
                    st.refund_after,
                    display(&txid)
                ))
            }
            _ => unreachable!(),
        }
    }
}
