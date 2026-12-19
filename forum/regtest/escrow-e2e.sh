#!/usr/bin/env bash
# Deal escrow on the LOCAL Zcash regtest (Ironwood pool), FROST 2-of-3 buyer/seller/arbiter, three scenarios with
# real transactions and mined blocks:
#   (a) happy path:   deposit -> buyer (confirms receipt) + seller sign RELEASE -> seller paid
#   (b) dispute:      deposit -> arbiter rules RELEASE -> arbiter + seller sign -> seller paid
#                     (live refusals first: buyer without confirmation, arbiter asked for the other outcome)
#   (c) dispute:      deposit -> arbiter rules REFUND -> arbiter + buyer sign -> buyer refunded
#                     (live refusal first: seller does not agree to the refund)
# Every outcome: coordinator PCZT + Halo2; each signer checks ITS OWN copy against its own lightwalletd view
# before FROST round 1 and journals the outcome; FROST 2-of-3 (rerandomized); extract (full verification);
# broadcast; mined; `escrow verify` (escrow OVK recovery) and the recipient's own wallet scan.
#
# Usage: escrow-e2e.sh [WORK_DIR]       (a fresh directory; key files land there — never commit them)
# Env:   ZBOND_REGTEST_BIN, ZBOND_REGTEST_DATA (as for up.sh; the regtest must be running — this script does not start
#        or stop it); BIN_DIR (default <forum>/target/debug; built if missing or BUILD=1); AMOUNT (100000000 zat).
# Mining only through mine.sh (getblocktemplate), never `generate`.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
FORUM="$(cd "$HERE/.." && pwd)"
. "$HERE/env.sh"
D="${1:-$ZBOND_REGTEST_DATA/escrow-e2e-$(date +%Y%m%d-%H%M%S)}"
BIN_DIR="${BIN_DIR:-$FORUM/target/debug}"
AMOUNT="${AMOUNT:-100000000}"
FEE=10000
LWD="$LWD_URL"
mkdir -p "$D"
D="$(cd "$D" && pwd)"
[ -e "$D/wallets" ] && { echo "work dir $D already used; give a fresh one" >&2; exit 2; }
umask 077

step() { echo; echo "== $*"; }
if [ ! -x "$BIN_DIR/zbond-testnet" ] || [ "${BUILD:-0}" = 1 ]; then
  step "build"
  (cd "$FORUM" && cargo build -q -p zbond-testnet)
fi
ZT() { "$BIN_DIR/zbond-testnet" --network regtest --lightwalletd "$LWD" "$@"; }
tip() { rpc_result getblockcount; }
# mine N blocks (getblocktemplate) and wait until lightwalletd has them
mine() {
  "$HERE/mine.sh" "$1" >/dev/null
  local want; want="$(tip)"
  for _ in $(seq 120); do
    [ "$(python3 -I "$HERE/lwd-info.py" "127.0.0.1:$LWD_GRPC_PORT" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["blockHeight"])')" -ge "$want" ] && return 0
    sleep 0.5
  done
  echo "lightwalletd did not reach height $want" >&2; return 1
}
# mine until txid is in a block
mine_tx() {
  for _ in $(seq 60); do rpc_result getrawmempool | grep -q "$1" && break; sleep 0.5; done
  mine 1
  local h; h="$(rpc getrawtransaction "[\"$1\", 1]" | python3 -I -c 'import json,sys; r=json.load(sys.stdin); print((r.get("result") or {}).get("height") or "")')"
  [ -n "$h" ] || { echo "tx $1 not mined" >&2; return 1; }
  echo "$h"
}
bal() { ZT wallet balance --wallet "$D/wallets/$1.wallet.json" | sed -n 's/^balance \([0-9]*\) zat.*/\1/p'; }
ua() { "$BIN_DIR/zbond-testnet" wallet address --wallet "$D/wallets/$1.wallet.json"; }
rnd32() { od -An -N32 -tx1 /dev/urandom | tr -d ' \n'; }
expect_fail() { # expect_fail LABEL cmd... : the command must fail (a party refuses)
  local label="$1"; shift
  if out="$("$@" 2>&1)"; then echo "ERROR: $label was NOT refused" >&2; echo "$out" >&2; exit 1; fi
  echo "refused as expected ($label): $(echo "$out" | tail -n 1)"
}

step "0. regtest (already running), lightwalletd network check"
ZT info | sed -n '1,3p;7,8p'

step "1. member wallets (buyer, seller) and the arbiter's identity key in $D"
mkdir -p "$D/wallets"
for u in buyer seller; do ZT wallet new --out "$D/wallets/$u.wallet.json" | tail -n 1 | sed "s/^/$u: /"; done
ARB_ID="$(ZT escrow arbiter-key --out "$D/arbiter.escrow-id.json" | sed -n 's/^arbiter_id=//p')"
echo "arbiter_id=$ARB_ID"

step "2. fund the buyer from the zingo wallet (3 deals + fees)"
"$HERE/pay.sh" "$(ua buyer)" "$((3 * AMOUNT + 1000000))" "$(printf 'zbond escrow buyer' | od -An -tx1 | tr -d ' \n')"
mine 1
echo "buyer $(bal buyer) zat, seller $(bal seller) zat"

declare -A TXIDS HEIGHTS
deal() { # deal NAME -> creates the escrow in $D/$NAME, deposits, prints status
  local n="$1" dir="$D/$1"
  step "$n: setup (fresh FROST 2-of-3 group: buyer=1, seller=2, arbiter=3; local DKG)"
  ZT escrow setup --out "$dir" --deal "$(rnd32)" --terms-hash "$(rnd32)" --amount "$AMOUNT" \
     --seller "$(ua seller)" --buyer "$(ua buyer)" --arbiter-id "$ARB_ID" | sed -n '/^setup_hash=/,$p'
  for r in buyer seller arbiter; do ZT escrow check --setup "$dir" --role "$r" | head -n 1; done
  step "$n: deposit from the buyer's wallet (memo = H(ZKF_EscrowDeposit_v1, setup_hash))"
  local out t h; out="$(ZT escrow deposit --setup "$dir" --wallet "$D/wallets/buyer.wallet.json")"; echo "$out"
  t="$(echo "$out" | sed -n 's/^DEPOSIT_TXID=//p')"
  h="$(mine_tx "$t")"; echo "deposit mined at height $h"
  TXIDS["$n deposit"]="$t"; HEIGHTS["$n deposit"]="$h"
  ZT escrow status --setup "$dir" | tee "$dir/status-funded.txt" | tail -n 3
  grep -q '^STATUS=FUNDED' "$dir/status-funded.txt" || { echo "ERROR: escrow not funded" >&2; exit 1; }
}
outcome() { # outcome NAME OUTCOME RECIPIENT -- execute args...
  local n="$1" o="$2" who="$3" dir="$D/$1"; shift 4
  local before out t h after
  before="$(bal "$who")"
  step "$n: $o signed by $(echo "$@" | sed -n 's/.*--signers \([a-z,]*\).*/\1/p')"
  out="$(ZT escrow execute --setup "$dir" --outcome "$o" "$@")"; echo "$out"
  t="$(echo "$out" | sed -n 's/^TXID=//p')"
  h="$(mine_tx "$t")"; echo "$o mined at height $h"
  ZT escrow verify --setup "$dir" --txid "$t"
  ZT escrow status --setup "$dir" | tail -n 1
  after="$(bal "$who")"
  echo "$who balance (own wallet scan): $before -> $after zat (+$((after - before)))"
  [ "$((after - before))" -eq "$((AMOUNT - FEE))" ] || { echo "ERROR: $who balance did not grow by $((AMOUNT - FEE))" >&2; exit 1; }
  TXIDS["$n $o"]="$t"; HEIGHTS["$n $o"]="$h"
  BAL["$n $who"]="$before -> $after"
}
declare -A BAL

# (a) happy path
deal a-happy
outcome a-happy release seller -- --signers buyer,seller --confirm-receipt yes

# (b) dispute, arbiter rules release
deal b-dispute-release
ZT escrow rule --setup "$D/b-dispute-release" --arbiter-key "$D/arbiter.escrow-id.json" --outcome release --out "$D/b-dispute-release/ruling.json"
expect_fail "buyer signs release without confirming receipt" \
  ZT escrow execute --setup "$D/b-dispute-release" --outcome release --signers buyer,seller
expect_fail "arbiter asked to sign refund under a release ruling" \
  ZT escrow execute --setup "$D/b-dispute-release" --outcome refund --signers arbiter,buyer --ruling "$D/b-dispute-release/ruling.json"
outcome b-dispute-release release seller -- --signers arbiter,seller --ruling "$D/b-dispute-release/ruling.json"
expect_fail "refund after the release (escrow already spent)" \
  ZT escrow execute --setup "$D/b-dispute-release" --outcome refund --signers arbiter,buyer --ruling "$D/b-dispute-release/ruling.json"

# (c) dispute, arbiter rules refund
deal c-dispute-refund
ZT escrow rule --setup "$D/c-dispute-refund" --arbiter-key "$D/arbiter.escrow-id.json" --outcome refund --out "$D/c-dispute-refund/ruling.json"
expect_fail "seller does not agree to the refund" \
  ZT escrow execute --setup "$D/c-dispute-refund" --outcome refund --signers seller,buyer
outcome c-dispute-refund refund buyer -- --signers arbiter,buyer --ruling "$D/c-dispute-refund/ruling.json"

step "summary"
for k in "a-happy deposit" "a-happy release" "b-dispute-release deposit" "b-dispute-release release" "c-dispute-refund deposit" "c-dispute-refund refund"; do
  printf '%-28s height %-6s txid %s\n' "$k" "${HEIGHTS[$k]}" "${TXIDS[$k]}"
done
for k in "a-happy seller" "b-dispute-release seller" "c-dispute-refund buyer"; do printf '%-28s %s zat\n' "$k" "${BAL[$k]}"; done
echo "final: buyer $(bal buyer) zat, seller $(bal seller) zat; tip $(tip)"
echo
echo "ESCROW E2E OK"
