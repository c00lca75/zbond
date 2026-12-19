//! `zbond-testnet`: real Zcash testnet/regtest tooling for the forum treasury (keys, address, scan, memo, member
//! wallet) and the per-deal FROST 2-of-3 escrow (`escrow …`).

use std::path::PathBuf;

use rand::RngCore;
use zbond_testnet::escrow;
use zbond_testnet::lwd::{LightwalletdSource, LwdConfig};
use zbond_testnet::memo::{fee_pay_memo, zip321_uri, MemoClass, Purpose};
use zbond_testnet::network::{branch_name, ZNet};
use zbond_testnet::treasury::{self, TreasuryPublic};
use zbond_testnet::view::TestnetView;
use zbond_testnet::wallet::MemberWallet;
use zbond_testnet::{txid_display, DEFAULT_LIGHTWALLETD, TESTNET_DEFAULT_CONF};

const USAGE: &str = "\
zbond-testnet [--network test|regtest] [--regtest-activations nu5=1,…,nu7=H] [--lightwalletd URL] [--ca-file PEM] <command>
  Zcash testnet (default; lightwalletd https://testnet.zec.rocks:443, TLS + HTTPS_PROXY) or a local regtest
  (lightwalletd required, http:// allowed on 127.0.0.1 only). Mainnet is refused. With --keys the network comes
  from treasury.public.json.
  info                                   chain, tip, server version, NU7/NU8 status (refuses non-testnet servers)
  tx --txid HEX                          what anyone sees of a transaction: height, size, pools (judges' check)
  receipt --txid HEX --action N --ock HEX [--to UA] [--zat N]
                                         open a payout receipt: that ONE output's recipient, value, memo (no viewing key)
  keygen --out DIR [--birthday H]        FROST 2-of-3 treasury by local DKG; writes shares (0600) + public files,
                                         prints the testnet UA (utest1…); birthday = current tip by default
  show --keys DIR|FILE                   print the public treasury data (UA, UFVK, birthday)
  scan --keys DIR|FILE [--from H] [--to H] [--last N] [--conf N]
                                         scan real compact blocks with the treasury IVK; list received notes
  memo-for (--genesis G.cbor | --chain-id HEX) --author ID [--kind bond|vote-enc|vote-commit]
           [--proposal PID] [--nonce HEX] [--amount ZAT] [--keys DIR|--to UA]
                                         memo a deposit must carry to bind to a forum message (FeePay)
  wallet new --out FILE [--birthday H]   single-key member wallet (regtest demo; secret file 0600); prints its UA
  wallet address --wallet FILE           print the wallet's UA
  wallet ufvk --wallet FILE              print the wallet's UFVK (viewing key; for the devnet anchor wallet)
  wallet balance --wallet FILE [--conf N]
                                         scan with the wallet's own keys: unspent Ironwood notes and the total
  wallet send --wallet FILE --to UA --zat N [--memo-hash HEX32 | --memo-hex HEX512] [--conf N]
                                         Ironwood payment with a BINARY memo (hash ‖ zeros); proves, signs, broadcasts
  escrow arbiter-key --out FILE          arbiter identity key (Ed25519, secret file 0600); prints the public id
  escrow setup --out DIR --deal HEX32 (--terms-hash HEX32 | --terms FILE --chain-id HEX32) --amount ZAT --seller UA --buyer UA --arbiter-id HEX32
               [--fee-cap ZAT] [--birthday H] [--collateral ZAT]
                                         per-deal FROST 2-of-3 (buyer=1, seller=2, arbiter=3; local DKG): escrow UA,
                                         escrow.setup.json (setup_hash) and {buyer,seller,arbiter}.share.json (0600)
  escrow check --setup DIR|FILE --role R [--share FILE]
                                         a party's checks: setup re-derived (UA from group key, hash), own share in group
  escrow deposit --setup DIR --wallet FILE [--conf N] [--as buyer|seller]
                                         buyer pays amount to the escrow UA, memo H(ZKF_EscrowDeposit_v1, setup_hash);
                                         D-85: with a collateral the buyer pays only after the seller's collateral is
                                         in (≥ conf); --as seller pays the collateral, memo H(ZKF_EscrowCollateral_v1, ..)
  escrow status --setup DIR [--conf N]   scan with the escrow FVK: notes, memo, confirmations, spent; funded?
  escrow rule --setup DIR --arbiter-key FILE --outcome release|refund|compensate:ZAT --out FILE
                                         arbiter's signed ruling EscrowRuling{setup_hash, outcome}
  escrow execute --setup DIR --outcome release|refund|compensate:ZAT --signers R1,R2 [--confirm-receipt yes] [--agree-refund yes]
                 [--ruling FILE] [--conf N] [--lightwalletd-<role> URL] [--journal-<role> FILE]
                                         coordinator builds + proves the PCZT; each signer checks its own copy against
                                         its own lightwalletd view, journals (<role>.escrow-journal), FROST 2-of-3;
                                         extract (full verification), broadcast
  escrow verify --setup DIR --txid HEX [--outcome O]
                                         mined outcome tx: recovered with the escrow OVK, recipients/values/memo
  escrow receipt --setup DIR --txid HEX [--action N]
                                         payout receipt for a third party: per-output key (OCK) of each escrow output
  D-84 sealed arbiter seat (two-dealer DKG between buyer and seller, each in its OWN directory; no arbiter yet):
  escrow sealed-dkg start --dir DIR --role buyer|seller --genesis FORUM.cbor --deal HEX32 (--terms-hash HEX32 | --terms FILE)
               --amount ZAT --seller UA --buyer UA --buyer-id HEX32 --seller-id HEX32 [--fee-cap ZAT] [--birthday H]
               [--collateral ZAT]        D-85 seller collateral in the same escrow (compensate:ZAT pays the buyer from it)
                                         polynomial (0600) + commitment file <role>.dkg-commit.json
  escrow sealed-dkg reveal --dir DIR --role R --peer-commit FILE      after the peer's commitment: own reveal
  escrow sealed-dkg share --dir DIR --role R --peer-reveal FILE       checks the peer's reveal (PoK), private share
                                         for the peer (0600); exit code 3 + ODD_Y: rerun from `start`
  escrow sealed-dkg finish --dir DIR --role R --peer-share FILE --peer-reveal FILE --genesis FORUM.cbor [--seat-keys FILE]
                                         own FROST share, escrow.setup.json (v2) and <role>.escrow-seal.json (EscrowSeal
                                         body to post on the forum chain: sub-shares of f(3) sealed to the validators)
  escrow execute … --signers arbiter,R --sealed-ruling FILE --assigned FILE
                                         sealed escrow: arbiter.share.json comes from `zbond escrow collect` (after
                                         ArbiterAssigned + ShareRelease); --assigned is the arbiter from OWN replay
";

struct Args {
    pos: Vec<String>,
    opts: Vec<(String, String)>,
}

impl Args {
    fn parse(a: &[String]) -> Result<Args, String> {
        let (mut pos, mut opts) = (vec![], vec![]);
        let mut i = 0;
        while i < a.len() {
            if let Some(k) = a[i].strip_prefix("--") {
                let v = a
                    .get(i + 1)
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| format!("--{k} needs a value"))?;
                opts.push((k.to_string(), v.clone()));
                i += 2;
            } else {
                pos.push(a[i].clone());
                i += 1;
            }
        }
        Ok(Args { pos, opts })
    }
    fn opt(&self, k: &str) -> Option<&str> {
        self.opts
            .iter()
            .rev()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.as_str())
    }
    fn req(&self, k: &str) -> Result<&str, String> {
        self.opt(k).ok_or_else(|| format!("missing --{k}"))
    }
    fn num(&self, k: &str) -> Result<Option<u64>, String> {
        self.opt(k)
            .map(|v| {
                v.parse::<u64>()
                    .map_err(|_| format!("--{k}: number expected"))
            })
            .transpose()
    }
}

fn hex32(s: &str, what: &str) -> Result<[u8; 32], String> {
    hex::decode(s.trim())
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| format!("{what}: 32-byte hex expected"))
}

/// `terms_hash` of the deal (А-27.12). With `--terms FILE` (the accepted DC-1 `Terms` body: canonical CBOR, raw or
/// hex) it is recomputed as `H("ZKF_DcTerms_v1", chain_id ‖ Terms)`, after checking that the terms are for `deal32`
/// and name `amount`; a `--terms-hash` given as well must match. Without `--terms` the hash is taken as given.
fn terms_hash_arg(
    a: &Args,
    deal32: &[u8; 32],
    amount: u64,
    chain_id: Option<[u8; 32]>,
) -> Result<[u8; 32], String> {
    let Some(f) = a.opt("terms") else {
        let h = hex32(a.req("terms-hash")?, "--terms-hash")?;
        eprintln!("note: --terms-hash taken as given; pass --terms FILE (the accepted DC-1 Terms) to recompute it");
        return Ok(h);
    };
    let raw = std::fs::read(f).map_err(|x| format!("{f}: {x}"))?;
    let body = std::str::from_utf8(&raw)
        .ok()
        .and_then(|t| hex::decode(t.trim()).ok())
        .unwrap_or(raw);
    let t = match zbond_deal_chat::typed::parse_terms_msg(deal32, &body) {
        Ok(zbond_deal_chat::typed::TermsMsg::Terms(t)) => t,
        Ok(_) => return Err(format!("{f}: an AcceptTerms, not the Terms body")),
        Err(_) => {
            return Err(format!(
                "{f}: not a canonical DC-1 Terms body for this --deal"
            ))
        }
    };
    if t.amount_zat != amount {
        return Err(format!(
            "{f}: the terms say {} zat, --amount is {amount}",
            t.amount_zat
        ));
    }
    let cid = match (chain_id, a.opt("chain-id")) {
        (Some(c), None) => c,
        (Some(c), Some(x)) if hex32(x, "--chain-id")? == c => c,
        (Some(_), Some(_)) => return Err("--chain-id differs from the forum genesis".into()),
        (None, Some(x)) => hex32(x, "--chain-id")?,
        (None, None) => {
            return Err(
                "--terms needs --chain-id (the forum chain the terms were agreed on)".into(),
            )
        }
    };
    let h = zbond_deal_chat::typed::terms_hash(&cid, &body);
    if let Some(x) = a.opt("terms-hash") {
        if hex32(x, "--terms-hash")? != h {
            return Err(format!(
                "--terms-hash differs from the hash of {f} ({})",
                hex::encode(h)
            ));
        }
    }
    Ok(h)
}

fn net_arg(a: &Args) -> Result<Option<ZNet>, String> {
    match (a.opt("network"), a.opt("regtest-activations")) {
        (None, None) => Ok(None),
        (n, r) => ZNet::from_args(n.unwrap_or("regtest"), r)
            .map(Some)
            .map_err(|e| e.to_string()),
    }
}

fn cfg(a: &Args, net: ZNet) -> Result<LwdConfig, String> {
    let url = match (a.opt("lightwalletd"), net) {
        (Some(u), _) => u.to_string(),
        (None, ZNet::Test) => DEFAULT_LIGHTWALLETD.to_string(),
        (None, ZNet::Main) => {
            return Err("--network main needs --lightwalletd https://… (a mainnet server, e.g. https://zec.rocks:443)".into())
        }
        (None, ZNet::Regtest(_)) => {
            return Err("--network regtest needs --lightwalletd http://127.0.0.1:PORT".into())
        }
    };
    Ok(LwdConfig {
        url,
        net,
        ca_file: a.opt("ca-file").map(PathBuf::from),
    })
}

fn connect(a: &Args) -> Result<LightwalletdSource, String> {
    let net = net_arg(a)?.unwrap_or(ZNet::Test);
    LightwalletdSource::connect(&cfg(a, net)?).map_err(|e| e.to_string())
}

fn cmd_info(a: &Args) -> Result<String, String> {
    let s = connect(a)?;
    let i = &s.info;
    let (tip, hash) = s.latest().map_err(|e| e.to_string())?;
    let mut h = hash;
    h.reverse();
    Ok(format!(
        "server       {}\nchain        {} (network check passed: {})\ntip          {} (GetLatestBlock; hash {})\nlightd tip   {} (estimated {})\nserver       {} {} on {} {}\nbranch id    {} = {}{}\nNU7          {} (activation {})\nNU8          {} (activation {})\n",
        s.url,
        i.chain_name,
        s.net.name(),
        tip,
        hex::encode(h),
        i.block_height,
        i.estimated_height,
        i.vendor,
        i.version,
        i.zcashd_subversion,
        i.zcashd_build,
        i.consensus_branch_id,
        branch_name(&i.consensus_branch_id),
        if i.branch_supported() { " (supported: parsed and signed)" } else { "\n             WARNING: the tip is under a branch this adapter does not support (only NU7 77190ad9 and NU8\n             42e13092): transactions under it are not parsed (memo unknown) and nothing is signed" },
        if i.nu7_active(&s.net) { "rules active (Ironwood pool on)" } else { "not active" },
        s.net.nu7_activation().map(|h| h.to_string()).unwrap_or_else(|| "none".into()),
        if s.net.nu8_activation().is_some_and(|a| i.block_height >= a) { "active" } else { "not active" },
        s.net.nu8_activation().map(|h| h.to_string()).unwrap_or_else(|| "none".into()),
    ))
}

/// For judges: what anyone sees of a transaction on the public chain, from the public lightwalletd.
fn cmd_tx(a: &Args) -> Result<String, String> {
    let mut t = hex32(a.req("txid")?, "--txid")?;
    t.reverse();
    let s = connect(a)?;
    let (raw, height) = s.transaction_with_height(&t).map_err(|e| e.to_string())?;
    let tx = zbond_testnet::lwd::parse_tx(&raw).map_err(|e| e.to_string())?;
    let (tin, tout) = tx
        .transparent_bundle()
        .map_or((0, 0), |b| (b.vin().len(), b.vout().len()));
    let sapling = tx.sapling_bundle().map_or(0, |b| {
        b.shielded_spends().len() + b.shielded_outputs().len()
    });
    let orchard = tx.orchard_bundle().map_or(0, |b| b.actions().len());
    let ironwood = tx.ironwood_bundle().map_or(0, |b| b.actions().len());
    let fully = tin == 0 && tout == 0 && sapling == 0 && orchard == 0;
    Ok(format!(
        "txid         {}\nnetwork      {} via {}\nmined at     {}\nsize         {} bytes\ntransparent  {tin} in, {tout} out\nsapling      {sapling}\norchard      {orchard} actions\nironwood     {ironwood} actions\n{}\n",
        txid_display(&t),
        s.net.name(),
        s.url,
        if height == 0 { "mempool (not mined yet)".to_string() } else { height.to_string() },
        raw.len(),
        if fully && ironwood > 0 {
            "verdict      fully shielded: no address, amount, party or escrow is visible on chain"
        } else {
            "verdict      has non-Ironwood parts (see above)"
        }
    ))
}

/// А-56: open a payout receipt `(txid, action, ock)` — anyone, no viewing key.
fn cmd_receipt(a: &Args) -> Result<String, String> {
    let mut t = hex32(a.req("txid")?, "--txid")?;
    t.reverse();
    let action = a.num("action")?.ok_or("missing --action")? as usize;
    let ock = hex32(a.req("ock")?, "--ock")?;
    let s = connect(a)?;
    let (raw, height) = s.transaction_with_height(&t).map_err(|e| e.to_string())?;
    if height == 0 {
        return Err("transaction is not mined yet".into());
    }
    let r = zbond_testnet::payout::open_receipt(&raw, action, &ock).map_err(|e| e.to_string())?;
    let to = orchard::Address::from_raw_address_bytes(&r.recipient)
        .into_option()
        .ok_or("bad recipient")?;
    let ua = treasury::encode_ua(&s.net, &to).map_err(|e| e.to_string())?;
    if let Some(want) = a.opt("to") {
        let w = treasury::decode_orchard_ua(&s.net, want).map_err(|e| e.to_string())?;
        if w != to {
            return Err(format!("the output pays {ua}, not {want}"));
        }
    }
    if let Some(z) = a.num("zat")? {
        if z != r.value {
            return Err(format!("the output pays {} zat, not {z}", r.value));
        }
    }
    Ok(format!(
        "RECEIPT OK: transaction {} mined at {height} on {}
  action {action} pays {} zat ({:.8} ZEC)
  to     {ua}
  memo   {}
the chain committed to exactly this note (cmx and epk re-checked); nothing else of the transaction is opened
",
        txid_display(&t),
        s.net.name(),
        r.value,
        r.value as f64 / 1e8,
        hex::encode(&r.memo[..32])
    ))
}

fn cmd_keygen(a: &Args) -> Result<String, String> {
    let out = PathBuf::from(a.req("out")?);
    let net = net_arg(a)?.unwrap_or(ZNet::Test);
    let birthday = match a.num("birthday")? {
        Some(b) => b,
        None => connect(a)?.latest().map_err(|e| e.to_string())?.0,
    };
    let nu7 = net
        .nu7_activation()
        .ok_or("NU7 is not active on this network")?;
    if birthday < nu7 {
        return Err(format!(
            "birthday {birthday} is before the NU7 activation {nu7}"
        ));
    }
    let g = treasury::generate(net, birthday).map_err(|e| e.to_string())?;
    treasury::write(&out, &g).map_err(|e| e.to_string())?;
    let p = &g.public;
    Ok(format!(
        "treasury FROST 2-of-3 (local DKG) written to {}\n  seat-1/2/3.share.json   SECRET, mode 0600 — one per holder, never commit\n  public-package.json     FROST public key package\n  treasury.public.json    UA, UFVK, birthday (publishable)\n\
         checks: UFVK and UA encode→decode round trip on {} (other networks' decode refused), ak = FROST group key,\n        2-of-3 FROST test signature verified under ak\n\n\
         group key (ak)  {}\nbirthday        {birthday}\nUFVK            {}\n\nTREASURY ADDRESS ({}, Orchard receiver → Ironwood pool):\n{}\n",
        out.display(),
        net.name(),
        hex::encode(p.group_vk),
        p.ufvk,
        net.name(),
        p.ua
    ))
}

fn load_public(a: &Args) -> Result<(TreasuryPublic, PathBuf), String> {
    let p = PathBuf::from(a.req("keys")?);
    if p.is_dir() {
        // Shares are not read in step 1, but their permissions are enforced wherever the directory is used.
        treasury::check_share_permissions(&p).map_err(|e| e.to_string())?;
    }
    let t = treasury::load_public(&p).map_err(|e| e.to_string())?;
    if let Some(n) = net_arg(a)? {
        if n != t.net {
            return Err(format!(
                "--network {} but the treasury file is for {}",
                n.name(),
                t.net.name()
            ));
        }
    }
    Ok((t, p))
}

fn cmd_show(a: &Args) -> Result<String, String> {
    let (p, path) = load_public(a)?;
    Ok(format!(
        "{}\n{}\n",
        path.display(),
        serde_json::to_string_pretty(&p.to_json()).unwrap()
    ))
}

fn cmd_scan(a: &Args) -> Result<String, String> {
    let (p, _) = load_public(a)?;
    let conf = a.num("conf")?.unwrap_or(TESTNET_DEFAULT_CONF);
    let view = TestnetView::connect(&cfg(a, p.net)?, &p, 0).map_err(|e| e.to_string())?;
    let (tip, _) = view.source().latest().map_err(|e| e.to_string())?;
    let to = a.num("to")?.unwrap_or(tip).min(tip);
    let from = match (a.num("from")?, a.num("last")?) {
        (Some(f), _) => f,
        (None, Some(n)) => to.saturating_sub(n.saturating_sub(1)),
        (None, None) => p.birthday,
    };
    let nu7 = p.net.nu7_activation().unwrap_or(u64::MAX);
    if from < nu7 || from > to {
        return Err(format!(
            "bad range {from}..={to} (must start at or after NU7 activation {nu7})"
        ));
    }
    let t0 = std::time::Instant::now();
    let rs = view.scan_detailed(from, to).map_err(|e| e.to_string())?;
    let mut o = format!(
        "scanned {from}..={to} ({} blocks) in {:.1?}; tip {tip}; treasury birthday {}; --conf {conf}\nUA {}\n\n",
        to - from + 1,
        t0.elapsed(),
        p.birthday,
        p.ua
    );
    if let Ok(bs) = view.source().blocks(from, to) {
        let txs: usize = bs.iter().map(|b| b.txs.len()).sum();
        let iw: usize = bs
            .iter()
            .flat_map(|b| &b.txs)
            .map(|t| t.ironwood.len())
            .sum();
        let orch: usize = bs
            .iter()
            .flat_map(|b| &b.txs)
            .map(|t| t.orchard.len())
            .sum();
        o += &format!("trial-decrypted {iw} Ironwood + {orch} Orchard compact actions in {txs} shielded txs\n\n");
    }
    if rs.is_empty() {
        o += "no notes to the treasury in this range\n";
    }
    let (mut confirmed, mut pending) = (0u64, 0u64);
    for r in &rs {
        let confs = tip + 1 - r.height;
        let ok = confs >= conf;
        let spent = match &r.nullifier {
            Some(nf) => match view.spent(nf) {
                Ok(true) => "SPENT",
                Ok(false) => "unspent",
                Err(_) => "spent?",
            },
            None => "-",
        };
        let memo = match (r.pool, r.memo) {
            ("orchard", _) => "n/a (Orchard pool: NOT counted by the forum)".to_string(),
            (_, Some(m)) => m.label(),
            _ => "UNAVAILABLE (NU8 transaction: escrow stack cannot parse; counted as unbound income)".into(),
        };
        if r.pool == "ironwood" && spent != "SPENT" {
            if ok {
                confirmed += r.value;
            } else {
                pending += r.value;
            }
        }
        o += &format!(
            "height {}  confirmations {confs} ({})  pool {}\n  txid {}  action {}\n  value {} zat  memo {memo}  {spent}\n",
            r.height,
            if ok { "confirmed" } else { "waiting" },
            r.pool,
            txid_display(&r.txid),
            r.action_idx,
            r.value,
        );
        if let (Some(MemoClass::Forum(h)), Some(l)) = (r.memo, r.layer_memo_hash) {
            if h != l {
                o += "  WARNING: escrow layer memo hash differs from the full decryption\n";
            }
        }
    }
    o += &format!(
        "\nIronwood unspent: {confirmed} zat confirmed (≥ {conf}), {pending} zat waiting\n"
    );
    Ok(o)
}

fn cmd_memo_for(a: &Args) -> Result<String, String> {
    let cid = match (a.opt("genesis"), a.opt("chain-id")) {
        (Some(g), None) => {
            let b = std::fs::read(g).map_err(|e| format!("{g}: {e}"))?;
            zbond_gov_core::Genesis::from_cbor(&b)
                .map_err(|c| format!("genesis 0x{c:04X}"))?
                .chain_id()
        }
        (None, Some(c)) => hex32(c, "--chain-id")?,
        _ => return Err("give --genesis G.cbor or --chain-id HEX".into()),
    };
    let author = hex32(a.req("author")?, "--author")?;
    let purpose = match (
        a.opt("kind").unwrap_or(if a.opt("proposal").is_some() {
            "vote-enc"
        } else {
            "bond"
        }),
        a.opt("proposal"),
    ) {
        ("bond", None) => Purpose::ProposalBond,
        ("bond", Some(_)) => return Err("--kind bond takes no --proposal (context is zero)".into()),
        ("vote-enc", Some(p)) => Purpose::VoteEnc(hex32(p, "--proposal")?),
        ("vote-commit", Some(p)) => Purpose::VoteCommit(hex32(p, "--proposal")?),
        (k @ ("vote-enc" | "vote-commit"), None) => {
            return Err(format!("--kind {k} needs --proposal PID"))
        }
        (k, _) => return Err(format!("unknown --kind {k}")),
    };
    let nonce = match a.opt("nonce") {
        Some(n) => hex32(n, "--nonce")?,
        None => {
            let mut n = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut n);
            n
        }
    };
    let to = match (a.opt("to"), a.opt("keys")) {
        (Some(t), _) => Some(t.to_string()),
        (None, Some(_)) => Some(load_public(a)?.0.ua),
        _ => None,
    };
    let (h, memo) = fee_pay_memo(&cid, &author, purpose, &nonce);
    let mut o = format!(
        "FeePay memo = H(\"ZKF_FeePay_v1\", chain_id ‖ payer ‖ LE16(0x{:04X}) ‖ context ‖ nonce)\n  chain_id {}\n  payer    {}\n  context  {}\n  nonce    {}   <- keep it: the message's fee_ref = [txid, action_idx, nonce]\n\nmemo hash (32 bytes)\n  {}\nmemo field (512 bytes = hash ‖ 480 zero bytes), hex:\n  {}\n",
        purpose.msg_type(),
        hex::encode(cid),
        hex::encode(author),
        hex::encode(purpose.context()),
        hex::encode(nonce),
        hex::encode(h),
        hex::encode(memo),
    );
    if let Some(ua) = to {
        let amount = a.num("amount")?.unwrap_or(0);
        o += &format!("\nZIP-321 payment request (memo param = base64url of the hash; the wallet zero-pads to 512 bytes):\n  {}\n", zip321_uri(&ua, amount, &h));
    }
    o += "\nThe memo is binary: a wallet that only takes a text memo cannot make this deposit (it would arrive as\n\"other\" and stay an unclaimed treasury donation). Use a wallet that accepts ZIP-321 URIs or raw memo bytes.\n";
    Ok(o)
}

fn wallet_src(a: &Args, w: &MemberWallet) -> Result<LightwalletdSource, String> {
    if let Some(n) = net_arg(a)? {
        if n != w.net {
            return Err(format!(
                "--network {} but the wallet is for {}",
                n.name(),
                w.net.name()
            ));
        }
    }
    LightwalletdSource::connect(&cfg(a, w.net)?).map_err(|e| e.to_string())
}

fn cmd_wallet(a: &Args) -> Result<String, String> {
    let e = |e: zbond_testnet::Error| e.to_string();
    match a.pos.get(1).map(String::as_str) {
        Some("new") => {
            let out = PathBuf::from(a.req("out")?);
            let net = net_arg(a)?.ok_or("wallet new needs --network regtest|test")?;
            let birthday = match a.num("birthday")? {
                Some(b) => b,
                None => connect(a)?.latest().map_err(|e| e.to_string())?.0,
            };
            let w = MemberWallet::generate(net, birthday);
            w.save(&out).map_err(e)?;
            Ok(format!(
                "member wallet {} (birthday {birthday}, {})
UA {}
",
                out.display(),
                net.name(),
                w.ua().map_err(e)?
            ))
        }
        Some("address") => {
            let w = MemberWallet::load(&PathBuf::from(a.req("wallet")?)).map_err(e)?;
            Ok(format!("{}\n", w.ua().map_err(e)?))
        }
        Some("ufvk") => {
            let w = MemberWallet::load(&PathBuf::from(a.req("wallet")?)).map_err(e)?;
            Ok(format!("{}\n", w.ufvk().map_err(e)?))
        }
        Some("balance") => {
            let w = MemberWallet::load(&PathBuf::from(a.req("wallet")?)).map_err(e)?;
            let src = wallet_src(a, &w)?;
            let conf = a.num("conf")?.unwrap_or(1);
            let (notes, tip) = w.notes(&src, conf).map_err(e)?;
            let mut o = format!(
                "wallet {} tip {tip} (≥ {conf} confirmations)\n",
                w.ua().map_err(e)?
            );
            for n in &notes {
                o += &format!(
                    "  height {}  tx {} action {}  {} zat  ({:?} scope)\n",
                    n.height,
                    txid_display(&n.txid),
                    n.action_idx,
                    n.value(),
                    n.note_scope()
                );
            }
            let total: u64 = notes.iter().map(|n| n.value()).sum();
            o += &format!(
                "balance {total} zat in {} unspent Ironwood note(s)\n",
                notes.len()
            );
            Ok(o)
        }
        Some("send") => {
            let w = MemberWallet::load(&PathBuf::from(a.req("wallet")?)).map_err(e)?;
            let src = wallet_src(a, &w)?;
            let to = treasury::decode_orchard_ua(&w.net, a.req("to")?).map_err(e)?;
            let zat = a.num("zat")?.ok_or("missing --zat")?;
            let memo: [u8; 512] = match (a.opt("memo-hash"), a.opt("memo-hex")) {
                (Some(h), None) => zbond_zcash_tx::memo::memo_from_hash(
                    &zbond_zcash_tx::memo::MemoHash(hex32(h, "--memo-hash")?),
                ),
                (None, Some(m)) => {
                    let mut b = hex::decode(m.trim()).map_err(|_| "--memo-hex: hex expected")?;
                    if b.len() > 512 {
                        return Err("--memo-hex: more than 512 bytes".into());
                    }
                    b.resize(512, 0);
                    b.try_into().unwrap()
                }
                (None, None) => [0; 512],
                _ => return Err("give --memo-hash or --memo-hex, not both".into()),
            };
            let t0 = std::time::Instant::now();
            let s = w
                .send(&src, &to, zat, memo, a.num("conf")?.unwrap_or(1))
                .map_err(e)?;
            Ok(format!(
                "sent {zat} zat (fee {} zat) in {:.1?}\ntxid={}\naction_idx={}\nbytes={}\n",
                s.fee,
                t0.elapsed(),
                txid_display(&s.txid),
                s.action_idx,
                s.raw_len
            ))
        }
        _ => Err("wallet new|address|balance|send".into()),
    }
}

fn escrow_dir(a: &Args) -> Result<(PathBuf, escrow::EscrowSetup), String> {
    let p = PathBuf::from(a.req("setup")?);
    let s = escrow::load_setup(&p).map_err(|e| e.to_string())?;
    if let Some(n) = net_arg(a)? {
        if n != s.net {
            return Err(format!(
                "--network {} but the escrow is for {}",
                n.name(),
                s.net.name()
            ));
        }
    }
    Ok((treasury::key_dir(&p), s))
}

fn escrow_src(
    a: &Args,
    s: &escrow::EscrowSetup,
    role: Option<escrow::Role>,
) -> Result<LightwalletdSource, String> {
    let mut c = cfg(a, s.net)?;
    if let Some(u) = role.and_then(|r| a.opt(&format!("lightwalletd-{}", r.name()))) {
        c.url = u.to_string();
    }
    LightwalletdSource::connect(&c).map_err(|e| e.to_string())
}

fn yes(a: &Args, k: &str) -> Result<bool, String> {
    match a.opt(k) {
        None | Some("no") => Ok(false),
        Some("yes") => Ok(true),
        Some(v) => Err(format!("--{k} yes|no, not {v:?}")),
    }
}

fn cmd_escrow(a: &Args) -> Result<String, String> {
    use escrow::{Consent, EscrowJournal, Outcome, Party, Role, Ruling, SignerCtx};
    let e = |e: zbond_testnet::Error| e.to_string();
    match a.pos.get(1).map(String::as_str) {
        Some("arbiter-key") => {
            let out = PathBuf::from(a.req("out")?);
            let pk = escrow::new_arbiter_key(&out).map_err(e)?;
            Ok(format!(
                "arbiter identity key {} (SECRET, 0600)\narbiter_id={}\n",
                out.display(),
                hex::encode(pk)
            ))
        }
        Some("setup") => {
            let out = PathBuf::from(a.req("out")?);
            let net = net_arg(a)?.ok_or("escrow setup needs --network regtest|test")?;
            let birthday = match a.num("birthday")? {
                Some(b) => b,
                None => connect(a)?.latest().map_err(|e| e.to_string())?.0,
            };
            let deal32 = hex32(a.req("deal")?, "--deal")?;
            let amount = a.num("amount")?.ok_or("missing --amount")?;
            let p = escrow::SetupParams {
                deal32,
                terms_hash: terms_hash_arg(a, &deal32, amount, None)?,
                amount,
                collateral: a.num("collateral")?.unwrap_or(0),
                fee_cap: a.num("fee-cap")?.unwrap_or(escrow::DEFAULT_FEE_CAP),
                arb_fee_cap: 0,
                birthday,
                seller_ua: a.req("seller")?.to_string(),
                buyer_ua: a.req("buyer")?.to_string(),
                arbiter_id: hex32(a.req("arbiter-id")?, "--arbiter-id")?,
            };
            let g = escrow::generate(net, p).map_err(e)?;
            escrow::write_dir(&out, &g).map_err(e)?;
            let s = &g.setup;
            Ok(format!(
                "deal escrow FROST 2-of-3 (buyer=1, seller=2, arbiter=3; local DKG — bench) written to {}\n  buyer/seller/arbiter.share.json   SECRET 0600, one per party, never commit\n  escrow.setup.json                 public record\n\
                 setup_hash={}\ngroup_vk={}\namount={} zat  fee_cap={} zat  birthday={}\ndeposit_memo_hash={}\nESCROW_UA={}\n",
                out.display(),
                hex::encode(s.setup_hash().map_err(e)?),
                hex::encode(s.group_vk),
                s.amount,
                s.fee_cap,
                s.birthday,
                hex::encode(s.deposit_memo_hash().map_err(e)?),
                s.escrow_ua
            ))
        }
        Some("check") => {
            let (dir, s) = escrow_dir(a)?;
            let role = Role::parse(a.req("role")?).map_err(e)?;
            let share = a
                .opt("share")
                .map(PathBuf::from)
                .unwrap_or_else(|| dir.join(role.share_file()));
            escrow::load_share(&share, &s, role).map_err(e)?;
            Ok(format!(
                "OK {}: setup valid (escrow UA = address 0 of the FVK whose ak is the group key; public package 2-of-3 of\n   participants 1..3 with that key; setup_hash recomputed), share {} is participant {} of this group\nsetup_hash={}\nseller_payout_ua={}\nbuyer_refund_ua={}\namount={} zat\n",
                role.name(),
                share.display(),
                role.seat(),
                hex::encode(s.setup_hash().map_err(e)?),
                s.seller_ua,
                s.buyer_ua,
                s.amount
            ))
        }
        Some("deposit") => {
            let (_, s) = escrow_dir(a)?;
            let w = MemberWallet::load(&PathBuf::from(a.req("wallet")?)).map_err(e)?;
            let who = Role::parse(a.opt("as").unwrap_or("buyer")).map_err(e)?;
            let conf = a.num("conf")?.unwrap_or(1);
            let src = escrow_src(a, &s, Some(who))?;
            let to = s.escrow_addr().map_err(e)?;
            let (value, memo, dom, mh) = match who {
                Role::Buyer => {
                    if s.collateral > 0 {
                        // D-85: the buyer's own gate — the seller's collateral must already be in the escrow.
                        let have = escrow::status(&src, &s)
                            .map_err(e)?
                            .collateral_unspent(conf);
                        if have < s.collateral {
                            return Err(format!(
                                "the seller's collateral is not in the escrow yet: {have} of {} zat (≥ {conf} conf); pay only after it is",
                                s.collateral
                            ));
                        }
                    }
                    (
                        s.amount,
                        s.deposit_memo().map_err(e)?,
                        "ZKF_EscrowDeposit_v1",
                        s.deposit_memo_hash().map_err(e)?,
                    )
                }
                Role::Seller if s.collateral > 0 => (
                    s.collateral,
                    s.collateral_memo().map_err(e)?,
                    escrow::DOM_COLLATERAL,
                    s.collateral_memo_hash().map_err(e)?,
                ),
                _ => {
                    return Err(
                        "--as buyer (the price) or --as seller (the collateral of a D-85 escrow)"
                            .into(),
                    )
                }
            };
            let sent = w.send(&src, &to, value, memo, conf).map_err(e)?;
            Ok(format!(
                "{} {value} zat (fee {} zat) to the escrow, memo H(\"{dom}\", setup_hash) = {}\nDEPOSIT_TXID={}\n",
                if who == Role::Buyer { "deposit" } else { "collateral" },
                sent.fee,
                hex::encode(mh),
                txid_display(&sent.txid)
            ))
        }
        Some("status") => {
            let (_, s) = escrow_dir(a)?;
            let conf = a.num("conf")?.unwrap_or(1);
            let src = escrow_src(a, &s, None)?;
            let st = escrow::status(&src, &s).map_err(e)?;
            let mut o = format!(
                "escrow {}\nsetup_hash {}  tip {}  birthday {}\n",
                s.escrow_ua,
                hex::encode(s.setup_hash().map_err(e)?),
                st.tip,
                s.birthday
            );
            for n in &st.notes {
                o += &format!(
                    "  height {}  tx {} action {}  {} zat  confirmations {}  memo {}  {}\n",
                    n.note.height,
                    txid_display(&n.note.txid),
                    n.note.action_idx,
                    n.note.value(),
                    n.confirmations,
                    if n.deposit_memo {
                        "deposit(setup_hash)"
                    } else if n.collateral_memo {
                        "collateral(setup_hash)"
                    } else {
                        "OTHER"
                    },
                    if n.spent { "SPENT" } else { "unspent" }
                );
            }
            let un = st.unspent(conf);
            let state = if st.notes.is_empty() {
                "EMPTY"
            } else if st.notes.iter().all(|n| n.spent) {
                "SPENT"
            } else if un >= s.amount + s.collateral && st.collateral_unspent(conf) >= s.collateral {
                "FUNDED"
            } else {
                "UNDERFUNDED"
            };
            if s.collateral > 0 {
                o += &format!(
                    "seller collateral: {} of {} zat (unspent, ≥ {conf} conf)\n",
                    st.collateral_unspent(conf),
                    s.collateral
                );
            }
            o += &format!(
                "received {} zat with the deposit memo; unspent (≥ {conf} conf) {un} zat of {} required\nSTATUS={state}\n",
                st.deposited(),
                s.amount + s.collateral
            );
            Ok(o)
        }
        Some("rule") => {
            let (_, s) = escrow_dir(a)?;
            let sk = escrow::load_arbiter_key(&PathBuf::from(a.req("arbiter-key")?)).map_err(e)?;
            if sk.verifying_key().to_bytes() != s.arbiter_id {
                return Err("this arbiter key is not the escrow's arbiter id".into());
            }
            let o = Outcome::parse(a.req("outcome")?).map_err(e)?;
            let r = Ruling::sign(&sk, s.setup_hash().map_err(e)?, o);
            r.verify(&s)?;
            let out = PathBuf::from(a.req("out")?);
            treasury::write_new(
                &out,
                serde_json::to_string_pretty(&r.to_json())
                    .unwrap()
                    .as_bytes(),
                0o644,
            )
            .map_err(e)?;
            Ok(format!(
                "ruling {} → {} (Ed25519 over H(\"ZKF_EscrowRuling_v1\", setup_hash ‖ outcome))\n",
                out.display(),
                o.name()
            ))
        }
        Some("execute") => {
            let (dir, s) = escrow_dir(a)?;
            let o = Outcome::parse(a.req("outcome")?).map_err(e)?;
            let conf = a.num("conf")?.unwrap_or(1);
            let roles: Vec<Role> = a
                .req("signers")?
                .split(',')
                .map(Role::parse)
                .collect::<Result<_, _>>()
                .map_err(e)?;
            let sealed_ruling = match a.opt("sealed-ruling") {
                Some(f) => {
                    Some(zbond_testnet::sealed::SealedRuling::from_json(&read_j(f)?).map_err(e)?)
                }
                None => None,
            };
            let assigned = match a.opt("assigned") {
                Some(f) => Some(
                    zbond_testnet::sealed::AssignedArbiter::from_json(
                        &read_j(f)?,
                        &s.setup_hash().map_err(e)?,
                    )
                    .map_err(e)?,
                ),
                None => None,
            };
            let ruling = match a.opt("ruling") {
                Some(f) => Some(
                    Ruling::from_json(
                        &serde_json::from_str(
                            &std::fs::read_to_string(f).map_err(|x| format!("{f}: {x}"))?,
                        )
                        .map_err(|x| x.to_string())?,
                    )
                    .map_err(e)?,
                ),
                None => None,
            };
            // D-86: an outcome the sealed arbiter signs pays its fee (snapshot from the replay's ArbiterAssigned).
            let arb = match (
                &assigned,
                roles.contains(&Role::Arbiter) && s.sealed.is_some(),
            ) {
                (Some(x), true) => x.arb_fee(&s).map_err(e)?,
                _ => None,
            };
            let t0 = std::time::Instant::now();
            // coordinator (untrusted by the parties)
            let csrc = escrow_src(a, &s, None)?;
            let prep = escrow::prepare(&csrc, &s, o, conf, arb.as_ref()).map_err(e)?;
            let buyer_a = s.buyer_addr().map_err(e)?;
            let seller_a = s.seller_addr().map_err(e)?;
            let to_txt = prep
                .payouts
                .iter()
                .map(|(_, to, v)| {
                    format!(
                        "{} ({v} zat)",
                        if *to == buyer_a {
                            "buyer refund UA"
                        } else if *to == seller_a {
                            "seller payout UA"
                        } else {
                            "arbiter fee UA"
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join(" + ");
            let mut out = format!(
                "coordinator: {} of {} zat from {} escrow note(s) → {} = {} zat, fee {} zat, anchor {}, target {}, expiry {}; proven in {:.1?}\n",
                o.name(),
                prep.total_in,
                prep.notes.len(),
                to_txt,
                prep.value,
                prep.fee,
                prep.anchor_height,
                prep.target_height,
                prep.expiry_height,
                t0.elapsed()
            );
            // each party: own share, own lightwalletd view, own consent, own journal
            let mut views = vec![];
            let mut journals = vec![];
            let mut kps = vec![];
            for r in &roles {
                let kp = escrow::load_share(&dir.join(r.share_file()), &s, *r).map_err(e)?;
                let src = escrow_src(a, &s, Some(*r))?;
                let (tip, branch, notes) = escrow::own_view(&src, &s, conf).map_err(e)?;
                let paid = escrow::buyer_paid(&src, &s, &notes).map_err(e)?;
                let jp = a
                    .opt(&format!("journal-{}", r.name()))
                    .map(PathBuf::from)
                    .unwrap_or_else(|| dir.join(format!("{}.escrow-journal", r.name())));
                journals.push(EscrowJournal::open(&jp)?);
                out += &format!("{}: own view tip {tip}, branch {branch:08x}, {} unspent escrow note(s){}; journal {}\n", r.name(), notes.len(),
                    if s.collateral > 0 { format!(", buyer paid {paid} zat (deposit memo, own scan)") } else { String::new() }, jp.display());
                views.push((tip, branch, notes, paid));
                kps.push(kp);
            }
            let mut parties = vec![];
            for (((r, kp), (tip, branch, notes, paid)), j) in
                roles.iter().zip(kps).zip(&views).zip(journals.iter_mut())
            {
                let consent = match r {
                    Role::Buyer => Consent::Buyer {
                        confirms_receipt: yes(a, "confirm-receipt")?,
                    },
                    Role::Seller => Consent::Seller {
                        agrees_refund: yes(a, "agree-refund")?,
                    },
                    Role::Arbiter if s.sealed.is_some() => Consent::ArbiterSealed {
                        ruling: sealed_ruling.clone(),
                        assigned: assigned.clone(),
                    },
                    Role::Arbiter => Consent::Arbiter {
                        ruling: ruling.clone(),
                    },
                };
                parties.push(Party {
                    kp,
                    ctx: SignerCtx {
                        setup: &s,
                        outcome: o,
                        consent,
                        zc_tip: *tip,
                        branch_id: *branch,
                        own_notes: notes,
                        buyer_paid: *paid,
                        arb_fee: arb,
                    },
                    journal: j,
                });
            }
            let (signed, approvals) =
                escrow::sign_outcome(&prep.pczt, &s, parties).map_err(|x| x.to_string())?;
            out += &format!(
                "policy passed for {} (each on its own PCZT copy, before round 1); sighash {}; FROST 2-of-3 aggregated under rk, {} spend(s)\n",
                roles.iter().map(|r| r.name()).collect::<Vec<_>>().join(" + "),
                hex::encode(approvals[0].sighash),
                approvals[0].spends.len()
            );
            let (txid, raw) = zbond_testnet::payout::broadcast(&csrc, signed).map_err(e)?;
            out += &format!(
                "broadcast {} bytes in {:.1?}\nOUTCOME={}\nVALUE={}\nFEE={}\nTXID={}\n",
                raw.len(),
                t0.elapsed(),
                o.name(),
                prep.value,
                prep.fee,
                txid_display(&txid)
            );
            Ok(out)
        }
        Some("receipt") => {
            let (_, s) = escrow_dir(a)?;
            let mut t = hex32(a.req("txid")?, "--txid")?;
            t.reverse();
            let src = escrow_src(a, &s, None)?;
            let Some(h) = src.mined_height(&t, s.birthday).map_err(e)? else {
                return Err(format!("transaction is in no block since the escrow birthday {} (still in the mempool, or not this escrow's)", s.birthday));
            };
            let raw = src.raw_transaction_at(&t, h).map_err(e)?;
            let pubk = s.as_treasury();
            let rec = zbond_testnet::payout::recover_outputs(&pubk, &raw).map_err(e)?;
            let want = a.num("action")?;
            let mut out = String::new();
            for r in rec
                .iter()
                .filter(|r| r.value > 0 && want.is_none_or(|w| w == r.action as u64))
            {
                let ock = zbond_testnet::payout::receipt_ock(&pubk, &raw, r.action).map_err(e)?;
                let to = orchard::Address::from_raw_address_bytes(&r.recipient)
                    .into_option()
                    .ok_or("bad recipient")?;
                let ua = treasury::encode_ua(&s.net, &to).map_err(e)?;
                out += &format!(
                    "action {}: {} zat to {}
  memo hash {}
  give this to the third party (it opens this output only, no viewing key):
  zbond-testnet{} receipt --txid {} --action {} --ock {}
",
                    r.action,
                    r.value,
                    ua,
                    hex::encode(&r.memo[..32]),
                    if s.net == ZNet::Test {
                        String::new()
                    } else {
                        format!(" --network {}", s.net.name())
                    },
                    txid_display(&t),
                    r.action,
                    hex::encode(ock)
                );
            }
            if out.is_empty() {
                return Err("no escrow output in this transaction (or not that action)".into());
            }
            Ok(format!(
                "txid {} mined at {h}
{out}",
                txid_display(&t)
            ))
        }
        Some("verify") => {
            let (_, s) = escrow_dir(a)?;
            let mut t = hex32(a.req("txid")?, "--txid")?;
            t.reverse();
            let src = escrow_src(a, &s, None)?;
            let hint = a
                .opt("outcome")
                .map(Outcome::parse)
                .transpose()
                .map_err(e)?;
            let arb = match a.opt("assigned") {
                Some(f) => zbond_testnet::sealed::AssignedArbiter::from_json(
                    &read_j(f)?,
                    &s.setup_hash().map_err(e)?,
                )
                .map_err(e)?
                .arb_fee(&s)
                .map_err(e)?,
                None => None,
            };
            let v = escrow::verify_tx(&src, &s, &t, hint, arb.as_ref()).map_err(e)?;
            if hint.is_some_and(|h| h != v.outcome) {
                return Err(format!(
                    "the transaction is {}, not {}",
                    v.outcome.name(),
                    hint.unwrap().name()
                ));
            }
            let st = escrow::status(&src, &s).map_err(e)?;
            let left: u64 = st
                .notes
                .iter()
                .filter(|n| !n.spent)
                .map(|n| n.note.value())
                .sum();
            let outs = v
                .payouts
                .iter()
                .map(|(act, who, val)| format!("action {act}: {val} zat to the {who}"))
                .collect::<Vec<_>>()
                .join("; ");
            Ok(format!(
                "VERIFIED {}: tx mined at height {}, {} non-zero output(s) exactly as the payout formula ({outs}), memo H(\"{}\", setup_hash…), recovered with the escrow OVK; escrow unspent now {left} zat\n",
                v.outcome.name(),
                v.height,
                v.payouts.len(),
                v.outcome.domain(),
            ))
        }
        Some("sealed-dkg") => cmd_sealed_dkg(a),
        _ => Err(
            "escrow arbiter-key|setup|check|deposit|status|rule|execute|verify|sealed-dkg".into(),
        ),
    }
}

fn read_j(f: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(&std::fs::read_to_string(f).map_err(|x| format!("{f}: {x}"))?)
        .map_err(|x| format!("{f}: {x}"))
}

fn forum_genesis(a: &Args) -> Result<zbond_gov_core::Genesis, String> {
    let f = a.req("genesis")?;
    let b = std::fs::read(f).map_err(|x| format!("{f}: {x}"))?;
    zbond_gov_core::Genesis::from_cbor(&b).map_err(|c| format!("{f}: bad forum genesis 0x{c:04X}"))
}

/// `escrow sealed-dkg start|reveal|share|finish` (D-84): one step per call, so buyer and seller run it in separate
/// processes/directories and exchange only the public files (commit, reveal) and the peer's private share file.
fn cmd_sealed_dkg(a: &Args) -> Result<String, String> {
    use zbond_testnet::sealed;
    let e = |e: zbond_testnet::Error| e.to_string();
    let dir = PathBuf::from(a.req("dir")?);
    let role = escrow::Role::parse(a.req("role")?).map_err(e)?;
    if role == escrow::Role::Arbiter {
        return Err("sealed DKG has two dealers: buyer and seller".into());
    }
    match a.pos.get(2).map(String::as_str) {
        Some("start") => {
            let g = forum_genesis(a)?;
            if g.escrow.is_none() {
                return Err("the forum genesis has no escrow config (validator KEM keys, arbiter registry)".into());
            }
            let net = net_arg(a)?.ok_or("sealed-dkg start needs --network regtest|test")?;
            let birthday = match a.num("birthday")? {
                Some(b) => b,
                None => connect(a)?.latest().map_err(|e| e.to_string())?.0,
            };
            let deal32 = hex32(a.req("deal")?, "--deal")?;
            let amount = a.num("amount")?.ok_or("missing --amount")?;
            let inp = sealed::DkgInputs {
                net,
                params: escrow::SetupParams {
                    deal32,
                    terms_hash: terms_hash_arg(a, &deal32, amount, Some(g.chain_id()))?,
                    amount,
                    collateral: a.num("collateral")?.unwrap_or(0),
                    fee_cap: a.num("fee-cap")?.unwrap_or(escrow::DEFAULT_FEE_CAP),
                    arb_fee_cap: a.num("arb-fee-cap")?.unwrap_or(0),
                    birthday,
                    seller_ua: a.req("seller")?.to_string(),
                    buyer_ua: a.req("buyer")?.to_string(),
                    arbiter_id: [0; 32],
                },
                chain_id: g.chain_id(),
                buyer_id: hex32(a.req("buyer-id")?, "--buyer-id")?,
                seller_id: hex32(a.req("seller-id")?, "--seller-id")?,
            };
            std::fs::create_dir_all(&dir).map_err(|x| x.to_string())?;
            let c = sealed::dkg_start(&dir, role, &inp).map_err(e)?;
            Ok(format!("{}: polynomial (SECRET, 0600) and commitment {} in {}\nCOMMIT={}\n", role.name(), format_args!("{}.dkg-commit.json", role.name()), dir.display(), hex::encode(c)))
        }
        Some("reveal") => {
            let p = sealed::dkg_reveal(&dir, role, &PathBuf::from(a.req("peer-commit")?)).map_err(e)?;
            Ok(format!("{}: peer commitment recorded; reveal {}\n", role.name(), p.display()))
        }
        Some("share") => match sealed::dkg_share(&dir, role, &PathBuf::from(a.req("peer-reveal")?)) {
            Ok(p) => Ok(format!("{}: peer reveal verified (commitment, Schnorr PoK); private share for the peer {} (0600)\n", role.name(), p.display())),
            Err(x) if x.to_string().contains("ODD_Y") => {
                eprintln!("zbond-testnet: {x}");
                std::process::exit(3)
            }
            Err(x) => Err(x.to_string()),
        },
        Some("finish") => {
            let g = forum_genesis(a)?;
            let sk = a.opt("seat-keys").map(|f| sealed::SeatKeys::load(&PathBuf::from(f), &g.chain_id())).transpose().map_err(e)?;
            let f = sealed::dkg_finish(&dir, role, &PathBuf::from(a.req("peer-share")?), &PathBuf::from(a.req("peer-reveal")?), &g, sk.as_ref()).map_err(e)?;
            Ok(format!(
                "{}: FROST share {} (0600), setup v2 {}, seal {}\nSETUP_HASH={}\nESCROW_UA={}\n",
                role.name(),
                f.share_path.display(),
                dir.join(escrow::SETUP_FILE).display(),
                f.seal_path.display(),
                hex::encode(f.setup.setup_hash().map_err(e)?),
                f.setup.escrow_ua
            ))
        }
        _ => Err("escrow sealed-dkg start|reveal|share|finish".into()),
    }
}

fn run(argv: &[String]) -> Result<String, String> {
    let a = Args::parse(argv)?;
    match a.pos.first().map(String::as_str) {
        Some("info") => cmd_info(&a),
        Some("tx") => cmd_tx(&a),
        Some("receipt") => cmd_receipt(&a),
        Some("keygen") => cmd_keygen(&a),
        Some("show") => cmd_show(&a),
        Some("scan") => cmd_scan(&a),
        Some("memo-for") => cmd_memo_for(&a),
        Some("wallet") => cmd_wallet(&a),
        Some("escrow") => cmd_escrow(&a),
        _ => Ok(USAGE.to_string()),
    }
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match run(&argv) {
        Ok(s) => print!("{s}"),
        Err(e) => {
            eprintln!("zbond-testnet: {e}");
            std::process::exit(1);
        }
    }
}
