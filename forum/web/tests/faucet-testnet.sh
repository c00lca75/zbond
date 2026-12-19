#!/usr/bin/env bash
# Faucet command for zkf-webgate on the public testnet (NET=test walk.sh): pays ZAT to UA from FUNDER_WALLET (a
# zkf-testnet wallet holding TAZ). The gateway calls it as `faucet-testnet.sh UA ZAT` (no shell, UA checked first).
set -euo pipefail
: "${FUNDER_WALLET:?}" "${ZKF_TESTNET_BIN:?}" "${LWD:?}"
exec "$ZKF_TESTNET_BIN" --network test --lightwalletd "$LWD" wallet send --wallet "$FUNDER_WALLET" --to "$1" --zat "$2" > /dev/null
