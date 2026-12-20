//! The zbondd command line and trusted-window console, shared by the native binary (`main.rs`: TCP on 127.0.0.1 +
//! stdin) and the web build (`forum/web/engine`, D-88: a Worker; the trusted window is a separate page fed by the same
//! console text and commands). One copy of the start-up checks, banner and commands, so both versions behave alike.

use std::path::{Path, PathBuf};

use crate::node::NodeCfg;
use crate::Daemon;

pub const USAGE: &str = "zbondd [--home DIR] [--relay DIR] [--port 8787] [--node http://127.0.0.1:7650[/node]] [--node-main URL] [--plain]   (listens on 127.0.0.1 only; --node: the testnet forum chain, --node-main: the mainnet one, used on mainnet; --plain: line console instead of the clickable window)\n     [--zcash-lightwalletd 127.0.0.1:9067 [--zcash-lightwalletd-check HOST:PORT] --zcash-network regtest]   (deal escrow; build with --features zcash)\n     [--tor | --proxy socks5h://HOST:PORT | --proxy http://HOST:PORT]   (lightwalletd and the USD rate through Tor or a proxy; the node and relay are local)\n     [--price-url URL | --no-price-feed]   (USD rate for the price helper: CoinGecko by default, or a gateway's /rate.json)\n     [--faucet-url https://zbond.cc]   (the \"free test coins\" button through that gateway's faucet; it learns your address)";

pub fn arg(a: &[String], name: &str) -> Option<String> {
    a.iter()
        .position(|x| x == name)
        .and_then(|i| a.get(i + 1).cloned())
}

/// `--zcash-lightwalletd HOST:PORT --zcash-network regtest|test`: the deal escrow's own chain view (FE-1 §8d).
/// Web build: the value is the gRPC-web URL of a gateway (`https://gate.example/lwd`).
#[cfg(feature = "zcash")]
fn zcash(a: &[String], d: Daemon) -> Result<Daemon, String> {
    // desktop: without the flags, the network chosen in the console (`net …`, `network.json` in the home), as the web
    // version keeps the network of an account between sign-ins
    #[cfg(not(target_os = "wasi"))]
    let saved = match arg(a, "--zcash-lightwalletd") {
        None => saved_net(&d.home_dir()),
        Some(_) => None,
    };
    #[cfg(target_os = "wasi")]
    let saved: Option<(String, String)> = None;
    let (lwd, net) = match (arg(a, "--zcash-lightwalletd"), saved) {
        (Some(l), _) => (l, arg(a, "--zcash-network")),
        (None, Some((n, l))) => {
            eprintln!("zbondd: Zcash {n} (chosen with `net` in this window), lightwalletd {l}");
            (l, Some(n))
        }
        (None, None) => return Ok(d),
    };
    // the IP is the one thing a gateway or lightwalletd operator learns: hide it behind Tor or a proxy (doc 56 §4)
    #[cfg(not(target_os = "wasi"))]
    {
        use zbond_testnet::net;
        let p = match (a.iter().any(|x| x == "--tor"), arg(a, "--proxy")) {
            (true, Some(_)) => return Err("--tor and --proxy: pick one".into()),
            (true, None) => Some(net::parse_proxy("socks5h://127.0.0.1:9050")),
            (false, Some(u)) => Some(net::parse_proxy(&u)),
            (false, None) => None,
        };
        if let Some(p) = p {
            net::set_proxy(Some(p.map_err(|e| format!("--proxy: {e}"))?))
                .map_err(|e| e.to_string())?;
            crate::PROXIED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // the USD rate for the price helper, through the proxy just set (`--price-url`, `--no-price-feed`)
        if !a.iter().any(|x| x == "--no-price-feed") {
            let url =
                arg(a, "--price-url").unwrap_or_else(|| zbond_testnet::price::DEFAULT_URL.into());
            let f = std::sync::Arc::new(
                zbond_testnet::price::Feed::new(&url).map_err(|e| format!("--price-url: {e}"))?,
            );
            if crate::PRICE.set(std::sync::Arc::clone(&f)).is_ok() {
                f.run("zbondd");
            }
        }
        // test coins from a gateway's faucet, as the web version's button (`--faucet-url https://zbond.cc`)
        if let Some(u) = arg(a, "--faucet-url") {
            let u = u.trim_end_matches('/').to_string();
            zbond_testnet::price::parse_url(&u).map_err(|e| format!("--faucet-url: {e}"))?;
            let _ = crate::FAUCET.set(u);
        }
    }
    let net = zbond_testnet::network::ZNet::from_args(net.as_deref().unwrap_or("regtest"), None)
        .map_err(|e| e.to_string())?;
    crate::escrow::set_mainnet(net == zbond_testnet::network::ZNet::Main);
    let url = if lwd.contains("://") {
        lwd
    } else {
        format!("http://{lwd}")
    };
    let chain = crate::escrow::Lwd { url, net };
    crate::escrow::Chain::tip(&chain).map_err(|e| {
        if a.iter().any(|x| x == "--tor") && e.contains("refused") {
            format!("--zcash-lightwalletd: {e}\n  --tor: is Tor running? It must listen on 127.0.0.1:9050 (Tor Browser: --proxy socks5h://127.0.0.1:9150)")
        } else {
            format!("--zcash-lightwalletd: {e}")
        }
    })?;
    // А-57.3: an optional second, independent lightwalletd; money counts only when both views agree
    let Some(check) = arg(a, "--zcash-lightwalletd-check") else {
        return Ok(d.with_zcash(Box::new(chain)));
    };
    let url = if check.contains("://") {
        check
    } else {
        format!("http://{check}")
    };
    let b = crate::escrow::Lwd { url, net };
    crate::escrow::Chain::tip(&b).map_err(|e| format!("--zcash-lightwalletd-check: {e}"))?;
    Ok(d.with_zcash(Box::new(crate::escrow::Checked {
        a: Box::new(chain),
        b: Box::new(b),
    })))
}

#[cfg(not(feature = "zcash"))]
fn zcash(a: &[String], d: Daemon) -> Result<Daemon, String> {
    if arg(a, "--zcash-lightwalletd").is_some()
        || arg(a, "--proxy").is_some()
        || a.iter().any(|x| x == "--tor")
    {
        return Err(
            "this zbondd is built without the `zcash` feature (cargo build -p zbondd --features zcash)"
                .into(),
        );
    }
    Ok(d)
}

/// `--node`: natively only `http://127.0.0.1:PORT`; in the web build an `http(s)://` URL (the browser reaches it).
fn node_arg(v: &str) -> Result<NodeCfg, String> {
    #[cfg(target_os = "wasi")]
    {
        crate::node::set_web_base(v)?;
        Ok(NodeCfg::new(0))
    }
    #[cfg(not(target_os = "wasi"))]
    {
        crate::node::parse_node(v)
    }
}

/// Builds the daemon from the command line. `Err((exit code, message))`.
pub fn build(a: &[String]) -> Result<(Daemon, PathBuf), (i32, String)> {
    let dir = |flag: &str, sub: &str| {
        arg(a, flag)
            .map(PathBuf::from)
            .or_else(|| zbond_chat::platform::default_data_dir().map(|d| d.join(sub)))
    };
    let (Some(home), Some(relay)) = (dir("--home", "home"), dir("--relay", "relay")) else {
        return Err((
            2,
            format!("{USAGE}\nzbondd: no platform data directory (HOME / LOCALAPPDATA unset): pass --home and --relay"),
        ));
    };
    let port: u16 = arg(a, "--port")
        .and_then(|p| p.parse().ok())
        .unwrap_or(8787);
    // An arbiter keeps two separate deposits: its testnet stake on the testnet forum chain (`--node`) and its mainnet
    // stake on the mainnet forum chain (`--node-main`). Each forum chain watches one Zcash network, so the node is
    // picked by the network this run uses.
    let flag = if run_is_mainnet(a, &home) && a.iter().any(|x| x == "--node-main") {
        "--node-main"
    } else {
        "--node"
    };
    let node = match arg(a, flag).map(|u| node_arg(&u)) {
        None => None,
        Some(Ok(n)) => Some(n),
        Some(Err(e)) => return Err((2, format!("zbondd: {flag}: {e}"))),
    };
    if a.iter().any(|x| x == flag) && node.is_none() {
        return Err((
            2,
            format!("zbondd: {flag} needs a value: http://127.0.0.1:PORT"),
        ));
    }
    // First run of the native app: no identity yet → make one here (the same as `zbond-chat init`), so one command
    // opens the app. The web build never does this: its secure window creates or restores the account.
    #[cfg(not(target_family = "wasm"))]
    if !home.join("seed").exists() {
        zbond_chat::init(&home, &relay, None).map_err(|e| (1, format!("zbondd: first run: {e}")))?;
    }
    let d = Daemon::new(&home, &relay, port).and_then(|d| match node {
        Some(n) => d.with_node(n),
        None => Ok(d),
    });
    let d = d
        .and_then(|d| zcash(a, d))
        .map_err(|e| (1, format!("zbondd: {e}")))?;
    Ok((d, home))
}

fn escrow_line(d: &Daemon) -> String {
    let i = d.escrow_status();
    match i["available"].as_bool() {
        Some(true) => format!(
            "{} (FROST 2-of-3 deal escrow; every signature and payment is approved here)",
            i["chain"].as_str().unwrap_or("")
        ),
        _ => format!("off ({})", i["reason"].as_str().unwrap_or("")),
    }
}

/// The trusted window's start text; `open` = the pairing link (natively a URL, in the web build the page pairs itself).
pub fn banner(d: &Daemon, home: &Path, open: &str) -> String {
    let mut s = String::from("zbondd — trusted window (keys never leave this process)\n");
    s += &format!("  my ID    {}\n", d.my_id());
    s += &format!("  home     {}\n", home.display());
    if !zbond_chat::platform::is_private(home).unwrap_or(false) {
        s += "  WARNING  home is not owner-only (other accounts or groups have access); see FE-1 §9\n";
    }
    s += &format!(
        "  release  {}  (BLAKE3 of ui.lock; compare with the release journal)\n",
        d.release
    );
    match d.node() {
        Some(n) => s += &format!("  node     {}  (read-only proxy: /status /block /block-list /find-block; data unverified)\n", n.authority()),
        None => s += "  node     none  (Network pages empty; start with --node http://127.0.0.1:PORT)\n",
    }
    s += &format!("  escrow   {}\n", escrow_line(d));
    s += &format!("  open     {open}\n");
    s += "  commands: y <id> | n <id> | pair | help";
    #[cfg(not(target_os = "wasi"))]
    {
        s += " | seed (recovery key) | net (Zcash network) | passkey";
    }
    s
}

/// One console line → the answer to print (`None` for an empty line).
pub fn console(d: &Daemon, line: &str) -> Option<String> {
    let parts: Vec<&str> = line.split_whitespace().collect();
    Some(match parts.as_slice() {
        ["y", id] | ["n", id] => match id.parse::<u64>() {
            Ok(id) => d.confirm(id, parts[0] == "y"),
            Err(_) => "usage: y <id> | n <id>".into(),
        },
        ["pair"] => format!(
            "new pairing link (old token revoked on use): {}",
            d.new_pairing()
        ),
        ["ask"] => format!("ask: {}", d.ask_mode()),
        ["ask", m @ ("all" | "money")] => d.set_ask_mode(m),
        // desktop only (the web's trusted window passes y/n/pair/ask/help alone and has its own buttons for these)
        #[cfg(not(target_os = "wasi"))]
        ["passkey"] => d.passkey_console(""),
        #[cfg(not(target_os = "wasi"))]
        ["passkey", c @ ("yes" | "no" | "off")] => d.passkey_console(c),
        #[cfg(not(target_os = "wasi"))]
        ["seed"] => recovery_key(d),
        #[cfg(not(target_os = "wasi"))]
        ["net"] => net_status(d),
        #[cfg(not(target_os = "wasi"))]
        ["net", "test"] => set_net(d, "test"),
        #[cfg(not(target_os = "wasi"))]
        ["net", "main", "real-zec"] => set_net(d, "main"),
        #[cfg(not(target_os = "wasi"))]
        ["net", "main"] => "mainnet holds real ZEC: type  net main real-zec  to confirm".into(),
        [] => return None,
        _ => {
            #[cfg(not(target_os = "wasi"))]
            let more =
                " | seed (recovery key) | net [test | main real-zec] | passkey [yes | no | off]";
            #[cfg(target_os = "wasi")]
            let more = "";
            format!("commands: y <id> (approve) | n <id> (decline) | pair (new link) | ask all|money{more}")
        }
    })
}

/// The lightwalletd the desktop app uses for a network chosen with `net` (the flags still override it).
#[cfg(not(target_os = "wasi"))]
pub fn default_lwd(net: &str) -> &'static str {
    if net == "main" {
        "https://zec.rocks:443"
    } else {
        "https://testnet.zec.rocks:443"
    }
}

/// `network.json` in the home: `{"network": "test"|"main", "lightwalletd": URL}`, written by `net`.
#[cfg(not(target_os = "wasi"))]
pub const NET_FILE: &str = "network.json";

/// Does this run use the Zcash mainnet (`--zcash-network main`, or `net main` saved in the home)?
fn run_is_mainnet(a: &[String], home: &Path) -> bool {
    if arg(a, "--zcash-lightwalletd").is_some() {
        return arg(a, "--zcash-network").as_deref() == Some("main");
    }
    #[cfg(not(target_os = "wasi"))]
    {
        saved_net(home).is_some_and(|(n, _)| n == "main")
    }
    #[cfg(target_os = "wasi")]
    {
        let _ = home;
        false
    }
}

#[cfg(not(target_os = "wasi"))]
fn saved_net(home: &Path) -> Option<(String, String)> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(home.join(NET_FILE)).ok()?).ok()?;
    let n = v.get("network")?.as_str()?;
    if !matches!(n, "test" | "main") {
        return None;
    }
    let l = v
        .get("lightwalletd")
        .and_then(|l| l.as_str())
        .unwrap_or_else(|| default_lwd(n));
    Some((n.to_string(), l.to_string()))
}

#[cfg(not(target_os = "wasi"))]
fn net_status(d: &Daemon) -> String {
    let now = if crate::escrow_mainnet() {
        "MAINNET (real ZEC)"
    } else {
        "testnet or regtest"
    };
    match saved_net(&d.home_dir()) {
        Some((n, l)) => format!("network now: {now}; chosen for the next start: {n} ({l}). Change: net test | net main real-zec"),
        None => format!("network now: {now} (from the command line). Change: net test | net main real-zec"),
    }
}

/// `net test` / `net main real-zec`: the desktop version of the web's network switch. Same keys and name; each network
/// keeps its own wallet file in the home. It takes effect at the next start, as the web version signs in again.
#[cfg(not(target_os = "wasi"))]
fn set_net(d: &Daemon, net: &str) -> String {
    let v = serde_json::json!({ "network": net, "lightwalletd": default_lwd(net) });
    match std::fs::write(d.home_dir().join(NET_FILE), v.to_string()) {
        Ok(()) => format!(
            "Zcash network set to {}. Stop ZBOND (Ctrl-C) and start it again without --zcash-network / --zcash-lightwalletd; it then uses {}.",
            if net == "main" { "MAINNET (real ZEC)" } else { "testnet" },
            default_lwd(net)
        ),
        Err(e) => format!("could not save the network: {e}"),
    }
}

/// `seed`: the 64-character recovery key, as the web version's "Show my recovery key". Only in this window: the page
/// cannot run console commands. Restore on any device: `zbond-chat --home DIR init --seed KEY`, or "I have a recovery
/// key" on the web.
#[cfg(not(target_os = "wasi"))]
fn recovery_key(d: &Daemon) -> String {
    match std::fs::read_to_string(d.home_dir().join("seed")) {
        Ok(k) if crate::HEX64_RE(k.trim()) => format!(
            "RECOVERY KEY (anyone with it controls your account and money; write it down, never paste it into a page):\n  {}\nRestore: zbond-chat --home DIR init --seed <key>, or \"I have a recovery key\" on the web",
            k.trim()
        ),
        _ => "no recovery key in this home".into(),
    }
}
