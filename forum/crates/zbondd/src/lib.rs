//! `zbondd` — FE-1 slice (`docs/spec/frontend/FE-1.md`): the only holder of keys; serves a verified web UI
//! on 127.0.0.1; privileged actions wait for confirmation in the trusted window (the zbondd console).

mod censor;
pub mod cli;
pub mod elect;
#[cfg(feature = "zcash")]
pub mod escrow;
pub mod forum_chain;
pub mod http;
mod names;
pub mod node;
#[cfg(not(target_os = "wasi"))]
pub mod passkey;
mod views;

use views::{pct_decode, typed_notes, utc_date};

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use http::{Request, Response};
use serde_json::{json, Value};
use subtle::ConstantTimeEq;
use zbond_chat::{hex32, AnchorPolicy, Home, R};

/// The desktop app's USD rate feed (`/api/rate`, the USD → ZEC price helper): polled on a fixed timer, never on a
/// person's action, through `--tor` / `--proxy` when set (`zbond_testnet::price`). The web engine has none: its page
/// asks the gateway's own `/rate.json`.
#[cfg(all(feature = "zcash", not(target_os = "wasi")))]
pub static PRICE: std::sync::OnceLock<std::sync::Arc<zbond_testnet::price::Feed>> =
    std::sync::OnceLock::new();

/// Passkey set-up offers and approval challenges of the desktop app (one process, one account).
#[cfg(not(target_os = "wasi"))]
#[derive(Default)]
struct PasskeyState {
    offer: Option<passkey::Offer>,
    challenges: Vec<passkey::Challenge>,
}
#[cfg(not(target_os = "wasi"))]
static PASSKEY: Mutex<PasskeyState> = Mutex::new(PasskeyState {
    offer: None,
    challenges: Vec::new(),
});

/// Desktop: lightwalletd, the rate feed and the faucet go through `--tor` / `--proxy` (shown in the profile).
pub static PROXIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The desktop app's faucet gateway (`--faucet-url`): the "free test coins" button of the web version, through it.
#[cfg(all(feature = "zcash", not(target_os = "wasi")))]
pub static FAUCET: std::sync::OnceLock<String> = std::sync::OnceLock::new();

#[allow(non_snake_case)]
pub fn HEX64_RE(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

/// Is this zbondd on the Zcash mainnet (`--zcash-network main` or `net main real-zec`)?
pub fn escrow_mainnet() -> bool {
    #[cfg(feature = "zcash")]
    {
        escrow::is_mainnet()
    }
    #[cfg(not(feature = "zcash"))]
    {
        false
    }
}

/// `GET /api/faucet`: how many test zatoshi the faucet gateway gives (its `/gate.json`), or an error.
fn faucet_info() -> R<Value> {
    #[cfg(all(feature = "zcash", not(target_os = "wasi")))]
    if let Some(base) = FAUCET.get() {
        let (st, b) = zbond_testnet::price::request(&format!("{base}/gate.json"), "GET", None)?;
        let zat = serde_json::from_slice::<Value>(&b)
            .ok()
            .and_then(|v| v.get("faucet_zat").and_then(Value::as_u64));
        return match (st, zat) {
            (200, Some(z)) => Ok(json!({ "zat": z })),
            _ => Err("that gateway has no faucet".into()),
        };
    }
    Err("no faucet: start ZBOND with --faucet-url https://zbond.cc".into())
}

/// `POST /api/faucet {"ua"}`: asks the faucet gateway for test coins to this address (it learns the address).
#[allow(unused_variables)]
fn faucet_pay(body: &Value) -> R<Value> {
    #[cfg(all(feature = "zcash", not(target_os = "wasi")))]
    if let Some(base) = FAUCET.get() {
        if escrow_mainnet() {
            return Err("no test coins on the mainnet".into());
        }
        let ua = body.get("ua").and_then(Value::as_str).unwrap_or("");
        if !(10..=1000).contains(&ua.len()) || !ua.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err("not a Zcash address".into());
        }
        let req = json!({ "ua": ua }).to_string();
        let (st, b) =
            zbond_testnet::price::request(&format!("{base}/faucet"), "POST", Some(req.as_bytes()))?;
        if st == 200 {
            return Ok(serde_json::from_slice::<Value>(&b)
                .map(node::reveal)
                .unwrap_or(json!({ "ok": true })));
        }
        let t: String = String::from_utf8_lossy(&b)
            .chars()
            .filter(|c| !c.is_control())
            .take(200)
            .collect();
        return Err(if t.is_empty() {
            format!("faucet: HTTP {st}")
        } else {
            safe_text(&t).0
        });
    }
    Err("no faucet: start ZBOND with --faucet-url https://zbond.cc".into())
}

fn rate_view() -> R<Value> {
    #[cfg(all(feature = "zcash", not(target_os = "wasi")))]
    if let Some(f) = PRICE.get() {
        return f.view();
    }
    Err("no price feed in this ZBOND; type the rate yourself".into())
}

// ------------------------------------------------------------------------------------------- UI bundle (§4)

/// Built from `ui-src/` (Vue 3, precompiled templates; FE-1 §8c) by `ui-src/build.sh`; the build output is committed,
/// so the Rust build never runs npm.
pub const UI_FILES: &[(&str, &str, &[u8])] = &[
    (
        "/",
        "text/html; charset=utf-8",
        include_bytes!("../ui/index.html"),
    ),
    (
        "/app.js",
        "text/javascript; charset=utf-8",
        include_bytes!("../ui/app.js"),
    ),
    (
        "/style.css",
        "text/css; charset=utf-8",
        include_bytes!("../ui/style.css"),
    ),
    // the same mark as the web version (a copy of web/pages/logo-mark.png)
    (
        "/logo-mark.png",
        "image/png",
        include_bytes!("../ui/logo-mark.png"),
    ),
];
pub const UI_LOCK: &str = include_str!("../ui/ui.lock");

/// `ui.lock` content for the embedded files: `<blake3 hex>  <path>` per line.
pub fn compute_ui_lock() -> String {
    UI_FILES
        .iter()
        .map(|(p, _, b)| format!("{}  {}\n", blake3::hash(b).to_hex(), p))
        .collect()
}

/// Verifies the embedded bundle against `ui.lock`; returns the release hash = BLAKE3(ui.lock).
pub fn verify_ui() -> Result<String, String> {
    if compute_ui_lock() != UI_LOCK {
        return Err(
            "UI bundle does not match ui.lock — refusing to serve an unverified frontend".into(),
        );
    }
    Ok(blake3::hash(UI_LOCK.as_bytes()).to_hex().to_string())
}

// ------------------------------------------------------------------------------------------- fingerprints (§5)

const ADJ: [&str; 16] = [
    "amber", "brave", "calm", "dusty", "eager", "frosty", "gentle", "hollow", "icy", "jolly",
    "keen", "lunar", "misty", "noble", "olive", "proud",
];
const NOUN: [&str; 16] = [
    "anchor", "badger", "comet", "dune", "ember", "falcon", "glacier", "harbor", "iris", "jaguar",
    "kettle", "lantern", "maple", "nebula", "otter", "pebble",
];

/// 4 word pairs from the first 4 bytes: adjective[high nibble]-noun[low nibble].
pub fn words(b: &[u8]) -> String {
    b.iter()
        .take(4)
        .map(|x| format!("{}-{}", ADJ[(x >> 4) as usize], NOUN[(x & 15) as usize]))
        .collect::<Vec<_>>()
        .join(" ")
}

fn h_confirm(id: u64, display: &str) -> [u8; 32] {
    let mut p = [0u8; 16];
    p[..16].copy_from_slice(b"ZKF_FeConfirm_v1");
    let mut st = blake2b_simd::Params::new()
        .hash_length(32)
        .personal(&p)
        .to_state();
    st.update(&id.to_le_bytes());
    st.update(display.as_bytes());
    st.finalize().as_bytes().try_into().unwrap()
}

// ------------------------------------------------------------------------------------------- text display (§6)

pub fn is_hidden_char(c: char) -> bool {
    matches!(c as u32, 0x202A..=0x202E | 0x2066..=0x2069 | 0x200B..=0x200F | 0x2060 | 0xFEFF | 0x061C)
        || (c.is_control() && c != '\n' && c != '\t')
}

/// `(safe_text, hidden)`: hidden characters replaced by a visible `⟦U+XXXX⟧`.
pub fn safe_text(s: &str) -> (String, bool) {
    let mut hidden = false;
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if is_hidden_char(c) {
            hidden = true;
            out.push_str(&format!("⟦U+{:04X}⟧", c as u32));
        } else {
            out.push(c);
        }
    }
    (out, hidden)
}

/// Text of someone else (a deal title, the terms' description, a dispute reason) for one line of a CONFIRM block:
/// `safe_text`, and line breaks and tabs shown as `⟦U+XXXX⟧` too. A break inside such a value used to start a new
/// line of the block: a counterparty could write a whole fake block (or a second `amount` line) into a title, and
/// the secure window showed that instead of what `y <id>` really approves.
pub fn one_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in safe_text(s).0.chars() {
        if matches!(c, '\n' | '\t' | '\u{2028}' | '\u{2029}') {
            out.push_str(&format!("⟦U+{:04X}⟧", c as u32));
        } else {
            out.push(c);
        }
    }
    out
}

/// The CONFIRM block as printed for the secure window: every line of `display` starts with `│ `, so only these
/// header and footer lines can open or close a block, whatever a display holds (web/pages/trusted.js parses it).
pub fn confirm_block(id: u64, fp: &str, display: &str) -> String {
    let body: Vec<String> = display.lines().map(|l| format!("│ {l}")).collect();
    format!(
        "┌── CONFIRM #{id} ── fingerprint: {fp}\n{}\n└── type `y {id}` to approve or `n {id}` to decline",
        body.join("\n")
    )
}

// ------------------------------------------------------------------------------------------- actions (§5)

#[derive(Clone, Debug)]
pub enum Action {
    AddDeal {
        deal: [u8; 32],
        role: String,
        peer: [u8; 32],
        title: String,
    },
    Open {
        deal: String,
    },
    /// The simple path (buyer): add the deal, open the chat with the seller and propose (and accept) the first terms,
    /// in one approval.
    StartDeal {
        deal: [u8; 32],
        peer: [u8; 32],
        title: String,
        amount_zat: u64,
        deadline: u64,
    },
    /// Accept an invitation (DC-1 §2.2a): add the deal as its seller with the buyer the handshake names.
    AcceptInvite {
        deal: [u8; 32],
        peer: [u8; 32],
    },
    /// `seen` = what the window showed; execution refuses if the session moved on (what you see is what you sign).
    Anchor {
        deal: String,
        seen: Option<(u64, u64, u64)>,
    },
    /// `seen` = BLAKE3 of the parked proposal shown in the window.
    Cosign {
        deal: String,
        seen: Option<[u8; 32]>,
    },
    Disclose {
        deal: String,
        juror: [u8; 32],
        seen: Option<(u64, u64)>,
    },
    /// Propose (and accept) terms; `seen` = the `(rev, prev)` the window showed.
    Terms {
        deal: String,
        amount_zat: u64,
        deadline: u64,
        description: String,
        seen: Option<(u64, [u8; 32])>,
    },
    /// Accept the current terms with this hash (re-checked on execution).
    Accept {
        deal: String,
        hash: [u8; 32],
    },
    /// Publish my directory profile.
    Profile {
        nick: String,
    },
    /// Present my deal history; `seen` = the `(deal, k)` list the window showed.
    Present {
        deal: String,
        seen: Option<Vec<(String, u64)>>,
    },
    /// Deal escrow on Zcash (DC-1 §12, FE-1 §8d): every step that signs or moves money.
    #[cfg(feature = "zcash")]
    Escrow(escrow::EscAction),
    /// Arbiter elections (А-85): bind deals to the reputation key, stand, zero-knowledge ballot.
    Elect(elect::ElectAction),
    /// Panic button (`45` §1): erase this account from this device. Secure window only: a page script must not be
    /// able to destroy a wallet.
    Erase,
    /// Follow the forum chain the node serves now instead of the pinned one (a new chain was started).
    ForumRepin {
        to: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingState {
    Waiting,
    Done(String),
    Declined,
    Failed(String),
    Expired,
}

pub struct Pending {
    pub action: Action,
    pub display: String,
    pub fp: String,
    pub created: Instant,
    pub state: PendingState,
}

/// What the UI shows for the escrow without the `zcash` feature.
pub const ESCROW_OFF: &str = "not in this build";

pub const PENDING_TTL: Duration = Duration::from_secs(300);
pub const MAX_PAIR_FAILS: u32 = 5;

struct Sec {
    pair_code: Option<[u8; 16]>,
    pair_fails: u32,
    token: Option<[u8; 32]>,
    next_id: u64,
    pending: BTreeMap<u64, Pending>,
}

pub struct Daemon {
    pub port: u16,
    pub release: String,
    home: Mutex<Home>,
    sec: Mutex<Sec>,
    /// Optional local node for the read-only Network pages (FE-1 §8b).
    node: Option<node::NodeCfg>,
    /// When the chain name registry was last read from the node (А-55.3).
    reg_at: Mutex<Option<std::time::Instant>>,
    /// А-60.1: the own replay of the forum chain behind `node` (sealed arbiter seat of the deal escrow).
    forum: Option<forum_chain::Forum>,
    /// А-85: election steps still to post.
    elect: Mutex<elect::Queue>,
    /// Deal escrow engine (feature `zcash`, configured with `--zcash-lightwalletd`).
    #[cfg(feature = "zcash")]
    esc: Option<escrow::Engine>,
}

pub(crate) fn rand<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::getrandom(&mut b).expect("OS RNG");
    b
}

/// Binds the daemon socket: loopback only (FE-1 §2 p. 1).
/// The TUI's in-process API token (`Daemon::local_call`); random per run, never sent anywhere.
#[cfg(not(target_os = "wasi"))]
static LOCAL_TOKEN: std::sync::OnceLock<[u8; 32]> = std::sync::OnceLock::new();

pub fn bind(port: u16) -> std::io::Result<TcpListener> {
    TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port))
}

impl Daemon {
    pub fn new(home_dir: &Path, relay: &Path, port: u16) -> R<Daemon> {
        let release = verify_ui()?;
        let home = Home::load(home_dir, relay)?;
        Ok(Daemon {
            port,
            release,
            home: Mutex::new(home),
            sec: Mutex::new(Sec {
                pair_code: None,
                pair_fails: 0,
                token: None,
                next_id: 1,
                pending: BTreeMap::new(),
            }),
            node: None,
            reg_at: Mutex::new(None),
            forum: None,
            elect: Mutex::new(Default::default()),
            #[cfg(feature = "zcash")]
            esc: None,
        })
    }

    /// Enables the read-only node proxy `GET /api/chain` (FE-1 §8b). The node must not be zbondd itself.
    pub fn with_node(mut self, cfg: node::NodeCfg) -> R<Daemon> {
        if cfg.port == self.port {
            return Err("--node must not point at zbondd itself".into());
        }
        self.node = Some(cfg);
        let dir = self.home.lock().unwrap().dir.clone();
        self.forum = Some(forum_chain::Forum::new(cfg, dir));
        Ok(self)
    }

    /// А-85.2: the most forum blocks a ballot step waits at random (default [`elect::BALLOT_JITTER`]; tests use 0).
    pub fn with_ballot_jitter(self, blocks: u64) -> Daemon {
        self.elect.lock().unwrap().jitter = blocks;
        self
    }

    /// Enables the deal escrow (FE-1 §8d) over this chain view (own lightwalletd).
    #[cfg(feature = "zcash")]
    pub fn with_zcash(mut self, chain: Box<dyn escrow::Chain>) -> Daemon {
        self.esc = Some(escrow::Engine::new(chain));
        self
    }

    /// `GET /api/escrow*`, `/api/wallet*`: the escrow API, or "not in this build" without the `zcash` feature.
    fn escrow_route(&self, method: &str, path: &str, body: &Value, query: &str) -> R<Value> {
        #[cfg(feature = "zcash")]
        {
            self.escrow_api(method, path, body, query)
        }
        #[cfg(not(feature = "zcash"))]
        {
            let _ = (body, query);
            match (method, path) {
                ("GET", "/api/escrow") | ("GET", "/api/wallet") => {
                    Ok(json!({ "available": false, "reason": ESCROW_OFF }))
                }
                _ => Err(format!("Escrow: {ESCROW_OFF}")),
            }
        }
    }

    /// Escrow availability for the trusted window and `/api/info`.
    pub fn escrow_status(&self) -> Value {
        self.escrow_info()
    }

    fn sealed_ok_info(&self) -> bool {
        #[cfg(feature = "zcash")]
        return self.sealed_ok();
        #[cfg(not(feature = "zcash"))]
        true
    }

    fn escrow_info(&self) -> Value {
        #[cfg(feature = "zcash")]
        {
            match &self.esc {
                Some(e) => {
                    // D-100: the most a deal may hold on the mainnet (price + the seller's guarantee), so the app
                    // can say no while the price is typed instead of at the safe's setup
                    json!({ "available": true, "network": e.chain.net().name(), "chain": e.chain.describe(),
                            "deal_cap_zat": zbond_deal_chat::escrow::MAINNET_DEAL_CAP_ZAT })
                }
                None => {
                    json!({ "available": false, "reason": "built with escrow, but started without --zcash-lightwalletd" })
                }
            }
        }
        #[cfg(not(feature = "zcash"))]
        {
            json!({ "available": false, "reason": ESCROW_OFF })
        }
    }

    fn link_of(&self, h: &Home, deal: &str) -> Value {
        #[cfg(feature = "zcash")]
        {
            self.link_info(h, deal)
        }
        #[cfg(not(feature = "zcash"))]
        {
            let _ = (h, deal);
            Value::Null
        }
    }

    pub fn node(&self) -> Option<node::NodeCfg> {
        self.node
    }

    /// The own forum-chain replay (only with `--node`).
    pub fn forum(&self) -> Option<&forum_chain::Forum> {
        self.forum.as_ref()
    }

    /// New one-time pairing code; returns the URL to print in the trusted window (§3 p. 1).
    pub fn new_pairing(&self) -> String {
        let code: [u8; 16] = rand();
        let mut s = self.sec.lock().unwrap();
        s.pair_code = Some(code);
        s.pair_fails = 0;
        format!("http://127.0.0.1:{}/#pair={}", self.port, hex::encode(code))
    }

    pub fn my_id(&self) -> String {
        hex::encode(self.home.lock().unwrap().me.id())
    }

    // --------------------------------------------------------------------------------- guard (§2–3)

    fn host_ok(&self, req: &Request) -> bool {
        let Ok(Some(h)) = req.header("host") else {
            return false;
        };
        h == format!("127.0.0.1:{}", self.port) || h == format!("localhost:{}", self.port)
    }

    /// §2 p. 3: Origin / Sec-Fetch-Site / method / content type for `/api/*`.
    /// `/api/passkey…`: set up (offered here, accepted in the console) and approvals signed with the passkey.
    #[cfg(not(target_os = "wasi"))]
    fn passkey_route(&self, req: &Request, body: &Value) -> R<Value> {
        let home = self.home_dir();
        let host = req
            .header("host")
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_string();
        let mut st = PASSKEY.lock().unwrap_or_else(|e| e.into_inner());
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/passkey") => {
                let k = passkey::load(&home);
                Ok(
                    json!({ "registered": k.is_some(), "fp": k.as_ref().map(passkey::fingerprint),
                           "offered": st.offer.as_ref().map(|o| passkey::fingerprint(&o.key)),
                           "usable_here": host.split(':').next() == Some("localhost") }),
                )
            }
            ("POST", "/api/passkey/offer") => {
                let k = passkey::parse_offer(body, &host)?;
                let fp = passkey::fingerprint(&k);
                st.offer = Some(passkey::Offer {
                    key: k,
                    at: Instant::now(),
                });
                eprintln!("\nThe ZBOND page offers a passkey for approvals, check words {fp}.\n  Type  passkey yes  here to use it (passkey no to refuse). Without it nothing changes.");
                Ok(json!({ "fp": fp }))
            }
            ("GET", "/api/passkey/challenge") => {
                let key = passkey::load(&home).ok_or("no passkey: set one up in Profile")?;
                let id: u64 = req
                    .query_param("id")
                    .and_then(|i| i.parse().ok())
                    .ok_or("id?")?;
                let (display, fp) = {
                    let s = self.sec.lock().unwrap();
                    let p = s
                        .pending
                        .get(&id)
                        .ok_or_else(|| format!("#{id}: no such request"))?;
                    if p.state != PendingState::Waiting || p.created.elapsed() > PENDING_TTL {
                        return Err(format!("#{id}: not waiting"));
                    }
                    (p.display.clone(), p.fp.clone())
                };
                let ch = passkey::new_challenge(id, &display);
                let c = passkey::b64u(&ch.c);
                st.challenges.retain(|x| x.id != id);
                if st.challenges.len() >= 32 {
                    st.challenges.remove(0);
                }
                st.challenges.push(ch);
                Ok(
                    json!({ "challenge": c, "credId": key.id, "rpId": key.rp_id, "display": display, "fp": fp }),
                )
            }
            ("POST", "/api/passkey/approve") => {
                let mut key = passkey::load(&home).ok_or("no passkey: set one up in Profile")?;
                let id = body.get("id").and_then(Value::as_u64).ok_or("id?")?;
                let approve = body
                    .get("approve")
                    .and_then(Value::as_bool)
                    .ok_or("approve?")?;
                let i = st
                    .challenges
                    .iter()
                    .position(|x| x.id == id)
                    .ok_or("passkey: no fresh challenge for this action")?;
                let ch = st.challenges.remove(i); // one use, whatever the outcome
                let same_text = {
                    let s = self.sec.lock().unwrap();
                    s.pending.get(&id).is_some_and(|p| {
                        passkey::new_challenge(id, &p.display).text_hash == ch.text_hash
                    })
                };
                if !same_text {
                    return Err("passkey: the confirmation changed after the challenge".into());
                }
                let origin = req
                    .header("origin")
                    .ok()
                    .flatten()
                    .unwrap_or_default()
                    .to_string();
                let cnt = passkey::verify(
                    &key,
                    &ch,
                    &origin,
                    body.get("assertion").unwrap_or(&Value::Null),
                )?;
                if cnt != key.counter {
                    key.counter = cnt;
                    passkey::save(&home, &key)?;
                }
                drop(st);
                let out = self.confirm(id, approve);
                eprintln!("{out}  (passkey)");
                Ok(json!({ "result": out }))
            }
            _ => Err("no such API".into()),
        }
    }

    /// Console `passkey yes|no|off`.
    #[cfg(not(target_os = "wasi"))]
    pub fn passkey_console(&self, cmd: &str) -> String {
        let home = self.home_dir();
        let mut st = PASSKEY.lock().unwrap_or_else(|e| e.into_inner());
        match cmd {
            "yes" => match st.offer.take() {
                Some(o) if o.at.elapsed() < Duration::from_secs(300) => match passkey::save(&home, &o.key) {
                    Ok(()) => format!("passkey {} set up: the page can now approve with it (fingerprint / face / PIN every time); y <id> here still works", passkey::fingerprint(&o.key)),
                    Err(e) => e,
                },
                _ => "no passkey offered in the last 5 minutes: press \"Set up a passkey\" in Profile first".into(),
            },
            "no" => {
                st.offer = None;
                "passkey offer refused".into()
            }
            "off" => match std::fs::remove_file(home.join(passkey::FILE)) {
                Ok(()) => "passkey removed: approvals only here again".into(),
                Err(_) => "no passkey set up".into(),
            },
            _ => match passkey::load(&home) {
                Some(k) => format!("passkey {} is set up. passkey off removes it", passkey::fingerprint(&k)),
                None => "no passkey. Set one up in the page (Profile, open it at http://localhost:PORT), then type passkey yes here".into(),
            },
        }
    }

    /// For the console's TUI: every request as `/api/pending` lists it.
    pub fn pending_view(&self) -> Value {
        self.pending_list()
    }

    /// For the console's TUI: the full text and check words of request `id`, and whether it still waits.
    pub fn pending_text(&self, id: u64) -> Option<(String, String, bool)> {
        let s = self.sec.lock().unwrap_or_else(|e| e.into_inner());
        s.pending.get(&id).map(|p| {
            (
                p.display.clone(),
                p.fp.clone(),
                p.state == PendingState::Waiting && p.created.elapsed() <= PENDING_TTL,
            )
        })
    }

    /// The account's home directory (`--home`).
    pub fn home_dir(&self) -> PathBuf {
        self.home
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .dir
            .clone()
    }

    fn api_guard(&self, req: &Request) -> Result<(), Response> {
        let host = req
            .header("host")
            .ok()
            .flatten()
            .unwrap_or_default()
            .to_string();
        let origin = req
            .header("origin")
            .map_err(|_| Response::error(403, "duplicate Origin"))?;
        if let Some(o) = origin {
            if o != format!("http://{host}") {
                return Err(Response::error(403, "cross-origin request"));
            }
        }
        match req
            .header("sec-fetch-site")
            .map_err(|_| Response::error(403, "duplicate Sec-Fetch-Site"))?
        {
            None | Some("same-origin") | Some("none") => {}
            Some(_) => return Err(Response::error(403, "cross-site request")),
        }
        if req.method == "POST" {
            if origin.is_none() {
                return Err(Response::error(403, "POST without Origin"));
            }
            let ct = req
                .header("content-type")
                .map_err(|_| Response::error(415, "duplicate Content-Type"))?;
            if !ct.is_some_and(|c| c.split(';').next().map(str::trim) == Some("application/json")) {
                return Err(Response::error(415, "application/json required"));
            }
        }
        Ok(())
    }

    fn auth_ok(&self, req: &Request) -> bool {
        let Ok(Some(a)) = req.header("authorization") else {
            return false;
        };
        let Some(t) = a.strip_prefix("Bearer ") else {
            return false;
        };
        let Ok(t) = hex::decode(t) else { return false };
        #[cfg(not(target_os = "wasi"))]
        if let Some(l) = LOCAL_TOKEN.get() {
            if t.len() == 32 && bool::from(t.as_slice().ct_eq(l)) {
                return true;
            }
        }
        let s = self.sec.lock().unwrap();
        match &s.token {
            Some(tok) => t.len() == 32 && bool::from(t.as_slice().ct_eq(tok)),
            None => false,
        }
    }

    /// The console's TUI calls the page's own API in-process, through every guard, with a token of its own: it never
    /// leaves the process, and pairing a browser (which revokes the page token) leaves the TUI working.
    /// `target` is a path with an optional `?query`; answers `Ok(json)` for 200, else `Err(error text)`.
    #[cfg(not(target_os = "wasi"))]
    pub fn local_call(
        &self,
        method: &str,
        target: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let tok = LOCAL_TOKEN.get_or_init(|| {
            let mut b = [0u8; 32];
            getrandom::getrandom(&mut b).expect("OS RNG");
            b
        });
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let host = format!("127.0.0.1:{}", self.port);
        let mut headers = vec![
            ("host".to_string(), host.clone()),
            (
                "authorization".to_string(),
                format!("Bearer {}", hex::encode(tok)),
            ),
        ];
        if method == "POST" {
            headers.push(("origin".to_string(), format!("http://{host}")));
            headers.push(("content-type".to_string(), "application/json".to_string()));
        }
        let req = Request {
            method: method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            headers,
            body: body
                .map(|b| serde_json::to_vec(b).unwrap_or_default())
                .unwrap_or_default(),
        };
        let r = self.handle(&req);
        let v: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        if r.status == 200 {
            Ok(v)
        } else {
            Err(v
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("HTTP {}", r.status)))
        }
    }

    // --------------------------------------------------------------------------------- dispatch

    pub fn handle(&self, req: &Request) -> Response {
        if !self.host_ok(req) {
            return Response::error(421, "unexpected Host (DNS rebinding?)");
        }
        if !req.path.starts_with("/api/") {
            if req.method != "GET" {
                return Response::error(405, "GET only");
            }
            return match UI_FILES.iter().find(|(p, _, _)| *p == req.path) {
                Some((_, ct, b)) => Response {
                    status: 200,
                    content_type: ct,
                    body: b.to_vec(),
                },
                None => Response::error(404, "not found"),
            };
        }
        if let Err(r) = self.api_guard(req) {
            return r;
        }
        if req.path == "/api/pair" && req.method == "POST" {
            return self.pair(req);
        }
        if !self.auth_ok(req) {
            return Response::error(401, "pair first (link in the zbondd window)");
        }
        if req.path == "/api/chain" {
            if req.method != "GET" {
                return Response::error(405, "GET only: the node proxy is read-only");
            }
            return self.chain(&req.query);
        }
        let body: Value = if req.method == "POST" {
            match serde_json::from_slice(&req.body) {
                Ok(v @ Value::Object(_)) => v,
                _ => return Response::error(400, "JSON object expected"),
            }
        } else {
            Value::Null
        };
        #[cfg(not(target_os = "wasi"))]
        if req.path.starts_with("/api/passkey") {
            return match self.passkey_route(req, &body) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(409, &e),
            };
        }
        if req.path.starts_with("/api/escrow") || req.path.starts_with("/api/wallet") {
            return match self.escrow_route(&req.method, &req.path, &body, &req.query) {
                Ok(v) => Response::json(200, &v),
                Err(e) => Response::error(409, &e),
            };
        }
        let r = match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/info") => self.info(),
            ("GET", "/api/deals") => self.deals(),
            ("GET", "/api/messages") => self.messages(req.query_param("deal").unwrap_or_default()),
            ("GET", "/api/pending") => Ok(self.pending_list()),
            ("GET", "/api/state") => self.state(req.query_param("deal").unwrap_or_default()),
            ("GET", "/api/profile") => self.profile(),
            ("GET", "/api/search") => {
                self.search(&pct_decode(&req.query_param("q").unwrap_or_default()))
            }
            ("POST", "/api/terms") => self.req_terms(&body),
            ("POST", "/api/accept") => self.req_accept(&body),
            ("POST", "/api/profile") => self.req_profile(&body),
            ("POST", "/api/present") => self.req_simple(&body, |d| Action::Present {
                deal: d,
                seen: None,
            }),
            ("POST", "/api/deal") => self.req_deal(&body),
            ("POST", "/api/start") => self.req_start(&body),
            ("GET", "/api/invitations") => self.invitations(),
            ("GET", "/api/chain/withheld") => Ok(self.withheld()),
            ("POST", "/api/invitation/accept") => self.req_accept_invite(&body),
            ("POST", "/api/invitation/decline") => self.decline_invite(&body),
            ("POST", "/api/chat/clear") => self.chat_clear(&body),
            ("POST", "/api/chat/delete") => self.chat_delete(&body),
            ("POST", "/api/erase") => self.enqueue(Action::Erase),
            ("GET", "/api/forum/pin") => self.forum_pin(),
            ("POST", "/api/forum/repin") => self.forum_repin(),
            ("GET", "/api/blocked") => self.blocked(),
            ("POST", "/api/unblock") => self.unblock(&body),
            ("POST", "/api/open") => self.req_simple(&body, |d| Action::Open { deal: d }),
            ("POST", "/api/anchor") => self.req_anchor(&body),
            ("POST", "/api/disclose") => self.req_disclose(&body),
            ("POST", "/api/send") => self.send(&body),
            ("POST", "/api/sync") => self.sync(),
            ("GET", "/api/elect") => self.elect_status(),
            ("GET", "/api/rate") => rate_view(),
            ("GET", "/api/faucet") => faucet_info(),
            ("POST", "/api/faucet") => faucet_pay(&body),
            ("POST", "/api/elect/bind") => {
                self.enqueue(Action::Elect(elect::ElectAction::Bind { seen: vec![] }))
            }
            ("POST", "/api/elect/stand") => self.enqueue(Action::Elect(elect::ElectAction::Stand)),
            ("POST", "/api/elect/recall") => elect::target_arg(&body).and_then(|arbiter| {
                self.enqueue(Action::Elect(elect::ElectAction::Recall { arbiter }))
            }),
            ("POST", "/api/elect/vote") => (|| {
                let target = elect::target_arg(&body)?;
                let choice =
                    elect::parse_choice(body.get("choice").and_then(Value::as_str).unwrap_or(""))?;
                self.enqueue(Action::Elect(elect::ElectAction::Vote { target, choice }))
            })(),
            _ => return Response::error(404, "no such API"),
        };
        match r {
            Ok(v) => Response::json(200, &v),
            Err(e) => Response::error(409, &e),
        }
    }

    fn pair(&self, req: &Request) -> Response {
        let mut s = self.sec.lock().unwrap();
        if s.pair_fails >= MAX_PAIR_FAILS {
            return Response::error(423, "pairing locked: run `pair` in the zbondd window");
        }
        let code = serde_json::from_slice::<Value>(&req.body)
            .ok()
            .and_then(|v| v.get("code").and_then(Value::as_str).map(str::to_string))
            .and_then(|c| hex::decode(c).ok());
        let ok = match (&s.pair_code, code) {
            (Some(pc), Some(c)) => c.len() == 16 && bool::from(c.as_slice().ct_eq(pc)),
            _ => false,
        };
        if !ok {
            s.pair_fails += 1;
            return Response::error(401, "wrong or used pairing code");
        }
        let tok: [u8; 32] = rand();
        s.pair_code = None;
        s.token = Some(tok); // a new pairing revokes the previous token (§3 p. 5)
        Response::json(200, &json!({ "token": hex::encode(tok) }))
    }

    fn info(&self) -> R<Value> {
        let node = self.node.map(|n| n.authority());
        Ok(
            json!({ "id": self.my_id(), "release": self.release, "chain_id": hex::encode(zbond_chat::chain_id()),
                   "node": node, "node_url": node.as_ref().map(|a| format!("http://{a}")), "escrow": self.escrow_info(),
                   "proxied": PROXIED.load(std::sync::atomic::Ordering::Relaxed),
                   // false on a mainnet wallet while the forum chain watches the testnet: name the arbiter instead
                   "sealed_ok": self.sealed_ok_info() }),
        )
    }

    /// А-55.3: every 10 s, the chain's name registry from the node's `/status` (all names: the node learns nothing
    /// about whom I look up). A failed read keeps the last registry. The node is my own (D-88); its answer is not
    /// light-client verified yet.
    pub(crate) fn refresh_registry(&self) {
        let Some(cfg) = self.node else { return };
        {
            let mut at = self.reg_at.lock().unwrap();
            if at.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(10)) {
                return;
            }
            *at = Some(std::time::Instant::now());
        }
        let Ok(v) = node::fetch(&cfg, "/status") else {
            return;
        };
        let Some(names) = v["names"].as_array() else {
            return;
        };
        let reg = names
            .iter()
            .filter_map(|n| {
                Some((
                    n["name"].as_str()?.to_string(),
                    hex32(n["owner"].as_str()?).ok()?,
                ))
            })
            .collect();
        *self.home.lock().unwrap().registry.lock().unwrap() = Some(reg);
    }

    /// `GET /api/chain?path=…`: read-only, allowlisted forward to the local node (FE-1 §8b).
    fn chain(&self, query: &str) -> Response {
        let Some(cfg) = self.node else {
            return Response::error(503, "no node configured");
        };
        let target = match node::build_target(query) {
            Ok(t) => t,
            Err(e) => return Response::error(400, &e),
        };
        match node::fetch(&cfg, &target) {
            Ok(v) => Response::json(200, &v),
            Err(e) => Response::error(e.status(), &e.message()),
        }
    }

    fn deals(&self) -> R<Value> {
        self.refresh_registry();
        let h = self.home.lock().unwrap();
        let mut out = vec![];
        let profiles = h.current_profiles();
        let declined = h.declined();
        for d in h
            .deals()
            .into_iter()
            .filter(|d| !declined.contains(&d.deal))
        {
            let s = h.session(&d.deal)?;
            let (n0, n1) = s.as_ref().map(|s| s.counts()).unwrap_or((0, 0));
            let anchor = s.as_ref().and_then(|s| s.last_anchor());
            let (anchor_k, anchor_n0, anchor_n1) =
                anchor.map(|a| (a.k, a.n0, a.n1)).unwrap_or((0, 0, 0));
            let terms = h.terms(&d.deal).ok().map(|(st, _)| st);
            // a deal added from an invitation has no title of its own: show what the terms describe
            let title = if d.title.trim().is_empty() {
                terms
                    .as_ref()
                    .and_then(|t| t.current.as_ref())
                    .map(|c| c.1.description.clone())
                    .unwrap_or_default()
            } else {
                d.title.clone()
            };
            out.push(json!({
                "deal": d.deal, "role": d.role, "peer": d.peer, "title": safe_text(&title).0,
                "session": s.is_some(), "n0": n0, "n1": n1, "anchor_k": anchor_k,
                // read-only: how many messages of each side the last anchor covers (UI marks them as anchored)
                "anchor_n0": anchor_n0, "anchor_n1": anchor_n1,
                "peer_anchor": h.parked_anchor(&d.deal).is_some(),
                "peer_nick": hex32(&d.peer).ok().and_then(|p| profiles.get(&p)).map(|x| x.0.nick.clone()),
                "terms": terms.map(|st| json!({ "rev": st.max_rev, "current": st.current.is_some(),
                    "conflict": !st.conflict.is_empty(), "both": st.both_accepted(),
                    "me_accepted": st.current.is_some() && st.accepted[d.my_role() as usize].is_some() })).unwrap_or(Value::Null),
                "dispute": dispute_open(&h, &d.deal),
                "link": self.link_of(&h, &d.deal),
                "escrow_done": self.escrow_done(&h, &d.deal),
            }));
        }
        Ok(Value::Array(out))
    }

    fn escrow_done(&self, h: &Home, deal: &str) -> Option<String> {
        #[cfg(feature = "zcash")]
        if self.esc.is_some() {
            return escrow::announced_outcome(h, deal);
        }
        let _ = (h, deal);
        None
    }

    fn messages(&self, deal: String) -> R<Value> {
        let h = self.home.lock().unwrap();
        let d = h.deal(&deal)?;
        let my = d.my_role();
        let typed = typed_notes(&h, &d.deal)?;
        let out: Vec<Value> = h
            .log(&d.deal)
            .into_iter()
            .map(|l| {
                let (safe, hidden) = safe_text(&l.text);
                let fp = hex::decode(&l.env_hash)
                    .map(|b| words(&b))
                    .unwrap_or_default();
                let t = typed.get(&(l.d, l.i)).cloned().unwrap_or(Value::Null);
                json!({ "d": l.d, "i": l.i, "mine": l.d == my, "time": l.time, "kind": l.kind,
                        "safe_text": safe, "hidden": hidden, "fp": fp, "typed": t })
            })
            .collect();
        Ok(Value::Array(out))
    }

    fn send(&self, body: &Value) -> R<Value> {
        let deal = body.get("deal").and_then(Value::as_str).ok_or("deal")?;
        let text = body.get("text").and_then(Value::as_str).ok_or("text")?;
        if text.is_empty() {
            return Err("empty message".into());
        }
        // А-78: a wallet's keys never go into a deal chat (the peer, and in a dispute the arbiter, read it)
        if let Some(what) = zbond_chat::secrets::secret_in(text) {
            return Err(zbond_chat::secrets::refusal(what));
        }
        let h = self.home.lock().unwrap();
        let d = h.deal(deal)?;
        // No confirmation: sending in an open session (FE-1 §5, D-72 В-12).
        h.send(&d.deal, zbond_chat::KIND_TEXT, text.as_bytes())?;
        Ok(json!({ "ok": true }))
    }

    fn sync(&self) -> R<Value> {
        let ev = {
            let h = self.home.lock().unwrap();
            h.sync(AnchorPolicy::Park)? // peer anchors wait for the trusted window
        };
        #[allow(unused_mut)]
        let mut ev: Vec<Value> = ev
            .iter()
            .map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
            .collect();
        #[cfg(feature = "zcash")]
        ev.extend(self.escrow_pump()); // DKG rounds and the requester's last FROST step (no new approvals)
        self.elect_pump(); // А-85: election steps approved earlier
        self.name_pump(); // А-98: the saved nick, registered on the forum chain
        ev.extend(self.censor_check()); // А-99: my messages the chain took but does not include
        Ok(json!({ "events": ev }))
    }

    // --------------------------------------------------------------------------------- privileged (§5)

    fn req_deal(&self, b: &Value) -> R<Value> {
        let s = |k: &str| {
            b.get(k)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or(format!("missing {k}"))
        };
        let role = s("role")?;
        if role != "buyer" && role != "seller" {
            return Err("role must be buyer or seller".into());
        }
        let title = b
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(200)
            .collect::<String>();
        self.enqueue(Action::AddDeal {
            deal: hex32(&s("deal")?)?,
            role,
            peer: hex32(&s("peer")?)?,
            title,
        })
    }

    fn req_simple(&self, b: &Value, f: impl Fn(String) -> Action) -> R<Value> {
        let deal = b
            .get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?;
        let d = self.home.lock().unwrap().deal(deal)?;
        self.enqueue(f(d.deal))
    }

    fn req_anchor(&self, b: &Value) -> R<Value> {
        let deal = b
            .get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?;
        let (d, parked) = {
            let h = self.home.lock().unwrap();
            let d = h.deal(deal)?;
            let p = h.parked_anchor(&d.deal).is_some();
            (d.deal, p)
        };
        self.enqueue(if parked {
            Action::Cosign {
                deal: d,
                seen: None,
            }
        } else {
            Action::Anchor {
                deal: d,
                seen: None,
            }
        })
    }

    /// Who may receive this deal's transcript: a juror of a finalized panel (mock chain), or the arbiter named in
    /// the deal's escrow once a signed `Dispute` was opened in it (either party).
    fn gate(&self, h: &Home, deal: &str) -> Gate {
        #[cfg(feature = "zcash")]
        let esc = escrow::dispute_arbiter(h, deal);
        #[cfg(not(feature = "zcash"))]
        let esc = {
            let _ = (h, deal);
            None
        };
        Gate {
            deal32: hex32(deal).unwrap_or_default(),
            esc,
        }
    }

    fn req_disclose(&self, b: &Value) -> R<Value> {
        let deal = b
            .get("deal")
            .and_then(Value::as_str)
            .ok_or("missing deal")?;
        let juror = hex32(
            b.get("juror")
                .and_then(Value::as_str)
                .ok_or("missing juror")?,
        )?;
        let d = self.home.lock().unwrap().deal(deal)?;
        self.enqueue(Action::Disclose {
            deal: d.deal,
            juror,
            seen: None,
        })
    }

    /// Canonical rendering for the trusted window: everything the user approves, in full.
    fn display(&self, a: &mut Action) -> R<String> {
        #[cfg(feature = "zcash")]
        if let Action::Escrow(e) = a {
            return self.escrow_display(e);
        }
        if let Action::Elect(e) = a {
            return self.elect_display(e);
        }
        let h = self.home.lock().unwrap();
        Ok(match a {
            Action::AddDeal {
                deal,
                role,
                peer,
                title,
            } => format!(
                "ADD DEAL\n  deal  {}\n  I am  {}\n  peer  {}\n  directory: {}\n  title {}",
                hex::encode(deal),
                role,
                hex::encode(*peer),
                match h.nick_of(peer) {
                    Some(n) => format!("@{n} (signed profile verified)"),
                    None => "no profile for this ID".into(),
                },
                one_line(title)
            ),
            Action::StartDeal {
                deal,
                peer,
                title,
                amount_zat,
                deadline,
            } => format!(
                "START A DEAL — you buy\n  seller   {}\n  item     {}\n  price    {} ZEC ({amount_zat} zatoshi)\n  deadline {} (unix {deadline})\n  then     opens an end-to-end chat with the seller and sends these terms (you accept them); no money moves\n  seller ID {}\n  deal     {}",
                match h.nick_of(peer) {
                    Some(n) => format!("@{n} (signed profile verified)"),
                    None => "no profile for this ID".into(),
                },
                one_line(title),
                zbond_chat::fmt_zec(*amount_zat),
                utc_date(*deadline),
                hex::encode(peer),
                hex::encode(deal)
            ),
            Action::AcceptInvite { deal, peer } => format!(
                "ACCEPT A DEAL INVITATION — a private chat\n  buyer    {}\n  then     opens the private chat; you see what they propose next (to buy from you, or to be their arbiter) and accept it separately; nothing is agreed or paid\n  buyer ID {}\n  deal     {}",
                match h.nick_of(peer) {
                    Some(n) => format!("@{n} (signed profile verified)"),
                    None => "no profile for this ID".into(),
                },
                hex::encode(peer),
                hex::encode(deal)
            ),
            Action::Terms {
                deal,
                amount_zat,
                deadline,
                description,
                seen,
            } => {
                let d = h.deal(deal)?;
                if h.session(deal)?.is_none() {
                    return Err("no session yet".into());
                }
                let st = h.terms(deal)?.0;
                let (rev, prev) = st.next_rev();
                *seen = Some((rev, prev));
                let t = zbond_deal_chat::typed::Terms {
                    deal32: hex32(deal)?,
                    rev,
                    prev,
                    amount_zat: *amount_zat,
                    deadline: *deadline,
                    description: description.clone(),
                };
                let hh = zbond_deal_chat::typed::terms_hash(
                    &zbond_chat::chain_id(),
                    &t.encode().map_err(|e| e.name().to_string())?,
                );
                format!(
                    "PROPOSE DEAL TERMS (revision {rev}) — you also accept them\n  deal     {deal}\n  peer     {}\n  amount   {} ZEC ({amount_zat} zatoshi)\n  deadline {} (unix {deadline})\n  text     {}\n  replaces {}\n  terms    {}  [{}]",
                    d.peer,
                    zbond_chat::fmt_zec(*amount_zat),
                    utc_date(*deadline),
                    one_line(description),
                    if rev == 1 { "nothing (first revision)".to_string() } else { words(&prev) },
                    words(&hh),
                    hex::encode(hh)
                )
            }
            Action::Accept { deal, hash } => {
                let (st, _) = h.terms(deal)?;
                let Some((cur, t, by, _)) = &st.current else {
                    return Err("no current terms".into());
                };
                if cur != hash {
                    return Err("these are not the current terms".into());
                }
                format!(
                    "ACCEPT DEAL TERMS (revision {}, proposed by the {})\n  deal     {deal}\n  amount   {} ZEC ({} zatoshi)\n  deadline {} (unix {})\n  text     {}\n  terms    {}  [{}]",
                    t.rev,
                    zbond_chat::role_name(*by),
                    zbond_chat::fmt_zec(t.amount_zat),
                    t.amount_zat,
                    utc_date(t.deadline),
                    t.deadline,
                    one_line(&t.description),
                    words(hash),
                    hex::encode(hash)
                )
            }
            Action::Profile { nick } => {
                if !zbond_deal_chat::profile::nick_ok(nick) {
                    return Err(
                        "nick must be 3–32 characters: a–z, 0–9, _ ; starting with a letter".into(),
                    );
                }
                let me = h.me.id();
                let others: Vec<String> = h
                    .nick_holders(nick)
                    .into_iter()
                    .filter(|x| *x != me)
                    .map(hex::encode)
                    .collect();
                format!(
                    "PUBLISH DIRECTORY PROFILE (signed with my identity key)\n  nick @{nick}\n  ID   {}\n  created_at = time of approval\n  {}",
                    hex::encode(me),
                    if others.is_empty() {
                        "nick not claimed by another ID".to_string()
                    } else {
                        format!("WARNING: nick already claimed by {} — searchers will see a conflict", others.join(", "))
                    }
                )
            }
            Action::Erase => {
                drop(h);
                let money = self.money_line();
                format!(
                    "ERASE EVERYTHING ON THIS DEVICE (panic button)\n  account, keys, wallet, chats, deals: overwritten and removed\n  {money}\n  copies others hold (their chats, the network) stay\n  this cannot be undone"
                )
            }
            Action::ForumRepin { to } => {
                drop(h);
                let (pin, _) = self.forum.as_ref().ok_or("no forum chain")?.pins()?;
                format!(
                    "FOLLOW A NEW FORUM CHAIN\n  this device followed chain {}…; the node now serves {}…\n  names, arbiters, stakes and the lottery then come from the new chain\n  safes of open deals set up on the old chain cannot finish on the new one\n  approve only if you (or whoever runs your node) started a new chain",
                    pin.as_deref().and_then(|p| p.get(..16)).unwrap_or("?"),
                    &to[..16]
                )
            }
            Action::Present { deal, seen } => {
                let d = h.deal(deal)?;
                if h.session(deal)?.is_none() {
                    return Err("no session yet".into());
                }
                let hist = h.history()?;
                if hist.items.is_empty() {
                    return Err("no co-signed anchors to present yet".into());
                }
                *seen = Some(hist.items.iter().map(|i| (i.deal.clone(), i.k)).collect());
                let lines: Vec<String> = hist
                    .items
                    .iter()
                    .map(|i| {
                        format!(
                            "    deal {}  counterparty {}  anchor #{}",
                            i.deal, i.counterparty, i.k
                        )
                    })
                    .collect();
                format!(
                    "PRESENT VERIFIABLE DEAL HISTORY\n  to   {} (deal {deal})\n  {} deals with {} distinct counterparties since {}\n  REVEALS deal IDs and counterparty IDs; NEVER message content:\n{}",
                    d.peer,
                    hist.deals,
                    hist.counterparties,
                    utc_date(hist.since),
                    lines.join("\n")
                )
            }
            Action::Open { deal } => {
                let d = h.deal(deal)?;
                let cert = match h.peer_public(&hex32(&d.peer)?) {
                    Ok(_) => "AddrCert verified".to_string(),
                    Err(e) => format!("AddrCert PROBLEM: {e}"),
                };
                format!(
                    "OPEN PQ SESSION (first contact)\n  deal   {}\n  seller {}\n  {}",
                    d.deal, d.peer, cert
                )
            }
            Action::Anchor { deal, seen } => {
                let s = h.session(deal)?.ok_or("no session")?;
                let (n0, n1, h0, h1) = s.heads();
                let k = s.last_anchor().map(|a| a.k).unwrap_or(0) + 1;
                *seen = Some((k, n0, n1));
                let head = zbond_deal_chat::session::anchor_head(s.deal32(), n0, &h0, n1, &h1);
                format!(
                    "SIGN TRANSCRIPT ANCHOR (propose)\n  deal {deal}\n  k    {k}\n  buyer msgs {n0}, seller msgs {n1}\n  head {}",
                    hex::encode(head)
                )
            }
            Action::Cosign { deal, seen } => {
                let body = h.parked_anchor(deal).ok_or("no peer proposal")?;
                *seen = Some(*blake3::hash(&body).as_bytes());
                let (info, head) =
                    zbond_deal_chat::session::anchor_info(&body).map_err(|e| e.name().to_string())?;
                format!(
                    "CO-SIGN TRANSCRIPT ANCHOR (peer proposal; checked against my copy on signing)\n  deal {deal}\n  k    {}\n  buyer msgs {}, seller msgs {}\n  head {}",
                    info.k,
                    info.n0,
                    info.n1,
                    hex::encode(head)
                )
            }
            Action::Disclose { deal, juror, seen } => {
                let s = h.session(deal)?.ok_or("no session")?;
                let (n0, n1) = s.counts();
                *seen = Some((n0, n1));
                use zbond_deal_chat::DisputeGate;
                let gate = self.gate(&h, deal).allowed(s.deal32(), juror);
                let who = h
                    .nick_of(juror)
                    .map(|n| format!("@{n} "))
                    .unwrap_or_default();
                // А-78: a message that holds a wallet's keys is named, so they move that money first
                let risky: Vec<String> = h
                    .log(deal)
                    .iter()
                    .filter(|l| l.kind == zbond_chat::KIND_TEXT)
                    .filter_map(|l| {
                        zbond_chat::secrets::secret_in(&l.text).map(|w| {
                            format!(
                                "\n  WARNING  {} message #{} holds {w}: the arbiter will read it. Move that money to a new wallet first.",
                                if l.d == 0 { "buyer" } else { "seller" },
                                l.i
                            )
                        })
                    })
                    .collect();
                format!(
                    "SHOW OUR CHAT TO THE ARBITER\n  deal  {deal}\n  to    {who}{}\n  every message of this deal chat: buyer {n0}, seller {n1}\n  a dispute is open and this is the arbiter of the deal's safe (or a finalized panel juror): {}{}",
                    hex::encode(juror),
                    if gate { "YES" } else { "NO (will be refused)" },
                    risky.concat()
                )
            }
            #[cfg(feature = "zcash")]
            Action::Escrow(_) => unreachable!("handled above"),
            Action::Elect(_) => unreachable!("handled above"),
        })
    }

    fn enqueue(&self, mut action: Action) -> R<Value> {
        self.refresh_registry();
        let display = self.display(&mut action)?;
        let mut s = self.sec.lock().unwrap();
        // the same request again (a second click, a slow page): the window already has it, no second card. A payment
        // pressed three times must never become three payments waiting for approval.
        let key = format!("{action:?}");
        if let Some((id, p)) = s
            .pending
            .iter()
            .find(|(_, p)| p.state == PendingState::Waiting && format!("{:?}", p.action) == key)
        {
            return Ok(json!({ "pending": id, "fp": p.fp, "again": true }));
        }
        let id = s.next_id;
        s.next_id += 1;
        let fp = words(&h_confirm(id, &display));
        s.pending.insert(
            id,
            Pending {
                action,
                display: display.clone(),
                fp: fp.clone(),
                created: Instant::now(),
                state: PendingState::Waiting,
            },
        );
        drop(s);
        // "ask me only when money moves" (set in the secure window, never by the page): steps that move no money,
        // sign no ruling and reveal nothing new go through at once; the window logs them
        if self.ask_mode() == "money" && self.pending_is_low_risk(id) {
            let first = display.lines().next().unwrap_or("").to_string();
            let out = self.confirm(id, true);
            eprintln!("auto-approved (ask: money only): {first} — {out}");
            return match out.split_once(": done — ") {
                Some((_, m)) => Ok(json!({ "done": m, "auto": true })),
                None => Err(out),
            };
        }
        eprintln!("\n{}", confirm_block(id, &fp, &display));
        Ok(json!({ "pending": id, "fp": fp }))
    }

    /// The step moves no money, signs no ruling and shows nothing to anyone new.
    fn pending_is_low_risk(&self, id: u64) -> bool {
        let s = self.sec.lock().unwrap();
        let Some(p) = s.pending.get(&id) else {
            return false;
        };
        match &p.action {
            Action::AddDeal { .. }
            | Action::Open { .. }
            | Action::AcceptInvite { .. }
            | Action::Anchor { .. } => true,
            #[cfg(feature = "zcash")]
            Action::Escrow(e) => escrow::low_risk(e),
            _ => false,
        }
    }

    /// "all" (default): every step waits for Approve; "money": only the ones that move money or sign for it.
    pub fn ask_mode(&self) -> String {
        let h = self.home.lock().unwrap();
        match std::fs::read_to_string(h.dir.join("ask-mode")) {
            Ok(m) if m.trim() == "money" => "money".into(),
            _ => "all".into(),
        }
    }

    pub fn set_ask_mode(&self, m: &str) -> String {
        let h = self.home.lock().unwrap();
        match zbond_chat::write_atomic(&h.dir.join("ask-mode"), m.as_bytes()) {
            Ok(()) => {
                format!("ask: {m} (")
                    + if m == "money" {
                        "only payments, rulings and disclosures wait for Approve)"
                    } else {
                        "every step waits for Approve)"
                    }
            }
            Err(e) => format!("ask: not saved: {e}"),
        }
    }

    fn pending_list(&self) -> Value {
        let mut s = self.sec.lock().unwrap();
        let now = Instant::now();
        for p in s.pending.values_mut() {
            if p.state == PendingState::Waiting && now.duration_since(p.created) > PENDING_TTL {
                p.state = PendingState::Expired;
            }
        }
        Value::Array(
            s.pending
                .iter()
                .map(|(id, p)| {
                    let (state, detail) = match &p.state {
                        PendingState::Waiting => ("waiting", String::new()),
                        PendingState::Done(m) => ("done", m.clone()),
                        PendingState::Declined => ("declined", String::new()),
                        PendingState::Failed(m) => ("failed", m.clone()),
                        PendingState::Expired => ("expired", String::new()),
                    };
                    json!({ "id": id, "fp": p.fp, "what": p.display.lines().next().unwrap_or(""), "state": state, "detail": detail })
                })
                .collect(),
        )
    }

    /// Trusted window input: `y <id>` / `n <id>`. Returns the line to print there.
    /// What the trusted window shows for request `id` (the CONFIRM block), while it waits.
    pub fn pending_display(&self, id: u64) -> Option<String> {
        self.sec
            .lock()
            .unwrap()
            .pending
            .get(&id)
            .map(|p| p.display.clone())
    }

    pub fn confirm(&self, id: u64, approve: bool) -> String {
        let action = {
            let mut s = self.sec.lock().unwrap();
            let Some(p) = s.pending.get_mut(&id) else {
                return format!("#{id}: no such request");
            };
            if p.state != PendingState::Waiting {
                return format!("#{id}: already {:?}", p.state);
            }
            if p.created.elapsed() > PENDING_TTL {
                p.state = PendingState::Expired;
                return format!("#{id}: expired");
            }
            if !approve {
                p.state = PendingState::Declined;
                return format!("#{id}: declined");
            }
            p.state = PendingState::Done(String::new()); // consumed before execution: one use only
            p.action.clone()
        };
        let res = self.execute(&action);
        let mut s = self.sec.lock().unwrap();
        let p = s.pending.get_mut(&id).expect("exists");
        match res {
            Ok(m) => {
                p.state = PendingState::Done(m.clone());
                format!("#{id}: done — {m}")
            }
            Err(e) => {
                p.state = PendingState::Failed(e.clone());
                format!("#{id}: FAILED — {e}")
            }
        }
    }

    fn execute(&self, a: &Action) -> R<String> {
        #[cfg(feature = "zcash")]
        if let Action::Escrow(e) = a {
            return self.escrow_execute(e);
        }
        if let Action::Elect(e) = a {
            return self.elect_execute(e);
        }
        let h = self.home.lock().unwrap();
        match a {
            Action::AddDeal {
                deal,
                role,
                peer,
                title,
            } => {
                h.add_deal(deal, role, peer, title)?;
                Ok("deal added".into())
            }
            Action::StartDeal {
                deal,
                peer,
                title,
                amount_zat,
                deadline,
            } => {
                // the seller's address first: a failure here leaves no half-started deal behind
                h.peer_public(peer)?;
                h.add_deal(deal, "buyer", peer, title)?;
                let d = hex::encode(deal);
                h.open(&h.deal(&d)?)?;
                let hh = h.propose_terms(&d, *amount_zat, *deadline, title)?;
                Ok(format!(
                    "deal {d} started: chat opened, terms sent ({})",
                    words(&hh)
                ))
            }
            Action::AcceptInvite { deal, peer } => {
                h.add_deal(deal, "seller", peer, "")?;
                Ok("invitation accepted".into())
            }
            Action::Open { deal } => {
                let n = h.open(&h.deal(deal)?)?;
                Ok(format!("session opened ({n} byte handshake)"))
            }
            Action::Anchor { deal, seen } => {
                let s = h.session(deal)?.ok_or("no session")?;
                let (n0, n1) = s.counts();
                let k = s.last_anchor().map(|a| a.k).unwrap_or(0) + 1;
                if *seen != Some((k, n0, n1)) {
                    return Err("the conversation changed after the window showed it — request the anchor again".into());
                }
                h.anchor(deal)?;
                Ok("anchor proposed".into())
            }
            Action::Cosign { deal, seen } => {
                let now = h.parked_anchor(deal).map(|b| *blake3::hash(&b).as_bytes());
                if now.is_none() || now != *seen {
                    return Err(
                        "the peer's proposal changed after the window showed it — request again"
                            .into(),
                    );
                }
                let ev = h.cosign_parked(deal)?;
                Ok(serde_json::to_string(&ev).unwrap_or_default())
            }
            Action::Disclose { deal, juror, seen } => {
                let s = h.session(deal)?.ok_or("no session")?;
                if Some(s.counts()) != *seen {
                    return Err("the conversation changed after the window showed it — request the disclosure again".into());
                }
                let (n0, n1, len) = h.disclose_with(deal, juror, &self.gate(&h, deal))?;
                Ok(format!("disclosed {n0}+{n1} messages ({len} bytes)"))
            }
            Action::Terms {
                deal,
                amount_zat,
                deadline,
                description,
                seen,
            } => {
                if Some(h.terms(deal)?.0.next_rev()) != *seen {
                    return Err(
                        "the terms changed after the window showed them — request again".into(),
                    );
                }
                let hh = h.propose_terms(deal, *amount_zat, *deadline, description)?;
                Ok(format!("terms proposed and accepted by me: {}", words(&hh)))
            }
            Action::Accept { deal, hash } => {
                h.accept_terms(deal, hash)?;
                Ok(format!("terms accepted: {}", words(hash)))
            }
            Action::Profile { nick } => {
                let f = h.publish_profile(nick)?;
                Ok(format!(
                    "profile @{nick} published ({})",
                    &f[..12.min(f.len())]
                ))
            }
            Action::Erase => {
                h.erase_all()?;
                // the native daemon has nothing left to serve: it stops (the web engine drops its store itself)
                #[cfg(not(target_os = "wasi"))]
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(800));
                    std::process::exit(0);
                });
                Ok("ACCOUNT ERASED FROM THIS DEVICE".into())
            }
            Action::ForumRepin { to } => {
                drop(h);
                self.forum.as_ref().ok_or("no forum chain")?.repin(to)?;
                Ok(format!("now following forum chain {}…", &to[..16]))
            }
            Action::Present { deal, seen } => {
                let now: Vec<(String, u64)> = h
                    .history()?
                    .items
                    .iter()
                    .map(|i| (i.deal.clone(), i.k))
                    .collect();
                if Some(now) != *seen {
                    return Err(
                        "your deal history changed after the window showed it — request again"
                            .into(),
                    );
                }
                let n = h.present_history(deal)?;
                Ok(format!("deal history presented ({n} anchors)"))
            }
            #[cfg(feature = "zcash")]
            Action::Escrow(_) => unreachable!("handled above"),
            Action::Elect(_) => unreachable!("handled above"),
        }
    }
}

/// А-57.1: a dispute is open when a signed `Dispute` of this deal's escrow says so, never because of a relay file.
pub(crate) fn dispute_open(h: &Home, deal: &str) -> bool {
    #[cfg(feature = "zcash")]
    return escrow::dispute_arbiter(h, deal).is_some() || escrow::dispute_seen(h, deal);
    #[cfg(not(feature = "zcash"))]
    {
        let _ = (h, deal);
        false
    }
}

/// See [`Daemon::gate`].
/// А-57.1: only a signed `Dispute` inside this deal's escrow opens the transcript to its arbiter. The relay's
/// mock chain (`chain/disputes/<deal>`, any relay writer can create it) is not consulted by zbondd.
struct Gate {
    deal32: [u8; 32],
    esc: Option<[u8; 32]>,
}

impl zbond_deal_chat::DisputeGate for Gate {
    fn allowed(&self, deal32: &[u8; 32], juror_id: &[u8; 32]) -> bool {
        *deal32 == self.deal32 && self.esc.as_ref() == Some(juror_id)
    }
}

impl Daemon {
    /// Money a panic erase would lose without the account backup, in words for the secure window.
    fn forum_pin(&self) -> Result<Value, String> {
        let f = self.forum.as_ref().ok_or("no forum chain")?;
        let (pin, node) = f.pins()?;
        Ok(
            json!({ "pinned": pin, "node": node, "differs": pin.as_ref().is_some_and(|p| *p != node) }),
        )
    }

    fn forum_repin(&self) -> Result<Value, String> {
        let f = self.forum.as_ref().ok_or("no forum chain")?;
        let (pin, node) = f.pins()?;
        if pin.as_ref().is_none_or(|p| *p == node) {
            return Err("this device already follows the node's forum chain".into());
        }
        self.enqueue(Action::ForumRepin { to: node })
    }

    fn money_line(&self) -> String {
        #[cfg(feature = "zcash")]
        if let Ok(v) = self.escrow_route("GET", "/api/wallet", &Value::Null, "") {
            if let Some(b) = v.get("balance").and_then(Value::as_str) {
                return format!(
                    "WALLET HOLDS {b} ZEC: without your account backup this money is lost"
                );
            }
        }
        "wallet: none or balance unknown; without your account backup any money in it is lost"
            .into()
    }

    /// Why a chat cannot be deleted now: its safe holds or is about to hold money.
    fn chat_busy(&self, deal: &str) -> Option<String> {
        #[cfg(feature = "zcash")]
        if self.esc.is_some() {
            let has = {
                let h = self.home.lock().unwrap();
                escrow::has_rec(&h, deal)
            };
            if has {
                let phase = self
                    .escrow_view(deal)
                    .ok()
                    .and_then(|v| v.get("phase").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_else(|| "UNKNOWN".into());
                if !matches!(
                    phase.as_str(),
                    "NONE" | "RELEASED" | "REFUNDED" | "COMPENSATED" | "FAILED"
                ) {
                    return Some(phase);
                }
            }
        }
        let _ = deal;
        None
    }

    fn deal_arg(b: &Value) -> R<String> {
        Ok(hex::encode(hex32(
            b.get("deal")
                .and_then(Value::as_str)
                .ok_or("missing deal")?,
        )?))
    }

    /// `POST /api/chat/clear {deal}`: text messages of a chat go from this device (`45` §1). Local only.
    fn chat_clear(&self, b: &Value) -> R<Value> {
        let deal = Self::deal_arg(b)?;
        let n = self.home.lock().unwrap().clear_chat(&deal)?;
        Ok(json!({ "cleared": n }))
    }

    /// `POST /api/chat/delete {deal}`: the chat goes from this device. Refused while its safe has money in play.
    fn chat_delete(&self, b: &Value) -> R<Value> {
        let deal = Self::deal_arg(b)?;
        if let Some(p) = self.chat_busy(&deal) {
            return Err(format!(
                "this deal's safe is still in use ({p}): finish or cancel the deal first"
            ));
        }
        self.home.lock().unwrap().delete_chat(&deal)?;
        Ok(json!({ "deleted": deal }))
    }
}
