#!/usr/bin/env bash
# Stop lightwalletd and zebrad started by up.sh. Chain data stays in DATA_DIR.
# Usage: down.sh [DATA_DIR] [--wipe]   (--wipe also deletes DATA_DIR)
set -euo pipefail
[ $# -ge 1 ] && [ "$1" != --wipe ] && { export ZBOND_REGTEST_DATA="$1"; shift; }
. "$(dirname "$0")/env.sh"
D="$ZBOND_REGTEST_DATA"
for svc in lightwalletd zebrad; do
  p="$D/$svc.pid"
  if pid_alive "$p"; then
    kill "$(cat "$p")"
    for _ in $(seq 30); do pid_alive "$p" || break; sleep 1; done
    pid_alive "$p" && kill -9 "$(cat "$p")"
    echo "$svc stopped"
  fi
  rm -f "$p"
done
if [ "${1:-}" = --wipe ]; then rm -rf "$D"; echo "wiped $D"; fi
