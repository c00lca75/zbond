//! `zbond` CLI commands (library form, so tests drive them in-process).

use std::path::{Path, PathBuf};

use serde_json::{json, Value as J};
use zbond_gov_core::ballot::{self, Choice};
use zbond_gov_core::cbor::Value;
use zbond_gov_core::group::decode_point;
use zbond_gov_core::hash::{h, h_parts};
use zbond_gov_core::stf::{self, FeeRef};
use zbond_gov_core::Genesis;

use crate::client::*;
use crate::keys::{self, KeyFile};
use crate::signer::{PayoutRequest, TreasurySigner};
use crate::util::{hex32, parse_hex32};

pub const USAGE: &str = "\
zbond [--demo DIR] [--node URL] <command>
  genesis [--seed S] [--force] [--escrow-sealed | --escrow-stake]
                                               create devnet genesis + validator keys in DIR (+ D-84 escrow
                                               config: validator KEM keys, arbiter0..2 registered)
          [--treasury-public FILE --lightwalletd URL --anchor-wallet FILE [--zc-conf N]]
                                               real Zcash treasury (feature testnet): genesis binds its UFVK and
                                               the anchor wallet's UFVK (anchor_ivk, §10 p. 4);
                                               writes DIR/zcash.json so zbond-signer re-checks with its own scan
  fund --zat N                                 donate N zat into the treasury (mock wallet)
  id register --user U                         create keys for U and register the ID
  name commit --user U --name NICK             commit to a nick
  name reveal --user U                         reveal the committed nick
  propose --user U --amount ZAT --to ADDR --title T --body B [--method 3|1]
                                               BudgetSpend proposal; bond paid via Zcash fee_ref
  vote --user U --proposal PID --choice yes|no|abstain
                                               method 3: encrypted VoteEnc; method 1: VoteCommit
  reveal --user U --proposal PID               method 1 only: VoteReveal
  tally-share --member validatorK --proposal PID
  confirm --validator validatorK --proposal PID
  execute --proposal PID [--signers validator0,validator1] [--submitter validator0]
                                               treasury payout + SpendExecuted: FROST mock, or in real mode a real
                                               Ironwood spend (each seat: own replay + policy_check, FROST 2-of-3)
  real mode (demo dir with zcash.json): `--to` is a UA; bonds/fees are paid from <demo>/wallets/<user>.wallet.json
  status [--proposal PID]
  escrow …                                     D-84 sealed arbiter seat (genesis --escrow-sealed); `zbond escrow help`
  wait --blocks N | --height H | --proposal PID --phase vote|reveal|tally|decided|approved|executed
";

pub struct Args {
    pub pos: Vec<String>,
    pub opts: Vec<(String, String)>,
    pub flags: Vec<String>,
}

pub fn parse_args(a: &[String]) -> Args {
    let mut pos = vec![];
    let mut opts = vec![];
    let mut flags = vec![];
    let mut i = 0;
    while i < a.len() {
        if let Some(k) = a[i].strip_prefix("--") {
            if i + 1 < a.len() && !a[i + 1].starts_with("--") {
                opts.push((k.to_string(), a[i + 1].clone()));
                i += 2;
            } else {
                flags.push(k.to_string());
                i += 1;
            }
        } else {
            pos.push(a[i].clone());
            i += 1;
        }
    }
    Args { pos, opts, flags }
}

impl Args {
    pub fn opt(&self, k: &str) -> Option<&str> {
        self.opts
            .iter()
            .rev()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    pub fn req(&self, k: &str) -> Result<&str, String> {
        self.opt(k).ok_or_else(|| format!("missing --{k}"))
    }
    pub fn flag(&self, k: &str) -> bool {
        self.flags.iter().any(|f| f == k)
    }
}

struct Ctx<'a> {
    api: &'a dyn Api,
    demo: PathBuf,
    g: Genesis,
    cid: [u8; 32],
    /// Real Zcash (demo dir has `zcash.json`): fees from member wallets, real treasury payout.
    real: Option<crate::zcreal::RealSpec>,
}

fn name_key(name: &str) -> [u8; 32] {
    // SPEC: name_key = H("ZKF_NameKey_v1", skeleton(name)), skeleton = identity in the slice.
    h("ZKF_NameKey_v1", name.as_bytes())
}

fn demo_seed(demo: &Path) -> Result<String, String> {
    let t = std::fs::read_to_string(demo.join("demo.json"))
        .map_err(|e| format!("demo.json: {e} (run `zbond genesis` first)"))?;
    let j: J = serde_json::from_str(&t).map_err(|e| e.to_string())?;
    Ok(j["seed"].as_str().unwrap_or_default().to_string())
}

/// Default confirmations of a real-Zcash devnet genesis (`zc_conf`; the escrow layer's default is 24).
pub const REAL_DEFAULT_CONF: u64 = 3;

/// `zbond genesis --treasury-public FILE --lightwalletd URL`: the genesis binds the real treasury UFVK; `zcash.json`
/// tells `zbond-signer` where to scan. The UFVK is checked by `zbond-testnet` (network, `ak` = FROST group key, UA).
pub fn cmd_genesis_real(
    demo: &Path,
    seed: &str,
    force: bool,
    treasury: &Path,
    lightwalletd: &str,
    conf: Option<u64>,
    anchor_wallet: &Path,
) -> Result<String, String> {
    cmd_genesis_real_with(
        demo,
        seed,
        force,
        treasury,
        lightwalletd,
        conf,
        anchor_wallet,
        false,
    )
}

/// [`cmd_genesis_real`], optionally with the D-84 escrow config (`--escrow-sealed`).
#[allow(clippy::too_many_arguments)]
pub fn cmd_genesis_real_with(
    demo: &Path,
    seed: &str,
    force: bool,
    treasury: &Path,
    lightwalletd: &str,
    conf: Option<u64>,
    anchor_wallet: &Path,
    escrow: impl Into<keys::EscrowGenesis>,
) -> Result<String, String> {
    let gp = demo.join("genesis.cbor");
    if gp.exists() && !force {
        return Err(format!("{} exists (use --force)", gp.display()));
    }
    let (ufvk, network) = crate::zcreal::treasury_ufvk(treasury)?;
    // §10 p. 4 addition: `anchor_ivk` = UFVK of the anchor wallet (anyone scans it; anchors authenticated by spend)
    let anchor = crate::zcreal::anchor_ufvk(anchor_wallet, &network)?;
    if anchor == ufvk {
        return Err("the anchor wallet must not be the treasury".into());
    }
    // Real Zcash: every bond/fee is a proven Ironwood transaction that needs `zc_conf` mined confirmations before
    // the message can cite it, so the windows are longer than the mock's (in devnet blocks).
    let params = zbond_gov_core::state::Params {
        zc_conf: conf.unwrap_or(REAL_DEFAULT_CONF).max(1),
        t_v: 60,
        t_r: 20,
        exec_delay: 20,
        ..keys::demo_params()
    };
    let name = format!("zbond-devnet-zcash-{network}");
    let (g, files) = keys::demo_genesis_full(seed, params, &ufvk, &anchor, &name, escrow)?;
    std::fs::create_dir_all(demo).map_err(|e| e.to_string())?;
    std::fs::write(&gp, g.to_cbor()).map_err(|e| e.to_string())?;
    std::fs::write(demo.join("demo.json"), json!({"seed": seed}).to_string())
        .map_err(|e| e.to_string())?;
    let treasury = std::fs::canonicalize(treasury).map_err(|e| e.to_string())?;
    let spec = crate::zcreal::RealSpec {
        lightwalletd: lightwalletd.to_string(),
        treasury,
        ca_file: None,
    };
    std::fs::write(
        demo.join(crate::zcreal::ZCASH_JSON),
        serde_json::to_string_pretty(&spec.to_json()).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    for f in &files {
        f.save(demo)?;
    }
    Ok(format!(
        "genesis {} ({name}) chain_id {}\n  treasury UFVK (real, {network}) {}…\n  anchor wallet UFVK {}…\n  zc_conf {}  lightwalletd {lightwalletd}\n",
        gp.display(),
        hex32(&g.chain_id()),
        &ufvk[..32],
        &anchor[..32],
        g.params.zc_conf
    ))
}

/// `zbond genesis`: no node needed.
pub fn cmd_genesis(demo: &Path, seed: &str, force: bool) -> Result<String, String> {
    cmd_genesis_with(demo, seed, force, false)
}

/// [`cmd_genesis`], optionally with the D-84 escrow config (`--escrow-sealed`).
pub fn cmd_genesis_with(
    demo: &Path,
    seed: &str,
    force: bool,
    escrow: impl Into<keys::EscrowGenesis>,
) -> Result<String, String> {
    let gp = demo.join("genesis.cbor");
    if gp.exists() && !force {
        return Err(format!("{} exists (use --force)", gp.display()));
    }
    std::fs::create_dir_all(demo).map_err(|e| e.to_string())?;
    let (g, files) = keys::demo_genesis_full(
        seed,
        keys::demo_params(),
        keys::TREASURY_UFVK,
        keys::ANCHOR_IVK,
        keys::DEVNET_NAME,
        escrow,
    )?;
    std::fs::write(&gp, g.to_cbor()).map_err(|e| e.to_string())?;
    std::fs::write(demo.join("demo.json"), json!({"seed": seed}).to_string())
        .map_err(|e| e.to_string())?;
    for f in &files {
        f.save(demo)?;
    }
    let p = &g.params;
    Ok(format!(
        "genesis {} written\nchain_id {}\nvalidators: 3 (cert need 2), tally committee 2-of-3 (trusted dealer: DEMO SIMPLIFICATION)\n\
         params: zc_conf={} T_d={} T_v={} T_r={} SNAP_D={} EXEC_DELAY={} B_p={} f_v={} cap={}bp\n",
        gp.display(),
        hex32(&g.chain_id()),
        p.zc_conf,
        p.t_d,
        p.t_v,
        p.t_r,
        p.snap_d,
        p.exec_delay,
        p.b_p,
        p.f_v,
        p.cap_bp
    ))
}

/// Runs one CLI command (everything except `genesis`) against `api`.
pub fn run(api: &dyn Api, demo: &Path, argv: &[String]) -> Result<String, String> {
    let a = parse_args(argv);
    let cmd: Vec<&str> = a.pos.iter().map(|s| s.as_str()).collect();
    if cmd.first() == Some(&"genesis") {
        let seed = a.opt("seed").unwrap_or("zbond-hackathon-demo");
        let escrow = if a.flag("escrow-stake") {
            keys::EscrowGenesis::Stake
        } else {
            a.flag("escrow-sealed").into()
        };
        return match (a.opt("treasury-public"), a.opt("lightwalletd")) {
            (None, None) => cmd_genesis_with(demo, seed, a.flag("force"), escrow),
            (Some(t), Some(l)) => {
                let conf = a
                    .opt("zc-conf")
                    .map(|v| v.parse::<u64>().map_err(|_| "--zc-conf"))
                    .transpose()?;
                let aw = a.opt("anchor-wallet").ok_or("real treasury genesis needs --anchor-wallet FILE (devnet anchors, spec §10 p. 4)")?;
                cmd_genesis_real_with(
                    demo,
                    seed,
                    a.flag("force"),
                    Path::new(t),
                    l,
                    conf,
                    Path::new(aw),
                    escrow,
                )
            }
            _ => Err(
                "real treasury genesis needs both --treasury-public FILE and --lightwalletd URL"
                    .into(),
            ),
        };
    }
    let g = keys::load_genesis(&demo.join("genesis.cbor"))?;
    let cid = g.chain_id();
    let node_cid = api.call("GET", "/status", None)?["chain_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    if node_cid != hex32(&cid) {
        return Err(format!(
            "node runs chain {node_cid}, demo dir has {}",
            hex32(&cid)
        ));
    }
    let real = crate::zcreal::RealSpec::from_demo(demo)?;
    let c = Ctx {
        api,
        demo: demo.to_path_buf(),
        g,
        cid,
        real,
    };
    match cmd.as_slice() {
        ["fund"] => c.fund(a.req("zat")?.parse().map_err(|_| "--zat")?),
        ["id", "register"] => c.id_register(a.req("user")?),
        ["name", "commit"] => c.name_commit(a.req("user")?, a.req("name")?),
        ["name", "reveal"] => c.name_reveal(a.req("user")?),
        ["propose"] => c.propose(
            a.req("user")?,
            a.req("amount")?.parse().map_err(|_| "--amount")?,
            a.req("to")?,
            a.opt("title").unwrap_or("Budget request"),
            a.opt("body").unwrap_or("See title."),
            a.opt("method")
                .unwrap_or("3")
                .parse()
                .map_err(|_| "--method")?,
        ),
        ["vote"] => c.vote(a.req("user")?, a.req("proposal")?, a.req("choice")?),
        ["reveal"] => c.reveal(a.req("user")?, a.req("proposal")?),
        ["tally-share"] => c.tally_share(a.req("member")?, a.req("proposal")?),
        ["confirm"] => c.confirm(a.req("validator")?, a.req("proposal")?),
        ["execute"] => c.execute(
            a.req("proposal")?,
            a.opt("signers").unwrap_or("validator0,validator1"),
            a.opt("submitter").unwrap_or("validator0"),
        ),
        ["status"] => c.status(a.opt("proposal")),
        ["wait"] => c.wait(&a),
        ["escrow", ..] => crate::escrow::run(api, demo, &c.g, &a),
        _ => Err(format!("unknown command\n{USAGE}")),
    }
}

impl Ctx<'_> {
    fn user(&self, u: &str) -> Result<KeyFile, String> {
        KeyFile::load(&self.demo, u)
    }

    /// Pays a fee/bond into the treasury with the `FeePay` memo (§4.3): the mock wallet, or in real mode the
    /// member wallet `<demo>/wallets/<user>.wallet.json` (binary memo, real Ironwood transaction).
    fn pay(
        &self,
        user: &str,
        author: &[u8; 32],
        msg_type: u16,
        ctx: &[u8; 32],
        value: u64,
    ) -> Result<FeeRef, String> {
        match &self.real {
            None => pay_fee(self.api, &self.cid, author, msg_type, ctx, value),
            Some(spec) => self.pay_real(spec, user, author, msg_type, ctx, value),
        }
    }

    #[cfg(feature = "testnet")]
    fn pay_real(
        &self,
        spec: &crate::zcreal::RealSpec,
        user: &str,
        author: &[u8; 32],
        msg_type: u16,
        ctx: &[u8; 32],
        value: u64,
    ) -> Result<FeeRef, String> {
        let nonce = random32();
        let m = zbond_gov_core::memo::fee_pay(&self.cid, author, msg_type, ctx, &nonce);
        let (txid, idx) = crate::zcreal::step2::pay_fee(&self.demo, spec, user, value, m)?;
        wait_output(self.api, &txid, u64::from(idx))?;
        Ok(FeeRef {
            txid,
            action_idx: u64::from(idx),
            nonce,
        })
    }

    #[cfg(not(feature = "testnet"))]
    fn pay_real(
        &self,
        _: &crate::zcreal::RealSpec,
        _: &str,
        _: &[u8; 32],
        _: u16,
        _: &[u8; 32],
        _: u64,
    ) -> Result<FeeRef, String> {
        Err("real Zcash demo dir: build with --features testnet".into())
    }

    /// `to` of a `BudgetSpend`: the mock address text, or in real mode the UA's raw Orchard receiver (43 bytes).
    fn recipient(&self, to: &str) -> Result<Vec<u8>, String> {
        match &self.real {
            None => Ok(to.as_bytes().to_vec()),
            #[cfg(feature = "testnet")]
            Some(spec) => crate::zcreal::step2::recipient_raw(spec, to).map(|r| r.to_vec()),
            #[cfg(not(feature = "testnet"))]
            Some(_) => Err("real Zcash demo dir: build with --features testnet".into()),
        }
    }

    fn fund(&self, zat: u64) -> Result<String, String> {
        let r = self
            .api
            .call("POST", "/zc/pay", Some(&json!({"value": zat})))?;
        let txid = parse_hex32(r["txid"].as_str().ok_or("txid")?)?;
        wait_output(self.api, &txid, 0)?;
        Ok(format!(
            "treasury donation {zat} zat, tx {} confirmed and in state\n",
            hex32(&txid)
        ))
    }

    fn id_register(&self, u: &str) -> Result<String, String> {
        let kf = match self.user(u) {
            Ok(k) => k,
            Err(_) => {
                let k = KeyFile::derive(&demo_seed(&self.demo)?, u);
                k.save(&self.demo)?;
                k
            }
        };
        let key = kf.key();
        let body = Value::umap(vec![
            (0, Value::bytes(&key.ed_pk())),
            (1, Value::bytes(&key.mldsa_pk())),
        ]);
        let (_, h) = submit_wait(
            self.api,
            &signed_env(&key, &self.cid, stf::T_ID_REGISTER, body),
        )?;
        Ok(format!(
            "{u}: ID {} registered at height {h} (Ed25519 + ML-DSA-87)\n",
            hex32(&key.id())
        ))
    }

    fn name_commit(&self, u: &str, name: &str) -> Result<String, String> {
        let mut kf = self.user(u)?;
        let key = kf.key();
        let salt = random32();
        let c = h_parts(
            "ZKF_NameCommit",
            &[&self.cid, &name_key(name), &key.id(), &salt],
        );
        let (id, h) = submit_wait(
            self.api,
            &signed_env(
                &key,
                &self.cid,
                stf::T_NAME_COMMIT,
                Value::umap(vec![(0, Value::bytes(&c))]),
            ),
        )?;
        kf.local["nick"] =
            json!({"name": name, "salt": hex32(&salt), "commit": hex32(&id), "height": h});
        kf.save(&self.demo)?;
        Ok(format!("{u}: nick commitment included at height {h}\n"))
    }

    fn name_reveal(&self, u: &str) -> Result<String, String> {
        let kf = self.user(u)?;
        let n = &kf.local["nick"];
        let name = n["name"]
            .as_str()
            .ok_or("no nick commitment (run `name commit`)")?;
        let salt = parse_hex32(n["salt"].as_str().ok_or("salt")?)?;
        let commit = parse_hex32(n["commit"].as_str().ok_or("commit")?)?;
        let ch = n["height"].as_u64().unwrap_or(0);
        wait_next_height(self.api, ch + self.g.params.name_min_age)?;
        let body = Value::umap(vec![
            (0, Value::text(name)),
            (1, Value::bytes(&salt)),
            (2, Value::bytes(&commit)),
        ]);
        let (_, h) = submit_wait(
            self.api,
            &signed_env(&kf.key(), &self.cid, stf::T_NAME_REVEAL, body),
        )?;
        Ok(format!("{u}: nick '{name}' registered at height {h}\n"))
    }

    fn propose(
        &self,
        u: &str,
        amount: u64,
        to: &str,
        title: &str,
        text: &str,
        method: u64,
    ) -> Result<String, String> {
        let kf = self.user(u)?;
        let key = kf.key();
        let b_p = self.g.params.b_p;
        let to_raw = self.recipient(to)?;
        let fee = self.pay(u, &key.id(), stf::T_PROPOSAL as u16, &[0; 32], b_p)?;
        let body = Value::umap(vec![
            (
                0,
                Value::Array(vec![
                    Value::Uint(6),
                    Value::Uint(amount),
                    Value::bytes(&to_raw),
                ]),
            ),
            (1, Value::text(title)),
            (2, Value::text(text)),
            (3, Value::Uint(b_p)),
            (4, Value::Uint(method)),
            (5, fee.to_value()),
            // `watch`: the recipient's viewing key, so observers can check the payout (§10 p. 3).
            // In the mock, an address string is its own viewing key.
            // SPEC-AMBIGUITY: `watch` lives only in the Proposal message (not in `PropState`), so the
            // payout check of §10 p. 3 must keep the message log, not just the state.
            (6, Value::text(to)),
        ]);
        let (pid, h) = submit_wait(
            self.api,
            &signed_env(&key, &self.cid, stf::T_PROPOSAL, body),
        )?;
        Ok(format!(
            "{u}: proposal {} at height {h}: BudgetSpend {amount} zat -> {to}, method {method}; bond {b_p} zat paid in Zcash tx {}\nPID={}\n",
            &hex32(&pid)[..16],
            &hex32(&fee.txid)[..16],
            hex32(&pid)
        ))
    }

    fn nick_key(&self, kf: &KeyFile) -> Result<[u8; 32], String> {
        Ok(name_key(
            kf.local["nick"]["name"]
                .as_str()
                .ok_or("user has no nick")?,
        ))
    }

    fn vote(&self, u: &str, pid_s: &str, choice: &str) -> Result<String, String> {
        let mut kf = self.user(u)?;
        let key = kf.key();
        let pid = parse_hex32(pid_s)?;
        let nk = self.nick_key(&kf)?;
        let p = find_proposal(&status(self.api)?, pid_s)?;
        let method = p["method"].as_u64().unwrap_or(0);
        let first = kf.local["votes"][pid_s].is_null();
        let typ = if method == 3 {
            stf::T_VOTE_ENC
        } else {
            stf::T_VOTE_COMMIT
        };
        // Pay f_v before the window opens (the output needs zc_conf confirmations anyway).
        let fee: Option<FeeRef> = if first {
            Some(self.pay(u, &key.id(), typ as u16, &pid, self.g.params.f_v)?)
        } else {
            None
        };
        let vote_start = p["vote_start"].as_u64().unwrap_or(0);
        let s = wait_next_height(self.api, vote_start)?;
        if s["height"].as_u64().unwrap_or(0) + 1 >= p["end"].as_u64().unwrap_or(0) {
            return Err("voting window is closed".into());
        }
        let (body, local) = if method == 3 {
            let ch = match choice {
                "yes" => Choice::Yes,
                "no" => Choice::No,
                "abstain" => Choice::Abstain,
                _ => return Err("--choice yes|no|abstain".into()),
            };
            let b = ballot::make_ballot_rand(self.g.committee_pk(), &self.cid, &pid, &nk, ch);
            let mut e = vec![
                (0, Value::bytes(&pid)),
                (1, Value::bytes(&nk)),
                (
                    2,
                    Value::Array(b.ct.iter().map(|x| Value::bytes(x)).collect()),
                ),
                (3, Value::bytes(&b.proof)),
            ];
            if let Some(f) = &fee {
                e.push((4, f.to_value()));
            }
            (Value::umap(e), json!({"method": 3}))
        } else {
            let cn: u64 = match choice {
                "no" => 0,
                "yes" => 1,
                "abstain" => 2,
                _ => return Err("--choice yes|no|abstain".into()),
            };
            let salt = random32();
            let c = h_parts(
                "ZKF_VoteCmt_v1",
                &[&self.cid, &pid, &nk, &cn.to_le_bytes(), &salt],
            );
            let mut e = vec![
                (0, Value::bytes(&pid)),
                (1, Value::bytes(&c)),
                (2, Value::bytes(&nk)),
            ];
            if let Some(f) = &fee {
                e.push((3, f.to_value()));
            }
            (
                Value::umap(e),
                json!({"method": 1, "choice": cn, "salt": hex32(&salt)}),
            )
        };
        let (_, h) = submit_wait(self.api, &signed_env(&key, &self.cid, typ, body))?;
        kf.local["votes"][pid_s] = local;
        kf.save(&self.demo)?;
        let what = if method == 3 {
            "encrypted ballot (VoteEnc, 0-or-1 proofs)"
        } else {
            "vote commitment (VoteCommit)"
        };
        let paid = if first {
            format!("fee f_v={} zat paid in Zcash", self.g.params.f_v)
        } else {
            "replacement, no new fee".into()
        };
        Ok(format!("{u}: {what} included at height {h}; {paid}\n"))
    }

    fn reveal(&self, u: &str, pid_s: &str) -> Result<String, String> {
        let kf = self.user(u)?;
        let v = &kf.local["votes"][pid_s];
        if v["method"].as_u64() != Some(1) {
            return Err("no method-1 vote of this user for this proposal".into());
        }
        let pid = parse_hex32(pid_s)?;
        let p = find_proposal(&status(self.api)?, pid_s)?;
        wait_next_height(self.api, p["end"].as_u64().unwrap_or(0))?;
        let body = Value::umap(vec![
            (0, Value::bytes(&pid)),
            (1, Value::Uint(v["choice"].as_u64().unwrap_or(0))),
            (
                2,
                Value::bytes(&parse_hex32(v["salt"].as_str().unwrap_or(""))?),
            ),
            (3, Value::bytes(&self.nick_key(&kf)?)),
        ]);
        let (_, h) = submit_wait(
            self.api,
            &signed_env(&kf.key(), &self.cid, stf::T_VOTE_REVEAL, body),
        )?;
        Ok(format!("{u}: vote revealed at height {h}\n"))
    }

    fn tally_share(&self, member: &str, pid_s: &str) -> Result<String, String> {
        let kf = self.user(member)?;
        let idx = kf.member.ok_or("not a committee member")?;
        let share = kf.share_scalar().ok_or("no committee share")?;
        let pid = parse_hex32(pid_s)?;
        let p = find_proposal(&status(self.api)?, pid_s)?;
        let s = wait_next_height(self.api, p["end"].as_u64().unwrap_or(0))?;
        let p = find_proposal(&s, pid_s)?;
        let sums = p["sums"].as_array().ok_or("not a method-3 proposal")?;
        let pt = |i: usize| -> Result<_, String> {
            decode_point(&parse_hex32(sums[i].as_str().unwrap_or(""))?)
                .map_err(|_| "bad sum point".to_string())
        };
        let (sa_y, sa_n) = (pt(0)?, pt(2)?);
        let (d, pf) = ballot::tally_share_rand(&self.cid, &pid, idx, &share, &sa_y, &sa_n);
        let body = Value::umap(vec![
            (0, Value::bytes(&pid)),
            (1, Value::Uint(idx)),
            (
                2,
                Value::Array(vec![Value::bytes(&d[0]), Value::bytes(&d[1])]),
            ),
            (3, Value::bytes(&pf)),
        ]);
        let (_, h) = submit_wait(
            self.api,
            &signed_env(&kf.key(), &self.cid, stf::T_TALLY_SHARE, body),
        )?;
        Ok(format!(
            "{member}: decryption share #{idx} (DLEQ-proved) included at height {h}\n"
        ))
    }

    fn confirm(&self, v: &str, pid_s: &str) -> Result<String, String> {
        let pid = parse_hex32(pid_s)?;
        // Client rule §7.1 (А-15.8): wait until the node reports a decided proposal, then decide on the
        // validator's OWN replay of the chain (`zbond-signer`), never on the node's status.
        wait_status(self.api, "tally", |s| {
            let p = find_proposal(s, pid_s)?;
            Ok(p["result"].as_u64() != Some(0))
        })?;
        let mut signer = TreasurySigner::open(&self.demo, v)?;
        let h = signer.sync(self.api)?;
        signer.check_confirm(&pid)?;
        let seat = signer.seat;
        let body = Value::umap(vec![(0, Value::bytes(&pid)), (1, Value::Uint(seat))]);
        let (_, hi) = submit_wait(
            self.api,
            &signed_env(signer.key(), &self.cid, stf::T_VALIDATOR_CONFIRM, body),
        )?;
        Ok(format!("{v}: own replay to height {h} verified (passed); ValidatorConfirm (seat {seat}) included at height {hi}\n"))
    }

    fn execute(&self, pid_s: &str, signers: &str, submitter: &str) -> Result<String, String> {
        let pid = parse_hex32(pid_s)?;
        let s = wait_status(self.api, "execution decision", |s| {
            match find_pending(s, pid_s) {
                None => {
                    let p = find_proposal(s, pid_s)?;
                    match p["result"].as_u64() {
                        Some(0) | Some(1) => Ok(false),
                        r => Err(format!("proposal did not pass (result {r:?})")),
                    }
                }
                Some(p) => match p["status"].as_u64() {
                    Some(0) => Ok(false),
                    Some(1) => Ok(true),
                    Some(2) => Err("already executed".into()),
                    _ => Err("payout not approved (confirms < need or treasury cap)".into()),
                },
            }
        })?;
        if self.real.is_some() {
            return self.execute_real(&pid, signers, submitter);
        }
        let ps = find_pending(&s, pid_s).unwrap();
        let amount = ps["amount"].as_u64().unwrap_or(0);
        let p = find_proposal(&s, pid_s)?;
        let to = hex::decode(p["to_hex"].as_str().unwrap_or("")).map_err(|e| e.to_string())?;
        // The collector (this CLI) asks each validator's `zbond-signer` to sign; every signer replays the
        // chain itself and applies the signer policy §7.3 against its own state and journal.
        let req = PayoutRequest {
            amount,
            to: to.clone(),
        };
        let mut sigs = vec![];
        let mut out = String::new();
        for name in signers.split(',').filter(|x| !x.is_empty()) {
            let mut signer = TreasurySigner::open(&self.demo, name)?;
            let h = signer.sync(self.api)?;
            let sig = signer
                .sign_payout(&pid, &req)
                .map_err(|e| format!("{name}: {e}"))?;
            out += &format!("{name}: own replay to height {h} verified; policy OK; signed treasury spend (seat {})\n", signer.seat);
            sigs.push(sig);
        }
        let r = self.api.call(
            "POST",
            "/zc/treasury-spend",
            Some(&json!({"proposal": pid_s, "sigs": sigs})),
        )?;
        let txid = parse_hex32(r["txid"].as_str().ok_or("txid")?)?;
        let ci = r["change_idx"].as_u64().ok_or("change_idx")?;
        out += &format!("treasury payout tx {} broadcast: {amount} zat -> {} (memo Payout) + change (memo Change)\n", hex32(&txid), p["to"]);
        wait_output(self.api, &txid, ci)?;
        let sub = self.user(submitter)?;
        let body = Value::umap(vec![
            (0, Value::bytes(&pid)),
            (1, Value::Array(vec![Value::bytes(&txid), Value::Uint(ci)])),
        ]);
        let (_, h) = submit_wait(
            self.api,
            &signed_env(&sub.key(), &self.cid, stf::T_SPEND_EXECUTED, body),
        )?;
        out += &format!("{submitter}: SpendExecuted included at height {h}\n");
        Ok(out)
    }

    /// Real treasury payout: the coordinator's view of the decision comes from a seat's OWN replay (not from the
    /// node's status); each seat re-checks independently inside [`crate::zcreal::step2::execute`].
    #[cfg(feature = "testnet")]
    fn execute_real(
        &self,
        pid: &[u8; 32],
        signers: &str,
        submitter: &str,
    ) -> Result<String, String> {
        let first = signers
            .split(',')
            .find(|x| !x.is_empty())
            .ok_or("--signers is empty")?;
        let mut own = TreasurySigner::open(&self.demo, first)?;
        own.sync(self.api)?;
        let ps = own
            .chain
            .st
            .pending
            .get(pid)
            .cloned()
            .ok_or("own replay: no pending spend")?;
        if ps.status != 1 || ps.exec_ref.is_some() {
            return Err(format!(
                "own replay: pending spend status {} (must be 1 = approved, not executed)",
                ps.status
            ));
        }
        let (txid, ci, mut out) = crate::zcreal::step2::execute(
            self.api,
            &self.demo,
            &self.cid,
            pid,
            &ps,
            signers,
            self.g.params.zc_conf,
        )?;
        out += &format!("waiting for the payout to be mined and the change output (action {ci}) to reach the devnet state ({} confirmations)\n", self.g.params.zc_conf);
        wait_output(self.api, &txid, ci)?;
        let sub = self.user(submitter)?;
        let body = Value::umap(vec![
            (0, Value::bytes(pid)),
            (1, Value::Array(vec![Value::bytes(&txid), Value::Uint(ci)])),
        ]);
        let (_, h) = submit_wait(
            self.api,
            &signed_env(&sub.key(), &self.cid, stf::T_SPEND_EXECUTED, body),
        )?;
        out += &format!("{submitter}: SpendExecuted (exec_ref = payout tx, change action {ci}) included at height {h}\n");
        Ok(out)
    }

    #[cfg(not(feature = "testnet"))]
    fn execute_real(&self, _: &[u8; 32], _: &str, _: &str) -> Result<String, String> {
        Err("real Zcash demo dir: build with --features testnet".into())
    }

    fn status(&self, pid: Option<&str>) -> Result<String, String> {
        let s = status(self.api)?;
        let mut o = format!(
            "height {}  block {}  state_root {}\nzc_tip {}  treasury balance {} zat  liabilities {}  reserved {}\n",
            s["height"],
            &s["block_hash"].as_str().unwrap_or("")[..16],
            &s["state_root"].as_str().unwrap_or("")[..16],
            s["zc_tip"],
            s["treasury"]["balance"],
            s["treasury"]["liabilities"],
            s["treasury"]["reserved"],
        );
        let names: Vec<&str> = s["names"]
            .as_array()
            .map(|a| a.iter().filter_map(|n| n["name"].as_str()).collect())
            .unwrap_or_default();
        o += &format!("nicks: {}\n", names.join(", "));
        for p in s["proposals"].as_array().into_iter().flatten() {
            if pid.is_some_and(|x| p["id"].as_str() != Some(x)) {
                continue;
            }
            o += &format!(
                "proposal {} by {}: \"{}\" {} zat -> {}  method {}  vote [{}, {})  reveal/shares until {}\n  ballots {}  commits {}  result: {} (yes {} no {} abstain {})\n",
                &p["id"].as_str().unwrap_or("")[..16],
                p["author_nick"].as_str().unwrap_or("?"),
                p["title"].as_str().unwrap_or(""),
                p["amount"],
                p["to"].as_str().unwrap_or(""),
                p["method"],
                p["vote_start"],
                p["end"],
                p["reveal_end"],
                p["ballots"],
                p["commits"],
                p["result_name"].as_str().unwrap_or(""),
                p["yes"],
                p["no"],
                p["abstain"],
            );
            if let Some(ps) = find_pending(&s, p["id"].as_str().unwrap_or("")) {
                o += &format!(
                    "  payout: {} (confirms by seats {}, not_before {})\n",
                    ps["status_name"].as_str().unwrap_or(""),
                    ps["confirms"],
                    ps["not_before"]
                );
            }
        }
        Ok(o)
    }

    fn wait(&self, a: &crate::cli::Args) -> Result<String, String> {
        if let Some(n) = a.opt("blocks") {
            let n: u64 = n.parse().map_err(|_| "--blocks")?;
            let h0 = status(self.api)?["height"].as_u64().unwrap_or(0);
            let s = wait_status(self.api, "blocks", |s| {
                Ok(s["height"].as_u64().unwrap_or(0) >= h0 + n)
            })?;
            return Ok(format!("height {}\n", s["height"]));
        }
        if let Some(h) = a.opt("height") {
            let h: u64 = h.parse().map_err(|_| "--height")?;
            let s = wait_status(self.api, "height", |s| {
                Ok(s["height"].as_u64().unwrap_or(0) >= h)
            })?;
            return Ok(format!("height {}\n", s["height"]));
        }
        let pid = a.req("proposal")?;
        let phase = a.req("phase")?;
        let s = wait_status(self.api, phase, |s| {
            let h = s["height"].as_u64().unwrap_or(0);
            let p = find_proposal(s, pid)?;
            let ps = find_pending(s, pid);
            let st = ps.as_ref().and_then(|x| x["status"].as_u64());
            Ok(match phase {
                "vote" => h + 1 >= p["vote_start"].as_u64().unwrap_or(0),
                "reveal" => h + 1 >= p["end"].as_u64().unwrap_or(0),
                "tally" | "decided" => p["result"].as_u64() != Some(0),
                "approved" => st.is_some_and(|x| x >= 1),
                "executed" => st == Some(2),
                _ => return Err("unknown phase".into()),
            })
        })?;
        Ok(format!("height {}: phase '{phase}' reached\n", s["height"]))
    }
}
