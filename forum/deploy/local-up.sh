#!/usr/bin/env bash
# The whole thing on your own computer, on the public Zcash testnet: the web app at http://localhost:8790 and the forum
# chain (zbond-node + three demo validators). No root, no systemd: everything runs in this terminal; Ctrl-C stops it.
#   deploy/local-up.sh            (from forum/; data in ~/.zbond-local; the first run builds for ~15 minutes)
# One command starts everything: web app, gateway, forum chain node, validators. The first run asks for one arbiter
# account's keys (My profile → "Copy my arbiter keys"); just Enter = demo arbiters.
# Later runs ask whether to start from scratch ([y/N]); FORCE=1 = yes without asking. Web only: CHAIN=0.
# Arbiters stake ZEC (D-87) on a new chain; STAKE=0 = a chain without stakes, STAKE_MIN = minimal stake in zat.
# NETWORK=main: the Zcash mainnet, real ZEC, deals capped at 0.1 ZEC (D-100); data in ~/.zbond-local-main.
# Needs: Rust with wasm32-wasip1, Node.js 20+, zig (pip install ziglang), python3, curl (see deploy/web-testnet/README.md).
# Listens on 0.0.0.0 (LISTEN=127.0.0.1 to keep it to this computer). Passkeys need localhost or a secure origin: from
# another computer use HTTPS (bootstrap.sh on a server) or the browser flag in deploy/web-testnet/README.md.
set -euo pipefail
. "$(dirname "$0")/legacy-env.sh"
zbond_legacy_env ZBOND_LOCAL ZBOND_EXTRA_ARBITERS ZBOND_ONLY_EXTRA_ARBITERS ZBOND_DEMO_STAKE_MIN ZBOND_DEMO_ELECT_COLD ZBOND_DEMO_EPOCH_LEN ZBOND_DEMO_BEACON_K ZBOND_DEMO_ANCHOR_EVERY
# A keys JSON is ~7 200 characters; a terminal in line mode cuts a typed line at 4 095, so read it with the
# line editor off (-icanon). A path to a file with the JSON works too.
read_long() {  # read_long VAR [TTY]
  local _t="${2:-/dev/stdin}" _old="" _v
  if [ -t 0 ] || [ "$_t" = /dev/tty ]; then _old=$(stty -g < "$_t" 2>/dev/null || true); stty -icanon < "$_t" 2>/dev/null || true; fi
  IFS= read -r _v < "$_t" || true
  [ -n "$_old" ] && stty "$_old" < "$_t" 2>/dev/null || true
  _v="${_v%$'\r'}"
  if [ -n "$_v" ] && [ "${_v#\{}" = "$_v" ] && [ -f "$_v" ]; then _v=$(tr -d '\r\n' < "$_v"); fi
  printf -v "$1" '%s' "$_v"
}
forum="$(cd "$(dirname "$0")/.." && pwd)"; cd "$forum"
D="${ZBOND_LOCAL:-$HOME/.zbond-local}"; PORT="${PORT:-8790}"; NPORT="${NODE_PORT:-7691}"
LISTEN="${LISTEN:-0.0.0.0}"   # all interfaces, so others in your network reach it; LISTEN=127.0.0.1 for this computer only
LWD="${LWD:-}"; BIN="$forum/target/release"
NETWORK="${NETWORK:-test}"   # test | main (D-100: real ZEC, deals capped at 0.1 ZEC; only when asked for)
case "$NETWORK" in test) DEF_LWD=https://testnet.zec.rocks:443;; main) DEF_LWD=https://zec.rocks:443;; *) echo "NETWORK: test or main" >&2; exit 2;; esac
LWD="${LWD:-$DEF_LWD}"
if [ "$NETWORK" = main ]; then
  D="${ZBOND_LOCAL:-$HOME/.zbond-local-main}"   # its own data: a mainnet chain never mixes with a testnet one
  echo "== MAINNET: real ZEC. Unaudited software; every deal holds at most 0.1 ZEC (D-100). Keep small amounts only."
fi
# Start over: everything this script keeps (forum chain, relay messages, logs) goes; then a new genesis. The
# accounts live in the browser: use a fresh browser profile (or clear the site data) with a new chain.
if [ -d "$D" ] && [ "${FORCE:-0}" != 1 ] && [ -t 0 ]; then
  printf '== %s exists. Start from scratch (new forum chain, relay messages deleted)? [y/N] ' "$D"
  read -r ans || ans=""
  case "$ans" in y|Y|yes|YES) FORCE=1;; esac
fi
if [ "${FORCE:-0}" = 1 ] && [ -d "$D" ]; then
  echo "== starting from scratch: deleting $D (open the app in a fresh browser profile or clear its site data)"
  rm -rf "$D"
fi
for t in cargo node npm python3 curl; do command -v "$t" >/dev/null || { echo "missing: $t (see deploy/web-testnet/README.md, Build from scratch)" >&2; exit 2; }; done
node -v | grep -Eq '^v(2[0-9]|[3-9][0-9])\.' || { echo "Node.js 20 or newer is needed (now $(node -v))" >&2; exit 2; }
rustup target list --installed 2>/dev/null | grep -q wasm32-wasip1 || rustup target add wasm32-wasip1
python3 -c 'import ziglang' 2>/dev/null || command -v zig >/dev/null || { echo "missing: zig (pip install --user ziglang)" >&2; exit 2; }

echo "== build (the first time about 15 minutes)"
web/build.sh
cargo build -q --release --locked -p zbond-webgate -p zbond-testnet
cargo build -q --release --locked -p zbond-devnet --features testnet

mkdir -p "$D/relay"; chmod 700 "$D"
if curl -s -o /dev/null --max-time 2 "http://127.0.0.1:$PORT/"; then
  echo "port $PORT is already taken (an older zbond-webgate? stop it: pkill -f zbond-webgate), or use PORT=8791" >&2; exit 2
fi
pids=(); trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT INT TERM
nodep=(); [ "${CHAIN:-1}" = 0 ] || nodep=(--node-port "$NPORT")
"$BIN/zbond-webgate" --listen "$LISTEN:$PORT" --relay "$D/relay" --static "$forum/web/dist" \
  --lightwalletd "$LWD" --network "$NETWORK" "${nodep[@]}" > "$D/gate.log" 2>&1 & pids+=($!)
for _ in $(seq 40); do curl -sf -o /dev/null "http://127.0.0.1:$PORT/gate.json" && break; sleep 0.5; done
curl -sf -o /dev/null "http://127.0.0.1:$PORT/gate.json" || { echo "the gateway did not start: $D/gate.log" >&2; exit 1; }
echo "== web app: http://localhost:$PORT/   (Get started: the secure window pops up)"
if [ "$LISTEN" = 0.0.0.0 ]; then
  for ip in $(hostname -I 2>/dev/null || ipconfig getifaddr en0 2>/dev/null); do
    case "$ip" in *:*) ;; *) echo "   in your network: http://$(printf '%s' "$ip" | tr . -).sslip.io:$PORT/  (= http://$ip:$PORT/)";; esac
  done
  echo "   note: other computers get passkeys only on HTTPS or with the browser flag in deploy/web-testnet/README.md"
fi

if [ "${CHAIN:-1}" != 0 ]; then
  C="$D/chain"
  if [ ! -e "$C/demo/genesis.cbor" ]; then
    mkdir -p "$C"; chmod 700 "$C"
    extra=()
    echo "== forum chain: needs one arbiter. Open http://localhost:$PORT/ in another browser profile, press Get started,"
    echo "   create an account, then My profile → \"Copy my arbiter keys\" and paste here + Enter. Just Enter: demo arbiters."
    # ARBITER_KEYS=FILE: the keys JSON from a file, no question (a script or a restart keeps the same arbiter)
    if [ -n "${ARBITER_KEYS:-}" ] && [ -f "$ARBITER_KEYS" ]; then
      cp "$ARBITER_KEYS" "$C/extra-arbiters.json.in"
      if python3 -I -c 'import json,sys; k=json.load(open(sys.argv[1])); k=k if isinstance(k,list) else [k]; print(json.dumps([{x: a[x] for x in ("ed_pk","mldsa_pk","ek","x_pk")} for a in k]))' "$C/extra-arbiters.json.in" > "$C/extra-arbiters.json" 2>/dev/null; then
        extra=(ZBOND_EXTRA_ARBITERS="$C/extra-arbiters.json"); echo "   arbiter keys from $ARBITER_KEYS"
      fi
      rm -f "$C/extra-arbiters.json.in"
    fi
    while [ ${#extra[@]} = 0 ]; do
      printf 'arbiter keys (or a file with them; Enter = demo): '; read_long line
      [ -z "$line" ] && { echo "   demo arbiters run by this script"; break; }
      if printf '%s' "$line" | python3 -I -c 'import json,re,sys; k=json.load(sys.stdin); assert all(isinstance(k.get(x),str) and re.fullmatch("[0-9a-f]+",k[x]) for x in ("ed_pk","mldsa_pk","ek","x_pk")); print(json.dumps([{x: k[x] for x in ("ed_pk","mldsa_pk","ek","x_pk")}]))' > "$C/extra-arbiters.json" 2>/dev/null; then
        # a local chain: yours joins the three demo arbiters run by this script (a server chain: chain-init.sh, yours only)
        extra=(ZBOND_EXTRA_ARBITERS="$C/extra-arbiters.json"); break
      fi
      echo "  not the keys JSON from 'Copy my arbiter keys'; try again"
    done
    tip="$("$BIN/zbond-testnet" --network "$NETWORK" --lightwalletd "$LWD" info | awk '$1=="tip"{print $2}')"
    [[ "$tip" =~ ^[0-9]+$ ]] || { echo "cannot read the Zcash tip from $LWD" >&2; exit 1; }
    echo "$tip" > "$C/start-tip"
    # D-86/D-87: arbiters set a fee and stake ZEC on Zcash (My profile → "My arbiter fee and stake"); the minimal
    # stake is small for faucet coins (STAKE_MIN zat, default 0.01 ZEC). STAKE=0: the older chain without stakes.
    escrow_flag=--escrow-stake; [ "${STAKE:-1}" = 0 ] && escrow_flag=--escrow-sealed
    export ZBOND_DEMO_STAKE_MIN="${STAKE_MIN:-1000000}"
    # Real Zcash anchors (§10 p. 4): with a treasury key set and a funded anchor wallet in $ZC_DIR, the chain is bound
    # to the real Zcash network: its blocks are anchored in Zcash memos every ANCHOR_EVERY blocks (default 200 = 10 min,
    # one small fee each). Make them once:  deploy/zc-setup.sh   ZC=mock: the older chain with a mock Zcash view.
    ZC_DIR="${ZC_DIR:-$HOME/.zbond-local-zc${NETWORK/test/}}"; real=()
    if [ "${ZC:-auto}" != mock ] && [ -f "$ZC_DIR/anchor.wallet.json" ] && [ -f "$ZC_DIR/treasury/treasury.public.json" ]; then
      real=(--treasury-public "$ZC_DIR/treasury/treasury.public.json" --lightwalletd "$LWD" --anchor-wallet "$ZC_DIR/anchor.wallet.json")
      echo "$ZC_DIR" > "$C/zc-real"; echo "   Zcash: REAL $NETWORK anchors from $ZC_DIR (every ${ANCHOR_EVERY:-200} blocks)"
    else
      rm -f "$C/zc-real"; echo "   Zcash: mock view (no anchor wallet in $ZC_DIR: deploy/zc-setup.sh makes one)"
    fi
    gen() {
      rm -rf "$C/demo"
      env "$@" ZBOND_DEMO_ELECT_COLD=1 ZBOND_DEMO_EPOCH_LEN=100000 ZBOND_DEMO_BEACON_K=12 ZBOND_DEMO_ANCHOR_EVERY="${ANCHOR_EVERY:-200}" \
        "$BIN/zbond" --demo "$C/demo" genesis --seed "zbond-local-$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')" "$escrow_flag" "${real[@]}"
    }
    if ! gen "${extra[@]}" > "$C/genesis.log" 2>&1; then
      echo "   genesis with your arbiter failed ($(tail -n 1 "$C/genesis.log")); going on with the demo arbiters only"
      gen > "$C/genesis.log" 2>&1 || { cat "$C/genesis.log" >&2; exit 1; }
    fi
    head -n 1 "$C/genesis.log"
  fi
  if [ -f "$C/zc-real" ]; then
    Z="$(cat "$C/zc-real")"
    zcflags=(--zcash "lightwalletd=$LWD" --treasury-keys "$Z/treasury" --anchor-wallet "$Z/anchor.wallet.json")
  else
    zcflags=(--zc-mine-per-block 0 --zc-start-tip "$(cat "$C/start-tip")")
  fi
  "$BIN/zbond-node" --data "$C/node" --genesis "$C/demo/genesis.cbor" --keys "$C/demo" --port "$NPORT" --block-ms 3000 \
    "${zcflags[@]}" > "$C/node.log" 2>&1 & pids+=($!)
  for _ in $(seq 60); do curl -sf -o /dev/null "http://127.0.0.1:$NPORT/status" && break; sleep 0.5; done
  curl -sf -o /dev/null "http://127.0.0.1:$NPORT/status" || { echo "zbond-node did not start: $C/node.log" >&2; exit 1; }
  CHAIN_DIR="$C" BIN_DIR="$BIN" NODE_PORT="$NPORT" LWD="$LWD" NETWORK="$NETWORK" "$forum/deploy/web-testnet/zbond-validators.sh" \
    > "$C/validators.log" 2>&1 & pids+=($!)
  echo "== forum chain up (node 127.0.0.1:$NPORT, logs in $C)"
fi
echo "== running; Ctrl-C stops everything"
wait
