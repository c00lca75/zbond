#!/usr/bin/env bash
# The demo validators of the forum chain on this server (run by zbond-validators.service as zbondweb). Every few seconds
# each of the three does what it owes from its own replay (`zbond escrow auto`): ack the seals, vote the lottery beacon
# (a public testnet block mined after the dispute), release the sealed pieces to the assigned arbiter. The chain's
# Zcash view follows the public testnet tip, so the beacon height is a real testnet height. Same loop as
# web/tests/chain-up.sh with NET=test.
set -u
D="${CHAIN_DIR:-/var/lib/zbond-web/chain}"; BIN="${BIN_DIR:-/opt/zbond-web/bin}"
NODE="http://127.0.0.1:${NODE_PORT:-7691}"; NETWORK="${NETWORK:-test}"; [ "$NETWORK" = main ] && DEF_LWD=https://zec.rocks:443 || DEF_LWD=https://testnet.zec.rocks:443
LWD="${LWD:-$DEF_LWD}"
if [ -z "${ZBOND_DEMO_BEACON_K:-}" ] && [ -n "${ZKF_DEMO_BEACON_K:-}" ]; then
  echo "warning: ZKF_DEMO_BEACON_K is deprecated; use ZBOND_DEMO_BEACON_K" >&2
  ZBOND_DEMO_BEACON_K="$ZKF_DEMO_BEACON_K"
fi
export ZBOND_DEMO_BEACON_K="${ZBOND_DEMO_BEACON_K:-12}"   # testnet blocks come in bursts: the beacon block is 12 blocks ahead (А-70)
zbond() { "$BIN/zbond" --demo "$D/demo" --node "$NODE" "$@"; }
tip() { "$BIN/zbond-testnet" --network "$NETWORK" --lightwalletd "$LWD" info | awk '$1=="tip"{print $2}'; }
zc_sync() {
  local cur want; want="$(tip)"; [[ "$want" =~ ^[0-9]+$ ]] || return 0
  cur="$(curl -s "$NODE/status" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["mock_zc_tip"])')" || return 0
  [[ "$cur" =~ ^[0-9]+$ ]] && [ "$want" -gt "$cur" ] || return 0
  curl -s -X POST -H 'content-type: application/json' -d "{\"n\": $((want - cur))}" "$NODE/zc/mine" >/dev/null
}
last=0
while :; do
  now=$(date +%s); if [ $((now - last)) -ge 10 ]; then zc_sync || true; last=$now; fi
  for v in 0 1 2; do
    zbond escrow auto --validator "validator$v" --lightwalletd "$LWD" --network "$NETWORK" 2>&1 | grep -v '^$' | sed "s/^/validator$v: /" || true
  done
  sleep 3
done
