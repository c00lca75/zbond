//! `zbond-webgate --listen 127.0.0.1:8790 --relay DIR [--static web/dist] [--node-port 7650]
//!              [--lightwalletd http://127.0.0.1:9067 --network regtest] [--relay-quota-mb 2048]
//!              [--mirror https://other-gate ...] [--upstream https://public-gate ...] [--mirror-secs 3]
//!              [--faucet-cmd PROGRAM --faucet-zat N [--faucet-max 200]]`
//! `--faucet-cmd`: test coins for newcomers (testnet/regtest only). `POST /faucet {"ua": …}` runs `PROGRAM UA ZAT`
//! (no shell; the UA is checked first), once per address, one run at a time, at most `--faucet-max` in all.
//! `--write-per-min N` (default 120, 0 = off): relay writes per client address per minute (А-57.9); behind a
//! reverse proxy add `--trust-forwarded` so the address is the last `X-Forwarded-For` entry, not the proxy's.
//! `--write-mb-per-min N` (default 32, 0 = off): relay bytes per client address per minute (А-73.5). An IPv6
//! client counts by its /64.
//! `--upstream` = `--mirror` plus push: for a gateway next to a native zbondd (behind NAT) that a public gateway
//! cannot pull from.
//! `--tor` / `--proxy socks5h://HOST:PORT|http://HOST:PORT` (А-76): lightwalletd, mirrors and upstream through Tor or
//! a proxy, names resolved by the proxy; loopback stays direct. `--submit-per-min N` (default 60): node envelopes and
//! transactions per client address per minute (А-73.8).
//! `--pack DIR [--pack-batch-secs 5] [--pack-epoch-secs 86400]` (doc 56 §3б): the blob folder `b/` is kept in epoch
//! files under DIR (outside the relay folder, never served), written in shuffled batches; a co-located native zbondd
//! then needs its own gateway with `--upstream` to this one.
//! The gateway of the web version (D-88); see the crate docs for what it serves and what it never holds.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use zbond_webgate::{
    grpcweb, node, read_request_ex, relay, static_file, write_response, write_response_keep, Resp,
    READ_TIMEOUT,
};

/// А-113: connections are kept open between requests (a page load asks for dozens of files), so an idle one counts
/// against this too. A browser opens at most six to one origin; 128 leaves room for a testnet's visitors and a
/// co-located node.
const MAX_CONNS: usize = 128;
/// How long an already served connection waits for its next request before it is closed (a burst of a page load asks
/// for everything within this; an idle slot is not held for the full [`READ_TIMEOUT`]).
const KEEPALIVE_IDLE: std::time::Duration = std::time::Duration::from_secs(5);

fn arg(a: &[String], k: &str) -> Option<String> {
    a.iter()
        .position(|x| x == k)
        .and_then(|i| a.get(i + 1).cloned())
}

struct Gate {
    relay: PathBuf,
    stat: Option<PathBuf>,
    node_port: Option<u16>,
    lwd: Option<(tokio::runtime::Runtime, tonic::transport::Channel)>,
    /// `--network` as given (`regtest` / `test`), published in `/gate.json` so the page preselects it.
    network: String,
    /// Relay writes are unauthenticated (А-36.8) and go to the blob folder `b/` only (А-111): on a public gateway the
    /// total size is capped (А-37.2).
    quota: u64,
    used: AtomicU64,
    write_lock: Mutex<()>,
    faucet: Option<Faucet>,
    /// `--onion ADDR.onion`: this site's onion address, published in `/gate.json` so the page can offer it (the web
    /// version's counterpart of the desktop app's `--tor`).
    onion: Option<String>,
    /// `--node-upstream URL`: `/node/*` goes to that site's gateway (a home gateway next to a desktop zbondd).
    node_upstream: Option<String>,
    /// `/rate.json`: the cached ZEC rate (`--no-price-feed`: none).
    price: Option<Arc<zbond_testnet::price::Feed>>,
    rate: Rate,
    /// А-73.8: what reaches the node or Zcash (`/node/submit`, `SendTransaction`) has its own bucket per address, so
    /// a flood costs the node and lightwalletd no more than this, and relay writes never starve a payment.
    submit_rate: Rate,
    /// А-73.5: relay bytes written per address per minute (`--write-mb-per-min`, default 32).
    byte_rate: Rate,
}

/// Relay writes per client address (А-57.9): anyone may write, but nobody may flood the relay for everyone else.
/// A token bucket per address: `per_min` tokens, refilled evenly. A write over the limit gets 429 and is not stored.
struct Rate {
    per_min: f64,
    trust_fwd: bool,
    buckets: Mutex<std::collections::HashMap<String, (f64, std::time::Instant)>>,
}

impl Rate {
    fn who(&self, peer: &str, r: &zbond_webgate::Req) -> String {
        addr_key(match (self.trust_fwd, r.header("x-forwarded-for")) {
            (true, Some(f)) => f.rsplit(',').next().unwrap_or(peer).trim(),
            _ => peer,
        })
    }
    fn take(&self, who: &str) -> bool {
        self.take_n(who, 1.0)
    }
    /// Spends `cost` tokens (a write of `n` bytes in the byte bucket, А-73.5); a cost above the whole bucket never
    /// passes.
    fn take_n(&self, who: &str, cost: f64) -> bool {
        if self.per_min <= 0.0 {
            return true;
        }
        let now = std::time::Instant::now();
        let mut b = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if b.len() > 100_000 {
            b.retain(|_, (_, t)| now.duration_since(*t).as_secs() < 120); // forget the idle ones
        }
        let (tokens, at) = b.entry(who.to_string()).or_insert((self.per_min, now));
        *tokens = (*tokens + now.duration_since(*at).as_secs_f64() * self.per_min / 60.0)
            .min(self.per_min);
        *at = now;
        if *tokens >= cost {
            *tokens -= cost;
            true
        } else {
            false
        }
    }
}

/// The bucket key of a client address (А-73.5): an IPv6 address counts by its /64 (one host usually holds a whole
/// /64, so a per-address limit alone would be no limit), an IPv4-mapped one as IPv4; anything else as given.
fn addr_key(a: &str) -> String {
    use std::net::IpAddr;
    let a = a.trim();
    let bare = a.trim_start_matches('[').split(']').next().unwrap_or(a);
    match bare.parse::<IpAddr>() {
        Ok(IpAddr::V6(v)) => match v.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
        Ok(IpAddr::V4(v)) => v.to_string(),
        Err(_) => a.to_string(),
    }
}

/// Test coins for newcomers (А-58.4): the operator's own command pays; the gateway only checks and counts.
struct Faucet {
    cmd: PathBuf,
    zat: u64,
    max: usize,
    paid: Mutex<std::collections::BTreeSet<String>>,
}

impl Faucet {
    fn pay(&self, network: &str, body: &[u8]) -> Resp {
        let ua = serde_json::from_slice::<serde_json::Value>(body)
            .ok()
            .and_then(|v| v["ua"].as_str().map(str::to_string))
            .unwrap_or_default();
        let prefix = match network {
            "test" => "utest1",
            "regtest" => "uregtest1",
            _ => return Resp::text(403, "no faucet on this network"),
        };
        let ok = ua.starts_with(prefix)
            && (40..=400).contains(&ua.len())
            && ua
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
        if !ok {
            return Resp::text(400, "not a unified address of this network");
        }
        // one at a time: the paid set is checked and filled under the lock, the command runs under it too
        let mut paid = self.paid.lock().unwrap_or_else(|e| e.into_inner());
        if paid.contains(&ua) {
            return Resp::text(429, "this address already got test coins");
        }
        if paid.len() >= self.max {
            return Resp::text(429, "the faucet is empty for today");
        }
        let out = std::process::Command::new(&self.cmd)
            .arg(&ua)
            .arg(self.zat.to_string())
            .stdin(std::process::Stdio::null())
            .output();
        match out {
            Ok(o) if o.status.success() => {
                paid.insert(ua);
                Resp::json(&serde_json::json!({ "ok": true, "zat": self.zat }))
            }
            Ok(o) => {
                eprintln!("faucet: {}", String::from_utf8_lossy(&o.stderr).trim());
                Resp::text(502, "the faucet could not pay right now")
            }
            Err(e) => {
                eprintln!("faucet: {e}");
                Resp::text(502, "the faucet could not pay right now")
            }
        }
    }
}

/// Bytes under `dir` (files only), for the relay quota at start.
fn du(dir: &std::path::Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => du(&e.path()),
            Ok(_) => e.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

impl Gate {
    fn handle(&self, r: &zbond_webgate::Req, peer: &str) -> Resp {
        if r.method == "OPTIONS" {
            return Resp::text(204, "");
        }
        if r.path == "/gate.json" {
            return Resp::json(&serde_json::json!({
                "network": self.network, "lightwalletd": self.lwd.is_some(), "node": self.node_port.is_some() || self.node_upstream.is_some(),
                "faucet_zat": self.faucet.as_ref().map(|f| f.zat), "onion": self.onion,
            }));
        }
        if r.path == "/rate.json" {
            return match (&self.price, r.method.as_str()) {
                (Some(p), "GET") => zbond_webgate::price::answer(p),
                (Some(_), _) => Resp::text(405, "GET only"),
                (None, _) => zbond_webgate::node_error(
                    404,
                    "no price feed on this server; type the rate yourself",
                ),
            };
        }
        if r.path == "/faucet" {
            return match (&self.faucet, r.method.as_str()) {
                (Some(f), "POST") => f.pay(&self.network, &r.body),
                (Some(_), _) => Resp::text(405, "POST only"),
                (None, _) => Resp::text(404, "no faucet here"),
            };
        }
        if let Some(op) = r.path.strip_prefix("/relay/") {
            let new_dir = op == "mkdir"
                && r.param("p")
                    .and_then(|p| zbond_webgate::relay_path(&self.relay, &p).ok())
                    .is_some_and(|p| !p.exists());
            if new_dir && !self.rate.take(&self.rate.who(peer, r)) {
                // А-73: a new directory costs an inode and a listing entry, so it spends the write rate too
                // (asking for one that exists costs nothing: clients do it before every write)
                return Resp::text(
                    429,
                    "too many relay writes from this address; try again in a minute",
                );
            }
            if op != "write" && op != "unlink" && op != "rename" {
                return relay(&self.relay, op, r);
            }
            // a rename adds no bytes (its source was written and counted), so only writes spend the rate
            if op == "write" && !self.rate.take(&self.rate.who(peer, r)) {
                return Resp::text(
                    429,
                    "too many relay writes from this address; try again in a minute",
                );
            }
            // А-73.5: and a byte budget, so 120 writes of 4 MB a minute no longer fit
            if op == "write"
                && !self
                    .byte_rate
                    .take_n(&self.byte_rate.who(peer, r), r.body.len() as f64)
            {
                return Resp::text(
                    429,
                    "too many relay bytes from this address; try again in a minute",
                );
            }
            // one writer at a time: the quota check and the counter stay consistent. The counter follows the real
            // sizes of the files an op touches, before and after (А-72: a rename over a file used to leave the
            // replaced bytes counted, so the counter could be pumped to "quota exceeded" with nothing stored)
            let _g = self.write_lock.lock().unwrap_or_else(|e| e.into_inner());
            let paths: Vec<_> = ["p", "from", "to"]
                .iter()
                .filter_map(|k| r.param(k))
                .filter_map(|p| zbond_webgate::relay_path(&self.relay, &p).ok())
                .collect();
            let size = || -> u64 {
                paths
                    .iter()
                    .filter_map(|p| std::fs::metadata(p).ok())
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
                    .sum()
            };
            let before = size();
            let used = self.used.load(Ordering::Relaxed);
            if op == "write" {
                let old = paths
                    .first()
                    .and_then(|p| std::fs::metadata(p).ok())
                    .map_or(0, |m| m.len());
                let new = used.saturating_sub(old).saturating_add(r.body.len() as u64);
                if new > self.quota && new > used {
                    return Resp::text(507, "relay quota exceeded");
                }
            }
            let resp = relay(&self.relay, op, r);
            let after = size();
            self.used.store(
                used.saturating_sub(before).saturating_add(after),
                Ordering::Relaxed,
            );
            return resp;
        }
        if r.path.starts_with("/node/") {
            if r.method == "POST" && !self.submit_rate.take(&self.submit_rate.who(peer, r)) {
                return Resp::text(
                    429,
                    "too many submits from this address, try again in a minute",
                );
            }
            return match (self.node_port, &self.node_upstream) {
                (Some(p), _) => node(p, r),
                (None, Some(u)) => zbond_webgate::node_upstream(u, r),
                (None, None) => zbond_webgate::node_error(404, "no node configured"),
            };
        }
        if let Some(m) = r
            .path
            .strip_prefix("/lwd")
            .and_then(|p| p.strip_prefix(grpcweb::SVC))
        {
            let Some((rt, ch)) = &self.lwd else {
                return Resp::text(404, "no lightwalletd configured");
            };
            let Some(&(name, streaming)) = grpcweb::METHODS.iter().find(|(n, _)| *n == m) else {
                return Resp::text(404, "method not forwarded");
            };
            if r.method != "POST" {
                return Resp::text(405, "POST only");
            }
            if name == "SendTransaction" && !self.submit_rate.take(&self.submit_rate.who(peer, r)) {
                return Resp::text(
                    429,
                    "too many transactions from this address, try again in a minute",
                );
            }
            let msg = match grpcweb::request_message(&r.body) {
                Ok(m) => m,
                Err(e) => return Resp::text(400, &e),
            };
            let body = rt.block_on(grpcweb::forward(ch.clone(), name, streaming, msg));
            return Resp::new(200, "application/grpc-web+proto", body);
        }
        match &self.stat {
            Some(d) => static_file(d, r),
            None => Resp::text(404, "not found"),
        }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let die = |m: String| -> ! {
        eprintln!("zbond-webgate: {m}");
        std::process::exit(2)
    };
    let listen = arg(&a, "--listen").unwrap_or_else(|| "127.0.0.1:8790".into());
    let relay =
        PathBuf::from(arg(&a, "--relay").unwrap_or_else(|| die("--relay DIR is required".into())));
    std::fs::create_dir_all(&relay).unwrap_or_else(|e| die(format!("{}: {e}", relay.display())));
    // А-76: outgoing connections (lightwalletd, mirrors, upstream) through Tor or a proxy: a home gateway next to a
    // native zbondd must not show the user's IP to the public gateway it syncs with. Loopback always goes direct.
    {
        use zbond_testnet::net;
        let p = match (a.iter().any(|x| x == "--tor"), arg(&a, "--proxy")) {
            (true, Some(_)) => die("--tor and --proxy: pick one".into()),
            (true, None) => Some(net::parse_proxy("socks5h://127.0.0.1:9050")),
            (false, Some(u)) => Some(net::parse_proxy(&u)),
            (false, None) => None,
        };
        if let Some(p) = p {
            let p = p.unwrap_or_else(|e| die(format!("--proxy: {e}")));
            net::set_proxy(Some(p)).unwrap_or_else(|e| die(e.to_string()));
        }
    }
    let lwd = arg(&a, "--lightwalletd").map(|url| {
        let net = zbond_testnet::network::ZNet::from_args(
            arg(&a, "--network").as_deref().unwrap_or("regtest"),
            None,
        )
        .unwrap_or_else(|e| die(e.to_string()));
        let url = if url.contains("://") {
            url
        } else {
            format!("http://{url}")
        };
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap_or_else(|e| die(e.to_string()));
        let ch = rt
            .block_on(zbond_testnet::net::connect(&url, None, &net))
            .unwrap_or_else(|e| die(format!("--lightwalletd {url}: {e}")));
        (rt, ch)
    });
    let relay_dir = relay.clone();
    let g = Arc::new(Gate {
        relay,
        stat: arg(&a, "--static").map(PathBuf::from),
        node_port: arg(&a, "--node-port")
            .map(|p| p.parse().unwrap_or_else(|_| die("--node-port".into()))),
        lwd,
        network: arg(&a, "--network").unwrap_or_else(|| "regtest".into()),
        quota: arg(&a, "--relay-quota-mb")
            .map_or(2048, |q| {
                q.parse::<u64>()
                    .unwrap_or_else(|_| die("--relay-quota-mb".into()))
            })
            .saturating_mul(1 << 20),
        used: AtomicU64::new(du(&relay_dir)),
        write_lock: Mutex::new(()),
        faucet: arg(&a, "--faucet-cmd").map(|c| Faucet {
            cmd: PathBuf::from(c),
            zat: arg(&a, "--faucet-zat")
                .and_then(|z| z.parse().ok())
                .unwrap_or_else(|| die("--faucet-cmd needs --faucet-zat N".into())),
            max: arg(&a, "--faucet-max").map_or(200, |m| {
                m.parse().unwrap_or_else(|_| die("--faucet-max".into()))
            }),
            paid: Mutex::new(Default::default()),
        }),
        node_upstream: arg(&a, "--node-upstream").map(|u| {
            let u = u.trim_end_matches('/').to_string();
            zbond_testnet::price::parse_url(&u)
                .unwrap_or_else(|e| die(format!("--node-upstream: {e}")));
            u
        }),
        onion: arg(&a, "--onion").map(|o| {
            let o = o
                .trim_start_matches("http://")
                .trim_end_matches('/')
                .to_string();
            let ok = o.strip_suffix(".onion").is_some_and(|h| {
                h.len() == 56 && h.bytes().all(|c| matches!(c, b'a'..=b'z' | b'2'..=b'7'))
            });
            if !ok {
                die("--onion: a v3 onion name (56 letters a-z, 2-7, then .onion)".into());
            }
            o
        }),
        price: (!a.iter().any(|x| x == "--no-price-feed")).then(|| {
            let url =
                arg(&a, "--price-url").unwrap_or_else(|| zbond_testnet::price::DEFAULT_URL.into());
            Arc::new(
                zbond_testnet::price::Feed::new(&url)
                    .unwrap_or_else(|e| die(format!("--price-url: {e}"))),
            )
        }),
        rate: Rate {
            per_min: arg(&a, "--write-per-min").map_or(120.0, |m| {
                m.parse().unwrap_or_else(|_| die("--write-per-min".into()))
            }),
            trust_fwd: a.iter().any(|x| x == "--trust-forwarded"),
            buckets: Mutex::new(Default::default()),
        },
        submit_rate: Rate {
            per_min: arg(&a, "--submit-per-min").map_or(60.0, |m| {
                m.parse().unwrap_or_else(|_| die("--submit-per-min".into()))
            }),
            trust_fwd: a.iter().any(|x| x == "--trust-forwarded"),
            buckets: Mutex::new(Default::default()),
        },
        byte_rate: Rate {
            per_min: arg(&a, "--write-mb-per-min").map_or(32.0, |m| {
                m.parse::<f64>()
                    .unwrap_or_else(|_| die("--write-mb-per-min".into()))
            }) * 1_048_576.0,
            trust_fwd: a.iter().any(|x| x == "--trust-forwarded"),
            buckets: Mutex::new(Default::default()),
        },
    });
    if g.faucet.is_some() && !matches!(g.network.as_str(), "test" | "regtest") {
        die("--faucet-cmd only with --network test or regtest".into());
    }
    if let Some(p) = &g.price {
        Arc::clone(p).run("zbond-webgate");
    }
    // doc 56 §3б: the journal
    if let Some(dir) = arg(&a, "--pack") {
        let secs =
            |k: &str, d: u64| arg(&a, k).map_or(d, |s| s.parse().unwrap_or_else(|_| die(k.into())));
        let p = zbond_webgate::pack::Pack::open(
            std::path::Path::new(&dir),
            secs("--pack-epoch-secs", 86400),
            g.quota,
        )
        .unwrap_or_else(|e| die(format!("--pack {dir}: {e}")));
        let _ = std::fs::create_dir_all(g.relay.join(zbond_chat::ub::DIR));
        let p = zbond_webgate::pack::PACK.get_or_init(|| p);
        let n = p.ingest(&g.relay);
        let _ = p.flush();
        eprintln!(
            "pack {dir}: {} blobs ({n} taken in from the relay folder)",
            p.names().len()
        );
        p.run(
            g.relay.clone(),
            std::time::Duration::from_secs(secs("--pack-batch-secs", 5).max(1)),
        );
    }
    // Relay mirroring (А-47): pull verified blobs and certificates from each peer gateway.
    let peers: Vec<zbond_webgate::mirror::Peer> = a
        .iter()
        .enumerate()
        .filter(|(_, x)| *x == "--mirror")
        .filter_map(|(i, _)| a.get(i + 1))
        .map(|u| zbond_webgate::mirror::Peer::parse(u).unwrap_or_else(|e| die(e)))
        .collect();
    let ups: Vec<zbond_webgate::mirror::Peer> = a
        .iter()
        .enumerate()
        .filter(|(_, x)| *x == "--upstream")
        .filter_map(|(i, _)| a.get(i + 1))
        .map(|u| zbond_webgate::mirror::Peer::parse(u).unwrap_or_else(|e| die(e)))
        .collect();
    let peers: Vec<(zbond_webgate::mirror::Peer, bool)> = peers
        .into_iter()
        .map(|p| (p, false))
        .chain(ups.into_iter().map(|p| (p, true)))
        .collect();
    let every = std::time::Duration::from_secs(arg(&a, "--mirror-secs").map_or(3, |s| {
        s.parse().unwrap_or_else(|_| die("--mirror-secs".into()))
    }));
    if !peers.is_empty() {
        let g = Arc::clone(&g);
        std::thread::spawn(move || loop {
            for (p, up) in &peers {
                if *up {
                    let n = zbond_webgate::mirror::push(&g.relay, p);
                    if n > 0 {
                        eprintln!("upstream {}:{}: sent {n}", p.host, p.port);
                    }
                }
                // under the write lock: quota check, sealing and counting are one step; the counter follows the
                // real size at `dest` before and after, so a file a client sealed meanwhile is not counted twice
                let store = |dest: &std::path::Path, b: &[u8]| {
                    let _w = g.write_lock.lock().unwrap_or_else(|e| e.into_inner());
                    let size = || std::fs::metadata(dest).map_or(0, |m| m.len());
                    let (before, used) = (size(), g.used.load(Ordering::Relaxed));
                    if before == 0 && used.saturating_add(b.len() as u64) > g.quota {
                        return false;
                    }
                    let ok = zbond_webgate::put_sealed(dest, b).is_ok();
                    let after = size();
                    g.used.store(
                        used.saturating_sub(before).saturating_add(after),
                        Ordering::Relaxed,
                    );
                    ok && before == 0 && after > 0
                };
                let n = zbond_webgate::mirror::round(&g.relay, p, &store);
                if n > 0 {
                    eprintln!("mirror {}:{}: +{n}", p.host, p.port);
                }
            }
            std::thread::sleep(every);
        });
    }
    let l = TcpListener::bind(&listen).unwrap_or_else(|e| die(format!("{listen}: {e}")));
    eprintln!(
        "zbond-webgate on http://{listen}  relay {}  static {}  node {}  lightwalletd {}",
        g.relay.display(),
        g.stat
            .as_ref()
            .map_or("-".into(), |p| p.display().to_string()),
        g.node_port.map_or("-".into(), |p| format!("127.0.0.1:{p}")),
        if g.lwd.is_some() { "on" } else { "-" }
    );
    let active = Arc::new(AtomicUsize::new(0));
    for s in l.incoming() {
        let Ok(mut s) = s else { continue };
        let _ = s.set_read_timeout(Some(READ_TIMEOUT));
        let _ = s.set_write_timeout(Some(zbond_webgate::WRITE_TIMEOUT));
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNS {
            active.fetch_sub(1, Ordering::SeqCst);
            let _ = write_response(&mut s, &Resp::text(503, "busy"), &[]);
            continue;
        }
        let peer = s
            .peer_addr()
            .map_or_else(|_| "?".into(), |a| a.ip().to_string());
        let (g, active) = (Arc::clone(&g), Arc::clone(&active));
        std::thread::spawn(move || {
            // А-113: keep-alive — one connection carries the files of a page load, not one connection per file
            let mut idle = false;
            loop {
                let _ = s.set_read_timeout(Some(if idle { KEEPALIVE_IDLE } else { READ_TIMEOUT }));
                let (r, keep) = match read_request_ex(&mut s) {
                    Ok(v) => v,
                    Err(zbond_webgate::EOF) => break, // the client closed an idle connection: nothing to answer
                    Err(st) => {
                        let _ = write_response(&mut s, &Resp::text(st, "bad request"), &[]);
                        break;
                    }
                };
                let resp = g.handle(&r, &peer);
                if write_response_keep(&mut s, &resp, &[], !keep).is_err() || !keep {
                    break;
                }
                idle = true;
            }
            active.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// А-57.9: one address cannot write more than its share; another address is not affected.
    #[test]
    fn writes_are_limited_per_address() {
        let r = Rate {
            per_min: 3.0,
            trust_fwd: true,
            buckets: Mutex::new(Default::default()),
        };
        assert!((0..3).all(|_| r.take("mallory")));
        assert!(!r.take("mallory"));
        assert!(r.take("alice"));
        let req = |xff: Option<&str>| zbond_webgate::Req {
            method: "PUT".into(),
            path: "/relay/write".into(),
            query: String::new(),
            headers: xff
                .map(|v| vec![("x-forwarded-for".to_string(), v.to_string())])
                .unwrap_or_default(),
            body: vec![],
        };
        // the proxy's own entry is the last one; what the client claimed before it does not count
        assert_eq!(
            r.who("127.0.0.1", &req(Some("1.2.3.4, 5.6.7.8"))),
            "5.6.7.8"
        );
        assert_eq!(r.who("127.0.0.1", &req(None)), "127.0.0.1");
        let off = Rate {
            trust_fwd: false,
            ..r
        };
        assert_eq!(off.who("9.9.9.9", &req(Some("1.2.3.4"))), "9.9.9.9");
    }

    /// А-73.5: a host's whole IPv6 /64 is one address; IPv4-mapped is IPv4; a write too big for the byte budget
    /// never passes, smaller ones pass until the budget is spent.
    #[test]
    fn ipv6_counts_by_64_and_bytes_are_budgeted() {
        assert_eq!(addr_key("2001:db8:1:2::5"), "2001:db8:1:2::/64");
        assert_eq!(addr_key("[2001:db8:1:2:ffff::9]"), "2001:db8:1:2::/64");
        assert_ne!(addr_key("2001:db8:1:3::5"), addr_key("2001:db8:1:2::5"));
        assert_eq!(addr_key("::ffff:1.2.3.4"), "1.2.3.4");
        assert_eq!(addr_key(" 5.6.7.8 "), "5.6.7.8");
        let b = Rate {
            per_min: 1000.0,
            trust_fwd: false,
            buckets: Mutex::new(Default::default()),
        };
        assert!(!b.take_n("m", 1001.0));
        assert!(b.take_n("m", 600.0));
        assert!(!b.take_n("m", 600.0));
        assert!(b.take_n("a", 600.0));
    }
}
