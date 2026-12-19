#!/usr/bin/env bash
# The web version against the PUBLIC Zcash testnet: gateway → a public testnet lightwalletd (TLS), zbondd in Chromium
# creates an account and a wallet, reads the balance and syncs. No money moves.
#   web/tests/testnet-smoke.sh [WORK_DIR]      (LWD=https://testnet.zec.rocks:443 by default)
# Needs web/dist (web/build.sh), target/debug/zbond-webgate, Playwright.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; forum="$here/../.."
. "$here/../../deploy/legacy-env.sh"
zbond_legacy_env ZBOND_TESTNET_BIN ZBOND_REGTEST_BIN ZBOND_REGTEST_DATA ZBOND_DEMO_BEACON_K
BIN="${BIN_DIR:-$forum/target/debug}"
W="${1:-${TMPDIR:-/tmp}/zbond-web-testnet}"
LWD="${LWD:-https://testnet.zec.rocks:443}"
GPORT=${GPORT:-8791}
rm -rf "$W"; mkdir -p "$W/relay"
"$BIN/zbond-webgate" --listen 127.0.0.1:$GPORT --relay "$W/relay" --static "$forum/web/dist" \
  --lightwalletd "$LWD" --network test > "$W/gate.log" 2>&1 & gp=$!
trap 'kill $gp 2>/dev/null || true' EXIT
for _ in $(seq 1 60); do curl -sf -o /dev/null "http://127.0.0.1:$GPORT/gate.json" && break; sleep 0.5; done
node "$here/testnet-smoke.js" "http://localhost:$GPORT" 2>&1 | tee "$W/run.log"
grep -q '^TESTNET WEB SMOKE OK' "$W/run.log"
