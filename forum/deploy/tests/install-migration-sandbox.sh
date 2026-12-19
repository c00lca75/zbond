#!/usr/bin/env bash
# Runs INSIDE `unshare -m --map-auto --map-root-user` (started by install-migration.sh). /etc, /var/lib and /opt are
# throwaway tmpfs; systemctl, caddy, curl, ss and sleep are shims that log their arguments. install.sh is the real
# file from the repository: this script only prepares a pre-rename deployment and checks the result.
#   install-migration-sandbox.sh <forum dir> <scenario> <work dir>
# Scenarios: fresh | old-chain | old-chain-noempty | still-listening | conflict | bad-domain
set -uo pipefail
forum="$1"; scenario="$2"; work="$3"
src="$forum/deploy/web-testnet"
fail=0
bad() { printf 'FAIL: %s\n' "$*" >&2; fail=1; }
has() { grep -qF -- "$2" "$1" || bad "$3: $(basename "$1") lacks '$2'"; }
lacks() { if grep -qF -- "$2" "$1"; then bad "$3: $(basename "$1") still has '$2'"; fi; }
count() { grep -cF -- "$1" "$2" 2>/dev/null || true; }
want() { [ "$1" = "$2" ] || bad "$3: got '$1', want '$2'"; }
owner() { stat -c '%U:%G' "$1" 2>/dev/null || echo missing; }
called() { grep -qxF -- "$1" "$CALLS_LOG" || bad "systemctl was not called: $1"; }
not_called() { if grep -qF -- "$1" "$CALLS_LOG"; then bad "systemctl was called although it should not be: $1"; fi; }
# order <before> <after> <message>: both must be present, in that order
order() {
  local a b; a="$(grep -nF -m1 -- "$1" "$CALLS_LOG" | cut -d: -f1)"; b="$(grep -nF -m1 -- "$2" "$CALLS_LOG" | cut -d: -f1)"
  if [ -z "$a" ] || [ -z "$b" ]; then bad "$3: '$1' or '$2' was never called"; return; fi
  [ "$a" -lt "$b" ] || bad "$3: '$1' (call $a) must come before '$2' (call $b)"
}

# ---------------------------------------------------------------- throwaway filesystems
mkdir -p "$work/etc" "$work/var" "$work/opt"
mount -t tmpfs none "$work/etc" || { echo "FAIL: cannot mount $work/etc" >&2; exit 1; }
cp /etc/passwd /etc/group /etc/nsswitch.conf /etc/login.defs "$work/etc/" 2>/dev/null
cp /etc/shells "$work/etc/" 2>/dev/null
printf 'root:!::0:99999:7:::\n' >"$work/etc/shadow"
printf 'root:!::\n' >"$work/etc/gshadow"
chmod 600 "$work/etc/shadow" "$work/etc/gshadow"
mkdir -p "$work/etc/systemd/system" "$work/etc/caddy"
mount -t tmpfs none "$work/var" || exit 1
mount -t tmpfs none "$work/opt" || exit 1
mount --bind "$work/etc" /etc || exit 1
mount --bind "$work/var" /var/lib || exit 1
mount --bind "$work/opt" /opt || exit 1

# ---------------------------------------------------------------- shims on PATH
CALLS_LOG="$work/calls"; export CALLS_LOG; : >"$CALLS_LOG"
mkdir -p "$work/shims"
shim() { printf '%s\n' "$2" >"$work/shims/$1"; chmod +x "$work/shims/$1"; }
shim systemctl '#!/usr/bin/env bash
printf "systemctl %s\n" "$*" >>"$CALLS_LOG"
exit 0'
shim caddy '#!/usr/bin/env bash
printf "caddy %s\n" "$*" >>"$CALLS_LOG"
exit 0'
shim curl '#!/usr/bin/env bash
printf "curl %s\n" "$*" >>"$CALLS_LOG"
case "$*" in *gate.json*) printf "{\"ok\":true,\"network\":\"test\"}\n";; esac
exit 0'
shim ss '#!/usr/bin/env bash
exit 1'   # no listeners: the old services are gone
shim sleep '#!/usr/bin/env bash
exit 0'   # do not spend the real waits
export PATH="$work/shims:$PATH"

# ---------------------------------------------------------------- the package install.sh expects
pkg="$work/pkg"; mkdir -p "$pkg/bin" "$pkg/dist"
cp "$src/install.sh" "$src/zbond-webgate.service" "$src/zbond-webgate-main.service" "$src/Caddyfile" \
   "$src/zbond-validators.sh" "$pkg/" || exit 1
for b in zbond zbond-webgate zbond-node zbond-testnet; do printf '#!/bin/sh\nexit 0\n' >"$pkg/bin/$b"; chmod +x "$pkg/bin/$b"; done
printf '<!doctype html>\n' >"$pkg/dist/index.html"

sys=/etc/systemd/system
marker=/var/lib/zbond-web/relay/b/keep

# old units of the released pre-rename package (with --empty-ms, as the repository shipped it before the rename)
old_units() { # $1 = yes|no : does the old node unit already carry --empty-ms
  local empty=""
  [ "$1" = yes ] && empty=" --empty-ms 60000"
  cat >"$sys/zkf-node.service" <<UNIT
[Unit]
Description=ZKF forum chain node (testnet demo, 3 validators on this server)
After=network-online.target
Wants=network-online.target

[Service]
User=zkfweb
Group=zkfweb
ExecStart=/opt/zkf-web/bin/zkf-node --data /var/lib/zkf-web/chain/node --genesis /var/lib/zkf-web/chain/demo/genesis.cbor --keys /var/lib/zkf-web/chain/demo --port 7691 --block-ms 3000$empty --zc-mine-per-block 0 --zc-start-tip 100 --anchor-every 200
Restart=on-failure
RestartSec=3
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=/var/lib/zkf-web/chain

[Install]
WantedBy=multi-user.target
UNIT
  cat >"$sys/zkf-validators.service" <<'UNIT'
[Unit]
Description=ZKF forum chain validators (testnet demo)
After=zkf-node.service
Requires=zkf-node.service

[Service]
User=zkfweb
Group=zkfweb
Environment=LWD=https://testnet.zec.rocks:443
Environment=NETWORK=test
ExecStart=/opt/zkf-web/bin/zkf-validators.sh
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
UNIT
  cat >"$sys/zkf-webgate.service" <<'UNIT'
[Unit]
Description=ZeroKnowledgeForum web gateway

[Service]
User=zkfweb
Group=zkfweb
ExecStart=/opt/zkf-web/bin/zkf-webgate --listen 127.0.0.1:8790 --relay /var/lib/zkf-web/relay

[Install]
WantedBy=multi-user.target
UNIT
}

old_deployment() { # $1 = yes|no (old node unit has --empty-ms)
  groupadd --system zkfweb || bad "cannot create the old group"
  useradd --system --gid zkfweb --home /var/lib/zkf-web --shell /usr/sbin/nologin zkfweb || bad "cannot create the old user"
  install -d -m 0750 /var/lib/zkf-web/relay/b /var/lib/zkf-web/pack /var/lib/zkf-web/chain/demo
  printf 'the old relay blob\n' >/var/lib/zkf-web/relay/b/keep
  printf 'genesis\n' >/var/lib/zkf-web/chain/demo/genesis.cbor
  chown -R zkfweb:zkfweb /var/lib/zkf-web
  old_units "$1"
}

run_install() { # extra env comes from the caller's environment
  bash "$pkg/install.sh" >"$work/install.log" 2>&1
}

# ---------------------------------------------------------------- scenarios
case "$scenario" in
fresh)
  rc=0; DOMAIN=zbond.example.org MIRRORS="https://mirror.example.net" run_install || rc=$?
  want "$rc" 0 'fresh: install.sh exit code'
  [ -d /var/lib/zbond-web/relay ] || bad 'fresh: no relay dir'
  want "$(owner /var/lib/zbond-web/relay)" zbondweb:zbondweb 'fresh: relay dir owner'
  id zbondweb >/dev/null 2>&1 || bad 'fresh: the zbondweb user was not created'
  want "$(getent passwd zbondweb | cut -d: -f6)" /var/lib/zbond-web 'fresh: home'
  want "$(getent passwd zbondweb | cut -d: -f7)" /usr/sbin/nologin 'fresh: shell'
  [ -f "$sys/zbond-webgate.service" ] || bad 'fresh: no webgate unit'
  has "$sys/zbond-webgate.service" '--mirror https://mirror.example.net' 'fresh: mirrors in the webgate unit'
  has "$sys/zbond-webgate.service" 'https://testnet.zec.rocks:443' 'fresh: testnet lightwalletd'
  lacks "$sys/zbond-webgate.service" '@LWD@' 'fresh: LWD placeholder'
  not_called 'systemctl stop zkf-webgate zkf-webgate-main zkf-node zkf-validators'
  not_called 'systemctl disable zkf-webgate zkf-webgate-main zkf-node zkf-validators'
  [ -e "$sys/zkf-node.service.pre-zbond" ] && bad 'fresh: made a *.pre-zbond backup with nothing to migrate'
  [ -e /var/lib/zbond-web/chain/demo/genesis.cbor ] && bad 'fresh: a chain appeared from nowhere'
  [ -x /opt/zbond-web/bin/zbond-validators.sh ] && bad 'fresh: the validators script is normally installed by chain-init.sh, not here'
  ;;

old-chain|old-chain-noempty)
  empty=no; [ "$scenario" = old-chain ] && empty=yes
  old_deployment "$empty"
  rc=0; DOMAIN=zbond.example.org MIRRORS="https://mirror.example.net" run_install || rc=$?
  want "$rc" 0 "$scenario: install.sh exit code (a migration must complete)"

  printf '   data\n'
  [ -d /var/lib/zkf-web ] && bad "$scenario: the old data dir was not moved"
  want "$(cat "$marker" 2>/dev/null)" 'the old relay blob' "$scenario: the relay data survived the move"
  want "$(owner /var/lib/zbond-web/relay/b)" zbondweb:zbondweb "$scenario: the moved relay data belongs to zbondweb"
  [ -f /var/lib/zbond-web/chain/demo/genesis.cbor ] || bad "$scenario: the chain genesis is gone"
  want "$(owner /var/lib/zbond-web/chain/demo/genesis.cbor)" zbondweb:zbondweb "$scenario: the genesis owner"

  printf '   user\n'
  id zkfweb >/dev/null 2>&1 && bad "$scenario: the old user zkfweb still exists"
  id zbondweb >/dev/null 2>&1 || bad "$scenario: no zbondweb user"
  want "$(getent passwd zbondweb | cut -d: -f6)" /var/lib/zbond-web "$scenario: home after usermod -d"
  want "$(getent passwd zbondweb | cut -d: -f7)" /usr/sbin/nologin "$scenario: shell"

  printf '   units\n'
  for u in zkf-node zkf-validators zkf-webgate; do
    [ -e "$sys/$u.service" ] && bad "$scenario: $u.service was not moved aside"
    [ -e "$sys/$u.service.pre-zbond" ] || bad "$scenario: no backup $u.service.pre-zbond"
  done
  node="$sys/zbond-node.service"
  [ -e "$node" ] || bad "$scenario: no zbond-node.service"
  has "$node" 'ExecStart=/opt/zbond-web/bin/zbond-node' "$scenario: node binary"
  has "$node" '/var/lib/zbond-web/chain/node' "$scenario: node data dir"
  has "$node" 'User=zbondweb' "$scenario: node user"
  has "$node" 'Group=zbondweb' "$scenario: node group"
  has "$node" '--zc-start-tip 100 --anchor-every 200' "$scenario: the real Zcash arguments are kept"
  lacks "$node" '/opt/zkf-web' "$scenario: node /opt path"
  lacks "$node" '/var/lib/zkf-web' "$scenario: node data path"
  lacks "$node" 'bin/zkf-node' "$scenario: node binary name"
  lacks "$node" 'User=zkfweb' "$scenario: node User="
  lacks "$node" 'Group=zkfweb' "$scenario: node Group="
  want "$(count '--empty-ms' "$node")" 1 "$scenario: exactly one --empty-ms in the node unit"
  has "$node" '--block-ms 3000 --empty-ms 60000' "$scenario: --empty-ms right after --block-ms"
  val="$sys/zbond-validators.service"
  [ -e "$val" ] || bad "$scenario: no zbond-validators.service"
  has "$val" 'ExecStart=/opt/zbond-web/bin/zbond-validators.sh' "$scenario: validators script path"
  has "$val" 'After=zbond-node.service' "$scenario: validators After="
  has "$val" 'Requires=zbond-node.service' "$scenario: validators Requires="
  has "$val" 'Environment=LWD=https://testnet.zec.rocks:443' "$scenario: the lightwalletd is kept"
  lacks "$val" 'zkf' "$scenario: validators unit leftovers"
  has "$sys/zbond-webgate.service" '--node-port 7691' "$scenario: the gateway is told the node port"
  has "$sys/zbond-webgate.service" '--mirror https://mirror.example.net' "$scenario: the new mirror list"
  [ -x /opt/zbond-web/bin/zbond-validators.sh ] || bad "$scenario: the validators script was not installed into /opt"
  [ -x /opt/zbond-web/bin/zbond-node ] || bad "$scenario: the node binary was not installed"
  has /etc/caddy/Caddyfile 'zbond.example.org' "$scenario: the Caddyfile domain"

  printf '   systemctl order\n'
  called 'systemctl stop zkf-webgate zkf-webgate-main zkf-node zkf-validators'
  called 'systemctl disable zkf-webgate zkf-webgate-main zkf-node zkf-validators'
  order 'systemctl stop zkf-webgate zkf-webgate-main zkf-node zkf-validators' \
        'systemctl disable zkf-webgate zkf-webgate-main zkf-node zkf-validators' "$scenario: stop before disable"
  order 'systemctl disable zkf-webgate zkf-webgate-main zkf-node zkf-validators' \
        'systemctl daemon-reload' "$scenario: disable before the units are moved aside"
  order 'systemctl daemon-reload' 'systemctl restart zbond-node zbond-validators' \
        "$scenario: reload before the migrated services start"
  called 'systemctl enable --now zbond-webgate zbond-webgate-main'
  called 'systemctl restart zbond-webgate zbond-webgate-main caddy'
  [ "$(count 'systemctl daemon-reload' "$CALLS_LOG")" -ge 2 ] \
    || bad "$scenario: want a daemon-reload before and after the units are rewritten"

  printf '   a second run is safe\n'
  before_sum="$(sha256sum "$node")"
  rc=0; DOMAIN=zbond.example.org MIRRORS="https://mirror.example.net" run_install || rc=$?
  want "$rc" 0 "$scenario: the second install.sh exit code"
  want "$(sha256sum "$node")" "$before_sum" "$scenario: the node unit was rewritten again"
  want "$(cat "$marker" 2>/dev/null)" 'the old relay blob' "$scenario: the relay data after the second run"
  want "$(count 'systemctl stop zkf-webgate zkf-webgate-main zkf-node zkf-validators' "$CALLS_LOG")" 1 \
    "$scenario: the migration ran twice"
  [ -e "$sys/zkf-node.service.pre-zbond" ] || bad "$scenario: the backup disappeared on the second run"
  ;;

still-listening)
  # the old services did not release their ports: install.sh must stop there, not start a second copy
  old_deployment yes
  printf '#!/usr/bin/env bash\nprintf "LISTEN 0 128 127.0.0.1:8790 0.0.0.0:*\\n"\nexit 0\n' >"$work/shims/ss"
  chmod +x "$work/shims/ss"
  rc=0; DOMAIN=zbond.example.org run_install || rc=$?
  want "$rc" 4 'still-listening: exit code'
  grep -qF 'old zkf-* services still listen' "$work/install.log" || bad 'still-listening: no message about the busy ports'
  [ -d /var/lib/zkf-web ] && bad 'still-listening: the data dir was not moved before the port check'
  [ -e "$sys/zbond-webgate.service" ] && bad 'still-listening: the gateway unit was written although the ports are busy'
  not_called 'systemctl enable --now zbond-webgate zbond-webgate-main'
  ;;

conflict)
  old_deployment yes
  install -d /var/lib/zbond-web
  printf 'a newer deployment\n' >/var/lib/zbond-web/keep.txt
  rc=0; DOMAIN=zbond.example.org run_install || rc=$?
  want "$rc" 3 'conflict: exit code'
  grep -qF 'refusing to merge them' "$work/install.log" || bad 'conflict: no message about the two data dirs'
  want "$(cat /var/lib/zbond-web/keep.txt)" 'a newer deployment' 'conflict: the new data dir was changed'
  [ -e /var/lib/zkf-web/relay/b/keep ] || bad 'conflict: the old data dir was moved or deleted'
  [ -e "$sys/zbond-node.service" ] && bad 'conflict: a node unit was written after the refusal'
  id zbondweb >/dev/null 2>&1 && bad 'conflict: the user was created after the refusal'
  not_called 'systemctl enable --now zbond-webgate zbond-webgate-main'
  ;;

bad-domain)
  rc=0; DOMAIN='bad domain' run_install || rc=$?
  want "$rc" 2 'bad-domain: exit code'
  grep -qF 'DOMAIN: letters, digits, dots and hyphens only' "$work/install.log" || bad 'bad-domain: no message'
  [ -e /var/lib/zbond-web ] && bad 'bad-domain: the data dir was created for an invalid DOMAIN'
  [ -s "$CALLS_LOG" ] && bad 'bad-domain: systemctl was called for an invalid DOMAIN'
  ;;

*) bad "unknown scenario $scenario" ;;
esac

[ $fail -eq 0 ] || exit 1
exit 0
