//! JSON API of the node (also used in-process by tests through [`handle`]).
//!
//! | Method | Path | |
//! |---|---|---|
//! | GET | `/genesis` | `{genesis: hex}` |
//! | GET | `/status` | state summary: proposals, tallies, treasury, pending spends, names |
//! | GET | `/blocks?from=H&limit=N` | canonical CBOR blocks (hex) from height `H` |
//! | GET | `/block?h=H` | one block summary + message kinds (dashboard; vote authors withheld) |
//! | GET | `/block-list?before=H&limit=N` | block summaries below `H`, newest first (N ≤ 100) |
//! | GET | `/find-block?prefix=HEX` | blocks whose hash starts with `HEX` (6–64 hex digits, ≤ 8 hits) |
//! | POST | `/submit` `{env: hex}` | queue an envelope → `{msg_id}` |
//! | GET | `/msg?id=HEX` | `pending` / `included` / `rejected` (+ code) |
//! | GET | `/zc/chain` | mock Zcash dump (stands in for a scan with the viewing keys) |
//! | GET | `/zc/in-state?zk=HEX` | is a treasury output already in `State.zc_pool` |
//! | POST | `/zc/pay` `{value, memo_hash?, addr?}` | mock wallet payment (default: to the treasury) |
//! | POST | `/zc/mine` `{n}` | mine mock Zcash blocks |
//! | POST | `/zc/treasury-spend` `{proposal, sigs}` | FROST-mock payout: needs `need` validator signatures |
//! | GET | `/escrow/elections` | А-80: arbiter candidates, votes, deal reputation, status (§15.16) |
//! | GET | `/escrow/arbiters?setup=HEX` | arbiter catalog (fee, stake, refund margin, cases); with `setup`: who can take that deal, its named arbiter and consent (§15.12) |

use std::sync::Mutex;

use serde_json::{json, Value as J};
use zbond_gov_core::hash::h_parts;
use zbond_gov_core::memo;
use zbond_gov_core::sig::{verify_ed25519, verify_mldsa87};
use zbond_gov_core::state::{identity_id, Ballot};
use zbond_gov_core::stf::{self, zk, Envelope};

use crate::block::need;
use crate::http::Request;
use crate::mockzc::{Op, OutReq};
use crate::node::{MsgStatus, Node, Role};
use crate::util::{code_name, hex32, opt_hex32, parse_hex32, parse_hex34};

/// Digest the treasury signers sign for a payout (stands in for the PCZT sighash of the FROST
/// spend): binds chain, proposal, amount, recipient and both memos.
pub fn pczt_digest(cid: &[u8; 32], pid: &[u8; 32], amount: u64, to: &[u8]) -> [u8; 32] {
    let payout = memo::payout_to(cid, pid, amount, to);
    let change = memo::change(cid, pid);
    h_parts(
        "zbondmock_pczt",
        &[
            cid,
            pid,
            &amount.to_le_bytes(),
            &memo::rcpt_addr(to),
            &payout,
            &change,
        ],
    )
}

/// Mock address of a raw recipient `to` (the demo uses printable addresses).
/// A real recipient (43-byte raw Orchard receiver) is shown as `orchard:<hex>`.
pub fn addr_of(to: &[u8]) -> String {
    match std::str::from_utf8(to) {
        Ok(s) if s.chars().all(|c| (' '..='~').contains(&c)) => s.to_string(),
        _ => format!("orchard:{}", hex::encode(to)),
    }
}

fn err(code: u16, e: impl ToString) -> (u16, J) {
    (code, json!({"error": e.to_string()}))
}

pub const RESULT_NAMES: [&str; 5] = ["open", "passed", "rejected", "no quorum", "tally failed"];
pub const STATUS_NAMES: [&str; 4] = ["waiting", "approved", "executed", "not approved"];

/// Blocks listed in `status.recent_blocks` (newest first; read by the dashboard).
pub const RECENT_BLOCKS: usize = 12;
/// Treasury inputs listed in `status.treasury.inflows` (newest first).
pub const RECENT_INFLOWS: usize = 100;
/// Most summaries one `/block-list` request returns.
pub const BLOCK_LIST_MAX: u64 = 100;
/// Most hits one `/find-block` request returns.
pub const FIND_BLOCK_MAX: usize = 8;

/// Display name of a message type.
pub fn type_name(t: u64) -> &'static str {
    match t {
        stf::T_ID_REGISTER => "IdRegister",
        zbond_gov_core::censor::T_CENSOR_PROOF => "CensorshipProof",
        zbond_gov_core::log::T_LOG_BATCH => "LogBatch",
        stf::T_NAME_COMMIT => "NameCommit",
        stf::T_NAME_REVEAL => "NameReveal",
        stf::T_PROPOSAL => "Proposal",
        stf::T_VOTE_COMMIT => "VoteCommit",
        stf::T_VOTE_REVEAL => "VoteReveal",
        stf::T_VOTE_ENC => "VoteEnc",
        stf::T_TALLY_SHARE => "TallyShare",
        stf::T_VALIDATOR_CONFIRM => "ValidatorConfirm",
        stf::T_SPEND_EXECUTED => "SpendExecuted",
        t => zbond_gov_core::escrow::type_name(t).unwrap_or("unknown"),
    }
}

/// Ballot messages: the dashboard does not attribute them to a member (ballot secrecy, А-19.5).
fn is_vote(t: u64) -> bool {
    matches!(t, stf::T_VOTE_COMMIT | stf::T_VOTE_REVEAL | stf::T_VOTE_ENC)
}

fn nick_of(n: &Node, id: &[u8; 32]) -> J {
    let st = &n.chain.st;
    st.id_name
        .get(id)
        .and_then(|k| st.names.get(k))
        .map(|r| J::String(r.name.clone()))
        .unwrap_or(J::Null)
}

fn block_row(n: &Node, i: usize) -> J {
    let b = &n.chain.blocks[i];
    let (bh, sr) = n.chain.roots[i];
    json!({"height": b.header.height, "block_hash": hex32(&bh), "state_root": hex32(&sr), "msgs": b.msgs.len(), "zc_tip": b.header.zc_tip})
}

/// `GET /block?h=H`: header summary, certificate seats and one line per message (type, id, author,
/// referenced proposal). Authors of ballot messages are withheld; bodies are never returned.
pub fn block_json(n: &Node, h: u64) -> Option<J> {
    let i = usize::try_from(h.checked_sub(1)?).ok()?;
    let b = n.chain.blocks.get(i)?;
    let cid = &n.chain.cid;
    let msgs: Vec<J> = b
        .msgs
        .iter()
        .enumerate()
        .map(|(k, m)| match Envelope::from_cbor(m) {
            Ok(env) => {
                let vote = is_vote(env.typ);
                let proposal = if env.typ == stf::T_PROPOSAL {
                    Some(env.msg_id(cid))
                } else {
                    env.body.as_map().and_then(|f| f.iter().find(|(k, _)| k.as_uint() == Some(0))).and_then(|(_, v)| v.as_bytes_n::<32>())
                };
                let proposal = proposal.filter(|p| n.chain.st.props.contains_key(p) || env.typ == stf::T_PROPOSAL);
                json!({
                    "index": k, "type": env.typ, "type_hex": format!("0x{:04X}", env.typ), "type_name": type_name(env.typ),
                    "msg_id": hex32(&env.msg_id(cid)), "bytes": m.len(),
                    "author": if vote { J::Null } else { J::String(hex32(&env.author)) },
                    "author_nick": if vote { J::Null } else { nick_of(n, &env.author) },
                    "author_withheld": vote,
                    "proposal": proposal.map(|p| hex32(&p)),
                })
            }
            Err(_) => json!({"index": k, "type": null, "type_name": "undecodable", "bytes": m.len()}),
        })
        .collect();
    let mut row = block_row(n, i);
    row["prev"] = J::String(hex32(&b.header.prev));
    row["msgs_root"] = J::String(hex32(&b.header.msgs_root));
    row["zc_in"] = json!(b.header.zc_in.len());
    row["zc_spent"] = json!(b.header.zc_spent.len());
    row["cert_seats"] = json!(b.cert.iter().map(|c| c.seat).collect::<Vec<_>>());
    row["messages"] = J::Array(msgs);
    row["tip"] = json!(n.chain.height());
    Some(row)
}

pub fn status_json(n: &Node) -> J {
    let c = &n.chain;
    let st = &c.st;
    let gp = &c.g.params;
    let nick = |id: &[u8; 32]| -> J {
        st.id_name
            .get(id)
            .and_then(|k| st.names.get(k))
            .map(|r| J::String(r.name.clone()))
            .unwrap_or(J::Null)
    };
    let props: Vec<J> = st
        .props
        .iter()
        .map(|(pid, p)| {
            let meta = c.meta.get(pid).cloned().unwrap_or_default();
            let ballots = st.ballots.keys().filter(|k| &k[..32] == pid).count();
            let quorum = gp.q_min.max((gp.q_frac.saturating_mul(p.eligible)).div_ceil(10_000));
            json!({
                "id": hex32(pid), "author": hex32(&p.author), "author_nick": nick(&p.author),
                "title": meta.title, "body": meta.body, "watch": meta.watch,
                "start": p.start, "vote_start": p.vote_start, "end": p.end, "reveal_end": p.reveal_end,
                "snapshot": p.snapshot, "method": p.method, "eligible": p.eligible,
                "amount": p.amount, "to": addr_of(&p.to), "to_hex": hex::encode(&p.to), "bond": p.bond,
                "commits": p.commits, "yes": p.yes, "no": p.no, "abstain": p.abstain,
                "ballots": ballots, "quorum": quorum,
                "sums": p.sums.map(|s| s.iter().map(hex32).collect::<Vec<_>>()),
                "shares": p.shares.keys().collect::<Vec<_>>(),
                "result": p.result,
                "result_name": RESULT_NAMES.get(p.result as usize).copied().unwrap_or("?"),
            })
        })
        .collect();
    let pending: Vec<J> = st
        .pending
        .iter()
        .map(|(pid, p)| {
            json!({
                "proposal": hex32(pid), "not_before": p.not_before, "amount": p.amount, "to": addr_of(&p.to),
                "confirms": p.confirms, "status": p.status,
                "status_name": STATUS_NAMES.get(p.status as usize).copied().unwrap_or("?"),
                "exec_ref": p.exec_ref.map(hex::encode),
            })
        })
        .collect();
    let names: Vec<J> = st
        .names
        .iter()
        .map(|(k, r)| json!({"name": r.name, "name_key": hex32(k), "owner": hex32(&r.owner), "since": r.since}))
        .collect();
    let balances: Vec<J> = st
        .balances
        .iter()
        .map(|(id, v)| json!({"id": hex32(id), "nick": nick(id), "zat": v}))
        .collect();
    let ballots: Vec<J> = st
        .ballots
        .iter()
        .map(|(k, b)| {
            let kind = match b {
                Ballot::Commit { n, .. } => json!({"kind": "commit", "replaced": n}),
                Ballot::Revealed { choice } => json!({"kind": "revealed", "choice": choice}),
                Ballot::Enc { n, .. } => json!({"kind": "encrypted", "replaced": n}),
            };
            json!({"proposal": hex::encode(&k[..32]), "name_key": hex::encode(&k[32..]), "ballot": kind})
        })
        .collect();
    let recent_blocks: Vec<J> = c
        .blocks
        .iter()
        .zip(&c.roots)
        .rev()
        .take(RECENT_BLOCKS)
        .map(|(b, (bh, sr))| {
            json!({"height": b.header.height, "block_hash": hex32(bh), "state_root": hex32(sr), "msgs": b.msgs.len(), "zc_tip": b.header.zc_tip})
        })
        .collect();
    let seat_of = |id: &[u8; 32]| c.g.validators.iter().position(|v| v == id);
    let committee_of = |id: &[u8; 32]| {
        c.g.committee
            .members
            .iter()
            .find(|m| &m.id == id)
            .map(|m| m.index)
    };
    let members: Vec<J> = st
        .ids
        .iter()
        .map(|(id, (ed, _ml))| {
            let nk = st.id_name.get(id);
            json!({
                "id": hex32(id), "nick": nick(id), "name_key": nk.map(hex32),
                "name_since": nk.and_then(|k| st.names.get(k)).map(|r| r.since),
                "registered": c.id_since.get(id).copied(),
                "ed_pk": hex32(ed),
                "validator_seat": seat_of(id), "committee_index": committee_of(id),
                "banned": c.g.is_banned(id),
                "balance": st.balances.get(id).copied().unwrap_or(0),
            })
        })
        .collect();
    let changes: std::collections::BTreeMap<[u8; 32], [u8; 32]> = st
        .pending
        .keys()
        .map(|pid| (memo::change(&c.cid, pid), *pid))
        .collect();
    let inflows: Vec<J> = c
        .zc_inflows
        .iter()
        .rev()
        .take(RECENT_INFLOWS)
        .map(|(bh, z)| {
            let k = u16::try_from(z.action_idx).ok().map(|i| zk(&z.txid, i));
            let pool = k.and_then(|k| st.zc_pool.get(&k));
            let used_by = k.and_then(|k| c.fee_use.get(&k)).copied();
            let change_of = z.memo_hash.and_then(|m| changes.get(&m));
            let kind = match (used_by, change_of) {
                (_, Some(_)) => "payout change",
                (Some(stf::T_PROPOSAL), _) => "proposal bond",
                (Some(_), _) => "ballot fee",
                (None, _) if z.memo_hash.is_some() => "unclaimed",
                (None, _) => "deposit",
            };
            json!({
                "block": bh, "txid": hex32(&z.txid), "action_idx": z.action_idx, "zc_height": z.height, "value": z.value,
                "kind": kind, "change_of": change_of.map(hex32),
                "used": pool.map(|o| o.used), "spent": pool.map(|o| o.spent),
            })
        })
        .collect();
    let (bh, sr) = c.roots.last().copied().unwrap_or((c.cid, [0; 32]));
    json!({
        "chain_id": hex32(&c.cid),
        "network": c.g.name,
        "role": match &n.role { Role::Leader => "leader".to_string(), Role::Follower(u) => format!("follower of {u}"), Role::ReadOnly => "read-only".into() },
        "height": st.height,
        "block_hash": hex32(&bh),
        "state_root": hex32(&sr),
        "zc_tip": st.zc_tip,
        "mock_zc_tip": n.zc.tip,
        "zc_mode": match &n.real {
            Some(r) => json!({"mode": "real", "network": r.network, "lightwalletd": r.lightwalletd, "birthday": r.birthday}),
            None => json!({"mode": "mock"}),
        },
        "treasury": {
            "balance": st.treasury_balance().ok(),
            "liabilities": st.liabilities().ok(),
            "reserved": st.treasury.reserved,
            "spent_q": st.treasury.spent_q,
            "quarter": st.treasury.quarter,
            "outputs": st.zc_pool.len(),
            "inflows": inflows,
            "inflow_count": c.zc_inflows.len(),
        },
        "members": members,
        "proposals": props,
        "pending": pending,
        "names": names,
        // А-100: proven censorship per validator seat (CensorshipProof applied)
        "censor": st.censor.iter().map(|(seat, (n, last))| json!({"seat": seat, "faults": n, "last": last})).collect::<Vec<_>>(),
        "balances": balances,
        "ballots": ballots,
        "mempool": n.mempool.len(),
        "anchors": n.anchors.iter().map(|(h, t)| json!({"height": h, "txid": hex32(t)})).collect::<Vec<_>>(),
        "anchor_queue": n.anchor_queue.as_ref().map(|q| q.iter().map(|(h, _)| *h).collect::<Vec<_>>()),
        "validators": c.g.validators.iter().map(hex32).collect::<Vec<_>>(),
        "params": c.g.params.to_array().to_vec(),
        "confirm_need": need(c.g.n_validators()),
        "recent_blocks": recent_blocks,
    })
}

fn treasury_spend(n: &mut Node, body: &J) -> Result<J, String> {
    let pid = parse_hex32(body["proposal"].as_str().ok_or("proposal")?)?;
    let g = &n.chain.g;
    let cid = n.chain.cid;
    let ps = n
        .chain
        .st
        .pending
        .get(&pid)
        .ok_or("no pending spend for this proposal")?
        .clone();
    if ps.status != 1 {
        return Err(format!(
            "pending spend status is {} (must be 1 = approved)",
            ps.status
        ));
    }
    let change = memo::change(&cid, &pid);
    if n.zc
        .observed(&g.treasury_ufvk)
        .iter()
        .any(|o| o.memo_hash == Some(change))
    {
        return Err("payout for this proposal already broadcast".into());
    }
    let digest = pczt_digest(&cid, &pid, ps.amount, &ps.to);
    let mut seats = std::collections::BTreeSet::new();
    for s in body["sigs"].as_array().ok_or("sigs")? {
        let seat = s["seat"].as_u64().ok_or("seat")?;
        let vid = *g.validators.get(seat as usize).ok_or("seat out of range")?;
        let (ed, ml) = g
            .ids
            .iter()
            .find(|(e, m)| identity_id(e, m) == vid)
            .ok_or("validator keys")?;
        let es = hex::decode(s["ed"].as_str().ok_or("ed")?).map_err(|e| e.to_string())?;
        let ms = hex::decode(s["ml"].as_str().ok_or("ml")?).map_err(|e| e.to_string())?;
        if !verify_ed25519(ed, &digest, &es) || !verify_mldsa87(ml, &digest, &ms) {
            return Err(format!("invalid signature of seat {seat}"));
        }
        seats.insert(seat);
    }
    // SPEC-AMBIGUITY: the treasury FROST threshold is not in genesis; the demo uses 2-of-3 =
    // ⌈2n/3⌉ of the devnet validators (hackathon-plan §2). The signer-policy `fee_max` (§7.2 p. 2)
    // is not defined anywhere; the mock fee is a constant (`MOCK_FEE`).
    let t = need(g.n_validators());
    if (seats.len() as u64) < t {
        return Err(format!(
            "{} treasury signatures < threshold {t}",
            seats.len()
        ));
    }
    let to = addr_of(&ps.to);
    let tx =
        n.zc.exec(Op::Spend {
            from: g.treasury_ufvk.clone(),
            outs: vec![OutReq {
                addr: to,
                value: ps.amount,
                memo_hash: Some(memo::payout_to(&cid, &pid, ps.amount, &ps.to)),
            }],
            change_memo: Some(change),
        })?
        .expect("spend creates a tx");
    Ok(
        json!({"txid": hex32(&tx.txid), "change_idx": tx.outs.len() - 1, "height": tx.height, "signers": seats}),
    )
}

/// Routes one request.
pub fn handle(node: &Mutex<Node>, req: &Request) -> (u16, J) {
    let mut n = node.lock().unwrap_or_else(|e| e.into_inner());
    if n.role == Role::ReadOnly {
        if let Err(e) = n.refresh() {
            return err(500, e);
        }
    }
    let leader = n.role == Role::Leader;
    let mutating = req.method == "POST";
    if mutating && !leader {
        return err(403, "read-only node: send to the leader");
    }
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/genesis") => (200, json!({"genesis": hex::encode(n.chain.g.to_cbor())})),
        ("GET", "/status") => (200, status_json(&n)),
        ("GET", "/escrow/arbiters") => {
            let sh = match req.q("setup").map(parse_hex32).transpose() {
                Ok(x) => x,
                Err(e) => return err(400, e),
            };
            (200, crate::escrow::catalog(&n.chain, sh.as_ref()))
        }
        ("GET", "/escrow/elections") => (200, crate::escrow::elections(&n.chain)),
        ("GET", "/blocks") => {
            let from = req
                .q("from")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(1)
                .max(1);
            let limit = req
                .q("limit")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(200)
                .min(1000);
            let blocks: Vec<J> = n
                .chain
                .blocks
                .iter()
                .skip((from - 1) as usize)
                .take(limit as usize)
                .map(|b| J::String(hex::encode(b.to_cbor())))
                .collect();
            (200, json!({"height": n.chain.height(), "blocks": blocks}))
        }
        ("GET", "/block") => {
            let Some(Ok(h)) = req.q("h").map(str::parse::<u64>) else {
                return err(400, "h: block height expected");
            };
            match block_json(&n, h) {
                Some(j) => (200, j),
                None => err(404, format!("no block at height {h}")),
            }
        }
        ("GET", "/block-list") => {
            let tip = n.chain.blocks.len() as u64;
            let before = match req.q("before").map(str::parse::<u64>) {
                None => tip + 1,
                Some(Ok(b)) => b.min(tip + 1),
                Some(Err(_)) => return err(400, "before"),
            };
            let limit = match req.q("limit").map(str::parse::<u64>) {
                None => 25,
                Some(Ok(l)) if (1..=BLOCK_LIST_MAX).contains(&l) => l,
                _ => return err(400, format!("limit must be 1..={BLOCK_LIST_MAX}")),
            };
            // heights before-1 … max(1, before-limit), newest first
            let hi = before.saturating_sub(1);
            let lo = hi.saturating_sub(limit - 1).max(1);
            let rows: Vec<J> = if hi == 0 {
                vec![]
            } else {
                (lo..=hi)
                    .rev()
                    .map(|h| block_row(&n, (h - 1) as usize))
                    .collect()
            };
            (200, json!({"height": tip, "blocks": rows}))
        }
        ("GET", "/find-block") => {
            let p = req.q("prefix").unwrap_or("").to_ascii_lowercase();
            if !(6..=64).contains(&p.len()) || !p.bytes().all(|b| b.is_ascii_hexdigit()) {
                return err(400, "prefix: 6 to 64 hex digits");
            }
            let hits: Vec<J> = n
                .chain
                .roots
                .iter()
                .enumerate()
                .filter(|(_, (bh, _))| hex32(bh).starts_with(&p))
                .take(FIND_BLOCK_MAX)
                .map(|(i, (bh, _))| json!({"height": i as u64 + 1, "block_hash": hex32(bh)}))
                .collect();
            (200, json!({"blocks": hits}))
        }
        ("POST", "/submit") => {
            let Some(h) = req.body["env"].as_str() else {
                return err(400, "env");
            };
            let Ok(env) = hex::decode(h) else {
                return err(400, "env hex");
            };
            match n.submit(env) {
                Ok(id) => {
                    // А-99: signed proof that this validator took it (`37` §5.2)
                    let receipt = n.receipt(&id).map(|(h, c)| {
                        json!({"height": h, "seat": c.seat,
                        "ed_sig": hex::encode(&c.ed_sig), "mldsa_sig": hex::encode(&c.mldsa_sig)})
                    });
                    (200, json!({"msg_id": hex32(&id), "receipt": receipt}))
                }
                Err(e) => err(400, e),
            }
        }
        ("GET", "/msg") => {
            let Some(Ok(id)) = req.q("id").map(parse_hex32) else {
                return err(400, "id");
            };
            match n.status_of(&id) {
                None => (200, json!({"status": "unknown"})),
                Some(MsgStatus::Pending) => (200, json!({"status": "pending"})),
                Some(MsgStatus::Included(h)) => (200, json!({"status": "included", "height": h})),
                Some(MsgStatus::Rejected(c)) => (
                    200,
                    json!({"status": "rejected", "code": c, "code_hex": format!("0x{c:04X}"), "code_name": code_name(*c)}),
                ),
            }
        }
        ("GET", "/zc/chain")
        | ("POST", "/zc/pay")
        | ("POST", "/zc/mine")
        | ("POST", "/zc/treasury-spend")
            if n.real.is_some() =>
        {
            err(409, crate::zcreal::STEP2)
        }
        ("GET", "/zc/chain") => (200, n.zc.to_json()),
        ("GET", "/zc/in-state") => {
            let Some(Ok(zk)) = req.q("zk").map(parse_hex34) else {
                return err(400, "zk");
            };
            let o = n.chain.st.zc_pool.get(&zk);
            (
                200,
                json!({"in_state": o.is_some(), "used": o.map(|o| o.used), "spent": o.map(|o| o.spent)}),
            )
        }
        ("POST", "/zc/pay") => {
            let Some(value) = req.body["value"].as_u64() else {
                return err(400, "value");
            };
            let memo_hash = match req.body["memo_hash"].as_str().map(parse_hex32) {
                None => None,
                Some(Ok(m)) => Some(m),
                Some(Err(e)) => return err(400, e),
            };
            let addr = req.body["addr"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| n.chain.g.treasury_ufvk.clone());
            match n.zc.exec(Op::Pay(OutReq {
                addr,
                value,
                memo_hash,
            })) {
                Ok(Some(tx)) => (
                    200,
                    json!({"txid": hex32(&tx.txid), "action_idx": 0, "height": tx.height, "memo_hash": opt_hex32(&memo_hash)}),
                ),
                Ok(None) => err(500, "no tx"),
                Err(e) => err(400, e),
            }
        }
        ("POST", "/zc/mine") => {
            let k = req.body["n"].as_u64().unwrap_or(1).min(1000);
            match n.zc.exec(Op::Mine(k)) {
                Ok(_) => (200, json!({"tip": n.zc.tip})),
                Err(e) => err(500, e),
            }
        }
        ("POST", "/zc/treasury-spend") => match treasury_spend(&mut n, &req.body) {
            Ok(j) => (200, j),
            Err(e) => err(409, e),
        },
        _ => err(404, format!("no route {} {}", req.method, req.path)),
    }
}
