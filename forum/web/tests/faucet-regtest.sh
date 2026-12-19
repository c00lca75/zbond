#!/usr/bin/env bash
# Faucet command for zbond-webgate on the local regtest (walk.sh): pays ZAT to UA from the regtest miner wallet and mines
# it in. The gateway calls it as `faucet-regtest.sh UA ZAT` (no shell, UA checked by the gateway first).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
exec "$here/../../regtest/pay.sh" "$1" "$2" - > /dev/null
