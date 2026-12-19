#!/usr/bin/env bash
# D-84: deal escrow with a SEALED arbiter seat, live: real Zcash regtest transactions (Ironwood) + the forum devnet
# chain (zbond-node leader, genesis --escrow-sealed: 3 validators with KEM keys, arbiters arbiter0..2 registered).
#   (a) happy path:  two-dealer DKG (buyer, seller; no arbiter) -> EscrowSeal x2 -> SealAck x3 -> EscrowOpened ->
#                    deposit -> buyer + seller sign RELEASE -> seller paid -> EscrowDone; the seal is never opened
#   (b) dispute:     same setup -> deposit -> live refusals (see c) -> DisputeOpen by the buyer -> ArbiterAssigned
#                    by lottery at the next block -> validators ShareRelease -> arbiter reconstructs seat 3 ->
#                    hybrid ruling REFUND -> arbiter + buyer sign -> buyer refunded -> EscrowDone
#   (c) live negatives (inside b): ShareRelease before DisputeOpen rejected by the STF (E_ESC_NO_ARBITER);
#                    a validator's own check refuses it; arbiter collect before assignment refused; seller + arbiter
#                    before the dispute fail (no arbiter share exists); a non-assigned arbiter cannot reconstruct;
#                    one release is below threshold; a ruling of another arbiter is refused by the signer.
#   (d) D-85 seller collateral: setup with --collateral; the buyer's deposit is refused until the seller's
#                    collateral is in the escrow; seller pays it, buyer pays -> DisputeOpen -> lottery arbiter ->
#                    hybrid ruling COMPENSATE:<damage> -> arbiter + buyer sign -> buyer gets price + damage out of the
#                    collateral, seller gets the rest of its collateral; the seller cannot co-sign a compensation;
#                    damage above the collateral and a damage other than the ruled one are refused.
#   (e) D-85, the buyer never pays but disputes: every signer reads the deposit memos in its own scan -> the
#                    arbiter's COMPENSATE is refused (Underfunded); REFUND by arbiter + seller returns the whole
#                    collateral to the seller, nothing to the buyer.
#   (f) D-93 seat-key epochs (А-31.3): the validators publish next-epoch KEM keys; a deal is sealed to them; next
#                    epoch they re-seal their pieces to newer keys (SealRotate) and destroy the old ones: the seals on
#                    chain no longer open with anything they hold; dispute -> releases from the re-sealed pieces ->
#                    arbiter reconstructs seat 3 -> REFUND.
# Every dispute (D-94, А-31.4): the lottery waits for the hash of Zcash block z = zc_tip + beacon_k; t_seal validators
# vote it from their own lightwalletd once their tip passed z + zc_conf; arbiter = H(v2, hash_z ‖ setup_hash).
# Forum chain: mock treasury (the escrow flow does not touch the treasury); Zcash side: real regtest.
#
# Usage: escrow-sealed-e2e.sh [WORK_DIR]  (fresh dir; key files land there — never commit them)
# Env:   ZBOND_REGTEST_BIN, ZBOND_REGTEST_DATA (regtest must be running); BIN_DIR (default <forum>/target/debug, built
#        with --features zbond-devnet/testnet if missing or BUILD=1); AMOUNT (100000000 zat); PORT (7681).
# Mining only through mine.sh (getblocktemplate).
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
FORUM="$(cd "$HERE/.." && pwd)"
. "$HERE/env.sh"
D="${1:-$ZBOND_REGTEST_DATA/escrow-sealed-e2e-$(date +%Y%m%d-%H%M%S)}"
# RELEASE=1: optimized binaries (target/release). Every CLI step replays the forum chain and checks each block's
# ML-DSA certificate; in a debug build that costs ~17 ms a block, so long runs (the (f) epochs) take hours.
PROFILE_DIR=debug; [ "${RELEASE:-0}" = 1 ] && PROFILE_DIR=release
BIN_DIR="${BIN_DIR:-$FORUM/target/$PROFILE_DIR}"
AMOUNT="${AMOUNT:-100000000}"
COLLATERAL="${COLLATERAL:-$((AMOUNT / 2))}"
DAMAGE="${DAMAGE:-$((AMOUNT / 5))}"
PORT="${PORT:-7681}"
NODE="http://127.0.0.1:$PORT"
FEE=10000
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
tip() { rpc_result getblockcount; }
# The forum chain's Zcash view (mock, --zc-mine-per-block 0) mirrors the regtest tip: z of the lottery beacon (§15.14)
# is a regtest height, so both must count the same blocks.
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
    if out="$(zbond escrow beacon --validator "$1" --setup "$2" --lightwalletd "$LWD" --network regtest 2>&1)"; then
      echo "$out" | head -n 1; return 0
    fi
    echo "$out" | grep -q NOT_YET || { echo "$out" >&2; exit 1; }
    mine 1
  done
  echo "ERROR: beacon vote never possible" >&2; exit 1
}
draw() { # draw SETUP_HASH OUT: §15.14 beacon votes of t_seal = 2 validators, then the lottery at the next block
  local z; z="$(zbond escrow status --setup "$1" | sed -n 's/^BEACON_Z=//p')"
  [ -n "$z" ] || { echo "ERROR: no beacon height on the forum chain" >&2; exit 1; }
  echo "lottery beacon: hash of Zcash block $z (regtest tip $(tip))"
  # validator1 sees the dispute early (its journal keeps tip < z) and is told to wait
  expect_fail "beacon vote before Zcash block z exists" "NOT_YET" \
    zbond escrow beacon --validator validator1 --setup "$1" --lightwalletd "$LWD" --network regtest
  beacon_vote validator0 "$1"
  # validator2 first sees the dispute only now, when block z exists: it abstains for good (А-38.1)
  expect_fail "beacon vote of a seat that first saw the dispute after block z" "STALE" \
    zbond escrow beacon --validator validator2 --setup "$1" --lightwalletd "$LWD" --network regtest
  zbond wait --blocks 2 >/dev/null
  zbond escrow status --setup "$1" | grep -q '^ARBITER=' && { echo "ERROR: lottery before t_seal beacon votes" >&2; exit 1; }
  beacon_vote validator1 "$1"
  zbond wait --blocks 2 >/dev/null
  zbond escrow status --setup "$1" | tee "$2"
}
epoch_now() { zbond escrow seat-keys --user alice --out /dev/null | sed -n 's/^EPOCH=//p'; }
wait_epoch() { while [ "$(epoch_now)" -lt "$1" ]; do zbond wait --blocks 10 >/dev/null; done; }
declare -A TXIDS HEIGHTS BAL

step "0. regtest (already running)"
ZT info | sed -n '1,3p'

step "1. forum devnet with the D-84 escrow config; leader node on $NODE"
# Seat-key epochs: every CLI step replays the chain and spans several blocks, and (f) must post three SeatKey, then
# three SealRotate within one epoch: 300 blocks (150 s) with RELEASE=1, 800 (400 s) with debug binaries.
EPOCH_DEFAULT=800; [ "$PROFILE_DIR" = release ] && EPOCH_DEFAULT=300
ZBOND_DEMO_EPOCH_LEN="${ZBOND_DEMO_EPOCH_LEN:-$EPOCH_DEFAULT}" zbond genesis --seed "zbond-sealed-e2e-$(date +%s)" --escrow-sealed | head -n 3
"$BIN_DIR/zbond-node" --data "$D/node" --genesis "$D/demo/genesis.cbor" --keys "$D/demo" --port "$PORT" --block-ms 500 \
  --zc-mine-per-block 0 --zc-start-tip "$(tip)" >"$D/node.log" 2>&1 &
PIDS+=($!)
for _ in $(seq 200); do zbond status >/dev/null 2>&1 && break; sleep 0.2; done
BUYER_ID="$(zbond id register --user alice | sed -n 's/.*ID \([0-9a-f]*\) registered.*/\1/p')"
SELLER_ID="$(zbond id register --user bob | sed -n 's/.*ID \([0-9a-f]*\) registered.*/\1/p')"
zbond id register --user carol >/dev/null
echo "buyer alice $BUYER_ID"; echo "seller bob $SELLER_ID"

step "2. Zcash wallets (buyer, seller); fund the buyer from the zingo wallet"
mkdir -p "$D/wallets"
for u in buyer seller; do ZT wallet new --out "$D/wallets/$u.wallet.json" | tail -n 1 | sed "s/^/$u: /"; done
"$HERE/pay.sh" "$(ua buyer)" "$((2 * AMOUNT + 1000000))" "$(printf 'zbond sealed escrow buyer' | od -An -tx1 | tr -d ' \n')"
mine 1
echo "buyer $(bal buyer) zat, seller $(bal seller) zat"

deal() { # deal NAME [COLLATERAL [nopay]]: DKG in two directories, seals, acks, EscrowOpened, deposit(s)
  local n="$1" dir="$D/$1" G="$D/demo/genesis.cbor" coll="${2:-0}" nopay="${3:-}"
  local B="$dir/buyer" S="$dir/seller" X="$dir/exec"
  local deal32 terms; deal32="$(rnd32)"; terms="$(rnd32)"
  local p=(--genesis "$G" --deal "$deal32" --terms-hash "$terms" --amount "$AMOUNT" --seller "$(ua seller)" --buyer "$(ua buyer)"
           --buyer-id "$BUYER_ID" --seller-id "$SELLER_ID" --birthday "$(tip)" --collateral "$coll")
  step "$n: two-dealer DKG (buyer = seat 1, seller = seat 2; seat 3 sealed to the validators), separate dirs"
  local try=0
  while :; do
    try=$((try + 1)); rm -rf "$B" "$S"; mkdir -p "$B" "$S"
    ZT escrow sealed-dkg start --dir "$B" --role buyer "${p[@]}" | tail -n 1 | sed 's/^/buyer  /'
    ZT escrow sealed-dkg start --dir "$S" --role seller "${p[@]}" | tail -n 1 | sed 's/^/seller /'
    cp "$S/seller.dkg-commit.json" "$B/"; cp "$B/buyer.dkg-commit.json" "$S/"     # exchange commitments
    ZT escrow sealed-dkg reveal --dir "$B" --role buyer --peer-commit "$B/seller.dkg-commit.json" >/dev/null
    ZT escrow sealed-dkg reveal --dir "$S" --role seller --peer-commit "$S/buyer.dkg-commit.json" >/dev/null
    cp "$S/seller.dkg-reveal.json" "$B/"; cp "$B/buyer.dkg-reveal.json" "$S/"     # exchange reveals
    set +e
    ZT escrow sealed-dkg share --dir "$B" --role buyer --peer-reveal "$B/seller.dkg-reveal.json"; rb=$?
    ZT escrow sealed-dkg share --dir "$S" --role seller --peer-reveal "$S/buyer.dkg-reveal.json"; rs=$?
    set -e
    if [ $rb = 3 ] && [ $rs = 3 ]; then echo "odd ỹ: rerun ($try)"; continue; fi
    [ $rb = 0 ] && [ $rs = 0 ] || { echo "ERROR: DKG share step failed" >&2; exit 1; }
    break
  done
  install -m 600 "$S/seller.dkg-to-buyer.share.json" "$B/"; install -m 600 "$B/buyer.dkg-to-seller.share.json" "$S/"
  # D-93: each party seals to the seat keys in effect now, read from its own replay of the forum chain
  zbond escrow seat-keys --user alice --out "$B/seat-keys.json" | head -n 1
  zbond escrow seat-keys --user bob --out "$S/seat-keys.json" >/dev/null
  local ob os; ob="$(ZT escrow sealed-dkg finish --dir "$B" --role buyer --peer-share "$B/seller.dkg-to-buyer.share.json" --peer-reveal "$B/seller.dkg-reveal.json" --genesis "$G" --seat-keys "$B/seat-keys.json")"
  os="$(ZT escrow sealed-dkg finish --dir "$S" --role seller --peer-share "$S/buyer.dkg-to-seller.share.json" --peer-reveal "$S/buyer.dkg-reveal.json" --genesis "$G" --seat-keys "$S/seat-keys.json")"
  local hb hs; hb="$(echo "$ob" | sed -n 's/^SETUP_HASH=//p')"; hs="$(echo "$os" | sed -n 's/^SETUP_HASH=//p')"
  [ -n "$hb" ] && [ "$hb" = "$hs" ] || { echo "ERROR: setup hashes differ: $hb / $hs" >&2; exit 1; }
  echo "both parties: setup v2 $hb, escrow UA $(echo "$ob" | sed -n 's/^ESCROW_UA=//p' | cut -c1-24)…"
  SH["$n"]="$hb"
  for r in buyer seller; do ZT escrow check --setup "$dir/$r" --role "$r" | head -n 1; done
  step "$n: EscrowSeal of both dealers on the forum chain; validators check their pieces (own replay) and ack"
  if [ "$n" = a-happy ]; then # А-39.3: a seal whose seat keys are not the chain's (as from a forged --seat-keys file)
    python3 -c 'import json,sys; j=json.load(open(sys.argv[1])); j["seat_keys_digest"]="00"*32; json.dump(j,open(sys.argv[2],"w"))' \
      "$B/buyer.escrow-seal.json" "$D/forged.escrow-seal.json"
    expect_fail "seal to seat keys that are not the chain's (А-39.3)" "not the chain's keys" \
      zbond escrow seal --user alice --seal "$D/forged.escrow-seal.json"
  fi
  zbond escrow seal --user alice --seal "$B/buyer.escrow-seal.json"
  expect_fail "deposit gate with one seal" "not on chain yet" zbond escrow check-opened --user alice --setup-dir "$B"
  zbond escrow seal --user bob --seal "$S/seller.escrow-seal.json"
  expect_fail "deposit gate before EscrowOpened" "not EscrowOpened" zbond escrow check-opened --user alice --setup-dir "$B"
  for v in 0 1; do zbond escrow ack --validator "validator$v" --setup "$hb"; done
  expect_fail "deposit gate at t_seal acks (no margin, А-31.2)" "the client waits for t_seal + 1" zbond escrow check-opened --user alice --setup-dir "$B"
  zbond escrow ack --validator validator2 --setup "$hb"
  zbond escrow check-opened --user alice --setup-dir "$B" | head -n 1
  zbond escrow check-opened --user bob --setup-dir "$S" | head -n 1
  local out t h
  if [ "$coll" -gt 0 ]; then
    step "$n: D-85 seller collateral $coll zat into the same escrow; the buyer pays only after it is in"
    expect_fail "buyer deposit before the seller's collateral" "collateral is not in the escrow yet" \
      ZT escrow deposit --setup "$B" --wallet "$D/wallets/buyer.wallet.json"
    out="$(ZT escrow deposit --setup "$S" --wallet "$D/wallets/seller.wallet.json" --as seller)"; echo "$out" | tail -n 2
    t="$(echo "$out" | sed -n 's/^DEPOSIT_TXID=//p')"; h="$(mine_tx "$t")"; echo "collateral mined at height $h"
    TXIDS["$n collateral"]="$t"; HEIGHTS["$n collateral"]="$h"
  fi
  if [ -n "$nopay" ]; then
    echo "$n: the buyer does NOT pay"
    mkdir -p "$X"; cp "$B/escrow.setup.json" "$X/"
    install -m 600 "$B/buyer.share.json" "$X/"; install -m 600 "$S/seller.share.json" "$X/"
    return 0
  fi
  step "$n: deposit from the buyer's wallet"
  out="$(ZT escrow deposit --setup "$B" --wallet "$D/wallets/buyer.wallet.json")"; echo "$out" | tail -n 2
  t="$(echo "$out" | sed -n 's/^DEPOSIT_TXID=//p')"; h="$(mine_tx "$t")"; echo "deposit mined at height $h"
  TXIDS["$n deposit"]="$t"; HEIGHTS["$n deposit"]="$h"
  ZT escrow status --setup "$B" | tail -n 1 | grep -q '^STATUS=FUNDED' || { echo "ERROR: escrow not funded" >&2; exit 1; }
  # the coordinator's directory: public setup + the signers' share files (in a real deal each signer runs on its own
  # machine; zbond-testnet's execute is single-process: each signer still checks its own PCZT copy and own view)
  mkdir -p "$X"; cp "$B/escrow.setup.json" "$X/"
  install -m 600 "$B/buyer.share.json" "$X/"; install -m 600 "$S/seller.share.json" "$X/"
}
declare -A SH
outcome() { # outcome NAME OUTCOME RECIPIENT DELTA -- execute args...   (DELTA: expected growth of RECIPIENT)
  local n="$1" o="$2" who="$3" delta="$4" X="$D/$1/exec"; shift 5
  local before out t h after
  before="$(bal "$who")"
  step "$n: $o signed by $(echo "$@" | sed -n 's/.*--signers \([a-z,]*\).*/\1/p')"
  out="$(ZT escrow execute --setup "$X" --outcome "$o" "$@")"; echo "$out"
  t="$(echo "$out" | sed -n 's/^TXID=//p')"; h="$(mine_tx "$t")"; echo "$o mined at height $h"
  ZT escrow verify --setup "$X" --txid "$t"
  after="$(bal "$who")"
  echo "$who balance (own wallet scan): $before -> $after zat (+$((after - before)))"
  [ "$((after - before))" -eq "$delta" ] || { echo "ERROR: $who balance did not grow by $delta" >&2; exit 1; }
  TXIDS["$n $o"]="$t"; HEIGHTS["$n $o"]="$h"; BAL["$n $who"]="$before -> $after"
  step "$n: EscrowDone (t_seal = 2 validator votes on the outcome txid)"
  if [ "$n" = a-happy ]; then # А-31.9: a seat votes only for a txid its own Zcash node has mined
    expect_fail "EscrowDone vote for a txid unknown to the own Zcash node" "does not know this txid" \
      zbond escrow done --validator validator0 --setup "${SH[$n]}" --txid "$(printf '%064d' 7)" --lightwalletd "$LWD" --network regtest
  fi
  zbond escrow done --validator validator0 --setup "${SH[$n]}" --txid "$t" --lightwalletd "$LWD" --network regtest
  zbond escrow done --validator validator1 --setup "${SH[$n]}" --txid "$t" --lightwalletd "$LWD" --network regtest
  zbond escrow status --setup "${SH[$n]}" | tee "$D/$n/forum-status.txt"
  grep -q '^PHASE=done' "$D/$n/forum-status.txt" || { echo "ERROR: escrow not done on the forum chain" >&2; exit 1; }
}

# (a) happy path: the seal is never opened
deal a-happy
outcome a-happy release seller "$((AMOUNT - FEE))" -- --signers buyer,seller --confirm-receipt yes
grep -q 'ShareRelease' "$D/a-happy/forum-status.txt" && { echo "ERROR: a release happened on the happy path" >&2; exit 1; }
expect_fail "ShareRelease after EscrowDone (STF)" "E_ESC_DONE" zbond escrow release --validator validator2 --setup "${SH[a-happy]}" --unchecked
echo "a-happy: no DisputeOpen, no ArbiterAssigned, no ShareRelease: seat 3 stayed sealed"

# (b) dispute -> lottery arbiter -> release -> arbiter + buyer refund, with (c) live negatives first
deal b-dispute
X="$D/b-dispute/exec"; H="${SH[b-dispute]}"
step "b-dispute: (c) live negatives before DisputeOpen"
expect_fail "validator's own check: release before dispute" "no ArbiterAssigned" zbond escrow release --validator validator0 --setup "$H"
expect_fail "ShareRelease before DisputeOpen (STF)" "E_ESC_NO_ARBITER" zbond escrow release --validator validator0 --setup "$H" --unchecked
expect_fail "arbiter collect before assignment" "no ArbiterAssigned" zbond escrow collect --arbiter arbiter0 --setup-dir "$X"
expect_fail "seller + arbiter before the dispute (no arbiter share exists)" "arbiter.share.json" \
  ZT escrow execute --setup "$X" --outcome release --signers arbiter,seller
expect_fail "non-party DisputeOpen (STF)" "E_ESC_NOT_PARTY" zbond escrow dispute --user carol --setup "$H"
step "b-dispute: DisputeOpen by the buyer; the arbiter is drawn from the hash of a future Zcash block (D-94)"
zbond escrow dispute --user alice --setup "$H"
draw "$H" "$D/b-dispute/assigned.txt"
ARB="$(sed -n 's/^ARBITER=//p' "$D/b-dispute/assigned.txt")"
[ -n "$ARB" ] || { echo "ERROR: no arbiter assigned" >&2; exit 1; }
OTHER=arbiter0; [ "$ARB" = arbiter0 ] && OTHER=arbiter1
step "b-dispute: validators release their pieces of f_i(3) to $ARB"
zbond escrow release --validator validator0 --setup "$H"
expect_fail "arbiter cannot sign: one release is below t_seal" "cannot reconstruct" zbond escrow collect --arbiter "$ARB" --setup-dir "$X"
expect_fail "arbiter + buyer before the arbiter has its share" "arbiter.share.json" \
  ZT escrow execute --setup "$X" --outcome refund --signers arbiter,buyer
zbond escrow release --validator validator1 --setup "$H"
expect_fail "a non-assigned arbiter collects" "assigned arbiter is" zbond escrow collect --arbiter "$OTHER" --setup-dir "$X"
zbond escrow collect --arbiter "$ARB" --setup-dir "$X"
ZT escrow check --setup "$X" --role arbiter | head -n 1
zbond escrow rule --arbiter "$ARB" --setup-dir "$X" --outcome refund --out "$X/ruling.json"
zbond escrow rule --arbiter "$OTHER" --setup-dir "$X" --outcome refund --out "$X/ruling-other.json"
expect_fail "ruling signed by a non-assigned arbiter" "not by the arbiter assigned" \
  ZT escrow execute --setup "$X" --outcome refund --signers arbiter,buyer --sealed-ruling "$X/ruling-other.json" --assigned "$X/arbiter.assigned.json"
expect_fail "arbiter asked for release under a refund ruling" "names refund" \
  ZT escrow execute --setup "$X" --outcome release --signers arbiter,seller --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json"
outcome b-dispute refund buyer "$((AMOUNT - FEE))" -- --signers arbiter,buyer --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json"

# (d) D-85: seller collateral in the deal escrow; the arbiter's ruling pays the buyer's damage out of it
deal d-collateral "$COLLATERAL"
X="$D/d-collateral/exec"; H="${SH[d-collateral]}"
ZT escrow status --setup "$X" | tail -n 3
step "d-collateral: DisputeOpen by the buyer (goods defective); lottery arbiter; releases; collect"
zbond escrow dispute --user alice --setup "$H"
draw "$H" "$D/d-collateral/assigned.txt"
ARB_D="$(sed -n 's/^ARBITER=//p' "$D/d-collateral/assigned.txt")"
[ -n "$ARB_D" ] || { echo "ERROR: no arbiter assigned" >&2; exit 1; }
zbond escrow release --validator validator0 --setup "$H"
zbond escrow release --validator validator2 --setup "$H"
zbond escrow collect --arbiter "$ARB_D" --setup-dir "$X"
C="compensate:$DAMAGE"
zbond escrow rule --arbiter "$ARB_D" --setup-dir "$X" --outcome "$C" --out "$X/ruling.json"
expect_fail "seller co-signs a compensation out of its own collateral" "only under an arbiter ruling" \
  ZT escrow execute --setup "$X" --outcome "$C" --signers seller,buyer --agree-refund yes
expect_fail "arbiter asked for a larger damage than it ruled" "names $C" \
  ZT escrow execute --setup "$X" --outcome "compensate:$((DAMAGE + 1))" --signers arbiter,buyer --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json"
expect_fail "damage above the collateral" "outside (0, collateral" \
  ZT escrow execute --setup "$X" --outcome "compensate:$((COLLATERAL + 1))" --signers arbiter,buyer --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json"
SELLER_BEFORE="$(bal seller)"
outcome d-collateral "$C" buyer "$((AMOUNT + DAMAGE))" -- --signers arbiter,buyer --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json"
SELLER_AFTER="$(bal seller)"
echo "seller balance (own wallet scan): $SELLER_BEFORE -> $SELLER_AFTER zat (+$((SELLER_AFTER - SELLER_BEFORE)): collateral $COLLATERAL − damage $DAMAGE − fee $FEE)"
[ "$((SELLER_AFTER - SELLER_BEFORE))" -eq "$((COLLATERAL - DAMAGE - FEE))" ] || { echo "ERROR: seller did not get the rest of its collateral" >&2; exit 1; }
BAL["d-collateral seller"]="$SELLER_BEFORE -> $SELLER_AFTER"

# (e) D-85: the buyer never pays, disputes anyway; a compensation out of the seller's collateral is impossible
deal e-unpaid "$COLLATERAL" nopay
X="$D/e-unpaid/exec"; H="${SH[e-unpaid]}"
step "e-unpaid: DisputeOpen by the buyer without having paid; lottery arbiter; releases; collect"
zbond escrow dispute --user alice --setup "$H"
draw "$H" "$D/e-unpaid/assigned.txt"
ARB_E="$(sed -n 's/^ARBITER=//p' "$D/e-unpaid/assigned.txt")"
[ -n "$ARB_E" ] || { echo "ERROR: no arbiter assigned" >&2; exit 1; }
zbond escrow release --validator validator1 --setup "$H"
zbond escrow release --validator validator2 --setup "$H"
zbond escrow collect --arbiter "$ARB_E" --setup-dir "$X"
zbond escrow rule --arbiter "$ARB_E" --setup-dir "$X" --outcome "compensate:$DAMAGE" --out "$X/ruling-comp.json"
expect_fail "compensation to a buyer that never paid (coordinator)" "less than the price" \
  ZT escrow execute --setup "$X" --outcome "compensate:$DAMAGE" --signers arbiter,buyer --sealed-ruling "$X/ruling-comp.json" --assigned "$X/arbiter.assigned.json"
zbond escrow rule --arbiter "$ARB_E" --setup-dir "$X" --outcome refund --out "$X/ruling.json"
BUYER_BEFORE="$(bal buyer)"
outcome e-unpaid refund seller "$((COLLATERAL - FEE))" -- --signers arbiter,seller --agree-refund yes --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json"
[ "$(bal buyer)" -eq "$BUYER_BEFORE" ] || { echo "ERROR: the unpaid buyer received money" >&2; exit 1; }
echo "e-unpaid: buyer unchanged ($BUYER_BEFORE zat): the collateral went back to the seller"

# (f) D-93: seat-key epochs; the pieces of an open deal are re-sealed and the old keys destroyed (forward secrecy)
step "f-rotate: the validators publish KEM keys for the next epoch (fresh random keys, kept 0600)"
E1="$(( $(epoch_now) + 1 ))"; wait_epoch "$E1" # start at an epoch boundary: all three keys target epoch E1+1
for v in 0 1 2; do zbond escrow seat-key --validator "validator$v" | head -n 1; done
wait_epoch "$((E1 + 1))"
echo "forum epoch $((E1 + 1)) (height $(zbond status | sed -n 's/^height \([0-9]*\).*/\1/p' | head -n 1))"
deal f-rotate
X="$D/f-rotate/exec"; H="${SH[f-rotate]}"
step "f-rotate: next epoch's keys; then every validator re-seals its pieces of the open deal and destroys the old key"
E2="$(( $(epoch_now) + 1 ))"
expect_fail "destroy keys up to a future epoch (А-39.9)" "past the current epoch" \
  zbond escrow forget --validator validator0 --before "$((E2 + 1))"
wait_epoch "$E2"
for v in 0 1 2; do zbond escrow seat-key --validator "validator$v" | head -n 1; done
wait_epoch "$((E2 + 1))"
expect_fail "destroy the key still in effect for the last epoch (А-39.9)" "cannot be destroyed yet" \
  zbond escrow forget --validator validator0 --before "$((E2 + 1))"
wait_epoch "$((E2 + 2))"
expect_fail "destroy the old key while an open deal still needs it" "rotate first" \
  zbond escrow forget --validator validator0 --before "$((E2 + 1))"
for v in 0 1 2; do
  zbond escrow rotate --validator "validator$v" | grep -E 'SealRotate|ROTATED'
  zbond escrow forget --validator "validator$v" --before "$((E2 + 1))" | head -n 1
done
zbond escrow status --setup "$H" | grep '^ROTATIONS='
expect_fail "the on-chain seals after the old keys are destroyed" "no own key opens" \
  zbond escrow open-check --validator validator1 --setup "$H" --from-seals
zbond escrow open-check --validator validator1 --setup "$H" | head -n 1
step "f-rotate: DisputeOpen by the seller; beacon; releases from the re-sealed pieces; arbiter rules REFUND"
zbond escrow dispute --user bob --setup "$H"
draw "$H" "$D/f-rotate/assigned.txt"
ARB_F="$(sed -n 's/^ARBITER=//p' "$D/f-rotate/assigned.txt")"
[ -n "$ARB_F" ] || { echo "ERROR: no arbiter assigned" >&2; exit 1; }
zbond escrow release --validator validator1 --setup "$H"
zbond escrow release --validator validator2 --setup "$H"
zbond escrow collect --arbiter "$ARB_F" --setup-dir "$X"
zbond escrow rule --arbiter "$ARB_F" --setup-dir "$X" --outcome refund --out "$X/ruling.json"
outcome f-rotate refund buyer "$((AMOUNT - FEE))" -- --signers arbiter,buyer --sealed-ruling "$X/ruling.json" --assigned "$X/arbiter.assigned.json"

step "zbond-verify: recompute the forum chain; escrow lifecycle"
"$BIN_DIR/zbond-verify" --node "$NODE" | tee "$D/verify.txt" | grep -E "escrow|recompute|\[FAIL\]" || true
grep -q "escrow lifecycle" "$D/verify.txt" || { echo "ERROR: no escrow lifecycle in the report" >&2; exit 1; }
grep -q "\[FAIL\]" "$D/verify.txt" && { echo "ERROR: zbond-verify reports a failure" >&2; exit 1; }

step "summary"
for k in "a-happy deposit" "a-happy release" "b-dispute deposit" "b-dispute refund" "d-collateral collateral" "d-collateral deposit" "d-collateral compensate:$DAMAGE" "e-unpaid collateral" "e-unpaid refund" "f-rotate deposit" "f-rotate refund"; do
  printf '%-22s height %-6s txid %s\n' "$k" "${HEIGHTS[$k]}" "${TXIDS[$k]}"
done
for k in "a-happy seller" "b-dispute buyer" "d-collateral buyer" "d-collateral seller" "e-unpaid seller" "f-rotate buyer"; do printf '%-22s %s zat\n' "$k" "${BAL[$k]}"; done
echo "assigned arbiter (b): $ARB; (d): $ARB_D; (e): $ARB_E; (f): $ARB_F"
echo "final: buyer $(bal buyer) zat, seller $(bal seller) zat; Zcash tip $(tip); forum height $(zbond status | sed -n 's/^height \([0-9]*\).*/\1/p' | head -n 1)"
echo
echo "SEALED ESCROW E2E OK"
