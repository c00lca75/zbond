# ZBOND security: what protects your money, and what does not

This is the honest picture of the code in this repository as of 19 Dec 2026. No one outside the team has audited it.
Where the text says "today", it means the build running on https://zbond.cc.

## 1. The "51 %" problem: what a majority of validators can do

### Who holds which key

Each deal has its own FROST 2-of-3 key. Any **two** of its three seats can spend the safe:

| Seat | Who holds it |
|---|---|
| 1 | the buyer (on their own device) |
| 2 | the seller (on their own device) |
| 3, the arbiter seat | **nobody as a whole until a dispute.** Its share is cut into pieces. Each validator holds one piece, encrypted to its own key. Any `t_seal` pieces rebuild the share |

The forum chain has `n` validators. A block counts only with signatures from `need(n) = ⌈2n/3⌉` of them
(`zbond-devnet/src/block.rs`: 2 of 3, 3 of 4, 43 of 64). The seat-3 threshold `t_seal` is likewise a majority of the
committee: 2 of 3 today.

### What follows from that

So for this chain, "51 %" means "a ⌈2n/3⌉ block majority and `t_seal` validators for the safe".

| Who colludes | What they can do |
|---|---|
| A majority of validators **alone** | **They cannot move the money.** Seat 3 is one share, and a spend needs two. They have no buyer or seller share. They **can** censor messages, stall the chain (and with it every open dispute), and write blocks that clients then follow, such as a fake "release" of the seat to an arbiter of their choosing. |
| A majority of validators **+ one party of the deal** | **They can take the money.** The validators rebuild seat 3, the party adds its own share, and that makes 2 of 3. A seller can take the price without delivering, or a buyer can take back a payment for goods already received. |
| A minority of validators (fewer than `t_seal`) | Nothing about the money. A missing acknowledgement only delays a deal (see §3). |
| One party alone, or both parties | Both together can always pay out however they agree; that is the point of 2 of 3. One party alone cannot. |

This is the main trust assumption of the sealed arbiter seat. It moves the trust from "one arbiter you must trust from
day one" (an ordinary 2-of-3 escrow) to "a majority of the validator committee". The gain is that no single arbiter
can act before a dispute, and no arbiter learns about a deal that goes well. The cost is that the committee as a
whole is the arbiter of last resort.

### Where it stands today: one operator holds all the validators

**On zbond.cc all 3 validators run on one server, under one operator.** So today:

- that operator together with any one deal party can take the money in that deal;
- that operator can censor and delay any message on the forum chain;
- the node process (`zbond-node`) holds every validator's block key and signs every certificate itself
  (`zbond-devnet/src/node.rs`). There is no consensus protocol between machines yet. The validators' own escrow checks
  (acknowledging seals, voting the lottery block, releasing pieces) do run as separate processes, each from its own
  replay of the chain (`deploy/web-testnet/zbond-validators.sh`);
- the demo validator keys come from a seed kept on the server.

In other words, **on the demo network the validator committee is one trusted party.** Use testnet coins, or on mainnet
only amounts you would trust that operator with.

### What already limits a dishonest majority (built and tested)

- **Validators never hold a buyer or seller share.** Without a party, the committee cannot spend.
- **Every client checks every spend.** Before it gives a signature share, each ZBOND engine rebuilds the payout from its
  own state and its own lightwalletd scan: amounts, recipients, fee, the ruling's outcome, the consensus branch and the
  Halo 2 proof. A validator cannot get your signature on a transaction you did not agree to.
- **Clients replay the chain themselves.** Each client checks certificates, signatures and the state transition. A
  node cannot forge acknowledgements, a lottery result or an assignment unless a signing majority signs it.
- **Anchors in Zcash.** Every 200 forum blocks the block hash and state root go into a Zcash memo from the anchor
  wallet (testnet). `zbond-verify` re-checks every memo against its own replay, so a history rewritten later shows up
  as a mismatch.
- **Margin on opening.** The chain opens a safe after `t_seal` acknowledgements, but the buyer's client deposits only
  after `t_seal + 1` (with 3 validators: all 3). One false acknowledgement therefore cannot leave the arbiter without
  enough pieces.
- **The Zcash height cannot run ahead.** A client refuses to deposit or co-sign a sealed ruling while the forum chain
  claims a Zcash height more than 2 blocks above its own lightwalletd. This stops the chain from "knowing" the lottery
  block before it exists.
- **Key rotation.** Validators re-encrypt the seat-3 pieces of open safes under new keys each epoch and destroy the old
  ones, so a finished deal cannot be unsealed later. Destruction on disk is best effort: an SSD or a backup can keep
  the bytes.
- **Censorship leaves a record.** A validator that accepts a message signs a receipt. If the message is not in a block
  within 20 blocks, the client posts a `CensorshipProof`, which forces the message in and records the fault against
  that seat (`zbond-devnet/tests/censor.rs`).

### What would fix it, and is not built

| Measure | State |
|---|---|
| Validators run by independent operators, with a consensus protocol between machines (designed: 64 equal seats, ⅔ thresholds) | not built |
| Validator stakes larger than the money they could steal, slashed on proof | not built (arbiter stakes are built, validator stakes are not) |
| Validator elections by members | not built (arbiter elections by secret ballot are built) |
| Forced inclusion and checkpoints through Zcash, so a stalled or censoring majority can be bypassed | designed, not built |
| A cap per deal under the committee's total stake | only the fixed cap of 0.1 ZEC per mainnet deal |

Until independent validators exist, the sealed seat protects you from a dishonest **arbiter**, not from a dishonest
**operator** colluding with your counterparty.

## 2. Other trust assumptions

- **The drawn arbiter can be bribed, but the losing side can appeal (А-110).** Once drawn, the arbiter is known to
  both parties. A biased ruling cannot be proven by a signature alone, so the network decides it:
  - **Who and when.** Only the losing party appeals (`ArbAppeal`), within 10 vote windows after the ruling. It
    publishes the whole deal chat, signed by both parties, so every voter checks what was really said.
  - **The vote.** Members with completed deals vote by secret ballot (the same ElGamal + STARK ballots as arbiter
    elections), and the validators' tally committee counts the votes.
  - **If the appeal is upheld:**
    - **penalty:** the arbiter's whole stake goes to the court pool (`pen_100`, pre-signed when the stake was bonded);
    - **removal:** the arbiter is removed from the list;
    - **compensation:** the court pool pays the appellant up to the deal amount. The validators sign a spend of the
      `pen_100` output (`CourtPaySig`) to the appellant's own stake key, a transparent address for now;
    - **reputation:** the winner who colluded loses the deal's reputation instead of the appellant.
  - **The stake that covers it.** A drawn arbiter must hold a stake of at least 100 % of the deal, so compensation can
    cover the loss. Both parties may agree to a smaller stake, down to 50 % (`CoverConsent`), which lets more
    arbiters take the case.
  - **Limits:**
    - while few members have completed deals, the quorum cannot be reached and no appeal can win (true on zbond.cc
      today);
    - secret ballots cannot keep the case's own parties out of the vote;
    - an appeal makes the appellant's chat in that deal public for good;
    - the appeal logic and the court spend are covered by tests (`escrow_elect_stf.rs`, `stake_offline.rs`); no live
      appeal has run on the testnet yet.
- **One arbiter today.** zbond.cc started with a single arbiter: the operator's own account, which also runs the
  validators. So the lottery has one name in it and the arbiter of any dispute is known in advance, and a dispute in
  a deal where the operator is a party has nobody to draw and waits. More arbiters join by the secret-ballot election
  in the app. The rule allows a genesis with one arbiter (`MIN_ARBITERS = 1`, `zbond-gov-core/src/escrow.rs`).
- **A stalled forum chain freezes a dispute.** The two parties can always pay out together without the chain. A
  dispute needs the chain for the draw and the release of pieces. Zcash has no time lock for shielded spends, so there
  is no automatic refund.
- **Named-arbiter mode.** Without a forum chain (`SEALED=0` in the tests) the arbiter both parties name holds its seat
  share from the start, as in a usual 2-of-3 escrow. That arbiter plus one party can then move the money at any time.
- **Pre-release Zcash libraries.** The stack is librustzcash on NU8 pre-releases (`forum/Cargo.toml` `[patch]`,
  `forum/vendor/zbond-zcash-tx`). FROST spends in the Ironwood pool and ZIP 312 have not been audited.

## 3. The web app

- **Keys stay in the browser.** The daemon runs as WebAssembly in a worker. The seed and keys are stored encrypted with
  Argon2id → AES-256-GCM. Nothing is sent to the server in plaintext: chat blobs are post-quantum encrypted, and money
  goes through Zcash.
- **The secure window.** Every payment, signature, network switch and export is shown in `trusted.html` with its exact
  text and 4 check words. It waits for your password or passkey there. The page cannot click "Approve" for you.
  Each passkey approval signs a challenge bound to the hash of that exact text. A tampered app page could still draw
  over the dialog, so compare the check words.
- **Whoever serves the page serves its code.** A hostile server could serve a different build. The app shows its build
  hash, and `forum/web/verify-release.sh <site>` checks a deployed site file by file against a commit.
- **The gateway** (`zbond-webgate`) cannot read chats, forge messages or move money: blobs are named by their BLAKE3 hash
  and signed. It **can** drop or delay traffic, see your IP and the times you write, and claim a deposit that is not on
  chain. Against the last one, a seller can require a second, independent gateway to confirm it. Against IP tracking,
  use Tor (`zbondd --tor`) or a gateway behind an onion address.
- **The USD rate** (`/rate.json`, the USD → ZEC helper) is served from the gateway's own cache. The browser never
  contacts a price service. The gateway polls CoinGecko every 5 minutes on its own timer (through `--tor`/`--proxy`
  when set), so the service cannot link the request to a user or a deal. A rate older than 30 minutes is not served.
  The rate is a third party's number and the gateway could lie about it, so the app says to check it. Only the ZEC
  amount is signed. `--no-price-feed` turns it off. The desktop `zbondd` runs the same feed (`/api/rate`, same timer,
  same `--tor`/`--proxy`); `--price-url https://zbond.cc/rate.json` takes it from a gateway instead of CoinGecko.
- **Flooding.** Anyone may write to the relay. What they can write is a blob in the relay's blob folder `b/`, kept for
  good only under its own hash (clients drop junk that verifies), apart from staging files that are not listed. Nothing
  outside `b/` is served, made, replaced or removed through the gateway (А-111). There are per-address limits (120 files
  and 32 MB per minute, 60 submits per minute), but many addresses together can fill the relay quota.

## 4. Mainnet

- **The wallet works on mainnet**, with no amount limit: switch in the secure window (Profile → Network), confirm
  "real ZEC", and you get a separate mainnet wallet from the same seed. The nickname and the chat keys stay the same.
  The wallet talks to a mainnet lightwalletd (`zec.rocks`) through `/main/lwd` on the gateway.
- **Mainnet deals name their arbiter** while zbondd is connected to a forum chain that watches the testnet: those
  validators could never sign a mainnet payout from a sealed safe. The safe is then the three people's FROST 2-of-3
  alone and needs no forum chain. The sealed seat, arbiter stakes and appeals are refused on mainnet until zbondd runs
  with `--node-main`, a forum chain whose treasury and stakes are on the mainnet.
- **An arbiter has two separate deposits.** Each forum chain watches one Zcash network, so the testnet stake (on the
  testnet forum chain) and the mainnet stake (on the mainnet forum chain) are separate locks, slashed separately; a
  testnet stake never stands behind a mainnet deal. zbondd picks the node by the network of the run (`--node` /
  `--node-main`).
- **A mainnet deal is capped** at 0.1 ZEC (amount plus the seller's guarantee): the code has had no outside audit.
  Both parties check the cap in the deal invite (`zbond-deal-chat`, `MAINNET_DEAL_CAP_ZAT`).
- **We have not run a deal with real ZEC.**

## 5. Cryptography in use

| Purpose | Algorithm |
|---|---|
| Chat key exchange | ML-KEM-1024 + X25519 (hybrid) |
| Chat encryption | ChaCha20-Poly1305 with a key commitment (key-committing), padded to fixed size classes |
| Signatures: messages, profiles, blocks | Ed25519 + ML-DSA-87 (both must verify) |
| Hashing | BLAKE3, BLAKE2b (Zcash), each domain-separated |
| Escrow key | FROST over RedPallas (Zcash Orchard/Ironwood), two-dealer DKG |
| Seat-3 sealing | pieces encrypted to each validator's key, rotated each epoch |
| Ballots | exponential ElGamal plus zero-knowledge proofs; reputation proofs with a STARK (`zbond-zkrep`) |
| Keys at rest (browser) | Argon2id → AES-256-GCM under the password; a passkey (WebAuthn) approves each action |

What Zcash itself imposes (RedPallas, note encryption, ECDSA in P2SH stakes) is not post-quantum. No user plaintext is
put under those: memos carry only hashes.

## 6. Reporting a problem

Open an issue in this repository, or for anything that could cost someone money, contact the author on GitHub
(@c00lca75) privately first.
