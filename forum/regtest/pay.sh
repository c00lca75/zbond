#!/usr/bin/env bash
# Shielded payment from the regtest wallet (zingo-cli) with a memo, then mine it in.
#
# Usage: pay.sh <unified-address> <zatoshis> <memo-hex> [--no-mine]
#   memo-hex: hex string (e.g. a 32-byte memo hash), or "-" for no memo (required for a transparent address, e.g. the
#   arbiter's stake P2SH: transparent outputs have no memo). zingo-cli takes the memo as
#   UTF-8 text, so the memo field carries the ASCII text of this hex (ZIP-302 text memo),
#   not the raw bytes. Decode on the receiving side with bytes.fromhex(memo_text).
# Prints: txid=<txid> height=<height mined in>.
set -euo pipefail
. "$(dirname "$0")/env.sh"
UA="${1:?usage: pay.sh <ua> <zat> <memo-hex>}"
ZAT="${2:?zatoshis}"
MEMO="${3:?memo-hex}"
MEMO_ARG=()
if [ "$MEMO" != - ]; then
  [[ "$MEMO" =~ ^([0-9a-fA-F]{2})+$ ]] || { echo "memo-hex must be even-length hex or -" >&2; exit 2; }
  [ "${#MEMO}" -le 512 ] || { echo "memo-hex text is over 512 bytes" >&2; exit 2; }
  MEMO_ARG=("${MEMO,,}")
fi

# Sync first so the spendable balance is current, then fused propose+confirm.
OUT="$(zingo --waitsync quicksend "$UA" "$ZAT" "${MEMO_ARG[@]}" 2>&1)" || { echo "$OUT" >&2; exit 1; }
TXID="$(printf '%s' "$OUT" | grep -oE '[0-9a-f]{64}' | head -1 || true)"
[ -n "$TXID" ] || { echo "send failed:" >&2; echo "$OUT" >&2; exit 1; }

if [ "${4:-}" != --no-mine ]; then
  # Wait for the tx in zebrad's mempool, then mine one block.
  for _ in $(seq 60); do
    rpc_result getrawmempool | grep -q "$TXID" && break; sleep 1
  done
  "$(dirname "$0")/mine.sh" 1 >/dev/null
fi
echo "txid=$TXID height=$(rpc_result getblockcount)"
