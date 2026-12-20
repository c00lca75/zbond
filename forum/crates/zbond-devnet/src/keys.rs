//! Demo keys and devnet genesis (3 validators, tally committee 2-of-3).
//!
//! **Demo simplifications** (hackathon-plan §2): all keys are derived from one demo seed; the
//! committee key is dealt by a trusted dealer (spec §3 allows it only in the demo: the dealer knows
//! `s`); validator seats 0..2 are also committee members 1..3.

use std::path::{Path, PathBuf};

use serde_json::{json, Value as J};
use zbond_gov_core::ballot::shamir_split;
use zbond_gov_core::group::{decode_scalar, encode_point, encode_scalar, gen, Scalar};
use zbond_gov_core::hash::{h_parts, hq_parts};
use zbond_gov_core::sig::HybridKey;
use zbond_gov_core::state::{Committee, Member, Params};
use zbond_gov_core::Genesis;

use crate::util::parse_hex32;

pub const N_VALIDATORS: u64 = 3;
pub const COMMITTEE_T: u64 = 2;
pub const TREASURY_UFVK: &str = "uview1-zbond-devnet-treasury-MOCK";
pub const ANCHOR_IVK: &str = "uivk1-zbond-devnet-anchors-MOCK";
pub const DEVNET_NAME: &str = "zbond-devnet-hackathon";

/// Devnet parameters for the demo: the §2 defaults with demo-sized windows (blocks).
pub fn demo_params() -> Params {
    // exec_delay: the confirmation window must outlast each validator's independent replay of the chain
    // (zbond-signer, А-17.7); 4 blocks was shorter than a replay at 300 ms blocks; 10 leaves ×2.5 margin.
    Params {
        zc_conf: 1,
        t_d: 2,
        t_v: 10,
        t_r: 6,
        snap_d: 2,
        exec_delay: 10,
        ..Params::default()
    }
}

/// A key file in `<demo>/keys/<name>.json`. `local` holds client-side state (nick salt, vote salts).
#[derive(Clone, Debug)]
pub struct KeyFile {
    pub name: String,
    pub ed_seed: [u8; 32],
    pub ml_seed: [u8; 32],
    pub seat: Option<u64>,
    pub member: Option<u64>,
    pub share: Option<[u8; 32]>,
    pub local: J,
}

impl KeyFile {
    pub fn derive(seed: &str, name: &str) -> KeyFile {
        KeyFile {
            name: name.to_string(),
            ed_seed: h_parts("zbonddemo_ed", &[seed.as_bytes(), b"/", name.as_bytes()]),
            ml_seed: h_parts("zbonddemo_ml", &[seed.as_bytes(), b"/", name.as_bytes()]),
            seat: None,
            member: None,
            share: None,
            local: json!({}),
        }
    }
    pub fn key(&self) -> HybridKey {
        HybridKey::from_seeds(self.ed_seed, self.ml_seed)
    }
    pub fn share_scalar(&self) -> Option<Scalar> {
        self.share.and_then(|s| decode_scalar(&s).ok())
    }
    pub fn to_json(&self) -> J {
        json!({
            "name": self.name,
            "ed_seed": hex::encode(self.ed_seed),
            "ml_seed": hex::encode(self.ml_seed),
            "seat": self.seat, "member": self.member,
            "share": self.share.map(hex::encode),
            "local": self.local,
        })
    }
    pub fn from_json(j: &J) -> Result<KeyFile, String> {
        Ok(KeyFile {
            name: j["name"].as_str().ok_or("name")?.to_string(),
            ed_seed: parse_hex32(j["ed_seed"].as_str().ok_or("ed_seed")?)?,
            ml_seed: parse_hex32(j["ml_seed"].as_str().ok_or("ml_seed")?)?,
            seat: j["seat"].as_u64(),
            member: j["member"].as_u64(),
            share: match j["share"].as_str() {
                Some(s) => Some(parse_hex32(s)?),
                None => None,
            },
            local: if j["local"].is_object() {
                j["local"].clone()
            } else {
                json!({})
            },
        })
    }
    pub fn path(demo: &Path, name: &str) -> PathBuf {
        demo.join("keys").join(format!("{name}.json"))
    }
    pub fn load(demo: &Path, name: &str) -> Result<KeyFile, String> {
        note_legacy(demo);
        let p = Self::path(demo, name);
        let t = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        Self::from_json(&serde_json::from_str(&t).map_err(|e| e.to_string())?)
    }
    pub fn save(&self, demo: &Path) -> Result<(), String> {
        let p = Self::path(demo, &self.name);
        std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(&self.to_json()).unwrap())
            .map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
    }
}

/// A forum chain made before the rebrand (its demo seed starts with `zkf-`) derived the keys below from `zkfdemo_*`
/// labels; its genesis holds the public halves, so its validators and arbiters must derive them the same way.
static LEGACY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Reads the demo seed once per key load: a pre-rebrand chain switches the derivation labels to `zkfdemo_*`.
pub fn note_legacy(demo: &Path) {
    let legacy = std::fs::read_to_string(demo.join("demo.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|j| j["seed"].as_str().map(|x| x.starts_with("zkf-")))
        .unwrap_or(false);
    if legacy {
        LEGACY.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The derivation label: the current one, or the pre-rebrand one on a legacy chain.
fn lbl(new: &'static str, old: &'static str) -> &'static str {
    if LEGACY.load(std::sync::atomic::Ordering::Relaxed) {
        old
    } else {
        new
    }
}

pub fn validator_name(seat: u64) -> String {
    format!("validator{seat}")
}

/// Builds the demo genesis and the validator/committee key files (not saved).
pub fn demo_genesis(seed: &str, params: Params) -> Result<(Genesis, Vec<KeyFile>), String> {
    demo_genesis_with(seed, params, TREASURY_UFVK, ANCHOR_IVK, DEVNET_NAME)
}

/// Same, with a given treasury UFVK and network name (real Zcash mode: the real UFVK binds the treasury).
pub fn demo_genesis_with(
    seed: &str,
    params: Params,
    treasury_ufvk: &str,
    anchor_ivk: &str,
    name: &str,
) -> Result<(Genesis, Vec<KeyFile>), String> {
    demo_genesis_full(seed, params, treasury_ufvk, anchor_ivk, name, false)
}

/// Arbiters of the D-84 demo registry (`arbiter0..2`), registered in genesis.
pub const N_ARBITERS: u64 = 3;
/// `t_seal` of the demo escrow config: validator seats needed to open a seal / release seat 3.
pub const ESCROW_T_SEAL: u64 = 2;

pub fn arbiter_name(i: u64) -> String {
    format!("arbiter{i}")
}

/// D-84 KEM key (ML-KEM-1024 + X25519) of a validator or an arbiter. **Demo simplification:** derived from the
/// key file's seeds (i.e. from the demo seed), like every other devnet key; a real node generates it at random.
/// А-84 (§15.17): the member secret behind zero-knowledge ballots (kept with the key, never sent).
pub fn rep_secret(kf: &KeyFile) -> zbond_zkrep::Dg {
    zbond_gov_core::escrow::zk_secret(&h_parts(lbl("zbonddemo_rep", "zkfdemo_rep"), &[&kf.ed_seed, &kf.ml_seed]))
}

/// A throwaway identity for one anonymous ballot: unlinkable to the member without its secret.
pub fn anon_key(kf: &KeyFile, ctx: &[u8]) -> HybridKey {
    HybridKey::from_seeds(
        h_parts(lbl("zbonddemo_anon_e", "zkfdemo_anon_ed"), &[&kf.ed_seed, &kf.ml_seed, ctx]),
        h_parts(lbl("zbonddemo_anon_m", "zkfdemo_anon_ml"), &[&kf.ed_seed, &kf.ml_seed, ctx]),
    )
}

pub fn kem_party(kf: &KeyFile) -> zbond_deal_chat::Party {
    zbond_deal_chat::Party::from_seed(&h_parts(lbl("zbonddemo_kem", "zkfdemo_kem"), &[&kf.ed_seed, &kf.ml_seed]))
}

/// Which escrow config the demo genesis carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscrowGenesis {
    /// No escrow config.
    No,
    /// D-84 sealed arbiter seat (`--escrow-sealed`): any registry arbiter can be drawn, no fee, no stake.
    Sealed,
    /// D-84 + D-86/D-87 (`--escrow-stake`): the arbiter sets a fee and must hold an active stake on Zcash to be drawn.
    Stake,
}

impl From<bool> for EscrowGenesis {
    fn from(b: bool) -> Self {
        if b {
            EscrowGenesis::Sealed
        } else {
            EscrowGenesis::No
        }
    }
}

/// Demo stake config (`--escrow-stake`): `s_min` 0.5 ZEC, `rho` 20 %, fee cap 10 %, `min_lock` 20 Zcash blocks.
pub const STAKE_S_MIN: u64 = 50_000_000;
pub const STAKE_RHO: u64 = 2_000;
pub const STAKE_FEE_MAX: u64 = 1_000;
pub const STAKE_MIN_LOCK: u64 = 20;
/// `EscrowCfg.4` (§15.13, D-90): an assigned case without `EscrowDone` stops holding its arbiter's capacity, and a seal
/// without its pair is dropped, after 6 days of 3 s forum blocks (`T_single` 5 days + 1 day for the reveal).
pub const T_CASE_BLOCKS: u64 = 172_800;
/// `EscrowCfg.5` (§15.14, D-94): the arbiter lottery waits for the hash of Zcash block `zc_tip + 3` at the dispute.
/// A real network takes more than the lag of the consensus Zcash view behind the real tip (`zc_conf` + margin).
/// `ZBOND_DEMO_BEACON_K` raises it at `zbond genesis` (never lowers it): on the public testnet blocks come in bursts, and
/// the validators of the demo must see the dispute before block `z` exists (А-38.1, А-70).
pub const BEACON_K: u64 = 3;

fn beacon_k() -> u64 {
    std::env::var("ZBOND_DEMO_BEACON_K")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&k| k >= BEACON_K)
        .unwrap_or(BEACON_K)
}
/// `EscrowCfg.6` (§15.15, D-93): seat-key epoch of 120 forum blocks (1 min at the e2e's 0.5 s blocks, 6 min at 3 s) —
/// short so that the e2e shows a rotation; a real network takes about a day. `ZBOND_DEMO_EPOCH_LEN` overrides it at
/// `zbond genesis` (the live e2e takes longer epochs: each CLI step there replays the chain and spans many blocks).
pub const EPOCH_LEN_BLOCKS: u64 = 120;

/// А-80 (§15.16): open arbiter election. Demo defaults: 1 completed deal to stand or vote, 2 yes votes, 40 blocks
/// (~2 min); `ZBOND_DEMO_ELECT=deals,quorum,window` overrides. Mainnet plan: 3 counterparties, 5 votes, 1 day.
fn elect_cfg() -> zbond_gov_core::escrow::ElectCfg {
    let v: Vec<u64> = std::env::var("ZBOND_DEMO_ELECT")
        .unwrap_or_default()
        .split(',')
        .filter_map(|x| x.trim().parse().ok())
        .filter(|x| *x > 0)
        .collect();
    let (deals, quorum, window) = match v[..] {
        [d, q, w] => (d, q, w),
        _ => (1, 2, 40),
    };
    zbond_gov_core::escrow::ElectCfg {
        deals,
        quorum,
        window,
        min_zat: None,
        probation: Some(3),
        zk: std::env::var("ZBOND_DEMO_ELECT_ZK").map_or(true, |v| v != "0"),
        // А-92: `ZBOND_DEMO_ELECT_COLD=1` — anyone may stand and serve at once while nobody can vote
        cold: std::env::var("ZBOND_DEMO_ELECT_COLD").as_deref() == Ok("1"),
    }
}

fn epoch_len_blocks() -> u64 {
    std::env::var("ZBOND_DEMO_EPOCH_LEN")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&l| l > 0)
        .unwrap_or(EPOCH_LEN_BLOCKS)
}

/// secp256k1 key of a key file for the Zcash stake scripts (D-87): a validator's committee key, an arbiter's stake
/// key. **Demo simplification:** derived from the key file's seeds (i.e. from the demo seed), like the KEM keys.
pub fn stake_secret(kf: &KeyFile) -> secp256k1::SecretKey {
    let mut ctr = 0u8;
    loop {
        let b = h_parts(lbl("zbonddemo_stake", "zkfdemo_stk_secp"), &[&kf.ed_seed, &kf.ml_seed, &[ctr]]);
        if let Ok(k) = secp256k1::SecretKey::from_secret_bytes(b) {
            return k;
        }
        ctr += 1;
    }
}

pub fn stake_public(kf: &KeyFile) -> [u8; 33] {
    secp256k1::PublicKey::from_secret_key(&stake_secret(kf)).serialize()
}

/// The demo genesis; with `escrow`, also the D-84 escrow config (validator KEM keys, arbiter registry `arbiter0..2`,
/// registered in genesis) and the arbiters' key files.
pub fn demo_genesis_full(
    seed: &str,
    params: Params,
    treasury_ufvk: &str,
    anchor_ivk: &str,
    name: &str,
    escrow: impl Into<EscrowGenesis>,
) -> Result<(Genesis, Vec<KeyFile>), String> {
    let mode = escrow.into();
    let s = hq_parts("zbonddemo_comm_s", &[seed.as_bytes()]);
    let coeffs: Vec<Scalar> = (1..COMMITTEE_T)
        .map(|k| hq_parts("zbonddemo_comm_c", &[seed.as_bytes(), &k.to_le_bytes()]))
        .collect();
    let shares = shamir_split(&s, &coeffs, N_VALIDATORS);
    let mut files = vec![];
    for seat in 0..N_VALIDATORS {
        let mut k = KeyFile::derive(seed, &validator_name(seat));
        k.seat = Some(seat);
        k.member = Some(seat + 1);
        k.share = Some(encode_scalar(&shares[seat as usize]));
        files.push(k);
    }
    let keys: Vec<HybridKey> = files.iter().map(|f| f.key()).collect();
    let committee = Committee {
        t: COMMITTEE_T,
        pk: encode_point(&(gen() * s)),
        members: files
            .iter()
            .zip(&keys)
            .map(|(f, k)| Member {
                index: f.member.unwrap(),
                id: k.id(),
                pk_i: encode_point(&(gen() * f.share_scalar().unwrap())),
            })
            .collect(),
    };
    let mut ids: Vec<([u8; 32], Vec<u8>)> =
        keys.iter().map(|k| (k.ed_pk(), k.mldsa_pk())).collect();
    let cfg = if mode != EscrowGenesis::No {
        let arbs: Vec<KeyFile> = (0..N_ARBITERS)
            .map(|i| KeyFile::derive(seed, &arbiter_name(i)))
            .collect();
        // `ZBOND_ONLY_EXTRA_ARBITERS=1` (a public chain of real arbiters only): the demo arbiters are not even members
        let only_extra = std::env::var("ZBOND_ONLY_EXTRA_ARBITERS").as_deref() == Ok("1")
            && std::env::var("ZBOND_EXTRA_ARBITERS").is_ok();
        if !only_extra {
            ids.extend(arbs.iter().map(|a| (a.key().ed_pk(), a.key().mldsa_pk())));
        }
        let cfg = zbond_gov_core::escrow::EscrowCfg {
            t_seal: ESCROW_T_SEAL,
            kem: files
                .iter()
                .map(kem_party)
                .map(|p| (p.public().ek.clone(), p.public().x_pk))
                .collect(),
            arbiters: arbs
                .iter()
                .filter(|_| !only_extra)
                .map(|a| {
                    (
                        a.key().id(),
                        kem_party(a).public().ek.clone(),
                        kem_party(a).public().x_pk,
                    )
                })
                .collect(),
            stake: (mode == EscrowGenesis::Stake).then(|| zbond_gov_core::escrow::StakeCfg {
                // `ZBOND_DEMO_STAKE_MIN` (zat): a smaller minimal stake for testnet faucets
                s_min: std::env::var("ZBOND_DEMO_STAKE_MIN")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .filter(|v| *v > 0)
                    .unwrap_or(STAKE_S_MIN),
                rho: STAKE_RHO,
                fee_max: STAKE_FEE_MAX,
                committee: files.iter().map(stake_public).collect(),
                min_lock: STAKE_MIN_LOCK,
            }),
            t_case: Some(T_CASE_BLOCKS),
            beacon_k: Some(beacon_k()),
            epoch_len: Some(epoch_len_blocks()),
            elect: Some(elect_cfg()),
        };
        files.extend(arbs);
        let mut cfg = cfg;
        // Demo only: arbiters whose keys live elsewhere (a zbondd in a browser), appended after `arbiter0..2` and
        // registered in genesis, from `ZBOND_EXTRA_ARBITERS` = a JSON file `[{"ed_pk","mldsa_pk","ek","x_pk"}]` (hex).
        if let Ok(path) = std::env::var("ZBOND_EXTRA_ARBITERS") {
            // `ZBOND_ONLY_EXTRA_ARBITERS=1`: the lottery draws only from these (a live test of one zbondd arbiter);
            // arbiter0..2 keep their key files and IDs but are not in the arbiter registry.
            if only_extra {
                cfg.arbiters.clear();
            }
            for (ed, ml, ek, x) in extra_arbiters(&path)? {
                let id = zbond_gov_core::state::identity_id(&ed, &ml);
                ids.push((ed, ml));
                cfg.arbiters.push((id, ek, x));
            }
        }
        Some(cfg)
    } else {
        None
    };
    let g = Genesis::build_with_escrow(
        params,
        ids,
        keys.iter().map(|k| k.id()).collect(),
        committee,
        vec![],
        treasury_ufvk,
        anchor_ivk,
        name,
        cfg.as_ref(),
    )
    // А-30.10: the anchor period is part of the chain (genesis field 8), not a per-process flag
    // ZBOND_DEMO_ANCHOR_EVERY: a longer period for a public testnet chain (each anchor is a Zcash transaction fee)
    .and_then(|g| {
        let n = std::env::var("ZBOND_DEMO_ANCHOR_EVERY")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|n| *n >= 1)
            .unwrap_or(crate::node::ANCHOR_EVERY);
        g.with_anchor_every(n)
    })
    .map_err(|c| format!("genesis rejected: 0x{c:04X}"))?;
    Ok((g, files))
}

/// Loads `<demo>/genesis.cbor`.
pub fn load_genesis(path: &Path) -> Result<Genesis, String> {
    let b = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Genesis::from_cbor(&b).map_err(|c| format!("bad genesis 0x{c:04X}"))
}

/// Validator keys present in a demo key directory: `(seat, key)`, checked against genesis.
pub fn load_validator_keys(demo: &Path, g: &Genesis) -> Vec<(u64, HybridKey)> {
    let mut out = vec![];
    for seat in 0..g.n_validators() {
        if let Ok(k) = KeyFile::load(demo, &validator_name(seat)) {
            let hk = k.key();
            if hk.id() == g.validators[seat as usize] {
                out.push((seat, hk));
            }
        }
    }
    out
}

/// Public keys of extra arbiters (see `demo_genesis_full`): `(ed_pk, mldsa_pk, ek, x_pk)`.
#[allow(clippy::type_complexity)]
fn extra_arbiters(path: &str) -> Result<Vec<([u8; 32], Vec<u8>, Vec<u8>, [u8; 32])>, String> {
    let j: serde_json::Value = serde_json::from_slice(
        &std::fs::read(path).map_err(|e| format!("ZBOND_EXTRA_ARBITERS {path}: {e}"))?,
    )
    .map_err(|e| format!("ZBOND_EXTRA_ARBITERS {path}: {e}"))?;
    let hx = |a: &serde_json::Value, k: &str| -> Result<Vec<u8>, String> {
        hex::decode(a[k].as_str().ok_or(format!("ZBOND_EXTRA_ARBITERS: {k}"))?)
            .map_err(|e| format!("ZBOND_EXTRA_ARBITERS {k}: {e}"))
    };
    let mut out = vec![];
    for a in j.as_array().ok_or("ZBOND_EXTRA_ARBITERS: not a list")? {
        let ed: [u8; 32] = hx(a, "ed_pk")?.try_into().map_err(|_| "ed_pk length")?;
        let x: [u8; 32] = hx(a, "x_pk")?.try_into().map_err(|_| "x_pk length")?;
        out.push((ed, hx(a, "mldsa_pk")?, hx(a, "ek")?, x));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_genesis_is_deterministic_and_valid() {
        let (g1, f1) = demo_genesis("t", demo_params()).unwrap();
        let (g2, _) = demo_genesis("t", demo_params()).unwrap();
        assert_eq!(g1.chain_id(), g2.chain_id());
        assert_eq!(f1.len(), 3);
        let k = KeyFile::from_json(&f1[1].to_json()).unwrap();
        assert_eq!(k.key().id(), g1.validators[1]);
        assert_eq!(g1.member(2).unwrap().0, g1.validators[1]);
    }
}
