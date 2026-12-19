#!/usr/bin/env bash
# End-to-end governance run on the LOCAL Zcash regtest, ending with a REAL treasury payout (D-82, step 2):
#   regtest up -> FROST 2-of-3 treasury keygen -> fund treasury + member wallets (zingo) -> devnet genesis bound to
#   the treasury UFVK -> IDs + nicks -> proposal with a bond paid from alice's member wallet (binary FeePay memo)
#   -> encrypted votes with fees paid the same way -> tally -> ValidatorConfirm 2-of-3 -> real payout: PCZT,
#   Halo2 proof, policy_check by each seat, FROST 2-of-3 (rerandomized), broadcast, mined -> SpendExecuted
#   -> zkf-verify (own lightwalletd scan, payout recovered with the treasury OVK) -> VERIFIED.
#   Anchors (spec §10 p. 4): the leader publishes H("ZKF_Anchor_v1", chain_id, height, block_hash, state_root) from a
#   single-key anchor wallet (UFVK in genesis) every ANCHOR_EVERY devnet blocks and at every §9 event (tally result,
#   SpendApproved, SpendExecuted); zkf-verify finds them by its own scan of that UFVK and checks them.
#
# Usage: e2e.sh [WORK_DIR]
# Env:   ZKF_REGTEST_BIN, ZKF_REGTEST_DATA (as for up.sh); BIN_DIR (default <forum>/target/debug, built if missing);
#        PORT (devnet API, 7660), BLOCK_MS (devnet block interval, 1000), MINE_EVERY (seconds between regtest
#        blocks while the devnet runs, 2), PAYOUT_ZAT (100000000), TREASURY_ZAT (1000000000), KEEP=1 keeps the node,
#        ANCHOR_EVERY (devnet blocks between periodic anchors, 30), ANCHOR_ZAT (anchor wallet funding, 2000000).
# Regtest only: the payout is real Zcash value on a local chain; never point this at a public network.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
FORUM="$(cd "$HERE/.." && pwd)"
. "$HERE/env.sh"
D="${1:-$ZKF_REGTEST_DATA/e2e-$(date +%Y%m%d-%H%M%S)}"
BIN_DIR="${BIN_DIR:-$FORUM/target/debug}"
PORT="${PORT:-7660}"
BLOCK_MS="${BLOCK_MS:-1000}"
MINE_EVERY="${MINE_EVERY:-2}"
PAYOUT_ZAT="${PAYOUT_ZAT:-100000000}"
TREASURY_ZAT="${TREASURY_ZAT:-1000000000}"
MEMBER_ZAT="${MEMBER_ZAT:-5000000}"
KEEP="${KEEP:-0}"
ANCHOR_EVERY="${ANCHOR_EVERY:-30}"
ANCHOR_ZAT="${ANCHOR_ZAT:-2000000}"
LWD="$LWD_URL"
NODE="http://127.0.0.1:$PORT"
mkdir -p "$D"
D="$(cd "$D" && pwd)"
[ -e "$D/demo" ] && { echo "work dir $D already used; give a fresh one" >&2; exit 2; }

step() { echo; echo "== $*"; }
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; done; }
trap cleanup EXIT
par() { local ps=() rc=0; for c in "$@"; do bash -c "$c" & ps+=($!); done; for p in "${ps[@]}"; do wait "$p" || rc=1; done; return $rc; }

if [ ! -x "$BIN_DIR/zkf" ] || [ ! -x "$BIN_DIR/zkf-testnet" ] || [ "${BUILD:-1}" = 1 ]; then
  step "build (feature testnet)"
  (cd "$FORUM" && cargo build -q -p zkf-devnet -p zkf-testnet --features zkf-devnet/testnet)
fi
ZT() { "$BIN_DIR/zkf-testnet" --network regtest --lightwalletd "$LWD" "$@"; }
zkf() { "$BIN_DIR/zkf" --demo "$D/demo" --node "$NODE" "$@"; }
export -f zkf ZT
export BIN_DIR D NODE LWD

step "1. regtest up (zebrad + lightwalletd + zingo wallet; idempotent)"
"$HERE/up.sh" >"$D/up.log" 2>&1 || { cat "$D/up.log"; exit 1; }
grep -E '^(lightwalletd|tip_height|nu7)=' "$ZKF_REGTEST_DATA/ENDPOINTS"
ZT info

step "2. treasury: FROST 2-of-3 (local DKG), regtest UA; shares 0600 in $D/treasury"
ZT keygen --out "$D/treasury" | tail -n 2
TUA="$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["ua"])' "$D/treasury/treasury.public.json")"

step "3. member wallets (single key, binary memo), the grant recipient and the operator's anchor wallet"
mkdir -p "$D/demo/wallets"
for u in alice bob carol grantee anchor; do ZT wallet new --out "$D/demo/wallets/$u.wallet.json" | tail -n 1 | sed "s/^/$u: /"; done
ua() { "$BIN_DIR/zkf-testnet" wallet address --wallet "$D/demo/wallets/$1.wallet.json"; }

step "4. fund from the zingo wallet: treasury deposit (text memo = plain donation) and the members"
"$HERE/pay.sh" "$TUA" "$TREASURY_ZAT" "$(printf 'zkf treasury deposit' | od -An -tx1 | tr -d ' \n')"
for u in alice bob carol; do "$HERE/pay.sh" "$(ua "$u")" "$MEMBER_ZAT" "$(printf "member $u" | od -An -tx1 | tr -d ' \n')"; done
"$HERE/pay.sh" "$(ua anchor)" "$ANCHOR_ZAT" "$(printf 'zkf anchor wallet funding' | od -An -tx1 | tr -d ' \n')"
"$HERE/mine.sh" 3 >/dev/null
for u in alice bob carol grantee anchor; do ZT wallet balance --wallet "$D/demo/wallets/$u.wallet.json" | tail -n 1 | sed "s/^/$u: /"; done
ZT scan --keys "$D/treasury" | tail -n 1

step "5. devnet genesis bound to the real treasury UFVK and the anchor wallet UFVK; leader with its own scan, anchoring"
zkf genesis --seed "zkf-e2e-$(date +%s)" --treasury-public "$D/treasury/treasury.public.json" --lightwalletd "$LWD" \
  --anchor-wallet "$D/demo/wallets/anchor.wallet.json"
"$BIN_DIR/zkf-node" --data "$D/node" --genesis "$D/demo/genesis.cbor" --keys "$D/demo" --port "$PORT" --block-ms "$BLOCK_MS" \
  --zcash "lightwalletd=$LWD" --treasury-keys "$D/treasury" \
  --anchor-wallet "$D/demo/wallets/anchor.wallet.json" --anchor-every "$ANCHOR_EVERY" >"$D/node.log" 2>&1 &
NODE_PID=$!
[ "$KEEP" = 1 ] || PIDS+=($NODE_PID)
for _ in $(seq 200); do zkf status >/dev/null 2>&1 && break; sleep 0.2; done
zkf status | head -n 2
# Zcash blocks keep coming while the devnet runs (payments need zc_conf confirmations)
( while kill -0 "$NODE_PID" 2>/dev/null; do "$HERE/mine.sh" 1 >/dev/null 2>&1 || true; sleep "$MINE_EVERY"; done ) &
PIDS+=($!)

step "6. identities and nicks"
par "zkf id register --user alice && zkf name commit --user alice --name alice && zkf name reveal --user alice" \
    "zkf id register --user bob   && zkf name commit --user bob   --name bob   && zkf name reveal --user bob" \
    "zkf id register --user carol && zkf name commit --user carol --name carol && zkf name reveal --user carol"
zkf wait --blocks 3

step "7. alice proposes a grant of $PAYOUT_ZAT zat to the grantee's UA; bond paid from her member wallet (bound memo)"
OUT="$(zkf propose --user alice --amount "$PAYOUT_ZAT" --to "$(ua grantee)" --title "Regtest grant" --body "Real payout on regtest" --method 3)"
echo "$OUT"
PID="$(echo "$OUT" | sed -n 's/^PID=//p')"

step "8. encrypted votes, fees f_v paid from member wallets (bound memo)"
par "zkf vote --user alice --proposal $PID --choice yes" \
    "zkf vote --user bob   --proposal $PID --choice yes" \
    "zkf vote --user carol --proposal $PID --choice no"

step "9. tally (2-of-3 decryption shares) and ValidatorConfirm 2-of-3 (each on its own replay)"
par "zkf tally-share --member validator0 --proposal $PID" "zkf tally-share --member validator2 --proposal $PID"
zkf wait --proposal "$PID" --phase decided
par "zkf confirm --validator validator0 --proposal $PID" "zkf confirm --validator validator1 --proposal $PID"
zkf wait --proposal "$PID" --phase approved
zkf status --proposal "$PID"
BEFORE="$(ZT wallet balance --wallet "$D/demo/wallets/grantee.wallet.json" | sed -n 's/^balance \([0-9]*\) zat.*/\1/p')"

step "10. REAL payout: PCZT + Halo2 proof; seats validator0 and validator2 run policy_check, FROST 2-of-3; broadcast"
OUT="$(zkf execute --proposal "$PID" --signers validator0,validator2 --submitter validator0)"
echo "$OUT"
TXID="$(echo "$OUT" | sed -n 's/^PAYOUT_TXID=//p')"
zkf wait --proposal "$PID" --phase executed >/dev/null
zkf status --proposal "$PID"

step "11. payout transaction as zebrad sees it (getrawtransaction … 1)"
rpc getrawtransaction "[\"$TXID\", 1]" | python3 -I -c '
import json,sys
r=json.load(sys.stdin)
if r.get("error"): sys.exit("rpc error: "+json.dumps(r["error"]))
t=r["result"]
iw=t.get("ironwood") or t.get("vIronwood") or {}
acts=iw.get("actions", iw if isinstance(iw,list) else [])
print("txid          ", t["txid"])
print("height        ", t.get("height"), " confirmations", t.get("confirmations"), " blockhash", t.get("blockhash"))
raw=bytes.fromhex(t["hex"]); branch=int.from_bytes(raw[8:12],"little")
print("version       ", t.get("version"), " versiongroupid", t.get("versiongroupid"), " consensus branch %08x (header bytes 8..12)" % branch)
if branch != 0x77190ad9: sys.exit("payout tx is not under the NU7 branch")
print("expiryheight  ", t.get("expiryheight"), " locktime", t.get("locktime"))
print("transparent   ", "vin", len(t.get("vin",[])), "vout", len(t.get("vout",[])))
print("sapling/orchard", len(t.get("vShieldedSpend",[])), len(t.get("vShieldedOutput",[])), len((t.get("orchard") or {}).get("actions",[])))
print("ironwood      ", len(acts), "actions; valueBalance", iw.get("valueBalance", iw.get("valueBalanceZat")) if isinstance(iw,dict) else "?")
'
GRANTEE="$(ZT wallet balance --wallet "$D/demo/wallets/grantee.wallet.json")"
echo "$GRANTEE"
AFTER="$(echo "$GRANTEE" | sed -n 's/^balance \([0-9]*\) zat.*/\1/p')"
echo "grantee balance (scanned with the grantee's own IVK): $BEFORE -> $AFTER zat"
[ "$((AFTER - BEFORE))" -eq "$PAYOUT_ZAT" ] || { echo "ERROR: grantee balance did not increase by $PAYOUT_ZAT" >&2; exit 1; }

step "12. anchors: wait until every anchor up to the SpendExecuted block is mined, then zc_conf more Zcash blocks"
H_EXEC="$(curl -sS --noproxy '*' "$NODE/status" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)["height"])')"
echo "devnet height after SpendExecuted: $H_EXEC (anchors required up to the last §9 event)"
for i in $(seq 300); do
  Q="$(curl -sS --noproxy '*' "$NODE/status" | python3 -I -c '
import json,sys
q=json.load(sys.stdin).get("anchor_queue")
if q is None: sys.exit("node has no anchor worker")
print(" ".join(map(str,q)))')"
  HEAD="${Q%% *}"
  if [ -z "$Q" ] || [ "$HEAD" -gt "$H_EXEC" ]; then break; fi
  [ $((i % 10)) = 1 ] && echo "  anchor queue (not yet mined): $Q"
  sleep 2
done
[ -z "$Q" ] || [ "$HEAD" -gt "$H_EXEC" ] || { echo "ERROR: anchors up to $H_EXEC not mined in time" >&2; grep 'anchor' "$D/node.log" | tail >&2; exit 1; }
"$HERE/mine.sh" 3 >/dev/null
sleep 4
grep 'zkf-node: anchor' "$D/node.log" | tail -n 20

step "13. zkf-verify: recompute the devnet, own lightwalletd scan of the treasury, payout and anchors on the real chain"
"$BIN_DIR/zkf-verify" --node "$NODE" --zcash "lightwalletd=$LWD" --treasury-public "$D/treasury/treasury.public.json" \
  --anchor-every "$ANCHOR_EVERY" --html "$D/verify.html" | tee "$D/verify.txt"
grep -q 'VERIFIED' "$D/verify.html" || { echo "ERROR: report is not VERIFIED" >&2; exit 1; }
grep -q '^\[OK  \] anchors:' "$D/verify.txt" || { echo "ERROR: no anchors OK line" >&2; exit 1; }
if grep -q '^\[WARN\] anchors' "$D/verify.txt"; then echo "ERROR: anchors WARN" >&2; exit 1; fi
echo
echo "E2E OK: payout tx $TXID, grantee +$PAYOUT_ZAT zat, $(grep -c '^\[OK  \] anchor:' "$D/verify.txt") anchor(s) checked, report $D/verify.html (VERIFIED)"
