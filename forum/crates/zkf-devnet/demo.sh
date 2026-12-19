#!/usr/bin/env bash
# Hackathon governance demo on the devnet (Zcash side = deterministic mock behind TreasuryView).
#   genesis -> leader node (+ observer) -> IDs and nicks -> BudgetSpend proposal (bond paid in "Zcash")
#   -> encrypted votes (fee f_v) -> threshold tally (committee 2-of-3) -> ValidatorConfirm 2-of-3
#   -> FROST-mock treasury payout + SpendExecuted -> zkf-verify OK (+ HTML) -> tamper check fails.
# Usage: demo.sh [WORK_DIR]   env: BIN_DIR (default target/debug), PORT (7650), BLOCK_MS (1000),
#        KEEP=1 leaves the leader node running at the end (dashboard at http://127.0.0.1:PORT/; PID in WORK_DIR/leader.pid)
set -euo pipefail
BIN_DIR=${BIN_DIR:-target/debug}
D=${1:-$(mktemp -d)}
PORT=${PORT:-7650}
OBS_PORT=$((PORT + 1))
BLOCK_MS=${BLOCK_MS:-1000}
KEEP=${KEEP:-0}
mkdir -p "$D"
rm -rf "$D/demo" "$D/node" "$D/copy"

zkf() { "$BIN_DIR/zkf" --demo "$D/demo" --node "http://127.0.0.1:$PORT" "$@"; }
step() { echo; echo "== $*"; }
PIDS=()
cleanup() { for p in "${PIDS[@]}"; do kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; done; }
trap cleanup EXIT
# run commands in parallel and fail if any fails
par() { local ps=() rc=0; for c in "$@"; do bash -c "$c" & ps+=($!); done; for p in "${ps[@]}"; do wait "$p" || rc=1; done; return $rc; }
export -f zkf
export BIN_DIR D PORT

step "1. devnet genesis: 3 validators (cert 2-of-3), tally committee 2-of-3"
zkf genesis --seed zkf-hackathon-demo

step "leader node (block every ${BLOCK_MS} ms) and an observer that re-verifies every block"
"$BIN_DIR/zkf-node" --data "$D/node" --genesis "$D/demo/genesis.cbor" --keys "$D/demo" \
    --port "$PORT" --block-ms "$BLOCK_MS" >"$D/node.log" 2>&1 &
LEADER=$!
echo "$LEADER" >"$D/leader.pid"
[ "$KEEP" = 1 ] || PIDS+=($LEADER)
echo "dashboard: http://127.0.0.1:$PORT/"
for _ in $(seq 600); do zkf status >/dev/null 2>&1 && break; sleep 0.1; done
"$BIN_DIR/zkf-node" --follow "http://127.0.0.1:$PORT" --port "$OBS_PORT" --block-ms "$BLOCK_MS" >"$D/observer.log" 2>&1 &
PIDS+=($!)
zkf fund --zat 1000000000

step "2. identities (hybrid Ed25519 + ML-DSA-87) and nicks (commit-reveal); 1 nick = 1 vote"
par "zkf id register --user alice && zkf name commit --user alice --name alice && zkf name reveal --user alice" \
    "zkf id register --user bob   && zkf name commit --user bob   --name bob   && zkf name reveal --user bob" \
    "zkf id register --user carol && zkf name commit --user carol --name carol && zkf name reveal --user carol"
zkf wait --blocks 3   # nicks must be on the snapshot (h - SNAP_D)

step "3. alice proposes BudgetSpend 0.5 ZEC to the bug bounty; bond B_p paid by a Zcash tx (memo = FeePay hash)"
OUT=$(zkf propose --user alice --amount 50000000 --to u1-bugbounty-recipient-MOCK \
    --title "Bug bounty pool" --body "Allocate 0.5 ZEC to the bug bounty pool" --method 3)
echo "$OUT"
PID=$(echo "$OUT" | sed -n 's/^PID=//p')

step "4. encrypted votes (VoteEnc: exp-ElGamal on Pallas + 0-or-1 proofs), fee f_v paid in Zcash"
par "zkf vote --user alice --proposal $PID --choice yes" \
    "zkf vote --user bob   --proposal $PID --choice no" \
    "zkf vote --user carol --proposal $PID --choice no"
zkf vote --user bob --proposal "$PID" --choice yes   # bob changes his mind: replaces, no new fee
zkf status --proposal "$PID"

step "5. tally: 2 of 3 committee members publish DLEQ-proved decryption shares; only the sum is decrypted"
par "zkf tally-share --member validator0 --proposal $PID" \
    "zkf tally-share --member validator2 --proposal $PID"
zkf wait --proposal "$PID" --phase decided
zkf status --proposal "$PID"

step "6. execution: ValidatorConfirm by 2 of 3 validators, then the FROST-mock 2-of-3 treasury payout"
par "zkf confirm --validator validator0 --proposal $PID" \
    "zkf confirm --validator validator1 --proposal $PID"
zkf execute --proposal "$PID" --signers validator0,validator1 --submitter validator0
zkf status --proposal "$PID"

step "7. anyone recomputes the result from the public log (+ Zcash anchor every 30 blocks)"
zkf wait --height 31
zkf-verify() { "$BIN_DIR/zkf-verify" "$@"; }
zkf-verify --node "http://127.0.0.1:$PORT" --save "$D/copy" --html "$D/result.html"
echo "-- the observer node re-applied the same chain:"
zkf-verify --node "http://127.0.0.1:$OBS_PORT" | tail -n 1

step "tamper check: flip one byte in a copy of the block log"
F="$D/copy/blocks.cbor"
OFF=$(( $(stat -c %s "$F") / 2 ))
B=$(od -An -tu1 -j "$OFF" -N1 "$F" | tr -d ' ')
printf "$(printf '\\%03o' $((B ^ 1)))" | dd of="$F" bs=1 seek="$OFF" count=1 conv=notrunc 2>/dev/null
if zkf-verify --dir "$D/copy" --html "$D/tampered.html"; then
    echo "ERROR: tampered log was accepted"; exit 1
fi
echo "tampered log REJECTED as expected"
echo
echo "DEMO OK. HTML result: $D/result.html"
if [ "$KEEP" = 1 ]; then echo "leader still running (KEEP=1): http://127.0.0.1:$PORT/  stop: kill $LEADER"; fi
