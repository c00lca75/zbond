//! `zbond-node`: devnet node.
//!
//! Leader:   zbond-node --data DIR --genesis G.cbor --keys DEMO_DIR [--port 7650] [--block-ms 1000] [--empty-ms MS]
//!                    [--anchor-every 30] [--zc-mine-per-block 1] [--zc-start-tip H]
//!           --zc-start-tip: a fresh mock Zcash starts at height H (mirror of a real chain: with
//!           --zc-mine-per-block 0 the mock advances only by POST /zc/mine, e.g. with each regtest block)
//! Observer: zbond-node --follow http://127.0.0.1:7650 [--port 7651] [--block-ms 1000]
//!           zbond-node --data DIR --readonly [--port 7652]
//! Real Zcash (feature `testnet`; any role): add --zcash lightwalletd=URL --treasury-keys DIR|treasury.public.json
//!           [--ca-file PEM]. The genesis must bind that treasury's UFVK. Every role scans with its own connection.
//!           Leader only: --anchor-wallet FILE (the wallet whose UFVK is genesis `anchor_ivk`) publishes the anchors
//!           (every --anchor-every blocks and at every §9 event, spec §10 p. 4).

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zbond_devnet::block::split_log;
use zbond_devnet::cli::parse_args;
use zbond_devnet::keys::load_validator_keys;
use zbond_devnet::mockzc::MockZcash;
use zbond_devnet::node::{Node, NodeCfg, ANCHOR_EVERY};
use zbond_devnet::zcreal::{self, RealSpec};
use zbond_devnet::{api, http};

fn die(e: impl std::fmt::Display) -> ! {
    eprintln!("zbond-node: {e}");
    std::process::exit(1);
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let a = parse_args(&argv);
    let num = |k: &str, d: u64| {
        a.opt(k)
            .map(|v| v.parse::<u64>().unwrap_or_else(|_| die(format!("--{k}"))))
            .unwrap_or(d)
    };
    let port = num("port", 7650) as u16;
    let block_ms = num("block-ms", 1000);
    // A leader with nothing to include makes an empty block only this often (default: every block slot). An empty
    // block every few seconds makes every client re-check thousands of blocks a day for nothing.
    let empty_ms = num("empty-ms", block_ms);
    let follow = a.opt("follow").map(str::to_string);
    let spec = RealSpec::from_flags(
        a.opt("zcash"),
        a.opt("treasury-keys").or(a.opt("treasury-public")),
        a.opt("ca-file"),
    )
    .unwrap_or_else(|e| die(e));
    let real_for = |g: &zbond_gov_core::Genesis| {
        spec.as_ref()
            .map(|s| zcreal::open(s, g).unwrap_or_else(|e| die(e)))
    };
    let node = if let Some(url) = &follow {
        let g = http::call(url, "GET", "/genesis", None).unwrap_or_else(|e| die(e));
        let bytes = hex::decode(g["genesis"].as_str().unwrap_or("")).unwrap_or_else(|e| die(e));
        let g = zbond_gov_core::Genesis::from_cbor(&bytes)
            .unwrap_or_else(|c| die(format!("genesis 0x{c:04X}")));
        let real = real_for(&g);
        Node::follower_with(g, url, real).unwrap_or_else(|e| die(e))
    } else {
        let dir = PathBuf::from(a.req("data").unwrap_or_else(|e| die(e)));
        if a.flag("readonly") {
            let g = zbond_devnet::keys::load_genesis(&dir.join("genesis.cbor"))
                .unwrap_or_else(|e| die(e));
            Node::open_readonly_with(&dir, real_for(&g)).unwrap_or_else(|e| die(e))
        } else {
            let gpath = a.opt("genesis").map(PathBuf::from);
            let gbytes = gpath
                .as_ref()
                .map(|p| std::fs::read(p).unwrap_or_else(|e| die(format!("{}: {e}", p.display()))));
            let gtmp = match &gbytes {
                Some(b) => zbond_gov_core::Genesis::from_cbor(b)
                    .unwrap_or_else(|c| die(format!("genesis 0x{c:04X}"))),
                None => zbond_devnet::keys::load_genesis(&dir.join("genesis.cbor"))
                    .unwrap_or_else(|e| die(e)),
            };
            let keys = load_validator_keys(
                &PathBuf::from(a.req("keys").unwrap_or_else(|e| die(e))),
                &gtmp,
            );
            let cfg = NodeCfg {
                anchor_every: num("anchor-every", ANCHOR_EVERY),
                mine_per_block: num("zc-mine-per-block", 1),
                // TEST ONLY (А-99): a censoring leader for the walk; refused unless ZKF_TEST_CENSOR=1
                censor_types: match a.opt("censor-types") {
                    Some(t) if std::env::var("ZKF_TEST_CENSOR").as_deref() == Ok("1") => t
                        .split(',')
                        .filter_map(|x| {
                            u64::from_str_radix(x.trim().trim_start_matches("0x"), 16).ok()
                        })
                        .collect(),
                    Some(_) => {
                        eprintln!("--censor-types is a test of censorship detection: set ZKF_TEST_CENSOR=1");
                        std::process::exit(2);
                    }
                    None => vec![],
                },
            };
            let real = real_for(&gtmp);
            let mut node = Node::open_leader_with(&dir, gbytes.as_deref(), keys, cfg, real)
                .unwrap_or_else(|e| die(e));
            if let Some(t) = a.opt("zc-start-tip") {
                let t = t.parse::<u64>().unwrap_or_else(|_| die("--zc-start-tip"));
                if node.real.is_some() {
                    die("--zc-start-tip is for the mock Zcash only");
                }
                if node.chain.height() > 0 {
                    eprintln!("zbond-node: --zc-start-tip ignored: the chain already has blocks");
                } else if !node.zc.start_at(t).unwrap_or_else(|e| die(e)) {
                    eprintln!(
                        "zbond-node: --zc-start-tip ignored: the mock journal already exists"
                    );
                }
            }
            node
        }
    };
    if let Some(r) = &node.real {
        eprintln!(
            "zbond-node: REAL Zcash {} via {} (treasury birthday {}, conf {}); {}",
            r.network,
            r.lightwalletd,
            r.birthday,
            node.chain.g.params.zc_conf,
            zcreal::STEP2
        );
    }
    let role = format!("{:?}", node.role);
    let h = node.chain.height();
    let node = Arc::new(Mutex::new(node));
    let listener = TcpListener::bind(("127.0.0.1", port))
        .unwrap_or_else(|e| die(format!("bind 127.0.0.1:{port}: {e}")));
    eprintln!(
        "zbond-node: {role} at height {h}, API http://127.0.0.1:{port}, block every {block_ms} ms"
    );

    match (
        a.opt("anchor-wallet"),
        node.lock().map(|n| n.real.is_some()).unwrap_or(false),
    ) {
        (Some(w), _) => eprintln!(
            "zbond-node: {}",
            zcreal::spawn_anchorer(node.clone(), &PathBuf::from(w)).unwrap_or_else(|e| die(e))
        ),
        (None, true) if follow.is_none() && !a.flag("readonly") => {
            eprintln!("zbond-node: WARNING: real Zcash leader without --anchor-wallet: no anchors are published (zbond-verify will FAIL `anchors`)")
        }
        _ => {}
    }
    let n2 = node.clone();
    let mut last_block = std::time::Instant::now();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(block_ms));
        let mut n = n2.lock().unwrap_or_else(|e| e.into_inner());
        let res = match &follow {
            None if n.role == zbond_devnet::node::Role::Leader
                && n.mempool.is_empty()
                && last_block.elapsed() < Duration::from_millis(empty_ms) =>
            {
                Ok(())
            }
            None if n.role == zbond_devnet::node::Role::Leader => {
                last_block = std::time::Instant::now();
                n.produce_block().map(|_| ())
            }
            None => n.refresh(),
            Some(url) => sync(&mut n, url),
        };
        if let Err(e) = res {
            // An observer that sees an invalid block stops following (the chain is not trusted).
            eprintln!("zbond-node: {e}");
            if follow.is_some() {
                std::process::exit(3);
            }
        }
    });
    let n3 = node.clone();
    http::serve(listener, move |req| api::handle(&n3, req));
}

fn sync(n: &mut Node, url: &str) -> Result<(), String> {
    let from = n.chain.height() + 1;
    let r = http::call(url, "GET", &format!("/blocks?from={from}&limit=200"), None)?;
    let mut log = vec![];
    for b in r["blocks"].as_array().ok_or("blocks")? {
        log.extend(hex::decode(b.as_str().unwrap_or("")).map_err(|e| e.to_string())?);
    }
    if log.is_empty() {
        return Ok(());
    }
    let zc = if n.real.is_some() {
        MockZcash::default()
    } else {
        MockZcash::from_json(&http::call(url, "GET", "/zc/chain", None)?)?
    };
    let k = n.apply_remote(split_log(&log)?, zc)?;
    if k > 0 {
        eprintln!(
            "zbond-node: observer verified {k} block(s), height {}",
            n.chain.height()
        );
    }
    Ok(())
}
