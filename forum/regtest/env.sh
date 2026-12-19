# Shared settings for the regtest scripts. Sourced, not executed.
# Every value can be overridden from the environment.

REGTEST_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$REGTEST_DIR/../deploy/legacy-env.sh"
zbond_legacy_env ZBOND_REGTEST_DATA ZBOND_REGTEST_BIN ZBOND_REGTEST_SEED ZBOND_REGTEST_WALLET ZBOND_REGTEST_MINER_ADDRESS ZBOND_TESTNET_BIN ZBOND_BIN ZBOND_DEMO ZBOND_NODE

# Data dir: chain state, lightwalletd cache, wallet, logs, pids.
ZBOND_REGTEST_DATA="${ZBOND_REGTEST_DATA:-${TMPDIR:-/tmp}/zbond-regtest}"
# Dir with zebrad, lightwalletd, zingo-cli. Falls back to PATH.
ZBOND_REGTEST_BIN="${ZBOND_REGTEST_BIN:-}"

ZEBRA_RPC_PORT="${ZEBRA_RPC_PORT:-18232}"
ZEBRA_P2P_PORT="${ZEBRA_P2P_PORT:-18344}"
LWD_GRPC_PORT="${LWD_GRPC_PORT:-9067}"
LWD_HTTP_PORT="${LWD_HTTP_PORT:-9068}"

# NU7 activation height; must match zebrad-regtest.toml (NU7 = 1).
# The patched zingo-cli reads it (see README).
export ZINGO_REGTEST_NU7="${ZINGO_REGTEST_NU7:-1}"

# Regtest-only test seed (the well-known BIP-39 test vector). Never use with real funds.
ZBOND_REGTEST_SEED="${ZBOND_REGTEST_SEED:-abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art}"

ZEBRA_RPC_URL="http://127.0.0.1:${ZEBRA_RPC_PORT}"
LWD_URL="http://127.0.0.1:${LWD_GRPC_PORT}"

bin() {
  if [ -n "$ZBOND_REGTEST_BIN" ] && [ -x "$ZBOND_REGTEST_BIN/$1" ]; then
    echo "$ZBOND_REGTEST_BIN/$1"
  elif command -v "$1" >/dev/null 2>&1; then
    command -v "$1"
  else
    echo "error: $1 not found (set ZBOND_REGTEST_BIN)" >&2
    return 1
  fi
}

# JSON-RPC call to zebrad: rpc <method> [json-params]
rpc() {
  local method="$1" params="${2:-[]}"
  curl -sS --noproxy '*' --max-time 600 -H 'content-type: application/json' \
    --data "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"${method}\",\"params\":${params}}" \
    "$ZEBRA_RPC_URL"
}

# rpc_result <method> [params]: prints .result, fails on .error
rpc_result() {
  rpc "$@" | python3 -c '
import json,sys
r=json.load(sys.stdin)
if r.get("error"): sys.exit("rpc error: "+json.dumps(r["error"]))
x=r["result"]
print(x if isinstance(x,(str,int)) else json.dumps(x))'
}

# zingo-cli against the local lightwalletd, wallet in $ZBOND_REGTEST_DATA/wallet.
zingo() {
  "$(bin zingo-cli)" --chain regtest --server "$LWD_URL" \
    --data-dir "$ZBOND_REGTEST_DATA/wallet" "$@"
}

pid_alive() { [ -f "$1" ] && kill -0 "$(cat "$1")" 2>/dev/null; }
