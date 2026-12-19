//! Arbiter elections from zbondd (А-85; STF §15.16–15.17, D-98).
//!
//! Three steps, each confirmed in the trusted window like any other signing step:
//! * **Bind** — `RepKey` (once) and one `RepBind` per completed escrow of mine: each deal becomes a leaf of the
//!   reputation tree that only my member secret can open later.
//! * **Stand** — `ArbStand` with my zbondd KEM address (the key the validators' releases of seat 3 are sealed to).
//! * **Recall** — `ArbRecall` of a serving arbiter: opens the same secret vote on its removal.
//! * **Vote** — a zero-knowledge `ArbVoteZk`: a STARK proves I may vote and what my weight is by the formula, the
//!   chain sees neither my ID nor which deals; a throwaway ID made for this poll only submits it.
//!
//! Member secret: `BLAKE3-derive("ZKF zkfd rep seed v0", Sign_me("ZKF zkfd reputation secret v0"))`, both halves of
//! the hybrid signature deterministic (Ed25519 RFC 8032, ML-DSA-87 deterministic). Only the holder of the identity
//! key can compute it; the signed text is no chain envelope (those sign a 32-byte hash) and no deal-chat message,
//! so the signature is never published by another protocol. The throwaway ID of a poll is derived from the secret
//! and the poll id: the same person gets the same throwaway ID on a retry, nobody else can link the two.
//!
//! The chain refuses a `RepBind` before the `RepKey` and an envelope of an unregistered author, so the steps after
//! the first one go out from [`Daemon::elect_pump`] on later syncs, once the own replay shows the earlier one.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use zbond_chat::{hex32, R};
use zbond_deal_chat::keys::Party;
use zbond_gov_core::ballot::Choice;
use zbond_gov_core::escrow::{self as ge, EscBody};
use zbond_gov_core::stf::Envelope;

use crate::forum_chain::sign_envelope;
use crate::Daemon;

/// A step is posted again when the own replay has not shown it after this long (the node may have dropped it).
const RETRY: Duration = Duration::from_secs(45);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElectAction {
    /// `seen` = the completed deals not yet bound that the window showed.
    Bind {
        seen: Vec<[u8; 32]>,
    },
    Stand,
    Vote {
        target: [u8; 32],
        choice: u8,
    },
    /// Call a removal vote on an arbiter (`ArbRecall`, signed by my ID: the initiator is public, ballots are not).
    Recall {
        arbiter: [u8; 32],
    },
}

/// Polls shown on the page: target, poll, still open, my ballot counted.
type Polls = Vec<([u8; 32], ge::Poll, bool, bool)>;

/// A zero-knowledge ballot signed by its throwaway ID.
struct Ballot {
    seed: [u8; 32],
    env: Envelope,
    target: [u8; 32],
    nu: [u8; 32],
    /// When the throwaway `IdRegister` / the ballot last went out.
    reg: Option<Instant>,
    sent: Option<Instant>,
    /// А-85.2: each step waits for a random later forum block, so neither the `IdRegister` nor the ballot follows
    /// the approval (or the member's own messages) at a telling moment. `None` = not drawn yet for this step.
    at: Option<u64>,
}

/// A random block in `(now, now + span]`, at least 3 blocks before `end` (the poll window) when there is room.
fn draw_block(now: u64, end: u64, span: u64) -> u64 {
    let room = end.saturating_sub(now + 3).min(span);
    if room == 0 {
        return now;
    }
    now + 1 + u64::from_le_bytes(crate::rand::<8>()) % room
}

/// What is still to post.
pub struct Queue {
    /// `RepKey`/`RepBind`s wanted; per escrow (or `[0; 32]` for the key) when it was last posted.
    bind: Option<std::collections::BTreeMap<[u8; 32], Instant>>,
    /// Throwaway ballots waiting for their `IdRegister` or for inclusion.
    votes: Vec<Ballot>,
    /// Last outcome of a background step (shown on the page).
    pub note: Option<String>,
    /// А-85.2: each step of a ballot waits up to this many forum blocks (drawn at random).
    pub jitter: u64,
}

impl Default for Queue {
    fn default() -> Queue {
        Queue {
            bind: None,
            votes: vec![],
            note: None,
            jitter: BALLOT_JITTER,
        }
    }
}

/// Default of [`Queue::jitter`].
pub const BALLOT_JITTER: u64 = 20;

fn choice_of(c: u8) -> R<Choice> {
    Ok(match c {
        0 => Choice::Yes,
        1 => Choice::No,
        2 => Choice::Abstain,
        _ => return Err("choice must be yes, no or abstain".into()),
    })
}

fn choice_name(c: u8) -> &'static str {
    ["YES", "NO", "ABSTAIN"]
        .get(c as usize)
        .copied()
        .unwrap_or("?")
}

pub(crate) fn parse_choice(s: &str) -> R<u8> {
    match s {
        "yes" => Ok(0),
        "no" => Ok(1),
        "abstain" => Ok(2),
        _ => Err("choice must be yes, no or abstain".into()),
    }
}

/// The member secret behind my zero-knowledge ballots (see the module doc).
pub(crate) fn rep_secret(me: &Party) -> zbond_zkrep::Dg {
    let s = me.sign(b"ZKF zkfd reputation secret v0");
    let mut k = blake3::Hasher::new_derive_key("ZKF zkfd rep seed v0");
    k.update(&s.ed);
    k.update(&s.mldsa);
    ge::zk_secret(k.finalize().as_bytes())
}

/// Seed of the throwaway ID for the poll `poll_id`.
fn anon_seed(secret: &zbond_zkrep::Dg, poll_id: &[u8; 32]) -> [u8; 32] {
    let mut k = blake3::Hasher::new_derive_key("ZKF zkfd anon ballot v0");
    k.update(&zbond_zkrep::dg_bytes(secret));
    k.update(poll_id);
    *k.finalize().as_bytes()
}

fn code(e: u16) -> String {
    format!("{} (0x{e:04X})", ge::code_name(e).unwrap_or("refused"))
}

fn elect_cfg(g: &zbond_gov_core::Genesis) -> R<ge::ElectCfg> {
    g.escrow
        .as_ref()
        .and_then(|e| e.elect.clone())
        .ok_or_else(|| "this forum chain elects no arbiters (genesis has no election rules)".into())
}

impl Daemon {
    fn me_party_id(&self) -> [u8; 32] {
        self.home.lock().unwrap().me.id()
    }

    /// `GET /api/elect`: my standing and the open polls, from the own replay.
    pub(crate) fn elect_status(&self) -> R<Value> {
        let Some(f) = self.forum() else {
            return Ok(
                json!({ "available": false, "why": "start zbondd with --node to take part in arbiter elections" }),
            );
        };
        self.refresh_registry();
        let me = self.me_party_id();
        let secret = rep_secret(&self.home.lock().unwrap().me);
        let (v, polls) = f.with(|c| -> R<(Value, Polls)> {
            let e = elect_cfg(&c.g)?;
            let h = c.height();
            let st = &c.st;
            let bound = st.zkrep.bound.iter().filter(|(_, p)| *p == me).count();
            let unbound = ge::zk_unbound(&c.g, st, &me).len();
            let mine = st.arbs.get(&me);
            let arbiters: Vec<Value> = ge::arbiter_list(&c.g, st)
                .iter()
                .map(|(id, ..)| {
                    let r = st.arbs.get(id);
                    json!({
                        "id": hex::encode(id),
                        "recalled": r.and_then(|r| r.recalled),
                        "elected": r.is_some_and(|r| r.elected.is_some()),
                        "cold": r.is_some_and(|r| r.cold.is_some()),
                        "poll": r.and_then(|r| r.poll.as_ref()).is_some_and(|p| p.result.is_none() && h < p.h + 2 * e.window),
                    })
                })
                .collect();
            let polls = st
                .arbs
                .iter()
                .filter_map(|(id, r)| {
                    let p = r.poll.as_ref()?;
                    let open = h < p.h + e.window;
                    // my ballot is counted under my nullifier of this poll, which only I can compute
                    let nu = zbond_zkrep::dg_bytes(&zbond_zkrep::nu_of(&secret, &ge::zk_pid(&p.id(id))));
                    let voted = p.voters.contains_key(&nu);
                    (open || p.result.is_none() || h < p.h + 4 * e.window)
                        .then(|| (*id, p.clone(), open, voted))
                })
                .collect();
            Ok((
                json!({
                    "available": true, "zk": e.zk, "height": h, "window": e.window, "deals_needed": e.deals,
                    "quorum": e.quorum, "arbiters": arbiters, "cold": ge::cold_open(&c.g, st, &e, h + 1),
                    "me": {
                        "id": hex::encode(me), "rep_key": st.zkrep.keys.contains_key(&me), "bound": bound,
                        "unbound": unbound, "deal_rep": ge::deal_rep_min(st, &me, h, e.min_zat),
                        "arbiter": ge::arbiter_of(&c.g, st, &me).is_some(),
                        "standing": mine.and_then(|r| r.poll.as_ref()).is_some_and(|p| p.kind == 0 && p.result.is_none()),
                        "elected_from": mine.and_then(|r| r.elected.as_ref()).map(|x| x.2),
                    },
                }),
                polls,
            ))
        })??;
        let h = self.home.lock().unwrap();
        let q = self.elect.lock().unwrap();
        let mut v = v;
        v["polls"] = polls
            .iter()
            .map(|(id, p, open, voted)| {
                json!({
                    "target": hex::encode(id), "nick": h.nick_of(id), "kind": match p.kind { 0 => "stand", 1 => "recall", _ => "appeal" },
                    "case": p.case.map(hex::encode),
                    "opened": p.h, "ends": p.h + v["window"].as_u64().unwrap_or(0), "open": open,
                    "ballots": p.voters.len(), "mine": *id == me, "voted": voted,
                    "sending": q.votes.iter().any(|b| b.target == *id),
                    "result": p.result.map(|(y, n, at)| json!({ "yes": y, "no": n, "at": at })),
                })
            })
            .collect();
        if let Some(a) = v["arbiters"].as_array_mut() {
            for x in a {
                let nick = x["id"]
                    .as_str()
                    .and_then(|i| hex32(i).ok())
                    .and_then(|i| h.nick_of(&i));
                x["nick"] = json!(nick);
            }
        }
        v["queued"] = json!({ "binding": q.bind.is_some(), "votes": q.votes.len() });
        v["note"] = json!(q.note);
        Ok(v)
    }

    pub(crate) fn elect_display(&self, a: &mut ElectAction) -> R<String> {
        let f = self
            .forum()
            .ok_or("start zbondd with --node to take part in arbiter elections")?;
        let me = self.me_party_id();
        let secret = rep_secret(&self.home.lock().unwrap().me);
        match a {
            ElectAction::Bind { seen } => {
                let (todo, key) = f.with(|c| {
                    (
                        ge::zk_unbound(&c.g, &c.st, &me),
                        c.st.zkrep.keys.contains_key(&me),
                    )
                })?;
                if todo.is_empty() && key {
                    return Err(
                        "nothing to bind: every completed deal of yours is already bound".into(),
                    );
                }
                *seen = todo.clone();
                Ok(format!(
                    "BIND MY DEALS TO MY REPUTATION KEY (zero-knowledge reputation)\n  completed deals not yet bound  {}\n  posts  {}one RepBind per deal, signed by my ID\n  later  a vote of mine proves its weight from these deals without showing my ID or which deals\n  note   a vote counts only the deals bound before it opened\n  no money moves",
                    todo.len(),
                    if key { "" } else { "RepKey (once), then " }
                ))
            }
            ElectAction::Stand => {
                let (rep, need, window, cold) = f.with(|c| -> R<(u64, u64, u64, bool)> {
                    let e = elect_cfg(&c.g)?;
                    if ge::arbiter_of(&c.g, &c.st, &me).is_some() {
                        return Err("you are already an arbiter".into());
                    }
                    Ok((
                        ge::deal_rep_min(&c.st, &me, c.height(), e.min_zat),
                        e.deals,
                        e.window,
                        ge::cold_open(&c.g, &c.st, &e, c.height() + 1),
                    ))
                })??;
                if cold {
                    return Ok(
                        "BECOME AN ARBITER (cold start: nobody can vote yet)\n  posts  ArbStand with my key address, signed by my ID\n  then   I serve from the next block, without a vote; I can be drawn to judge disputes of sealed deals\n  note   parties see a warning when my stake does not cover their deal\n  no money moves".into(),
                    );
                }
                if rep < need {
                    return Err(format!(
                        "you have completed deals with {rep} different people; standing needs {need}"
                    ));
                }
                Ok(format!(
                    "STAND AS AN ARBITER\n  my deal reputation  {rep} counterparties (needed {need})\n  posts  ArbStand with my key address, signed by my ID\n  then   people with completed deals vote in secret for {window} blocks; if elected you can be drawn to judge disputes of sealed deals\n  no money moves"
                ))
            }
            ElectAction::Recall { arbiter } => {
                let t = *arbiter;
                let (rep, need, window) = f.with(|c| -> R<(u64, u64, u64)> {
                    let e = elect_cfg(&c.g)?;
                    ge::arbiter_of(&c.g, &c.st, &t).ok_or("this ID is not a serving arbiter")?;
                    let r = c.st.arbs.get(&t);
                    if r.is_some_and(|r| r.recalled.is_some()) {
                        return Err("this arbiter is already removed".into());
                    }
                    if r.and_then(|r| r.poll.as_ref())
                        .is_some_and(|p| p.result.is_none() && c.height() < p.h + 2 * e.window)
                    {
                        return Err("a vote about this arbiter is already open".into());
                    }
                    if t == me || ge::dealt_with(&c.st, None, &[t]).contains(&me) {
                        return Err(
                            "you dealt with this arbiter (or are it): conflict of interest".into(),
                        );
                    }
                    Ok((
                        ge::deal_rep_min(&c.st, &me, c.height(), e.min_zat),
                        e.deals,
                        e.window,
                    ))
                })??;
                if rep < need {
                    return Err(format!(
                        "you have completed deals with {rep} different people; calling a vote needs {need}"
                    ));
                }
                let nick = self.home.lock().unwrap().nick_of(&t);
                Ok(format!(
                    "CALL A VOTE TO REMOVE AN ARBITER\n  arbiter  {}{}\n  posts    ArbRecall signed by my ID: everyone sees who called the vote; the ballots stay secret\n  then     people with completed deals vote in secret for {window} blocks; if it passes the arbiter takes no new case\n  no money moves",
                    nick.map(|n| format!("@{n} ")).unwrap_or_default(),
                    hex::encode(t)
                ))
            }
            ElectAction::Vote { target, choice } => {
                choice_of(*choice)?;
                let t = *target;
                let (w, n, kind) = f.with(|c| -> R<(u64, u64, u64)> {
                    let body = ge::zk_vote_body(&c.g, &c.st, &me, &secret, &t, choice_of(*choice)?)
                        .map_err(|e| format!("you cannot vote on this ID: {}", code(e)))?;
                    let kind =
                        c.st.arbs
                            .get(&t)
                            .and_then(|r| r.poll.as_ref())
                            .map_or(0, |p| p.kind);
                    match body {
                        EscBody::ArbVoteZk { wsum, slots, .. } => {
                            Ok((wsum.min(40_000) / 100, slots, kind))
                        }
                        _ => Err("not a zero-knowledge ballot".into()),
                    }
                })??;
                let nick = self.home.lock().unwrap().nick_of(&t);
                Ok(format!(
                    "SECRET VOTE ON AN ARBITER\n  {}  {}{}\n  my choice  {}\n  my weight  {}.{} points from {n} of my deals (proved in zero knowledge)\n  sent by    a throwaway ID made for this vote only: the chain sees neither my ID nor which deals\n  no money moves",
                    if kind == 0 { "candidate" } else { "recall of" },
                    nick.map(|n| format!("@{n} ")).unwrap_or_default(),
                    hex::encode(t),
                    choice_name(*choice),
                    w / 10,
                    w % 10
                ))
            }
        }
    }

    pub(crate) fn elect_execute(&self, a: &ElectAction) -> R<String> {
        let f = self
            .forum()
            .ok_or("start zbondd with --node to take part in arbiter elections")?;
        let me = self.me_party_id();
        match a {
            ElectAction::Bind { seen } => {
                let now = f.with(|c| ge::zk_unbound(&c.g, &c.st, &me))?;
                if now != *seen {
                    return Err(
                        "your completed deals changed after the window showed them — request again"
                            .into(),
                    );
                }
                self.elect.lock().unwrap().bind = Some(Default::default());
                self.elect_pump();
                Ok(format!("binding {} deals to my reputation key", seen.len()))
            }
            ElectAction::Stand => {
                let h = self.home.lock().unwrap();
                let p = h.me.public();
                let body = EscBody::ArbStand {
                    ek: p.ek.clone(),
                    x_pk: p.x_pk,
                };
                let cid = f.chain_id()?;
                let env = sign_envelope(&h.me, &cid, body.typ(), body.to_value());
                let id = f.submit(&env, &cid)?;
                Ok(format!("ArbStand posted (msg {})", &hex::encode(id)[..16]))
            }
            ElectAction::Recall { arbiter } => {
                let h = self.home.lock().unwrap();
                let body = EscBody::ArbRecall { arbiter: *arbiter };
                let cid = f.chain_id()?;
                let env = sign_envelope(&h.me, &cid, body.typ(), body.to_value());
                let id = f.submit(&env, &cid)?;
                Ok(format!("ArbRecall posted (msg {})", &hex::encode(id)[..16]))
            }
            ElectAction::Vote { target, choice } => {
                let secret = rep_secret(&self.home.lock().unwrap().me);
                let t = *target;
                let b = f.with(|c| -> R<Ballot> {
                    let p =
                        c.st.arbs
                            .get(&t)
                            .and_then(|r| r.poll.as_ref())
                            .ok_or("no vote about this ID")?;
                    let seed = anon_seed(&secret, &p.id(&t));
                    let body = ge::zk_vote_body(&c.g, &c.st, &me, &secret, &t, choice_of(*choice)?)
                        .map_err(|e| format!("you cannot vote on this ID: {}", code(e)))?;
                    let EscBody::ArbVoteZk { nu, .. } = &body else {
                        return Err("not a zero-knowledge ballot".into());
                    };
                    let anon = Party::from_seed(&seed);
                    Ok(Ballot {
                        seed,
                        target: t,
                        nu: *nu,
                        env: sign_envelope(&anon, &c.cid, body.typ(), body.to_value()),
                        reg: None,
                        sent: None,
                        at: None,
                    })
                })??;
                let mut q = self.elect.lock().unwrap();
                q.votes.retain(|x| x.seed != b.seed); // a new choice replaces a queued one of the same poll
                q.votes.push(b);
                drop(q);
                self.elect_pump();
                Ok("secret ballot queued: a throwaway ID registers, then submits it".into())
            }
        }
    }

    /// Posts what [`Queue`] still holds once the own replay shows the step it depends on. Called on every sync.
    pub(crate) fn elect_pump(&self) {
        let Some(f) = self.forum() else { return };
        let busy = {
            let q = self.elect.lock().unwrap();
            q.bind.is_some() || !q.votes.is_empty()
        };
        if !busy {
            return;
        }
        if let Err(e) = self.elect_pump_inner(f) {
            self.elect.lock().unwrap().note = Some(e);
        }
    }

    fn elect_pump_inner(&self, f: &crate::forum_chain::Forum) -> R<()> {
        let me = self.me_party_id();
        let secret = rep_secret(&self.home.lock().unwrap().me);
        let cid = f.chain_id()?;
        let due = |t: Option<&Instant>| t.is_none_or(|t| t.elapsed() > RETRY);
        // ballots: IdRegister of the throwaway ID, then the ballot once the replay has it
        let votes = std::mem::take(&mut self.elect.lock().unwrap().votes);
        let mut keep = vec![];
        let mut err = None;
        for mut b in votes {
            let anon = Party::from_seed(&b.seed);
            let seen = f.with(|c| {
                let p = c.st.arbs.get(&b.target).and_then(|r| r.poll.as_ref());
                let w = elect_cfg(&c.g).map_or(0, |e| e.window);
                let voted = p.is_some_and(|p| p.voters.contains_key(&b.nu));
                let closed = p.is_none_or(|p| c.height() + 1 >= p.h + w);
                let end = p.map_or(0, |p| p.h + w);
                (
                    c.st.ids.contains_key(&anon.id()),
                    voted || closed,
                    c.height(),
                    end,
                )
            });
            let jitter = self.elect.lock().unwrap().jitter;
            // a new random block for each step: the IdRegister, then (once it is in) the ballot
            let seen = seen.map(|(reg, done, h, end)| {
                let at = *b.at.get_or_insert_with(|| draw_block(h, end, jitter));
                (reg, done, h >= at)
            });
            let r = match seen {
                Err(e) => Err(e),
                Ok((_, true, _)) => {
                    self.elect.lock().unwrap().note =
                        Some("your secret ballot is on chain (or its vote has closed)".into());
                    continue;
                }
                Ok((false, _, true)) if due(b.reg.as_ref()) => {
                    b.reg = Some(Instant::now());
                    b.at = None; // the ballot draws its own block once the ID is in
                    f.submit(&crate::forum_chain::id_register(&anon, &cid), &cid)
                        .map(drop)
                }
                Ok((true, _, true)) if due(b.sent.as_ref()) => {
                    b.sent = Some(Instant::now());
                    f.submit(&b.env, &cid).map(drop)
                }
                Ok(_) => Ok(()),
            };
            if let Err(e) = r {
                err = Some(format!("secret ballot: {e}"));
            }
            keep.push(b);
        }
        self.elect.lock().unwrap().votes.extend(keep);
        if let Some(e) = err {
            return Err(e);
        }
        // binds: the key first, then one RepBind per completed deal
        let Some(mut sent) = self.elect.lock().unwrap().bind.clone() else {
            return Ok(());
        };
        let h = self.home.lock().unwrap();
        let (key, todo) = f.with(|c| {
            (
                c.st.zkrep.keys.contains_key(&me),
                ge::zk_unbound(&c.g, &c.st, &me),
            )
        })?;
        if !key {
            if due(sent.get(&[0; 32])) {
                let body = ge::zk_key_body(&secret);
                f.submit(
                    &sign_envelope(&h.me, &cid, body.typ(), body.to_value()),
                    &cid,
                )?;
                sent.insert([0; 32], Instant::now());
            }
        } else if todo.is_empty() {
            drop(h);
            let mut q = self.elect.lock().unwrap();
            q.bind = None;
            q.note = Some("all your completed deals are bound to your reputation key".into());
            return Ok(());
        } else {
            for e in todo {
                if !due(sent.get(&e)) {
                    continue;
                }
                let body = f
                    .with(|c| ge::zk_bind_body(&c.g, &c.st, &me, &secret, &e))?
                    .map_err(|x| format!("bind: {}", code(x)))?;
                f.submit(
                    &sign_envelope(&h.me, &cid, body.typ(), body.to_value()),
                    &cid,
                )?;
                sent.insert(e, Instant::now());
            }
        }
        drop(h);
        self.elect.lock().unwrap().bind = Some(sent);
        Ok(())
    }
}

pub(crate) fn target_arg(b: &Value) -> R<[u8; 32]> {
    hex32(
        b.get("target")
            .and_then(Value::as_str)
            .ok_or("missing target")?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ballot_blocks_are_random_and_inside_the_window() {
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..400 {
            let b = draw_block(100, 140, 20);
            assert!((101..=120).contains(&b), "{b}");
            seen.insert(b);
        }
        assert!(seen.len() > 10, "spread over the span: {seen:?}");
        // near the end of the window: never later than 3 blocks before it
        for _ in 0..100 {
            assert!(draw_block(130, 140, 20) <= 137);
        }
        // no room left, or no jitter: go now
        assert_eq!(draw_block(138, 140, 20), 138);
        assert_eq!(draw_block(100, 140, 0), 100);
    }

    #[test]
    fn member_secret_is_stable_and_personal() {
        let a = Party::from_seed(&[1; 32]);
        let b = Party::from_seed(&[2; 32]);
        assert_eq!(rep_secret(&a), rep_secret(&a));
        assert_ne!(rep_secret(&a), rep_secret(&b));
        let (p1, p2) = ([7; 32], [8; 32]);
        let s = rep_secret(&a);
        assert_ne!(anon_seed(&s, &p1), anon_seed(&s, &p2));
        assert_ne!(Party::from_seed(&anon_seed(&s, &p1)).id(), a.id());
    }
}
