#!/usr/bin/env bash
# UI walkthrough (web/tests/walk.js) on the live regtest: buyer, seller and arbiter each in a browser with its own secure
# window; screenshots in OUT.
#   web/tests/walk.sh [WORK_DIR]     env: STOP=<step>, SLOW=<ms>, MIRROR=1 (bob on a second, mirrored gateway), CHECK=1 (with MIRROR: bob double-checks payments via the first),
#                                    SEALED=1 (default: sealed arbiter seat, a forum chain, the arbiter drawn by lot;
#                                    SEALED=0: the parties name the arbiter, no forum chain),
#                                    DISPUTE=1 (dispute and refund), NATIVE_JUDGE=1 (the arbiter on the desktop zbondd),
#                                    APPROVE=page (D-99: everyone approves in the Approvals panel inside the app page),
#                                    MALLORY=1 (each browser reaches the gateway through web/tests/mallory.py, a passive
#                                    observer with one address per person; her report: WORK_DIR/mallory.txt),
#                                    MALLORY=active (she also corrupts relay reads and tries to erase, replace, forge
#                                    and replay relay files through the gateway; any success is HARM and fails the walk),
#                                    CENSOR=1 (a censoring forum-chain leader: alice's app must show it with proof),
#                                    PACK=1 (doc 56 §3б: the gateway keeps b/ in its journal WORK_DIR/pack; the desktop
#                                    zbondd get their own relay folder and gateway, --upstream to the first),
#                                    NET=test (the public Zcash testnet: LWD, default https://testnet.zec.rocks:443;
#                                    FUNDER_WALLET, a zbond-testnet wallet with TAZ, pays the "free test coins" button;
#                                    the price is 0.01 TAZ; real ~75 s blocks, so a run takes about an hour)
set -euo pipefail
export SEALED="${SEALED:-1}"
# CENSOR=1 (А-99): the forum chain's leader takes name registrations, signs receipts for them and never includes
# them; alice's app must say so with the proof. The walk ends there.
[ -n "${CENSOR:-}" ] && export CENSOR_TYPES=0x0100,0x0101 ZKF_TEST_CENSOR=1
here="$(cd "$(dirname "$0")" && pwd)"; forum="$here/../.."
. "$here/../../deploy/legacy-env.sh"
zbond_legacy_env ZBOND_TESTNET_BIN ZBOND_REGTEST_BIN ZBOND_REGTEST_DATA ZBOND_DEMO_BEACON_K
BIN="${BIN_DIR:-$forum/target/debug}"
# `cargo test -p zbondd` leaves a zbondd without the zcash feature; the desktop arbiters would then hang the walk at the start
if grep -q 'built without the `zcash` feature' "$BIN/zbondd"; then
  echo "walk: $BIN/zbondd is built without the zcash feature: cargo build -p zbondd --features zcash" >&2; exit 2
fi
W="${1:-${TMPDIR:-/tmp}/zbond-walk}"
export REGTEST_DIR="$forum/regtest"
export NET="${NET:-regtest}"
if [ "$NET" = test ]; then
  : "${FUNDER_WALLET:?NET=test needs FUNDER_WALLET (a zbond-testnet wallet with TAZ)}"
  LWD="${LWD:-https://testnet.zec.rocks:443}"; LWDURL="$LWD"
  export FUNDER_WALLET LWD ZBOND_TESTNET_BIN="${ZBOND_TESTNET_BIN:-$BIN/zbond-testnet}"
  faucet=(--faucet-cmd "$here/faucet-testnet.sh" --faucet-zat "${FAUCET_ZAT:=3000000}")
else
  . "$REGTEST_DIR/env.sh"; LWD="127.0.0.1:${LWD_GRPC_PORT:-9067}"; LWDURL="http://$LWD"
  faucet=(--faucet-cmd "$here/faucet-regtest.sh" --faucet-zat "${FAUCET_ZAT:=150000000}")
fi
export FAUCET_ZAT
rm -rf "$W"; mkdir -p "$W/relay"
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT
GPORT=${GPORT:-8790}
# MIRROR=1: bob uses a second gateway with its own relay; the two gateways mirror each other (А-47)
# SEALED=1: the gateway passes /node to a forum chain that walk.js starts once the judge has keys (chain-up.sh)
if [ "$SEALED" = 1 ]; then
  for b in zbond zbond-node; do [ -x "$BIN/$b" ] || { echo "walk: $BIN/$b missing: cargo build -p zbond-devnet --features zbond-devnet/testnet" >&2; exit 2; }; done
  # without the testnet feature zbond has no lightwalletd: the validators could not read the lottery's Zcash block
  if grep -q "build zbond with --features testnet" "$BIN/zbond"; then
    echo "walk: $BIN/zbond was built without --features zbond-devnet/testnet (needed by SEALED=1, the default)" >&2; exit 2
  fi
fi
nodep=(); if [ "${SEALED:-0}" = 1 ]; then export NODE_PORT=$((GPORT+50)) CHAIN_DIR="$W/chain"; nodep=(--node-port "$NODE_PORT"); fi
mir=(); [ -n "${MIRROR:-}" ] && mir=(--mirror "http://127.0.0.1:$((GPORT+1))" --mirror-secs 1)
# PACK=1: the journal; the desktop zbondd (they read a folder) sit behind a gateway of their own that syncs with it
pk=(); NR="$W/relay"
if [ -n "${PACK:-}" ]; then
  pk=(--pack "$W/pack" --pack-batch-secs "${PACK_SECS:-2}"); NR="$W/relay-n"; mkdir -p "$NR"
  "$BIN/zbond-webgate" --listen 127.0.0.1:$((GPORT+2)) --relay "$NR" --upstream "http://127.0.0.1:$GPORT" --mirror-secs 1 \
    > "$W/gate-n.log" 2>&1 & pids+=($!)
fi
# walk.js wipes these mid-run (the relay-wiped scene: local-up from scratch with accounts kept in the browser)
export WALK_RELAYS="$W/relay $NR $W/relay-b"
"$BIN/zbond-webgate" --listen 127.0.0.1:$GPORT --relay "$W/relay" --static "$forum/web/dist" \
  --lightwalletd "$LWD" --network "$NET" "${mir[@]}" "${nodep[@]}" "${pk[@]}" \
  "${faucet[@]}" --trust-forwarded > "$W/gate.log" 2>&1 & pids+=($!)
if [ -n "${MIRROR:-}" ]; then
  mkdir -p "$W/relay-b"
  "$BIN/zbond-webgate" --listen 127.0.0.1:$((GPORT+1)) --relay "$W/relay-b" --static "$forum/web/dist" \
    --lightwalletd "$LWD" --network "$NET" --mirror "http://127.0.0.1:$GPORT" --mirror-secs 1 "${nodep[@]}" > "$W/gate-b.log" 2>&1 & pids+=($!)
  export GATE_B="http://localhost:$((GPORT+1))"
  # CHECK=1: bob also double-checks every payment through the first gateway's lightwalletd (А-57.3)
  [ -n "${CHECK:-}" ] && export CHECK_B="http://localhost:$GPORT"
fi
if [ "${NATIVE_JUDGE:-0}" = 1 ]; then
  "$BIN/zbond-chat" --home "$W/judge" --relay "$NR" init > "$W/judge.id"
  mkfifo "$W/judge.log.in"
  ( exec 3<>"$W/judge.log.in"; exec "$BIN/zbondd" --home "$W/judge" --relay "$NR" --port 8802 \
      --zcash-lightwalletd "$LWD" --zcash-network "$NET" \
      ${NODE_PORT:+--node "http://127.0.0.1:$NODE_PORT"} <&3 > "$W/judge.log" 2>&1 ) & pids+=($!)
fi
if [ "${SEALED:-0}" = 1 ]; then
  # two more arbiters in the draw (the rules need 3): desktop zbondd driven over their API, ports 8803 and 8804
  for k in 3 4; do
    "$BIN/zbond-chat" --home "$W/arb$k" --relay "$NR" init > "$W/arb$k.id"
    mkfifo "$W/arb$k.log.in"
    ( exec 3<>"$W/arb$k.log.in"; exec "$BIN/zbondd" --home "$W/arb$k" --relay "$NR" --port 880$k \
        --zcash-lightwalletd "$LWD" --zcash-network "$NET" --node "http://127.0.0.1:$NODE_PORT" <&3 > "$W/arb$k.log" 2>&1 ) & pids+=($!)
  done
  export ARB_DIR="$W"
fi
if [ -n "${MALLORY:-}" ]; then
  python3 "$here/mallory.py" proxy "$W/mallory.jsonl" $GPORT alice=$((GPORT+10)) bob=$((GPORT+11)) judge=$((GPORT+12)) \
    > "$W/mallory.log" 2>&1 & pids+=($!)
  export GATE_A="http://localhost:$((GPORT+10))" GATE_J="http://localhost:$((GPORT+12))"
  [ -n "${MIRROR:-}" ] || export GATE_B="http://localhost:$((GPORT+11))"
fi
sleep 2
LWD="$LWDURL" ZBOND_TESTNET_BIN="${ZBOND_TESTNET_BIN:-$BIN/zbond-testnet}" node "$here/walk.js" "http://localhost:$GPORT" 8802 "$W/judge.log" "${OUT:-$W/shots}" 2>&1 | tee "$W/run.log"
grep -q '^WALK OK' "$W/run.log"
if [ -n "${MALLORY:-}" ]; then python3 "$here/mallory.py" report "$W" > /dev/null || { grep -E "LEAK|HARM" "$W/mallory.txt"; exit 1; }; echo "MALLORY: $W/mallory.txt"; fi
