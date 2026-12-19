# Legacy environment names from before the ZBOND rename. Sourced by the deploy/regtest scripts.
# Call `zbond_legacy_env NEW_NAME...` before the script reads the values. A legacy `ZKF_*` value is used only
# when the new `ZBOND_*` variable is unset; it is exported under the new name and a warning is printed.
zbond_legacy_env() {
  local n o
  for n in "$@"; do
    o="ZKF_${n#ZBOND_}"
    if [ -z "${!n:-}" ] && [ -n "${!o:-}" ]; then
      printf 'warning: %s is deprecated; use %s\n' "$o" "$n" >&2
      export "$n=${!o}"
    fi
  done
}
