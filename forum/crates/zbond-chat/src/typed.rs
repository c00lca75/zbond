//! Deal terms (DC-1 §9), the directory of signed profiles (§11) and the verifiable deal history (§10)
//! on top of [`Home`]. Every result is computed from local data and the relay; nothing is trusted from a UI.

use std::collections::{BTreeMap, BTreeSet};

use zbond_deal_chat::error::E_DC_PROFILE;
use zbond_deal_chat::profile::{profile_sign, profile_verify, Claimed, Profile};
use zbond_deal_chat::typed::{
    accept_encode, anchor_summary, parse_rep_part, rep_card, terms_hash, terms_state, verify_card,
    CardReport, Terms, TermsInput, TermsState,
};
use zbond_deal_chat::{DcError, SigKeys};

use crate::{chain_id, hex32, now, put_blob, Home, LogLine, KIND_REP, KIND_TERMS, R};

/// One record of the relay directory, verified.
#[derive(Clone, Debug)]
pub struct DirRecord {
    pub file: String,
    pub result: Result<Profile, (DcError, Claimed)>,
}

/// One anchored deal of my local history card.
#[derive(Clone, Debug)]
pub struct HistoryItem {
    pub deal: String,
    pub counterparty: String,
    pub my_role: String,
    pub k: u64,
    pub n0: u64,
    pub n1: u64,
    buyer: [u8; 32],
    seller: [u8; 32],
    anchor: Vec<u8>,
}

/// My verifiable deal history, from local co-signed anchors (§10).
#[derive(Clone, Debug, Default)]
pub struct History {
    pub items: Vec<HistoryItem>,
    pub deals: u64,
    pub counterparties: u64,
    /// Earliest message time in the anchored deals (0 if unknown).
    pub since: u64,
}

/// A card seen in a deal chat, with the direction it came from.
#[derive(Clone, Debug)]
pub struct SeenCard {
    pub d: u8,
    /// First message index of the card in that direction.
    pub first_i: u64,
    pub report: CardReport,
}

impl Home {
    fn typed_lines(&self, deal: &str, kind: u64) -> Vec<(LogLine, Vec<u8>)> {
        self.log(deal)
            .into_iter()
            .filter(|l| l.kind == kind)
            .filter_map(|l| Some((l.clone(), hex::decode(&l.raw).ok()?)))
            .collect()
    }

    /// The terms state of a deal (§9.1), with the per-message notes in log order.
    pub fn terms(&self, deal: &str) -> R<(TermsState, Vec<LogLine>)> {
        let d = self.deal(deal)?;
        let lines = self.typed_lines(&d.deal, KIND_TERMS);
        let inputs: Vec<TermsInput> = lines
            .iter()
            .map(|(l, b)| TermsInput {
                d: l.d,
                i: l.i,
                body: b,
            })
            .collect();
        let st = terms_state(&chain_id(), &hex32(&d.deal)?, &inputs);
        Ok((st, lines.into_iter().map(|x| x.0).collect()))
    }

    /// Proposes new terms (next revision) and accepts them in the same step (§9.2). Returns the terms hash.
    pub fn propose_terms(
        &self,
        deal: &str,
        amount_zat: u64,
        deadline: u64,
        description: &str,
    ) -> R<[u8; 32]> {
        let d = self.deal(deal)?;
        let (st, _) = self.terms(&d.deal)?;
        let (rev, prev) = st.next_rev();
        let deal32 = hex32(&d.deal)?;
        let t = Terms {
            deal32,
            rev,
            prev,
            amount_zat,
            deadline,
            description: description.to_string(),
        };
        let b = t.encode().map_err(|e| e.name().to_string())?;
        let hh = terms_hash(&chain_id(), &b);
        let mut s = self.session(&d.deal)?.ok_or("no session")?;
        self.send_in(&mut s, KIND_TERMS, &b)?;
        self.send_in(&mut s, KIND_TERMS, &accept_encode(&deal32, &hh))?;
        Ok(hh)
    }

    /// The next `(rev, prev)` a proposal would get now.
    pub fn next_terms_rev(&self, deal: &str) -> R<u64> {
        Ok(self.terms(deal)?.0.next_rev().0)
    }

    /// Accepts the current terms if their hash is still `expected` (WYSIWYS).
    pub fn accept_terms(&self, deal: &str, expected: &[u8; 32]) -> R<()> {
        let d = self.deal(deal)?;
        let (st, _) = self.terms(&d.deal)?;
        let Some((cur, ..)) = &st.current else {
            return Err("no current terms to accept".into());
        };
        if cur != expected {
            return Err("the terms changed after the window showed them — request again".into());
        }
        if st.accepted[d.my_role() as usize].is_some() {
            return Err("already accepted".into());
        }
        self.send(&d.deal, KIND_TERMS, &accept_encode(&hex32(&d.deal)?, cur))
    }

    /// MOCK chain: is a `DisputeOpen` finalized for this deal?
    pub fn dispute_open(&self, deal: &str) -> bool {
        crate::mock_disputes(&self.relay).contains_key(deal)
    }

    // ----------------------------------------------------------------------------------- directory (§11)

    /// Every record in the relay directory, each verified.
    ///
    /// А-59: a record is content-addressed, so bytes that do not hash to their name were swapped on the way (or by
    /// the relay) and are skipped this time, not shown as someone's invalid profile. Records that hash right are kept
    /// in memory, and the valid ones also in `dircache/` here: once read, a profile no longer depends on the relay, so a
    /// corrupted read cannot make a nick vanish, and junk is fetched once, not on every lookup. A record that hashes
    /// right but does not verify is still listed as invalid.
    pub fn directory(&self) -> Vec<DirRecord> {
        let cid = chain_id();
        let cache = self.dir.join("dircache");
        let out: Vec<DirRecord> = crate::list_names(&self.relay, "dir")
            .into_iter()
            .filter_map(|file| {
                let hit = self.dirs.lock().unwrap().get(&file).cloned();
                let v = match hit {
                    Some(v) => v,
                    None => {
                        let (b, keep) = match crate::read_relay(&cache.join(&file)) {
                            Some(b) => (b, false),
                            // one more try if the bytes came corrupted (a flaky or hostile hop)
                            None => (
                                (0..2).find_map(|_| crate::read_blob(&self.relay, "dir", &file))?,
                                true,
                            ),
                        };
                        let v = profile_verify(&cid, &b);
                        if keep && v.is_ok() {
                            let _ = crate::write_atomic(&cache.join(&file), &b);
                        }
                        let v = std::sync::Arc::new(v);
                        self.dirs.lock().unwrap().insert(file.clone(), v.clone());
                        v
                    }
                };
                Some(DirRecord {
                    file,
                    result: (*v).clone(),
                })
            })
            .collect();
        self.save_index();
        out
    }
    /// The current (newest `created_at`, then smallest file name) valid record per ID.
    pub fn current_profiles(&self) -> BTreeMap<[u8; 32], (Profile, String, usize)> {
        let mut by_id: BTreeMap<[u8; 32], (Profile, String, usize)> = BTreeMap::new();
        for r in self.directory() {
            if let Ok(p) = r.result {
                match by_id.get_mut(&p.id) {
                    Some(cur) => {
                        cur.2 += 1;
                        if p.created_at > cur.0.created_at
                            || (p.created_at == cur.0.created_at && r.file < cur.1)
                        {
                            cur.0 = p;
                            cur.1 = r.file;
                        }
                    }
                    None => {
                        by_id.insert(p.id, (p, r.file, 1));
                    }
                }
            }
        }
        by_id
    }

    /// The verified nick of an ID (current record), if any.
    ///
    /// А-55: the relay directory has no first-come rule (the chain name registry of `08` is not wired in yet), so
    /// anyone can publish a profile with a nick already in use. A nick claimed by several IDs is shown with the
    /// start of the ID, `bob~9770c8`: an impostor never looks the same as the person it copies, in the app or in the
    /// secure window. `~` is not allowed in a nick, so no one can register the long form itself.
    ///
    /// With the chain registry (А-55.3) a registered name is shown plain for its owner only; any other ID that
    /// claims it gets the long form even when it is the only profile with that nick.
    pub fn nick_of(&self, id: &[u8; 32]) -> Option<String> {
        let all = self.current_profiles();
        let nick = all.get(id)?.0.nick.clone();
        let reg = self.registered(&nick);
        let many = match reg {
            Some(owner) => owner != *id,
            None => all.values().filter(|(p, ..)| p.nick == nick).count() > 1,
        };
        Some(if many {
            format!("{nick}~{}", &hex::encode(id)[..6])
        } else {
            nick
        })
    }

    /// Other IDs whose current record claims `nick`.
    /// `nick~hex` (as [`Self::nick_of`] shows a shared nick) keeps only IDs starting with `hex`.
    pub fn nick_holders(&self, nick: &str) -> Vec<[u8; 32]> {
        let (nick, pre) = nick.split_once('~').unwrap_or((nick, ""));
        // А-55.3: a name in the chain registry has exactly one holder, its owner (long form: any claimant)
        if let (Some(owner), "") = (self.registered(nick), pre) {
            return vec![owner];
        }
        self.current_profiles()
            .into_values()
            .filter(|(p, ..)| p.nick == nick && hex::encode(p.id).starts_with(pre))
            .map(|(p, ..)| p.id)
            .collect()
    }

    /// Owner of `nick` in the chain registry, if a node gave one.
    pub fn registered(&self, nick: &str) -> Option<[u8; 32]> {
        self.registry.lock().unwrap().as_ref()?.get(nick).copied()
    }

    /// А-55 (trust on first use): among the holders of a shared nick, the one I already have a deal with.
    pub fn known_holder(&self, nick: &str) -> Option<[u8; 32]> {
        let peers: BTreeSet<String> = self.deals().into_iter().map(|d| d.peer).collect();
        let known: Vec<[u8; 32]> = self
            .nick_holders(nick)
            .into_iter()
            .filter(|id| peers.contains(&hex::encode(id)))
            .collect();
        match known.as_slice() {
            [one] => Some(*one),
            _ => None,
        }
    }

    /// Signs and publishes my profile record. Returns the file name.
    pub fn publish_profile(&self, nick: &str) -> R<String> {
        let b = profile_sign(&chain_id(), &self.me, nick, now()).map_err(|e| {
            if e.code == E_DC_PROFILE {
                "nick must be 3–32 characters: a–z, 0–9, _ ; starting with a letter".to_string()
            } else {
                e.name().to_string()
            }
        })?;
        // kept here too: a relay that lost it gets it again on the next sync (`republish_profile`, А-97)
        let _ = crate::write_atomic(&self.dir.join("profile.rec"), &b);
        put_blob(&self.relay, "dir", &b)
    }

    /// А-97: my last published profile record, published again when the relay no longer has any profile of mine
    /// (a wiped or replaced relay). The same signed bytes: same nick, same time, nothing new is said.
    pub(crate) fn republish_profile(&self) {
        let Ok(b) = std::fs::read(self.dir.join("profile.rec")) else {
            return;
        };
        if self.current_profiles().contains_key(&self.me.id()) {
            return;
        }
        let _ = put_blob(&self.relay, "dir", &b);
    }

    // ----------------------------------------------------------------------------------- deal history (§10)

    /// My local verifiable deal history: deals with a co-signed anchor.
    pub fn history(&self) -> R<History> {
        let me = self.me.id();
        let mut h = History::default();
        let mut cps = std::collections::BTreeSet::new();
        for d in self.deals() {
            let Some(s) = self.session(&d.deal)? else {
                continue;
            };
            let Some(a) = s.last_anchor_bytes() else {
                continue;
            };
            let Ok((_, k, n0, n1)) = anchor_summary(a) else {
                continue;
            };
            let peer = hex32(&d.peer)?;
            let (buyer, seller) = if d.role == "buyer" {
                (me, peer)
            } else {
                (peer, me)
            };
            if let Some(t) = self.log(&d.deal).iter().map(|l| l.time).min() {
                h.since = if h.since == 0 { t } else { h.since.min(t) };
            }
            cps.insert(peer);
            h.items.push(HistoryItem {
                deal: d.deal.clone(),
                counterparty: d.peer.clone(),
                my_role: d.role.clone(),
                k,
                n0,
                n1,
                buyer,
                seller,
                anchor: a.to_vec(),
            });
        }
        h.items.sort_by(|a, b| a.deal.cmp(&b.deal));
        h.deals = h.items.len() as u64;
        h.counterparties = cps.len() as u64;
        Ok(h)
    }

    /// Sends my history card into a deal chat, one `RepPart` per message. Returns the number of parts.
    pub fn present_history(&self, deal: &str) -> R<usize> {
        let d = self.deal(deal)?;
        let h = self.history()?;
        let items: Vec<_> = h
            .items
            .iter()
            .map(|i| (i.buyer, i.seller, i.anchor.clone()))
            .collect();
        let parts = rep_card(&self.me.id(), h.since, &items)
            .map_err(|_| "no co-signed anchors to present yet".to_string())?;
        let mut s = self.session(&d.deal)?.ok_or("no session")?;
        for p in &parts {
            self.send_in(&mut s, KIND_REP, p)?;
        }
        Ok(parts.len())
    }

    fn sig_keys(&self, id: &[u8; 32]) -> Option<SigKeys> {
        self.peer_public(id).ok().map(|p| p.sig)
    }

    /// Cards in a deal chat (both directions), each verified (§10.2) against keys from the relay.
    pub fn cards(&self, deal: &str) -> R<Vec<SeenCard>> {
        let d = self.deal(deal)?;
        let ids = [self.me.id(), hex32(&d.peer)?];
        let my = d.my_role();
        // (direction, card_id) → (first message index, raw parts)
        type Groups = BTreeMap<(u8, [u8; 32]), (u64, Vec<Vec<u8>>)>;
        let mut groups = Groups::new();
        for (l, b) in self.typed_lines(&d.deal, KIND_REP) {
            let key = parse_rep_part(&b).map(|p| p.card_id).unwrap_or([0xFF; 32]);
            let g = groups.entry((l.d, key)).or_insert((l.i, vec![]));
            g.0 = g.0.min(l.i);
            g.1.push(b);
        }
        let keys = |id: &[u8; 32]| self.sig_keys(id);
        let cid = chain_id();
        let mut out: Vec<SeenCard> = groups
            .into_iter()
            .map(|((dir, _), (first_i, parts))| {
                let presenter = if dir == my { ids[0] } else { ids[1] };
                let refs: Vec<&[u8]> = parts.iter().map(|p| p.as_slice()).collect();
                SeenCard {
                    d: dir,
                    first_i,
                    report: verify_card(&cid, &refs, &presenter, &keys),
                }
            })
            .collect();
        out.sort_by_key(|c| (c.d, c.first_i));
        Ok(out)
    }
}

/// `"12.5"` → 1 250 000 000 zatoshi; at most 8 decimals; no floats.
pub fn parse_zec(s: &str) -> R<u64> {
    let s = s.trim();
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let digits = |x: &str| x.bytes().all(|c| c.is_ascii_digit());
    if int.is_empty() && frac.is_empty()
        || !digits(int)
        || !digits(frac)
        || frac.len() > 8
        || int.len() > 8
    {
        return Err("amount: a ZEC number with at most 8 decimals, e.g. 12.5".into());
    }
    let i: u64 = if int.is_empty() {
        0
    } else {
        int.parse().map_err(|_| "amount")?
    };
    let f: u64 = format!("{frac:0<8}").parse().map_err(|_| "amount")?;
    let z = i
        .checked_mul(100_000_000)
        .and_then(|x| x.checked_add(f))
        .ok_or("amount too large")?;
    if z == 0 || z > zbond_deal_chat::typed::MAX_ZAT {
        return Err("amount must be between 0.00000001 and 21 000 000 ZEC".into());
    }
    Ok(z)
}

/// 1 250 000 000 → `"12.5"`.
pub fn fmt_zec(z: u64) -> String {
    let (i, f) = (z / 100_000_000, z % 100_000_000);
    if f == 0 {
        return i.to_string();
    }
    format!("{i}.{}", format!("{f:08}").trim_end_matches('0'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zec_amounts() {
        assert_eq!(parse_zec("12.5").unwrap(), 1_250_000_000);
        assert_eq!(parse_zec("0.00000001").unwrap(), 1);
        assert_eq!(parse_zec(".5").unwrap(), 50_000_000);
        assert_eq!(parse_zec("21000000").unwrap(), 2_100_000_000_000_000);
        for bad in [
            "",
            ".",
            "0",
            "1e3",
            "-1",
            "1.123456789",
            "21000000.00000001",
            "1,5",
            " 1 2",
            "NaN",
        ] {
            assert!(parse_zec(bad).is_err(), "{bad}");
        }
        assert_eq!(fmt_zec(1_250_000_000), "12.5");
        assert_eq!(fmt_zec(1), "0.00000001");
        assert_eq!(fmt_zec(300_000_000), "3");
    }
}
