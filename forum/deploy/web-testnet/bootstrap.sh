#!/usr/bin/env bash
# Everything on one fresh server (Ubuntu 24.04 / Debian 13, x86_64), as root, from a clone of this repository:
#   git clone https://github.com/c00lca75/zbond.git ~/zbond && sudo ~/zbond/forum/deploy/web-testnet/bootstrap.sh
# 1. tools: build-essential, git, Node 20, Rust + wasm32-wasip1, zig (pip ziglang); 4 GB swap when RAM is under 8 GB
# 2. builds the package (deploy/web-testnet/package.sh) and installs it (install.sh: Caddy + HTTPS, gateway unit)
# 3. the forum chain (chain-init.sh): asks for the public keys of the arbiter accounts (one or more) you make in the browser
#    (My profile → Copy my arbiter keys) and starts zbond-node with three validators.
# Env: NETWORK=test|main (main: real ZEC, deals capped at 0.1 ZEC, D-100), DOMAIN (default <public-ip-with-dashes>.sslip.io), LWD, MIRRORS (as install.sh), ARBITERS="a.json b.json c.json"
#      (skip the questions), CHAIN=0 (web only, no forum chain).
set -euo pipefail
# A keys JSON is ~7 200 characters; a terminal in line mode cuts a typed line at 4 095, so read it with the
# line editor off (-icanon). A path to a file with the JSON works too.
read_long() {  # read_long VAR [TTY]
  local _t="${2:-/dev/stdin}" _old="" _v
  if [ -t 0 ] || [ "$_t" = /dev/tty ]; then _old=$(stty -g < "$_t" 2>/dev/null || true); stty -icanon < "$_t" 2>/dev/null || true; fi
  IFS= read -r _v < "$_t" || true
  [ -n "$_old" ] && stty "$_old" < "$_t" 2>/dev/null || true
  _v="${_v%$'\r'}"
  if [ -n "$_v" ] && [ "${_v#\{}" = "$_v" ] && [ -f "$_v" ]; then _v=$(tr -d '\r\n' < "$_v"); fi
  printf -v "$1" '%s' "$_v"
}
[ "$(id -u)" = 0 ] || { echo "run as root (sudo)" >&2; exit 2; }
here="$(cd "$(dirname "$0")" && pwd)"; forum="$(cd "$here/../.." && pwd)"
export DEBIAN_FRONTEND=noninteractive
say() { printf '\n== %s\n' "$*"; }

say "1/4 tools"
apt-get update -q
apt-get install -y -q build-essential git curl pkg-config python3 python3-pip ca-certificates
if ! node -v 2>/dev/null | grep -Eq '^v(2[0-9]|[3-9][0-9])\.'; then
  curl -fsSL https://deb.nodesource.com/setup_20.x | bash -
  apt-get install -y -q nodejs
fi
if ! command -v cargo >/dev/null && [ ! -x "$HOME/.cargo/bin/cargo" ]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
. "$HOME/.cargo/env"
rustup target add wasm32-wasip1
python3 -c 'import ziglang' 2>/dev/null || pip install -q --break-system-packages ziglang
mem_gb=$(awk '/MemTotal/{print int($2/1048576)}' /proc/meminfo)
if [ "$mem_gb" -lt 8 ] && ! swapon --show | grep -q .; then
  fallocate -l 4G /swapfile && chmod 600 /swapfile && mkswap /swapfile >/dev/null && swapon /swapfile
  grep -q '^/swapfile' /etc/fstab || echo '/swapfile none swap sw 0 0' >> /etc/fstab
fi

say "2/4 build (about 15 minutes the first time)"
out="$forum/target/deploy"
"$here/package.sh" "$out"
rel=/root/zbond-web-release; rm -rf "$rel"; mkdir -p "$rel"
tar xzf "$out/zbond-web-testnet.tar.gz" -C "$rel"

say "3/4 install"
if [ -z "${DOMAIN:-}" ]; then
  ip="$(curl -fsS https://api.ipify.org)"; [[ "$ip" =~ ^[0-9]+(\.[0-9]+){3}$ ]] || { echo "cannot find the public IP: set DOMAIN=" >&2; exit 1; }
  DOMAIN="$(printf '%s' "$ip" | tr . -).sslip.io"
fi
export DOMAIN
(cd "$rel/zbond-web" && ./install.sh)

say "4/4 forum chain"
if [ "${CHAIN:-1}" = 0 ]; then
  echo "skipped (CHAIN=0)"
elif [ -e /var/lib/zbond-web/chain/demo/genesis.cbor ]; then
  echo "already running (a new one: FORCE=1 $rel/zbond-web/chain-init.sh …)"
else
  files=()
  if [ -n "${ARBITERS:-}" ]; then
    read -r -a files <<< "$ARBITERS"
  else
    kd=/root/zbond-arbiters; mkdir -p -m 0700 "$kd"
    cat <<EOF
The chain needs at least one arbiter. Open https://$DOMAIN/, press Get started and create an account (the secure
window pops up), then in the app: My profile → "Copy my arbiter keys". Paste it here and press Enter. More arbiters:
the same in other browser profiles; an empty line ends the list (after the first).
EOF
    for i in $(seq 1 64); do
      while :; do
        printf 'arbiter %s keys (or a file with them): ' "$i"; read_long line /dev/tty
        [ -z "$line" ] && [ "$i" -gt 1 ] && break 2
        if printf '%s' "$line" | python3 -I -c 'import json,sys; k=json.load(sys.stdin); assert all(isinstance(k.get(x),str) for x in ("ed_pk","mldsa_pk","ek","x_pk"))' 2>/dev/null; then
          printf '%s\n' "$line" > "$kd/arb$i.json"; files+=("$kd/arb$i.json"); break
        fi
        echo "  not the keys JSON from 'Copy my arbiter keys'; try again"
      done
    done
  fi
  (cd "$rel/zbond-web" && ./chain-init.sh "${files[@]}")
fi

say "done"
echo "site:    https://$DOMAIN/            (Get started: the secure window pops up)"
echo "logs:    journalctl -u zbond-webgate -u zbond-node -u zbond-validators -f"
echo "update:  cd $forum && git pull && $here/bootstrap.sh"
