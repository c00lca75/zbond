#!/usr/bin/env bash
# D-86 + D-87: the arbiter's FEE (‰ of the deal) and its STAKE on Zcash, live: real Zcash regtest transactions +
# the forum devnet chain (zbond-node leader, genesis --escrow-stake: 3 validators with KEM and secp256k1 committee
# keys, arbiters arbiter0..2, stake config s_min 0.5 ZEC / rho 20 % / fee_max 10 % / min_lock 20).
#   (f1) arbiters register a fee and a payout address (ArbRegister); a fee above fee_max is refused by the STF;
#   (f2) arbiter0 and arbiter1 fund P2SH(redeem_stake) from the zingo wallet, pre-sign penalties 10/50/100 % and
#        post StakeLock; every validator checks the stake by its OWN lightwalletd and genesis, then StakeAck;
#        arbiter2 has no stake and can never be drawn;
#   (f3) a sealed deal with arb_fee_cap 10 %: DisputeOpen -> the lottery draws a STAKED arbiter -> releases ->
#        ruling REFUND -> arbiter + buyer sign; the arbiter's fee output goes to its payout wallet; the buyer gets
#        the rest; EscrowDone;
#   (f4) the same arbiter signs a second, different ruling on the same deal -> anyone posts StakeSlash with both
#        -> t_seal validators sign pen_100 (only after StakeSlash in their own replay) -> pen_100 broadcast: the
#        whole stake (minus fee_t) lands in the court pool P2SH; the slashed arbiter's refund is refused by Zcash;
#   (f5) the other arbiter's refund: refused by its own check and by Zcash (CLTV) before refund_after, accepted after.
#
# Usage: escrow-stake-e2e.sh [WORK_DIR]  (fresh dir; key files land there — never commit them)
# Env:   ZBOND_REGTEST_BIN, ZBOND_REGTEST_DATA (regtest must be running); BIN_DIR (default <forum>/target/debug, built
#        with --features zbond-devnet/testnet if missing or BUILD=1); AMOUNT (100000000 zat); STAKE (60000000); PORT (7682).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
FORUM="$(cd "$HERE/.." && pwd)"
. "$HERE/env.sh"
D="${1:-$ZBOND_REGTEST_DATA/escrow-stake-e2e-$(date +%Y%m%d-%H%M%S)}"
# RELEASE=1: optimized binaries (target/release). Every CLI step replays the forum chain and checks each block's
# ML-DSA certificate; in a debug build that costs ~17 ms a block, so long runs (the (f) epochs) take hours.
PROFILE_DIR=debug; [ "${RELEASE:-0}" = 1 ] && PROFILE_DIR=release
BIN_DIR="${BIN_DIR:-$FORUM/target/$PROFILE_DIR}"
AMOUNT="${AMOUNT:-100000000}"
STAKE="${STAKE:-60000000}"
FEE_CAP=1000   # arb_fee_cap of the deal, ‱
PORT="${PORT:-7682}"
NODE="http://127.0.0.1:$PORT"
LWD="$LWD_URL"
mkdir -p "$D"
D="$(cd "$D" && pwd)"
[ -e "$D/demo" ] && { echo "work dir $D already used; give a fresh one" >&2; exit 2; }
umask 077

step() { echo; echo "== $*"; }
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; done; }
trap cleanup EXIT
if [ ! -x "$BIN_DIR/zbond" ] || [ ! -x "$BIN_DIR/zbond-testnet" ] || [ "${BUILD:-0}" = 1 ]; then
  step "build (feature testnet)"
  (cd "$FORUM" && cargo build -q $([ "$PROFILE_DIR" = release ] && echo --release) -p zbond-devnet -p zbond-testnet --features zbond-devnet/testnet)
fi
ZT() { "$BIN_DIR/zbond-testnet" --network regtest --lightwalletd "$LWD" "$@"; }
zbond() { "$BIN_DIR/zbond" --demo "$D/demo" --node "$NODE" "$@"; }
zbondz() { zbond "$@" --lightwalletd "$LWD" --network regtest; }
tip() { rpc_result getblockcount; }
# The forum chain's Zcash view (mock, --zc-mine-per-block 0) mirrors the regtest tip: the STF lottery compares a
# stake's refund_after (a regtest height) with the header zc_tip (А-34.24), so both must count the same blocks.
zc_sync() {
  local cur want; want="$(tip)"
  cur="$(curl -s "$NODE/status" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["mock_zc_tip"])')"
  [ "$want" -gt "$cur" ] || return 0
  curl -s -X POST -H 'content-type: application/json' -d "{\"n\": $((want - cur))}" "$NODE/zc/mine" >/dev/null
}
mine() {
  "$HERE/mine.sh" "$1" >/dev/null
  local want; want="$(tip)"
  zc_sync
  for _ in $(seq 120); do
    [ "$(python3 -I "$HERE/lwd-info.py" "127.0.0.1:$LWD_GRPC_PORT" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["blockHeight"])')" -ge "$want" ] && return 0
    sleep 0.5
  done
  echo "lightwalletd did not reach height $want" >&2; return 1
}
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
expect_fail() { # expect_fail LABEL PATTERN cmd...
  local label="$1" pat="$2"; shift 2
  if out="$("$@" 2>&1)"; then echo "ERROR: $label was NOT refused" >&2; echo "$out" >&2; exit 1; fi
  echo "$out" | grep -q -- "$pat" || { echo "ERROR: $label refused for another reason (want '$pat'):" >&2; echo "$out" >&2; exit 1; }
  echo "refused as expected ($label): $(echo "$out" | tail -n 1)"
}
beacon_vote() { # beacon_vote VALIDATOR SETUP_HASH: vote once own Zcash tip ≥ z + zc_conf (mines regtest until then)
  local out
  for _ in $(seq 40); do
    if out="$(zbondz escrow beacon --validator "$1" --setup "$2" 2>&1)"; then echo "$out" | head -n 1; return 0; fi
    echo "$out" | grep -q NOT_YET || { echo "$out" >&2; exit 1; }
    mine 1
  done
  echo "ERROR: beacon vote never possible" >&2; exit 1
}
draw() { # draw SETUP_HASH OUT: D-94 (§15.14) beacon votes of t_seal = 2 validators, then the lottery
  local z; z="$(zbond escrow status --setup "$1" | sed -n 's/^BEACON_Z=//p')"
  [ -n "$z" ] || { echo "ERROR: no beacon height on the forum chain" >&2; exit 1; }
  echo "lottery beacon: hash of Zcash block $z (regtest tip $(tip))"
  # validator2 sees the dispute before block z (А-38.1 journal), then validator0 votes, then validator2
  local early; early="$(zbondz escrow beacon --validator validator2 --setup "$1" 2>&1)" && early=""
  grep -q NOT_YET <<<"$early" || { echo "ERROR: validator2 should have to wait for block z: $early" >&2; exit 1; }
  beacon_vote validator0 "$1"
  beacon_vote validator2 "$1"
  zbond wait --blocks 2 >/dev/null
  zbond escrow status --setup "$1" | tee "$2"
}
# vout_of TXID N: "<value zat> <address>" of transparent output N, from zebrad (independent of our parser)
vout_of() {
  rpc getrawtransaction "[\"$1\", 1]" | python3 -I -c '
import json, sys
r = json.load(sys.stdin)["result"]; o = r["vout"][int(sys.argv[1])]
print(o.get("valueZat", round(o["value"] * 1e8)), (o["scriptPubKey"].get("addresses") or [o["scriptPubKey"].get("address", "?")])[0])' "$2"
}
declare -A TXIDS HEIGHTS

step "0. regtest (already running)"
ZT info | sed -n '1,3p'

step "1. forum devnet with the D-84 escrow config + D-87 stake config; leader node on $NODE"
zbond genesis --seed "zbond-stake-e2e-$(date +%s)" --escrow-stake | head -n 3
"$BIN_DIR/zbond-node" --data "$D/node" --genesis "$D/demo/genesis.cbor" --keys "$D/demo" --port "$PORT" --block-ms 500 \
  --zc-mine-per-block 0 --zc-start-tip "$(tip)" >"$D/node.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 200); do zbond status >/dev/null 2>&1 && break; sleep 0.2; done
BUYER_ID="$(zbond id register --user alice | sed -n 's/.*ID \([0-9a-f]*\) registered.*/\1/p')"
SELLER_ID="$(zbond id register --user bob | sed -n 's/.*ID \([0-9a-f]*\) registered.*/\1/p')"
echo "buyer alice $BUYER_ID"; echo "seller bob $SELLER_ID"

step "2. Zcash wallets (buyer, seller, arbiter0/1 payout); fund the buyer from the zingo wallet"
mkdir -p "$D/wallets"
for u in buyer seller arbiter0 arbiter1; do ZT wallet new --out "$D/wallets/$u.wallet.json" | tail -n 1 | sed "s/^/$u: /"; done
"$HERE/pay.sh" "$(ua buyer)" "$((2 * AMOUNT + 2000000))" "$(printf 'zbond stake e2e buyer' | od -An -tx1 | tr -d ' \n')"
mine 1

step "f1. ArbRegister: fee in ‱ of the deal and a payout address"
zbond escrow arb-register --arbiter arbiter0 --payout "$(ua arbiter0)" --fee 500
zbond escrow arb-register --arbiter arbiter1 --payout "$(ua arbiter1)" --fee 800
expect_fail "fee above fee_max (STF)" "E_ARB_FEE" zbond escrow arb-register --arbiter arbiter1 --payout "$(ua arbiter1)" --fee 1500
expect_fail "ArbRegister by a non-arbiter (STF)" "E_ARB_NOT_ARBITER" zbond escrow arb-register --arbiter validator0 --payout "$(ua arbiter1)" --fee 500

step "f2. stakes on Zcash: P2SH(arbiter ∧ committee, CLTV refund), pre-signed penalties, seat checks"
RA=$(( $(tip) + 60 ))          # the second deal (g) still needs refund_after ≥ zc_tip + min_lock
declare -A STAKE_TX
for A in arbiter0 arbiter1; do
  out="$(zbond escrow stake-addr --arbiter "$A" --refund-after "$RA")"; echo "$out" | head -n 1
  ADDR="$(echo "$out" | sed -n 's/^STAKE_ADDR=//p')"
  p="$("$HERE/pay.sh" "$ADDR" "$STAKE" - --no-mine)"; t="$(echo "$p" | sed -n 's/^txid=\([0-9a-f]*\).*/\1/p')"
  h="$(mine_tx "$t")"; echo "$A: $STAKE zat to $ADDR, txid $t mined at $h"
  STAKE_TX[$A]="$t"; TXIDS["stake $A"]="$t"; HEIGHTS["stake $A"]="$h"
  [ "$A" = arbiter0 ] && expect_fail "StakeLock with refund_after too soon (arbiter's own check)" "min_lock" \
    zbondz escrow stake-lock --arbiter "$A" --txid "$t" --refund-after "$(( $(tip) + 5 ))"
  zbondz escrow stake-lock --arbiter "$A" --txid "$t" --refund-after "$RA"
  expect_fail "second StakeLock by $A (own replay; the STF refuses it too: E_STAKE_DUP, vector stf-05)" "already on chain" zbondz escrow stake-lock --arbiter "$A" --txid "$t" --refund-after "$RA"
  for v in 0 1 2; do zbondz escrow stake-ack --validator "validator$v" --arbiter "$A"; done
done
zbond escrow stake-status | tee "$D/stakes.txt"
for A in arbiter0 arbiter1; do zbond escrow stake-status --arbiter "$A" | grep -q '^STAKE=active' || { echo "ERROR: $A stake not active" >&2; exit 1; }; done
zbond escrow stake-status --arbiter arbiter2 | grep -q '^STAKE=none' || { echo "ERROR: arbiter2 has a stake" >&2; exit 1; }

# One sealed deal context: DKG of buyer and seller → setup v2 and both seals in $B, $S ($X: the executor's copy).
deal_dkg() {
  dir="$1"; G="$D/demo/genesis.cbor"; B="$dir/buyer"; S="$dir/seller"; X="$dir/exec"
  deal32="$(rnd32)"; terms="$(rnd32)"
  P=(--genesis "$G" --deal "$deal32" --terms-hash "$terms" --amount "$AMOUNT" --seller "$(ua seller)" --buyer "$(ua buyer)"
     --buyer-id "$BUYER_ID" --seller-id "$SELLER_ID" --birthday "$(tip)" --collateral 0 --arb-fee-cap "$FEE_CAP")
  while :; do
    rm -rf "$B" "$S"; mkdir -p "$B" "$S"
    ZT escrow sealed-dkg start --dir "$B" --role buyer "${P[@]}" | tail -n 1 | sed 's/^/buyer  /'
    ZT escrow sealed-dkg start --dir "$S" --role seller "${P[@]}" | tail -n 1 | sed 's/^/seller /'
    cp "$S/seller.dkg-commit.json" "$B/"; cp "$B/buyer.dkg-commit.json" "$S/"
    ZT escrow sealed-dkg reveal --dir "$B" --role buyer --peer-commit "$B/seller.dkg-commit.json" >/dev/null
    ZT escrow sealed-dkg reveal --dir "$S" --role seller --peer-commit "$S/buyer.dkg-commit.json" >/dev/null
    cp "$S/seller.dkg-reveal.json" "$B/"; cp "$B/buyer.dkg-reveal.json" "$S/"
    set +e
    ZT escrow sealed-dkg share --dir "$B" --role buyer --peer-reveal "$B/seller.dkg-reveal.json"; rb=$?
    ZT escrow sealed-dkg share --dir "$S" --role seller --peer-reveal "$S/buyer.dkg-reveal.json"; rs=$?
    set -e
    if [ $rb = 3 ] && [ $rs = 3 ]; then echo "odd ỹ: rerun"; continue; fi
    [ $rb = 0 ] && [ $rs = 0 ] || { echo "ERROR: DKG share step failed" >&2; exit 1; }
    break
  done
  install -m 600 "$S/seller.dkg-to-buyer.share.json" "$B/"; install -m 600 "$B/buyer.dkg-to-seller.share.json" "$S/"
  # D-93: seal to the seat keys in effect now, from each party's own replay
  zbond escrow seat-keys --user alice --out "$B/seat-keys.json" >/dev/null
  zbond escrow seat-keys --user bob --out "$S/seat-keys.json" >/dev/null
  ob="$(ZT escrow sealed-dkg finish --dir "$B" --role buyer --peer-share "$B/seller.dkg-to-buyer.share.json" --peer-reveal "$B/seller.dkg-reveal.json" --genesis "$G" --seat-keys "$B/seat-keys.json")"
  os="$(ZT escrow sealed-dkg finish --dir "$S" --role seller --peer-share "$S/buyer.dkg-to-seller.share.json" --peer-reveal "$S/buyer.dkg-reveal.json" --genesis "$G" --seat-keys "$S/seat-keys.json")"
  H="$(echo "$ob" | sed -n 's/^SETUP_HASH=//p')"
  [ -n "$H" ] && [ "$H" = "$(echo "$os" | sed -n 's/^SETUP_HASH=//p')" ] || { echo "ERROR: setup hashes differ" >&2; exit 1; }
  echo "setup v2 $H"
}
step "f3. sealed deal with arb_fee_cap $FEE_CAP ‱: DKG, seals with terms, acks, deposit"
deal_dkg "$D/f-deal"
zbond escrow seal --user alice --seal "$B/buyer.escrow-seal.json"
zbond escrow seal --user bob --seal "$S/seller.escrow-seal.json"
for v in 0 1 2; do zbond escrow ack --validator "validator$v" --setup "$H"; done
zbond escrow check-opened --user alice --setup-dir "$B" | head -n 1
out="$(ZT escrow deposit --setup "$B" --wallet "$D/wallets/buyer.wallet.json")"; echo "$out" | tail -n 2
t="$(echo "$out" | sed -n 's/^DEPOSIT_TXID=//p')"; h="$(mine_tx "$t")"; echo "deposit mined at height $h"
TXIDS["deal deposit"]="$t"; HEIGHTS["deal deposit"]="$h"
mkdir -p "$X"; cp "$B/escrow.setup.json" "$X/"
install -m 600 "$B/buyer.share.json" "$X/"; install -m 600 "$S/seller.share.json" "$X/"

step "f3. DisputeOpen; the lottery (seeded by a future Zcash block, D-94) draws only among staked arbiters with capacity"
zbond escrow dispute --user alice --setup "$H"
draw "$H" "$dir/assigned.txt"
ARB="$(sed -n 's/^ARBITER=//p' "$dir/assigned.txt")"
case "$ARB" in arbiter0|arbiter1) ;; *) echo "ERROR: drawn arbiter '$ARB' has no stake" >&2; exit 1;; esac
OTHER=arbiter0; [ "$ARB" = arbiter0 ] && OTHER=arbiter1
ARB_FEE=500; [ "$ARB" = arbiter1 ] && ARB_FEE=800
zbond escrow release --validator validator0 --setup "$H"
zbond escrow release --validator validator1 --setup "$H"
zbond escrow collect --arbiter "$ARB" --setup-dir "$X"
python3 -I -c 'import json,sys; j=json.load(open(sys.argv[1])); print("assignment snapshot: fee", j["fee_bp"], "bp, payout", j["payout_ua"][:24]+"…")' "$X/arbiter.assigned.json"
zbond escrow rule --arbiter "$ARB" --setup-dir "$X" --outcome refund --out "$X/ruling.json"

step "f3. REFUND signed by $ARB + buyer: fee output to the arbiter's payout wallet"
NET_FEE=10000                                  # ZIP-317: 1 note, 2 outputs (buyer, arbiter fee)
VALUE=$((AMOUNT - NET_FEE))
F=$(( (VALUE * ARB_FEE + 9999) / 10000 ))      # ⌈P·fee/10 000⌉, P = min(avail, amount) (no collateral)
BUY0="$(bal buyer)"; ARB0="$(bal "$ARB")"
out="$(ZT escrow execute --setup "$X" --outcome refund --signers arbiter,buyer --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json")"; echo "$out"
t="$(echo "$out" | sed -n 's/^TXID=//p')"; h="$(mine_tx "$t")"; echo "refund mined at height $h"
TXIDS["deal refund"]="$t"; HEIGHTS["deal refund"]="$h"
ZT escrow verify --setup "$X" --txid "$t" --assigned "$X/arbiter.assigned.json"
BUY1="$(bal buyer)"; ARB1="$(bal "$ARB")"
echo "buyer (own wallet scan): $BUY0 -> $BUY1 (+$((BUY1 - BUY0))); $ARB payout wallet: $ARB0 -> $ARB1 (+$((ARB1 - ARB0)))"
[ "$((ARB1 - ARB0))" -eq "$F" ] || { echo "ERROR: arbiter fee $((ARB1 - ARB0)) != $F" >&2; exit 1; }
[ "$((BUY1 - BUY0))" -eq "$((VALUE - F))" ] || { echo "ERROR: buyer got $((BUY1 - BUY0)), want $((VALUE - F))" >&2; exit 1; }
zbondz escrow done --validator validator0 --setup "$H" --txid "$t"
zbondz escrow done --validator validator1 --setup "$H" --txid "$t"

step "g. the parties choose the arbiter themselves (§15.12, D-25/D-31): both seals name $OTHER; it consents at its fee"
HF="$H"; BF="$B"; SF="$S"; XF="$X"; DF="$dir"      # deal_dkg sets these globals: keep deal (f)'s for f4
deal_dkg "$D/g-deal"; HG="$H"; BG="$B"; SG="$S"; XG="$X"
H="$HF"; B="$BF"; S="$SF"; X="$XF"; dir="$DF"
zbond escrow arbiters --setup "$HG"
zbond escrow seal --user alice --seal "$BG/buyer.escrow-seal.json" --arbiter "$OTHER"
expect_fail "seller's seal names another arbiter (STF)" "E_ESC_TERMS" zbond escrow seal --user bob --seal "$SG/seller.escrow-seal.json" --arbiter "$ARB"
expect_fail "seller's seal names nobody: the lottery (STF)" "E_ESC_TERMS" zbond escrow seal --user bob --seal "$SG/seller.escrow-seal.json"
zbond escrow seal --user bob --seal "$SG/seller.escrow-seal.json" --arbiter "$OTHER"
for v in 0 1 2; do zbond escrow ack --validator "validator$v" --setup "$HG"; done
expect_fail "deposit before the named arbiter consents (party's own check)" "has not consented" zbond escrow check-opened --user alice --setup-dir "$BG"
expect_fail "consent by an arbiter the parties did not name (own replay)" "not me" zbond escrow arb-accept --arbiter "$ARB" --setup "$HG"
zbond escrow arb-accept --arbiter "$OTHER" --setup "$HG"
expect_fail "second consent (own replay)" "already on chain" zbond escrow arb-accept --arbiter "$OTHER" --setup "$HG"
zbond escrow check-opened --user alice --setup-dir "$BG" | head -n 1
out="$(ZT escrow deposit --setup "$BG" --wallet "$D/wallets/buyer.wallet.json")"; echo "$out" | tail -n 2
t="$(echo "$out" | sed -n 's/^DEPOSIT_TXID=//p')"; h="$(mine_tx "$t")"; echo "deposit mined at height $h"
TXIDS["chosen deposit"]="$t"; HEIGHTS["chosen deposit"]="$h"
mkdir -p "$XG"; cp "$BG/escrow.setup.json" "$XG/"
install -m 600 "$BG/buyer.share.json" "$XG/"; install -m 600 "$SG/seller.share.json" "$XG/"
zbond escrow dispute --user bob --setup "$HG"
zbond wait --blocks 2 >/dev/null  # §15.12: the parties' consenting arbiter does not wait for the Zcash beacon
zbond escrow status --setup "$HG" | tee "$D/g-deal/assigned.txt"
GA="$(sed -n 's/^ARBITER=//p' "$D/g-deal/assigned.txt")"
[ "$GA" = "$OTHER" ] || { echo "ERROR: assigned '$GA', the parties chose $OTHER" >&2; exit 1; }
zbond escrow arbiters --setup "$HG" --json | python3 -I -c 'import json,sys; d=json.load(sys.stdin)["deal"]; a=d["assigned"]; assert a["by"]=="parties", a; print("assigned by", a["by"], ":", a["name"], "at fee", d["fee_bp"], "bp")'
GFEE=500; [ "$OTHER" = arbiter1 ] && GFEE=800
zbond escrow release --validator validator0 --setup "$HG"
zbond escrow release --validator validator2 --setup "$HG"
zbond escrow collect --arbiter "$OTHER" --setup-dir "$XG"
zbond escrow rule --arbiter "$OTHER" --setup-dir "$XG" --outcome release --out "$XG/ruling.json"
GF=$(( (VALUE * GFEE + 9999) / 10000 ))
SEL0="$(bal seller)"; GA0="$(bal "$OTHER")"
out="$(ZT escrow execute --setup "$XG" --outcome release --signers arbiter,seller --sealed-ruling "$XG/ruling.json" --assigned "$XG/arbiter.assigned.json")"; echo "$out"
t="$(echo "$out" | sed -n 's/^TXID=//p')"; h="$(mine_tx "$t")"; echo "release mined at height $h"
TXIDS["chosen release"]="$t"; HEIGHTS["chosen release"]="$h"
ZT escrow verify --setup "$XG" --txid "$t" --assigned "$XG/arbiter.assigned.json"
SEL1="$(bal seller)"; GA1="$(bal "$OTHER")"
echo "seller (own wallet scan): $SEL0 -> $SEL1 (+$((SEL1 - SEL0))); $OTHER payout wallet: $GA0 -> $GA1 (+$((GA1 - GA0)))"
[ "$((GA1 - GA0))" -eq "$GF" ] || { echo "ERROR: chosen arbiter fee $((GA1 - GA0)) != $GF" >&2; exit 1; }
[ "$((SEL1 - SEL0))" -eq "$((VALUE - GF))" ] || { echo "ERROR: seller got $((SEL1 - SEL0)), want $((VALUE - GF))" >&2; exit 1; }
zbondz escrow done --validator validator0 --setup "$HG" --txid "$t"
zbondz escrow done --validator validator2 --setup "$HG" --txid "$t"

step "f4. $ARB signs a second, different ruling on the same deal -> StakeSlash -> pen_100"
zbond escrow rule --arbiter "$ARB" --setup-dir "$X" --outcome release --out "$X/ruling-2.json"
expect_fail "the same ruling twice is no evidence (STF)" "E_SLASH_EVIDENCE" zbond escrow slash --user alice --ruling "$X/ruling.json" --ruling "$X/ruling.json"
expect_fail "seat signs a penalty without StakeSlash (own check)" "not slashed" zbond escrow slash-sign --validator validator0 --arbiter "$ARB"
zbond escrow slash --user alice --ruling "$X/ruling.json" --ruling "$X/ruling-2.json"
zbond escrow stake-status --arbiter "$ARB" | grep -q '^STAKE=slashed' || { echo "ERROR: $ARB not slashed" >&2; exit 1; }
expect_fail "second StakeSlash (STF)" "E_STAKE_DUP" zbond escrow slash --user bob --ruling "$X/ruling.json" --ruling "$X/ruling-2.json"
expect_fail "seat signs the other arbiter's penalty (own check)" "not slashed" zbond escrow slash-sign --validator validator0 --arbiter "$OTHER"
zbond escrow slash-sign --validator validator0 --arbiter "$ARB"
expect_fail "broadcast with one seat signature (below t_seal)" "valid seat signatures" zbondz escrow slash-broadcast --arbiter "$ARB"
zbond escrow slash-sign --validator validator2 --arbiter "$ARB"
out="$(zbondz escrow slash-broadcast --arbiter "$ARB")"; echo "$out"
PT="$(echo "$out" | sed -n 's/^PENALTY_TXID=//p')"; COURT="$(echo "$out" | sed -n 's/^COURT_ADDR=//p')"; CZ="$(echo "$out" | sed -n 's/^COURT_ZAT=//p')"
h="$(mine_tx "$PT")"; echo "pen_100 mined at height $h"
TXIDS["pen_100 $ARB"]="$PT"; HEIGHTS["pen_100 $ARB"]="$h"
read -r V0 A0 <<<"$(vout_of "$PT" 0)"
echo "zebrad: pen_100 output 0 = $V0 zat to $A0"
[ "$V0" = "$CZ" ] && [ "$A0" = "$COURT" ] && [ "$CZ" -eq "$((STAKE - 10000))" ] || { echo "ERROR: penalty output is not stake − fee_t to the court pool" >&2; exit 1; }

step "f5. refunds after refund_after = $RA (CLTV by height; now $(tip))"
expect_fail "refund before refund_after (own check)" "refuses the refund" zbondz escrow stake-refund --arbiter "$OTHER"
expect_fail "refund before refund_after (Zcash consensus, CLTV)" "refused\|rejected\|locked\|rror" zbondz escrow stake-refund --arbiter "$OTHER" --force
mine "$(( RA - $(tip) ))"
expect_fail "refund of the slashed stake (own replay; pen_100 already spent the output)" "is slashed" zbondz escrow stake-refund --arbiter "$ARB"
out="$(zbondz escrow stake-refund --arbiter "$OTHER")"; echo "$out"
RT="$(echo "$out" | sed -n 's/^REFUND_TXID=//p')"; h="$(mine_tx "$RT")"; echo "refund mined at height $h"
TXIDS["refund $OTHER"]="$RT"; HEIGHTS["refund $OTHER"]="$h"
read -r V0 A0 <<<"$(vout_of "$RT" 0)"
echo "zebrad: refund output 0 = $V0 zat to $A0 ($OTHER's own P2PKH)"
[ "$V0" -eq "$((STAKE - 10000))" ] || { echo "ERROR: refund is not stake − fee_t" >&2; exit 1; }

step "zbond-verify: recompute the forum chain; escrow lifecycle"
"$BIN_DIR/zbond-verify" --node "$NODE" | tee "$D/verify.txt" | grep -E "escrow|stake|recompute|\[FAIL\]" || true
grep -q "\[FAIL\]" "$D/verify.txt" && { echo "ERROR: zbond-verify reports a failure" >&2; exit 1; }

step "summary"
zbond escrow stake-status
for k in "${!TXIDS[@]}"; do printf '%-22s height %-6s txid %s\n' "$k" "${HEIGHTS[$k]}" "${TXIDS[$k]}"; done | sort
echo "drawn arbiter: $ARB (fee $ARB_FEE bp → $F zat); slashed: pen_100 $CZ zat to the court pool $COURT; $OTHER refunded"
echo "chosen arbiter: the parties named $OTHER, it consented at $GFEE bp and was assigned without the lottery (fee $GF zat)"
echo
echo "ARBITER STAKE + FEE E2E OK"
