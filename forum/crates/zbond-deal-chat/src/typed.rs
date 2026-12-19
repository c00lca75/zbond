//! Typed chat bodies (DC-1 v0.2): deal terms `Terms` / `AcceptTerms` (§9, `kind = 1`) and the
//! verifiable deal history card `RepPart` (§10, `kind = 5`).
//!
//! Both travel inside an open DC-1 session, so authorship, order and completeness come from the
//! session itself. Parsing never panics; every rule violation is reported, nothing is dropped silently.

use std::collections::{BTreeMap, BTreeSet};

use crate::cbor::{self, Value};
use crate::error::*;
use crate::keys::{HybridSig, Party, SigKeys};
use crate::prim::{blake3_32, h};
use crate::session::{anchor_msg, Head, ParsedAnchor};

/// `kind` of a `Terms` / `AcceptTerms` message (§4.2: "условия/дифф контракта").
pub const KIND_TERMS: u64 = 1;
/// `kind` of a `RepPart` message (§10).
pub const KIND_REP: u64 = 5;

pub const TERMS_TYPE: u64 = 1;
pub const ACCEPT_TYPE: u64 = 2;
/// `21·10^14` zatoshi = 21 M ZEC.
pub const MAX_ZAT: u64 = 2_100_000_000_000_000;
pub const MAX_DESCRIPTION: usize = 1000;
pub const MAX_REP_ITEMS: u64 = 64;

// ------------------------------------------------------------------------------------------- §9 terms

/// Deal terms, one revision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Terms {
    pub deal32: [u8; 32],
    pub rev: u64,
    pub prev: [u8; 32],
    pub amount_zat: u64,
    pub deadline: u64,
    pub description: String,
}

impl Terms {
    fn check(&self) -> Result<()> {
        if self.rev == 0
            || (self.rev == 1) != (self.prev == [0u8; 32])
            || self.amount_zat == 0
            || self.amount_zat > MAX_ZAT
            || self.description.len() > MAX_DESCRIPTION
        {
            return err(E_DC_TERMS);
        }
        Ok(())
    }

    /// Canonical body bytes. Fails with `E_DC_TERMS` on out-of-range fields.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        Ok(cbor::encode(&Value::umap(vec![
            (0, Value::Uint(TERMS_TYPE)),
            (1, Value::bytes(&self.deal32)),
            (2, Value::Uint(self.rev)),
            (3, Value::bytes(&self.prev)),
            (4, Value::Uint(self.amount_zat)),
            (5, Value::Uint(self.deadline)),
            (6, Value::Text(self.description.clone())),
        ])))
    }
}

/// `terms_hash = H("ZKF_DcTerms_v1", chain_id ‖ Terms)`.
pub fn terms_hash(chain_id: &[u8; 32], terms_bytes: &[u8]) -> [u8; 32] {
    h("ZKF_DcTerms_v1", &[chain_id, terms_bytes])
}

/// `AcceptTerms = canonical({0: 2, 1: deal32, 2: terms_hash})`.
pub fn accept_encode(deal32: &[u8; 32], terms_hash: &[u8; 32]) -> Vec<u8> {
    cbor::encode(&Value::umap(vec![
        (0, Value::Uint(ACCEPT_TYPE)),
        (1, Value::bytes(deal32)),
        (2, Value::bytes(terms_hash)),
    ]))
}

/// A parsed `kind = 1` body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermsMsg {
    Terms(Terms),
    Accept {
        deal32: [u8; 32],
        terms_hash: [u8; 32],
    },
}

/// Parses a `kind = 1` body for `deal32`; anything malformed or for another deal is `E_DC_TERMS`.
pub fn parse_terms_msg(deal32: &[u8; 32], body: &[u8]) -> Result<TermsMsg> {
    let bad = || DcError::new(E_DC_TERMS);
    let v = cbor::decode(body).map_err(|_| bad())?;
    let m = v.as_map().ok_or_else(bad)?;
    let ty = m
        .first()
        .and_then(|(k, v)| (k.as_uint() == Some(0)).then(|| v.as_uint()).flatten())
        .ok_or_else(bad)?;
    let out = match ty {
        TERMS_TYPE => {
            let f = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6], &[]).map_err(|_| bad())?;
            let t = Terms {
                deal32: f[&1].as_bytes_n::<32>().ok_or_else(bad)?,
                rev: f[&2].as_uint().ok_or_else(bad)?,
                prev: f[&3].as_bytes_n::<32>().ok_or_else(bad)?,
                amount_zat: f[&4].as_uint().ok_or_else(bad)?,
                deadline: f[&5].as_uint().ok_or_else(bad)?,
                description: match f[&6] {
                    Value::Text(s) => s.clone(),
                    _ => return Err(bad()),
                },
            };
            t.check()?;
            TermsMsg::Terms(t)
        }
        ACCEPT_TYPE => {
            let f = cbor::umap_fields(&v, &[0, 1, 2], &[]).map_err(|_| bad())?;
            TermsMsg::Accept {
                deal32: f[&1].as_bytes_n::<32>().ok_or_else(bad)?,
                terms_hash: f[&2].as_bytes_n::<32>().ok_or_else(bad)?,
            }
        }
        _ => return Err(bad()),
    };
    let d = match &out {
        TermsMsg::Terms(t) => t.deal32,
        TermsMsg::Accept { deal32, .. } => *deal32,
    };
    if d != *deal32 {
        return Err(bad());
    }
    Ok(out)
}

/// One `kind = 1` message as seen in the session: direction `d`, index `i`, body.
#[derive(Clone, Debug)]
pub struct TermsInput<'a> {
    pub d: u8,
    pub i: u64,
    pub body: &'a [u8],
}

/// Verdict for one `kind = 1` message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TermsNote {
    /// Valid revision with a complete chain; `current` if it is `T*`.
    Revision { hash: [u8; 32], current: bool },
    /// Valid accept; `counts` if it references the current hash.
    Accept { hash: [u8; 32], counts: bool },
    /// `E_DC_TERMS`: malformed, other deal, or orphan revision (no predecessor).
    Invalid { orphan: bool },
}

/// Deterministic terms state over the *set* of `kind = 1` messages (§9.1).
#[derive(Clone, Debug, Default)]
pub struct TermsState {
    /// `T*`: `(hash, terms, proposer direction, message index)`.
    pub current: Option<([u8; 32], Terms, u8, u64)>,
    /// Highest revision seen with a complete chain (0 = none).
    pub max_rev: u64,
    /// Hashes of revision `max_rev` when several (conflict), sorted.
    pub conflict: Vec<[u8; 32]>,
    /// `accepted[d]`: direction `d` sent `AcceptTerms(H(T*))`; the index of its first such message.
    pub accepted: [Option<u64>; 2],
    /// Per input message, same order as the input.
    pub notes: Vec<TermsNote>,
}

impl TermsState {
    pub fn both_accepted(&self) -> bool {
        self.current.is_some() && self.accepted[0].is_some() && self.accepted[1].is_some()
    }
    /// `(rev, prev)` for the next proposal (§9.2).
    pub fn next_rev(&self) -> (u64, [u8; 32]) {
        match (&self.current, self.conflict.first()) {
            (Some((hh, t, _, _)), _) => (t.rev + 1, *hh),
            (None, Some(hh)) => (self.max_rev + 1, *hh),
            (None, None) => (1, [0u8; 32]),
        }
    }
}

/// A revision as seen in the log: terms, direction, message index.
type Rev = (Terms, u8, u64);

pub fn terms_state(chain_id: &[u8; 32], deal32: &[u8; 32], msgs: &[TermsInput]) -> TermsState {
    let parsed: Vec<Option<TermsMsg>> = msgs
        .iter()
        .map(|m| parse_terms_msg(deal32, m.body).ok())
        .collect();
    // all well-formed revisions by hash
    let mut revs: BTreeMap<[u8; 32], Rev> = BTreeMap::new();
    for (m, p) in msgs.iter().zip(&parsed) {
        if let Some(TermsMsg::Terms(t)) = p {
            let hh = terms_hash(chain_id, m.body);
            revs.entry(hh).or_insert((t.clone(), m.d, m.i));
        }
    }
    // chain completeness: iterate by rev ascending
    let mut valid: BTreeSet<[u8; 32]> = BTreeSet::new();
    let mut by_rev: Vec<(&[u8; 32], &Rev)> = revs.iter().collect();
    by_rev.sort_by_key(|(hh, (t, _, _))| (t.rev, **hh));
    for (hh, (t, _, _)) in &by_rev {
        let ok = if t.rev == 1 {
            true
        } else {
            valid.contains(&t.prev)
                && revs
                    .get(&t.prev)
                    .is_some_and(|(p, _, _)| p.rev + 1 == t.rev)
        };
        if ok {
            valid.insert(**hh);
        }
    }
    let mut st = TermsState {
        max_rev: valid.iter().map(|hh| revs[hh].0.rev).max().unwrap_or(0),
        ..Default::default()
    };
    let top: Vec<[u8; 32]> = valid
        .iter()
        .filter(|hh| revs[*hh].0.rev == st.max_rev)
        .copied()
        .collect();
    if top.len() == 1 {
        let (t, d, i) = &revs[&top[0]];
        st.current = Some((top[0], t.clone(), *d, *i));
    } else if top.len() > 1 {
        st.conflict = top;
    }
    let cur = st.current.as_ref().map(|c| c.0);
    for (m, p) in msgs.iter().zip(&parsed) {
        let note = match p {
            None => TermsNote::Invalid { orphan: false },
            Some(TermsMsg::Terms(_)) => {
                let hh = terms_hash(chain_id, m.body);
                if valid.contains(&hh) {
                    TermsNote::Revision {
                        hash: hh,
                        current: Some(hh) == cur,
                    }
                } else {
                    TermsNote::Invalid { orphan: true }
                }
            }
            Some(TermsMsg::Accept { terms_hash: hh, .. }) => {
                let counts = Some(*hh) == cur && m.d < 2;
                if counts {
                    let slot = &mut st.accepted[m.d as usize];
                    *slot = Some(slot.map_or(m.i, |x| x.min(m.i)));
                }
                TermsNote::Accept { hash: *hh, counts }
            }
        };
        st.notes.push(note);
    }
    st
}

// ------------------------------------------------------------------------------------------- §10 deal history

/// `RepItem = canonical({0: ID_buyer, 1: ID_seller, 2: Anchor})`.
pub fn rep_item(buyer: &[u8; 32], seller: &[u8; 32], anchor: &[u8]) -> Vec<u8> {
    cbor::encode(&Value::umap(vec![
        (0, Value::bytes(buyer)),
        (1, Value::bytes(seller)),
        (2, Value::bytes(anchor)),
    ]))
}

/// `card_id = H("ZKF_DcRepCard_v1", presenter ‖ LE64(since) ‖ LE64(n) ‖ BLAKE3(item_0) ‖ …)`.
pub fn card_id(presenter: &[u8; 32], since: u64, items: &[Vec<u8>]) -> [u8; 32] {
    let n = (items.len() as u64).to_le_bytes();
    let s = since.to_le_bytes();
    let hs: Vec<[u8; 32]> = items.iter().map(|i| blake3_32(i)).collect();
    let mut parts: Vec<&[u8]> = vec![presenter, &s, &n];
    parts.extend(hs.iter().map(|x| x.as_slice()));
    h("ZKF_DcRepCard_v1", &parts)
}

/// Builds the `RepPart` bodies of a card. `items` are `(ID_buyer, ID_seller, Anchor)`; they are sorted by `deal32`.
pub fn rep_card(
    presenter: &[u8; 32],
    since: u64,
    items: &[([u8; 32], [u8; 32], Vec<u8>)],
) -> Result<Vec<Vec<u8>>> {
    if items.is_empty() || items.len() as u64 > MAX_REP_ITEMS {
        return err(E_DC_REP_CARD);
    }
    let mut keyed: Vec<([u8; 32], Vec<u8>)> = items
        .iter()
        .map(|(b, s, a)| Ok((ParsedAnchor::decode(a)?.deal32, rep_item(b, s, a))))
        .collect::<Result<_>>()?;
    keyed.sort();
    let enc: Vec<Vec<u8>> = keyed.into_iter().map(|(_, e)| e).collect();
    let id = card_id(presenter, since, &enc);
    let n = enc.len() as u64;
    Ok(enc
        .iter()
        .enumerate()
        .map(|(j, it)| {
            cbor::encode(&Value::umap(vec![
                (0, Value::Uint(1)),
                (1, Value::bytes(&id)),
                (2, Value::bytes(presenter)),
                (3, Value::Uint(since)),
                (4, Value::Uint(n)),
                (5, Value::Uint(j as u64)),
                (6, Value::bytes(it)),
            ]))
        })
        .collect())
}

/// A parsed `RepPart`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepPart {
    pub card_id: [u8; 32],
    pub presenter: [u8; 32],
    pub since: u64,
    pub n: u64,
    pub j: u64,
    pub item: Vec<u8>,
}

pub fn parse_rep_part(body: &[u8]) -> Result<RepPart> {
    let bad = || DcError::new(E_DC_REP_CARD);
    let v = cbor::decode(body).map_err(|_| bad())?;
    let f = cbor::umap_fields(&v, &[0, 1, 2, 3, 4, 5, 6], &[]).map_err(|_| bad())?;
    let p = RepPart {
        card_id: f[&1].as_bytes_n::<32>().ok_or_else(bad)?,
        presenter: f[&2].as_bytes_n::<32>().ok_or_else(bad)?,
        since: f[&3].as_uint().ok_or_else(bad)?,
        n: f[&4].as_uint().ok_or_else(bad)?,
        j: f[&5].as_uint().ok_or_else(bad)?,
        item: f[&6].as_bytes().ok_or_else(bad)?.to_vec(),
    };
    if f[&0].as_uint() != Some(1) || p.n == 0 || p.n > MAX_REP_ITEMS || p.j >= p.n {
        return Err(bad());
    }
    Ok(p)
}

/// Result for one item of a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemResult {
    pub j: u64,
    /// Fields as far as they could be read (zero if unreadable).
    pub deal32: [u8; 32],
    pub buyer: [u8; 32],
    pub seller: [u8; 32],
    pub k: u64,
    pub n: [u64; 2],
    /// `None` = verified and counted.
    pub error: Option<DcError>,
}

/// Outcome of §10.2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardReport {
    pub card_id: [u8; 32],
    pub presenter: [u8; 32],
    pub since: u64,
    pub n: u64,
    /// Parts present (distinct `j`).
    pub have: u64,
    /// Card-level failure (`E_DC_REP_CARD`); item results are then empty.
    pub error: Option<DcError>,
    pub items: Vec<ItemResult>,
    /// N: distinct verified deals.
    pub deals: u64,
    /// M: distinct verified counterparties.
    pub counterparties: u64,
}

/// Verifies a card (§10.2). `parts` — all `RepPart` bodies of one card from one direction;
/// `expected_presenter` — the session peer's ID; `keys(id)` — verified signing keys from `AddrCert`.
pub fn verify_card(
    chain_id: &[u8; 32],
    parts: &[&[u8]],
    expected_presenter: &[u8; 32],
    keys: &dyn Fn(&[u8; 32]) -> Option<SigKeys>,
) -> CardReport {
    let parsed: Vec<RepPart> = parts
        .iter()
        .filter_map(|b| parse_rep_part(b).ok())
        .collect();
    let mut rep = CardReport {
        card_id: [0; 32],
        presenter: [0; 32],
        since: 0,
        n: 0,
        have: 0,
        error: None,
        items: vec![],
        deals: 0,
        counterparties: 0,
    };
    let card_err = |mut r: CardReport| {
        r.error = Some(DcError::new(E_DC_REP_CARD));
        r
    };
    let Some(first) = parsed.first() else {
        return card_err(rep);
    };
    rep.card_id = first.card_id;
    rep.presenter = first.presenter;
    rep.since = first.since;
    rep.n = first.n;
    if parsed.len() != parts.len() {
        return card_err(rep);
    }
    let mut slots: BTreeMap<u64, &RepPart> = BTreeMap::new();
    for p in &parsed {
        if p.card_id != first.card_id
            || p.presenter != first.presenter
            || p.since != first.since
            || p.n != first.n
        {
            return card_err(rep);
        }
        match slots.get(&p.j) {
            Some(q) if q.item != p.item => return card_err(rep),
            _ => {
                slots.insert(p.j, p);
            }
        }
    }
    rep.have = slots.len() as u64;
    if rep.have != rep.n || first.presenter != *expected_presenter {
        return card_err(rep);
    }
    let items: Vec<Vec<u8>> = slots.values().map(|p| p.item.clone()).collect();
    if card_id(&first.presenter, first.since, &items) != first.card_id {
        return card_err(rep);
    }
    let presenter = first.presenter;
    let mut seen_deals: BTreeSet<[u8; 32]> = BTreeSet::new();
    let mut cps: BTreeSet<[u8; 32]> = BTreeSet::new();
    for (j, it) in items.iter().enumerate() {
        let mut r = ItemResult {
            j: j as u64,
            deal32: [0; 32],
            buyer: [0; 32],
            seller: [0; 32],
            k: 0,
            n: [0, 0],
            error: None,
        };
        r.error = check_item(chain_id, &presenter, it, &mut r, &seen_deals, keys).err();
        if r.error.is_none() {
            seen_deals.insert(r.deal32);
            cps.insert(if r.buyer == presenter {
                r.seller
            } else {
                r.buyer
            });
        }
        rep.items.push(r);
    }
    rep.deals = seen_deals.len() as u64;
    rep.counterparties = cps.len() as u64;
    rep
}

fn check_item(
    chain_id: &[u8; 32],
    presenter: &[u8; 32],
    item: &[u8],
    r: &mut ItemResult,
    seen: &BTreeSet<[u8; 32]>,
    keys: &dyn Fn(&[u8; 32]) -> Option<SigKeys>,
) -> Result<()> {
    let v = cbor::decode(item)?;
    let f = cbor::umap_fields(&v, &[0, 1, 2], &[])?;
    let fmt = || DcError::new(E_DC_FORMAT);
    r.buyer = f[&0].as_bytes_n::<32>().ok_or_else(fmt)?;
    r.seller = f[&1].as_bytes_n::<32>().ok_or_else(fmt)?;
    let a = ParsedAnchor::decode(f[&2].as_bytes().ok_or_else(fmt)?)?;
    r.deal32 = a.deal32;
    r.k = a.k;
    r.n = a.n;
    let (Some(sb), Some(ss)) = (&a.sigs[0], &a.sigs[1]) else {
        return err(E_DC_FORMAT);
    };
    if r.buyer == r.seller || (*presenter != r.buyer && *presenter != r.seller) {
        return err(E_DC_REP_PARTY);
    }
    let (Some(kb), Some(ks)) = (keys(&r.buyer), keys(&r.seller)) else {
        return err(E_DC_REP_KEYS);
    };
    if kb.id() != r.buyer || ks.id() != r.seller {
        return err(E_DC_REP_KEYS);
    }
    let m = anchor_msg(chain_id, &a.deal32, a.k, &a.head);
    if !kb.verify(&m, sb) || !ks.verify(&m, ss) {
        return err(E_DC_SIG);
    }
    if seen.contains(&a.deal32) {
        return err(E_DC_REP_DUP);
    }
    Ok(())
}

/// Reads `(deal32, k, n0, n1)` of a fully signed anchor (both signatures present; not verified).
pub fn anchor_summary(anchor: &[u8]) -> Result<([u8; 32], u64, u64, u64)> {
    let a = ParsedAnchor::decode(anchor)?;
    if a.sigs.iter().any(Option::is_none) {
        return err(E_DC_FORMAT);
    }
    Ok((a.deal32, a.k, a.n[0], a.n[1]))
}

/// Test-vector hook: a fully signed anchor over an arbitrary head (no session needed).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn signed_anchor_for_test(
    chain_id: &[u8; 32],
    deal32: &[u8; 32],
    k: u64,
    n: [u64; 2],
    head: &Head,
    buyer: &Party,
    seller: &Party,
) -> Vec<u8> {
    let m = anchor_msg(chain_id, deal32, k, head);
    let sigs: [Option<HybridSig>; 2] = [Some(buyer.sign(&m)), Some(seller.sign(&m))];
    ParsedAnchor {
        deal32: *deal32,
        k,
        n,
        head: *head,
        sigs,
    }
    .encode()
}

#[cfg(test)]
mod tests {
    use super::*;

    const C: [u8; 32] = [0xC1; 32];
    const D: [u8; 32] = [0xD1; 32];

    fn t(rev: u64, prev: [u8; 32], amt: u64) -> Vec<u8> {
        Terms {
            deal32: D,
            rev,
            prev,
            amount_zat: amt,
            deadline: 1_800_000_000,
            description: "x".into(),
        }
        .encode()
        .unwrap()
    }

    #[test]
    fn terms_state_rules() {
        let t1 = t(1, [0; 32], 100);
        let h1 = terms_hash(&C, &t1);
        let a1 = accept_encode(&D, &h1);
        let msgs = [
            TermsInput {
                d: 0,
                i: 0,
                body: &t1,
            },
            TermsInput {
                d: 0,
                i: 1,
                body: &a1,
            },
            TermsInput {
                d: 1,
                i: 0,
                body: &a1,
            },
        ];
        let st = terms_state(&C, &D, &msgs);
        assert!(st.both_accepted());
        // new revision resets acceptance
        let t2 = t(2, h1, 200);
        let h2 = terms_hash(&C, &t2);
        let a2 = accept_encode(&D, &h2);
        let mut m2 = msgs.to_vec();
        m2.push(TermsInput {
            d: 1,
            i: 1,
            body: &t2,
        });
        m2.push(TermsInput {
            d: 1,
            i: 2,
            body: &a2,
        });
        let st = terms_state(&C, &D, &m2);
        assert_eq!(st.current.as_ref().unwrap().0, h2);
        assert_eq!(st.accepted, [None, Some(2)]);
        assert_eq!(
            st.notes[1],
            TermsNote::Accept {
                hash: h1,
                counts: false
            }
        );
        // an accept of the old hash after the new terms still does not count
        m2.push(TermsInput {
            d: 0,
            i: 2,
            body: &a1,
        });
        assert!(!terms_state(&C, &D, &m2).both_accepted());
        // order does not matter
        let mut rev = m2.clone();
        rev.reverse();
        assert_eq!(
            terms_state(&C, &D, &rev).current,
            terms_state(&C, &D, &m2).current
        );
        // concurrent revision 2 → conflict; revision 3 resolves
        let t2b = t(2, h1, 300);
        m2.push(TermsInput {
            d: 0,
            i: 3,
            body: &t2b,
        });
        let st = terms_state(&C, &D, &m2);
        assert!(st.current.is_none() && st.conflict.len() == 2);
        let (r, p) = st.next_rev();
        assert_eq!(r, 3);
        let t3 = t(3, p, 250);
        m2.push(TermsInput {
            d: 0,
            i: 4,
            body: &t3,
        });
        assert_eq!(terms_state(&C, &D, &m2).current.unwrap().1.amount_zat, 250);
        // orphan and garbage are flagged, not counted
        let orphan = t(5, [7; 32], 1);
        let other = Terms {
            deal32: [9; 32],
            rev: 1,
            prev: [0; 32],
            amount_zat: 1,
            deadline: 0,
            description: String::new(),
        }
        .encode()
        .unwrap();
        let msgs = [
            TermsInput {
                d: 0,
                i: 0,
                body: &orphan,
            },
            TermsInput {
                d: 0,
                i: 1,
                body: b"\xff",
            },
            TermsInput {
                d: 1,
                i: 0,
                body: &other,
            },
        ];
        let st = terms_state(&C, &D, &msgs);
        assert!(st.current.is_none());
        assert_eq!(
            st.notes,
            vec![
                TermsNote::Invalid { orphan: true },
                TermsNote::Invalid { orphan: false },
                TermsNote::Invalid { orphan: false }
            ]
        );
    }

    #[test]
    fn terms_field_rules() {
        let base = Terms {
            deal32: D,
            rev: 1,
            prev: [0; 32],
            amount_zat: 1,
            deadline: 0,
            description: String::new(),
        };
        assert!(base.encode().is_ok());
        for bad in [
            Terms {
                rev: 0,
                ..base.clone()
            },
            Terms {
                prev: [1; 32],
                ..base.clone()
            },
            Terms {
                rev: 2,
                ..base.clone()
            },
            Terms {
                amount_zat: 0,
                ..base.clone()
            },
            Terms {
                amount_zat: MAX_ZAT + 1,
                ..base.clone()
            },
            Terms {
                description: "a".repeat(1001),
                ..base.clone()
            },
        ] {
            assert_eq!(bad.encode().unwrap_err().code, E_DC_TERMS);
        }
        // extra key
        let mut b = base.encode().unwrap();
        b[0] += 1;
        b.extend_from_slice(&[0x07, 0x00]);
        assert_eq!(parse_terms_msg(&D, &b).unwrap_err().code, E_DC_TERMS);
    }
}
