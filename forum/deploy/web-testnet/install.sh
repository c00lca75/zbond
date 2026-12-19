#!/usr/bin/env bash
# On the server, from the unpacked zbond-web/ directory, as root:
#   DOMAIN=zbond.example.org [MIRRORS="https://other-gate.example.org"] ./install.sh
# Installs /opt/zbond-web, a `zbondweb` system user, the gateway as a systemd service on 127.0.0.1:8790,
# and Caddy in front of it (automatic HTTPS; the browser needs a secure context for WebCrypto and SharedWorker).
set -euo pipefail
: "${DOMAIN:?set DOMAIN=your.domain (its DNS A/AAAA record must point to this server)}"
NETWORK="${NETWORK:-test}"   # test | main (D-100: real ZEC, deals capped at 0.1 ZEC; only when asked for)
case "$NETWORK" in test) DEF_LWD=https://testnet.zec.rocks:443;; main) DEF_LWD=https://zec.rocks:443;; *) echo "NETWORK: test or main" >&2; exit 2;; esac
LWD="${LWD:-$DEF_LWD}"
# operator values go into a unit file and a Caddyfile: refuse anything that is not a plain host name / URL
[[ "$DOMAIN" =~ ^[A-Za-z0-9.-]+$ ]] || { echo "DOMAIN: letters, digits, dots and hyphens only" >&2; exit 2; }
[[ "$LWD" =~ ^https?://[A-Za-z0-9.:/_-]+$ ]] || { echo "LWD: a plain http(s) URL" >&2; exit 2; }
# sed replacement text: escape \, & and the | delimiter
esc() { printf '%s' "$1" | sed -e 's/[\\&|]/\\&/g'; }
here="$(cd "$(dirname "$0")" && pwd)"

# --- migrate a pre-ZBOND deployment (zkf-* -> zbond-*) ------------------------------------------------
# The rename changed the user, the data directory and the unit names. Stop the old services first, move
# the data once, and keep the old unit files as *.pre-zbond backups. Running this twice is safe.
legacy_units=(zkf-webgate zkf-webgate-main zkf-node zkf-validators)
legacy_dir=/var/lib/zkf-web
if [ -d "$legacy_dir" ] || id zkfweb >/dev/null 2>&1 || [ -e /etc/systemd/system/zkf-node.service ]; then
  echo "== migrating a pre-rename deployment (zkf-* -> zbond-*)"
  systemctl stop "${legacy_units[@]}" 2>/dev/null || true
  systemctl disable "${legacy_units[@]}" 2>/dev/null || true
  if [ -d "$legacy_dir" ] && [ -e /var/lib/zbond-web ]; then
    echo "both $legacy_dir and /var/lib/zbond-web exist: refusing to merge them; move one aside first" >&2
    exit 3
  fi
  if [ -d "$legacy_dir" ]; then
    mv "$legacy_dir" /var/lib/zbond-web
    echo "   moved $legacy_dir -> /var/lib/zbond-web"
  fi
  if id zkfweb >/dev/null 2>&1 && ! id zbondweb >/dev/null 2>&1; then
    usermod -l zbondweb zkfweb
    groupmod -n zbondweb zkfweb 2>/dev/null || true
    usermod -d /var/lib/zbond-web zbondweb
    echo "   user zkfweb -> zbondweb"
  fi
  for u in "${legacy_units[@]}"; do
    f="/etc/systemd/system/$u.service"
    [ -e "$f" ] && mv "$f" "$f.pre-zbond"
  done
  systemctl daemon-reload
  sleep 1   # let the old listeners release 8790/8791/7691
  if command -v ss >/dev/null 2>&1 && ss -ltn 2>/dev/null | grep -qE ':(8790|8791|7691) '; then
    echo "old zkf-* services still listen on 8790/8791/7691; stop them and run install.sh again" >&2
    exit 4
  fi
fi

getent group zbondweb >/dev/null 2>&1 || groupadd --system zbondweb
id zbondweb >/dev/null 2>&1 || useradd --system --gid zbondweb --home /var/lib/zbond-web --shell /usr/sbin/nologin zbondweb
install -d -o zbondweb -g zbondweb -m 0750 /var/lib/zbond-web/relay
install -d -o zbondweb -g zbondweb -m 0750 /var/lib/zbond-web/pack
chown -R zbondweb:zbondweb /var/lib/zbond-web
# Old JSON records carry format tags like "zkf-testnet-treasury-v1"; the new binaries expect "zbond-...".
# Rewrite only the "format" field, never the binary chain blocks. New records are already "zbond-..." (no-op).
if command -v python3 >/dev/null 2>&1; then
  python3 - <<'PY'
import pathlib, re
root = pathlib.Path('/var/lib/zbond-web')
for p in root.rglob('*.json'):
    try: s = p.read_text()
    except Exception: continue
    t = re.sub(r'("format"\s*:\s*")zkf-', r'\1zbond-', s)
    if t != s: p.write_text(t)
PY
fi
rm -rf /opt/zbond-web && install -d /opt/zbond-web
cp -r "$here/bin" "$here/dist" /opt/zbond-web/
chmod 0755 /opt/zbond-web/bin/*; chmod -R a+rX /opt/zbond-web   # the services run as zbondweb, whatever umask built the package
# MIRRORS="https://gate-b.example.org https://gate-c.example.org": pull verified relay files from other gateways (А-47)
mir=""; for m in ${MIRRORS:-}; do
  [[ "$m" =~ ^https?://[A-Za-z0-9.:/_-]+$ ]] || { echo "MIRRORS: $m is not a plain http(s) URL" >&2; exit 2; }
  mir="$mir --mirror $m"
done
sed -e "s|@LWD@|$(esc "$LWD")|" -e "s|@NET@|$NETWORK|" -e "s|@MIRRORS@|$(esc "$mir")|" "$here/zbond-webgate.service" > /etc/systemd/system/zbond-webgate.service
# a forum chain started by chain-init.sh stays connected when install.sh runs again (an update)
if [ -e /var/lib/zbond-web/chain/demo/genesis.cbor ]; then
  # A migrated deployment has the old zkf-node/zkf-validators units only as *.pre-zbond backups. Rewrite them
  # with the new user, paths and binary names; keep the real Zcash anchor/treasury arguments from the old unit.
  u=/etc/systemd/system/zbond-node.service
  if [ ! -e "$u" ] && [ -e /etc/systemd/system/zkf-node.service.pre-zbond ]; then
    sed -e 's|/opt/zkf-web|/opt/zbond-web|g' -e 's|/var/lib/zkf-web|/var/lib/zbond-web|g' \
        -e 's|bin/zkf-node|bin/zbond-node|g' -e 's|ZKF|ZBOND|g' -e 's|User=zkfweb|User=zbondweb|g' -e 's|Group=zkfweb|Group=zbondweb|g' \
        /etc/systemd/system/zkf-node.service.pre-zbond > "$u"
    echo "   migrated zbond-node.service from the old unit"
  fi
  v=/etc/systemd/system/zbond-validators.service
  if [ ! -e "$v" ] && [ -e /etc/systemd/system/zkf-validators.service.pre-zbond ]; then
    sed -e 's|/opt/zkf-web|/opt/zbond-web|g' -e 's|/var/lib/zkf-web|/var/lib/zbond-web|g' \
        -e 's|bin/zkf-validators.sh|bin/zbond-validators.sh|g' -e 's|User=zkfweb|User=zbondweb|g' -e 's|Group=zkfweb|Group=zbondweb|g' \
        -e 's|After=zkf-node.service|After=zbond-node.service|g' -e 's|Requires=zkf-node.service|Requires=zbond-node.service|g' \
        /etc/systemd/system/zkf-validators.service.pre-zbond > "$v"
    echo "   migrated zbond-validators.service from the old unit"
  fi
  # a node unit written by an older chain-init.sh: empty blocks at most once a minute (every client checks each block)
  [ -e "$u" ] && ! grep -q -- '--empty-ms' "$u" && sed -i 's|--block-ms 3000 |--block-ms 3000 --empty-ms 60000 |' "$u" && systemctl daemon-reload
  sed -i "s|--network $NETWORK|--network $NETWORK --node-port 7691|" /etc/systemd/system/zbond-webgate.service
  install -m 0755 "$here/zbond-validators.sh" /opt/zbond-web/bin/
  systemctl daemon-reload
  systemctl restart zbond-node zbond-validators 2>/dev/null || true
fi
# the mainnet wallet route (/main/lwd): a second gateway with only a mainnet lightwalletd (no relay data, no node)
LWD_MAIN="${LWD_MAIN:-https://zec.rocks:443}"
[[ "$LWD_MAIN" =~ ^https?://[A-Za-z0-9.:_-]+$ ]] || { echo "LWD_MAIN: not a plain http(s) URL" >&2; exit 2; }
install -d -o zbondweb -g zbondweb /var/lib/zbond-web/relay-main
sed -e "s|@LWD_MAIN@|$(esc "$LWD_MAIN")|" "$here/zbond-webgate-main.service" > /etc/systemd/system/zbond-webgate-main.service
if ! command -v caddy >/dev/null; then apt-get update -q && apt-get install -y -q caddy; fi
sed "s|@DOMAIN@|$(esc "$DOMAIN")|" "$here/Caddyfile" > /etc/caddy/Caddyfile
systemctl daemon-reload
systemctl enable --now zbond-webgate zbond-webgate-main
systemctl enable caddy        # both come back after a reboot, whatever the distribution package decided
systemctl restart zbond-webgate zbond-webgate-main caddy
for _ in $(seq 1 40); do curl -sf -o /dev/null http://127.0.0.1:8790/gate.json && break; sleep 0.5; done
curl -s http://127.0.0.1:8790/gate.json; echo
echo "open https://$DOMAIN/ and press Get started: the secure window pops up for the account and wallet"
[ -e /var/lib/zbond-web/chain/demo/genesis.cbor ] || echo "optional forum chain (sealed arbiter seat, lottery, elections): ./chain-init.sh arb1.json arb2.json arb3.json"
