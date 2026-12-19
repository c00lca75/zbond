#!/usr/bin/env bash
# Start a local Zcash Regtest: zebrad + lightwalletd + a zingo-cli wallet.
# Idempotent: running services are reused, chain data and the wallet are kept.
#
# Usage: up.sh [DATA_DIR] [MIN_HEIGHT]
#   DATA_DIR    default $ZBOND_REGTEST_DATA or ${TMPDIR:-/tmp}/zbond-regtest
#   MIN_HEIGHT  mine up to this height (default 110 = coinbase maturity 100 + margin)
# Env: ZBOND_REGTEST_BIN (dir with zebrad, lightwalletd, zingo-cli), ports: see env.sh.
#      ZBOND_REGTEST_WALLET=0 skips the wallet; coinbase then goes to
#      ZBOND_REGTEST_MINER_ADDRESS (default: Zebra's built-in regtest UA).
set -euo pipefail
[ $# -ge 1 ] && export ZBOND_REGTEST_DATA="$1"
. "$(dirname "$0")/env.sh"
MIN_HEIGHT="${2:-110}"
D="$ZBOND_REGTEST_DATA"
mkdir -p "$D"/{zebra-state,lwd,wallet,logs}

ZEBRAD="$(bin zebrad)"
LWD="$(bin lightwalletd)"
ZEBRA_DEFAULT_UA=uregtest1efxggx6lduhm2fx5lnrhxv7h7kpztlpa3ahf3n4w0q0zj5epj4av9xjq6ljsja3xk8z7rzd067kc7mgpy9448rdfzpfjz5gq389zdmpgnk6rp4ykk0xk6cmqw6zqcrnmsuaxv3yzsvcwsd4gagtalh0uzrdvy03nhmltjz2eu0232qlcs0zvxuqyut73yucd9gy5jaudnyt7yqhgpqv

wait_for() { # wait_for <seconds> <description> <command...>
  local t="$1" what="$2"; shift 2
  for _ in $(seq "$t"); do "$@" >/dev/null 2>&1 && return 0; sleep 1; done
  echo "timeout waiting for $what" >&2; return 1
}

miner_address() {
  if [ -n "${ZBOND_REGTEST_MINER_ADDRESS:-}" ]; then echo "$ZBOND_REGTEST_MINER_ADDRESS"
  elif [ -s "$D/wallet_ua" ]; then cat "$D/wallet_ua"
  else echo "$ZEBRA_DEFAULT_UA"; fi
}

start_zebrad() {
  sed -e "s|@DATA@|$D|g" -e "s|@RPC_PORT@|$ZEBRA_RPC_PORT|g" \
      -e "s|@P2P_PORT@|$ZEBRA_P2P_PORT|g" -e "s|@MINER_ADDRESS@|$(miner_address)|g" \
      "$REGTEST_DIR/zebrad-regtest.toml" > "$D/zebrad.toml"
  setsid nohup "$ZEBRAD" -c "$D/zebrad.toml" start < /dev/null >> "$D/logs/zebrad.log" 2>&1 &
  echo $! > "$D/zebrad.pid"
  echo "zebrad started (pid $!)"
  wait_for 120 "zebrad RPC" rpc_result getblockcount
}

stop_pid() {
  local p="$1"
  pid_alive "$p" || return 0
  kill "$(cat "$p")"
  for _ in $(seq 30); do pid_alive "$p" || break; sleep 1; done
  pid_alive "$p" && kill -9 "$(cat "$p")"
  rm -f "$p"
}

# --- zebrad ----------------------------------------------------------------
if pid_alive "$D/zebrad.pid"; then
  echo "zebrad already running (pid $(cat "$D/zebrad.pid"))"
  wait_for 120 "zebrad RPC" rpc_result getblockcount
else
  start_zebrad
fi
# lightwalletd needs a block past genesis to start.
[ "$(rpc_result getblockcount)" -ge 1 ] || python3 -I "$REGTEST_DIR/mine-gbt.py" 1 "$ZEBRA_RPC_URL" >/dev/null

# --- lightwalletd ----------------------------------------------------------
# Local regtest only: plaintext gRPC, zebrad JSON-RPC without auth
# (lightwalletd wants some user/password; zebrad ignores them).
LWD_FLAGS=(
  --no-tls-very-insecure
  --grpc-bind-addr "127.0.0.1:$LWD_GRPC_PORT"
  --http-bind-addr "127.0.0.1:$LWD_HTTP_PORT"
  --rpchost 127.0.0.1 --rpcport "$ZEBRA_RPC_PORT"
  --rpcuser zbond --rpcpassword zbond
  --data-dir "$D/lwd"
  --log-file "$D/logs/lightwalletd.log"
  --log-level 4
)
start_lwd() {
  cd "$D/lwd"
  setsid nohup "$LWD" "${LWD_FLAGS[@]}" < /dev/null >> "$D/logs/lightwalletd.stdout" 2>&1 &
  echo $! > "$D/lightwalletd.pid"
  cd - >/dev/null
  echo "lightwalletd started (pid $(cat "$D/lightwalletd.pid"))"
  wait_for 60 "lightwalletd gRPC" python3 -I "$REGTEST_DIR/lwd-info.py" "127.0.0.1:$LWD_GRPC_PORT"
}
if pid_alive "$D/lightwalletd.pid"; then
  echo "lightwalletd already running (pid $(cat "$D/lightwalletd.pid"))"
else
  start_lwd
fi

# --- wallet ----------------------------------------------------------------
if [ "${ZBOND_REGTEST_WALLET:-1}" = 1 ] && bin zingo-cli >/dev/null 2>&1; then
  if [ ! -f "$D/wallet/zingo-wallet.dat" ]; then
    # Created online with --waitsync: zingo stores "shutdown sync on completion"
    # in the wallet, and later --waitsync calls only return if it is set.
    ZINGO_SEED="$ZBOND_REGTEST_SEED" zingo --birthday 1 --waitsync addresses \
      > "$D/logs/wallet-create.log" 2>&1 || { cat "$D/logs/wallet-create.log" >&2; exit 1; }
    zingo --nosync settings min_confirmations 1 >> "$D/logs/wallet-create.log" 2>&1
  fi
  zingo --nosync addresses 2>/dev/null | grep -oE 'uregtest1[0-9a-z]+' | head -1 > "$D/wallet_ua"
  zingo --nosync t_addresses 2>/dev/null | grep -oE 'tm[0-9A-Za-z]{33}' | head -1 > "$D/wallet_taddr"
  # Coinbase must pay the wallet: restart zebrad once if its config differs.
  if ! grep -q "miner_address = \"$(miner_address)\"" "$D/zebrad.toml"; then
    echo "restarting zebrad with miner_address = wallet UA"
    stop_pid "$D/zebrad.pid"
    start_zebrad
  fi
fi

# --- mine up to MIN_HEIGHT (clean memo, coinbase to miner_address) ---------
H="$(rpc_result getblockcount)"
if [ "$H" -lt "$MIN_HEIGHT" ]; then
  "$REGTEST_DIR/mine.sh" --clean "$((MIN_HEIGHT - H))" >/dev/null
fi
H="$(rpc_result getblockcount)"
wait_for 60 "lightwalletd at height $H" sh -c \
  "python3 -I '$REGTEST_DIR/lwd-info.py' 127.0.0.1:$LWD_GRPC_PORT | grep -q '\"blockHeight\": $H,'"

NU7="$(rpc_result getblockchaininfo | python3 -c '
import json,sys
u=json.load(sys.stdin).get("upgrades",{})
print(next(("%s (height %s)" % (v["status"], v["activationheight"]) for v in u.values() if v.get("name")=="NU7"),"not scheduled"))')"

cat > "$D/ENDPOINTS" <<EOF
lightwalletd=$LWD_URL
zebrad_rpc=$ZEBRA_RPC_URL
tip_height=$H
nu7=$NU7
ironwood_nu6_3=active from height 1
zebrad_pid=$(cat "$D/zebrad.pid")
lightwalletd_pid=$(cat "$D/lightwalletd.pid")
miner_address=$(miner_address)
wallet_ua=$(cat "$D/wallet_ua" 2>/dev/null || true)
wallet_taddr=$(cat "$D/wallet_taddr" 2>/dev/null || true)
data_dir=$D
EOF
cat "$D/ENDPOINTS"
