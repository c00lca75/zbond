# How ZBOND works

## 1. Components

```
 browser (or desktop)                         server (stateless for keys)              public networks
┌────────────────────────────────┐   HTTPS   ┌──────────────────────────────┐
│ app page (Vue UI)              │◄─────────►│ Caddy (TLS)                  │
│  └ engine: ZBOND → WebAssembly  │           │  zbond-webgate                 │
│     keys, deals, FROST, Halo 2 │           │   /        static build       │
│ secure window (trusted.html)   │           │   /relay   encrypted blobs    │
│  password / passkey, approvals │           │   /lwd     gRPC-web ─────────────► Zcash testnet lightwalletd
└────────────────────────────────┘           │   /node    forum chain node   │
                                             │  zbond-webgate-main /main/lwd ─────► Zcash mainnet lightwalletd
                                             │  zbond-node + 3 validators      │
                                             │   (forum chain, anchors) ────────► Zcash testnet (anchor memos)
                                             └──────────────────────────────┘
```

| Piece | Crate | What it does |
|---|---|---|
| App daemon | `forum/crates/zbondd` | holds the account; runs chats, deals, the safe, the wallet; prints every action that needs approval; serves the UI. Native binary or WebAssembly (`forum/web/engine`). |
| UI | `forum/crates/zbondd/ui-src` | Vue 3 app: Home, chats, deal screens, Profile (wallet, network, arbiter keys), Network pages (Members, Proposals, Treasury, Arbiters, Blocks). |
| Secure window | `forum/web/pages/trusted.*` | a separate page in a frame. It unlocks the account and is the only place where actions are approved. The app page cannot press its buttons. |
| Engine host | `forum/web/runtime` | `engine.js` (worker: unlock, storage in IndexedDB, block cache, passkey check), `wasi.js` (WASI for the WebAssembly). |
| Gateway | `forum/crates/zbond-webgate` | static files, the relay (content-addressed blobs), read-only node routes plus submit, lightwalletd over gRPC-web, write and submit limits, optional test-coin faucet. |
| Deal chat | `forum/crates/zbond-deal-chat`, `zbond-chat` | DC-1 protocol: post-quantum handshake, signed and padded envelopes, deal terms, invites. |
| Sealed seat | `forum/crates/zbond-escrow-seal` | two-dealer FROST DKG for buyer and seller, the arbiter seat split into pieces for the validators, release to the drawn arbiter. |
| Forum chain | `forum/crates/zbond-gov-core`, `zbond-devnet` | state transition (members, names, escrow registry, lottery, stakes, elections); node, validators, CLI, verifier. |
| Zcash | `forum/crates/zbond-testnet`, `forum/vendor/zbond-zcash-tx` | lightwalletd client, wallet scan, PCZT building, FROST spends, P2SH stakes, receipts. |
| Reputation proofs | `forum/crates/zbond-zkrep` | STARK proofs that a voter completed deals, without saying which. |

## 2. An account

1. **Get started** opens the secure window. You choose a nickname and a password, and optionally add a passkey.
2. The engine creates a seed. The identity keys (Ed25519 + ML-DSA-87, ML-KEM-1024 + X25519) and the Zcash spending
   keys are derived from it in separate domains. The seed is shown once as a 64-character recovery key.
3. Everything is stored in the browser, encrypted with Argon2id → AES-256-GCM under your password. Unlocking shows each
   step with its time: engine load, key derivation, decryption, start.
4. The engine publishes a signed address certificate (your public keys) to the relay and claims the nickname on the
   forum chain by commit–reveal. Someone who registered the same name first on the relay alone shows as
   `@name~3f43af`.
5. **Network (Profile → Network).** Testnet is the default. Switching to mainnet happens in the secure window, needs
   an explicit "real ZEC" confirmation, and restarts the engine with a separate mainnet wallet from the same seed.

## 3. A deal, step by step

1. **Chat.** The buyer finds `@seller` (Find people). ZBOND makes a hybrid handshake (ML-KEM-1024 + X25519) to the
   seller's certificate and puts it on the relay. Every message is an envelope padded to a fixed size and signed
   (Ed25519 + ML-DSA-87). The relay sees blobs and their sizes only.
2. **Terms.** The seller offers a price, and the buyer accepts. The terms are signed by both and bound by hash into
   everything that follows.
3. **The safe.** "Pay safely" starts a FROST DKG between the buyer and the seller only. The arbiter seat is dealt as
   pieces encrypted to the forum chain's validators (`zbond-escrow-seal`). The setup goes on the forum chain. Each
   validator checks it from its own replay and acknowledges it. The buyer's app waits for `t_seal + 1`
   acknowledgements and checks the safe's address itself.
4. **Payment.** The buyer approves once in the secure window. The engine builds a shielded Ironwood payment into the
   safe; its memo holds only `H(setup)`. On chain it looks like any shielded payment (9,166 bytes, 2 Ironwood actions).
5. **Release.** When the goods arrive, buyer and seller sign the payout together (FROST rounds 1 and 2). Before it
   signs, each ZBOND engine rebuilds the transaction from its own state and its own Zcash scan and verifies the Halo 2 proof.
6. **Dispute.** Either party opens `DisputeOpen` on the forum chain. The lottery block is fixed then: the Zcash tip
   plus 12 blocks, a hash that nobody knows yet. Once that block exists, the validators vote its hash, and the chain
   draws an arbiter from the bonded arbiters, weighted by stake capacity. Each validator re-encrypts its piece to the
   drawn arbiter. The arbiter rebuilds seat 3 and reads the chat, which the parties disclose message by message. Then
   it rules (release, refund, or `compensate` from the seller's guarantee) and co-signs that payout with the party that
   agrees. After the payout is mined, the arbiter deletes the rebuilt share.
7. **Receipt.** Either party can produce a receipt for one output without a viewing key: it opens that output with its
   own OCK (`zbond-testnet receipt`).

**Arbiters.** An arbiter account bonds a stake: a transparent P2SH output with CLTV that the arbiter alone can spend
after a height, or the arbiter together with validators before it. Pre-signed penalty transactions pay the court pool
if the arbiter signs two different rulings in one case. Arbiters get a fee from the deal. New arbiters are elected by
members who completed deals, by secret ballot (exponential ElGamal with zero-knowledge proofs, weight proven with
`zbond-zkrep`). The genesis needs at least one arbiter. zbond.cc starts with one, the operator's own account, and
more join by election. A case whose only possible arbiter is one of its parties gets no draw and waits (the two can
still pay out together) until there is another arbiter.

**Appeal.** The losing party may appeal a ruling within 10 vote windows. It publishes the deal chat, signed by both
parties, to a fixed public "juror" key, so anyone can open it and check both signatures. The appeal opens a secret
vote on the arbiter (poll kind 2, tied to the case). If the appeal is upheld:
- the arbiter is removed and its stake is marked slashed; the validators send the pre-signed `pen_100`, so the whole
  stake goes to the court pool;
- the validators sign a spend from the court pool to the appellant, up to the deal amount (`CourtPaySig`, assembled
  and sent by the validator loop `zbond escrow auto`);
- the reputation of the deal goes to the appellant instead of the other party.

The drawn arbiter's stake must cover 100 % of the deal. If both parties agree, a 50 % stake is enough.

## 4. The forum chain

- **Blocks.** `zbond-node` on zbond.cc makes a block within 3 s when there is something to include, and an empty block at most once a minute (`--empty-ms 60000`): every client checks every block, so empty blocks cost every sign-in. A block is valid with ⌈2n/3⌉ validator signatures
  (Ed25519 + ML-DSA-87 over `H("ZKF_BlockCert_v1", block_hash)`).
- **State.** The state is a fold of the messages in the blocks: members, names, escrow registry, lottery, stakes,
  proposals, treasury. There is no other database. The state root is in each header.
- **Clients verify.** The engine downloads blocks (200 per request, cached in IndexedDB) and replays them with full
  checks before it trusts any of them. Network pages that only display data read the node through the gateway
  directly.
- **Validators.** Each validator process (`zbond escrow auto`) replays the chain itself and only then acknowledges seals,
  votes lottery blocks and releases pieces. They follow the real Zcash testnet tip.
- **Anchors.** Every 200 blocks the node writes the block hash and state root into a memo of a 0-zat Zcash
  self-payment from the anchor wallet. `zbond-verify` checks the memos against its own replay.
- **Censorship.** A validator signs a receipt for every message it accepts. A message left out for 20 blocks can be
  forced in with a `CensorshipProof`, which also records the fault.

Today there is one node and three validators on one server. See [SECURITY.md](SECURITY.md) §1 for what that means.

## 5. The web app's safety rails

- The engine runs in a SharedWorker (a dedicated Worker on Android, where SharedWorker is missing). The secure window
  gets its own channel to it.
- The UI token can read data but cannot approve. Approvals need the password or passkey in the secure window, and
  each passkey approval is bound to the hash of the exact text shown.
- `release.json` lists the BLAKE3 hash of every served file. `forum/web/verify-release.sh <site>` compares a site with
  a local build of a commit, and the build is reproducible.
- The content security policy allows only the site's own scripts (Trusted Types, `wasm-unsafe-eval`). Other sites
  cannot frame the secure window.
