//! `zbond-verify` (spec §10): recompute the devnet from genesis and the block log, compare roots and
//! hashes, check the treasury fields against an independent scan, check payouts and anchors.
//! Produces a text report and a static HTML page (no JS, no external assets).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use zbond_gov_core::memo;
use zbond_gov_core::stf::{zk, ZcIn};
use zbond_gov_core::Genesis;
use zbond_gov_zcash::TreasuryView;

use crate::block::split_log;
use crate::chain::{Chain, ZC_SCAN_START};
use crate::mockzc::MockZcash;
use crate::util::hex32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub level: Level,
    pub name: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct PropLine {
    pub id: String,
    pub title: String,
    pub method: u64,
    pub amount: u64,
    pub to: String,
    pub result: String,
    pub yes: u64,
    pub no: u64,
    pub abstain: u64,
    pub commits: u64,
    pub payout: String,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub network: String,
    pub chain_id: String,
    pub height: u64,
    pub block_hash: String,
    pub state_root: String,
    pub messages: usize,
    pub checks: Vec<Check>,
    pub proposals: Vec<PropLine>,
}

impl Report {
    pub fn ok(&self) -> bool {
        !self.checks.iter().any(|c| c.level == Level::Fail)
    }
    pub(crate) fn push(&mut self, level: Level, name: &str, detail: impl Into<String>) {
        self.checks.push(Check {
            level,
            name: name.into(),
            detail: detail.into(),
        });
    }
}

pub struct Inputs {
    pub genesis: Vec<u8>,
    pub log: Vec<u8>,
    pub zc: MockZcash,
    pub anchor_every: u64,
    /// Own real Zcash view (testnet/regtest); `None` = check against the mock dump `zc`.
    pub real: Option<crate::zcreal::RealZc>,
}

pub fn verify(inp: &Inputs) -> Report {
    let mut r = Report::default();
    let g = match Genesis::from_cbor(&inp.genesis) {
        Ok(g) => g,
        Err(c) => {
            r.push(
                Level::Fail,
                "genesis",
                format!("genesis rejected (0x{c:04X})"),
            );
            return r;
        }
    };
    // А-30.10: with genesis field 8 the period comes from the chain, not from --anchor-every
    let every = match g.anchor_every {
        Some(n) => {
            if n != inp.anchor_every {
                r.push(
                    Level::Warn,
                    "genesis",
                    format!(
                        "genesis sets anchor_every = {n} (the --anchor-every {} is ignored)",
                        inp.anchor_every
                    ),
                );
            }
            n
        }
        None => inp.anchor_every,
    };
    r.network = g.name.clone();
    r.chain_id = hex32(&g.chain_id());
    r.push(
        Level::Ok,
        "genesis",
        format!("decoded and checked (§3); chain_id {}", &r.chain_id[..16]),
    );

    // 1. Block log → recompute.
    let blocks = match split_log(&inp.log) {
        Ok(b) => b,
        Err(e) => {
            r.push(Level::Fail, "block log", e);
            return r;
        }
    };
    let mut chain = Chain::new(g.clone());
    let total = blocks.len();
    let mut replay_ok = true;
    for b in blocks.iter().cloned() {
        r.messages += b.msgs.len();
        if let Err(e) = chain.apply_checked(b, None) {
            r.push(Level::Fail, "recompute", e);
            replay_ok = false;
            break;
        }
    }
    if replay_ok {
        r.push(
            Level::Ok,
            "recompute",
            format!(
                "{total} blocks, {} messages re-applied from genesis: certificates (≥⌈2n/3⌉ hybrid sigs), envelope signatures, msgs_root, state_root, block_hash all match",
                r.messages
            ),
        );
    }
    r.height = chain.height();
    let (bh, sr) = chain.roots.last().copied().unwrap_or((chain.cid, [0; 32]));
    r.block_hash = hex32(&bh);
    r.state_root = hex32(&sr);

    // 2. Treasury fields vs. own scan of the treasury viewing key (mock dump or own real Zcash view).
    if let Err(e) = crate::zcreal::check_mode(&g, inp.real.is_some()) {
        r.push(Level::Fail, "treasury scan", e);
    } else {
        let ufvk = g.treasury_ufvk.clone();
        let view = crate::node::view_of(&inp.zc, &inp.real, &ufvk);
        let start = inp
            .real
            .as_ref()
            .map(|z| z.birthday)
            .unwrap_or(ZC_SCAN_START);
        check_treasury(&mut r, &g, &blocks[..chain.blocks.len()], &*view, start);
    }

    if let Some(z) = &inp.real {
        r.push(
            Level::Ok,
            "zcash source",
            format!(
                "own lightwalletd scan: {} on {} from birthday {}",
                z.lightwalletd, z.network, z.birthday
            ),
        );
        check_payouts_real(&mut r, &chain, z);
        // 4. Anchors: own scan of the anchor wallet's UFVK from genesis.
        match crate::zcreal::scan_anchors(z, &g) {
            Ok((found, tip, src)) => check_anchors(&mut r, &chain, &found, tip, every, &src),
            Err(e) => r.push(
                Level::Fail,
                "anchors",
                format!("own scan of the anchor wallet failed: {e}"),
            ),
        }
    } else {
        // 3. Payouts.
        check_payouts(&mut r, &chain, &inp.zc);

        // 4. Anchors (mock: every output to the anchor address counts as sent by the operator).
        let found: Vec<AnchorFound> = inp
            .zc
            .observed(&g.anchor_ivk)
            .into_iter()
            .map(|o| AnchorFound {
                txid: o.txid,
                action_idx: o.action_idx,
                zc_height: o.height,
                authored: true,
                memo_hash: o.memo_hash,
            })
            .collect();
        check_anchors(&mut r, &chain, &found, inp.zc.tip, every, "mock Zcash dump");
    }

    // D-84 sealed escrows: lifecycle consistency (lottery re-run, release only after ArbiterAssigned, …).
    if g.escrow.is_some() {
        crate::escrow::report(&mut r, &chain);
    }

    // Summary of outcomes.
    for (pid, p) in &chain.st.props {
        let meta = chain.meta.get(pid).cloned().unwrap_or_default();
        let payout = match chain.st.pending.get(pid) {
            None => "-".into(),
            Some(ps) => match ps.status {
                0 => format!(
                    "waiting confirmations ({}/{})",
                    ps.confirms.len(),
                    crate::block::need(g.n_validators())
                ),
                1 => "approved, not yet executed".into(),
                2 => "executed".into(),
                _ => "not approved".into(),
            },
        };
        r.proposals.push(PropLine {
            id: hex32(pid),
            title: meta.title,
            method: p.method,
            amount: p.amount,
            to: crate::api::addr_of(&p.to),
            result: ["open", "PASSED", "rejected", "no quorum", "tally failed"]
                .get(p.result as usize)
                .copied()
                .unwrap_or("?")
                .into(),
            yes: p.yes,
            no: p.no,
            abstain: p.abstain,
            commits: p.commits,
            payout,
        });
    }
    r
}

fn check_treasury(
    r: &mut Report,
    g: &Genesis,
    blocks: &[crate::block::Block],
    view: &dyn TreasuryView,
    start: u64,
) {
    let conf = g.params.zc_conf;
    let mut cursor = start;
    let seen_tip = match view.tip() {
        Ok(t) => t,
        Err(e) => {
            r.push(
                Level::Fail,
                "treasury scan",
                format!("own Zcash view unavailable: {e:?}"),
            );
            return;
        }
    };
    let mut tracked: BTreeMap<[u8; 34], [u8; 32]> = BTreeMap::new();
    let (mut fails, mut warns, mut n_in, mut n_spent) = (vec![], vec![], 0usize, 0usize);
    for b in blocks {
        let h = &b.header;
        if h.zc_tip > seen_tip {
            fails.push(format!(
                "block {}: zc_tip {} is ahead of the chain ({seen_tip})",
                h.height, h.zc_tip
            ));
            continue;
        }
        let mut scan: BTreeMap<[u8; 34], (ZcIn, [u8; 32])> = BTreeMap::new();
        if let Some(to) = h
            .zc_tip
            .checked_sub(conf.max(view.min_conf()))
            .filter(|to| *to >= cursor)
        {
            match view.outputs(cursor, to) {
                Ok(v) => {
                    for o in v {
                        scan.insert(o.zk(), (o.to_zc_in(), o.nullifier));
                    }
                }
                Err(e) => {
                    r.push(
                        Level::Fail,
                        "treasury scan",
                        format!("block {}: own scan {cursor}..={to} failed: {e:?}", h.height),
                    );
                    return;
                }
            }
            cursor = to + 1;
        }
        let mut listed = BTreeSet::new();
        for z in &h.zc_in {
            let k = zk(&z.txid, z.action_idx as u16);
            match scan.get(&k) {
                Some((mine, nf)) if mine == z => {
                    tracked.insert(k, *nf);
                }
                _ => fails.push(format!(
                    "block {}: zc_in {} not found by the treasury scan (forged or altered)",
                    h.height,
                    hex::encode(&k[..8])
                )),
            }
            listed.insert(k);
            n_in += 1;
        }
        for k in scan.keys().filter(|k| !listed.contains(*k)) {
            warns.push(format!(
                "block {}: treasury output {} omitted (possible leader censorship)",
                h.height,
                hex::encode(&k[..8])
            ));
        }
        for (t, i) in &h.zc_spent {
            let k = zk(t, *i);
            match tracked.remove(&k) {
                Some(nf) if view.is_spent(&nf).unwrap_or(false) => n_spent += 1,
                _ => fails.push(format!(
                    "block {}: zc_spent {} is not a spent treasury output",
                    h.height,
                    hex::encode(&k[..8])
                )),
            }
        }
    }
    let late = tracked
        .values()
        .filter(|nf| view.is_spent(nf).unwrap_or(false))
        .count();
    if late > 0 {
        warns.push(format!("{late} treasury output(s) spent on Zcash but not yet marked in zc_spent (after the last block?)"));
    }
    if fails.is_empty() {
        r.push(Level::Ok, "treasury scan", format!("{n_in} zc_in and {n_spent} zc_spent entries match the scan of the treasury viewing key"));
    } else {
        r.push(Level::Fail, "treasury scan", fails.join("; "));
    }
    if !warns.is_empty() {
        r.push(Level::Warn, "treasury scan", warns.join("; "));
    }
}

fn check_payouts(r: &mut Report, chain: &Chain, zc: &MockZcash) {
    let cid = chain.cid;
    let mut n = 0;
    for (pid, ps) in &chain.st.pending {
        if ps.status != 2 {
            continue;
        }
        n += 1;
        let Some(xr) = ps.exec_ref else { continue };
        let mut txid = [0u8; 32];
        txid.copy_from_slice(&xr[..32]);
        let watch = chain.meta.get(pid).and_then(|m| m.watch.clone());
        let want = memo::payout_to(&cid, pid, ps.amount, &ps.to);
        let found = match (&watch, zc.tx(&txid)) {
            (Some(w), Some(tx)) => tx
                .outs
                .iter()
                .any(|o| &o.addr == w && o.value == ps.amount && o.memo_hash == Some(want)),
            _ => false,
        };
        let short = &hex32(pid)[..16];
        if found {
            r.push(
                Level::Ok,
                "payout",
                format!("proposal {short}: {} zat paid to the recipient with memo Payout in tx {} (same tx as the change exec_ref)", ps.amount, &hex32(&txid)[..16]),
            );
        } else if watch.is_none() {
            r.push(
                Level::Warn,
                "payout",
                format!("proposal {short}: executed, but no `watch` key to check the recipient"),
            );
        } else {
            r.push(Level::Fail, "payout", format!("proposal {short}: executed WITHOUT payout (no recipient output with memo Payout in tx {})", &hex32(&txid)[..16]));
        }
    }
    if n == 0 {
        r.push(Level::Warn, "payout", "no executed payouts to check");
    }
}

/// Real mode: every executed payout against the real chain (own lightwalletd connection, treasury OVK).
fn check_payouts_real(r: &mut Report, chain: &Chain, z: &crate::zcreal::RealZc) {
    let mut n = 0;
    for (pid, ps) in &chain.st.pending {
        if ps.status != 2 {
            continue;
        }
        n += 1;
        let short = &hex32(pid)[..16];
        #[cfg(feature = "testnet")]
        match crate::zcreal::step2::check_payout(z, &chain.cid, pid, ps) {
            Ok(m) => r.push(Level::Ok, "payout", format!("proposal {short}: {m}")),
            Err(e) => r.push(
                Level::Fail,
                "payout",
                format!("proposal {short}: executed but the payout does not check out: {e}"),
            ),
        }
        #[cfg(not(feature = "testnet"))]
        {
            let _ = z;
            r.push(
                Level::Fail,
                "payout",
                format!(
                    "proposal {short}: built without feature testnet, cannot check the real payout"
                ),
            );
        }
    }
    if n == 0 {
        r.push(Level::Warn, "payout", "no executed payouts to check");
    }
}

/// One output to the anchor address, as the verifier's own scan found it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnchorFound {
    pub txid: [u8; 32],
    pub action_idx: u16,
    /// Zcash height of the block that mined it.
    pub zc_height: u64,
    /// Sent by the anchor wallet (its transaction spends a note of the wallet; see `zbond_testnet::anchor`).
    pub authored: bool,
    /// `h` of a forum-hash memo `h ‖ 0^480`; `None` = any other memo.
    pub memo_hash: Option<[u8; 32]>,
}

/// Anchor rules (spec §10 p. 4 and its addition):
/// 1. an **authenticated** output to the anchor address with a forum-hash memo must equal
///    `H("ZKF_Anchor_v1", chain_id ‖ LE64(h) ‖ block_hash ‖ state_root)` of a recomputed block `h`, else FAIL
///    (the log was rewritten after anchoring, or the anchor key signed a forgery);
/// 2. unauthenticated outputs (anyone can pay the public address) and other memos are ignored, and counted;
/// 3. every required height ([`crate::node::anchors_required`]: §9 event blocks and multiples of `every` up to the
///    last event) needs a matching anchor mined with ≥ `zc_conf` confirmations, else FAIL;
/// 4. every matching anchor is reported (OK) with its txid, Zcash height and confirmations.
pub fn check_anchors(
    r: &mut Report,
    chain: &Chain,
    found: &[AnchorFound],
    zc_tip: u64,
    every: u64,
    source: &str,
) {
    let cid = chain.cid;
    let conf = chain.g.params.zc_conf.max(1);
    let mut by_memo: BTreeMap<[u8; 32], u64> = BTreeMap::new();
    for (i, (bh, sr)) in chain.roots.iter().enumerate() {
        let h = i as u64 + 1;
        by_memo.insert(memo::anchor(&cid, h, bh, sr), h);
    }
    let confs = |f: &AnchorFound| (zc_tip + 1).saturating_sub(f.zc_height);
    let required = crate::node::anchors_required(chain, every);
    let (mut unauth, mut other) = (0usize, 0usize);
    let mut best: BTreeMap<u64, u64> = BTreeMap::new();
    let mut lines = vec![];
    for f in found {
        let short = &hex32(&f.txid)[..16];
        match (f.authored, f.memo_hash) {
            (false, _) => unauth += 1,
            (true, None) => other += 1,
            (true, Some(m)) => match by_memo.get(&m) {
                Some(&h) => {
                    let c = confs(f);
                    let e = best.entry(h).or_insert(0);
                    *e = (*e).max(c);
                    let (bh, sr) = chain.roots[(h - 1) as usize];
                    let why = match (required.contains(&h), chain.events.contains(&h)) {
                        (true, true) => "required: §9 event block",
                        (true, false) => "required: periodic, before the last event",
                        _ => "not required",
                    };
                    let low = if c < conf { format!(" — below zc_conf = {conf}") } else { String::new() };
                    lines.push((
                        h,
                        format!(
                            "devnet height {h} ({why}): Zcash tx {} action {} mined at height {}, {c} confirmation(s){low}; memo = H(ZKF_Anchor_v1) of the recomputed block_hash {}… state_root {}…",
                            crate::util::txid_display(&f.txid),
                            f.action_idx,
                            f.zc_height,
                            &hex32(&bh)[..16],
                            &hex32(&sr)[..16]
                        ),
                    ));
                }
                None => r.push(
                    Level::Fail,
                    "anchors",
                    format!(
                        "authenticated anchor tx {short}… (Zcash height {}) carries a memo that matches no recomputed (height, block_hash, state_root): the log was rewritten after anchoring, or the anchor key signed a forgery",
                        f.zc_height
                    ),
                ),
            },
        }
    }
    lines.sort();
    for (_, l) in lines {
        r.push(Level::Ok, "anchor", l);
    }
    let mut missing = vec![];
    let mut shallow = vec![];
    for h in &required {
        match best.get(h) {
            None => missing.push(h.to_string()),
            Some(&c) if c < conf => shallow.push(format!("{h} ({c}/{conf})")),
            _ => {}
        }
    }
    if !missing.is_empty() {
        r.push(
            Level::Fail,
            "anchors",
            format!(
                "no authenticated matching anchor for required devnet height(s) {}",
                missing.join(", ")
            ),
        );
    }
    if !shallow.is_empty() {
        r.push(
            Level::Fail,
            "anchors",
            format!(
                "required anchor(s) not yet buried by zc_conf confirmations: {}",
                shallow.join(", ")
            ),
        );
    }
    let ignored = if unauth + other > 0 {
        format!("; ignored: {unauth} unauthenticated output(s) to the anchor address (funding or third parties), {other} without an anchor-shaped memo")
    } else {
        String::new()
    };
    let req: Vec<String> = required.iter().map(|h| h.to_string()).collect();
    if required.is_empty() && best.is_empty() {
        r.push(
            Level::Warn,
            "anchors",
            format!("no §9 event yet: no anchor required, none found ({source}){ignored}"),
        );
    } else if missing.is_empty() && shallow.is_empty() {
        r.push(
            Level::Ok,
            "anchors",
            format!(
                "{} matching anchor(s); all required heights [{}] (§9 events + every {every} up to the last event) anchored with ≥ {conf} confirmations; Zcash tip {zc_tip} ({source}){ignored}",
                best.len(),
                req.join(", ")
            ),
        );
    }
}

pub fn render_text(r: &Report) -> String {
    let mut o = String::new();
    let _ = writeln!(o, "zbond-verify: {} chain_id {}", r.network, r.chain_id);
    let _ = writeln!(
        o,
        "height {}  block_hash {}  state_root {}",
        r.height, r.block_hash, r.state_root
    );
    for c in &r.checks {
        let tag = match c.level {
            Level::Ok => "OK  ",
            Level::Warn => "WARN",
            Level::Fail => "FAIL",
        };
        let _ = writeln!(o, "[{tag}] {}: {}", c.name, c.detail);
    }
    for p in &r.proposals {
        let _ = writeln!(
            o,
            "proposal {} \"{}\" (method {}): {} zat -> {}: {} — yes {} / no {} / abstain {} of {} ballots; payout: {}",
            &p.id[..16],
            p.title,
            p.method,
            p.amount,
            p.to,
            p.result,
            p.yes,
            p.no,
            p.abstain,
            p.commits,
            p.payout
        );
    }
    let _ = writeln!(
        o,
        "RESULT: {}",
        if r.ok() {
            "OK — the outcome is reproducible from the public log"
        } else {
            "FAILED"
        }
    );
    o
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn render_html(r: &Report) -> String {
    let mut o = String::new();
    let verdict = if r.ok() {
        ("ok", "VERIFIED")
    } else {
        ("fail", "VERIFICATION FAILED")
    };
    let _ = write!(
        o,
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>zbond-verify: {}</title>\n<style>\
body{{font-family:system-ui,-apple-system,sans-serif;max-width:62rem;margin:0 auto;padding:2.5rem 1.25rem;background:#000;color:#f2f2f2;line-height:1.5}}\
h1{{font-size:1.5rem;letter-spacing:-.01em;margin:0 0 1rem}}h2{{font-size:.8rem;letter-spacing:.12em;text-transform:uppercase;color:#8c8c8c;margin:2rem 0 .5rem}}\
code{{font-family:ui-monospace,Menlo,monospace;font-size:.85em;word-break:break-all;color:#d9d9d9}}\
.v{{padding:1.1rem 1.4rem;border-radius:12px;font-size:1.5rem;font-weight:700;letter-spacing:.02em}}\
.v.ok{{background:#fff;color:#000}}.v.fail{{background:#000;color:#fff;border:2px dashed #fff}}\
table{{border-collapse:collapse;width:100%;margin:.5rem 0}}td,th{{border-bottom:1px solid #262626;padding:.5rem .6rem;text-align:left;vertical-align:top}}th{{color:#8c8c8c;font-weight:500}}\
td.ok b,td.warn b,td.fail b{{display:inline-block;min-width:3.4em;text-align:center;padding:.1em .45em;border-radius:6px;font-size:.8em}}\
td.ok b{{background:#fff;color:#000}}td.warn b{{border:1px solid #fff}}td.fail b{{border:2px dashed #fff}}</style></head><body>\n",
        esc(verdict.1)
    );
    let _ = write!(
        o,
        "<h1>ZBOND governance devnet — independent verification</h1>\n<div class=\"v {}\">{}</div>\n",
        verdict.0, verdict.1
    );
    let _ = write!(
        o,
        "<table><tr><th>network</th><td>{}</td></tr><tr><th>chain_id</th><td><code>{}</code></td></tr>\
<tr><th>height</th><td>{}</td></tr><tr><th>block_hash</th><td><code>{}</code></td></tr><tr><th>state_root</th><td><code>{}</code></td></tr>\
<tr><th>messages</th><td>{}</td></tr></table>",
        esc(&r.network),
        esc(&r.chain_id),
        r.height,
        esc(&r.block_hash),
        esc(&r.state_root),
        r.messages
    );
    o.push('\n');
    o += "<h2>Checks</h2><table><tr><th></th><th>check</th><th>detail</th></tr>\n";
    for c in &r.checks {
        let (cls, tag) = match c.level {
            Level::Ok => ("ok", "OK"),
            Level::Warn => ("warn", "WARN"),
            Level::Fail => ("fail", "FAIL"),
        };
        let _ = writeln!(
            o,
            "<tr><td class=\"{cls}\"><b>{tag}</b></td><td>{}</td><td>{}</td></tr>",
            esc(&c.name),
            esc(&c.detail)
        );
    }
    o += "</table>\n<h2>Proposals</h2><table><tr><th>id</th><th>title</th><th>amount → to</th><th>method</th><th>result</th><th>yes / no / abstain (ballots)</th><th>payout</th></tr>\n";
    for p in &r.proposals {
        let _ = writeln!(
            o,
            "<tr><td><code>{}</code></td><td>{}</td><td>{} zat → <code>{}</code></td><td>{}</td><td>{}</td><td>{} / {} / {} ({})</td><td>{}</td></tr>",
            esc(&p.id[..16]),
            esc(&p.title),
            p.amount,
            esc(&p.to),
            if p.method == 3 { "3 (encrypted ballots)" } else { "1 (commit–reveal)" },
            esc(&p.result),
            p.yes,
            p.no,
            p.abstain,
            p.commits,
            esc(&p.payout)
        );
    }
    o += "</table>\n<p>How it was checked: the block log was re-applied from genesis with the deterministic state transition \
(spec STF-50G); every block certificate and every hybrid (Ed25519 + ML-DSA-87) message signature was verified; the \
Zcash fields of every header were compared with an independent scan of the treasury viewing key; executed payouts were \
matched to recipient outputs; Zcash anchor memos were compared with the recomputed <code>block_hash</code> and \
<code>state_root</code>. Demo: the Zcash side is a deterministic mock, or (real mode) the verifier's own lightwalletd \
connection: the treasury scan with the genesis UFVK and each payout recovered from the real chain with the treasury OVK.</p>\n</body></html>\n";
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_escapes_and_has_no_scripts() {
        let mut r = Report {
            chain_id: "00".repeat(32),
            ..Default::default()
        };
        r.push(Level::Fail, "x", "<script>alert(1)</script>");
        let h = render_html(&r);
        assert!(!h.contains("<script"));
        assert!(h.contains("VERIFICATION FAILED"));
    }

    /// A chain of `n` blocks with synthetic roots (`tag` varies them) and §9 events at `events`.
    fn chain(n: u64, tag: u8, events: &[u64]) -> Chain {
        let (g, _) = crate::keys::demo_genesis("anchors", crate::keys::demo_params()).unwrap();
        let mut c = Chain::new(g);
        for h in 1..=n {
            c.roots.push(([h as u8; 32], [tag ^ h as u8; 32]));
        }
        c.events.extend(events.iter().copied());
        c
    }

    fn anchor_of(c: &Chain, h: u64, zc_height: u64, authored: bool) -> AnchorFound {
        let (bh, sr) = c.roots[(h - 1) as usize];
        AnchorFound {
            txid: [h as u8; 32],
            action_idx: 0,
            zc_height,
            authored,
            memo_hash: Some(memo::anchor(&c.cid, h, &bh, &sr)),
        }
    }

    fn run(c: &Chain, found: &[AnchorFound], tip: u64) -> Report {
        let mut r = Report::default();
        check_anchors(&mut r, c, found, tip, 10, "test");
        r
    }

    fn level(r: &Report, l: Level) -> Vec<String> {
        r.checks
            .iter()
            .filter(|c| c.level == l)
            .map(|c| c.detail.clone())
            .collect()
    }

    #[test]
    fn anchors_required_heights() {
        let c = chain(40, 0, &[13, 27]);
        let req: Vec<u64> = crate::node::anchors_required(&c, 10).into_iter().collect();
        assert_eq!(
            req,
            vec![10, 13, 20, 27],
            "events + multiples of N up to the last event"
        );
        assert!(crate::node::anchors_required(&chain(40, 0, &[]), 10).is_empty());
        assert!(
            crate::node::anchor_due(&c, 30, 10)
                && crate::node::anchor_due(&c, 13, 10)
                && !crate::node::anchor_due(&c, 14, 10)
        );
        assert!(
            !crate::node::anchor_due(&c, 30, 0) && crate::node::anchor_due(&c, 27, 0),
            "N = 0: events only"
        );
    }

    #[test]
    fn anchors_all_present_ok_per_anchor() {
        let c = chain(40, 0, &[13, 27]);
        let mut f: Vec<AnchorFound> = [10, 13, 20, 27, 30]
            .iter()
            .map(|h| anchor_of(&c, *h, 100 + h, true))
            .collect();
        // funding of the anchor wallet by a third party (not authenticated) and an authored non-anchor memo: ignored
        f.push(AnchorFound {
            txid: [0xF0; 32],
            action_idx: 0,
            zc_height: 90,
            authored: false,
            memo_hash: None,
        });
        f.push(AnchorFound {
            txid: [0xF1; 32],
            action_idx: 1,
            zc_height: 91,
            authored: true,
            memo_hash: None,
        });
        let r = run(&c, &f, 140);
        assert!(r.ok(), "{:?}", r.checks);
        assert!(level(&r, Level::Warn).is_empty());
        assert_eq!(
            r.checks
                .iter()
                .filter(|x| x.name == "anchor" && x.level == Level::Ok)
                .count(),
            5,
            "one OK line per anchor"
        );
        assert!(level(&r, Level::Ok)
            .iter()
            .any(|d| d.contains("1 unauthenticated") && d.contains("1 without")));
    }

    #[test]
    fn rewritten_log_does_not_match_anchors() {
        let honest = chain(40, 0, &[13, 27]);
        let f: Vec<AnchorFound> = [10, 13, 20, 27]
            .iter()
            .map(|h| anchor_of(&honest, *h, 100 + h, true))
            .collect();
        // same genesis, state roots differ from height 1 on (history rewritten after anchoring)
        let rewritten = chain(40, 0x55, &[13, 27]);
        let r = run(&rewritten, &f, 140);
        assert!(!r.ok());
        assert_eq!(
            level(&r, Level::Fail)
                .iter()
                .filter(|d| d.contains("matches no recomputed"))
                .count(),
            4
        );
        assert!(level(&r, Level::Fail).iter().any(|d| d.contains(
            "no authenticated matching anchor for required devnet height(s) 10, 13, 20, 27"
        )));
        // a truncated log (rolled back to height 15): anchors above it match nothing
        let mut cut = chain(15, 0, &[13]);
        cut.events.insert(13);
        let r = run(&cut, &f, 140);
        assert!(
            !r.ok()
                && level(&r, Level::Fail)
                    .iter()
                    .any(|d| d.contains("matches no recomputed"))
        );
    }

    #[test]
    fn forged_missing_shallow_and_unauthenticated() {
        let c = chain(40, 0, &[13, 27]);
        let good = |hs: &[u64]| {
            hs.iter()
                .map(|h| anchor_of(&c, *h, 100 + h, true))
                .collect::<Vec<_>>()
        };
        // forged memo from the anchor wallet → FAIL
        let mut f = good(&[10, 13, 20, 27]);
        f.push(AnchorFound {
            txid: [0xEE; 32],
            action_idx: 0,
            zc_height: 130,
            authored: true,
            memo_hash: Some([0xEE; 32]),
        });
        assert!(level(&run(&c, &f, 140), Level::Fail)
            .iter()
            .any(|d| d.contains("matches no recomputed")));
        // the same forged memo from a third party: ignored, still OK
        f.last_mut().unwrap().authored = false;
        assert!(run(&c, &f, 140).ok());
        // the final-state (last event) anchor is missing → FAIL
        let r = run(&c, &good(&[10, 13, 20]), 140);
        assert!(level(&r, Level::Fail)
            .iter()
            .any(|d| d.contains("required devnet height(s) 27")));
        // a copy of a valid anchor memo sent by someone else does not count
        let mut f = good(&[10, 13, 20]);
        f.push(anchor_of(&c, 27, 128, false));
        assert!(!run(&c, &f, 140).ok());
        // mined but not yet buried by zc_conf (demo params: 1) — tip below the anchor height → 0 confirmations
        let r = run(&c, &good(&[10, 13, 20, 27]), 120);
        assert!(level(&r, Level::Fail)
            .iter()
            .any(|d| d.contains("not yet buried") && d.contains("27 (0/1)")));
    }
}
