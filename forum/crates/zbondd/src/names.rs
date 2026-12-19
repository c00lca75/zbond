//! А-98: my nick on the forum chain. A profile record on the relay is only a claim anyone can make (Mallory took
//! "alice" in the walk and every app then showed alice's own requests as "alice~…"): the chain's registry gives a
//! name to the first ID that registers it (commit, then reveal: STF §4, `NameCommit` / `NameReveal`), and every app
//! resolves a nick through that registry (`Home::nick_holders`, `nick_of`). zbondd registers the nick the person saved
//! (an approved action) by itself, step by step on each sync: `IdRegister`, `NameCommit`, `NameReveal`.
//! Nothing here moves money or says anything new: the nick is already public in the signed profile record.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zbond_gov_core::cbor::Value;
use zbond_gov_core::hash::h_parts;
use zbond_gov_core::stf::{T_NAME_COMMIT, T_NAME_REVEAL};

use crate::forum_chain::{id_register, sign_envelope};
use crate::Daemon;

/// Seconds before a step that did not show up on the chain is posted again.
const RETRY: u64 = 30;

#[derive(Serialize, Deserialize, Default, Clone)]
struct Claim {
    name: String,
    salt: String,
    /// `MsgId` of my `NameCommit` (hex), once posted.
    commit: String,
    commit_posted: u64,
    reveal_posted: u64,
    idreg_posted: u64,
    /// The last word on it, for My profile.
    note: String,
}

fn path(dir: &Path) -> PathBuf {
    dir.join("name-claim.json")
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn name_key(name: &str) -> [u8; 32] {
    h_parts("ZKF_NameKey_v1", &[name.as_bytes()])
}

/// What the chain says about my name, for My profile.
pub(crate) enum NameState {
    Mine(String),
    TakenBy([u8; 32]),
    Pending(String),
}

impl Daemon {
    /// Where my nick stands on the forum chain (`None`: no forum chain, or no nick saved).
    pub(crate) fn name_state(&self) -> Option<NameState> {
        let f = self.forum()?;
        let (me, nick, dir) = {
            let h = self.home.lock().unwrap();
            let me = h.me.id();
            (
                me,
                h.current_profiles().get(&me).map(|p| p.0.nick.clone())?,
                h.dir.clone(),
            )
        };
        let (mine, owner) = f
            .with(|c| {
                let mine =
                    c.st.id_name
                        .get(&me)
                        .and_then(|k| c.st.names.get(k))
                        .map(|r| r.name.clone());
                (mine, c.st.names.get(&name_key(&nick)).map(|r| r.owner))
            })
            .ok()?;
        Some(match (mine, owner) {
            (Some(n), _) => NameState::Mine(n),
            (None, Some(o)) if o != me => NameState::TakenBy(o),
            _ => NameState::Pending(
                load(&dir)
                    .map(|c| c.note)
                    .unwrap_or_else(|| "registering on the forum chain".into()),
            ),
        })
    }

    /// One step towards my nick on the chain, if one is due. Called on every sync; errors become the note.
    pub(crate) fn name_pump(&self) {
        let Some(f) = self.forum() else { return };
        let (me, nick, dir) = {
            let h = self.home.lock().unwrap();
            let me = h.me.id();
            let Some(p) = h.current_profiles().get(&me).map(|p| p.0.nick.clone()) else {
                return;
            };
            (me, p, h.dir.clone())
        };
        let mut cl = load(&dir).unwrap_or_default();
        let r = (|cl: &mut Claim| -> Result<Option<String>, String> {
            let cid = f.chain_id()?;
            let commit_id = zbond_chat::hex32(&cl.commit).ok();
            let (registered, mine, owner, commit_h, height, min_age, ttl) = f.with(|c| {
                (
                    c.st.ids.contains_key(&me),
                    c.st.id_name
                        .get(&me)
                        .and_then(|k| c.st.names.get(k))
                        .map(|r| r.name.clone()),
                    c.st.names.get(&name_key(&nick)).map(|r| r.owner),
                    commit_id
                        .and_then(|i| c.st.ncommits.get(&i))
                        .filter(|n| n.author == me)
                        .map(|n| n.h),
                    c.height(),
                    c.g.params.name_min_age,
                    c.g.params.name_ttl,
                )
            })?;
            if let Some(n) = mine {
                // done (the chain allows one name per ID: a later nick stays a relay claim, shown with its ID)
                let _ = std::fs::remove_file(path(&dir));
                return Ok(if n == nick {
                    None
                } else {
                    Some(format!("your name on the forum chain is @{n}"))
                });
            }
            if owner.is_some_and(|o| o != me) {
                return Ok(Some(format!("@{nick} is registered on the forum chain to someone else: others see you as @{nick}~{}", &hex::encode(me)[..6])));
            }
            let h = self.home.lock().unwrap();
            if !registered {
                if now() >= cl.idreg_posted + RETRY {
                    f.submit(&id_register(&h.me, &cid), &cid)?;
                    cl.idreg_posted = now();
                }
                return Ok(Some("registering your ID on the forum chain".into()));
            }
            let fresh = cl.name != nick || cl.commit.is_empty();
            let expired = commit_h.is_some_and(|ch| height >= ch + ttl);
            let lost = commit_h.is_none() && now() >= cl.commit_posted + RETRY;
            if fresh || expired || lost {
                let mut salt = [0u8; 32];
                getrandom::getrandom(&mut salt).map_err(|e| e.to_string())?;
                let c = h_parts("ZKF_NameCommit", &[&cid, &name_key(&nick), &me, &salt]);
                let env = sign_envelope(
                    &h.me,
                    &cid,
                    T_NAME_COMMIT,
                    Value::umap(vec![(0, Value::bytes(&c))]),
                );
                let id = f.submit(&env, &cid)?;
                *cl = Claim {
                    name: nick.clone(),
                    salt: hex::encode(salt),
                    commit: hex::encode(id),
                    commit_posted: now(),
                    ..cl.clone()
                };
                return Ok(Some(format!("reserving @{nick} on the forum chain")));
            }
            let Some(ch) = commit_h else {
                return Ok(Some(format!("reserving @{nick} on the forum chain")));
            };
            if height + 1 < ch + min_age {
                return Ok(Some(format!("reserving @{nick} on the forum chain")));
            }
            if now() >= cl.reveal_posted + RETRY {
                let body = Value::umap(vec![
                    (0, Value::text(&nick)),
                    (1, Value::bytes(&zbond_chat::hex32(&cl.salt)?)),
                    (2, Value::bytes(&zbond_chat::hex32(&cl.commit)?)),
                ]);
                f.submit(&sign_envelope(&h.me, &cid, T_NAME_REVEAL, body), &cid)?;
                cl.reveal_posted = now();
            }
            Ok(Some(format!("registering @{nick} on the forum chain")))
        })(&mut cl);
        cl.note = match r {
            Ok(None) => return,
            Ok(Some(n)) => n,
            Err(e) => format!("forum chain: {e}"),
        };
        let _ = std::fs::write(path(&dir), serde_json::to_vec(&cl).unwrap_or_default());
    }
}

fn load(dir: &Path) -> Option<Claim> {
    serde_json::from_slice(&std::fs::read(path(dir)).ok()?).ok()
}
