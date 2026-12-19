#!/usr/bin/env bash
# А-72: the relay quota counts what is stored. A rename over a file used to leave the replaced bytes counted, so a
# writer could pump the counter to "quota exceeded" (507 for everyone) with nothing stored.
# The files are staging names in `b/` (`*.tmp`): since А-111 the relay is the blob folder and nothing else, and a
# plain write can put arbitrary bytes there only under a staging name.
#   web/tests/relay-quota.sh [path/to/zbond-webgate]   (run from forum/; prints QUOTA OK)
set -euo pipefail
BIN="${1:-target/debug/zbond-webgate}"; D="$(mktemp -d)"; mkdir -p "$D/relay/b"
PORT=$((20000 + RANDOM % 20000))
"$BIN" --listen 127.0.0.1:$PORT --relay "$D/relay" --relay-quota-mb 1 --write-per-min 0 > "$D/log" 2>&1 & G=$!
trap 'kill $G 2>/dev/null; rm -rf "$D"' EXIT
U=http://127.0.0.1:$PORT/relay
for _ in $(seq 50); do curl -s -o /dev/null "$U/list?p=b" && break; sleep 0.1; done
head -c 300000 /dev/urandom > "$D/f"
c() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
want() { [ "$1" = "$2" ] || { echo "FAIL: $3: HTTP $1, want $2"; exit 1; }; }
want "$(c -X PUT --data-binary @"$D/f" "$U/write?p=b/a.tmp")" 200 "write a"
for i in 1 2 3 4 5; do
  want "$(c -X PUT --data-binary @"$D/f" "$U/write?p=b/b.tmp")" 200 "write b ($i)"
  want "$(c -X POST "$U/rename?from=b/b.tmp&to=b/a.tmp")" 200 "rename b over a ($i)"
done
want "$(c -X PUT --data-binary @"$D/f" "$U/write?p=b/c.tmp")" 200 "write c with 300 KB of 1 MB stored"
want "$(c -X POST "$U/unlink?p=b/c.tmp")" 200 "unlink c"
want "$(c -X PUT --data-binary @"$D/f" "$U/write?p=b/d.tmp")" 200 "write d after unlink"
echo "QUOTA OK"
