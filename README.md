# ZBOND — private person-to-person deals on Zcash

ZBOND is an escrow for deals between two people who do not trust each other. The buyer's ZEC waits in a shielded
Zcash safe (a FROST 2-of-3 key) until the buyer gets what they paid for. If they disagree, an arbiter is drawn by lot
from a future Zcash block hash, and only then receives the key share it needs. While a deal goes well, no arbiter ever
learns that it exists.

- **Live:** https://zbond.cc (public Zcash **testnet**, free test coins).
- **Everything runs in your browser:** the app is the ZBOND engine compiled to WebAssembly. Your keys never leave
  the browser and sit encrypted under your password (Argon2id → AES-256-GCM). Every action that moves money or
  speaks in your name waits for your approval in a separate **secure window**.
- **Status:** a working prototype on the public testnet, not audited by anyone outside the team. Read
  [docs/SECURITY.md](docs/SECURITY.md) before you trust it with anything. Its first section is the validator-majority
  ("51 %") problem.

This repository holds only what is built and runs. The documents describe the code as it is today (19 Dec 2026).

## What works today

Each line below runs on https://zbond.cc or in the scripts named in [docs/BUILD-AND-RUN.md](docs/BUILD-AND-RUN.md).

| Feature | State |
|---|---|
| Account in the browser: password, passkey (fingerprint/face/PIN), 64-character recovery key, "use another account" | works |
| Opening an account shows each step with its time (engine load, Argon2id, decrypt, start) | works |
| Private deal chat: post-quantum handshake (ML-KEM-1024 + X25519), signed envelopes (Ed25519 + ML-DSA-87) | works |
| Buy flow: price offer → accept → "Pay safely" sets up the safe and pays it with one approval | works (testnet) |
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
| Deals and stakes on mainnet | **refused** while the forum chain's validators watch the testnet (they could never pay a mainnet safe out); protocol cap 0.1 ZEC per mainnet deal |
| Validators run by independent operators, consensus between machines | **not built** (see SECURITY.md §1) |
| Appeal after a ruling: secret vote of members; if upheld, the arbiter's whole stake is slashed, the arbiter is removed, the appellant is paid back from the court pool, and the winner's reputation is reversed. The arbiter stake covers 100 % of the deal, or 50 % with both parties' consent | built and covered by tests; no live appeal on the testnet yet |

Five escrow deals ran end to end on the public testnet. Check one yourself (Rust needed, no Zcash node):

```bash
cd forum && cargo run -q --release -p zbond-testnet -- tx --txid 59a99f33964597b070c5d6ce2dade0ca07563b65c36ac70d2cd50be95c1475b8
```

It prints `verdict  fully shielded: no address, amount, party or escrow is visible on chain`. That transaction is a
refund signed by an arbiter drawn by lot after a dispute (testnet block 4,757,245).

## Quick start

```bash
git clone https://github.com/c00lca75/zbond.git && cd zbond/forum
deploy/local-up.sh          # web app on http://localhost:8790 + forum chain on the public Zcash testnet
```

The first run builds for about 15 minutes. Needs Rust with `wasm32-wasip1`, Node.js 20+, Python 3, zig
(`pip install ziglang`). Open `http://localhost:8790` (use `localhost`, not `127.0.0.1`: passkeys need a name).
Details, tests and server deployment: [docs/BUILD-AND-RUN.md](docs/BUILD-AND-RUN.md).

## Documentation

| Document | What it covers |
|---|---|
| [docs/HOW-IT-WORKS.md](docs/HOW-IT-WORKS.md) | components, the deal from first message to payout, the forum chain, the web app |
| [docs/SECURITY.md](docs/SECURITY.md) | the validator-majority problem, the trust assumptions, what each party can and cannot do, known issues |
| [docs/BUILD-AND-RUN.md](docs/BUILD-AND-RUN.md) | building, tests, running locally, deploying a server (zbond.cc runs exactly this) |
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
repository. They are kept as references; this repository's documents are the ones above.

## License and credits

Built for the Zcash Build Weekend (19–20 December 2026) by c00lca75, with AI assistance (Claude) for code and
documentation. Uses the Zcash libraries `orchard`, `zcash_primitives`, `pczt`, `reddsa` (FROST), lightwalletd, Zebra.


## Run it yourself

Use zbond.cc, host your own web version under your domain, or run the desktop app on your own server and reach it
through an SSH tunnel: [`docs/SELF-HOST.md`](docs/SELF-HOST.md).
