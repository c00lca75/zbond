//! Single-key **member wallet** for the regtest demo (step 2): receives Ironwood funds and pays the treasury with
//! a **binary** forum memo (`h ‖ 0^480`), which text-only wallets (zingo) cannot send. Same PCZT pipeline as the
//! treasury payout ([`crate::spend`]), signed with an ordinary Orchard spend authorizing key.
//!
//! File (`wallet new --out FILE`): JSON with the network, the 32-byte Orchard spending key (hex) and a birthday;
//! mode 0600, never overwritten; loading refuses a file readable by group/others. **Regtest/testnet only** — the
//! network check of [`crate::lwd`] and the `uregtest1`/`utest1` encodings apply; mainnet is not representable.

use std::path::{Path, PathBuf};

use orchard::keys::{FullViewingKey, Scope, SpendAuthorizingKey, SpendingKey};
use orchard::Address;
use pczt::roles::signer::Signer;
use rand::RngCore;
use serde_json::{json, Value as J};

use crate::frost_spend::spends_to_sign;
use crate::lwd::LightwalletdSource;
use crate::network::ZNet;
use crate::spend::{self, Out, OwnedNote};
use crate::treasury;
use crate::Error;

pub const WALLET_FORMAT: &str = "zbond-testnet-member-wallet-v1";

pub struct MemberWallet {
    pub net: ZNet,
    sk: SpendingKey,
    pub birthday: u64,
    /// `<wallet file>.pending` (set by [`MemberWallet::load`]): nullifiers of notes spent by broadcast transactions
    /// that are not mined yet, with the transaction's expiry height. Coin selection skips them, so a second payment
    /// right after the first does not pick the same note (the mempool would refuse it as a double spend).
    pending: Option<PathBuf>,
}

/// Result of a payment.
#[derive(Clone, Debug)]
pub struct Sent {
    pub txid: [u8; 32],
    /// Ironwood action index of the payment output inside the transaction (the forum's `fee_ref.action_idx`).
    pub action_idx: u16,
    pub fee: u64,
    pub raw_len: usize,
    /// Expiry height of the transaction (it can no longer be mined after it).
    pub expiry_height: u64,
}

impl MemberWallet {
    pub fn generate(net: ZNet, birthday: u64) -> Self {
        loop {
            let mut b = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut b);
            if let Some(sk) = Option::from(SpendingKey::from_bytes(b)) {
                return MemberWallet {
                    net,
                    sk,
                    birthday,
                    pending: None,
                };
            }
        }
    }

    /// The wallet of an account: its spending key comes from the account's own 32-byte money seed (derived by the
    /// caller with its own domain, apart from the identity keys: invariant 2). The same account gives the same
    /// wallet, so a backup of the account brings the money back too.
    pub fn from_seed(net: ZNet, seed: &[u8; 32], birthday: u64) -> Self {
        let mut ctr = 0u32;
        loop {
            let mut h = blake3::Hasher::new_derive_key("ZKF_ZcashWallet_sk_v1");
            h.update(seed);
            h.update(&ctr.to_le_bytes());
            if let Some(sk) = Option::from(SpendingKey::from_bytes(*h.finalize().as_bytes())) {
                return MemberWallet {
                    net,
                    sk,
                    birthday,
                    pending: None,
                };
            }
            ctr += 1;
        }
    }

    pub fn fvk(&self) -> FullViewingKey {
        FullViewingKey::from(&self.sk)
    }

    /// The secp256k1 key of this wallet's arbiter stake on Zcash (D-87, [`crate::stake`]): the P2SH refund branch and
    /// the pre-signed penalties. Derived from the spending key with its own domain (BLAKE2b-256, personal
    /// `ZKF_StakeSecp256`), so it is a money key of this wallet, apart from the identity keys (invariant 2), and the
    /// same wallet file always gives the same stake key (a stake survives a restart and a restore of the wallet).
    pub fn stake_secret(&self) -> secp256k1::SecretKey {
        let mut ctr = 0u8;
        loop {
            let h = blake2b_simd::Params::new()
                .hash_length(32)
                .personal(b"ZKF_StakeSecp256")
                .to_state()
                .update(self.sk.to_bytes())
                .update(&[ctr])
                .finalize();
            let b: [u8; 32] = h.as_bytes().try_into().expect("32 bytes");
            if let Ok(k) = secp256k1::SecretKey::from_secret_bytes(b) {
                return k;
            }
            ctr = ctr.wrapping_add(1);
        }
    }

    /// Compressed public key of [`Self::stake_secret`] (`arb_pk` of the stake).
    pub fn stake_public(&self) -> [u8; 33] {
        crate::stake::public(&self.stake_secret())
    }

    pub fn address(&self) -> Address {
        self.fvk().address_at(0u32, Scope::External)
    }

    pub fn ua(&self) -> Result<String, Error> {
        treasury::encode_ua(&self.net, &self.address())
    }

    /// UFVK of the wallet (for an anchor wallet: the value fixed in the devnet genesis, `crate::anchor`).
    pub fn ufvk(&self) -> Result<String, Error> {
        crate::anchor::encode_ufvk(&self.net, &self.fvk())
    }

    pub fn save(&self, path: &Path) -> Result<(), Error> {
        if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(d).map_err(|e| Error::Keys(format!("{}: {e}", d.display())))?;
        }
        let mut j = json!({
            "format": WALLET_FORMAT,
            "spending_key": hex::encode(self.sk.to_bytes()),
            "birthday": self.birthday,
            "ua": self.ua()?,
            "warning": "SECRET: regtest/testnet member wallet spending key. Never commit.",
        });
        for (k, v) in self.net.to_json().as_object().into_iter().flatten() {
            j[k] = v.clone();
        }
        treasury::write_new(
            path,
            serde_json::to_string_pretty(&j).unwrap().as_bytes(),
            0o600,
        )
    }

    pub fn load(path: &Path) -> Result<Self, Error> {
        treasury::check_private(path)?;
        let t = std::fs::read_to_string(path)
            .map_err(|e| Error::Keys(format!("{}: {e}", path.display())))?;
        let j: J = serde_json::from_str(&t)
            .map_err(|e| Error::Keys(format!("{}: {e}", path.display())))?;
        if !crate::format_ok(WALLET_FORMAT, j["format"].as_str()) {
            return Err(Error::Keys(format!(
                "{}: not a {WALLET_FORMAT} file",
                path.display()
            )));
        }
        let net = ZNet::from_args(
            j["network"].as_str().unwrap_or(""),
            j["activations"].as_str(),
        )?;
        let b: [u8; 32] = hex::decode(j["spending_key"].as_str().unwrap_or(""))
            .ok()
            .and_then(|v| v.try_into().ok())
            .ok_or_else(|| Error::Keys("spending_key".into()))?;
        let sk = Option::from(SpendingKey::from_bytes(b))
            .ok_or_else(|| Error::Keys("invalid spending key".into()))?;
        let w = MemberWallet {
            pending: Some(path.with_extension("pending")),
            net,
            sk,
            birthday: j["birthday"]
                .as_u64()
                .ok_or_else(|| Error::Keys("birthday".into()))?,
        };
        if j["ua"]
            .as_str()
            .is_some_and(|ua| ua != w.ua().unwrap_or_default())
        {
            return Err(Error::Keys("wallet file: UA does not match the key".into()));
        }
        Ok(w)
    }

    /// Unspent notes with ≥ `min_conf` confirmations, and the tip.
    pub fn notes(
        &self,
        src: &LightwalletdSource,
        min_conf: u64,
    ) -> Result<(Vec<OwnedNote>, u64), Error> {
        self.check_source(src)?;
        spend::unspent_notes(src, &self.fvk(), self.birthday, min_conf)
    }

    fn check_source(&self, src: &LightwalletdSource) -> Result<(), Error> {
        if src.net != self.net {
            return Err(Error::Network(format!(
                "wallet is for {}, lightwalletd for {}",
                self.net.name(),
                src.net.name()
            )));
        }
        Ok(())
    }

    /// Pays `value` zat to `to` with the 512-byte `memo`; change back to this wallet (internal scope).
    pub fn send(
        &self,
        src: &LightwalletdSource,
        to: &Address,
        value: u64,
        memo: [u8; 512],
        min_conf: u64,
    ) -> Result<Sent, Error> {
        if value == 0 {
            return Err(Error::Other("zero-value payment".into()));
        }
        self.pay(src, to, value, memo, min_conf)
    }

    /// Anchor (`crate::anchor`): a 0-zat output to this wallet's own external address 0 with `memo`; the fee is
    /// paid from the wallet's notes, change back to the internal address.
    pub fn send_anchor(
        &self,
        src: &LightwalletdSource,
        memo: [u8; 512],
        min_conf: u64,
    ) -> Result<Sent, Error> {
        self.pay(src, &self.address(), 0, memo, min_conf)
    }

    /// Pending spends still able to be mined (expiry `> tip`); a mined one reveals its nullifier and the scan
    /// drops the note anyway.
    fn pending_spends(&self, tip: u64) -> Vec<([u8; 32], u64)> {
        let Some(p) = &self.pending else {
            return vec![];
        };
        let Ok(t) = std::fs::read_to_string(p) else {
            return vec![];
        };
        t.lines()
            .filter_map(|l| {
                let (nf, exp) = l.split_once(' ')?;
                let nf: [u8; 32] = hex::decode(nf).ok()?.try_into().ok()?;
                Some((nf, exp.trim().parse::<u64>().ok()?))
            })
            .filter(|(_, exp)| *exp > tip)
            .collect()
    }

    /// Best effort: a lost record only brings back the mempool refusal it avoids.
    fn save_pending(&self, v: &[([u8; 32], u64)]) {
        let Some(p) = &self.pending else {
            return;
        };
        let body: String = v
            .iter()
            .map(|(nf, e)| format!("{} {e}\n", hex::encode(nf)))
            .collect();
        let tmp = p.with_extension("pending.tmp");
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        use std::io::Write;
        if o.open(&tmp)
            .and_then(|mut f| f.write_all(body.as_bytes()))
            .is_ok()
        {
            let _ = std::fs::rename(&tmp, p);
        }
    }

    fn pay(
        &self,
        src: &LightwalletdSource,
        to: &Address,
        value: u64,
        memo: [u8; 512],
        min_conf: u64,
    ) -> Result<Sent, Error> {
        self.pay_t(src, Some((to, value, memo)), &[], min_conf)
    }

    /// Pays `value` zat to a P2SH output with script hash `h` (А-93: an arbiter's stake, ES-1 §14); change back to
    /// this wallet. The returned `action_idx` is the change output's (there is no shielded payee).
    pub fn send_p2sh(
        &self,
        src: &LightwalletdSource,
        h: [u8; 20],
        value: u64,
        min_conf: u64,
    ) -> Result<Sent, Error> {
        if value == 0 {
            return Err(Error::Other("zero-value payment".into()));
        }
        self.pay_t(src, None, &[(h, value)], min_conf)
    }

    fn pay_t(
        &self,
        src: &LightwalletdSource,
        shielded: Option<(&Address, u64, [u8; 512])>,
        t_outs: &[([u8; 20], u64)],
        min_conf: u64,
    ) -> Result<Sent, Error> {
        let value = shielded.map_or(0, |o| o.1) + t_outs.iter().map(|t| t.1).sum::<u64>();
        // a transparent output is one more logical action than `select` counts (ZIP-317)
        let extra = if t_outs.is_empty() {
            0
        } else {
            spend::MARGINAL_FEE * t_outs.len() as u64
        };
        let (notes, tip) = self.notes(src, min_conf)?;
        let pending = self.pending_spends(tip);
        let all = notes.len();
        let notes: Vec<OwnedNote> = notes
            .into_iter()
            .filter(|n| !pending.iter().any(|(nf, _)| *nf == n.nullifier))
            .collect();
        if notes.len() < all {
            eprintln!(
                "{} note(s) skipped: spent by a broadcast transaction not mined yet",
                all - notes.len()
            );
        }
        let (chosen, _) = spend::select(notes, value + extra, 2)?;
        let w = spend::witness(src, &chosen, tip)?;
        let fvk = self.fvk();
        let outs: Vec<Out> = shielded
            .map(|(to, value, memo)| Out {
                to: *to,
                value,
                memo,
            })
            .into_iter()
            .collect();
        let change = fvk.address_at(0u32, Scope::Internal);
        let built = spend::build_pczt_t(
            &self.net,
            &fvk,
            &chosen,
            &w,
            &outs,
            t_outs,
            Some((&change, [0u8; 512])),
            Some(fvk.to_ovk(Scope::External)),
            tip,
        )?;
        let pczt = spend::prove(built.pczt)?;
        let todo = spends_to_sign(&pczt)?;
        let ask = SpendAuthorizingKey::from(&self.sk);
        let mut s = Signer::new(pczt).map_err(|e| Error::Other(format!("signer: {e:?}")))?;
        for t in &todo {
            s.sign_ironwood(spend::rng(), t.action, &ask)
                .map_err(|e| Error::Other(format!("sign action {}: {e:?}", t.action)))?;
        }
        let (raw, txid) = spend::extract(s.finish())?;
        let sent = src.send_transaction(&raw)?;
        if sent != txid {
            return Err(Error::Malformed("broadcast txid differs".into()));
        }
        let mut p = pending;
        p.extend(chosen.iter().map(|n| (n.nullifier, built.expiry_height)));
        self.save_pending(&p);
        Ok(Sent {
            txid,
            action_idx: built.output_actions[0] as u16,
            fee: built.fee,
            raw_len: raw.len(),
            expiry_height: built.expiry_height,
        })
    }
}
