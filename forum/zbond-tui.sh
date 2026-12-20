#!/usr/bin/env bash
# One command for the ZBOND terminal app on the public Zcash testnet, connected to https://zbond.cc:
#   forum/zbond-tui.sh            (GATE=https://other.gateway  HOME_DIR=…  RELAY_DIR=…)
# Starts a local gateway (zbond-webgate) that syncs with the public one, then opens zbondd's clickable window.
# The first run creates the account by itself; pick a nickname on Home, the wallet is on My profile.
#   forum/zbond-tui.sh --restore  sign in with the 64-character recovery key of an existing account (web or desktop);
#                                 the account now on this computer is kept in HOME_DIR.bak-<time>
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
BIN="${BIN:-$here/target/release}"
GATE="${GATE:-https://zbond.cc}"
HOME_DIR="${HOME_DIR:-$HOME/zbond-home}"
RELAY_DIR="${RELAY_DIR:-$HOME/zbond-relay}"
PORT="${GATE_PORT:-8791}"
if [ "${1:-}" = --restore ]; then
  shift
  read -rsp "Recovery key (64 characters, input hidden): " key; echo
  key="$(printf %s "$key" | tr -d ' \t\r\n-' | tr 'A-F' 'a-f')"
  [[ "$key" =~ ^[0-9a-f]{64}$ ]] || { echo "that is not a recovery key: 64 characters 0-9 a-f expected" >&2; exit 1; }
  if [ -e "$HOME_DIR/seed" ]; then
    bak="$HOME_DIR.bak-$(date +%Y%m%d-%H%M%S)"; mv "$HOME_DIR" "$bak"
    echo "the account that was on this computer is kept in $bak" >&2
  fi
  [ -x "$BIN/zbond-chat" ] || (cd "$here" && cargo build -q --release -p zbond-chat)
  id="$("$BIN/zbond-chat" --home "$HOME_DIR" --relay "$RELAY_DIR" init --seed "$key")"; unset key
  echo "signed in: account $id" >&2
fi
if [ ! -x "$BIN/zbondd" ] || [ ! -x "$BIN/zbond-webgate" ] || [ ! -x "$BIN/zbond-testnet" ]; then
  echo "building zbondd and zbond-webgate (once)…" >&2
  (cd "$here" && cargo build -q --release -p zbond-webgate -p zbond-testnet -p zbondd --features zbondd/zcash)
fi
# A port held by an earlier zbondd / zbond-webgate: stop it. Held by another program (or by one we cannot see):
# leave it alone and take the next free port.
busy() { ss -ltnH "sport = :$1" 2>/dev/null | grep -q .; }
take_port() {
  local p=$1 pid
  for pid in $(ss -ltnpH "sport = :$p" 2>/dev/null | grep -o 'pid=[0-9]*' | cut -d= -f2 | sort -u); do
    case "$(cat "/proc/$pid/comm" 2>/dev/null)" in
      zbondd|zbond-webgate) echo "stopping the running $(cat "/proc/$pid/comm") (pid $pid) on port $p" >&2; kill "$pid" ;;
    esac
  done
  for _ in $(seq 1 25); do busy "$p" || break; sleep 0.2; done
  while busy "$p"; do p=$((p + 1)); done
  echo "$p"
}
ZPORT=8787; prev=""; for a in "$@"; do [ "$prev" = --port ] && ZPORT="$a"; prev="$a"; done
ZPORT="$(take_port "$ZPORT")"; PORT="$(take_port "$PORT")"
mkdir -p "$RELAY_DIR"
# Free test coins: with a funder wallet on this machine (FAUCET_WALLET, a zbond-testnet wallet holding TAZ) the local
# gateway pays FAUCET_ZAT to each new address itself; without one the button asks $GATE's faucet.
FAUCET_WALLET="${FAUCET_WALLET:-$HOME/.zbond-demo/funder.wallet.json}"
FAUCET_ZAT="${FAUCET_ZAT:-1500000}"
faucet=(); FAUCET_URL="$GATE"
if [ -f "$FAUCET_WALLET" ] && [ -x "$BIN/zbond-testnet" ]; then
  export FUNDER_WALLET="$FAUCET_WALLET" ZBOND_TESTNET_BIN="$BIN/zbond-testnet" LWD=https://testnet.zec.rocks:443
  faucet=(--network test --faucet-cmd "$here/web/tests/faucet-testnet.sh" --faucet-zat "$FAUCET_ZAT")
  FAUCET_URL="http://127.0.0.1:$PORT"
fi
log="$RELAY_DIR/../zbond-webgate.log"
"$BIN/zbond-webgate" --listen "127.0.0.1:$PORT" --relay "$RELAY_DIR" --upstream "$GATE" --node-upstream "$GATE" "${faucet[@]}" > "$log" 2>&1 &
gate=$!
trap 'kill $gate 2>/dev/null || true' EXIT
sleep 1
kill -0 $gate 2>/dev/null || { echo "zbond-webgate did not start, see $log" >&2; exit 1; }
"$BIN/zbondd" --home "$HOME_DIR" --relay "$RELAY_DIR" \
  --zcash-lightwalletd https://testnet.zec.rocks:443 --zcash-network test --faucet-url "$FAUCET_URL" \
  --node "http://127.0.0.1:$PORT/node" --price-url "$GATE/rate.json" --port "$ZPORT" "$@"
