#!/usr/bin/env bash
# Binds local-up's forum chain to the real Zcash network: a FROST 2-of-3 treasury key set and a single-key anchor
# wallet in ~/.zbond-local-zc (testnet) or ~/.zbond-local-zcmain. The next new chain of local-up.sh anchors its blocks in
# Zcash memos from that wallet (one small fee each, every ANCHOR_EVERY blocks). Testnet: FAUCET=1 asks the Valar
# faucet for TAZ (it sends your anchor address to faucet.testnet.valargroup.dev).
#   deploy/zc-setup.sh            FAUCET=1 deploy/zc-setup.sh            NETWORK=main deploy/zc-setup.sh
set -euo pipefail
forum="$(cd "$(dirname "$0")/.." && pwd)"; BIN="$forum/target/release"
NETWORK="${NETWORK:-test}"
case "$NETWORK" in test) LWD="${LWD:-https://testnet.zec.rocks:443}";; main) LWD="${LWD:-https://zec.rocks:443}";; *) echo "NETWORK: test or main" >&2; exit 2;; esac
Z="${ZC_DIR:-$HOME/.zbond-local-zc${NETWORK/test/}}"; mkdir -p "$Z"; chmod 700 "$Z"
ZT() { "$BIN/zbond-testnet" --network "$NETWORK" --lightwalletd "$LWD" "$@"; }
[ -x "$BIN/zbond-testnet" ] || (cd "$forum" && cargo build -q --release --locked -p zbond-testnet)
[ -f "$Z/treasury/treasury.public.json" ] || ZT keygen --out "$Z/treasury" | tail -n 2
[ -f "$Z/anchor.wallet.json" ] || ZT wallet new --out "$Z/anchor.wallet.json" | tail -n 1
ua="$("$BIN/zbond-testnet" wallet address --wallet "$Z/anchor.wallet.json")"
echo "anchor wallet: $ua"
if [ "${FAUCET:-0}" = 1 ] && [ "$NETWORK" = test ]; then
  curl -s -m 30 -X POST -H 'Content-Type: application/json' --data "{\"address\":\"$ua\"}" https://faucet.testnet.valargroup.dev/api/claim; echo
fi
ZT wallet balance --wallet "$Z/anchor.wallet.json" | tail -n 1
echo "fund it (each anchor costs 0.0001 ZEC), then start a NEW forum chain: FORCE=1 deploy/local-up.sh"
