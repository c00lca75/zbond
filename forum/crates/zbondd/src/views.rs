//! Read-only views and request parsing for DC-1 v0.2 features (terms, directory, deal history).
//! Everything shown is computed here from local data and the relay; the UI only renders it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use zbond_chat::{fmt_zec, hex32, parse_zec, role_name, Home, KIND_REP, R};
use zbond_deal_chat::error::*;
use zbond_deal_chat::typed::{parse_rep_part, TermsNote};

use crate::{safe_text, words, Action, Daemon};

/// `YYYY-MM-DD` (UTC) of a Unix time, without a date library (Howard Hinnant's civil-from-days).
pub fn utc_date(t: u64) -> String {
    let z = (t / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Minimal `%XX` decoding of a query value (`+` is a space). Invalid sequences are kept literally.
pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let hexv = |c: u8| (c as char).to_digit(16);
                match (hexv(b[i + 1]), hexv(b[i + 2])) {
                    (Some(x), Some(y)) => {
                        out.push((x * 16 + y) as u8);
                        i += 3;
                        continue;
                    }
                    _ => out.push(b'%'),
                }
            }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn reason(e: &DcError) -> &'static str {
    match e.code {
        E_DC_SIG => "signature does not verify (forged or altered)",
        E_DC_REP_PARTY => "the presenter is not a party to this anchor",
        E_DC_REP_DUP => "duplicate: this deal is already counted once",
        E_DC_REP_KEYS => "no verified public keys for a party (missing AddrCert)",
        E_DC_REP_CARD => "card incomplete, altered, or not from this counterparty",
        E_DC_PROFILE => "malformed record, invalid nick, or ID does not match the keys",
        E_DC_FORMAT => "malformed data",
        _ => "rejected",
    }
}

/// Per-message typed info for `/api/messages`: `(d, i)` → JSON.
pub(crate) fn typed_notes(h: &Home, deal: &str) -> R<BTreeMap<(u8, u64), Value>> {
    let mut out = BTreeMap::new();
    let (st, lines) = h.terms(deal)?;
    let deal32 = hex32(deal)?;
    for (l, note) in lines.iter().zip(&st.notes) {
        let v = match note {
            TermsNote::Revision { hash, current } => {
                let b = hex::decode(&l.raw).unwrap_or_default();
                match zbond_deal_chat::typed::parse_terms_msg(&deal32, &b) {
                    Ok(zbond_deal_chat::typed::TermsMsg::Terms(t)) => {
                        let (desc, hidden) = safe_text(&t.description);
                        json!({ "type": "terms", "rev": t.rev, "amount": fmt_zec(t.amount_zat), "deadline": t.deadline,
                                "deadline_utc": utc_date(t.deadline), "description": desc, "hidden": hidden,
                                "fp": words(hash), "current": current })
                    }
                    _ => json!({ "type": "invalid", "orphan": false }),
                }
            }
            TermsNote::Accept { hash, counts } => {
                json!({ "type": "accept", "fp": words(hash), "counts": counts })
            }
            TermsNote::Invalid { orphan } => json!({ "type": "invalid", "orphan": orphan }),
        };
        out.insert((l.d, l.i), v);
    }
    let cards = h.cards(deal)?;
    for l in h.log(deal).into_iter().filter(|l| l.kind == KIND_REP) {
        let b = hex::decode(&l.raw).unwrap_or_default();
        let (card, j, n) = match parse_rep_part(&b) {
            Ok(p) => (Some(p.card_id), p.j, p.n),
            Err(_) => (None, 0, 0),
        };
        let first = cards.iter().any(|c| c.d == l.d && c.first_i == l.i);
        out.insert(
            (l.d, l.i),
            json!({ "type": "rep", "card": card.map(|c| words(&c)), "j": j, "n": n, "first": first }),
        );
    }
    Ok(out)
}

impl Daemon {
    /// `/api/state?deal=`: terms, status steps, escrow, dispute, verified history cards.
    pub(crate) fn state(&self, deal: String) -> R<Value> {
        let h = self.home.lock().unwrap();
        let d = h.deal(&deal)?;
        let my = d.my_role();
        let sess = h.session(&d.deal)?;
        let (st, _) = h.terms(&d.deal)?;
        let profiles = h.current_profiles();
        let nick = |id: &[u8; 32]| profiles.get(id).map(|x| x.0.nick.clone());
        let peer = hex32(&d.peer)?;
        let current = st.current.as_ref().map(|(hh, t, by, _)| {
            let (desc, hidden) = safe_text(&t.description);
            json!({ "hash": hex::encode(hh), "fp": words(hh), "rev": t.rev, "amount": fmt_zec(t.amount_zat),
                    "amount_zat": t.amount_zat, "deadline": t.deadline, "deadline_utc": utc_date(t.deadline),
                    "description": desc, "hidden": hidden, "proposer": role_name(*by), "mine": *by == my })
        });
        let acc = |r: usize| st.current.is_some() && st.accepted[r].is_some();
        let anchor = sess.as_ref().and_then(|s| s.last_anchor());
        let covers = match (&anchor, st.accepted) {
            (Some(a), [Some(i0), Some(i1)]) => a.n0 > i0 && a.n1 > i1,
            _ => false,
        };
        let dispute = crate::dispute_open(&h, &d.deal);
        let step = |key: &str, label: &str, state: &str, detail: String| json!({ "key": key, "label": label, "state": state, "detail": detail });
        let proposed = st.current.is_some() || !st.conflict.is_empty();
        let both = st.both_accepted();
        let anchored = anchor.is_some();
        let mut steps = vec![
            step(
                "created",
                "Created",
                "done",
                format!("you are the {}", d.role),
            ),
            step(
                "proposed",
                "Terms proposed",
                if !st.conflict.is_empty() {
                    "alert"
                } else if proposed {
                    "done"
                } else if sess.is_some() {
                    "current"
                } else {
                    "todo"
                },
                if !st.conflict.is_empty() {
                    format!(
                        "conflict: {} proposals of revision {} — propose again",
                        st.conflict.len(),
                        st.max_rev
                    )
                } else if let Some((_, t, by, _)) = &st.current {
                    format!("revision {} by the {}", t.rev, role_name(*by))
                } else {
                    "no terms yet".into()
                },
            ),
            step(
                "accepted",
                "Terms accepted by both",
                if both {
                    "done"
                } else if st.current.is_some() {
                    "current"
                } else {
                    "todo"
                },
                format!(
                    "buyer {} · seller {}",
                    if acc(0) { "accepted" } else { "pending" },
                    if acc(1) { "accepted" } else { "pending" }
                ),
            ),
            step(
                "anchored",
                "Chat record anchored (optional)",
                if anchored {
                    "done"
                } else if both {
                    "current"
                } else {
                    "todo"
                },
                match &anchor {
                    Some(a) => format!(
                        "co-signed anchor #{} · {}",
                        a.k,
                        if covers {
                            "covers both acceptances"
                        } else {
                            "does not cover the latest acceptance"
                        }
                    ),
                    None => "both sides co-sign one hash of the whole chat".into(),
                },
            ),
        ];
        if dispute {
            steps.push(step(
                "dispute",
                "Dispute",
                "alert",
                "DisputeOpen finalized (mock chain)".into(),
            ));
        }
        let cards: Vec<Value> = h
            .cards(&d.deal)?
            .into_iter()
            .map(|c| {
                let r = &c.report;
                let items: Vec<Value> = r
                    .items
                    .iter()
                    .map(|i| {
                        let cp = if i.buyer == r.presenter { i.seller } else { i.buyer };
                        json!({ "deal": hex::encode(i.deal32), "counterparty": hex::encode(cp), "counterparty_nick": nick(&cp),
                                "k": i.k, "n0": i.n[0], "n1": i.n[1], "ok": i.error.is_none(),
                                "code": i.error.map(|e| e.name()), "reason": i.error.as_ref().map(reason) })
                    })
                    .collect();
                json!({ "from": if c.d == my { "me" } else { "peer" }, "d": c.d, "first_i": c.first_i,
                        "card": words(&r.card_id), "n": r.n, "have": r.have,
                        "error": r.error.as_ref().map(reason), "deals": r.deals, "counterparties": r.counterparties,
                        "since": r.since, "since_utc": utc_date(r.since), "items": items })
            })
            .collect();
        let peer_records = profiles.get(&peer).map(|x| x.2).unwrap_or(0);
        Ok(json!({
            "deal": d.deal, "role": d.role, "peer": d.peer, "peer_nick": nick(&peer), "peer_records": peer_records,
            // a deal added from an invitation has no title of its own: what the terms describe (as in /api/deals)
            "title": safe_text(if d.title.trim().is_empty() {
                st.current.as_ref().map(|c| c.1.description.as_str()).unwrap_or("")
            } else {
                &d.title
            }).0, "session": sess.is_some(),
            "terms": { "current": current, "conflict": st.conflict.iter().map(|x| words(x)).collect::<Vec<_>>(),
                       "max_rev": st.max_rev, "accepted": { "buyer": acc(0), "seller": acc(1) }, "me_accepted": acc(my as usize) },
            "steps": steps,
            "anchor": anchor.map(|a| json!({ "k": a.k, "n0": a.n0, "n1": a.n1, "covers_accepts": covers })),
            "dispute": dispute,
            "escrow": if cfg!(feature = "zcash") { "see /api/escrow" } else { crate::ESCROW_OFF },
            "cards": cards,
        }))
    }

    /// `/api/profile`: my directory status and my local verifiable deal history.
    pub(crate) fn profile(&self) -> R<Value> {
        // before the home lock: it reads my profile under that lock itself
        let chain_name = self.name_state().map(|s| match s {
            crate::names::NameState::Mine(n) => json!({ "state": "mine", "name": n }),
            crate::names::NameState::TakenBy(o) => {
                json!({ "state": "taken", "owner": hex::encode(o) })
            }
            crate::names::NameState::Pending(n) => json!({ "state": "pending", "note": n }),
        });
        let h = self.home.lock().unwrap();
        let me = h.me.id();
        let profiles = h.current_profiles();
        let mine = profiles.get(&me);
        let conflict: Vec<String> = match mine {
            Some((p, ..)) => profiles
                .values()
                .filter(|(q, ..)| q.nick == p.nick && q.id != me)
                .map(|(q, ..)| hex::encode(q.id))
                .collect(),
            None => vec![],
        };
        let hist = h.history()?;
        let items: Vec<Value> = hist
            .items
            .iter()
            .map(|i| {
                let cp = hex32(&i.counterparty).ok();
                json!({ "deal": i.deal, "counterparty": i.counterparty,
                        "counterparty_nick": cp.and_then(|c| profiles.get(&c)).map(|x| x.0.nick.clone()),
                        "my_role": i.my_role, "k": i.k, "n0": i.n0, "n1": i.n1,
                        "title": h.deal(&i.deal).map(|d| safe_text(&d.title).0).unwrap_or_default() })
            })
            .collect();
        Ok(json!({
            "id": hex::encode(me),
            // public keys only (identity and KEM address): a demo chain registers an arbiter from them (А-60.1)
            "keys": { "ed_pk": hex::encode(h.me.public().sig.ed_pk), "mldsa_pk": hex::encode(&h.me.public().sig.mldsa_pk),
                      "ek": hex::encode(&h.me.public().ek), "x_pk": hex::encode(h.me.public().x_pk) },
            "profile": mine.map(|(p, _, n)| json!({ "nick": p.nick, "created_at": p.created_at, "created_utc": utc_date(p.created_at), "records": n })),
            "conflict": conflict,
            "chain_name": chain_name,
            "history": { "deals": hist.deals, "counterparties": hist.counterparties, "since": hist.since,
                         "since_utc": if hist.since > 0 { utc_date(hist.since) } else { String::new() }, "items": items },
        }))
    }

    /// `/api/search?q=`: nick prefix or hex ID (full or ≥ 8 hex chars). Every record is verified first.
    pub(crate) fn search(&self, q: &str) -> R<Value> {
        self.refresh_registry();
        let q = q.trim().trim_start_matches('@').to_lowercase();
        if q.len() > 64 {
            return Err("query too long".into());
        }
        let h = self.home.lock().unwrap();
        let me = h.me.id();
        let is_hex = q.len() >= 8 && q.bytes().all(|c| c.is_ascii_hexdigit());
        let matches = |nick: Option<&str>, id: Option<&[u8; 32]>| {
            q.is_empty()
                || nick.is_some_and(|n| n.starts_with(&q))
                || (is_hex && id.is_some_and(|i| hex::encode(i).starts_with(&q)))
        };
        let dir = h.directory();
        let current = h.current_profiles();
        let mut holders: BTreeMap<String, BTreeSet<[u8; 32]>> = BTreeMap::new();
        for (p, ..) in current.values() {
            holders.entry(p.nick.clone()).or_default().insert(p.id);
        }
        let mut results = vec![];
        for (p, file, n) in current.values() {
            if !matches(Some(&p.nick), Some(&p.id)) {
                continue;
            }
            let others: Vec<String> = holders[&p.nick]
                .iter()
                .filter(|x| **x != p.id)
                .map(hex::encode)
                .collect();
            let deals = h
                .deals()
                .iter()
                .filter(|d| d.peer == hex::encode(p.id))
                .count();
            results.push(json!({ "nick": p.nick, "id": hex::encode(p.id), "created_at": p.created_at,
                                 "created_utc": utc_date(p.created_at), "me": p.id == me, "conflict": others,
                                 // chat-key fingerprint (same words as the trusted window): compare out of band
                                 "fp": words(&p.id),
                                 "superseded": n - 1, "file": file, "deals_with": deals }));
        }
        results.sort_by(|a, b| {
            a["nick"]
                .as_str()
                .cmp(&b["nick"].as_str())
                .then(a["id"].as_str().cmp(&b["id"].as_str()))
        });
        let mut invalid = vec![];
        let mut unreadable = vec![];
        for r in &dir {
            if let Err((e, c)) = &r.result {
                if c.nick.is_none() && c.id.is_none() {
                    unreadable.push(r.file.clone());
                } else if matches(c.nick.as_deref(), c.id.as_ref()) {
                    invalid.push(json!({ "file": r.file, "code": e.name(), "reason": reason(e),
                                         "nick": c.nick.as_ref().map(|n| safe_text(n).0), "id": c.id.map(hex::encode) }));
                }
            }
        }
        let unreadable_n = unreadable.len();
        unreadable.truncate(20); // junk anyone may plant (А-59): a count, not a page of names
        Ok(
            json!({ "query": q, "id_search": is_hex, "results": results, "invalid": invalid, "unreadable": unreadable, "unreadable_n": unreadable_n,
                   "total_records": dir.len() }),
        )
    }

    pub(crate) fn req_terms(&self, b: &Value) -> R<Value> {
        let deal = b
            .get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?;
        let amount_zat = parse_zec(
            b.get("amount")
                .and_then(Value::as_str)
                .ok_or("missing amount")?,
        )?;
        let deadline = b
            .get("deadline")
            .and_then(Value::as_u64)
            .ok_or("missing deadline (unix seconds)")?;
        let description = b
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if description.len() > zbond_deal_chat::typed::MAX_DESCRIPTION {
            return Err("description: at most 1000 bytes".into());
        }
        let d = self.home.lock().unwrap().deal(deal)?;
        self.enqueue(Action::Terms {
            deal: d.deal,
            amount_zat,
            deadline,
            description,
            seen: None,
        })
    }

    pub(crate) fn req_accept(&self, b: &Value) -> R<Value> {
        let deal = b
            .get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?;
        let hash = hex32(
            b.get("terms_hash")
                .and_then(Value::as_str)
                .ok_or("missing terms_hash")?,
        )?;
        let d = self.home.lock().unwrap().deal(deal)?;
        // А-58.5: no window. Accepting is a signed chat statement like any message; nothing binds money until
        // the safe is created or joined, and those windows show the item, price and deadline again.
        let mut a = Action::Accept { deal: d.deal, hash };
        self.display(&mut a)?;
        let done = self.execute(&a)?;
        Ok(json!({ "done": done }))
    }

    /// `POST /api/start {nick | peer, title, amount, days?}`: the simple path (buyer), one approval.
    /// A person named either by a 64-hex ID (`id_key`) or by a nick (`nick_key`).
    pub(crate) fn who(
        &self,
        b: &Value,
        id_key: &str,
        nick_key: &str,
        missing: &str,
    ) -> R<[u8; 32]> {
        if let Some(p) = b
            .get(id_key)
            .and_then(Value::as_str)
            .filter(|p| !p.trim().is_empty())
        {
            return hex32(p.trim());
        }
        let n = b
            .get(nick_key)
            .and_then(Value::as_str)
            .map(|n| n.trim().trim_start_matches('@').to_lowercase())
            .filter(|n| !n.is_empty())
            .ok_or_else(|| missing.to_string())?;
        self.refresh_registry();
        let h = self.home.lock().unwrap();
        match h.nick_holders(&n).as_slice() {
            [] => Err(format!("nobody is called @{n} yet")),
            [one] => Ok(*one),
            _ => h.known_holder(&n).ok_or_else(|| {
                format!("several people claim @{n}: ask for their ID, or type the name as shown with its ID, like @{n}~1a2b3c")
            }),
        }
    }

    pub(crate) fn req_start(&self, b: &Value) -> R<Value> {
        let peer = self.who(b, "peer", "nick", "who is the seller? (nick or ID)")?;
        let h = self.home.lock().unwrap();
        if peer == h.me.id() {
            return Err("that is you".into());
        }
        let title: String = b
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .chars()
            .take(200)
            .collect();
        if title.is_empty() {
            return Err("what are you buying?".into());
        }
        let amount_zat = parse_zec(
            b.get("amount")
                .and_then(Value::as_str)
                .ok_or("how much? (ZEC)")?,
        )?;
        if amount_zat == 0 {
            return Err("the price must be more than 0".into());
        }
        let days = b
            .get("days")
            .and_then(Value::as_u64)
            .unwrap_or(30)
            .clamp(1, 365);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_secs();
        drop(h);
        self.enqueue(Action::StartDeal {
            deal: crate::rand(),
            peer,
            title,
            amount_zat,
            deadline: now + days * 86_400,
        })
    }

    /// `GET /api/invitations`: deals other people opened with me that I have not added yet.
    pub(crate) fn invitations(&self) -> R<Value> {
        let h = self.home.lock().unwrap();
        Ok(Value::Array(
            h.invitations()
                .into_iter()
                .map(|(deal, buyer)| {
                    let nick = hex32(&buyer).ok().and_then(|b| h.nick_of(&b));
                    json!({ "deal": deal, "buyer": buyer, "nick": nick })
                })
                .collect(),
        ))
    }

    /// `POST /api/invitation/accept {deal}`.
    pub(crate) fn req_accept_invite(&self, b: &Value) -> R<Value> {
        let deal = b
            .get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?;
        let (d, peer) = {
            let h = self.home.lock().unwrap();
            // a request I was shown stays acceptable while its blob is being put back on the relay
            h.known_invitation(deal).ok_or("no such invitation")?
        };
        // А-58.6: no window. Accepting only adds the chat here (nothing signed about money, nothing agreed):
        // the price, the safe and the arbiter role each still need their own step.
        let mut a = Action::AcceptInvite {
            deal: hex32(&d)?,
            peer: hex32(&peer)?,
        };
        self.display(&mut a)?;
        let done = self.execute(&a)?;
        Ok(json!({ "done": done }))
    }

    /// `POST /api/invitation/decline {deal, block?}`: hide an invitation, optionally every one from that person.
    /// Local only — nothing is signed or sent, so no window (the buyer is not told).
    pub(crate) fn decline_invite(&self, b: &Value) -> R<Value> {
        let deal = b
            .get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?;
        let block = b.get("block").and_then(Value::as_bool).unwrap_or(false);
        let h = self.home.lock().unwrap();
        // the request may be gone from the relay for a moment (wiped, being put back): what this app verified counts
        let (d, peer) = h.known_invitation(deal).ok_or("no such invitation")?;
        h.decline_invitation(&d, block.then_some(peer.as_str()))?;
        Ok(json!({ "declined": d, "blocked": block.then_some(peer) }))
    }

    /// `GET /api/blocked`: people whose invitations I hide, with their verified nick when known.
    pub(crate) fn blocked(&self) -> R<Value> {
        let h = self.home.lock().unwrap();
        let v: Vec<Value> = h
            .blocked()
            .into_iter()
            .map(|id| {
                let nick = hex32(&id).ok().and_then(|b| h.nick_of(&b));
                json!({ "id": id, "nick": nick })
            })
            .collect();
        Ok(json!(v))
    }

    /// `POST /api/unblock {id}`: show their invitations again (local only, like blocking).
    pub(crate) fn unblock(&self, b: &Value) -> R<Value> {
        let id = b.get("id").and_then(Value::as_str).ok_or("missing id")?;
        hex32(id)?;
        self.home.lock().unwrap().unblock(id)?;
        Ok(json!({ "unblocked": id }))
    }

    pub(crate) fn req_profile(&self, b: &Value) -> R<Value> {
        let nick = b
            .get("nick")
            .and_then(Value::as_str)
            .ok_or("missing nick")?
            .trim()
            .trim_start_matches('@')
            .to_string();
        self.enqueue(Action::Profile { nick })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_decoding() {
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(1_766_188_800), "2025-12-20");
        assert_eq!(utc_date(951_782_400), "2000-02-29");
        assert_eq!(pct_decode("%40sat%5Fx+y"), "@sat_x y");
        assert_eq!(pct_decode("50%"), "50%");
        assert_eq!(pct_decode("%zz"), "%zz");
        assert_eq!(pct_decode("%é1"), "%é1");
    }
}
