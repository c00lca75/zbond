#!/usr/bin/env bash
# Tests of deploy/legacy-env.sh: a pre-rename ZKF_* variable is honoured only when the new ZBOND_* one is unset;
# then it is exported under the new name and one warning is printed to stderr. Offline, no root.
#   deploy/tests/legacy-env.sh        (from forum/ or anywhere; prints LEGACY ENV OK)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
helper="$here/../legacy-env.sh"
[ -f "$helper" ] || { echo "FAIL: no $helper" >&2; exit 1; }
D="$(mktemp -d)"; trap 'rm -rf "$D"' EXIT
fail=0
bad() { printf 'FAIL: %s\n' "$*" >&2; fail=1; }
want() { [ "$1" = "$2" ] || bad "$3: got '$1', want '$2'"; }
want_err() { # file, case, expected fragment
  grep -qF -- "$3" "$1" || { bad "$2: stderr lacks '$3'"; sed 's/^/    stderr: /' "$1" >&2; }
}
want_no_err() { if [ -s "$1" ]; then bad "$2: unexpected stderr"; sed 's/^/    stderr: /' "$1" >&2; fi; }

# run <case> <script> [VAR=value ...] — a clean environment, stdout into $D/out, stderr into $D/err.
# The script sees the helper path as $HELPER.
run() {
  local case="$1" script="$2"; shift 2
  env -i PATH=/usr/bin:/bin HELPER="$helper" "$@" bash -c "$script" >"$D/out" 2>"$D/err" || { bad "$case: script failed: $(cat "$D/err")"; }
}

printf '1. a legacy ZKF_* value is used when the new name is unset (and exported to children)\n'
run legacy-only '. "$HELPER"; set -u; zbond_legacy_env ZBOND_X
printf "%s|" "$ZBOND_X"; bash -c "printf %s \"\${ZBOND_X-<unset>}\""' ZKF_X='old value'
want "$(cat "$D/out")" 'old value|old value' 'legacy only'
want_err "$D/err" 'legacy only' 'warning: ZKF_X is deprecated; use ZBOND_X'
[ "$(wc -l <"$D/err")" -eq 1 ] || bad "legacy only: want exactly one warning line, got $(wc -l <"$D/err")"

printf '2. the new ZBOND_* value wins, with no warning\n'
run both '. "$HELPER"; set -u; zbond_legacy_env ZBOND_X; printf "%s" "$ZBOND_X"' ZBOND_X=new ZKF_X=old
want "$(cat "$D/out")" new 'new wins'
want_no_err "$D/err" 'new wins'

printf '3. neither name set: nothing is exported, no warning\n'
run neither '. "$HELPER"; set -u; zbond_legacy_env ZBOND_X; printf "%s" "${ZBOND_X-<unset>}"'
want "$(cat "$D/out")" '<unset>' 'neither'
want_no_err "$D/err" 'neither'

printf '4. several names in one call: each is resolved on its own\n'
run many '. "$HELPER"; set -u; zbond_legacy_env ZBOND_A ZBOND_B ZBOND_C
printf "%s|%s|%s" "$ZBOND_A" "$ZBOND_B" "${ZBOND_C-<unset>}"' ZKF_A=a ZBOND_B=b2 ZKF_C=c
want "$(cat "$D/out")" 'a|b2|c' 'many'
want_err "$D/err" 'many' 'warning: ZKF_A is deprecated; use ZBOND_A'
want_err "$D/err" 'many' 'warning: ZKF_C is deprecated; use ZBOND_C'
if grep -q 'ZBOND_B' "$D/err"; then bad 'many: warned about a name that was already set'; fi

printf '5. only the ZBOND_ prefix is stripped: ZBOND_REGTEST_DATA <-> ZKF_REGTEST_DATA\n'
run prefix '. "$HELPER"; set -u; zbond_legacy_env ZBOND_REGTEST_DATA; printf "%s" "$ZBOND_REGTEST_DATA"' \
  ZKF_REGTEST_DATA=/var/tmp/zkf ZKF_ZBOND_REGTEST_DATA=wrong
want "$(cat "$D/out")" /var/tmp/zkf 'prefix strip'
want_err "$D/err" 'prefix strip' 'warning: ZKF_REGTEST_DATA is deprecated; use ZBOND_REGTEST_DATA'

printf '6. an empty new value counts as unset, so the legacy value is used\n'
run empty '. "$HELPER"; set -u; zbond_legacy_env ZBOND_X; printf "%s" "$ZBOND_X"' ZBOND_X= ZKF_X=old
want "$(cat "$D/out")" old 'empty new value'
want_err "$D/err" 'empty new value' 'warning: ZKF_X is deprecated'

printf '7. the value is copied verbatim: no word splitting, no command substitution\n'
run verbatim '. "$HELPER"; set -u; zbond_legacy_env ZBOND_X; printf "%s" "$ZBOND_X"' \
  'ZKF_X=a|b&c\d $HOME `id` $(id)'
want "$(cat "$D/out")" 'a|b&c\d $HOME `id` $(id)' 'verbatim copy'
if grep -q 'uid=' "$D/out"; then bad 'verbatim copy: the value was evaluated as a command'; fi

printf '8. the legacy variable is left as it was, and unrelated names are not touched\n'
run untouched '. "$HELPER"; set -u; zbond_legacy_env ZBOND_X
printf "%s|%s" "$ZKF_X" "${ZBOND_Y-<unset>}"' ZKF_X=old ZKF_Y=other
want "$(cat "$D/out")" 'old|<unset>' 'untouched'

printf '9. sourcing the helper twice is harmless\n'
run twice '. "$HELPER"; . "$HELPER"; set -u; zbond_legacy_env ZBOND_X; printf "%s" "$ZBOND_X"' ZKF_X=old
want "$(cat "$D/out")" old 'double source'
[ "$(wc -l <"$D/err")" -eq 1 ] || bad "double source: want one warning, got $(wc -l <"$D/err")"

printf '10. deploy/regtest scripts call the helper under set -euo pipefail before reading the values\n'
for f in ../../deploy/local-up.sh ../../deploy/web-testnet/chain-init.sh \
         ../../web/tests/mixed-escrow.sh ../../web/tests/testnet-smoke.sh ../../web/tests/walk.sh; do
  [ -f "$here/$f" ] || { bad "missing $f"; continue; }
  grep -q 'set -euo pipefail' "$here/$f" || bad "$f: no set -euo pipefail"
  grep -q 'legacy-env.sh' "$here/$f" || bad "$f: does not source legacy-env.sh"
  grep -q 'zbond_legacy_env ' "$here/$f" || bad "$f: does not call zbond_legacy_env"
done
# regtest/env.sh is sourced, not executed: it has no `set` line of its own, and the scripts that source it do.
grep -q 'legacy-env.sh' "$here/../../regtest/env.sh" || bad 'regtest/env.sh: does not source legacy-env.sh'
grep -q 'zbond_legacy_env ' "$here/../../regtest/env.sh" || bad 'regtest/env.sh: does not call zbond_legacy_env'

[ $fail -eq 0 ] || exit 1
echo "LEGACY ENV OK"
