#!/usr/bin/env bash
# Mine regtest blocks.
#
# Usage:
#   mine.sh N              coinbase to mining.miner_address (the wallet UA after up.sh),
#   mine.sh --clean N      via getblocktemplate/submitblock: shielded coinbase memo is
#                          the configured miner_memo text. Same as plain `mine.sh N`.
#   mine.sh N ADDRESS      via generatetoaddress: coinbase to ADDRESS (tm..., zregtestsapling...,
#                          uregtest...). A UA with an Orchard receiver gets the coinbase in the
#                          Ironwood pool, BUT zebrad puts 512 random bytes into its memo, and
#                          zingo-cli 0.5.0 then fails to sync ("invalid memo bytes") if ADDRESS
#                          belongs to its wallet. Transparent ADDRESS: no memo, no problem.
# Prints: height=<tip>.
set -euo pipefail
. "$(dirname "$0")/env.sh"
[ "${1:-}" = --clean ] && shift
N="${1:?usage: mine.sh [--clean] N [address]}"
ADDR="${2:-}"
if [ -z "$ADDR" ]; then
  exec python3 -I "$REGTEST_DIR/mine-gbt.py" "$N" "$ZEBRA_RPC_URL"
fi
left="$N"
while [ "$left" -gt 0 ]; do
  k=$(( left > 50 ? 50 : left ))
  rpc_result generatetoaddress "[$k, \"$ADDR\"]" >/dev/null
  left=$(( left - k ))
done
echo "height=$(rpc_result getblockcount)"
