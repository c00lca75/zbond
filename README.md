# ZBOND — private person-to-person deals on Zcash

**Zcash Build Weekend 2026 · Primary challenge: I. Payments, Finance & Commerce**

ZBOND is an escrow for deals between two people who do not trust each other. The buyer's ZEC waits in a shielded
Zcash safe (a FROST 2-of-3 key) until the buyer gets what they paid for. If they disagree, an arbiter is drawn by lot
from a future Zcash block hash, and only then receives the key share it needs. While a deal goes well, no arbiter ever
learns that it exists.

| | |
|---|---|
| Live app | https://zbond.cc (public Zcash **testnet**, free test coins) |
| Repository | https://github.com/c00lca75/zbond |
| Submitted version | the full commit hash given in the submission form (`git rev-parse HEAD`), tagged `build-weekend-2026` |
| Demo video (≤ 3 min) | _link to the Telegram message in https://t.me/zcashkz/595 — added after posting_ |
| Network | Zcash **testnet** (TAZ). The wallet also works on mainnet; deals on mainnet are refused (see §7) |
| License | MIT; the crates marked `MIT OR Apache-2.0` may be used under either ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)) |

## 1. Team

| Name | Role |
|---|---|
| Nikita (GitHub `c00lca75`) | idea, design, part of the implementation, deployment of zbond.cc |
| Сахал | QA and testing: end-to-end deals on the public testnet (web and terminal app), bug reports, UI and UX checks; demo video and presentation; submission and community post |

## 2. Project Description

**What problem does it solve?** Two strangers want to trade (a used laptop, a freelance job, a domain) and pay in
ZEC. Whoever moves first takes the risk: the buyer may never get the goods, the seller may never get paid. The usual
answer is a custodial middleman, who sees the whole deal, can run away with the money, and becomes a log of who
trades with whom. Plain 2-of-3 multisig escrow fixes custody, but the arbiter still knows about every deal from day
one and can collude with either side at any time.

**Who is it for?** People who sell and buy from each other online and want to pay privately: marketplace and forum
traders, freelancers and their clients, small sellers who take ZEC.

**How does it work?** (details: [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md))

1. **Choose what to buy and its price.** On Home → "Buy something" the buyer names the seller (`@nickname`), the
   item, and the price. The price is in ZEC; the buyer may type it in **USD** instead and get the ZEC amount from the
   rate (privacy of the rate lookup: §3).
2. **Agree in a private chat.** ZBOND opens a post-quantum encrypted chat with the seller. The terms (amount,
   item, deadline) are a signed message; the seller accepts them, and their hash binds everything that follows.
3. **Payment request.** "Pay safely" builds the safe: a fresh FROST 2-of-3 shielded address, made by buyer and seller
   together (the arbiter seat is sealed to the forum chain's validators). Each app checks the safe's address itself.
   The safe address plus the agreed amount is the payment request; the buyer's in-browser wallet pays it after one
   approval in the secure window. To fund that wallet, the app shows a `zcash:` (ZIP 321) QR code.
4. **Payment detection.** Both apps scan Zcash (through lightwalletd) and see the note arrive in the safe; the deal
   moves to **Funded** for both, with the txid. Nobody else can see that a payment happened.
5. **Release or refund.** When the goods arrive, buyer and seller sign the payout together. If they disagree, either
   one opens a dispute: an arbiter is drawn by lot from a future Zcash block hash, receives seat 3, reads the chat the
   parties disclose, and co-signs a refund or a release. A wrong ruling can be appealed by a secret vote of members.

Category I minimum demo, step by step: **select product** = step 1 (item and seller); **compute ZEC price** = step 1
(USD → ZEC); **generate payment request** = step 3 (the safe's address and the signed amount); **detect payment** =
step 4 (the safe shows Funded from each party's own Zcash scan).

### What works today

Each line below runs on https://zbond.cc or in the scripts named in [docs/BUILD-AND-RUN.md](docs/BUILD-AND-RUN.md).

| Feature | State |
|---|---|
| Account in the browser: password, passkey (fingerprint/face/PIN), 64-character recovery key, "use another account" | works |
| Opening an account shows each step with its time (engine load, Argon2id, decrypt, start) | works |
| Private deal chat: post-quantum handshake (ML-KEM-1024 + X25519), signed envelopes (Ed25519 + ML-DSA-87) | works |
| Buy flow: price offer → accept → "Pay safely" sets up the safe and pays it with one approval | works (testnet) |
| **USD → ZEC price helper** on "Buy something" and "Propose terms": type a USD price, the ZEC amount is filled in; the rate comes from the gateway's cache (`/rate.json`) or, on the desktop, from `zbondd`'s (`/api/rate`), never from the browser to a price service | works, web and desktop (added 20 Dec) |
| Safe = FROST(RedPallas) 2-of-3 shielded Ironwood note; payout signed by two seats after each checks the transaction itself | works (testnet) |
| Sealed arbiter seat: the arbiter's share stays encrypted to the validators until a dispute | works (testnet) |
| Dispute → arbiter drawn by lot from a future Zcash block hash → refund or release | works (testnet, regtest) |
| Arbiter stake (transparent P2SH with CLTV) and arbiter fee | works (testnet) |
| Forum chain: blocks signed by validators (Ed25519 + ML-DSA-87), state anchored into Zcash memos every 200 blocks | works, **3 validators on one server** |
| Each client replays and checks the forum chain itself (signatures, heights, state) | works |
| Nicknames on the forum chain (commit–reveal), member list, proposals, treasury, arbiters, blocks pages | works |
| Mobile layout, desktop layout, "More" sheet on phones | works |
| Wallet in the profile: balance, address, add money (QR), **send ZEC out** | works |
| **Mainnet wallet:** switch an account to the Zcash mainnet in the secure window; same keys and nickname, separate wallet | works (wallet only) |
| Deals on mainnet | a deal that names its arbiter works on mainnet, capped at 0.1 ZEC (unaudited code); the arbiter drawn by lot, arbiter stakes and appeals need a forum chain that watches the mainnet (`zbondd --node-main`) |
| **Two arbiter deposits:** a testnet stake and a mainnet stake, each on its own network's forum chain, each covering only that network's deals | built; only the testnet forum chain runs today |
| Validators run by independent operators, consensus between machines | **not built** (see SECURITY.md §1) |
| Appeal after a ruling: secret vote of members; if upheld, the arbiter's whole stake is slashed, the arbiter is removed, the appellant is paid back from the court pool, and the winner's reputation is reversed. The arbiter stake covers 100 % of the deal, or 50 % with both parties' consent | built and covered by tests; no live appeal on the testnet yet |

Five escrow deals ran end to end on the public testnet. Check one yourself (Rust needed, no Zcash node):

```bash
cd forum && cargo run -q --release -p zbond-testnet -- tx --txid 59a99f33964597b070c5d6ce2dade0ca07563b65c36ac70d2cd50be95c1475b8
```

It prints `verdict  fully shielded: no address, amount, party or escrow is visible on chain`. That transaction is a
refund signed by an arbiter drawn by lot after a dispute (testnet block 4,757,245).

## 3. Zcash Integration

**How it uses Zcash.** The money never leaves Zcash's shielded pool: the deposit, the safe and the payout are all
shielded transactions. The safe is a FROST(RedPallas) threshold key, so a payout is one ordinary shielded spend signed
by two of three seats. Future Zcash block hashes are the randomness of the arbiter lottery. The forum chain anchors its
state into Zcash memos every 200 blocks. Arbiter stakes are transparent P2SH outputs with CLTV.

**Tools, libraries, protocols.**

| What | Used for |
|---|---|
| `orchard`, `zcash_primitives`, `zcash_keys`, `pczt` (librustzcash, NU8 pre-releases) | building, proving and scanning shielded transactions (`forum/vendor/zbond-zcash-tx`) |
| `reddsa` FROST (ZF FROST) | the 2-of-3 safe key, DKG and signing |
| lightwalletd (gRPC; gRPC-web through `zbond-webgate`) | the browser's view of the chain: compact blocks, sending transactions |
| Zebra, lightwalletd, zingo-cli | the local regtest used by the end-to-end tests |
| ZIP 321 `zcash:` URIs | QR codes for funding the in-app wallet |
| Zcash memos | `H(setup)` in the deposit; forum-chain state anchors |

**Who guarantees what.**

| Guarantee | Comes from |
|---|---|
| Nobody can spend the safe with fewer than two seats; amounts, addresses and parties are hidden on chain | **Zcash** (Orchard-style shielded pool, RedPallas, Halo 2) + FROST |
| The arbiter is drawn by a hash nobody knew when the dispute opened | **Zcash** block hashes + the forum chain's rule |
| Each party checks the transaction before signing, from its own scan | **the ZBOND app** on the person's own device |
| Seat 3 is released only after a dispute | **the forum chain's validators** (a majority could misuse it with one party: [SECURITY.md §1](docs/SECURITY.md)) |
| The page's code is the published build | **the operator of the server** (checkable with `forum/web/verify-release.sh`) |
| The USD rate | **CoinGecko**, through the gateway's cache; only a typing aid, never signed |

**What stays private, and who can see it.**

| Information | Who can see it |
|---|---|
| Amount, addresses, the fact that a payment is an escrow | buyer and seller only. On chain it is a normal shielded transaction (9,166 bytes, 2 actions) |
| The chat and the terms | buyer and seller. The arbiter, only after a dispute and only the messages the parties disclose. On appeal, the appellant publishes the chat |
| That a deal exists | buyer and seller. The forum chain holds the safe's setup under a hash; no arbiter learns of a deal unless it is disputed |
| Your IP and when you are online | the gateway (zbond.cc) and lightwalletd. Use Tor (`zbondd --tor`) or your own gateway ([docs/SELF-HOST.md](docs/SELF-HOST.md)) to avoid that |
| That you are converting a USD price | nobody. On the web the browser asks only `/rate.json` on the server that served the page, the same request for everyone with no deal data. On the desktop the page asks `zbondd` itself (`/api/rate`). The gateway and `zbondd` each poll the price service every 5 minutes on a fixed timer, never on your action, through `--tor`/`--proxy` if set. So the price service never learns about deals or when they are made. A desktop app can also take the rate from a gateway it already uses (`--price-url https://zbond.cc/rate.json`) instead of CoinGecko |
| Keys | only you: they stay in the browser, encrypted with Argon2id → AES-256-GCM, and every spend is approved in a separate secure window |

## 4. Installation

**Prerequisites** (checked on Debian 13 and Ubuntu 24.04, x86_64): Rust stable with the `wasm32-wasip1` target,
Node.js 20+, Python 3, zig (via `pip install ziglang`), git, curl, build-essential, pkg-config. Browser tests also
need Playwright with Chromium. The regtest tests need Zebra, lightwalletd and zingo-cli (`forum/regtest/build.sh PREFIX`
builds them).

**Dependencies.** Rust crates are pinned in `forum/Cargo.lock`; the UI's npm packages in
`forum/crates/zbondd/ui-src/package-lock.json` (installed with `npm ci`).

**Installation steps.**

```bash
sudo apt install -y build-essential git curl pkg-config python3 python3-pip ca-certificates
curl -fsSL https://deb.nodesource.com/setup_20.x | sudo -E bash - && sudo apt install -y nodejs
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y && . "$HOME/.cargo/env"
rustup target add wasm32-wasip1
pip install --user --break-system-packages ziglang
git clone https://github.com/c00lca75/zbond.git && cd zbond/forum
```

## 5. Running the Project

**Fastest: no install.** Open https://zbond.cc, create an account (password or passkey), take test coins with the
"free test coins" button or from https://faucet.testnet.valargroup.dev, and start a deal with a second account in
another browser profile.

**On your computer:**

```bash
cd zbond/forum
deploy/local-up.sh          # web app on http://localhost:8790 + forum chain on the public Zcash testnet
```

The first run builds for about 15 minutes. Open `http://localhost:8790` (use `localhost`, not `127.0.0.1`: passkeys
need a host name).

**The terminal app, one command** (connects to zbond.cc; a running copy is replaced, a busy port is skipped):

```bash
cd zbond
forum/zbond-tui.sh             # first run: the account is created by itself; pick a nickname on Home
forum/zbond-tui.sh --restore   # sign in with the 64-character recovery key of an existing account
```

**Configuration.** No secrets or API keys are needed. On the first run `local-up.sh` asks for the arbiter keys of
three accounts (Profile → **Copy my arbiter keys**); press Enter to use demo arbiters. Options: `CHAIN=0` (web app
only), `LISTEN=127.0.0.1`. The gateway's flags: `--network test`, `--lightwalletd https://testnet.zec.rocks:443`,
`--tor` or `--proxy socks5h://HOST:PORT` for all outgoing connections, `--price-url URL` / `--no-price-feed` for the
USD rate, `--onion NAME.onion` to offer the site's onion address in the app. The desktop `zbondd` takes the same
`--tor`, `--proxy`, `--price-url` and `--no-price-feed`, plus `--faucet-url https://zbond.cc` for the "free test
coins" button; in its window, `seed` shows the recovery key and `net test` / `net main real-zec` switch the network.
Deploying a server like zbond.cc: [docs/BUILD-AND-RUN.md §5](docs/BUILD-AND-RUN.md).

**Core demo (the one in the video).** Two browser profiles, A (buyer) and B (seller), on zbond.cc:
1. A and B create accounts and pick nicknames; A takes free test coins.
2. A: Home → Buy something → seller `@B`, item, **In USD** `5` → **Get rate** → the ZEC amount fills in → Start deal → approve in the secure window.
3. B: opens the deal → **Accept the price**.
4. A: **Pay safely** → approve once. Both see the safe build and then **Funded** with the txid.
5. A: confirms receipt; both sign; the payout reaches B. (Or: open a dispute → the arbiter drawn by lot rules a refund.)

## 6. Testing

All commands run from `forum/`.

| Command | What it checks | Expected |
|---|---|---|
| `./check.sh` | formatting, clippy `-D warnings`, all Rust tests, gateway limits, UI unit tests, Python reference models of the test vectors | `PASS` lines, exit 0 (`QUICK=1` skips clippy) |
| `node --test crates/zbondd/ui-src/tests/util.test.mjs` | the UI's logic, including the USD → ZEC conversion (exact, integer arithmetic) | `pass 24`, `fail 0` |
| `cargo test -p zbond-webgate` | the gateway: relay, journal, mirroring, the cached `/rate.json` | `test result: ok` |
| `cargo test -p zbondd --lib passkey` | desktop passkey approvals: a real ES256 assertion passes; another page, RP, action, key, missing user verification or a counter that goes back fail | `test result: ok. 4 passed` |
| `cargo test -p zbond-testnet --lib price` | the shared USD rate feed: answers it accepts, URLs, fresh and stale rates | `test result: ok. 3 passed` |
| `cargo test -p zbondd -p zbond-deal-chat -p zbond-gov-core` | the app, the chat protocol, the chain rules | `test result: ok` |
| `cargo test -p zbond-devnet --features testnet` | chain, sealed escrow, lottery, stakes, censorship proofs | `test result: ok` |
| `DISPUTE=1 web/tests/walk.sh DIR` | three browsers (buyer, seller, arbiter) on a local regtest: chat, safe, dispute, lottery, refund | `WALK OK` |
| `MALLORY=active DISPUTE=1 web/tests/walk.sh DIR` | the same, through an attacker that watches and tampers | `HARM: none`, `LEAK checks: none` in `DIR/mallory.txt` |
| `regtest/demo-escrow.sh DIR` | every escrow path on a local regtest, with the refused attempts | a summary of txids |
| `cargo run -q --release -p zbond-testnet -- tx --txid 59a99f33…75b8` | a real escrow refund on the public testnet | `verdict  fully shielded: …` |

The regtest scripts need `export ZBOND_REGTEST_BIN=PREFIX/bin` (see `forum/regtest/README.md`).

## 7. Project Limitations

**Incomplete features.**
- **Validators are not independent yet:** all 3 forum-chain validators run on one server under one operator. A
  majority of validators together with one party of a deal could take that deal's money. This is the main trust
  assumption; read [docs/SECURITY.md §1](docs/SECURITY.md) first.
- **One arbiter on zbond.cc** (the operator's account), so the lottery has one name until more are elected.
- **Mainnet deals name their arbiter** until a mainnet forum chain runs: the arbiter drawn by lot, the mainnet arbiter
  stake and appeals need one (`zbondd --node-main URL`). A mainnet deal is capped at 0.1 ZEC (price plus the seller's
  guarantee): the code has had no outside audit, so a deal can only lose this much. No mainnet deal has run live yet.
- **Appeals** are built and covered by tests, but no live appeal has run on the testnet.
- **Desktop app:** its terminal window is the whole app as well (the page's screens, a full deal with the mouse;
  `--plain` for the line console), approvals there, with a passkey in the page (set up once with `passkey yes` in the ZBOND window) or
  `y <id>` in that window; the recovery key (`seed`) and the network switch (`net main real-zec` / `net test`,
  applied at the next start) are typed in the ZBOND window, which the page cannot reach. The desktop app keeps its keys in its home folder,
  protected by your operating system's account, not by a ZBOND password.

**Known issues and assumptions.**
- No outside audit. The Zcash libraries are NU8 pre-releases; FROST spends in the shielded pool are unaudited.
- A stalled forum chain freezes disputes (the two parties can still pay out together).
- The gateway sees IP addresses and timing (use Tor or your own gateway), and whoever serves the page serves its code
  (verify with `forum/web/verify-release.sh`).
- The USD rate is a third party's number cached for up to 30 minutes; the app tells you to check it, and only the
  ZEC amount is signed.
- Nothing is mocked in the demo: testnet transactions are real and can be looked up by txid.

Full list: [docs/SECURITY.md](docs/SECURITY.md).

## 8. Work before Build Weekend, reuse and AI assistance

- **Before Build Weekend.** Development started on **12 Dec 2026**, after the Zcash Learn course, in a private
  development repository: the escrow protocol, FROST safe, sealed arbiter seat, forum chain, chat protocol, browser
  engine and most of the UI. Code comments still cite its design notes (`docs/architecture/…`) and audit entries
  (`А-…`). This public repository was created from it on **19 Dec 2026, 12:17 UTC+5**, after Build Weekend began.
- **During Build Weekend (19–20 Dec)**, each a commit in this repository: appeal of an arbiter's ruling (secret vote,
  slashing, court payout); validators listed apart from members; deal-step UX and notifications; relay limited to the
  blob folder (security report fix); faster sign-in and sync; secure-window fixes (a forged CONFIRM block, the hidden
  "I saved it" question); recovery-key and mainnet-cap safety rails; the ZBOND rebrand with migration of old
  deployments; the **USD → ZEC price helper with the server-side cached rate** (web and desktop); the desktop
  app's parity with the web (logo, network switch, recovery key, faucet, hide-your-IP card, **passkey approvals**, a **terminal app with the whole deal** in the page's look),
  the web's onion card, and the **mixed mode**: a desktop app on the forum chain of zbond.cc through a local gateway
  (`--node-upstream`, [docs/SELF-HOST.md](docs/SELF-HOST.md)); this README and the license files.
- **Team contributions.** Nikita: idea, protocol design, implementation (with AI help), deployment. Сахал: QA and
  testing on the public testnet (web and terminal app), bug reports, UI and UX feedback, the demo video and
  presentation, the submission and community post.
- **AI assistance.** A significant part of the code and the documentation was written with AI assistance (Claude),
  directed, reviewed and tested by the team.
- **Third-party components** (all open source): librustzcash crates `orchard`, `zcash_primitives`, `pczt` and others
  (MIT / Apache-2.0); `reddsa`/FROST (MIT / Apache-2.0); `rustls` (Apache-2.0 / MIT / ISC); `tonic`, `tokio`
  (MIT); Vue 3 and Vite (MIT); Zebra (MIT / Apache-2.0), lightwalletd (MIT), zingo-cli (MIT) for tests. Exact versions
  are in `forum/Cargo.lock` and `package-lock.json`. Rate data: CoinGecko public API.

## Documentation

| Document | What it covers |
|---|---|
| [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md) | components, the deal from first message to payout, the forum chain, the web app |
| [docs/SECURITY.md](docs/SECURITY.md) | the validator-majority problem, the trust assumptions, what each party can and cannot do, known issues |
| [docs/BUILD-AND-RUN.md](docs/BUILD-AND-RUN.md) | building, tests, running locally, deploying a server (zbond.cc runs exactly this) |
| [docs/SELF-HOST.md](docs/SELF-HOST.md) | zbond.cc, your own web version, the desktop app, the mixed mode (desktop on zbond.cc's network), desktop passkeys |
| [forum/deploy/web-testnet/README.md](forum/deploy/web-testnet/README.md) | the server package, short reference |

## Repository map

```
forum/                    Rust workspace (the product)
  crates/zbondd/            the app daemon: keys, deals, safe, approvals; its Vue UI in ui-src/
  crates/zbond-deal-chat/   post-quantum deal chat protocol (DC-1)
  crates/zbond-chat/        chat transport over the relay, directory, CLI
  crates/zbond-escrow-seal/ sealed arbiter seat: two-dealer DKG, sub-sharing to validators, release
  crates/zbond-gov-core/    forum chain state transition: members, names, escrow registry, lottery, stakes, ballots
  crates/zbond-gov-zcash/   forum chain ↔ Zcash: treasury observation, validator re-check
  crates/zbond-devnet/      forum chain node (zbond-node), CLI (zbond), signer, verifier (zbond-verify)
  crates/zbond-testnet/     real Zcash adapter: lightwalletd, wallets, FROST spends, stakes, receipts
  crates/zbond-zkrep/       zero-knowledge reputation proofs (STARK) for arbiter elections
  crates/zbond-webgate/     server gateway for the web app: static files, relay, node reads, lightwalletd gRPC-web
  crates/zbond-host/        the browser host interface (HTTP from WebAssembly)
  web/                    browser build: engine (zbondd → wasm32-wasip1), secure window, tests
  vendor/zbond-zcash-tx/    Zcash transaction layer (PCZT, scanning) on the NU8 library stack
  deploy/                 local-up.sh (one computer), web-testnet/ (server package: zbond.cc)
  regtest/                local Zcash regtest and end-to-end scripts
escrow-sdk/               escrow fee grid and adaptor-signature SDK (the fee grid is used by vendor/zbond-zcash-tx)
docs/spec/test-vectors/   test vectors the Rust tests and the Python reference models check
```

Comments in the code cite design notes (`docs/architecture/…`, audit entries `А-…`) of the original development
repository (see §8). They are kept as references; this repository's documents are the ones above.
