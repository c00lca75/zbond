#!/usr/bin/env bash
# А-73.8: what reaches the node or Zcash (`/node/submit`, lightwalletd `SendTransaction`) has its own rate per address.
#   web/tests/submit-rate.sh [path/to/zbond-webgate]   (run from forum/; prints SUBMIT RATE OK)
set -euo pipefail
BIN="${1:-target/debug/zbond-webgate}"; D="$(mktemp -d)"
PORT=$((20000 + RANDOM % 20000)); DEAD=$((PORT + 1))   # nothing listens on DEAD: an allowed submit gets 503 (node not running)
"$BIN" --listen 127.0.0.1:$PORT --relay "$D" --node-port $DEAD --submit-per-min 3 > "$D/log" 2>&1 & G=$!
trap 'kill $G 2>/dev/null; rm -rf "$D"' EXIT
U=http://127.0.0.1:$PORT
for _ in $(seq 50); do curl -s -o /dev/null "$U/gate.json" && break; sleep 0.1; done
c() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
want() { [ "$1" = "$2" ] || { echo "FAIL: $3: HTTP $1, want $2"; exit 1; }; }
for i in 1 2 3; do want "$(c -X POST -d '{"env":"00"}' "$U/node/submit")" 503 "submit $i (node down)"; done
want "$(c -X POST -d '{"env":"00"}' "$U/node/submit")" 429 "submit 4 over the rate"
want "$(c "$U/node/status")" 503 "reads are not limited"
body="$(curl -s -X POST -d '{"env":"00"}' "$U/node/submit")"
case "$body" in *"node unavailable"*|*"too many"*) ;; *) echo "FAIL: body $body"; exit 1;; esac
echo SUBMIT RATE OK
