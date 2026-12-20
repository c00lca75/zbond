//! The ZBOND app in the terminal: the same screens, words and monochrome look as the web page (Home, My deals,
//! Approvals, My profile), clickable with the mouse or driven with the keyboard, and it is also the trusted window.
//!
//! It calls the page's own API in-process (`Daemon::local_call`, every guard applies), so a whole deal runs here:
//! start it, agree the price in the chat, set up the safe, pay into it, say the item is sent, pay the seller or open
//! a dispute, and, as an arbiter, decide a case. Anything that signs or moves money opens the approval box: its full
//! text and check words, and a click (or y / n) arms it and a second click (or Enter) confirms it, so a stray key
//! never approves anything. What zbondd prints to stderr goes to the log at the bottom (fd 2 → a pipe).
//! `--plain`, or a stdin / stdout that is not a terminal (scripts, the e2e walks), keeps the line console.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::fd::FromRawFd;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;
use serde_json::{json, Value};

use zbondd::{cli, Daemon};

const MAX_LOG: usize = 2000;

// the web page's palette (ui-src/src/style.css :root): monochrome, states differ by fill and weight, never by hue
const BG: Color = Color::Rgb(9, 9, 10);
const BG1: Color = Color::Rgb(14, 14, 16);
const BG3: Color = Color::Rgb(25, 25, 28);
const BG4: Color = Color::Rgb(32, 32, 36);
const LINE2: Color = Color::Rgb(42, 42, 47);
const LINE3: Color = Color::Rgb(58, 58, 64);
const FG: Color = Color::Rgb(237, 237, 239);
const FG2: Color = Color::Rgb(180, 180, 185);
const FG3: Color = Color::Rgb(133, 133, 139);
const FG4: Color = Color::Rgb(93, 93, 99);
const INV: Color = Color::Rgb(255, 255, 255);
const INK: Color = Color::Rgb(10, 10, 10);

/// The seller's message the page also sends (and looks for: the buyer's "pay the seller" step).
const ITEM_SENT: &str = "I\u{2019}ve sent the item. It is on its way.";
/// Message kinds that are ZBOND's own (price, accept, …), not words of a person.
const SYS_KINDS: [u64; 4] = [1, 4, 5, 6];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum View {
    Home,
    Deals,
    Approvals,
    Profile,
}

#[derive(Clone, PartialEq, Debug)]
enum Act {
    Nav(View),
    SaveNick,
    StartDeal,
    Faucet,
    OpenDeal(String),
    InviteAccept(String),
    InviteDecline(String),
    CaseAccept(String),
    CaseDecline(String),
    Send,
    ItemSent,
    OfferPrice,
    AcceptPrice(String),
    CreateSafe,
    Escrow(String, Value),
    Disputing(bool),
    StartAgain,
    OpenDispute,
    Arm(u64, bool),
    Confirm,
    CancelArm,
    Console(&'static str),
    Cmd,
    SelPending(usize),
}

#[derive(Clone, PartialEq, Debug)]
enum Hit {
    Field(&'static str),
    Btn(Act),
}

/// What the refresher thread last read from the API.
#[derive(Default, Clone)]
struct Snap {
    profile: Value,
    deals: Vec<Value>,
    invitations: Vec<Value>,
    cases: Vec<Value>,
    wallet: Value,
    // the selected deal
    sel: Option<String>,
    msgs: Vec<Value>,
    state: Value,
    esc: Value,
}

enum Job {
    Api {
        label: String,
        path: String,
        body: Value,
    },
    Console(String),
}

struct Shared {
    log: Mutex<Vec<String>>,
    snap: Mutex<Snap>,
    want: Mutex<Option<String>>,
    popup: Mutex<Option<u64>>,
    notice: Mutex<(String, bool, Instant)>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    fn say(&self, s: &str) {
        let mut l = lock(&self.log);
        l.extend(s.lines().map(str::to_string));
        if l.len() > MAX_LOG {
            let n = l.len() - MAX_LOG;
            l.drain(..n);
        }
    }
    fn notice(&self, s: &str, bad: bool) {
        self.say(s);
        *lock(&self.notice) = (s.to_string(), bad, Instant::now());
    }
}

// ------------------------------------------------------------------------------------------- JSON helpers

fn st(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}
fn tb(v: &Value, k: &str) -> bool {
    !matches!(
        v.get(k),
        None | Some(Value::Null) | Some(Value::Bool(false))
    )
}
fn arr(v: &Value, k: Option<&str>) -> Vec<Value> {
    let v = match k {
        Some(k) => v.get(k).unwrap_or(&Value::Null),
        None => v,
    };
    v.as_array().cloned().unwrap_or_default()
}
fn person(nick: &Value, id: &Value) -> String {
    match nick.as_str().filter(|n| !n.is_empty()) {
        Some(n) => format!("@{n}"),
        None => id
            .as_str()
            .map(|i| format!("{}…", i.get(..8).unwrap_or(i)))
            .unwrap_or_else(|| "someone".into()),
    }
}
fn outcome_text(o: &str) -> &'static str {
    match o {
        "release" => "The seller gets the money",
        "refund" => "The buyer gets the money back",
        _ if o.starts_with("compensate") => "The buyer gets it back, plus compensation",
        _ => "Decided",
    }
}
fn outcome_done(o: &str) -> &'static str {
    match o {
        "release" => "The money went to the seller",
        "refund" => "The money went back to the buyer",
        _ if o.starts_with("compensate") => "The buyer got it back, plus compensation",
        _ => "The money left the safe",
    }
}
fn hhmm(t: u64) -> String {
    let s = t % 86400;
    format!("{:02}:{:02}", s / 3600, (s % 3600) / 60)
}
fn item_sent(msgs: &[Value]) -> bool {
    msgs.iter().any(|m| {
        !SYS_KINDS.contains(&m.get("kind").and_then(Value::as_u64).unwrap_or(0))
            && st(m, "safe_text").starts_with("I\u{2019}ve sent the item")
    })
}

// ------------------------------------------------------------------------------------------- stderr capture

/// Sends fd 2 into a pipe and its lines into the log. Returns the saved original stderr (to restore at exit).
fn capture_stderr(sh: Arc<Shared>) -> Option<i32> {
    let mut fds = [0i32; 2];
    // SAFETY: plain POSIX calls on fds this process owns; on failure nothing is redirected.
    unsafe {
        if libc::pipe(fds.as_mut_ptr()) != 0 {
            return None;
        }
        let saved = libc::dup(2);
        if saved < 0 || libc::dup2(fds[1], 2) < 0 {
            return None;
        }
        libc::close(fds[1]);
        let r = std::fs::File::from_raw_fd(fds[0]);
        std::thread::spawn(move || {
            for line in BufReader::new(r).lines() {
                let Ok(line) = line else { break };
                sh.say(&line);
            }
        });
        Some(saved)
    }
}

fn restore(saved: Option<i32>) {
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    if let Some(fd) = saved {
        // SAFETY: puts the original stderr back so the exit message and a panic are readable
        unsafe {
            libc::dup2(fd, 2);
        }
    }
}

// ------------------------------------------------------------------------------------------- background threads

fn refresher(d: Arc<Daemon>, sh: Arc<Shared>) {
    let mut n = 0u64;
    loop {
        let mut s = lock(&sh.snap).clone();
        let get = |p: &str| d.local_call("GET", p, None).unwrap_or(Value::Null);
        if n.is_multiple_of(4) {
            s.profile = get("/api/profile");
            s.wallet = get("/api/wallet");
        }
        // the relay: new chats, messages and the safe's steps (the page does the same POST every tick)
        if let Ok(v) = d.local_call("POST", "/api/sync", Some(&json!({}))) {
            for e in arr(&v, Some("events")) {
                let t = st(&e, "type");
                if !t.is_empty() {
                    let deal = st(&e, "deal");
                    sh.say(&format!(
                        "· {t}{}",
                        if deal.is_empty() {
                            String::new()
                        } else {
                            format!(" ({})", deal.get(..8).unwrap_or(&deal))
                        }
                    ));
                }
            }
        }
        // the page's hiddenLink: a buyer's / seller's side of the arbiter link chat, and a sealed case's link
        s.deals = arr(&get("/api/deals"), None)
            .into_iter()
            .filter(|d| {
                let link = d.get("link").filter(|l| !l.is_null());
                !(link.is_some_and(|l| !tb(l, "arbiter"))
                    || (link.is_none() && st(d, "title") == "escrow link: sealed case"))
            })
            .collect();
        s.invitations = arr(&get("/api/invitations"), None);
        s.cases = arr(&get("/api/escrow/cases"), Some("cases"));
        // a case I have not accepted yet is answered on Home ("Be the arbiter for …?"), not opened as a chat
        let cases: Vec<String> = s.cases.iter().map(|c| st(c, "link")).collect();
        s.deals.retain(|d| !cases.contains(&st(d, "deal")));
        let want = lock(&sh.want).clone();
        if let Some(deal) = want {
            if s.sel.as_deref() != Some(deal.as_str()) {
                s.msgs.clear();
            }
            s.msgs = arr(&get(&format!("/api/messages?deal={deal}")), None);
            s.state = get(&format!("/api/state?deal={deal}"));
            s.esc = d
                .local_call("GET", &format!("/api/escrow?deal={deal}"), None)
                .unwrap_or_else(|e| json!({ "error": e }));
            s.sel = Some(deal);
        }
        *lock(&sh.snap) = s;
        n += 1;
        std::thread::sleep(Duration::from_millis(1500));
    }
}

fn worker(d: Arc<Daemon>, sh: Arc<Shared>, rx: mpsc::Receiver<Job>) {
    for j in rx {
        match j {
            Job::Api { label, path, body } => {
                sh.say(&format!("→ {label}"));
                match d.local_call("POST", &path, Some(&body)) {
                    Ok(v) => {
                        if let Some(id) = v.get("pending").and_then(Value::as_u64) {
                            sh.notice(
                                &format!("{label}: approve request #{id} in this window"),
                                false,
                            );
                            *lock(&sh.popup) = Some(id);
                        } else if label != "Send" {
                            sh.notice(&format!("{label}: done"), false);
                        }
                    }
                    Err(e) => sh.notice(&format!("{label}: {e}"), true),
                }
            }
            Job::Console(line) => {
                if let Some(out) = cli::console(&d, &line) {
                    sh.say(&out);
                    if let Some(first) = out.lines().find(|l| !l.trim().is_empty()) {
                        let bad = ["refused", "failed", "error", "unknown"]
                            .iter()
                            .any(|w| first.contains(w));
                        *lock(&sh.notice) = (first.to_string(), bad, Instant::now());
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------------------------------- the app

struct App {
    d: Arc<Daemon>,
    sh: Arc<Shared>,
    jobs: mpsc::Sender<Job>,
    view: View,
    fields: HashMap<&'static str, String>,
    focus: Option<Hit>,
    hits: Vec<(Rect, Hit)>,
    deal: Option<String>,
    pend_idx: usize,
    armed: Option<(u64, bool)>,
    disputing: bool,
    chat_back: usize,
    log_back: usize,
    chat_area: Rect,
    /// an escrow action just sent: its button rests while the request waits (the page's maskCan)
    cooling: HashMap<String, Instant>,
    /// the newest request already shown: a newer waiting one opens the box by itself (the page's secure window)
    seen: u64,
}

/// Runs the app until Ctrl-C; then the process exits (the daemon stops with its window, as with the line console).
pub fn run(d: Arc<Daemon>, banner: String) -> ! {
    let sh = Arc::new(Shared {
        log: Mutex::new(Vec::new()),
        snap: Mutex::new(Snap::default()),
        want: Mutex::new(None),
        popup: Mutex::new(None),
        notice: Mutex::new((String::new(), false, Instant::now())),
    });
    let saved = capture_stderr(Arc::clone(&sh));
    sh.say(&banner);
    sh.say("This terminal is the ZBOND app and its trusted window. Mouse, or keys: Tab moves, Enter presses, 1-4 switch screens, : types a command, Ctrl-C quits.");
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        restore(saved);
        prev(i);
    }));
    {
        let (d, sh) = (Arc::clone(&d), Arc::clone(&sh));
        std::thread::spawn(move || refresher(d, sh));
    }
    let (tx, rx) = mpsc::channel();
    {
        let (d, sh) = (Arc::clone(&d), Arc::clone(&sh));
        std::thread::spawn(move || worker(d, sh, rx));
    }
    let mut term = ratatui::init();
    let _ = execute!(std::io::stdout(), EnableMouseCapture);
    let mut app = App {
        d,
        sh,
        jobs: tx,
        view: View::Home,
        fields: HashMap::from([("days", "30".to_string()), ("pdays", "30".to_string())]),
        focus: None,
        hits: vec![],
        deal: None,
        pend_idx: 0,
        armed: None,
        disputing: false,
        chat_back: 0,
        log_back: 0,
        chat_area: Rect::default(),
        cooling: HashMap::new(),
        seen: 0,
    };
    loop {
        let _ = term.draw(|f| app.draw(f));
        if !event::poll(Duration::from_millis(250)).unwrap_or(false) {
            continue;
        }
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                    restore(saved);
                    eprintln!("zbondd: stopped from its window");
                    std::process::exit(0);
                }
                app.key(k.code);
            }
            Ok(Event::Mouse(m)) => {
                let c = app.chat_area;
                let over = c.width > 0
                    && m.column >= c.x
                    && m.column < c.x + c.width
                    && m.row >= c.y
                    && m.row < c.y + c.height;
                match m.kind {
                    MouseEventKind::Down(MouseButton::Left) => app.click(m.column, m.row),
                    MouseEventKind::ScrollUp if over => {
                        app.chat_back = app.chat_back.saturating_add(3)
                    }
                    MouseEventKind::ScrollDown if over => {
                        app.chat_back = app.chat_back.saturating_sub(3)
                    }
                    MouseEventKind::ScrollUp => app.log_back = app.log_back.saturating_add(3),
                    MouseEventKind::ScrollDown => app.log_back = app.log_back.saturating_sub(3),
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

impl App {
    fn snap(&self) -> Snap {
        lock(&self.sh.snap).clone()
    }
    fn f(&self, k: &str) -> String {
        self.fields.get(k).cloned().unwrap_or_default()
    }
    fn api(&self, label: &str, path: &str, body: Value) {
        let _ = self.jobs.send(Job::Api {
            label: label.into(),
            path: path.into(),
            body,
        });
    }
    fn bad(&self, s: &str) {
        self.sh.notice(s, true);
    }
    fn open_deal(&mut self, deal: String) {
        *lock(&self.sh.want) = Some(deal.clone());
        if self.deal.as_deref() != Some(deal.as_str()) {
            self.disputing = false;
            self.chat_back = 0;
        }
        self.deal = Some(deal);
        self.view = View::Deals;
        self.focus = Some(Hit::Field("msg"));
    }
    fn popup(&self) -> Option<u64> {
        let id = (*lock(&self.sh.popup))?;
        self.d.pending_text(id).filter(|t| t.2).map(|_| id)
    }
    fn esc_deal(&self, s: &Snap) -> Option<String> {
        let e = st(&s.esc, "deal");
        if e.is_empty() {
            self.deal.clone()
        } else {
            Some(e)
        }
    }
    fn cool(&self, k: &str) -> bool {
        self.cooling
            .get(k)
            .is_some_and(|t| t.elapsed() < Duration::from_secs(25))
    }

    // ------------------------------------------------------------------ actions

    fn act(&mut self, a: Act) {
        let s = self.snap();
        match a {
            Act::Nav(v) => {
                self.view = v;
                self.focus = None;
            }
            Act::SaveNick => {
                let n = self.f("nick").trim().trim_start_matches('@').to_lowercase();
                if n.is_empty() {
                    return self.bad("Type a name first, e.g. alice");
                }
                self.api("Save name", "/api/profile", json!({ "nick": n }));
                self.fields.remove("nick");
            }
            Act::StartDeal => {
                let seller = self.f("seller").trim().trim_start_matches('@').to_string();
                if seller.is_empty() {
                    return self.bad("Who are you buying from? Type their name.");
                }
                let mut body =
                    if seller.len() == 64 && seller.chars().all(|c| c.is_ascii_hexdigit()) {
                        json!({ "peer": seller })
                    } else {
                        json!({ "nick": seller })
                    };
                let days = self
                    .f("days")
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(30)
                    .clamp(1, 365);
                body["title"] = json!(self.f("what").trim());
                body["amount"] = json!(self.f("price").trim().replace(',', "."));
                body["days"] = json!(days);
                self.api("Start deal", "/api/start", body);
                for k in ["seller", "what", "price"] {
                    self.fields.remove(k);
                }
            }
            Act::Faucet => {
                let ua = st(&s.wallet, "ua");
                if ua.is_empty() {
                    return self.bad("No wallet yet: it appears once ZBOND has synced.");
                }
                self.api("Get free test coins", "/api/faucet", json!({ "ua": ua }));
            }
            Act::OpenDeal(d) => self.open_deal(d),
            Act::InviteAccept(d) => {
                self.api("Open chat", "/api/invitation/accept", json!({ "deal": d }));
                self.open_deal(d);
            }
            Act::InviteDecline(d) => self.api(
                "Not interested",
                "/api/invitation/decline",
                json!({ "deal": d }),
            ),
            Act::CaseAccept(l) => self.api(
                "Be the arbiter",
                "/api/escrow/case-accept",
                json!({ "link": l }),
            ),
            Act::CaseDecline(l) => self.api(
                "Decline the case",
                "/api/escrow/case-decline",
                json!({ "link": l }),
            ),
            Act::Send => {
                let t = self.f("msg").trim().to_string();
                let Some(deal) = self.deal.clone() else {
                    return;
                };
                if t.is_empty() {
                    return;
                }
                self.api("Send", "/api/send", json!({ "deal": deal, "text": t }));
                self.fields.remove("msg");
                self.chat_back = 0;
            }
            Act::ItemSent => {
                let Some(deal) = self.deal.clone() else {
                    return;
                };
                self.api(
                    "Told the buyer the item is on its way",
                    "/api/send",
                    json!({ "deal": deal, "text": ITEM_SENT }),
                );
            }
            Act::OfferPrice => {
                let Some(deal) = self.deal.clone() else {
                    return;
                };
                let amount = self.f("amount").trim().replace(',', ".");
                if amount.is_empty() {
                    return self.bad("Price: an amount in ZEC, like 0.5");
                }
                let days = self
                    .f("pdays")
                    .trim()
                    .parse::<u64>()
                    .unwrap_or(30)
                    .clamp(1, 365);
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let title = s
                    .deals
                    .iter()
                    .find(|x| st(x, "deal") == deal)
                    .map(|x| st(x, "title"))
                    .unwrap_or_default();
                self.api(
                    "Offer a price",
                    "/api/terms",
                    json!({ "deal": deal, "amount": amount, "deadline": now + days * 86400, "description": title }),
                );
                self.fields.remove("amount");
            }
            Act::AcceptPrice(h) => {
                let Some(deal) = self.deal.clone() else {
                    return;
                };
                self.api(
                    "Accept the price",
                    "/api/accept",
                    json!({ "deal": deal, "terms_hash": h }),
                );
            }
            Act::CreateSafe => {
                let Some(deal) = self.esc_deal(&s) else {
                    return;
                };
                let a = self
                    .f("arbiter")
                    .trim()
                    .trim_start_matches('@')
                    .to_lowercase();
                // the seller's guarantee (D-85): ZEC with up to 8 decimals → zatoshi
                let coll = self.f("coll").trim().replace(',', ".");
                let zat = if coll.is_empty() {
                    Some(0)
                } else {
                    let (i, fr) = coll.split_once('.').unwrap_or((coll.as_str(), ""));
                    (fr.len() <= 8
                        && (i.chars().chain(fr.chars()).all(|c| c.is_ascii_digit()))
                        && !(i.is_empty() && fr.is_empty()))
                    .then(|| {
                        let i: u64 = if i.is_empty() {
                            0
                        } else {
                            i.parse().unwrap_or(u64::MAX / 2)
                        };
                        let f: u64 = format!("{fr:0<8}").parse().unwrap_or(0);
                        i.saturating_mul(100_000_000).saturating_add(f)
                    })
                };
                let Some(zat) = zat else {
                    return self.bad("Guarantee: an amount in ZEC, like 0.5 (up to 8 decimals)");
                };
                let mut body = json!({ "deal": deal, "collateral_zat": zat, "pay": true });
                if !a.is_empty() {
                    body[if a.len() == 64 {
                        "arbiter"
                    } else {
                        "arbiter_nick"
                    }] = json!(a);
                }
                self.cooling.insert("create".into(), Instant::now());
                self.api("Set up the safe", "/api/escrow/create", body);
            }
            Act::Escrow(path, extra) => {
                let Some(deal) = self.esc_deal(&s) else {
                    return;
                };
                let mut body = json!({ "deal": deal });
                if let Value::Object(m) = extra {
                    for (k, v) in m {
                        body[k] = v;
                    }
                }
                self.cooling.insert(path.clone(), Instant::now());
                self.api(
                    &format!("Safe: {path}"),
                    &format!("/api/escrow/{path}"),
                    body,
                );
            }
            Act::StartAgain => {
                // the page's startAgain: a new deal with the same seller, item and price (nothing was paid in)
                let Some(deal) = self.deal.clone() else {
                    return;
                };
                let Some(d) = s.deals.iter().find(|x| st(x, "deal") == deal) else {
                    return;
                };
                let amount = s
                    .esc
                    .get("setup")
                    .or_else(|| s.esc.get("invite"))
                    .map(|v| st(v, "amount"))
                    .filter(|a| !a.is_empty())
                    .or_else(|| {
                        s.state
                            .get("terms")
                            .and_then(|t| t.get("current"))
                            .map(|c| st(c, "amount"))
                    })
                    .unwrap_or_default();
                self.api("Start again", "/api/start", json!({ "peer": st(d, "peer"), "title": st(d, "title"), "amount": amount, "days": 30 }));
            }
            Act::Disputing(on) => {
                self.disputing = on;
                self.focus = on.then_some(Hit::Field("reason"));
            }
            Act::OpenDispute => {
                let Some(deal) = self.esc_deal(&s) else {
                    return;
                };
                let r = self.f("reason").trim().to_string();
                if r.is_empty() {
                    return self.bad("Say in a few words what went wrong.");
                }
                self.api(
                    "Open a dispute",
                    "/api/escrow/dispute",
                    json!({ "deal": deal, "reason": r }),
                );
                self.fields.remove("reason");
                self.disputing = false;
            }
            Act::Arm(id, yes) => {
                if self.armed == Some((id, yes)) {
                    self.act(Act::Confirm);
                } else {
                    self.armed = Some((id, yes));
                }
            }
            Act::Confirm => {
                if let Some((id, yes)) = self.armed.take() {
                    let _ = self.jobs.send(Job::Console(format!(
                        "{} {id}",
                        if yes { "y" } else { "n" }
                    )));
                    let mut p = lock(&self.sh.popup);
                    if *p == Some(id) {
                        *p = None;
                    }
                }
            }
            Act::CancelArm => {
                self.armed = None;
                *lock(&self.sh.popup) = None;
            }
            Act::Console(c) => {
                self.sh.say(&format!("> {c}"));
                let _ = self.jobs.send(Job::Console(c.into()));
            }
            Act::Cmd => {
                let c = self.f("cmd").trim().to_string();
                self.fields.remove("cmd");
                if c == "clear" {
                    lock(&self.sh.log).clear();
                } else if !c.is_empty() {
                    self.sh.say(&format!("> {c}"));
                    let _ = self.jobs.send(Job::Console(c));
                }
                self.log_back = 0;
            }
            Act::SelPending(i) => {
                self.pend_idx = i;
                self.armed = None;
            }
        }
    }

    /// Enter in a field submits its form.
    fn submit(&mut self, field: &str) {
        let a = match field {
            "nick" => Act::SaveNick,
            "seller" | "what" | "price" | "days" => Act::StartDeal,
            "msg" => Act::Send,
            "amount" | "pdays" => Act::OfferPrice,
            "reason" => Act::OpenDispute,
            "arbiter" | "coll" => Act::CreateSafe,
            "cmd" => Act::Cmd,
            _ => return,
        };
        self.act(a);
    }

    fn key(&mut self, k: KeyCode) {
        // while the approval box is open the keys are its own: y / n / Enter / Esc never land in a field behind it
        if self.popup().is_some() && matches!(self.focus, Some(Hit::Field(_))) {
            self.focus = None;
        }
        // typing into the focused field
        if let Some(Hit::Field(name)) = self.focus.clone() {
            match k {
                KeyCode::Char(c) => {
                    let e = self.fields.entry(name).or_default();
                    if e.chars().count() < 500 {
                        e.push(c);
                    }
                    return;
                }
                KeyCode::Backspace => {
                    self.fields.entry(name).or_default().pop();
                    return;
                }
                KeyCode::Enter => {
                    // a form sent: the focus leaves it (the chat and the command line keep it, to type on)
                    if name != "msg" {
                        self.focus = None;
                    }
                    return self.submit(name);
                }
                KeyCode::Esc => {
                    self.focus = None;
                    return;
                }
                _ => {}
            }
        }
        let waiting = self.popup().or_else(|| {
            if self.view == View::Approvals {
                self.sel_pending()
            } else {
                None
            }
        });
        match k {
            KeyCode::Tab | KeyCode::BackTab => {
                let mut order: Vec<Hit> = vec![];
                for (_, h) in &self.hits {
                    if !order.contains(h) {
                        order.push(h.clone());
                    }
                }
                if order.is_empty() {
                    return;
                }
                let i = self
                    .focus
                    .as_ref()
                    .and_then(|f| order.iter().position(|h| h == f));
                let n = order.len();
                let next = match (i, k == KeyCode::BackTab) {
                    (None, _) => 0,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                self.focus = Some(order[next].clone());
            }
            KeyCode::Enter => match self.focus.clone() {
                Some(Hit::Btn(a)) => self.act(a),
                _ if self.armed.is_some() => self.act(Act::Confirm),
                _ => {}
            },
            KeyCode::Esc => {
                if self.armed.is_some() {
                    self.armed = None;
                } else if self.popup().is_some() {
                    self.act(Act::CancelArm);
                }
                self.focus = None;
            }
            KeyCode::Char('y') | KeyCode::Char('n') => {
                if let Some(id) = waiting {
                    self.armed = Some((id, k == KeyCode::Char('y')));
                }
            }
            KeyCode::Char(':') | KeyCode::Char('/') => self.focus = Some(Hit::Field("cmd")),
            KeyCode::Char('1') => self.act(Act::Nav(View::Home)),
            KeyCode::Char('2') => self.act(Act::Nav(View::Deals)),
            KeyCode::Char('3') => self.act(Act::Nav(View::Approvals)),
            KeyCode::Char('4') => self.act(Act::Nav(View::Profile)),
            KeyCode::Up | KeyCode::Down => {
                let up = k == KeyCode::Up;
                match self.view {
                    View::Approvals => {
                        let n = arr(&self.d.pending_view(), None).len();
                        if n > 0 {
                            self.pend_idx = if up {
                                self.pend_idx.saturating_sub(1)
                            } else {
                                (self.pend_idx + 1).min(n - 1)
                            };
                            self.armed = None;
                        }
                    }
                    View::Deals => {
                        let ids: Vec<String> =
                            self.snap().deals.iter().map(|x| st(x, "deal")).collect();
                        if ids.is_empty() {
                            return;
                        }
                        let i = self
                            .deal
                            .as_ref()
                            .and_then(|d| ids.iter().position(|x| x == d));
                        let j = match i {
                            None => 0,
                            Some(i) if up => i.saturating_sub(1),
                            Some(i) => (i + 1).min(ids.len() - 1),
                        };
                        self.open_deal(ids[j].clone());
                        self.focus = None;
                    }
                    _ => {}
                }
            }
            KeyCode::PageUp => self.chat_back = self.chat_back.saturating_add(5),
            KeyCode::PageDown => self.chat_back = self.chat_back.saturating_sub(5),
            _ => {}
        }
    }

    fn click(&mut self, x: u16, y: u16) {
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(r, _)| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
            .map(|(_, h)| h.clone());
        match hit {
            Some(Hit::Field(n)) => self.focus = Some(Hit::Field(n)),
            Some(Hit::Btn(a)) => {
                self.focus = None;
                self.act(a);
            }
            None => self.focus = None,
        }
    }

    fn pending_sorted(&self) -> Vec<Value> {
        let mut items = arr(&self.d.pending_view(), None);
        items.sort_by_key(|x| std::cmp::Reverse(x.get("id").and_then(Value::as_u64).unwrap_or(0)));
        items
    }

    fn sel_pending(&self) -> Option<u64> {
        let id = self
            .pending_sorted()
            .get(self.pend_idx)?
            .get("id")?
            .as_u64()?;
        self.d.pending_text(id).filter(|t| t.2).map(|_| id)
    }

    // ------------------------------------------------------------------ drawing helpers

    fn card(&self, f: &mut Frame, r: Rect, title: &str) -> Rect {
        let b = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(LINE2))
            .style(Style::default().bg(BG1).fg(FG))
            .title(Span::styled(
                format!(" {title} "),
                Style::default().fg(FG).add_modifier(Modifier::BOLD),
            ));
        let inner = b.inner(r);
        f.render_widget(b, r);
        Rect {
            x: inner.x + 1,
            width: inner.width.saturating_sub(2),
            ..inner
        }
    }

    fn text(&self, f: &mut Frame, r: Rect, lines: Vec<Line<'static>>) {
        f.render_widget(
            Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .style(Style::default().bg(BG1).fg(FG2)),
            r,
        );
    }

    /// A button at (x, y); answers the x after it. `primary`: the page's white button.
    #[allow(clippy::too_many_arguments)]
    fn btn(
        &mut self,
        f: &mut Frame,
        x: u16,
        y: u16,
        clip: Rect,
        label: &str,
        a: Act,
        primary: bool,
    ) -> u16 {
        let w = label.chars().count() as u16 + 4;
        if y < clip.y || y >= clip.y + clip.height || x + w > clip.x + clip.width {
            return x;
        }
        let r = Rect::new(x, y, w, 1);
        let focused = self.focus == Some(Hit::Btn(a.clone()));
        let mut s = if primary {
            Style::default().bg(INV).fg(INK)
        } else {
            Style::default().bg(BG4).fg(FG)
        };
        s = s.add_modifier(Modifier::BOLD);
        if focused {
            s = s.add_modifier(Modifier::UNDERLINED | Modifier::REVERSED);
        }
        f.render_widget(Paragraph::new(format!("  {label}  ")).style(s), r);
        self.hits.push((r, Hit::Btn(a)));
        x + w + 1
    }

    /// A one-row input box.
    fn input(&mut self, f: &mut Frame, b: Rect, key: &'static str, ph: &str) {
        if b.width < 3 {
            return;
        }
        let focused = self.focus == Some(Hit::Field(key));
        let v = self.f(key);
        let w = b.width.saturating_sub(3) as usize;
        let line = if v.is_empty() && !focused {
            Line::from(Span::styled(format!(" {ph}"), Style::default().fg(FG4)))
        } else {
            let c: Vec<char> = v.chars().collect();
            let shown: String = c[c.len().saturating_sub(w)..].iter().collect();
            Line::from(format!(" {shown}{}", if focused { "▏" } else { "" }))
        };
        f.render_widget(
            Paragraph::new(line).style(Style::default().bg(if focused { BG4 } else { BG3 }).fg(FG)),
            b,
        );
        self.hits.push((b, Hit::Field(key)));
    }

    /// A labelled input: the label on the first row, the box on the second.
    fn field(&mut self, f: &mut Frame, r: Rect, key: &'static str, label: &str, ph: &str) {
        if r.height < 2 {
            return;
        }
        f.render_widget(
            Paragraph::new(label.to_string()).style(Style::default().bg(BG1).fg(FG3)),
            Rect { height: 1, ..r },
        );
        self.input(
            f,
            Rect {
                y: r.y + 1,
                height: 1,
                ..r
            },
            key,
            ph,
        );
    }

    // ------------------------------------------------------------------ screens

    fn draw(&mut self, f: &mut Frame) {
        self.hits.clear();
        let area = f.area();
        f.render_widget(Block::default().style(Style::default().bg(BG).fg(FG)), area);
        let cols = Layout::horizontal([Constraint::Length(24), Constraint::Min(40)]).split(area);
        let s = self.snap();
        self.rail(f, cols[0], &s);
        let rows = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(10),
            Constraint::Length(7),
            Constraint::Length(1),
        ])
        .split(cols[1]);
        self.notice_bar(f, rows[0]);
        let main = Rect {
            x: rows[1].x + 1,
            width: rows[1].width.saturating_sub(2),
            ..rows[1]
        };
        match self.view {
            View::Home => self.home(f, main, &s),
            View::Deals => self.deals(f, main, &s),
            View::Approvals => self.approvals(f, main),
            View::Profile => self.profile(f, main, &s),
        }
        self.log(f, rows[2]);
        // the command line
        let r = rows[3];
        f.render_widget(
            Paragraph::new(" >").style(Style::default().bg(BG).fg(FG3)),
            Rect { width: 3, ..r },
        );
        self.input(
            f,
            Rect {
                x: r.x + 3,
                width: r.width.saturating_sub(3),
                ..r
            },
            "cmd",
            "command: seed · net · passkey · pair · ask all|money · help   (press : to type)",
        );
        // a request that appeared by itself (a payout to co-sign, a step the safe started) opens the box too
        if self.popup().is_none() {
            let newest = arr(&self.d.pending_view(), None)
                .iter()
                .filter(|x| st(x, "state") == "waiting")
                .filter_map(|x| x.get("id").and_then(Value::as_u64))
                .max();
            if let Some(id) = newest.filter(|id| *id > self.seen) {
                *lock(&self.sh.popup) = Some(id);
            }
        }
        if let Some(id) = self.popup() {
            self.seen = self.seen.max(id);
        }
        // the approval box over everything
        if let Some(id) = self.popup() {
            self.approval_box(f, area, id);
        }
    }

    fn rail(&mut self, f: &mut Frame, r: Rect, s: &Snap) {
        f.render_widget(
            Block::default()
                .borders(Borders::RIGHT)
                .border_style(Style::default().fg(LINE2))
                .style(Style::default().bg(BG1)),
            r,
        );
        f.render_widget(
            Paragraph::new(Line::from(vec![
                Span::styled(" ◆ ", Style::default().fg(INV)),
                Span::styled(
                    "ZBOND",
                    Style::default().fg(FG).add_modifier(Modifier::BOLD),
                ),
            ]))
            .style(Style::default().bg(BG1)),
            Rect::new(r.x + 1, r.y + 1, r.width.saturating_sub(3), 1),
        );
        let waiting = arr(&self.d.pending_view(), None)
            .iter()
            .filter(|x| st(x, "state") == "waiting")
            .count();
        let items = [
            (View::Home, "⌂  Home", 0),
            (View::Deals, "⇄  My deals", 0),
            (View::Approvals, "✓  Approvals", waiting),
            (View::Profile, "☺  My profile", 0),
        ];
        for (i, (v, label, badge)) in items.into_iter().enumerate() {
            let row = Rect::new(
                r.x + 1,
                r.y + 3 + i as u16 * 2,
                r.width.saturating_sub(3),
                1,
            );
            let cur = self.view == v;
            let mut style = if cur {
                Style::default().bg(BG4).fg(FG).add_modifier(Modifier::BOLD)
            } else {
                Style::default().bg(BG1).fg(FG2)
            };
            if self.focus == Some(Hit::Btn(Act::Nav(v))) {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            let mut spans = vec![Span::raw(format!(" {label}"))];
            if badge > 0 {
                spans.push(Span::raw(" "));
                spans.push(Span::styled(
                    format!(" {badge} "),
                    Style::default()
                        .bg(INV)
                        .fg(INK)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            f.render_widget(Paragraph::new(Line::from(spans)).style(style), row);
            self.hits.push((row, Hit::Btn(Act::Nav(v))));
        }
        // the me-chip
        let nick = s
            .profile
            .get("profile")
            .map(|p| st(p, "nick"))
            .unwrap_or_default();
        let net = st(&s.wallet, "network");
        f.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    if nick.is_empty() {
                        " no name yet".into()
                    } else {
                        format!(" @{nick}")
                    },
                    Style::default().fg(FG).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    if net.is_empty() {
                        " ZBOND desktop".into()
                    } else {
                        format!(" Zcash {net}")
                    },
                    Style::default().fg(FG3),
                )),
            ])
            .style(Style::default().bg(BG1)),
            Rect::new(
                r.x + 1,
                r.y + r.height.saturating_sub(3),
                r.width.saturating_sub(3),
                2,
            ),
        );
    }

    fn notice_bar(&self, f: &mut Frame, r: Rect) {
        let (t, bad, at) = lock(&self.sh.notice).clone();
        let line = if t.is_empty() || at.elapsed() > Duration::from_secs(12) {
            Line::from(Span::styled(
                " trusted window — only this terminal approves",
                Style::default().fg(FG4),
            ))
        } else if bad {
            Line::from(Span::styled(
                format!(" ⚠ {t} "),
                Style::default()
                    .bg(INV)
                    .fg(INK)
                    .add_modifier(Modifier::BOLD),
            ))
        } else {
            Line::from(Span::styled(
                format!(" {t}"),
                Style::default().fg(FG).add_modifier(Modifier::BOLD),
            ))
        };
        f.render_widget(Paragraph::new(line).style(Style::default().bg(BG)), r);
    }

    fn log(&mut self, f: &mut Frame, r: Rect) {
        let b = Block::default()
            .borders(Borders::TOP)
            .border_style(Style::default().fg(LINE2))
            .title(Span::styled(" Log ", Style::default().fg(FG3)))
            .style(Style::default().bg(BG));
        let inner = b.inner(r);
        f.render_widget(b, r);
        let log = lock(&self.sh.log);
        let h = inner.height as usize;
        let back = self.log_back.min(log.len().saturating_sub(h));
        let end = log.len() - back;
        let lines: Vec<Line> = log[end.saturating_sub(h)..end]
            .iter()
            .map(|l| Line::from(Span::styled(format!(" {l}"), Style::default().fg(FG3))))
            .collect();
        drop(log);
        f.render_widget(Paragraph::new(lines), inner);
    }

    fn home(&mut self, f: &mut Frame, r: Rect, s: &Snap) {
        let nick = s
            .profile
            .get("profile")
            .map(|p| st(p, "nick"))
            .unwrap_or_default();
        f.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled(
                    if nick.is_empty() { "Welcome".into() } else { format!("Hi, @{nick}") },
                    Style::default().fg(FG).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    "Buy and sell safely: the money waits in a shared safe until the buyer gets what they paid for.",
                    Style::default().fg(FG3),
                )),
            ]),
            Rect { y: r.y + 1, height: 2, ..r },
        );
        let mut y = r.y + 4;
        let bottom = r.y + r.height;
        // asked to be the arbiter
        for c in s.cases.iter().take(2) {
            if y + 4 > bottom {
                break;
            }
            let link = st(c, "link");
            let title = format!(
                "Be the arbiter for {} and {}?",
                person(&c["buyer_nick"], &c["buyer"]),
                person(&c["seller_nick"], &c["seller"])
            );
            let inner = self.card(f, Rect::new(r.x, y, r.width, 4), &title);
            let x = self.btn(
                f,
                inner.x,
                inner.y,
                inner,
                "Accept",
                Act::CaseAccept(link.clone()),
                true,
            );
            let x = self.btn(
                f,
                x,
                inner.y,
                inner,
                "Decline",
                Act::CaseDecline(link),
                false,
            );
            let note = format!(
                "A deal of {} ZEC. You decide only if they disagree.",
                st(c, "amount")
            );
            f.render_widget(
                Paragraph::new(note).style(Style::default().bg(BG1).fg(FG3)),
                Rect::new(
                    x + 1,
                    inner.y,
                    (inner.x + inner.width).saturating_sub(x + 1),
                    1,
                ),
            );
            y += 4;
        }
        // private requests
        for inv in s.invitations.iter().take(2) {
            if y + 4 > bottom {
                break;
            }
            let deal = st(inv, "deal");
            let who = person(&inv["nick"], &inv["buyer"]);
            let inner = self.card(
                f,
                Rect::new(r.x, y, r.width, 4),
                &format!("{who} sent you a private request"),
            );
            let x = self.btn(
                f,
                inner.x,
                inner.y,
                inner,
                &format!("Open chat with {who}"),
                Act::InviteAccept(deal.clone()),
                true,
            );
            self.btn(
                f,
                x,
                inner.y,
                inner,
                "Not interested",
                Act::InviteDecline(deal),
                false,
            );
            y += 4;
        }
        if nick.is_empty() && y + 5 <= bottom {
            let inner = self.card(
                f,
                Rect::new(r.x, y, r.width, 5),
                "What should people call you?",
            );
            let w = inner.width.min(40);
            self.field(
                f,
                Rect {
                    width: w,
                    height: 2,
                    ..inner
                },
                "nick",
                "Your name",
                "your name, e.g. alice",
            );
            self.btn(
                f,
                inner.x + w + 2,
                inner.y + 1,
                inner,
                "Save name",
                Act::SaveNick,
                true,
            );
            y += 5;
        }
        if y + 9 > bottom {
            return;
        }
        // buy · money · selling
        let left = Rect::new(r.x, y, r.width * 3 / 5, 9);
        let right = Rect::new(
            r.x + left.width + 1,
            y,
            r.width.saturating_sub(left.width + 1),
            9,
        );
        let inner = self.card(f, left, "Buy something");
        let half = inner.width / 2;
        self.field(
            f,
            Rect::new(inner.x, inner.y, half.saturating_sub(1), 2),
            "seller",
            "Who are you buying from?",
            "their name",
        );
        self.field(
            f,
            Rect::new(inner.x + half + 1, inner.y, half.saturating_sub(1), 2),
            "what",
            "What is it?",
            "e.g. a used laptop",
        );
        self.field(
            f,
            Rect::new(inner.x, inner.y + 3, half.saturating_sub(1), 2),
            "price",
            "Price, ZEC",
            "1.5",
        );
        self.field(
            f,
            Rect::new(inner.x + half + 1, inner.y + 3, half.saturating_sub(1), 2),
            "days",
            "Days to deliver",
            "30",
        );
        self.btn(
            f,
            inner.x,
            inner.y + 6,
            inner,
            "Start deal",
            Act::StartDeal,
            true,
        );
        let inner = self.card(f, Rect { height: 5, ..right }, "My money");
        let bal = st(&s.wallet, "balance");
        let ua = st(&s.wallet, "ua_short");
        self.text(
            f,
            Rect { height: 2, ..inner },
            vec![
                Line::from(Span::styled(
                    if bal.is_empty() {
                        "Syncing…".into()
                    } else {
                        format!("{bal} ZEC")
                    },
                    Style::default().fg(FG).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    if ua.is_empty() {
                        String::new()
                    } else {
                        format!("Address {ua}")
                    },
                    Style::default().fg(FG3),
                )),
            ],
        );
        if st(&s.wallet, "network") != "main" {
            self.btn(
                f,
                inner.x,
                inner.y + 2,
                inner,
                "Get free test coins",
                Act::Faucet,
                false,
            );
        }
        let inner = self.card(
            f,
            Rect {
                y: right.y + 5,
                height: 4,
                ..right
            },
            "Selling something?",
        );
        self.text(
            f,
            inner,
            vec![Line::from(if nick.is_empty() {
                "Pick a name first: the buyer starts the deal with it.".to_string()
            } else {
                format!("Tell the buyer your name: @{nick}")
            })],
        );
        y += 10;
        // my deals
        if y + 3 > bottom || s.deals.is_empty() {
            return;
        }
        let n = s.deals.len().min((bottom - y - 2) as usize);
        let inner = self.card(f, Rect::new(r.x, y, r.width, n as u16 + 2), "My deals");
        for (i, d) in s.deals.iter().take(n).enumerate() {
            let row = Rect {
                y: inner.y + i as u16,
                height: 1,
                ..inner
            };
            let label = format!(
                "› {}  ·  {}  ·  {}",
                st(d, "title"),
                person(&d["peer_nick"], &d["peer"]),
                deal_status(d)
            );
            let a = Act::OpenDeal(st(d, "deal"));
            let focused = self.focus == Some(Hit::Btn(a.clone()));
            let mut style = Style::default().bg(BG1).fg(if focused { FG } else { FG2 });
            if focused {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            f.render_widget(Paragraph::new(label).style(style), row);
            self.hits.push((row, Hit::Btn(a)));
        }
    }

    fn deals(&mut self, f: &mut Frame, r: Rect, s: &Snap) {
        let cols = Layout::horizontal([Constraint::Length(34), Constraint::Min(30)]).split(r);
        // the list
        let inner = self.card(f, cols[0], "My deals");
        if s.deals.is_empty() {
            self.text(
                f,
                inner,
                vec![Line::from("No deals yet. Start one on Home.")],
            );
        }
        for (i, d) in s.deals.iter().enumerate() {
            let y = inner.y + i as u16 * 3;
            if y + 2 > inner.y + inner.height {
                break;
            }
            let id = st(d, "deal");
            let cur = self.deal.as_deref() == Some(id.as_str());
            let row = Rect::new(inner.x.saturating_sub(1), y, inner.width + 2, 2);
            f.render_widget(
                Paragraph::new(vec![
                    Line::from(Span::styled(
                        format!(" {}", st(d, "title")),
                        Style::default().fg(FG).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        format!(
                            " {} · {}",
                            person(&d["peer_nick"], &d["peer"]),
                            deal_status(d)
                        ),
                        Style::default().fg(FG3),
                    )),
                ])
                .style(Style::default().bg(if cur { BG4 } else { BG1 })),
                row,
            );
            self.hits.push((row, Hit::Btn(Act::OpenDeal(id))));
        }
        let r = Rect {
            x: cols[1].x + 1,
            width: cols[1].width.saturating_sub(1),
            ..cols[1]
        };
        let Some(deal) = self.deal.clone() else {
            let inner = self.card(f, r, "Chat");
            self.text(f, inner, vec![Line::from("Pick a deal on the left.")]);
            return;
        };
        let Some(d) = s.deals.iter().find(|x| st(x, "deal") == deal).cloned() else {
            return;
        };
        if s.sel.as_deref() != Some(deal.as_str()) {
            let inner = self.card(f, r, &st(&d, "title"));
            self.text(f, inner, vec![Line::from("Loading…")]);
            return;
        }
        let buyer = st(&d, "role") == "buyer";
        let who = person(&d["peer_nick"], &d["peer"]);
        // the arbiter's link chat: marked once joined; before that, the safe's invite names me as the arbiter
        let me = st(&s.profile, "id");
        let invite = s.esc.get("invite").cloned().unwrap_or(Value::Null);
        let link = d
            .get("link")
            .filter(|l| l.get("arbiter").and_then(Value::as_bool) == Some(true))
            .cloned()
            .or_else(|| {
                (!me.is_empty() && st(&invite, "arbiter") == me)
                    .then(|| json!({ "title": st(&invite, "title"), "arbiter": true }))
            });
        let steps = match &link {
            Some(_) => arb_steps(s),
            None => steps(&d, s, buyer, &who),
        };
        let cur = steps.iter().position(|x| !x.done);
        // the deal's progress (the page's DealProgress), then what to do now
        let ph = steps.len() as u16 + 5;
        let title = match &link {
            Some(l) => match st(l, "title") {
                t if t.is_empty() => "You are the arbiter of this safe".to_string(),
                t => format!("“{t}” · you are the arbiter"),
            },
            None => format!(
                "{} · with {who} · you are the {}",
                st(&d, "title"),
                if buyer { "buyer" } else { "seller" }
            ),
        };
        let inner = self.card(f, Rect { height: ph, ..r }, &title);
        for (i, x) in steps.iter().enumerate() {
            let is_cur = Some(i) == cur;
            let mark = if x.done {
                "✓"
            } else if is_cur {
                "●"
            } else {
                "○"
            };
            let ts = if is_cur {
                Style::default().fg(FG).add_modifier(Modifier::BOLD)
            } else if x.done {
                Style::default().fg(FG2)
            } else {
                Style::default().fg(FG4)
            };
            let line = Line::from(vec![
                Span::styled(format!("{mark} {:<32}", x.title), ts),
                Span::styled(
                    x.text.clone(),
                    Style::default().fg(if is_cur { FG2 } else { FG4 }),
                ),
            ]);
            f.render_widget(
                Paragraph::new(line).style(Style::default().bg(BG1)),
                Rect {
                    y: inner.y + i as u16,
                    height: 1,
                    ..inner
                },
            );
        }
        let ay = inner.y + steps.len() as u16 + 1;
        self.deal_actions(
            f,
            Rect {
                y: ay,
                height: 2,
                ..inner
            },
            s,
            buyer,
            cur.map(|i| steps[i].key),
        );
        // the chat
        let rest = Rect {
            y: r.y + ph,
            height: r.height.saturating_sub(ph),
            ..r
        };
        let parts = Layout::vertical([Constraint::Min(3), Constraint::Length(2)]).split(rest);
        let inner = self.card(f, parts[0], "Chat");
        self.chat_area = parts[0];
        let mut lines: Vec<Line> = vec![];
        for m in &s.msgs {
            let mine = tb(m, "mine");
            let kind = m.get("kind").and_then(Value::as_u64).unwrap_or(0);
            let t = st(m, "safe_text");
            let time = m
                .get("time")
                .and_then(Value::as_u64)
                .map(hhmm)
                .unwrap_or_default();
            if SYS_KINDS.contains(&kind) {
                // ZBOND's own notes, worded as the page's TermsMessage shows them
                let ty = m.get("typed").cloned().unwrap_or(Value::Null);
                let by = if mine { "You".to_string() } else { who.clone() };
                let note = match st(&ty, "type").as_str() {
                    "terms" => format!(
                        "{by} offered {} ZEC, delivery by {}{}",
                        st(&ty, "amount"),
                        st(&ty, "deadline_utc"),
                        if tb(&ty, "current") {
                            ""
                        } else {
                            " (replaced)"
                        }
                    ),
                    "accept" => format!("{by} accepted the price ({})", st(&ty, "fp")),
                    "invalid" => "a price note ZBOND could not read".to_string(),
                    _ => t.lines().next().unwrap_or("").to_string(),
                };
                lines.push(Line::from(Span::styled(
                    format!("  · {note}  {time}"),
                    Style::default().fg(FG3).add_modifier(Modifier::ITALIC),
                )));
                continue;
            }
            let name = if mine { "You".to_string() } else { who.clone() };
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{name}  "),
                    Style::default()
                        .fg(if mine { FG } else { FG2 })
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(time, Style::default().fg(FG4)),
            ]));
            for l in t.lines() {
                lines.push(Line::from(Span::styled(
                    format!("  {l}"),
                    Style::default().fg(if mine { FG } else { FG2 }),
                )));
            }
            if tb(m, "hidden") {
                lines.push(Line::from(Span::styled(
                    "  (part of it hidden: it could imitate ZBOND)",
                    Style::default().fg(FG4),
                )));
            }
        }
        if lines.is_empty() {
            lines.push(Line::from(Span::styled(
                "No messages yet. Say hello, then agree on the price.",
                Style::default().fg(FG3),
            )));
        }
        let h = inner.height as usize;
        let back = self.chat_back.min(lines.len().saturating_sub(h));
        let end = lines.len() - back;
        let shown: Vec<Line> = lines[end.saturating_sub(h)..end].to_vec();
        f.render_widget(Paragraph::new(shown).style(Style::default().bg(BG1)), inner);
        // the composer
        let c = parts[1];
        let w = c.width.saturating_sub(11);
        self.input(f, Rect::new(c.x, c.y + 1, w, 1), "msg", "Write a message…");
        self.btn(f, c.x + w + 1, c.y + 1, c, "Send", Act::Send, true);
    }

    /// Under the steps: what to do now and its button (the page's DealProgress + ChatPane's next action), and the
    /// safe's side options (dispute, refund, pay anyway) as in its safe card.
    fn deal_actions(&mut self, f: &mut Frame, r: Rect, s: &Snap, buyer: bool, cur: Option<&str>) {
        let e = &s.esc;
        let can = e.get("can").cloned().unwrap_or(Value::Null);
        let c = |k: &str| tb(&can, k);
        let mut x = r.x;
        let y = r.y + 1;
        let hint = |f: &mut Frame, t: &str| {
            f.render_widget(
                Paragraph::new(t.to_string()).style(Style::default().bg(BG1).fg(FG2)),
                Rect { height: 1, ..r },
            )
        };
        let terms = s.state.get("terms").cloned().unwrap_or(Value::Null);
        let current = terms.get("current").cloned().unwrap_or(Value::Null);
        let disputes = arr(e, Some("disputes"));
        let ruling = e.get("ruling").filter(|v| !v.is_null());
        if self.disputing {
            hint(
                f,
                "What went wrong? The arbiter reads this and the chat you show.",
            );
            let w = r.width.saturating_sub(32);
            self.input(
                f,
                Rect::new(x, y, w, 1),
                "reason",
                "e.g. the item never arrived",
            );
            x += w + 1;
            x = self.btn(f, x, y, r, "Open dispute", Act::OpenDispute, true);
            self.btn(f, x, y, r, "Cancel", Act::Disputing(false), false);
            return;
        }
        if cur == Some("price") {
            let me_acc = tb(&terms, "me_accepted");
            if !current.is_null() && !me_acc {
                let amt = st(&current, "amount");
                hint(
                    f,
                    &format!("Price on the table: {amt} ZEC. Accept it, or offer another one."),
                );
                x = self.btn(
                    f,
                    x,
                    y,
                    r,
                    &format!("Accept {amt} ZEC"),
                    Act::AcceptPrice(st(&current, "hash")),
                    true,
                );
            } else if me_acc {
                hint(
                    f,
                    "Waiting for the other side to accept your price. You can offer another one.",
                );
            } else {
                hint(f, "Offer a price: both of you accept the same price.");
            }
            self.input(f, Rect::new(x, y, 12, 1), "amount", "ZEC");
            x += 13;
            self.input(f, Rect::new(x, y, 8, 1), "pdays", "days");
            x += 9;
            self.btn(
                f,
                x,
                y,
                r,
                "Offer price",
                Act::OfferPrice,
                current.is_null(),
            );
            return;
        }
        if c("rule") && !self.cool("outcome") {
            hint(
                f,
                "You are the arbiter: read the chat they showed you, then decide.",
            );
            x = self.btn(
                f,
                x,
                y,
                r,
                "Seller gets the money",
                Act::Escrow("outcome".into(), json!({ "outcome": "release" })),
                false,
            );
            self.btn(
                f,
                x,
                y,
                r,
                "Buyer gets it back",
                Act::Escrow("outcome".into(), json!({ "outcome": "refund" })),
                false,
            );
            return;
        }
        if c("create") && !self.cool("create") {
            let warn = if self.f("coll").trim().is_empty() && buyer {
                " No seller guarantee: if the seller cheats, nothing of theirs compensates you."
            } else {
                ""
            };
            hint(
                f,
                &format!("Set up the safe: 2 of 3 keys move the money.{warn}"),
            );
            self.input(
                f,
                Rect::new(x, y, 24, 1),
                "arbiter",
                "arbiter (empty: by lot)",
            );
            x += 25;
            self.input(f, Rect::new(x, y, 20, 1), "coll", "guarantee, ZEC");
            x += 21;
            self.btn(f, x, y, r, "Set up the safe", Act::CreateSafe, true);
            return;
        }
        // the safe failed (e.g. its key setup was cut by a restart): say why, and offer a fresh deal as the page does
        let last_err = arr(e, Some("events"))
            .iter()
            .rev()
            .filter_map(|v| v.as_str().map(str::to_string))
            .find(|v| v.starts_with("error:"));
        if let Some(err) = last_err
            .filter(|_| ["SETUP", "FAILED"].contains(&st(e, "phase").as_str()) && !c("create"))
        {
            hint(f, err.trim_start_matches("error:").trim());
            if st(
                &s.deals
                    .iter()
                    .find(|x| Some(st(x, "deal")) == self.deal)
                    .cloned()
                    .unwrap_or(Value::Null),
                "role",
            ) == "buyer"
            {
                self.btn(
                    f,
                    x,
                    y,
                    r,
                    "Start again (a new deal, same seller and price)",
                    Act::StartAgain,
                    true,
                );
            }
            return;
        }
        // the one next step, in the page's order (ChatPane escAct)
        let req = e.get("request").cloned().unwrap_or(Value::Null);
        let seat = e.get("seat").and_then(Value::as_u64).unwrap_or(0);
        let sent = item_sent(&s.msgs);
        let amount = e.get("setup").map(|x| st(x, "amount")).unwrap_or_default();
        let esc = |p: &str, extra: Value| Act::Escrow(p.into(), extra);
        let next: Option<(String, Act)> = if c("confirm_setup") && !self.cool("confirm-setup") {
            Some(("Confirm the safe".into(), esc("confirm-setup", json!({}))))
        } else if c("join") && !self.cool("join") {
            Some(("Join the safe".into(), esc("join", json!({}))))
        } else if c("seal") && !self.cool("seal") {
            Some(("Seal the arbiter seat".into(), esc("seal", json!({}))))
        } else if c("deposit") && !self.cool("deposit") {
            Some((format!("Pay {amount} ZEC"), esc("deposit", json!({}))))
        } else if c("deposit_collateral") && !self.cool("deposit") {
            Some(("Pay the guarantee".into(), esc("deposit", json!({}))))
        } else if c("cosign") && !req.is_null() && !self.cool("cosign") {
            let o = st(&req, "outcome");
            let l = if seat == 2 && o == "release" {
                "Receive the money"
            } else if seat == 1 && o == "refund" {
                "Get my money back"
            } else {
                "Sign"
            };
            Some((
                l.into(),
                esc("cosign", json!({ "pczt_hash": st(&req, "pczt_hash") })),
            ))
        } else if c("disclose") && !tb(e, "shared") && !self.cool("disclose") {
            Some((
                "Show our chat to the arbiter".into(),
                esc("disclose", json!({})),
            ))
        } else if c("release") && disputes.is_empty() && sent && !self.cool("outcome") {
            Some((
                "I got it — pay the seller".into(),
                esc("outcome", json!({ "outcome": "release" })),
            ))
        } else {
            None
        };
        match &next {
            Some((l, a)) => {
                hint(
                    f,
                    match cur {
                        Some("paid") if buyer => "Pay into the safe. Nobody can take it out alone.",
                        Some("sent") if buyer => "Got the item? Then pay the seller.",
                        Some("ruled") => "Show the arbiter your chat: they decide from it.",
                        None => "Sign to move the money out of the safe.",
                        _ => "Your next step:",
                    },
                );
                x = self.btn(f, x, y, r, l, a.clone(), true);
            }
            None => {
                let res = ruling.map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| st(v, "outcome"))
                });
                let done = res
                    .or_else(|| e.get("result").map(|v| st(v, "outcome")))
                    .filter(|o| !o.is_empty());
                let t = match cur {
                    None => done.map(|o| outcome_done(&o)).unwrap_or("Deal completed."),
                    Some("safe") if tb(e, "error") && !tb(e, "phase") => {
                        "The safe is off: start ZBOND with --zcash-lightwalletd (see `net`)."
                    }
                    Some("safe") => "Waiting for the others to set up the safe…",
                    Some("paid") if buyer => {
                        "Payment sent, waiting for the Zcash network to confirm it…"
                    }
                    Some("paid") => "Waiting for the buyer to pay into the safe…",
                    Some("sent") if buyer => "Waiting for the seller to send the item.",
                    Some("sent") => "Sent it? Tell the buyer it is on its way.",
                    Some("ruled") => "The arbiter reads the chat you both show and decides.",
                    _ => "Waiting for the other side…",
                };
                hint(f, t);
            }
        }
        if !buyer && cur == Some("sent") && !sent {
            x = self.btn(
                f,
                x,
                y,
                r,
                "I’ve sent the item",
                Act::ItemSent,
                next.is_none(),
            );
        }
        if st(e, "phase") == "FUNDED" && ruling.is_none() {
            if c("dispute") && disputes.is_empty() {
                x = self.btn(f, x, y, r, "Open a dispute", Act::Disputing(true), false);
            }
            if c("agree_refund") && !self.cool("outcome") {
                x = self.btn(
                    f,
                    x,
                    y,
                    r,
                    "Agree to refund",
                    esc("outcome", json!({ "outcome": "refund" })),
                    false,
                );
            }
            if c("release") && !disputes.is_empty() && !self.cool("outcome") {
                self.btn(
                    f,
                    x,
                    y,
                    r,
                    "Pay the seller anyway",
                    esc("outcome", json!({ "outcome": "release" })),
                    false,
                );
            }
        }
    }

    fn approvals(&mut self, f: &mut Frame, r: Rect) {
        let items = self.pending_sorted();
        let cols = Layout::horizontal([Constraint::Length(44), Constraint::Min(30)]).split(r);
        let inner = self.card(f, cols[0], "Approvals");
        if items.is_empty() {
            self.text(f, inner, vec![Line::from("Nothing to approve. What you do in ZBOND that signs or moves money waits here.")]);
        }
        self.pend_idx = self.pend_idx.min(items.len().saturating_sub(1));
        for (i, x) in items.iter().enumerate() {
            let y = inner.y + i as u16;
            if y >= inner.y + inner.height {
                break;
            }
            let state = st(x, "state");
            let row = Rect::new(inner.x.saturating_sub(1), y, inner.width + 2, 1);
            let style = if i == self.pend_idx {
                Style::default().bg(BG4).fg(FG).add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .bg(BG1)
                    .fg(if state == "waiting" { FG } else { FG3 })
            };
            f.render_widget(
                Paragraph::new(format!(" #{} {:<8} {}", st(x, "id"), state, st(x, "what")))
                    .style(style),
                row,
            );
            self.hits.push((row, Hit::Btn(Act::SelPending(i))));
        }
        let Some(id) = items
            .get(self.pend_idx)
            .and_then(|x| x.get("id"))
            .and_then(Value::as_u64)
        else {
            return;
        };
        let rr = Rect {
            x: cols[1].x + 1,
            width: cols[1].width.saturating_sub(1),
            ..cols[1]
        };
        let inner = self.card(f, rr, &format!("Request #{id}"));
        self.approval_body(f, inner, id);
    }

    /// The request's full text, its check words and Approve / Decline (two steps).
    fn approval_body(&mut self, f: &mut Frame, inner: Rect, id: u64) {
        let Some((text, fp, waiting)) = self.d.pending_text(id) else {
            return;
        };
        let mut body: Vec<Line> = text.lines().map(|l| Line::from(l.to_string())).collect();
        body.push(Line::from(""));
        body.push(Line::from(vec![
            Span::styled("Check words  ", Style::default().fg(FG3)),
            Span::styled(fp, Style::default().fg(FG).add_modifier(Modifier::BOLD)),
        ]));
        body.push(Line::from(Span::styled(
            "The same words show in the ZBOND page: if they differ, decline.",
            Style::default().fg(FG4),
        )));
        f.render_widget(
            Paragraph::new(body)
                .wrap(Wrap { trim: false })
                .style(Style::default().bg(BG1).fg(FG)),
            Rect {
                height: inner.height.saturating_sub(2),
                ..inner
            },
        );
        if !waiting {
            return;
        }
        let y = inner.y + inner.height.saturating_sub(1);
        match self.armed {
            Some((a, yes)) if a == id => {
                let label = format!("Really {} #{id}", if yes { "approve" } else { "decline" });
                let x = self.btn(f, inner.x, y, inner, &label, Act::Confirm, true);
                let x = self.btn(f, x, y, inner, "Cancel", Act::CancelArm, false);
                f.render_widget(
                    Paragraph::new("click again or press Enter")
                        .style(Style::default().bg(BG1).fg(FG3)),
                    Rect::new(x, y, (inner.x + inner.width).saturating_sub(x), 1),
                );
            }
            _ => {
                let x = self.btn(
                    f,
                    inner.x,
                    y,
                    inner,
                    "Approve (y)",
                    Act::Arm(id, true),
                    true,
                );
                self.btn(f, x, y, inner, "Decline (n)", Act::Arm(id, false), false);
            }
        }
    }

    fn approval_box(&mut self, f: &mut Frame, area: Rect, id: u64) {
        // only the box answers clicks while it is open
        self.hits.clear();
        let w = area.width.saturating_sub(10).min(96);
        let h = area.height.saturating_sub(6).min(22);
        let r = Rect::new(
            area.x + (area.width - w) / 2,
            area.y + (area.height - h) / 2,
            w,
            h,
        );
        f.render_widget(Clear, r);
        let b = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Double)
            .border_style(Style::default().fg(LINE3))
            .style(Style::default().bg(BG1))
            .title(Span::styled(
                " Approve in this window ",
                Style::default().fg(FG).add_modifier(Modifier::BOLD),
            ));
        let inner = b.inner(r);
        f.render_widget(b, r);
        let inner = Rect {
            x: inner.x + 1,
            width: inner.width.saturating_sub(2),
            ..inner
        };
        self.approval_body(f, inner, id);
        if self.armed.is_none_or(|(a, _)| a != id) {
            let y = inner.y + inner.height.saturating_sub(1);
            self.btn(
                f,
                inner.x + inner.width.saturating_sub(10),
                y,
                inner,
                "Later",
                Act::CancelArm,
                false,
            );
        }
    }

    fn profile(&mut self, f: &mut Frame, r: Rect, s: &Snap) {
        let nick = s
            .profile
            .get("profile")
            .map(|p| st(p, "nick"))
            .unwrap_or_default();
        let id = st(&s.profile, "id");
        let net = match st(&s.wallet, "network") {
            n if n.is_empty() => "off (started without --zcash-lightwalletd)".to_string(),
            n => n,
        };
        let cols =
            Layout::horizontal([Constraint::Percentage(55), Constraint::Percentage(45)]).split(r);
        let l = cols[0];
        let inner = self.card(f, Rect { height: 8, ..l }, "My profile");
        self.text(
            f,
            Rect { height: 3, ..inner },
            vec![
                Line::from(Span::styled(
                    if nick.is_empty() {
                        "No name yet".into()
                    } else {
                        format!("@{nick}")
                    },
                    Style::default().fg(FG).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(format!("ID {id}"), Style::default().fg(FG3))),
            ],
        );
        let w = inner.width.min(36);
        self.field(
            f,
            Rect::new(inner.x, inner.y + 3, w, 2),
            "nick",
            "Change my name",
            "your name, e.g. alice",
        );
        self.btn(
            f,
            inner.x + w + 2,
            inner.y + 4,
            inner,
            "Save name",
            Act::SaveNick,
            true,
        );
        let inner = self.card(
            f,
            Rect {
                y: l.y + 8,
                height: 7,
                ..l
            },
            "My money",
        );
        let money = if st(&s.wallet, "ua").is_empty() {
            vec![Line::from(
                "No wallet here: the safe and payments need Zcash (see Network).",
            )]
        } else {
            vec![
                Line::from(Span::styled(
                    format!("{} ZEC", st(&s.wallet, "balance")),
                    Style::default().fg(FG).add_modifier(Modifier::BOLD),
                )),
                Line::from(Span::styled(
                    format!("Zcash {net} · my address"),
                    Style::default().fg(FG3),
                )),
                Line::from(Span::styled(st(&s.wallet, "ua"), Style::default().fg(FG2))),
            ]
        };
        self.text(f, Rect { height: 4, ..inner }, money);
        let inner = self.card(
            f,
            Rect {
                y: l.y + 15,
                height: 5,
                ..l
            },
            "Recovery key",
        );
        self.text(
            f,
            Rect { height: 1, ..inner },
            vec![Line::from(
                "Write it down on paper: it brings back your ID and money.",
            )],
        );
        self.btn(
            f,
            inner.x,
            inner.y + 2,
            inner,
            "Show recovery key",
            Act::Console("seed"),
            false,
        );
        let rr = Rect {
            x: cols[1].x + 1,
            width: cols[1].width.saturating_sub(1),
            ..cols[1]
        };
        let inner = self.card(f, Rect { height: 6, ..rr }, "Network");
        self.text(
            f,
            Rect { height: 2, ..inner },
            vec![Line::from(format!(
                "Zcash {net}. Switching takes a restart of ZBOND."
            ))],
        );
        let x = self.btn(
            f,
            inner.x,
            inner.y + 3,
            inner,
            "Show",
            Act::Console("net"),
            false,
        );
        self.btn(
            f,
            x,
            inner.y + 3,
            inner,
            "Use testnet",
            Act::Console("net test"),
            false,
        );
        let inner = self.card(
            f,
            Rect {
                y: rr.y + 6,
                height: 6,
                ..rr
            },
            "Passkey",
        );
        self.text(
            f,
            Rect { height: 2, ..inner },
            vec![Line::from("Approve in the browser with your fingerprint or security key: set it up from the page's profile.")],
        );
        let x = self.btn(
            f,
            inner.x,
            inner.y + 3,
            inner,
            "Status",
            Act::Console("passkey"),
            false,
        );
        self.btn(
            f,
            x,
            inner.y + 3,
            inner,
            "Turn off",
            Act::Console("passkey off"),
            false,
        );
        let inner = self.card(
            f,
            Rect {
                y: rr.y + 12,
                height: 5,
                ..rr
            },
            "Open in the browser",
        );
        self.text(
            f,
            Rect { height: 1, ..inner },
            vec![Line::from("A new one-time link to this app in a browser.")],
        );
        self.btn(
            f,
            inner.x,
            inner.y + 2,
            inner,
            "New link",
            Act::Console("pair"),
            false,
        );
    }
}

struct Step {
    key: &'static str,
    title: String,
    text: String,
    done: bool,
}

/// The deal's steps as the page's DealProgress builds them, from ZBOND's own state only.
fn steps(x: &Value, s: &Snap, buyer: bool, who: &str) -> Vec<Step> {
    let e = &s.esc;
    let ph = match st(e, "phase") {
        p if p.is_empty() => "NONE".to_string(),
        p => p,
    };
    let fin =
        ["RELEASED", "REFUNDED", "COMPENSATED"].contains(&ph.as_str()) || tb(x, "escrow_done");
    let disputes = !arr(e, Some("disputes")).is_empty() || tb(x, "dispute");
    let funded = tb(e, "funded") || ["FUNDED", "SIGNING"].contains(&ph.as_str()) || fin;
    let safe = funded || !["NONE", "SETUP", "FAILED"].contains(&ph.as_str());
    let terms = x.get("terms").cloned().unwrap_or(Value::Null);
    let price = e
        .get("setup")
        .map(|v| st(v, "amount"))
        .filter(|a| !a.is_empty())
        .or_else(|| {
            s.state
                .get("terms")
                .and_then(|t| t.get("current"))
                .map(|c| st(c, "amount"))
        })
        .unwrap_or_default();
    let title = st(x, "title");
    let q = if title.is_empty() {
        String::new()
    } else {
        format!(" “{title}”")
    };
    let agreed = tb(&terms, "both") || safe;
    let mut v = vec![
        Step {
            key: "started",
            title: "Deal started".into(),
            text: if buyer {
                format!("You asked {who} to sell{q}")
            } else {
                format!("{who} wants to buy{q}")
            },
            done: true,
        },
        Step {
            key: "price",
            title: if agreed {
                "Price agreed"
            } else {
                "Agree on the price"
            }
            .into(),
            text: if price.is_empty() || !agreed {
                "Both of you accept the same price in the chat".into()
            } else {
                format!("{price} ZEC, accepted by both of you")
            },
            done: agreed,
        },
        Step {
            key: "safe",
            title: if safe {
                "Safe set up"
            } else {
                "Set up the safe"
            }
            .into(),
            text: "Money in it moves only when 2 of 3 agree".into(),
            done: safe,
        },
        Step {
            key: "paid",
            title: match (funded, buyer) {
                (true, true) => "You paid into the safe",
                (true, false) => "The buyer paid into the safe",
                (false, true) => "You pay into the safe",
                (false, false) => "The buyer pays into the safe",
            }
            .into(),
            text: if funded {
                if price.is_empty() {
                    "The money is locked in the safe".into()
                } else {
                    format!("{price} ZEC is locked in the safe")
                }
            } else if tb(e, "paid_tx") {
                "Payment sent, waiting for the Zcash network to confirm it".into()
            } else {
                "Nothing is in the safe yet: 0 ZEC".into()
            },
            done: funded,
        },
    ];
    if !disputes {
        let sent = fin || item_sent(&s.msgs);
        v.push(Step {
            key: "sent",
            title: match (buyer, sent) {
                (true, true) => "The seller sent the item",
                (true, false) => "The seller sends the item",
                (false, true) => "You sent the item",
                (false, false) => "You send the item",
            }
            .into(),
            text: if buyer {
                "Got it? Then pay the seller"
            } else {
                "Tell the buyer in the chat when it is on its way"
            }
            .into(),
            done: sent,
        });
    } else {
        let ruling = e.get("ruling").filter(|r| !r.is_null());
        v.push(Step {
            key: "dispute",
            title: "Dispute opened".into(),
            text: "The money stays in the safe; an arbiter decides".into(),
            done: true,
        });
        v.push(Step {
            key: "ruled",
            title: if ruling.is_some() || fin {
                "Arbiter decided"
            } else {
                "The arbiter decides"
            }
            .into(),
            text: ruling
                .map(|r| {
                    outcome_text(
                        &r.as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| st(r, "outcome")),
                    )
                    .to_string()
                })
                .unwrap_or_else(|| "The arbiter reads the chat you both show and decides".into()),
            done: ruling.is_some() || fin,
        });
    }
    let res = e
        .get("result")
        .map(|r| st(r, "outcome"))
        .unwrap_or_default();
    v.push(Step {
        key: "done",
        title: if fin {
            "Deal completed"
        } else {
            "Deal completes"
        }
        .into(),
        text: if !res.is_empty() {
            outcome_done(&res).into()
        } else if ph == "RELEASED" {
            "The money went to the seller".into()
        } else if ph == "REFUNDED" {
            "The money went back to the buyer".into()
        } else {
            "The money leaves the safe".into()
        },
        done: fin,
    });
    v
}

fn deal_status(d: &Value) -> &'static str {
    let t = d.get("terms").cloned().unwrap_or(Value::Null);
    if tb(d, "escrow_done") {
        "completed"
    } else if tb(d, "dispute") {
        "dispute"
    } else if tb(&t, "both") {
        "price agreed"
    } else if tb(&t, "current") {
        "price offered"
    } else {
        "new"
    }
}

/// The arbiter's side of a safe (a link chat): asked, joined, paid in, a dispute, the ruling.
fn arb_steps(s: &Snap) -> Vec<Step> {
    let e = &s.esc;
    let ph = st(e, "phase");
    let fin = ["RELEASED", "REFUNDED", "COMPENSATED"].contains(&ph.as_str());
    let can = e.get("can").cloned().unwrap_or(Value::Null);
    let joined = !tb(&can, "join") && !["", "NONE"].contains(&ph.as_str());
    let funded = tb(e, "funded") || ["FUNDED", "SIGNING"].contains(&ph.as_str()) || fin;
    let disputes = !arr(e, Some("disputes")).is_empty();
    let ruling = e.get("ruling").filter(|r| !r.is_null());
    vec![
        Step {
            key: "asked",
            title: "Asked to be the arbiter".into(),
            text: "You decide only if they disagree".into(),
            done: true,
        },
        Step {
            key: "safe",
            title: if joined {
                "You joined the safe"
            } else {
                "Join the safe"
            }
            .into(),
            text: "Your key is one of the 3: money moves when 2 agree".into(),
            done: joined,
        },
        Step {
            key: "paid",
            title: if funded {
                "The buyer paid into the safe"
            } else {
                "The buyer pays into the safe"
            }
            .into(),
            text: "Nothing for you to do".into(),
            done: funded,
        },
        Step {
            key: "ruled",
            title: if ruling.is_some() || fin {
                "Decided"
            } else if disputes {
                "Decide the dispute"
            } else {
                "No dispute"
            }
            .into(),
            text: if disputes || ruling.is_some() {
                "Read the chat they show you, then decide".into()
            } else {
                "If they agree, the deal ends without you".into()
            },
            done: ruling.is_some() || fin || (funded && !disputes && !tb(&can, "rule")),
        },
    ]
}
