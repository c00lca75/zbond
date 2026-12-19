#!/usr/bin/env bash
# Starts the forum chain on this server, after install.sh (as root):
#   ./chain-init.sh arb1.json [more.json …]
# Each file is one arbiter's public keys as the app gives them: My profile → "Copy my arbiter keys" (one is enough;
# DEMO_ARBITERS=1 adds three demo arbiters whose keys stay in the chain dir). It creates the genesis with the sealed arbiter seat and three validators whose
# keys stay in /var/lib/zbond-web/chain (0700, user zbondweb), starts zbond-node (127.0.0.1:7691) and the validators, and
# connects the gateway to the node. Only these arbiters are in the lottery; more join later by the secret vote.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [ -f "$here/legacy-env.sh" ]; then . "$here/legacy-env.sh"; else . "$here/../legacy-env.sh"; fi
zbond_legacy_env ZBOND_ONLY_EXTRA_ARBITERS ZBOND_EXTRA_ARBITERS ZBOND_DEMO_STAKE_MIN ZBOND_DEMO_ANCHOR_EVERY ZBOND_DEMO_ELECT_COLD ZBOND_DEMO_EPOCH_LEN ZBOND_DEMO_BEACON_K
D=/var/lib/zbond-web/chain; BIN=/opt/zbond-web/bin; LWD="${LWD:-}"
NETWORK="${NETWORK:-test}"   # test | main (D-100: real ZEC, deals capped at 0.1 ZEC; only when asked for)
case "$NETWORK" in test) DEF_LWD=https://testnet.zec.rocks:443;; main) DEF_LWD=https://zec.rocks:443;; *) echo "NETWORK: test or main" >&2; exit 2;; esac
LWD="${LWD:-$DEF_LWD}"
[ "$(id -u)" = 0 ] || { echo "run as root" >&2; exit 2; }
[ $# -ge 1 ] || { echo "usage: $0 arb1.json [arb2.json …]  (My profile → Copy my arbiter keys; DEMO_ARBITERS=1 adds demo arbiters)" >&2; exit 2; }
[ -x "$BIN/zbond-webgate" ] || { echo "run ./install.sh first" >&2; exit 2; }
[[ "$LWD" =~ ^https?://[A-Za-z0-9.:/_-]+$ ]] || { echo "LWD: a plain http(s) URL" >&2; exit 2; }
if [ -e "$D/demo/genesis.cbor" ] && [ "${FORCE:-0}" != 1 ]; then
  echo "a chain already exists in $D; FORCE=1 starts a new one (old deals with a sealed seat are lost)" >&2; exit 2
fi
install -m 0755 "$here/bin/zbond" "$here/bin/zbond-node" "$here/bin/zbond-testnet" "$here/zbond-validators.sh" "$BIN/"
systemctl stop zbond-validators zbond-node 2>/dev/null || true
rm -rf "$D"; install -d -m 0700 -o zbondweb -g zbondweb "$D"
python3 -I - "$@" > "$D/extra-arbiters.json" <<'PY'
import json, re, sys
need = {"ed_pk": 64, "x_pk": 64}
out = []
for f in sys.argv[1:]:
    k = json.load(open(f))
    for x in ("ed_pk", "mldsa_pk", "ek", "x_pk"):
        v = k.get(x)
        if not isinstance(v, str) or not re.fullmatch(r"[0-9a-f]+", v) or (x in need and len(v) != need[x]):
            sys.exit(f"{f}: {x} is not a hex key (paste exactly what 'Copy my arbiter keys' gives)")
    out.append({x: k[x] for x in ("ed_pk", "mldsa_pk", "ek", "x_pk")})
if len({o["ed_pk"] for o in out}) != len(out):
    sys.exit("the same arbiter twice: each file must come from a different account")
print(json.dumps(out))
PY
chown zbondweb:zbondweb "$D/extra-arbiters.json"
tip="$("$BIN/zbond-testnet" --network "$NETWORK" --lightwalletd "$LWD" info | awk '$1=="tip"{print $2}')"
[[ "$tip" =~ ^[0-9]+$ ]] || { echo "cannot read the Zcash tip from $LWD" >&2; exit 1; }
seed="zbond-web-$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')"   # random: the demo validator keys derive from it
# only the arbiters you gave are members and in the registry; DEMO_ARBITERS=1: the three demo arbiters too
only=(ZBOND_ONLY_EXTRA_ARBITERS=1); [ "${DEMO_ARBITERS:-0}" = 1 ] && only=()
# D-86/D-87: arbiters stake ZEC on Zcash and set a fee in the app (STAKE=0: the older chain without stakes)
escrow_flag=--escrow-stake; [ "${STAKE:-1}" = 0 ] && escrow_flag=--escrow-sealed
# real Zcash anchors (§10 p. 4): a treasury key set and a funded anchor wallet in $ZC_DIR (make them with
# deploy/zc-setup.sh ZC_DIR=…); then the chain's blocks go into Zcash memos every ANCHOR_EVERY blocks
ZC_DIR="${ZC_DIR:-/var/lib/zbond-web/zc}"; real=(); zcflags="--zc-mine-per-block 0 --zc-start-tip $tip"
if [ "${ZC:-auto}" != mock ] && [ -f "$ZC_DIR/anchor.wallet.json" ] && [ -f "$ZC_DIR/treasury/treasury.public.json" ]; then
  chown -R zbondweb:zbondweb "$ZC_DIR"; chmod 700 "$ZC_DIR"
  real=(--treasury-public "$ZC_DIR/treasury/treasury.public.json" --lightwalletd "$LWD" --anchor-wallet "$ZC_DIR/anchor.wallet.json")
  zcflags="--zcash lightwalletd=$LWD --treasury-keys $ZC_DIR/treasury --anchor-wallet $ZC_DIR/anchor.wallet.json"
  echo "Zcash: REAL $NETWORK anchors from $ZC_DIR every ${ANCHOR_EVERY:-200} blocks"
fi
runuser -u zbondweb -- env ZBOND_EXTRA_ARBITERS="$D/extra-arbiters.json" "${only[@]}" ZBOND_DEMO_STAKE_MIN="${STAKE_MIN:-1000000}" \
  ZBOND_DEMO_ANCHOR_EVERY="${ANCHOR_EVERY:-200}" ZBOND_DEMO_ELECT_COLD=1 ZBOND_DEMO_EPOCH_LEN=100000 ZBOND_DEMO_BEACON_K=12 \
  "$BIN/zbond" --demo "$D/demo" genesis --seed "$seed" "$escrow_flag" "${real[@]}" | head -n 4
unset seed
esc() { printf '%s' "$1" | sed 's/[&|\\]/\\&/g'; }
sed -e "s|@ZC@|$(esc "$zcflags")|" -e "s|@ZCDIR@|$ZC_DIR|" "$here/zbond-node.service" > /etc/systemd/system/zbond-node.service
sed -e "s|@LWD@|$(esc "$LWD")|" -e "s|@NET@|$NETWORK|" "$here/zbond-validators.service" > /etc/systemd/system/zbond-validators.service
u=/etc/systemd/system/zbond-webgate.service
grep -q -- '--node-port' "$u" || sed -i -E 's/--network (test|main)( |$)/--network \1 --node-port 7691\2/' "$u"
systemctl daemon-reload
systemctl enable --now zbond-node zbond-validators
systemctl restart zbond-webgate
for _ in $(seq 60); do curl -sf http://127.0.0.1:7691/status >/dev/null && break; sleep 0.5; done
curl -sf http://127.0.0.1:7691/status >/dev/null || { echo "zbond-node did not start: journalctl -u zbond-node" >&2; exit 1; }
echo "FORUM CHAIN UP: $(($# )) arbiters of yours in the registry; logs: journalctl -u zbond-node -u zbond-validators -f"
