//! The zbondd command line and trusted-window console, shared by the native binary (`main.rs`: TCP on 127.0.0.1 +
//! stdin) and the web build (`forum/web/engine`, D-88: a Worker; the trusted window is a separate page fed by the same
//! console text and commands). One copy of the start-up checks, banner and commands, so both versions behave alike.

use std::path::{Path, PathBuf};

use crate::node::NodeCfg;
use crate::Daemon;

pub const USAGE: &str = "zbondd [--home DIR] [--relay DIR] [--port 8787] [--node http://127.0.0.1:7650]   (listens on 127.0.0.1 only)\n     [--zcash-lightwalletd 127.0.0.1:9067 [--zcash-lightwalletd-check HOST:PORT] --zcash-network regtest]   (deal escrow; build with --features zcash)\n     [--tor | --proxy socks5h://HOST:PORT | --proxy http://HOST:PORT]   (lightwalletd through Tor or a proxy; the node and relay are local)";

pub fn arg(a: &[String], name: &str) -> Option<String> {
    a.iter()
        .position(|x| x == name)
        .and_then(|i| a.get(i + 1).cloned())
}

/// `--zcash-lightwalletd HOST:PORT --zcash-network regtest|test`: the deal escrow's own chain view (FE-1 §8d).
/// Web build: the value is the gRPC-web URL of a gateway (`https://gate.example/lwd`).
#[cfg(feature = "zcash")]
fn zcash(a: &[String], d: Daemon) -> Result<Daemon, String> {
    let (Some(lwd), net) = (arg(a, "--zcash-lightwalletd"), arg(a, "--zcash-network")) else {
        return Ok(d);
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
        crate::node::parse_node_url(v).map(NodeCfg::new)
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
    let node = match arg(a, "--node").map(|u| node_arg(&u)) {
        None => None,
        Some(Ok(n)) => Some(n),
        Some(Err(e)) => return Err((2, format!("zbondd: {e}"))),
    };
    if a.iter().any(|x| x == "--node") && node.is_none() {
        return Err((
            2,
            "zbondd: --node needs a value: http://127.0.0.1:PORT".into(),
        ));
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
        [] => return None,
        _ => {
            "commands: y <id> (approve) | n <id> (decline) | pair (new link) | ask all|money".into()
        }
    })
}
