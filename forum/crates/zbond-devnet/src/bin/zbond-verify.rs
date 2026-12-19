//! `zbond-verify`: independent recomputation of the devnet (spec §10).
//!
//! zbond-verify (--node URL | --dir DIR) [--save DIR] [--html OUT.html] [--anchor-every N]
//!            [--zcash lightwalletd=URL --treasury-public FILE [--ca-file PEM]]   (real Zcash: own scan, A-9.1)

use std::path::PathBuf;

use zbond_devnet::cli::parse_args;
use zbond_devnet::node::ANCHOR_EVERY;
use zbond_devnet::verify::{render_html, render_text, verify};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let a = parse_args(&argv);
    let every: u64 = a
        .opt("anchor-every")
        .and_then(|v| v.parse().ok())
        .unwrap_or(ANCHOR_EVERY);
    let spec = match zbond_devnet::zcreal::RealSpec::from_flags(
        a.opt("zcash"),
        a.opt("treasury-public").or(a.opt("treasury-keys")),
        a.opt("ca-file"),
    ) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("zbond-verify: {e}");
            std::process::exit(2);
        }
    };
    let inputs = match (a.opt("node"), a.opt("dir")) {
        (Some(url), None) => zbond_devnet::fetch_inputs(url, every, spec.is_some()),
        (None, Some(dir)) => zbond_devnet::load_inputs_dir(&PathBuf::from(dir), every),
        _ => Err("usage: zbond-verify (--node URL | --dir DIR) [--save DIR] [--html OUT.html] [--anchor-every N]".into()),
    };
    let inputs = inputs.and_then(|mut i| {
        if let Some(s) = &spec {
            let g = zbond_gov_core::Genesis::from_cbor(&i.genesis)
                .map_err(|c| format!("genesis 0x{c:04X}"))?;
            i.real = Some(zbond_devnet::zcreal::open(s, &g)?);
        }
        Ok(i)
    });
    let inputs = match inputs {
        Ok(i) => i,
        Err(e) => {
            eprintln!("zbond-verify: {e}");
            std::process::exit(2);
        }
    };
    if let Some(dir) = a.opt("save") {
        if let Err(e) = zbond_devnet::save_inputs(&inputs, &PathBuf::from(dir)) {
            eprintln!("zbond-verify: save: {e}");
            std::process::exit(2);
        }
    }
    let r = verify(&inputs);
    print!("{}", render_text(&r));
    if let Some(out) = a.opt("html") {
        if let Err(e) = std::fs::write(out, render_html(&r)) {
            eprintln!("zbond-verify: {out}: {e}");
            std::process::exit(2);
        }
        println!("HTML report: {out}");
    }
    std::process::exit(if r.ok() { 0 } else { 1 });
}
