#!/usr/bin/env bash
# Forum devnet chain for the web walk with a SEALED arbiter seat (А-60.1): genesis with the D-84 escrow config, the
# arbiters registered from their public keys (the judge, a zbondd in a browser, and two more zbondd; the escrow rules
# need at least 3 arbiters), a leader node, and the three demo
# validators doing what they owe from their own replay every 2 s (`zbond escrow auto`: ack seals, vote the lottery
# beacon, release pieces to the assigned arbiter). Only these zbondd are in the draw. Runs until killed.
#   web/tests/chain-up.sh DIR KEYS_JSON[,KEYS_JSON…] PORT     (needs the regtest: regtest/env.sh)
# ZKF_BLOCK_MS: forum block time (default 500; the server package runs 3000, deploy/web-testnet/chain-init.sh)
# KEYS_JSON: one file per arbiter, `{"ed_pk","mldsa_pk","ek","x_pk"}` (hex), as zbondd's GET /api/profile → "keys".
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; forum="$here/../.."
BIN="${BIN_DIR:-$forum/target/debug}"
D="$1"; KEYS="$2"; PORT="$3"
export REGTEST_DIR="$forum/regtest"
NET="${NET:-regtest}"
if [ "$NET" = test ]; then
  # the public testnet (walk.sh NET=test): its tip, its lightwalletd; blocks come in bursts, so the lottery block z
  # waits 12 blocks, not 3 (А-70), and nothing is mined here
  LWD_URL="$LWD"; export ZBOND_DEMO_BEACON_K="${ZBOND_DEMO_BEACON_K:-12}"
else
  . "$REGTEST_DIR/env.sh"
fi
NODE="http://127.0.0.1:$PORT"
mkdir -p "$D"
zbond() { "$BIN/zbond" --demo "$D/demo" --node "$NODE" "$@"; }
if [ "$NET" = test ]; then
  tip() { "$ZBOND_TESTNET_BIN" --network test --lightwalletd "$LWD_URL" info | awk '$1=="tip"{print $2}'; }
else
  tip() { rpc_result getblockcount; }
fi
# the chain's Zcash view (mock) mirrors the regtest tip: the lottery beacon height z is a regtest height
zc_sync() {
  local cur want; want="$(tip)"
  cur="$(curl -s "$NODE/status" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["mock_zc_tip"])')"
  [ "$want" -gt "$cur" ] || return 0
  curl -s -X POST -H 'content-type: application/json' -d "{\"n\": $((want - cur))}" "$NODE/zc/mine" >/dev/null
}
python3 -I - "$KEYS" > "$D/extra-arbiters.json" <<'PY'
import json, sys
ks = [json.load(open(f)) for f in sys.argv[1].split(",")]
print(json.dumps([{x: k[x] for x in ("ed_pk", "mldsa_pk", "ek", "x_pk")} for k in ks]))
PY
ZBOND_EXTRA_ARBITERS="$D/extra-arbiters.json" ZBOND_ONLY_EXTRA_ARBITERS=1 ZBOND_DEMO_EPOCH_LEN="${ZBOND_DEMO_EPOCH_LEN:-100000}" \
  zbond genesis --seed "zbond-walk-$(date +%s)" --escrow-sealed | head -n 2
"$BIN/zbond-node" --data "$D/node" --genesis "$D/demo/genesis.cbor" --keys "$D/demo" --port "$PORT" --block-ms "${ZKF_BLOCK_MS:-500}" \
  --zc-mine-per-block 0 --zc-start-tip "$(tip)" ${CENSOR_TYPES:+--censor-types "$CENSOR_TYPES"} > "$D/node.log" 2>&1 &
node_pid=$!
trap 'kill $node_pid 2>/dev/null || true' EXIT
for _ in $(seq 200); do zbond status >/dev/null 2>&1 && break; sleep 0.2; done
echo "CHAIN UP on $NODE"
# the chain's Zcash view follows the regtest tip every second, not once per validator round (~1.5 min): the walk mines
# blocks of its own (confirmations), and a view lagging by ≥ beacon_k blocks puts z = zc_tip + beacon_k on a block
# that already exists, which every honest seat refuses to vote for (STALE, А-38.1) and the dispute waits forever
if [ "$NET" = test ]; then
  # the public testnet: the very loop the server package runs (deploy/web-testnet/zbond-validators.sh: zc view sync every
  # 10 s + `zbond escrow auto` of the three validators), so this walk checks the server's validators end to end
  CHAIN_DIR="$D" BIN_DIR="$BIN" NODE_PORT="$PORT" LWD="$LWD_URL" "$forum/deploy/web-testnet/zbond-validators.sh" \
    >> "$D/validators.log" 2>&1 &
  val_pid=$!
  trap 'kill $node_pid $val_pid 2>/dev/null || true' EXIT
  wait "$node_pid"; exit 0
fi
( while kill -0 "$node_pid" 2>/dev/null; do zc_sync || true; sleep 1; done ) &
sync_pid=$!
trap 'kill $node_pid $sync_pid 2>/dev/null || true' EXIT
while kill -0 "$node_pid" 2>/dev/null; do
  out=""
  for v in 0 1 2; do
    out+="$(zbond escrow auto --validator "validator$v" --lightwalletd "$LWD_URL" --network "$NET" 2>&1 || true)"$'\n'
  done
  printf '%s' "$out" | grep -v '^$' | sed "s/^/[$(date +%T)] /" >> "$D/validators.log" || true
  # the beacon block z is not mined yet: mine one (the walk's regtest has no miner of its own)
  if [ "$NET" != test ] && printf '%s' "$out" | grep -q NOT_YET; then "$REGTEST_DIR/mine.sh" 1 > /dev/null 2>&1 || true; fi
  sleep 2
done
