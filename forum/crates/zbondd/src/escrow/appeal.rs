//! Appeal of a ruling and the stake cover of a case (А-110, §15.20–15.21), from a party's zbondd.
//!
//! * **Appeal** — the party a ruling went against (either party if the arbiter never posted `ArbRuled`) publishes the
//!   deal chat to the public juror ([`zbond_chat::Home::disclose_public`]: anyone can open it and check both parties'
//!   signatures) and posts `ArbAppeal { setup_hash, payout_pk, evidence }`. Members with completed deals vote in
//!   secret, as on a recall. Upheld: the arbiter is removed, its whole stake is slashed (`pen_100`), the court pool
//!   pays the appellant up to the deal amount to the P2PKH of the wallet's stake key, and the party the ruling
//!   favoured loses the deal's reputation. Not upheld: nothing changes.
//! * **Cover** — `CoverConsent { setup_hash, cover }`: this party accepts an arbiter whose stake covers only `cover`
//!   ‱ of the deal (≥ 50 %). It counts only when both parties posted one; the stricter value wins. Default: 100 %.

use serde_json::{json, Value};
use zbond_chat::{fmt_zec, Home, R};
use zbond_gov_core::escrow::{self as ge, EscBody, EscrowRec};
use zbond_testnet::stake;

use super::{load_setup, load_wallet, s, Engine, EscAction};
use crate::forum_chain::sign_envelope;
use crate::Daemon;

fn outcome_name(o: u64) -> &'static str {
    match o {
        1 => "release to the seller",
        2 => "refund to the buyer",
        3 => "compensate the buyer from the seller's guarantee",
        _ => "?",
    }
}

fn p2pkh(pk: &[u8; 33], net: &zbond_testnet::network::ZNet) -> String {
    stake::p2pkh_address(
        pk,
        if net.name() == "main" {
            stake::P2PKH_MAINNET
        } else {
            stake::P2PKH_TESTNET
        },
    )
}

/// What my replay says about appealing case `r` as `me`: `Ok(deadline)` or why not.
fn may_appeal(
    cfg: &ge::EscrowCfg,
    r: &EscrowRec,
    me: &[u8; 32],
    height: u64,
) -> Result<u64, String> {
    let e = cfg
        .elect
        .as_ref()
        .ok_or("this forum chain has no elections, so no appeals")?;
    cfg.stake
        .as_ref()
        .ok_or("this forum chain has no arbiter stakes, so no appeals")?;
    if r.arbiter.is_none() {
        return Err("no arbiter was drawn for this deal".into());
    }
    if *me != r.buyer && *me != r.seller {
        return Err("only the buyer or the seller appeals".into());
    }
    if ge::loser(r).is_some_and(|l| l != *me) {
        return Err("the ruling went your way".into());
    }
    let since = r
        .ruled
        .map(|x| x.1)
        .max(r.done.map(|d| d.1))
        .ok_or("nothing to appeal yet: no ruling and no payout")?;
    let end = since.saturating_add(e.window.saturating_mul(ge::APPEAL_WINDOW_MULT));
    if height + 1 >= end {
        return Err(format!("the appeal window closed at forum block {end}"));
    }
    if r.appeal.is_some() {
        return Err("this case was already appealed".into());
    }
    Ok(end)
}

impl Daemon {
    /// `(deal, setup_hash)` of a deal with an escrow set up.
    fn appeal_case(&self, h: &Home, deal: &str) -> R<(String, [u8; 32])> {
        let rec = self.resolve(h, deal)?;
        let setup = load_setup(h, &rec.deal).ok_or("no escrow is set up for this deal")?;
        Ok((rec.deal.clone(), setup.setup_hash().map_err(s)?))
    }

    /// The appeal and cover part of the deal view, from my own replay.
    pub(crate) fn appeal_view(&self, sh: &[u8; 32]) -> Value {
        let me = self.home.lock().unwrap().me.id();
        let Some(f) = self.forum() else {
            return Value::Null;
        };
        let net = self.eng().ok().map(|e| e.chain.net());
        f.with(|c| {
            let (Some(cfg), Some(r)) = (c.g.escrow.as_ref(), c.st.escrows.get(sh)) else {
                return Value::Null;
            };
            let mine = if me == r.buyer { Some(0) } else if me == r.seller { Some(1) } else { None };
            let can = may_appeal(cfg, r, &me, c.st.height);
            let ap = r.appeal.as_ref().map(|a| {
                json!({
                    "by_me": a.by == me, "height": a.h, "evidence": hex::encode(a.evidence),
                    "result": a.result.map(|(u, h)| json!({ "upheld": u, "height": h })),
                    "owed": a.owed, "owed_zec": fmt_zec(a.owed), "sigs": a.sigs.len(), "sigs_needed": cfg.t_seal,
                    "payout_address": net.as_ref().map(|n| p2pkh(&a.payout_pk, n)),
                    "vote_ends": cfg.elect.as_ref().map(|e| a.h + e.window),
                })
            });
            json!({
                "can_appeal": can.is_ok(), "appeal_until": can.as_ref().ok(), "why_not": can.err(),
                "ruling": r.ruled.map(|x| outcome_name(x.0)),
                "appeal": ap,
                "cover": {
                    "need_pct": r.cover_need() as f64 / 100.0,
                    "mine": mine.and_then(|i| r.cover[i]), "theirs": mine.and_then(|i| r.cover[1 - i]),
                    "can_set": cfg.stake.is_some() && mine.is_some_and(|i| r.cover[i].is_none())
                        && r.arbiter.is_none() && r.done.is_none() && r.named.is_none(),
                },
            })
        })
        .unwrap_or(Value::Null)
    }

    /// `GET /api/escrow/appeal-case?setup=`: the appealed case for a voter. The deal chat the appellant published,
    /// opened and checked against both parties' signatures (DC-1 §6.4), with the ruling and the amount.
    pub(crate) fn appeal_case_view(&self, sh: &[u8; 32]) -> R<Value> {
        let f = self.forum_ref()?;
        let (parties, name, ruling, amount, arb) = f.with(|c| -> R<_> {
            let r =
                c.st.escrows
                    .get(sh)
                    .ok_or("the forum chain does not know this case")?;
            let ap = r.appeal.as_ref().ok_or("this case was not appealed")?;
            Ok((
                [r.buyer, r.seller],
                hex::encode(ap.evidence),
                r.ruled
                    .map(|x| outcome_name(x.0))
                    .unwrap_or("not posted by the arbiter"),
                r.terms.map_or(0, |t| t.0),
                r.arbiter.map(|a| hex::encode(a.0)),
            ))
        })??;
        let h = self.home.lock().unwrap();
        let (deal32, t) = h.read_public(parties, &name)?;
        let mut all: Vec<_> = t.messages.iter().flatten().collect();
        all.sort_by_key(|m| (m.time, m.d, m.i));
        let messages: Vec<Value> = all
            .into_iter()
            .filter_map(|m| {
                super::transcript_line(&deal32, m.kind, &m.body).map(|text| {
                    json!({ "from": if m.d == 0 { "buyer" } else { "seller" }, "time": m.time, "i": m.i, "text": text })
                })
            })
            .collect();
        Ok(json!({
            "setup": hex::encode(sh), "ruling": ruling, "amount_zec": fmt_zec(amount), "arbiter": arb,
            "buyer": hex::encode(parties[0]), "seller": hex::encode(parties[1]),
            "buyer_nick": h.nick_of(&parties[0]), "seller_nick": h.nick_of(&parties[1]),
            "published_by": if t.discloser == Some(0) { "buyer" } else { "seller" },
            "messages": messages, "verified": true,
        }))
    }

    pub(crate) fn appeal_display(&self, e: &Engine, a: &mut EscAction) -> R<String> {
        let h = self.home.lock().unwrap();
        let me = h.me.id();
        match a {
            EscAction::Appeal { deal } => {
                let (deal, sh) = self.appeal_case(&h, deal)?;
                let w = load_wallet(&h).ok_or("your Zcash wallet is not made yet")?;
                drop(h);
                let f = self.forum_ref()?;
                let (arb, ruling, amount, end, window) = f.with(|c| -> R<_> {
                    let cfg =
                        c.g.escrow
                            .as_ref()
                            .ok_or("no escrow config on the forum chain")?;
                    let r =
                        c.st.escrows
                            .get(&sh)
                            .ok_or("the forum chain does not know this escrow")?;
                    let end = may_appeal(cfg, r, &me, c.st.height)?;
                    Ok((
                        r.arbiter
                            .map(|x| hex::encode(&x.0[..8]))
                            .unwrap_or_default(),
                        r.ruled
                            .map(|x| outcome_name(x.0))
                            .unwrap_or("not posted by the arbiter"),
                        r.terms.map_or(0, |t| t.0),
                        end,
                        cfg.elect.as_ref().map_or(0, |e| e.window),
                    ))
                })??;
                Ok(format!(
                    "APPEAL THE RULING of deal {deal}\n  arbiter    {arb}…\n  ruling     {ruling}\n  publishes  the WHOLE chat of this deal, both sides, readable by anyone: voters check every message\n             against both parties' signatures. This cannot be taken back.\n  vote       members with completed deals vote in secret for {window} forum blocks (appeal open until block {end})\n  if upheld  the arbiter is removed and its whole stake is slashed; the court pool pays you up to {} ZEC\n             to {} (your wallet's stake key); the other party loses this deal's reputation\n  if not     nothing changes",
                    fmt_zec(amount),
                    p2pkh(&w.stake_public(), &e.chain.net()),
                ))
            }
            EscAction::Cover { deal, cover } => {
                if !(ge::MIN_COVER..=10_000).contains(cover) {
                    return Err("the stake cover is 50 %–100 %".into());
                }
                let (deal, _) = self.appeal_case(&h, deal)?;
                Ok(format!(
                    "ACCEPT A SMALLER ARBITER STAKE for deal {deal}\n  cover      the arbiter's stake must cover at least {} % of the deal (default 100 %)\n  counts     only if the other party accepts too; the stricter of the two values is used\n  risk       if a ruling is overturned on appeal, your compensation can be capped by that stake",
                    *cover as f64 / 100.0
                ))
            }
            _ => unreachable!("not an appeal action"),
        }
    }

    pub(crate) fn appeal_execute(&self, e: &Engine, a: &EscAction) -> R<String> {
        let _ = e;
        let f = self.forum_ref()?;
        let h = self.home.lock().unwrap();
        let me_id = h.me.id();
        let (body, note) = match a {
            EscAction::Appeal { deal } => {
                let (deal, sh) = self.appeal_case(&h, deal)?;
                let w = load_wallet(&h).ok_or("your Zcash wallet is not made yet")?;
                f.with(|c| -> R<()> {
                    let cfg = c.g.escrow.as_ref().ok_or("no escrow config")?;
                    let r = c.st.escrows.get(&sh).ok_or("unknown escrow")?;
                    may_appeal(cfg, r, &me_id, c.st.height).map(|_| ())
                })??;
                let name = h.disclose_public(&deal)?;
                let evidence: [u8; 32] = hex::decode(&name)
                    .map_err(s)?
                    .try_into()
                    .map_err(|_| "disclosure name is not 32 bytes")?;
                (
                    EscBody::ArbAppeal {
                        setup_hash: sh,
                        payout_pk: w.stake_public(),
                        evidence,
                    },
                    format!("deal chat published for voters ({}…)", &name[..16]),
                )
            }
            EscAction::Cover { deal, cover } => {
                let (_, sh) = self.appeal_case(&h, deal)?;
                (
                    EscBody::CoverConsent {
                        setup_hash: sh,
                        cover: *cover,
                    },
                    format!("accepted an arbiter stake of {} %", *cover as f64 / 100.0),
                )
            }
            _ => unreachable!("not an appeal action"),
        };
        drop(h);
        let cid = f.with(|c| c.cid)?;
        let env = sign_envelope(
            &self.home.lock().unwrap().me,
            &cid,
            body.typ(),
            body.to_value(),
        );
        let id = f.submit(&env, &cid)?;
        Ok(format!(
            "{note}; {} posted (msg {})",
            ge::type_name(body.typ()).unwrap_or("message"),
            &hex::encode(id)[..16]
        ))
    }
}
