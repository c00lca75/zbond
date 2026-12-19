#!/usr/bin/env bash
# D-84 in zbondd, live: native zbondd daemons with a SEALED arbiter seat (docs/architecture/55-web-only-client.md §6c):
# forum devnet node (genesis --escrow-sealed, 3 validators with KEM keys; the arbiter registry is three native zbondd
# judges, registered from their /api/profile keys — genesis takes ≥ 3 arbiters, §15.1) + the local Zcash regtest.
#   deal A (phase A): deal + terms -> create (no arbiter) -> join -> two-dealer DKG over the escrow channel ->
#     IdRegister + EscrowSeal of both (window) -> validators ack (zbond CLI) -> deposit gate from the own replay
#     (refused before the seals and at t_seal acks) -> deposit -> release by seats 1 + 2 -> RELEASED.
#   deal B (phase B, А-60.3): same setup -> deposit -> the buyer's dispute (window) -> DisputeOpen -> validators vote
#     the beacon and the chain assigns one judge -> releases -> the parties hand it the case over link chats ->
#     seat 3 reconstructed -> ruling v2 REFUND -> the buyer co-signs by itself -> REFUNDED. Refusals: every judge
#     before ArbiterAssigned, the judges not drawn after it; a ruling of a non-assigned key before and after the lottery.
# The driver is zbondd-sealed-e2e.js (node, no packages).
#
# Usage: zbondd-sealed-e2e.sh [WORK_DIR]  (fresh dir; key files land there — never commit them)
# Env:   ZBOND_REGTEST_BIN, ZBOND_REGTEST_DATA (regtest must be running); BIN_DIR (default <forum>/target/debug: zbond,
#        zbond-node with --features zbond-devnet/testnet, zbondd with --features zcash, zbond-chat; built if missing or BUILD=1);
#        PORT (forum node, 7691); BPORT/SPORT (zbondd, 8811/8812; judges 8813-8815); DEAL_ZEC (1; 0.01 on testnet).
#        NET=test: the public Zcash testnet instead of the regtest (LWD, default https://testnet.zec.rocks:443;
#        FUNDER_WALLET: a zbond-testnet wallet holding about 0.03 TAZ; blocks take ~75 s, a run takes ~40 min).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
FORUM="$(cd "$HERE/.." && pwd)"
export NET="${NET:-regtest}"
BIN_DIR="${BIN_DIR:-$FORUM/target/debug}"
if [ "$NET" = test ]; then
  : "${FUNDER_WALLET:?NET=test needs FUNDER_WALLET (a zbond-testnet wallet with TAZ)}"
  LWD="${LWD:-https://testnet.zec.rocks:443}"; LWD_URL="$LWD"
  export FUNDER_WALLET ZBOND_TESTNET_BIN="$BIN_DIR/zbond-testnet"
  D="${1:?NET=test: give a fresh WORK_DIR}"
else
  . "$HERE/env.sh"
  LWD="127.0.0.1:$LWD_GRPC_PORT"
  D="${1:-$ZBOND_REGTEST_DATA/zbondd-sealed-e2e-$(date +%Y%m%d-%H%M%S)}"
fi
PORT="${PORT:-7691}"; BPORT="${BPORT:-8811}"; SPORT="${SPORT:-8812}"
NODE="http://127.0.0.1:$PORT"
mkdir -p "$D"
D="$(cd "$D" && pwd)"
[ -e "$D/demo" ] && { echo "work dir $D already used; give a fresh one" >&2; exit 2; }
JUDGES=""; for i in 0 1 2; do JUDGES+="${JUDGES:+,}$((SPORT + 1 + i)):$D/judge$i.log"; done
umask 077

step() { echo; echo "== $*"; }
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; done; }
trap cleanup EXIT
if [ ! -x "$BIN_DIR/zbond" ] || [ ! -x "$BIN_DIR/zbond-node" ] || [ ! -x "$BIN_DIR/zbondd" ] || [ ! -x "$BIN_DIR/zbond-chat" ] \
   || { [ "$NET" = test ] && [ ! -x "$BIN_DIR/zbond-testnet" ]; } || [ "${BUILD:-0}" = 1 ]; then
  step "build"
  (cd "$FORUM" && cargo build -q -p zbond-devnet --features zbond-devnet/testnet && cargo build -q -p zbondd --features zcash && cargo build -q -p zbond-chat \
    && cargo build -q -p zbond-testnet)
fi
zbond() { "$BIN_DIR/zbond" --demo "$D/demo" --node "$NODE" "$@"; }
if [ "$NET" = test ]; then
  tip() { "$ZBOND_TESTNET_BIN" --network test --lightwalletd "$LWD" info | awk '$1=="tip"{print $2}'; }
  step "0. public Zcash testnet via $LWD: tip $(tip)"
else
  tip() { rpc_result getblockcount; }
  step "0. regtest (already running): tip $(tip)"
fi

mkdir -p "$D/relay"
start() { # name port
  mkfifo "$D/$1.log.in"
  ( exec 3<>"$D/$1.log.in"; exec "$BIN_DIR/zbondd" --home "$D/$1" --relay "$D/relay" --port "$2" --node "$NODE" \
      --zcash-lightwalletd "$LWD" --zcash-network "$NET" <&3 > "$D/$1.log" 2>&1 ) & PIDS+=($!)
}
started() {
  sleep 2
  for n in "$@"; do
    if grep -q "built without the \`zcash\` feature" "$D/$n.log" || ! grep -q "pair=" "$D/$n.log"; then
      echo "FAIL: $n zbondd did not start:"; cat "$D/$n.log"; exit 1
    fi
  done
}
drv() { JUDGES="$JUDGES" NET="$NET" REGTEST_DIR="$HERE" ZBOND_BIN="$BIN_DIR/zbond" ZBOND_DEMO="$D/demo" ZBOND_NODE="$NODE" LWD_URL="$LWD_URL" WORK="$D" \
  node "$HERE/zbondd-sealed-e2e.js" "$@"; }

step "1. three judges: native zbondd whose public keys go into the forum genesis as its arbiter registry"
for i in 0 1 2; do
  "$BIN_DIR/zbond-chat" --home "$D/judge$i" --relay "$D/relay" init > "$D/judge$i.id"
  start "judge$i" "$((SPORT + 1 + i))"
done
started judge0 judge1 judge2
drv keys "$D/extra-arbiters.json"

step "2. forum devnet with the D-84 escrow config (genesis --escrow-sealed, arbiters = the judges); leader node on $NODE"
# One seat-key epoch for the whole run: the seal is made to the keys of the epoch it is posted in (§15.15).
# Testnet blocks come in bursts (several in a minute after a slow spell): the lottery block z waits 12 blocks there, not
# 3, so that each validator sees the dispute before block z exists (otherwise it abstains, STALE, А-38.1; А-70).
[ "$NET" = test ] && export ZBOND_DEMO_BEACON_K="${ZBOND_DEMO_BEACON_K:-12}"
ZBOND_EXTRA_ARBITERS="$D/extra-arbiters.json" ZBOND_ONLY_EXTRA_ARBITERS=1 ZBOND_DEMO_EPOCH_LEN="${ZBOND_DEMO_EPOCH_LEN:-100000}" \
  zbond genesis --seed "zbondd-sealed-e2e-$(date +%s)" --escrow-sealed | head -n 3
"$BIN_DIR/zbond-node" --data "$D/node" --genesis "$D/demo/genesis.cbor" --keys "$D/demo" --port "$PORT" --block-ms 500 \
  --zc-mine-per-block 0 --zc-start-tip "$(tip)" >"$D/node.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 200); do zbond status >/dev/null 2>&1 && break; sleep 0.2; done
zbond status | head -n 2

step "3. two native zbondd (buyer, seller) with --node: own replay of the forum chain, genesis pinned in the home"
for n in buyer seller; do "$BIN_DIR/zbond-chat" --home "$D/$n" --relay "$D/relay" init > "$D/$n.id"; done
start buyer "$BPORT"; start seller "$SPORT"; started buyer seller

step "4. the deals (driver)"
drv run "$BPORT" "$SPORT" "$D/buyer.log" "$D/seller.log" 2>&1 | tee "$D/run.log"
grep -q '^ZBONDD SEALED E2E OK' "$D/run.log"

step "5. the genesis is pinned in each zbondd home"
for n in buyer seller; do
  [ -s "$D/$n/forum-genesis.pin" ] && cmp -s "$D/$n/forum-genesis.cbor" "$D/demo/genesis.cbor" \
    || { echo "FAIL: $n has no pinned forum genesis" >&2; exit 1; }
done
echo "pinned: $(cat "$D/buyer/forum-genesis.pin")"
echo
echo "ZBONDD SEALED E2E PASSED (work dir $D)"
