//! `zbondd [--home DIR] [--relay DIR] [--port 8787] [--node http://127.0.0.1:7650]` — FE-1 daemon. This console is the trusted window.
//! Without `--home`/`--relay`: `<platform data dir>/zbond/{home,relay}` (`zbond_chat::platform`, README "Install / platforms").

use std::io::BufRead;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use zbondd::http::{read_request, write_response, Response, READ_TIMEOUT};
use zbondd::{bind, cli, compute_ui_lock};

/// Connections handled at once; more are answered 503 (a slow node must not stall the chat, FE-1 §8b).
const MAX_CONNS: usize = 16;

fn main() {
    if std::env::args().any(|a| a == "--print-ui-lock") {
        print!("{}", compute_ui_lock());
        return;
    }
    let args: Vec<String> = std::env::args().collect();
    let (d, home) = match cli::build(&args) {
        Ok(x) => x,
        Err((code, e)) => {
            eprintln!("{e}");
            std::process::exit(code);
        }
    };
    let d = Arc::new(d);
    let port = d.port;
    let listener = match bind(port) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("zbondd: cannot listen on 127.0.0.1:{port}: {e}");
            std::process::exit(1);
        }
    };
    eprintln!("{}", cli::banner(&d, &home, &d.new_pairing()));

    let dc = Arc::clone(&d);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let line = match line {
                Ok(l) => l,
                // Not valid text (e.g. a stray byte or an unpaired surrogate on the Windows console): ignore the line
                // instead of closing the trusted window for the rest of the run.
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                    eprintln!("input ignored: not valid UTF-8 text");
                    continue;
                }
                Err(_) => break,
            };
            let Some(out) = cli::console(&dc, &line) else {
                continue;
            };
            eprintln!("{out}");
        }
        eprintln!("zbondd: trusted window input closed — pending actions can no longer be approved (restart zbondd)");
    });

    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(mut s) = stream else { continue };
        let _ = s.set_read_timeout(Some(READ_TIMEOUT));
        let _ = s.set_write_timeout(Some(READ_TIMEOUT));
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNS {
            active.fetch_sub(1, Ordering::SeqCst);
            let _ = write_response(&mut s, &Response::error(503, "busy"));
            continue;
        }
        let (d, active) = (Arc::clone(&d), Arc::clone(&active));
        // One thread per connection (bounded): a node proxy call waiting on its deadline does not block the chat API.
        std::thread::spawn(move || {
            let resp = match read_request(&mut s) {
                Ok(req) => d.handle(&req),
                Err(e) => Response::error(e.status(), "bad request"),
            };
            let _ = write_response(&mut s, &resp);
            active.fetch_sub(1, Ordering::SeqCst);
        });
    }
}
