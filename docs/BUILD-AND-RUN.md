# Build, test and run ZBOND

All commands run from `forum/` unless they say otherwise. Checked on Debian 13 and Ubuntu 24.04, x86_64.

## 1. Tools

```bash
sudo apt install -y build-essential git curl pkg-config python3 python3-pip ca-certificates
curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash - && sudo apt install -y nodejs   # Node 20+
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y && . "$HOME/.cargo/env"
rustup target add wasm32-wasip1
pip install --user --break-system-packages ziglang     # the web build compiles secp256k1-sys with zig
```

Browser tests also need Playwright with Chromium (`npx playwright install chromium`).

## 2. Build

```bash
git clone https://github.com/c00lca75/zbond.git && cd zbond/forum

cargo build --release -p zbondd --features zcash          # the app daemon (desktop)
cargo build --release -p zbond-devnet --features testnet  # zbond-node, zbond, zbond-signer, zbond-verify
cargo build --release -p zbond-webgate -p zbond-testnet     # the gateway, the Zcash command line

web/build.sh                                            # the web app → web/dist (WebAssembly engine + UI + secure window)
```

`web/build.sh` stops if the UI bundle in `crates/zbondd/ui/` does not match `ui.lock`. After you change the UI:

```bash
(cd crates/zbondd/ui-src && npm ci && npm run build)
cargo build -p zbondd && ./target/debug/zbondd --print-ui-lock > /tmp/ui.lock && mv /tmp/ui.lock crates/zbondd/ui/ui.lock
web/build.sh
```

The web build is reproducible: it builds through the fixed path `/tmp/zbond-web-build/repo` (a symlink), so do not run
two web builds at the same time on one machine.

## 3. Tests

| Command | What it checks | Expected |
|---|---|---|
| `./check.sh` | formatting, clippy `-D warnings`, all Rust tests (all features), gateway limit, relay namespace and proxy scripts, UI unit tests, Python reference models of the test vectors | `PASS` lines, exit 0 (`QUICK=1` skips clippy) |
| `cargo test -p zbond-webgate` | the gateway: sealed blobs, the journal, mirroring, the relay namespace | `test result: ok` |
| `web/tests/relay-namespace.sh` | the relay over HTTP is the blob folder `b/` only: the proof of concept of a 19 Dec 2026 report (files at the relay root, folders, a rename over a file) is `404`, and `b/` answers as before | `NAMESPACE OK` |
| `cargo test -p zbondd -p zbond-deal-chat -p zbond-gov-core` | the app, the chat protocol, the chain rules | `test result: ok` |
| `cargo test -p zbond-devnet --features testnet` | chain, sealed escrow, lottery, stakes, censorship proofs | `test result: ok` |
| `DISPUTE=1 web/tests/walk.sh DIR` | three browsers (buyer, seller, arbiter) on a local regtest: chat, safe, dispute, lottery, refund | `WALK OK` |
| `MALLORY=active DISPUTE=1 web/tests/walk.sh DIR` | the same, through an attacker that watches and tampers | `HARM: none`, `LEAK checks: none` in `DIR/mallory.txt` |
| `regtest/demo-escrow.sh DIR` | every escrow path on a local regtest, with the refused attempts | a summary of txids |
| `NET=test FUNDER_WALLET=… DISPUTE=1 web/tests/walk.sh DIR` | the same browser story on the public testnet (needs a wallet with TAZ) | `WALK OK` |

The regtest scripts need Zebra, lightwalletd and zingo-cli: `regtest/build.sh PREFIX` builds them once, then
`export ZBOND_REGTEST_BIN=PREFIX/bin` (see `regtest/README.md`).

Read a real escrow transaction from the public testnet (no Zcash node needed):

```bash
cargo run -q --release -p zbond-testnet -- tx --txid 59a99f33964597b070c5d6ce2dade0ca07563b65c36ac70d2cd50be95c1475b8
```

The output ends with `verdict  fully shielded: no address, amount, party or escrow is visible on chain`.

## 4. Run on your computer

```bash
deploy/local-up.sh
```

This starts the web app on `http://localhost:8790`, the gateway, the forum chain node and three validators, all on the
public Zcash testnet, in this terminal (Ctrl-C stops everything). On the first run it asks for the arbiter keys of
three accounts: create them in the browser, then Profile → **Copy my arbiter keys**. Press Enter to use demo arbiters
instead. Data goes to `~/.zbond-local`. `CHAIN=0` runs the web app only. `LISTEN=127.0.0.1` keeps it to this computer.

Free test coins: the Valar faucet https://faucet.testnet.valargroup.dev/ (0.125 TAZ a day) to the `utest1…` address in
Profile → Wallet. Use `localhost`, not `127.0.0.1`: passkeys need a host name.

The desktop app without a browser:

```bash
target/release/zbondd --home ~/zbond-home --relay ~/zbond-relay --zcash-lightwalletd https://testnet.zec.rocks:443 --zcash-network test
```

It prints a one-time link to its UI, and in a terminal its window **is the whole app too**: the page's screens and words
(Home, My deals, Approvals, My profile) in the page's monochrome look, clickable with the mouse or driven with the keys
(Tab moves, Enter presses, `1`–`4` switch screens, `:` types a console command, Ctrl-C quits). A whole deal runs there:
set a name, start a deal or open a private request, agree the price, chat, set up the safe, pay into it, say the item is
sent, pay the seller, or open a dispute / agree to a refund; an arbiter accepts a case and decides it. It calls the page's
own API in-process, so the browser page and the terminal show the same deal. Anything that signs or moves money opens
the approval box with its full text and check words: a click (or `y` / `n`) arms it, a second click (or Enter)
confirms it. `--plain`, or a stdin that is not a terminal, gives the line console (`y <id>`), which scripts and the
tests use.
The USD → ZEC price helper gets its rate from `zbondd` (polled every 5 minutes; `--tor` / `--proxy` apply;
`--price-url URL` for another source such as a gateway's `/rate.json`; `--no-price-feed` to turn it off).
In the desktop window: `seed` shows the 64-character recovery key (restore with `zbond-chat --home DIR init --seed KEY`
or on the web), `net test` / `net main real-zec` choose the network for the next start (saved in `network.json` in the
home; without `--zcash-lightwalletd` zbondd then uses `testnet.zec.rocks` / `zec.rocks`). `--faucet-url https://zbond.cc`
turns on the "free test coins" button through that gateway.

## 5. Deploy a server (how zbond.cc runs)

On a fresh Ubuntu 24.04 / Debian 13 server with a domain name pointing to it and ports 80/443 open:

```bash
sudo apt-get install -y git && git clone https://github.com/c00lca75/zbond ~/zbond
sudo DOMAIN=example.org ~/zbond/forum/deploy/web-testnet/bootstrap.sh
```

`bootstrap.sh` installs the tools, builds the package (`deploy/web-testnet/package.sh`), installs it (`install.sh`:
Caddy with HTTPS, systemd units), and runs `chain-init.sh`, which asks for three arbiter key files and starts the forum
chain. Services:

| Unit | Listens | Role |
|---|---|---|
| `caddy` | :80, :443 | TLS; `/main/lwd/*` → 8791, everything else → 8790 |
| `zbond-webgate` | 127.0.0.1:8790 | web app, relay, `/node` (→ 7691), testnet lightwalletd |
| `zbond-webgate-main` | 127.0.0.1:8791 | mainnet lightwalletd only, for accounts switched to mainnet |
| `zbond-node` | 127.0.0.1:7691 | forum chain node: a block within 3 s when there is something to include, an empty one at most once a minute; Zcash anchors |
| `zbond-validators` | — | the three validators' loop (`zbond escrow auto`) |

Update: `cd ~/zbond && git pull && sudo forum/deploy/web-testnet/bootstrap.sh`; the chain is kept. More detail (mirrors,
Tor, onion address, faucet, operating notes): [`forum/deploy/web-testnet/README.md`](../forum/deploy/web-testnet/README.md).

Check a deployed site against a commit: `web/build.sh && web/verify-release.sh https://example.org`, which prints
`RELEASE VERIFIED`.
