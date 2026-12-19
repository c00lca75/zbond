//! `zbond-chat` — deal messenger demo CLI over DC-1. Logic lives in the library (shared with `zbondd`).

use std::path::PathBuf;
use std::process::exit;

use zbond_chat::{
    hex32, init, mock_dispute_open, random32, render, role_name, short, AnchorPolicy, Event, Home,
    KIND_TEXT, R,
};
use zbond_deal_chat::DcError;

fn usage() -> ! {
    eprintln!(
        "zbond-chat [--home DIR] [--relay DIR] <command>
  (default: <data dir>/zbond/home and <data dir>/zbond/relay; see the zbondd README, \"Install / platforms\")

  init [--seed HEX32]                      create identity, publish signed KEM address
  whoami                                   print my ID
  deal-new                                 print a fresh random deal id (demo; in product: deal_id32 of EP-1)
  deal-add --deal HEX --role buyer|seller --peer ID [--title TEXT]
  deals                                    list deals and session state
  open --deal HEX                          buyer: open the PQ session with the seller
  send --deal HEX [--kind N] TEXT...       send a message
  sync                                     fetch handshakes, messages, anchors from the relay
  log --deal HEX                           show the conversation
  anchor --deal HEX                        propose a TranscriptAnchor (peer co-signs on sync)
  dispute-open --deal HEX --juror ID       MOCK chain: finalize DisputeOpen with a one-juror panel
  disclose --deal HEX --juror ID           after the dispute: disclose the transcript to the juror
  juror --deal HEX --buyer ID --seller ID  juror: open all disclosures for me, verify, merge, print"
    );
    exit(2)
}

struct Args {
    home: PathBuf,
    relay: PathBuf,
    cmd: String,
    rest: Vec<String>,
}

fn parse_args() -> Args {
    let mut it = std::env::args().skip(1);
    let (mut home, mut relay, mut cmd, mut rest) = (None, None, None, vec![]);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--home" if cmd.is_none() => home = it.next(),
            "--relay" if cmd.is_none() => relay = it.next(),
            _ if cmd.is_none() => cmd = Some(a),
            _ => rest.push(a),
        }
    }
    // --home/--relay, then ZKF_CHAT_HOME/ZKF_CHAT_RELAY, then the platform data dir (`zbond_chat::platform`).
    let pick = |flag: Option<String>, var: &str, sub: &str| -> Option<PathBuf> {
        flag.map(PathBuf::from)
            .or_else(|| std::env::var_os(var).map(PathBuf::from))
            .or_else(|| zbond_chat::platform::default_data_dir().map(|d| d.join(sub)))
    };
    let home = pick(home, "ZKF_CHAT_HOME", "home");
    let relay = pick(relay, "ZKF_CHAT_RELAY", "relay");
    match (home, relay, cmd) {
        (Some(home), Some(relay), Some(cmd)) => Args {
            home,
            relay,
            cmd,
            rest,
        },
        _ => usage(),
    }
}

fn opt(rest: &[String], name: &str) -> Option<String> {
    rest.iter()
        .position(|a| a == name)
        .and_then(|i| rest.get(i + 1).cloned())
}

fn req_opt(rest: &[String], name: &str) -> R<String> {
    opt(rest, name).ok_or_else(|| format!("missing {name}"))
}

fn positional(rest: &[String]) -> Vec<String> {
    let mut out = vec![];
    let mut skip = false;
    for a in rest {
        if skip {
            skip = false;
        } else if a.starts_with("--") {
            skip = true;
        } else {
            out.push(a.clone());
        }
    }
    out
}

fn at(e: &DcError) -> String {
    match (e.party, e.index) {
        (Some(p), Some(i)) => format!(" ({} #{})", role_name(p), i),
        _ => String::new(),
    }
}

fn print_event(e: &Event) {
    match e {
        Event::SessionOpened { deal } => println!("[{}] session opened by the buyer", short(deal)),
        Event::HandshakeWaiting { name } => {
            println!(
                "handshake {} for an unknown deal or buyer — run deal-add, then sync again",
                short(name)
            )
        }
        Event::HandshakeRejected { name, code } => {
            println!("handshake {} rejected: {code}", short(name))
        }
        Event::Message {
            deal, d, i, text, ..
        } => println!("[{}] {} #{}: {}", short(deal), role_name(*d), i, text),
        Event::Dropped { deal, i, code } => println!(
            "[{}] WARNING: buffered message #{i} dropped: {code}",
            short(deal)
        ),
        Event::Rejected { deal, code } => {
            println!(
                "[{}] WARNING: message rejected: {code} — the peer may be lying about history",
                short(deal)
            )
        }
        Event::AnchorAccepted { deal, k, n0, n1 } => {
            println!(
                "[{}] anchor #{k} accepted: buyer {n0} / seller {n1} messages covered",
                short(deal)
            )
        }
        Event::AnchorCosigned { deal, k, n0, n1 } => {
            println!(
                "[{}] anchor #{k} co-signed: buyer {n0} / seller {n1} messages",
                short(deal)
            )
        }
        Event::AnchorProposed { deal, k, n0, n1 } => {
            println!(
                "[{}] anchor #{k} proposed by the peer: buyer {n0} / seller {n1}",
                short(deal)
            )
        }
        Event::AnchorRejected { deal, code } => {
            println!(
                "[{}] anchor rejected: {code} (copies differ — check the conversation)",
                short(deal)
            )
        }
    }
}

fn run(a: &Args) -> R<()> {
    match a.cmd.as_str() {
        "init" => {
            let seed = opt(&a.rest, "--seed").map(|s| hex32(&s)).transpose()?;
            println!("{}", hex::encode(init(&a.home, &a.relay, seed)?));
            return Ok(());
        }
        "dispute-open" => {
            let deal = hex32(&req_opt(&a.rest, "--deal")?)?;
            let juror = hex32(&req_opt(&a.rest, "--juror")?)?;
            mock_dispute_open(&a.relay, &deal, &juror)?;
            println!(
                "MOCK chain: DisputeOpen finalized, panel = [{}]",
                short(&hex::encode(juror))
            );
            return Ok(());
        }
        "deal-new" => {
            println!("{}", hex::encode(random32()));
            return Ok(());
        }
        _ => {}
    }
    let h = Home::load(&a.home, &a.relay)?;
    let rest = &a.rest;
    match a.cmd.as_str() {
        "whoami" => println!("{}", hex::encode(h.me.id())),
        "deal-add" => h.add_deal(
            &hex32(&req_opt(rest, "--deal")?)?,
            &req_opt(rest, "--role")?,
            &hex32(&req_opt(rest, "--peer")?)?,
            &opt(rest, "--title").unwrap_or_default(),
        )?,
        "deals" => {
            for d in h.deals() {
                let st = match h.session(&d.deal) {
                    Ok(Some(s)) => format!("{} / {} messages", s.counts().0, s.counts().1),
                    _ => "no session".into(),
                };
                println!(
                    "{} {} peer {} {} — {}",
                    d.deal,
                    d.role,
                    short(&d.peer),
                    d.title,
                    st
                );
            }
        }
        "open" => {
            let n = h.open(&h.deal(&req_opt(rest, "--deal")?)?)?;
            println!("session opened ({n} byte handshake sent to the relay)");
        }
        "send" => {
            let deal = h.deal(&req_opt(rest, "--deal")?)?;
            let kind = opt(rest, "--kind")
                .map(|k| k.parse::<u64>().map_err(|e| e.to_string()))
                .transpose()?
                .unwrap_or(KIND_TEXT);
            let text = positional(rest).join(" ");
            // А-78: a wallet's keys never go into a deal chat
            if let Some(what) = zbond_chat::secrets::secret_in(&text).filter(|_| kind == KIND_TEXT)
            {
                return Err(zbond_chat::secrets::refusal(what));
            }
            h.send(&deal.deal, kind, text.as_bytes())?;
            println!("sent");
        }
        "sync" => h
            .sync(AnchorPolicy::AutoCosign)?
            .iter()
            .for_each(print_event),
        "log" => {
            let deal = h.deal(&req_opt(rest, "--deal")?)?;
            println!(
                "deal {} ({}) — I am the {}",
                deal.deal, deal.title, deal.role
            );
            for l in h.log(&deal.deal) {
                let who = if l.d == deal.my_role() {
                    "me"
                } else {
                    role_name(l.d)
                };
                println!("  {:>6} #{:<3} {}", who, l.i, l.text);
            }
            if let Some(s) = h.session(&deal.deal)? {
                let (n0, n1) = s.counts();
                match s.last_anchor() {
                    Some(a) => println!(
                        "  anchor #{}: buyer {}/{} seller {}/{} messages covered",
                        a.k, a.n0, n0, a.n1, n1
                    ),
                    None => println!("  no anchor yet ({n0} buyer / {n1} seller messages)"),
                }
            }
        }
        "anchor" => {
            h.anchor(&h.deal(&req_opt(rest, "--deal")?)?.deal)?;
            println!("anchor proposed; the peer co-signs on its next sync");
        }
        "disclose" => {
            let deal = h.deal(&req_opt(rest, "--deal")?)?;
            let juror = hex32(&req_opt(rest, "--juror")?)?;
            let (n0, n1, len) = h.disclose(&deal.deal, &juror)?;
            println!(
                "disclosed {n0} buyer + {n1} seller messages to juror {} ({len} bytes)",
                short(&hex::encode(juror))
            );
        }
        "juror" => {
            let deal = hex32(&req_opt(rest, "--deal")?)?;
            let parties = [
                hex32(&req_opt(rest, "--buyer")?)?,
                hex32(&req_opt(rest, "--seller")?)?,
            ];
            let rep = h.juror(&deal, parties)?;
            for (name, by, n0, n1) in &rep.opened {
                println!(
                    "disclosure {} by the {}: {n0} buyer / {n1} seller messages, verified",
                    short(name),
                    role_name(*by)
                );
            }
            for (name, e) in &rep.rejected {
                println!("disclosure {} REJECTED: {}{}", short(name), e.name(), at(e));
            }
            if let Some(e) = &rep.equivocation {
                println!(
                    "EQUIVOCATION: the {} signed two versions of its message{} — evidence against it",
                    role_name(e.party.unwrap_or(0)),
                    at(e)
                );
                return Ok(());
            }
            let t = rep.merged.expect("merged");
            println!("verified transcript of deal {}:", short(&hex::encode(deal)));
            let mut all: Vec<_> = t.messages.iter().flatten().collect();
            all.sort_by_key(|m| (m.time, m.d, m.i));
            for m in all {
                let mark = if t.before_anchor(m.d, m.i) {
                    "anchored"
                } else {
                    "after last anchor"
                };
                println!(
                    "  {:>6} #{:<3} [{}] {}",
                    role_name(m.d),
                    m.i,
                    mark,
                    render(m.kind, &m.body)
                );
            }
            match &t.anchor {
                Some(a) => println!(
                    "  anchor #{} signed by both parties covers buyer {} / seller {} messages",
                    a.k, a.n0, a.n1
                ),
                None => println!("  no anchor: completeness rests on the acks only"),
            }
        }
        _ => usage(),
    }
    Ok(())
}

fn main() {
    let a = parse_args();
    if let Err(e) = run(&a) {
        eprintln!("error: {e}");
        exit(1);
    }
}
