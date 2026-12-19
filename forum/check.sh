#!/usr/bin/env bash
# Every offline check of the repository in one command (no network, no regtest):
#   formatting, clippy -D warnings, all Rust tests (all features), the UI's plain-words unit tests (node),
#   the Python reference models of the test vectors.
# The live checks need a Zcash regtest and are listed at the end (regtest/README.md).
#   forum/check.sh            (from anywhere; QUICK=1 skips clippy)
set -uo pipefail
forum="$(cd "$(dirname "$0")" && pwd)"; root="$forum/.."
cd "$forum"
fail=0; summary=()
step() { # name, command...
  local name="$1"; shift
  local t0=$SECONDS out
  out="$("$@" 2>&1)"; local rc=$?
  local extra=""
  if [[ "$name" == "cargo test"* ]]; then
    extra=" — $(grep -E '^test result:' <<<"$out" | awk '{p+=$4; f+=$6} END {printf "%d passed, %d failed", p, f}')"
  fi
  if [[ $rc -eq 0 ]]; then summary+=("PASS  $name$extra ($((SECONDS - t0)) s)")
  else summary+=("FAIL  $name$extra"); fail=1; tail -40 <<<"$out"; fi
}
step "cargo fmt --check" cargo fmt --all --check
[[ -z "${QUICK:-}" ]] && step "cargo clippy (all features, tests, -D warnings)" cargo clippy -q --workspace --all-features --tests -- -D warnings
step "cargo test (workspace, all features)" cargo test -q --workspace --all-features
# the live scripts need zbondd WITH the zcash feature; a workspace test build can leave target/debug/zbondd without it
step "build zbondd --features zcash (for the live scripts)" cargo build -q -p zbondd --features zcash
step "gateway limits, relay namespace and proxy (relay-quota.sh, relay-namespace.sh, submit-rate.sh, proxy.sh)" bash -c "cargo build -q -p zbond-webgate -p zbond-chat && bash web/tests/relay-quota.sh && bash web/tests/relay-namespace.sh && bash web/tests/submit-rate.sh && bash web/tests/proxy.sh"
step "deploy tests (legacy env names, validators beacon, zkf->zbond migration)" bash -c "bash deploy/tests/legacy-env.sh && bash deploy/tests/validators-beacon-env.sh && bash deploy/tests/install-migration.sh"
step "UI unit tests (node --test ui-src/tests)" node --test crates/zbondd/ui-src/tests/util.test.mjs
for f in check_created_window check_dc_escrow check_dc_typed check_escrow_sealed check_escrow_stake check_escrow_epochs check_arb_elect; do
  step "vectors: $f.py" bash -c "cd '$root/docs/spec/tools' && python3 $f.py"
done
printf '\n%s\n' "${summary[@]}"
cat <<'TXT'

Live checks (Zcash regtest, see forum/regtest/README.md):
  regtest/demo-escrow.sh DIR          escrow deals (a)–(e), 25 refusals, zbond-verify
  regtest/escrow-stake-e2e.sh DIR     arbiter stake, fee, slash, CLTV refund, parties' arbiter (g)
  web/tests/mixed-escrow.sh DIR       zbondd in Chromium (passkey) + native seller/arbiter: DKG → FUNDED → RELEASED
  web/tests/testnet-smoke.sh DIR      zbondd in Chromium against the PUBLIC testnet lightwalletd
TXT
exit $fail
