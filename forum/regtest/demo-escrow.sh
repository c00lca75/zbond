#!/usr/bin/env bash
# One-command demo: the deal escrow with a sealed arbiter seat (D-84) and the seller's collateral (D-85), live on the
# local Zcash regtest + the forum devnet chain. Wraps escrow-sealed-e2e.sh (the source of truth for every step and
# every refusal) and prints a plain-language summary for the audience.
#
#   1. starts the regtest with up.sh only if zebrad / lightwalletd are not answering;
#   2. builds the binaries with the feature testnet (incremental; skipped when BIN_DIR is given);
#   3. runs the four deals: (a) happy path, (b) dispute -> refund, (d) collateral -> compensation,
#      (e) a buyer who never paid disputes -> the collateral goes back to the seller;
#   3b. (STAKE=1, default) the arbiter's fee and stake (D-86, D-87): escrow-stake-e2e.sh — staked arbiters, a deal
#      that pays the arbiter's fee, (g) an arbiter both parties chose (§15.12), a double ruling slashed into the
#      court pool, a CLTV refund; log WORK/stake.log;
#   4. writes WORK/run.log (the full captured output) and WORK/summary.txt;
#   5. with VIDEO=1 renders the backup video from that log (crates/zbondd/video/record-sealed.js; needs Playwright,
#      Chromium and ffmpeg).
#
# Usage: demo-escrow.sh [WORK_DIR]   (a fresh dir; key files land in it: never commit them)
# Env:   ZBOND_REGTEST_BIN, ZBOND_REGTEST_DATA (see env.sh); BIN_DIR; AMOUNT; PORT; STAKE=0|1; VIDEO=1; VIDEO_LANG=en|ru.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
FORUM="$(cd "$HERE/.." && pwd)"
. "$HERE/env.sh"
WORK="${1:-$ZBOND_REGTEST_DATA/demo-escrow-$(date +%Y%m%d-%H%M%S)}"
mkdir -p "$WORK"; WORK="$(cd "$WORK" && pwd)"
[ -e "$WORK/run.log" ] && { echo "work dir $WORK already used; give a fresh one" >&2; exit 2; }
umask 077

up() { rpc_result getblockcount >/dev/null 2>&1 && python3 -I "$HERE/lwd-info.py" "127.0.0.1:$LWD_GRPC_PORT" >/dev/null 2>&1; }
if up; then echo "regtest: running (Zcash tip $(rpc_result getblockcount))"
else
  echo "regtest: not answering; starting it (up.sh)"
  "$HERE/up.sh" >"$WORK/up.log" 2>&1 || { tail -n 20 "$WORK/up.log" >&2; exit 1; }
  up || { echo "regtest did not come up; see $WORK/up.log" >&2; exit 1; }
fi

export RELEASE="${RELEASE:-1}" # optimized binaries: every CLI step replays the chain (see escrow-sealed-e2e.sh)
if [ -z "${BIN_DIR:-}" ]; then
  # always (incremental): a zbond built without the testnet feature by another cargo run would refuse the escrow commands
  echo "building zbond, zbond-node, zbond-testnet (feature testnet$([ "$RELEASE" = 1 ] && echo ', release'))"
  (cd "$FORUM" && cargo build -q $([ "$RELEASE" = 1 ] && echo --release) -p zbond-devnet -p zbond-testnet --features zbond-devnet/testnet)
fi
echo "running the five deals; full output -> $WORK/run.log (a few minutes: every payout is a real Halo 2 proof)"
set +e
"$HERE/escrow-sealed-e2e.sh" "$WORK/e2e" 2>&1 | tee "$WORK/run.log" | grep --line-buffered -E '^== |^SEALED ESCROW|^ERROR'
rc=${PIPESTATUS[0]}
set -e
[ "$rc" = 0 ] || { echo "the demo FAILED (exit $rc); the last lines:" >&2; tail -n 15 "$WORK/run.log" >&2; exit "$rc"; }

if [ "${STAKE:-1}" = 1 ]; then
  echo "running the arbiter fee + stake scenario; full output -> $WORK/stake.log"
  set +e
  "$HERE/escrow-stake-e2e.sh" "$WORK/stake" 2>&1 | tee "$WORK/stake.log" | grep --line-buffered -E '^== |^ARBITER STAKE|^ERROR'
  rc=${PIPESTATUS[0]}
  set -e
  [ "$rc" = 0 ] || { echo "the stake demo FAILED (exit $rc); the last lines:" >&2; tail -n 15 "$WORK/stake.log" >&2; exit "$rc"; }
fi

python3 -I - "$WORK/run.log" >"$WORK/summary.txt" <<'PY'
import re, sys
log = open(sys.argv[1], encoding="utf-8").read().splitlines()
zec = lambda z: f"{int(z) / 1e8:.4f} ZEC"
tx = {}; bal = {}; arb = {}
for l in log:
    m = re.match(r"^(\S+) (\S+)\s+height (\d+)\s+txid ([0-9a-f]{64})$", l)
    if m: tx[(m[1], m[2])] = (m[3], m[4])
    m = re.match(r"^(\S+) (buyer|seller)\s+(\d+) -> (\d+) zat$", l)
    if m: bal[(m[1], m[2])] = int(m[4]) - int(m[3])
    m = re.match(r"^assigned arbiter \(b\): (\S+); \(d\): (\S+); \(e\): (\S+?)(?:; \(f\): (\S+))?$", l)
    if m: arb = {"b": m[1], "d": m[2], "e": m[3], "f": m[4]}
refused = [l for l in log if l.startswith("refused as expected (")]
rot = next((l.split("=", 1)[1] for l in log if l.startswith("ROTATIONS=")), None)
zs = [re.match(r"^lottery beacon: hash of Zcash block (\d+)", l) for l in log]
zs = [m[1] for m in zs if m]
def t(deal, kind):
    h, i = tx[(deal, kind)]
    return f"block {h}, tx {i[:16]}…"
comp = next(k for k in tx if k[0] == "d-collateral" and k[1].startswith("compensate:"))[1]
print("ZeroKnowledgeForum — deal escrow with a sealed arbiter seat, live on Zcash regtest\n")
print(f"(a) happy path:   Alice paid, Alice + Bob released; the arbiter seat stayed sealed.")
print(f"                  Bob +{zec(bal[('a-happy','seller')])}  ({t('a-happy','release')})")
print(f"(b) dispute:      Alice opened a dispute; {arb.get('b','?')} drawn by lottery"
      f"{f' from the hash of Zcash block {zs[0]} (mined after the dispute)' if zs else ''}; ruling REFUND.")
print(f"                  Alice +{zec(bal[('b-dispute','buyer')])}  ({t('b-dispute','refund')})")
print(f"(d) collateral:   Bob locked collateral first; goods defective; ruling {comp.upper()} by {arb.get('d','?')}.")
print(f"                  Alice +{zec(bal[('d-collateral','buyer')])} (price + damage), Bob +{zec(bal[('d-collateral','seller')])} (collateral − damage − fee)  ({t('d-collateral', comp)})")
print(f"(e) unpaid buyer: Alice never paid but disputed; compensation refused; REFUND by {arb.get('e','?')} + Bob.")
print(f"                  Bob +{zec(bal[('e-unpaid','seller')])} (his collateral back)  ({t('e-unpaid','refund')})")
if ("f-rotate", "refund") in tx:
    print(f"(f) key rotation: the validators published new seat keys, re-sealed their pieces (epochs {rot or '?'})")
    print(f"                  and destroyed the old keys; the on-chain seals no longer open. Bob disputed; {arb.get('f') or '?'}")
    print(f"                  rebuilt seat 3 from the re-sealed pieces; REFUND.")
    print(f"                  Alice +{zec(bal[('f-rotate','buyer')])}  ({t('f-rotate','refund')})")
print(f"\nMallory's attempts refused: {len(refused)}")
for l in refused:
    m = re.match(r"^refused as expected \((.*?)\): ", l)
    print(f"  ✗ {m[1] if m else l}")
ok = [l for l in log if l.startswith("[OK  ]")]
print(f"\nindependent re-verification (zbond-verify): {len(ok)} checks OK")
print("SEALED ESCROW E2E OK" if any(l == "SEALED ESCROW E2E OK" for l in log) else "E2E DID NOT FINISH")
PY
if [ -f "$WORK/stake.log" ]; then
python3 -I - "$WORK/stake.log" >>"$WORK/summary.txt" <<'PY'
import re, sys
log = open(sys.argv[1], encoding="utf-8").read().splitlines()
zec = lambda z: f"{int(z) / 1e8:.8f}".rstrip("0").rstrip(".") + " ZEC"
tx = {}
for l in log:
    m = re.match(r"^(\S+ \S+)\s+height (\d+)\s+txid ([0-9a-f]{64})$", l)
    if m: tx[m[1]] = (m[2], m[3])
one = lambda pat: next((re.match(pat, l) for l in log if re.match(pat, l)), None)
fee = one(r"^buyer \(own wallet scan\): \d+ -> \d+ \(\+(\d+)\); (\S+) payout wallet: \d+ -> \d+ \(\+(\d+)\)$")
drawn = one(r"^drawn arbiter: (\S+) \(fee (\d+) bp")
chosen = one(r"^seller \(own wallet scan\): \d+ -> \d+ \(\+(\d+)\); (\S+) payout wallet: \d+ -> \d+ \(\+(\d+)\)$")
pen = one(r"^zebrad: pen_100 output 0 = (\d+) zat to (\S+)$")
ref = one(r"^zebrad: refund output 0 = (\d+) zat to (\S+) \((\S+)'s own P2PKH\)$")
refused = [l for l in log if l.startswith("refused as expected (")]
t = lambda k: f"block {tx[k][0]}, tx {tx[k][1][:16]}…" if k in tx else "?"
arb = drawn[1] if drawn else "?"
print("\n— the arbiter's fee and stake (D-86, D-87), the arbiter chosen by both parties (§15.12) —\n")
print("stakes:           arbiter0 and arbiter1 each locked 0.6 ZEC on Zcash (P2SH: arbiter AND 2-of-3 validators,")
print("                  CLTV refund); every validator checked the stake through its own lightwalletd; arbiter2 has none.")
if fee and drawn:
    print(f"    fee:         the lottery drew {arb} (fee {int(drawn[2]) / 100:g} %); ruling REFUND.")
    print(f"                 Alice +{zec(fee[1])}, {fee[2]} +{zec(fee[3])} (fee)  ({t('deal refund')})")
if chosen:
    print(f"(g) chosen:      both seals named {chosen[2]}; it consented on chain (ArbAccept) at its fee; the deposit waited for")
    print("                 that consent; at the dispute it was assigned without the lottery and co-signed RELEASE with Bob.")
    print(f"                 Bob +{zec(chosen[1])}, {chosen[2]} +{zec(chosen[3])} (fee)  ({t('chosen release')})")
if pen:
    print(f"    slash:       {arb} signed a second, opposite ruling on the same deal -> StakeSlash -> 2 validators co-signed")
    print(f"                 its pre-signed penalty: {zec(pen[1])} to the court pool {pen[2][:12]}…  ({t('pen_100 ' + arb)})")
if ref:
    print(f"    refund:      {ref[3]} took its stake back only after refund_after (Zcash refused it earlier):")
    print(f"                 {zec(ref[1])} to its own address  ({t('refund ' + ref[3])})")
print(f"\nattempts refused in the stake scenario: {len(refused)}")
for l in refused:
    m = re.match(r"^refused as expected \((.*?)\): ", l)
    print(f"  ✗ {m[1] if m else l}")
print("ARBITER STAKE + FEE E2E OK" if "ARBITER STAKE + FEE E2E OK" in log else "STAKE E2E DID NOT FINISH")
PY
fi
echo; cat "$WORK/summary.txt"

if [ "${VIDEO:-0}" = 1 ]; then
  echo; echo "rendering the backup video from $WORK/run.log"
  node "$FORUM/crates/zbondd/video/record-sealed.js" "$WORK/run.log" "$WORK/video" "${VIDEO_LANG:-en}"
fi
