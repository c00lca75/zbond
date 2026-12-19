#!/usr/bin/env bash
# Tests of the legacy ZKF_DEMO_BEACON_K fallback in deploy/web-testnet/zbond-validators.sh.
# The script runs forever by design, so it is started under `timeout` with BIN_DIR pointing at shims that record the
# value the loop passes to `zbond escrow auto`; nothing touches the network, a chain or Zcash.
#   deploy/tests/validators-beacon-env.sh     (prints VALIDATORS BEACON ENV OK)
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
script="$here/../web-testnet/zbond-validators.sh"
[ -f "$script" ] || { echo "FAIL: no $script" >&2; exit 1; }
D="$(mktemp -d)"; trap 'rm -rf "$D"' EXIT
fail=0
bad() { printf 'FAIL: %s\n' "$*" >&2; fail=1; }
want() { [ "$1" = "$2" ] || bad "$3: got '$1', want '$2'"; }

# bin/: a zbond that records the beacon K it was given, and a zbond-testnet that reports no tip (no network).
mkdir -p "$D/bin"
cat >"$D/bin/zbond" <<SH
#!/usr/bin/env bash
printf '%s\n' "\$ZBOND_DEMO_BEACON_K" >>"$D/seen"
exit 0
SH
cat >"$D/bin/zbond-testnet" <<'SH'
#!/usr/bin/env bash
exit 0
SH
chmod +x "$D/bin/zbond" "$D/bin/zbond-testnet"

# run <case> [VAR=value ...] — starts the validator loop for ~2 s and reports what it saw.
run() {
  local case="$1"; shift
  : >"$D/seen"; : >"$D/err"
  env -i PATH=/usr/bin:/bin HOME="$D" BIN_DIR="$D/bin" CHAIN_DIR="$D/chain" "$@" \
    timeout 2 bash "$script" >"$D/out" 2>"$D/err"
  local rc=$?
  # 124 = timeout, which is how the endless loop is supposed to end here
  [ "$rc" -eq 124 ] || [ "$rc" -eq 143 ] || bad "$case: the loop exited with $rc, want the timeout (124/143)"
  [ -s "$D/seen" ] || bad "$case: the validators never called zbond escrow auto"
  sort -u "$D/seen" | tr '\n' ' ' | sed 's/ $//' >"$D/values"
  cp "$D/err" "$D/err.$case"
}

printf '1. only the legacy ZKF_DEMO_BEACON_K: it is used and a deprecation warning is printed\n'
run legacy ZKF_DEMO_BEACON_K=99
want "$(cat "$D/values")" 99 'legacy value'
grep -qF 'warning: ZKF_DEMO_BEACON_K is deprecated; use ZBOND_DEMO_BEACON_K' "$D/err" \
  || { bad 'legacy: no deprecation warning'; sed 's/^/    stderr: /' "$D/err" >&2; }

printf '2. both set: the new ZBOND_DEMO_BEACON_K wins silently\n'
run both ZBOND_DEMO_BEACON_K=7 ZKF_DEMO_BEACON_K=99
want "$(cat "$D/values")" 7 'new value wins'
grep -q 'deprecated' "$D/err" && { bad 'both: warned although the new name was set'; sed 's/^/    stderr: /' "$D/err" >&2; }

printf '3. neither set: the testnet burst default (12, А-70) is used, silently\n'
run default
want "$(cat "$D/values")" 12 'default'
grep -q 'deprecated' "$D/err" && { bad 'default: warned with no legacy value set'; sed 's/^/    stderr: /' "$D/err" >&2; }

printf '4. a new value of 0 is honoured and does not fall back to the legacy one\n'
run zero ZBOND_DEMO_BEACON_K=0 ZKF_DEMO_BEACON_K=99
want "$(cat "$D/values")" 0 'zero'
grep -q 'deprecated' "$D/err" && bad 'zero: warned although the new name was set'

printf '5. an empty new value counts as unset, like deploy/legacy-env.sh\n'
run empty ZBOND_DEMO_BEACON_K= ZKF_DEMO_BEACON_K=99
want "$(cat "$D/values")" 99 'empty new value'
grep -qF 'warning: ZKF_DEMO_BEACON_K is deprecated' "$D/err" || bad 'empty: no deprecation warning'

printf '6. the legacy name is exported under the new name, so child processes see it too\n'
cat >"$D/bin/zbond" <<SH
#!/usr/bin/env bash
printf '%s\n' "\$ZBOND_DEMO_BEACON_K" >>"$D/seen"
bash -c 'printf "%s\n" "\$ZBOND_DEMO_BEACON_K"' >>"$D/seen"
exit 0
SH
run exported ZKF_DEMO_BEACON_K=42
want "$(cat "$D/values")" 42 'exported to children'

[ $fail -eq 0 ] || exit 1
echo "VALIDATORS BEACON ENV OK"
