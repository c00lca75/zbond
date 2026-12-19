//! Treasury keys on the testnet: FROST 2-of-3 by local DKG → Orchard/Ironwood FVK → testnet UFVK and UA.
//!
//! Construction (`escrow-sdk/spec/zcash-integration.md` §6.1, ZIP-312 key shape):
//! 1. `zbond_zcash_tx::frost::dkg_local` (RedPallas, FROST(Pallas, BLAKE2b-512)) for seats 1..3, threshold 2;
//!    a group key with odd ỹ is rejected by the layer and the DKG is rerun;
//! 2. `ak` = the group verifying key; `nk` (Pallas base) and `rivk` (Pallas scalar) fresh from the OS RNG;
//!    `FullViewingKey::from_bytes(ak ‖ nk ‖ rivk)` (orchard's own validity checks, retried on the negligible
//!    `ivk ∈ {0, ⊥}` case); the FVK's `ak` must equal the group key byte for byte;
//! 3. UFVK = `UnifiedFullViewingKey::from_orchard_fvk` (zcash_keys `unstable-frost`), UA = Orchard receiver at
//!    diversifier index 0, both encoded for the **testnet** and decoded back before anything is written.
//!
//! Files (`keygen --out DIR`, DIR mode 0700, nothing overwritten):
//! - `seat-N.share.json` (0600): FROST `KeyPackage` of seat N — the spend authority, one per holder;
//! - `public-package.json` (0644): FROST `PublicKeyPackage` (group key, verifying shares);
//! - `treasury.public.json` (0644): network, UA, UFVK, birthday, group key — safe to publish (the UFVK goes into
//!   the devnet genesis anyway, D-19).
//!
//! Honest limits: the "DKG" runs in one process, so this machine sees all three shares at creation — it is a
//! trusted dealer in effect; spreading the share files to three holders is a manual step. Spending (step 2) is
//! not implemented.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use orchard::keys::{FullViewingKey, Scope};
use rand::rngs::OsRng;
use rand::RngCore;
use serde_json::{json, Value as J};
use zbond_zcash_tx::frost;
use zcash_keys::address::UnifiedAddress;
use zcash_keys::keys::UnifiedFullViewingKey;
use zcash_protocol::consensus::Network;

use crate::network::ZNet;
use crate::Error;

pub const SEATS: u16 = 3;
pub const MIN_SIGNERS: u16 = 2;
pub const PUBLIC_FILE: &str = "treasury.public.json";
pub const PUBLIC_PACKAGE_FILE: &str = "public-package.json";
pub const FORMAT: &str = "zbond-testnet-treasury-v1";

pub fn share_file(seat: u16) -> String {
    format!("seat-{seat}.share.json")
}

/// The publishable part of the treasury.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreasuryPublic {
    pub net: ZNet,
    pub ua: String,
    pub ufvk: String,
    pub birthday: u64,
    pub group_vk: [u8; 32],
}

impl TreasuryPublic {
    pub fn to_json(&self) -> J {
        let mut j = json!({
            "format": FORMAT,
            "ua": self.ua,
            "ufvk": self.ufvk,
            "birthday": self.birthday,
            "group_vk": hex::encode(self.group_vk),
            "frost": {"min_signers": MIN_SIGNERS, "participants": SEATS, "ciphersuite": "FROST(Pallas, BLAKE2b-512) / RedPallas SpendAuth", "dkg": "local (one process)"},
            "note": "public: UA, UFVK (viewing key, published in the devnet genesis), birthday. Key shares are NOT here.",
        });
        for (k, v) in self.net.to_json().as_object().into_iter().flatten() {
            j[k] = v.clone();
        }
        j
    }

    /// Parses and re-validates (testnet UFVK; UA = its Orchard address 0; `ak` = group key).
    pub fn from_json(j: &J) -> Result<Self, Error> {
        let s = |k: &str| {
            j[k].as_str()
                .ok_or_else(|| Error::Keys(format!("{k} missing")))
        };
        if !crate::format_ok(FORMAT, j["format"].as_str()) {
            return Err(Error::Keys(format!("not a {FORMAT} treasury file")));
        }
        let net = ZNet::from_args(
            j["network"].as_str().unwrap_or(""),
            j["activations"].as_str(),
        )
        .map_err(|e| Error::Keys(e.to_string()))?;
        let vk = hex::decode(s("group_vk")?).map_err(|_| Error::Keys("group_vk hex".into()))?;
        let p = TreasuryPublic {
            net,
            ua: s("ua")?.to_string(),
            ufvk: s("ufvk")?.to_string(),
            birthday: j["birthday"]
                .as_u64()
                .ok_or_else(|| Error::Keys("birthday missing".into()))?,
            group_vk: vk
                .try_into()
                .map_err(|_| Error::Keys("group_vk length".into()))?,
        };
        let fvk = fvk_from_ufvk(&p.net, &p.ufvk)?;
        if fvk.to_bytes()[..32] != p.group_vk {
            return Err(Error::Keys("UFVK's ak is not the FROST group key".into()));
        }
        check_ua(&p.net, &p.ua, &fvk.address_at(0u32, Scope::External))?;
        let nu7 = p
            .net
            .nu7_activation()
            .ok_or_else(|| Error::Keys("NU7 is not active on this network".into()))?;
        if p.birthday < nu7 {
            return Err(Error::Keys(format!(
                "birthday {} is before NU7 activation {nu7}",
                p.birthday
            )));
        }
        Ok(p)
    }

    pub fn fvk(&self) -> Result<FullViewingKey, Error> {
        fvk_from_ufvk(&self.net, &self.ufvk)
    }
}

/// Orchard FVK from a UFVK string of `net` (a UFVK of any other network, mainnet included, is refused by the
/// decoder's network check).
pub fn fvk_from_ufvk(net: &ZNet, ufvk: &str) -> Result<FullViewingKey, Error> {
    let k =
        UnifiedFullViewingKey::decode(net, ufvk).map_err(|e| Error::Keys(format!("UFVK: {e}")))?;
    k.orchard()
        .cloned()
        .ok_or_else(|| Error::Keys("UFVK has no Orchard component".into()))
}

/// UA encoding of an Orchard receiver for `net`.
pub fn encode_ua(net: &ZNet, addr: &orchard::Address) -> Result<String, Error> {
    UnifiedAddress::from_receivers(Some(*addr), None, None, None, None)
        .map(|ua| ua.encode(net))
        .ok_or_else(|| Error::Keys("UA without receivers".into()))
}

/// Cross-check of an encoded UA: network prefix (`utest1` / `uregtest1`), decode on `net` → same Orchard receiver,
/// decoding as any other network (mainnet included) fails, the generic parser agrees it can receive Orchard + memo.
pub fn check_ua(net: &ZNet, ua: &str, expect: &orchard::Address) -> Result<(), Error> {
    if !ua.starts_with(net.ua_prefix()) {
        return Err(Error::Keys(format!(
            "UA does not carry the {} prefix {}",
            net.name(),
            net.ua_prefix()
        )));
    }
    let d = UnifiedAddress::decode(net, ua).map_err(|e| Error::Keys(format!("UA decode: {e}")))?;
    if d.orchard() != Some(expect) {
        return Err(Error::Keys(
            "UA round trip: Orchard receiver differs".into(),
        ));
    }
    let others: [&dyn Fn() -> bool; 3] = [
        &|| UnifiedAddress::decode(&Network::MainNetwork, ua).is_ok(),
        &|| !matches!(net, ZNet::Test) && UnifiedAddress::decode(&Network::TestNetwork, ua).is_ok(),
        &|| {
            matches!(net, ZNet::Test)
                && UnifiedAddress::decode(&ZNet::Regtest(crate::network::regtest_default()), ua)
                    .is_ok()
        },
    ];
    if others.iter().any(|f| f()) {
        return Err(Error::Keys("UA also decodes on another network".into()));
    }
    let z = zcash_address::ZcashAddress::try_from_encoded(ua)
        .map_err(|e| Error::Keys(format!("UA parse: {e}")))?;
    if !z.can_receive_as(zcash_protocol::PoolType::ORCHARD) || !z.can_receive_memo() {
        return Err(Error::Keys("UA cannot receive Orchard with memo".into()));
    }
    Ok(())
}

/// Uniform-enough canonical field element: 254 random bits (< p and < q of Pallas; bias ≤ 2⁻¹²⁶).
fn random_254(rng: &mut OsRng) -> [u8; 32] {
    let mut b = [0u8; 32];
    rng.fill_bytes(&mut b);
    b[31] &= 0x3F;
    b
}

/// FVK with `ak` = `group_vk` and fresh `nk`, `rivk`.
pub fn fvk_for_group_key(group_vk: &[u8; 32], rng: &mut OsRng) -> Result<FullViewingKey, Error> {
    for _ in 0..16 {
        let mut raw = [0u8; 96];
        raw[..32].copy_from_slice(group_vk);
        raw[32..64].copy_from_slice(&random_254(rng));
        raw[64..].copy_from_slice(&random_254(rng));
        if let Some(fvk) = FullViewingKey::from_bytes(&raw) {
            if fvk.to_bytes()[..32] != group_vk[..] {
                return Err(Error::Keys("FVK ak differs from the group key".into()));
            }
            return Ok(fvk);
        }
    }
    Err(Error::Keys(
        "group key is not a valid spend validating key".into(),
    ))
}

/// Result of [`generate`] (in memory; [`write`] puts it on disk).
pub struct Generated {
    pub public: TreasuryPublic,
    pub shares: Vec<(u16, frost::KeyPackage)>,
    pub pkp: frost::PublicKeyPackage,
}

/// DKG 2-of-3 + FVK + UFVK/UA, all cross-checked, plus a 2-of-3 FROST test signature under the group key.
pub fn generate(net: ZNet, birthday: u64) -> Result<Generated, Error> {
    let mut rng = OsRng;
    let ids: Vec<frost::ParticipantId> = (1..=SEATS)
        .map(frost::participant)
        .collect::<Result<_, _>>()
        .map_err(|e| Error::Keys(e.to_string()))?;
    let th = frost::Threshold::new(MIN_SIGNERS, SEATS).map_err(|e| Error::Keys(e.to_string()))?;
    let mut res = None;
    for _ in 0..64 {
        match frost::dkg_local(th, &ids, &mut rng) {
            Ok(r) => {
                res = Some(r);
                break;
            }
            // odd ỹ of the group key: Orchard needs ỹ = 0 — rerun (≈ ½ of runs)
            Err(zbond_zcash_tx::TxError::Frost(m)) if m.contains("odd y") => continue,
            Err(e) => return Err(Error::Keys(format!("DKG: {e}"))),
        }
    }
    let (kps, pkp) =
        res.ok_or_else(|| Error::Keys("DKG: no even-ỹ group key in 64 runs".into()))?;
    let group_vk = frost::verifying_key(&pkp).map_err(|e| Error::Keys(e.to_string()))?;
    let fvk = fvk_for_group_key(&group_vk, &mut rng)?;
    let ufvk = UnifiedFullViewingKey::from_orchard_fvk(fvk.clone())
        .map_err(|e| Error::Keys(format!("UFVK: {e:?}")))?
        .encode(&net)
        .map_err(|e| Error::Keys(format!("UFVK encode: {e:?}")))?;
    if !ufvk.starts_with(net.ufvk_prefix()) {
        return Err(Error::Keys(format!("UFVK lacks the {} prefix", net.name())));
    }
    if fvk_from_ufvk(&net, &ufvk)?.to_bytes() != fvk.to_bytes() {
        return Err(Error::Keys("UFVK round trip differs".into()));
    }
    if UnifiedFullViewingKey::decode(&Network::MainNetwork, &ufvk).is_ok() {
        return Err(Error::Keys("UFVK decodes as mainnet".into()));
    }
    let addr = fvk.address_at(0u32, Scope::External);
    let ua = encode_ua(&net, &addr)?;
    check_ua(&net, &ua, &addr)?;
    let shares: Vec<(u16, frost::KeyPackage)> = (1..=SEATS).zip(kps).collect();
    self_test_signature(&shares, &pkp, &group_vk)?;
    Ok(Generated {
        public: TreasuryPublic {
            net,
            ua,
            ufvk,
            birthday,
            group_vk,
        },
        shares,
        pkp,
    })
}

/// Seats 1 and 3 sign a random 32-byte message; the aggregate verifies under `ak` with `reddsa` SpendAuth.
fn self_test_signature(
    shares: &[(u16, frost::KeyPackage)],
    pkp: &frost::PublicKeyPackage,
    ak: &[u8; 32],
) -> Result<(), Error> {
    let mut rng = OsRng;
    let mut msg = [0u8; 32];
    rng.fill_bytes(&mut msg);
    let chosen: Vec<&frost::KeyPackage> = shares
        .iter()
        .filter(|(s, _)| *s != 2)
        .map(|(_, k)| k)
        .collect();
    let mut nonces = vec![];
    let mut comms = BTreeMap::new();
    for kp in &chosen {
        let (n, c) = frost::round1_commit(kp, &mut rng);
        comms.insert(*kp.identifier(), c);
        nonces.push(n);
    }
    let mut sigs = BTreeMap::new();
    for (kp, n) in chosen.iter().zip(nonces) {
        sigs.insert(
            *kp.identifier(),
            frost::round2_sign(&msg, &comms, n, kp).map_err(|e| Error::Keys(e.to_string()))?,
        );
    }
    let sig = frost::aggregate(&msg, &comms, &sigs, pkp, MIN_SIGNERS)
        .map_err(|e| Error::Keys(e.to_string()))?;
    let b = frost::sig_to_bytes(&sig).map_err(|e| Error::Keys(e.to_string()))?;
    frost::verify(*ak, &msg, &b)
        .map_err(|_| Error::Keys("FROST self-test signature does not verify under ak".into()))
}

#[cfg(unix)]
fn open_new(path: &Path, mode: u32) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
}

#[cfg(not(unix))]
fn open_new(path: &Path, _mode: u32) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

fn write_file(path: &Path, bytes: &[u8], mode: u32) -> Result<(), Error> {
    let mut f =
        open_new(path, mode).map_err(|e| Error::Keys(format!("{}: {e}", path.display())))?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|e| Error::Keys(format!("{}: {e}", path.display())))
}

/// Creates `path` with `mode` and writes `bytes`; refuses to overwrite.
pub fn write_new(path: &Path, bytes: &[u8], mode: u32) -> Result<(), Error> {
    write_file(path, bytes, mode)
}

/// A secret file must be readable by the owner only (mode & 077 = 0).
pub fn check_private(path: &Path) -> Result<(), Error> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(path)
            .map_err(|e| Error::Keys(format!("{}: {e}", path.display())))?
            .permissions()
            .mode();
        if mode & 0o077 != 0 {
            return Err(Error::Keys(format!(
                "{} has mode {:o}: secret files must be 0600 (chmod 600)",
                path.display(),
                mode & 0o777
            )));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Orchard receiver of a UA of `net` (a UA of any other network, mainnet included, is refused by the decoder).
pub fn decode_orchard_ua(net: &ZNet, ua: &str) -> Result<orchard::Address, Error> {
    let d = UnifiedAddress::decode(net, ua.trim())
        .map_err(|e| Error::Keys(format!("UA decode ({}): {e}", net.name())))?;
    d.orchard()
        .copied()
        .ok_or_else(|| Error::Keys("UA has no Orchard receiver".into()))
}

/// Key directory of a treasury public file path (the file's directory, or the directory itself).
pub fn key_dir(path: &Path) -> PathBuf {
    if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// Loads the FROST public key package and checks it is this treasury's (`group_vk`).
pub fn load_public_package(
    dir: &Path,
    group_vk: &[u8; 32],
) -> Result<frost::PublicKeyPackage, Error> {
    let p = dir.join(PUBLIC_PACKAGE_FILE);
    let t =
        std::fs::read_to_string(&p).map_err(|e| Error::Keys(format!("{}: {e}", p.display())))?;
    let j: J = serde_json::from_str(&t).map_err(|e| Error::Keys(e.to_string()))?;
    let raw = hex::decode(j["public_key_package"].as_str().unwrap_or(""))
        .map_err(|_| Error::Keys("public_key_package hex".into()))?;
    let pkp = frost::PublicKeyPackage::deserialize(&raw)
        .map_err(|e| Error::Keys(format!("public_key_package: {e}")))?;
    if &frost::verifying_key(&pkp).map_err(|e| Error::Keys(e.to_string()))? != group_vk {
        return Err(Error::Keys(
            "public key package belongs to another group key".into(),
        ));
    }
    Ok(pkp)
}

/// Writes the key directory. Refuses a non-empty `dir`; never overwrites.
pub fn write(dir: &Path, g: &Generated) -> Result<(), Error> {
    if dir.exists()
        && std::fs::read_dir(dir)
            .map_err(|e| Error::Keys(e.to_string()))?
            .next()
            .is_some()
    {
        return Err(Error::Keys(format!(
            "{} is not empty: refusing to overwrite treasury keys",
            dir.display()
        )));
    }
    std::fs::create_dir_all(dir).map_err(|e| Error::Keys(format!("{}: {e}", dir.display())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| Error::Keys(e.to_string()))?;
    }
    for (seat, kp) in &g.shares {
        let bytes = kp
            .serialize()
            .map_err(|e| Error::Keys(format!("share serialize: {e}")))?;
        let j = json!({
            "format": "zbond-testnet-frost-share-v1",
            "network": g.public.net.name(),
            "seat": seat,
            "identifier": hex::encode(kp.identifier().serialize()),
            "group_vk": hex::encode(g.public.group_vk),
            "key_package": hex::encode(bytes),
            "warning": "SECRET: FROST signing share of the testnet treasury. One holder per seat; never commit, never send.",
        });
        write_file(
            &dir.join(share_file(*seat)),
            serde_json::to_string_pretty(&j).unwrap().as_bytes(),
            0o600,
        )?;
    }
    let pkp = g
        .pkp
        .serialize()
        .map_err(|e| Error::Keys(format!("public package: {e}")))?;
    let j = json!({"format": "zbond-testnet-frost-public-v1", "public_key_package": hex::encode(pkp), "group_vk": hex::encode(g.public.group_vk)});
    write_file(
        &dir.join(PUBLIC_PACKAGE_FILE),
        serde_json::to_string_pretty(&j).unwrap().as_bytes(),
        0o644,
    )?;
    write_file(
        &dir.join(PUBLIC_FILE),
        serde_json::to_string_pretty(&g.public.to_json())
            .unwrap()
            .as_bytes(),
        0o644,
    )
}

/// Loads `treasury.public.json` from a file or a key directory.
pub fn load_public(path: &Path) -> Result<TreasuryPublic, Error> {
    let p: PathBuf = if path.is_dir() {
        path.join(PUBLIC_FILE)
    } else {
        path.to_path_buf()
    };
    let t =
        std::fs::read_to_string(&p).map_err(|e| Error::Keys(format!("{}: {e}", p.display())))?;
    TreasuryPublic::from_json(
        &serde_json::from_str(&t).map_err(|e| Error::Keys(format!("{}: {e}", p.display())))?,
    )
}

/// Share files present in `dir` must be readable by the owner only (mode & 077 = 0).
pub fn check_share_permissions(dir: &Path) -> Result<usize, Error> {
    let mut n = 0;
    for seat in 1..=SEATS {
        let p = dir.join(share_file(seat));
        if !p.exists() {
            continue;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&p)
                .map_err(|e| Error::Keys(e.to_string()))?
                .permissions()
                .mode();
            if mode & 0o077 != 0 {
                return Err(Error::Keys(format!(
                    "{} has mode {:o}: shares must be 0600 (chmod 600)",
                    p.display(),
                    mode & 0o777
                )));
            }
        }
        n += 1;
    }
    Ok(n)
}

/// Loads one share and checks it belongs to the treasury (`group_vk`) — for step 2 and the tests.
pub fn load_share(dir: &Path, seat: u16, group_vk: &[u8; 32]) -> Result<frost::KeyPackage, Error> {
    check_share_permissions(dir)?;
    let p = dir.join(share_file(seat));
    let t =
        std::fs::read_to_string(&p).map_err(|e| Error::Keys(format!("{}: {e}", p.display())))?;
    let j: J = serde_json::from_str(&t).map_err(|e| Error::Keys(e.to_string()))?;
    let raw = hex::decode(j["key_package"].as_str().unwrap_or(""))
        .map_err(|_| Error::Keys("key_package hex".into()))?;
    let kp = frost::KeyPackage::deserialize(&raw)
        .map_err(|e| Error::Keys(format!("key_package: {e}")))?;
    let vk = kp
        .verifying_key()
        .serialize()
        .map_err(|e| Error::Keys(e.to_string()))?;
    if vk.as_slice() != group_vk {
        return Err(Error::Keys(format!(
            "seat {seat} share belongs to another group key"
        )));
    }
    Ok(kp)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("zbond-testnet-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn keygen_roundtrip_and_files() {
        let g = generate(ZNet::Test, 4_741_452).unwrap();
        let p = &g.public;
        assert!(p.ua.starts_with("utest1") && p.ufvk.starts_with("uviewtest1"));
        let fvk = p.fvk().unwrap();
        assert_eq!(fvk.to_bytes()[..32], p.group_vk, "ak = FROST group key");
        check_ua(&p.net, &p.ua, &fvk.address_at(0u32, Scope::External)).unwrap();
        // a different FVK's address does not pass the cross-check
        let other = FullViewingKey::from(&orchard::keys::SpendingKey::from_bytes([7; 32]).unwrap());
        assert!(check_ua(&p.net, &p.ua, &other.address_at(0u32, Scope::External)).is_err());

        let d = tmp("keygen");
        write(&d, &g).unwrap();
        assert_eq!(load_public(&d).unwrap(), *p);
        assert_eq!(check_share_permissions(&d).unwrap(), 3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |f: &str| std::fs::metadata(d.join(f)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&share_file(1)), 0o600);
            assert_eq!(mode(&share_file(3)), 0o600);
            assert_eq!(mode(PUBLIC_FILE), 0o644);
            assert_eq!(
                std::fs::metadata(&d).unwrap().permissions().mode() & 0o777,
                0o700
            );
            // a share made group-readable is refused
            std::fs::set_permissions(
                d.join(share_file(2)),
                std::fs::Permissions::from_mode(0o640),
            )
            .unwrap();
            assert!(check_share_permissions(&d).is_err());
            assert!(load_share(&d, 1, &p.group_vk).is_err());
            std::fs::set_permissions(
                d.join(share_file(2)),
                std::fs::Permissions::from_mode(0o600),
            )
            .unwrap();
        }
        let kp = load_share(&d, 2, &p.group_vk).unwrap();
        assert_eq!(kp.min_signers(), &MIN_SIGNERS);
        assert!(load_share(&d, 2, &[1; 32]).is_err());
        // never overwrite
        assert!(write(&d, &g).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn public_file_tampering_rejected() {
        let g = generate(ZNet::Test, 4_741_452).unwrap();
        let j = g.public.to_json();
        let mut bad = j.clone();
        bad["network"] = json!("main");
        assert!(TreasuryPublic::from_json(&bad).is_err());
        let mut bad = j.clone();
        bad["group_vk"] = json!(hex::encode([1u8; 32]));
        assert!(
            TreasuryPublic::from_json(&bad).is_err(),
            "ak must equal the group key"
        );
        let other = generate(ZNet::Test, 4_741_452).unwrap();
        let mut bad = j.clone();
        bad["ua"] = json!(other.public.ua);
        assert!(
            TreasuryPublic::from_json(&bad).is_err(),
            "UA must be the UFVK's address"
        );
        let mut bad = j.clone();
        bad["birthday"] = json!(100);
        assert!(TreasuryPublic::from_json(&bad).is_err());
        assert_eq!(TreasuryPublic::from_json(&j).unwrap(), g.public);
    }

    #[test]
    fn mainnet_ufvk_refused() {
        let fvk = FullViewingKey::from(&orchard::keys::SpendingKey::from_bytes([3; 32]).unwrap());
        let main = UnifiedFullViewingKey::from_orchard_fvk(fvk)
            .unwrap()
            .encode(&Network::MainNetwork)
            .unwrap();
        assert!(main.starts_with("uview1"));
        assert!(fvk_from_ufvk(&ZNet::Test, &main).is_err());
        assert!(fvk_from_ufvk(&ZNet::Regtest(crate::network::regtest_default()), &main).is_err());
    }

    #[test]
    fn regtest_keys_use_regtest_hrp() {
        let net = ZNet::from_args("regtest", Some("nu7=5")).unwrap();
        let g = generate(net, 7).unwrap();
        assert!(g.public.ua.starts_with("uregtest1"), "{}", g.public.ua);
        assert!(g.public.ufvk.starts_with("uviewregtest1"));
        let back = TreasuryPublic::from_json(&g.public.to_json()).unwrap();
        assert_eq!(back, g.public, "activations survive the JSON round trip");
        // a regtest UFVK is not a testnet one
        assert!(fvk_from_ufvk(&ZNet::Test, &g.public.ufvk).is_err());
        let fvk = g.public.fvk().unwrap();
        assert!(check_ua(
            &ZNet::Test,
            &g.public.ua,
            &fvk.address_at(0u32, Scope::External)
        )
        .is_err());
        // birthday before the configured NU7 activation is refused
        let mut j = g.public.to_json();
        j["birthday"] = json!(4);
        assert!(TreasuryPublic::from_json(&j).is_err());
    }
}
