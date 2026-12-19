#!/usr/bin/env bash
# On the server, from the unpacked zkf-web/ directory, as root:
#   DOMAIN=zkf.example.org [MIRRORS="https://other-gate.example.org"] ./install.sh
# Installs /opt/zkf-web, a `zkfweb` system user, the gateway as a systemd service on 127.0.0.1:8790,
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
id zkfweb >/dev/null 2>&1 || useradd --system --home /var/lib/zkf-web --shell /usr/sbin/nologin zkfweb
install -d -o zkfweb -g zkfweb -m 0750 /var/lib/zkf-web/relay
install -d -o zkfweb -g zkfweb -m 0750 /var/lib/zkf-web/pack
rm -rf /opt/zkf-web && install -d /opt/zkf-web
cp -r "$here/bin" "$here/dist" /opt/zkf-web/
chmod 0755 /opt/zkf-web/bin/*; chmod -R a+rX /opt/zkf-web   # the services run as zkfweb, whatever umask built the package
# MIRRORS="https://gate-b.example.org https://gate-c.example.org": pull verified relay files from other gateways (А-47)
mir=""; for m in ${MIRRORS:-}; do
  [[ "$m" =~ ^https?://[A-Za-z0-9.:/_-]+$ ]] || { echo "MIRRORS: $m is not a plain http(s) URL" >&2; exit 2; }
  mir="$mir --mirror $m"
done
sed -e "s|@LWD@|$(esc "$LWD")|" -e "s|@NET@|$NETWORK|" -e "s|@MIRRORS@|$(esc "$mir")|" "$here/zkf-webgate.service" > /etc/systemd/system/zkf-webgate.service
# a forum chain started by chain-init.sh stays connected when install.sh runs again (an update)
if [ -e /var/lib/zkf-web/chain/demo/genesis.cbor ]; then
  # a node unit written by an older chain-init.sh: empty blocks at most once a minute (every client checks each block)
  u=/etc/systemd/system/zkf-node.service
  [ -e "$u" ] && ! grep -q -- '--empty-ms' "$u" && sed -i 's|--block-ms 3000 |--block-ms 3000 --empty-ms 60000 |' "$u" && systemctl daemon-reload
  sed -i "s|--network $NETWORK|--network $NETWORK --node-port 7691|" /etc/systemd/system/zkf-webgate.service
  install -m 0755 "$here/zkf-validators.sh" /opt/zkf-web/bin/
  systemctl restart zkf-node zkf-validators 2>/dev/null || true
fi
# the mainnet wallet route (/main/lwd): a second gateway with only a mainnet lightwalletd (no relay data, no node)
LWD_MAIN="${LWD_MAIN:-https://zec.rocks:443}"
[[ "$LWD_MAIN" =~ ^https?://[A-Za-z0-9.:_-]+$ ]] || { echo "LWD_MAIN: not a plain http(s) URL" >&2; exit 2; }
install -d -o zkfweb -g zkfweb /var/lib/zkf-web/relay-main
sed -e "s|@LWD_MAIN@|$(esc "$LWD_MAIN")|" "$here/zkf-webgate-main.service" > /etc/systemd/system/zkf-webgate-main.service
if ! command -v caddy >/dev/null; then apt-get update -q && apt-get install -y -q caddy; fi
sed "s|@DOMAIN@|$(esc "$DOMAIN")|" "$here/Caddyfile" > /etc/caddy/Caddyfile
systemctl daemon-reload
systemctl enable --now zkf-webgate zkf-webgate-main
systemctl enable caddy        # both come back after a reboot, whatever the distribution package decided
systemctl restart zkf-webgate zkf-webgate-main caddy
for _ in $(seq 1 40); do curl -sf -o /dev/null http://127.0.0.1:8790/gate.json && break; sleep 0.5; done
curl -s http://127.0.0.1:8790/gate.json; echo
echo "open https://$DOMAIN/ and press Get started: the secure window pops up for the account and wallet"
[ -e /var/lib/zkf-web/chain/demo/genesis.cbor ] || echo "optional forum chain (sealed arbiter seat, lottery, elections): ./chain-init.sh arb1.json arb2.json arb3.json"
