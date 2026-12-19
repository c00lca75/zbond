//! `zbond`: demo CLI. See `zbond_devnet::cli::USAGE`.

use std::path::PathBuf;
use std::time::Duration;

use zbond_devnet::cli::{self, USAGE};
use zbond_devnet::client::HttpApi;

fn main() {
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    let mut take = |k: &str, default: &str| -> String {
        match argv.iter().position(|a| a == k) {
            Some(i) if i + 1 < argv.len() => {
                let v = argv.remove(i + 1);
                argv.remove(i);
                v
            }
            _ => default.to_string(),
        }
    };
    let demo = PathBuf::from(take(
        "--demo",
        &std::env::var("ZBOND_DEMO").unwrap_or_else(|_| "zbond-demo".into()),
    ));
    let url = take(
        "--node",
        &std::env::var("ZBOND_NODE").unwrap_or_else(|_| "http://127.0.0.1:7650".into()),
    );
    if argv.is_empty() || argv[0] == "help" || argv[0] == "--help" {
        print!("{USAGE}");
        return;
    }
    let api = HttpApi {
        url,
        poll: Duration::from_millis(100),
    };
    match cli::run(&api, &demo, &argv) {
        Ok(out) => print!("{out}"),
        Err(e) => {
            eprintln!("zbond: {e}");
            std::process::exit(1);
        }
    }
}
