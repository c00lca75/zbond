#!/usr/bin/env bash
# Web ↔ native parity e2e on a live regtest or the public testnet (NET=test) (D-88): buyer = zkfd in Chromium, seller + arbiter = native zkfd.
# Needs: regtest up (forum/regtest/up.sh), web/dist built (web/build.sh), target/debug/{zkfd (--features zcash),
# zkf-chat,zkf-webgate}, Playwright (require('playwright')).
#   web/tests/mixed-escrow.sh [WORK_DIR]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; forum="$here/../.."
BIN="${BIN_DIR:-$forum/target/debug}"
W="${1:-${TMPDIR:-/tmp}/zkf-web-mixed}"
export REGTEST_DIR="$forum/regtest"
# NET=test: public testnet (LWD, FUNDER_WALLET required); default: the local regtest
export NET="${NET:-regtest}"
if [[ "$NET" == test ]]; then
  LWD="${LWD:-https://testnet.zec.rocks:443}"; : "${FUNDER_WALLET:?a zkf-testnet wallet with testnet ZEC}"
  export FUNDER_WALLET ZKF_TESTNET_BIN="$BIN/zkf-testnet"
else
  . "$REGTEST_DIR/env.sh"; LWD="127.0.0.1:${LWD_GRPC_PORT:-9067}"
fi
rm -rf "$W"; mkdir -p "$W/relay"
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; }
trap cleanup EXIT

GPORT=${GPORT:-8790}
"$BIN/zkf-webgate" --listen 127.0.0.1:$GPORT --relay "$W/relay" --static "$forum/web/dist" \
  --lightwalletd "$LWD" --network "$NET" > "$W/gate.log" 2>&1 & pids+=($!)
for n in seller arbiter; do "$BIN/zkf-chat" --home "$W/$n" --relay "$W/relay" init > "$W/$n.id"; done
start() { # name port
  mkfifo "$W/$1.log.in"
  # the trusted window: console lines come from the FIFO (written by the test), output to the log
  ( exec 3<>"$W/$1.log.in"; exec "$BIN/zkfd" --home "$W/$1" --relay "$W/relay" --port "$2" \
      --zcash-lightwalletd "$LWD" --zcash-network "$NET" <&3 > "$W/$1.log" 2>&1 ) & pids+=($!)
}
start seller 8801; start arbiter 8802
sleep 2
for n in seller arbiter; do   # fail fast instead of waiting on a daemon that already exited
  if grep -q "built without the \`zcash\` feature" "$W/$n.log" || ! grep -q "pair=" "$W/$n.log"; then
    echo "FAIL: $n zkfd did not start:"; cat "$W/$n.log"; exit 1
  fi
done
SHOT="$W/web-deal.png" node "$here/mixed-escrow.js" "http://localhost:$GPORT" 8801 8802 "$W/seller.log" "$W/arbiter.log" 2>&1 | tee "$W/run.log"
grep -q '^MIXED ESCROW E2E OK' "$W/run.log"
