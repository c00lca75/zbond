//! А-99 (`37` §5.2, §5.4): censorship made visible. Every message zbondd posts to the forum chain comes back with a
//! validator's signed receipt ("taken at height h"); zbondd keeps it with the message. Its own replay then decides:
//! the message is in a block (done), or it would be refused by the rules now (dropped honestly), or it is still a
//! valid message that the chain has not included for `WAIT` blocks: **withheld**. That is shown to the person at
//! once and kept as proof (receipt + the message + the blocks that lack it), which anyone can check with the
//! genesis keys. Nothing here trusts the node's own word on the message.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::Daemon;

/// Blocks after the receipt before a valid message that is still not in a block counts as withheld (`37` §5.5:
/// the same 20 blocks a forced message gets).
pub const WAIT: u64 = zbond_gov_core::censor::CENSOR_WAIT;
/// Seconds before a proof that did not make it is posted again.
const PROOF_RETRY: u64 = 30;

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Receipt {
    pub msg: String,
    pub typ: u64,
    /// The envelope (canonical CBOR, hex): the proof carries the message itself.
    pub env: String,
    pub height: u64,
    pub seat: u64,
    pub ed_sig: String,
    pub mldsa_sig: String,
    pub at: u64,
}

#[derive(Serialize, Deserialize, Clone)]
struct Entry {
    r: Receipt,
    /// Chain height when zbondd found it withheld (0 = not yet).
    #[serde(default)]
    withheld_at: u64,
    #[serde(default)]
    told: bool,
    /// When the `CensorshipProof` was last posted (unix seconds; 0 = never).
    #[serde(default)]
    proof_posted: u64,
}

fn path(dir: &Path) -> PathBuf {
    dir.join("chain-receipts.json")
}

fn load(dir: &Path) -> Vec<Entry> {
    std::fs::read(path(dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(dir: &Path, e: &[Entry]) {
    let _ = std::fs::write(path(dir), serde_json::to_vec(e).unwrap_or_default());
}

/// Keeps a checked receipt (one per message).
pub fn keep(dir: &Path, r: Receipt) {
    let mut all = load(dir);
    if all.iter().any(|e| e.r.msg == r.msg) {
        return;
    }
    all.push(Entry {
        r,
        withheld_at: 0,
        told: false,
        proof_posted: 0,
    });
    save(dir, &all);
}

/// What the message was, in the person's words.
pub fn what(typ: u64) -> String {
    use zbond_gov_core::stf::{T_ID_REGISTER, T_NAME_COMMIT, T_NAME_REVEAL};
    match typ {
        T_ID_REGISTER => "the registration of your ID".into(),
        T_NAME_COMMIT | T_NAME_REVEAL => "the registration of your name".into(),
        t => match zbond_gov_core::escrow::type_name(t) {
            Some(n) => format!("your {n} (a step of a safe payment)"),
            None => format!("your message of type 0x{t:04X}"),
        },
    }
}

fn view(e: &Entry, now: u64) -> Value {
    json!({
        "what": what(e.r.typ), "msg": e.r.msg, "type": e.r.typ, "seat": e.r.seat, "taken_at": e.r.height,
        "withheld_since": e.withheld_at, "now": now, "blocks_late": now.saturating_sub(e.r.height),
        "proof_posted": e.proof_posted > 0,
        // the proof as it stands: a validator's signature that it took this message, and the message
        "proof": { "receipt": { "msg_id": e.r.msg, "height": e.r.height, "seat": e.r.seat,
                                "ed_sig": e.r.ed_sig, "mldsa_sig": e.r.mldsa_sig }, "envelope": e.r.env },
    })
}

impl Daemon {
    /// Checks every kept receipt against the own replay; returns events for messages newly found withheld.
    pub(crate) fn censor_check(&self) -> Vec<Value> {
        let Some(f) = self.forum() else { return vec![] };
        let dir = f.dir().to_path_buf();
        let mut all = load(&dir);
        if all.is_empty() {
            return vec![];
        }
        let checked = f.with(|c| {
            let now = c.st.height;
            let mut ev = vec![];
            all.retain_mut(|e| {
                let Ok(env) = hex::decode(&e.r.env) else { return false };
                // in the chain (in a block of its own, or carried in by a CensorshipProof): done
                if zbond_chat::hex32(&e.r.msg).is_ok_and(|id| c.st.seen.contains_key(&id)) {
                    if e.withheld_at > 0 {
                        let faults = c.st.censor.get(&e.r.seat).map_or(0, |x| x.0);
                        ev.push(json!({ "type": "censorship_proven", "what": what(e.r.typ), "seat": e.r.seat, "faults": faults }));
                    }
                    return false;
                }
                if now < e.r.height + WAIT {
                    return true;
                }
                // still valid by the rules on my replay? (signature and the state transition, on a copy)
                let mut s = c.st.clone();
                let valid = zbond_gov_core::verify_envelope_sig(&s, &c.cid, &env)
                    && zbond_gov_core::apply_msg(&mut s, &c.g, &env).is_ok();
                if !valid && e.withheld_at == 0 {
                    return false; // refused by the rules (or overtaken): not censorship
                }
                if e.withheld_at == 0 {
                    e.withheld_at = now;
                }
                if !e.told {
                    e.told = true;
                    ev.push(json!({ "type": "censored", "what": what(e.r.typ), "seat": e.r.seat,
                                    "taken_at": e.r.height, "now": now }));
                }
                true
            });
            ev
        });
        // А-100: for each withheld message, post the proof: the chain then includes the message and records the
        // censor's fault. Signed by me (any registered ID may post it); the proof carries the validator's receipt.
        let cid = f.chain_id().ok();
        for e in all
            .iter_mut()
            .filter(|e| e.withheld_at > 0 && now_secs() >= e.proof_posted + PROOF_RETRY)
        {
            let (Some(cid), Ok(env), Ok(ed), Ok(ml)) = (
                cid,
                hex::decode(&e.r.env),
                hex::decode(&e.r.ed_sig),
                hex::decode(&e.r.mldsa_sig),
            ) else {
                continue;
            };
            let p = zbond_gov_core::censor::Proof {
                env,
                height: e.r.height,
                seat: e.r.seat,
                ed_sig: ed,
                mldsa_sig: ml,
            };
            let me = &self.home.lock().unwrap().me;
            let pe = crate::forum_chain::sign_envelope(
                me,
                &cid,
                zbond_gov_core::censor::T_CENSOR_PROOF,
                p.to_value(),
            );
            // posted directly (not through `Forum::submit`): a proof's own receipt is not tracked again
            if f.submit_raw(&pe.to_cbor()).is_ok() {
                e.proof_posted = now_secs();
            }
        }
        save(&dir, &all);
        checked.unwrap_or_default()
    }

    /// `GET /api/chain/withheld`: my messages the chain took and has not included (with their proofs).
    pub(crate) fn withheld(&self) -> Value {
        let Some(f) = self.forum() else {
            return json!({ "withheld": [], "wait": WAIT });
        };
        let now = f.with(|c| c.st.height).unwrap_or(0);
        let list: Vec<Value> = load(f.dir())
            .iter()
            .filter(|e| e.withheld_at > 0)
            .map(|e| view(e, now))
            .collect();
        json!({ "withheld": list, "wait": WAIT })
    }
}
