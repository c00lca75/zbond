#!/usr/bin/env bash
# А-76: a home gateway reaches its upstream through a SOCKS5 proxy (Tor), by name: the public gateway never sees
# the user's IP and the name is never looked up locally. A stub proxy maps every name to 127.0.0.1.
#   web/tests/proxy.sh [path/to/zbond-webgate] [path/to/zbond-chat]   (run from forum/; prints PROXY OK)
set -euo pipefail
GATE="${1:-target/debug/zbond-webgate}"; CHAT="${2:-target/debug/zbond-chat}"; D="$(mktemp -d)"; mkdir -p "$D/a" "$D/b"
here="$(cd "$(dirname "$0")" && pwd)"
P=$((20000 + RANDOM % 20000)); A=$((P + 1)); B=$((P + 2))
python3 -I "$here/socks5-stub.py" $P "$D/socks.log" & SP=$!
"$GATE" --listen 127.0.0.1:$B --relay "$D/b" > "$D/b.log" 2>&1 & GB=$!
"$GATE" --listen 127.0.0.1:$A --relay "$D/a" --upstream "http://gate-b.test:$B" --mirror-secs 1 \
  --proxy "socks5h://127.0.0.1:$P" > "$D/a.log" 2>&1 & GA=$!
trap 'kill $SP $GA $GB 2>/dev/null; rm -rf "$D"' EXIT
sleep 1
"$CHAT" --home "$D/u" --relay "$D/a" init > /dev/null
for _ in $(seq 40); do [ -n "$(find "$D/b/b" -type f 2>/dev/null)" ] && break; sleep 0.25; done
[ -n "$(find "$D/b/b" -type f 2>/dev/null)" ] || { echo "FAIL: nothing reached the upstream"; cat "$D/a.log"; exit 1; }
grep -q "^CONNECT gate-b.test:$B$" "$D/socks.log" || { echo "FAIL: upstream not dialled by name through the proxy"; exit 1; }
grep -q REFUSED "$D/socks.log" && { echo "FAIL: an address, not a name, was sent"; exit 1; }
echo PROXY OK
