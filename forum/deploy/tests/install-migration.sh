#!/usr/bin/env bash
# Tests of the zkf-* -> zbond-* migration in deploy/web-testnet/install.sh.
#
# Two layers:
#   1. static: the required steps and their order in install.sh and what package.sh ships;
#   2. behaviour: install.sh itself runs inside a throwaway mount+user namespace
#      (`unshare -m --map-auto --map-root-user`), where /etc, /var/lib and /opt are tmpfs and every system
#      command (systemctl, caddy, curl, ss, sleep) is a logging shim. The real /var/lib, /etc and systemd are
#      never touched; without user namespaces layer 2 is skipped and the reason is printed.
#   deploy/tests/install-migration.sh      (from forum/ or anywhere; prints INSTALL MIGRATION OK)
set -uo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; forum="$(cd "$here/../.." && pwd)"
src="$forum/deploy/web-testnet"; install="$src/install.sh"
[ -f "$install" ] || { echo "FAIL: no $install" >&2; exit 1; }
[ -f "$here/install-migration-sandbox.sh" ] || { echo "FAIL: no sandbox runner" >&2; exit 1; }
fail=0
bad() { printf 'FAIL: %s\n' "$*" >&2; fail=1; }
has() { grep -qF -- "$2" "$1" || bad "$3: $(basename "$1") lacks '$2'"; }
lacks() { if grep -qF -- "$2" "$1"; then bad "$3: $(basename "$1") still has '$2'"; fi; }
line_of() { grep -n -F -m1 -- "$1" "$2" | cut -d: -f1; }
line_of_last() { grep -n -F -- "$1" "$2" | tail -1 | cut -d: -f1; }
before() { # pattern-a, pattern-b, message
  local a b; a="$(line_of "$1" "$install")"; b="$(line_of "$2" "$install")"
  if [ -z "$a" ] || [ -z "$b" ]; then bad "$3: '$1' or '$2' not found in install.sh"; return; fi
  [ "$a" -lt "$b" ] || bad "$3: '$1' (line $a) must come before '$2' (line $b)"
}
before_last() { # pattern-a, pattern-b, message: the LAST occurrence of b must come after a
  local a b; a="$(line_of "$1" "$install")"; b="$(line_of_last "$2" "$install")"
  if [ -z "$a" ] || [ -z "$b" ]; then bad "$3: '$1' or '$2' not found in install.sh"; return; fi
  [ "$a" -lt "$b" ] || bad "$3: '$1' (line $a) must come before the last '$2' (line $b)"
}

printf '1. install.sh names the whole pre-rename deployment\n'
for u in zkf-webgate zkf-webgate-main zkf-node zkf-validators; do
  has "$install" "legacy_units=(" 'legacy units'; has "$install" "$u" "legacy unit $u"
done
has "$install" 'legacy_dir=/var/lib/zkf-web' 'legacy data dir'
has "$install" 'id zkfweb' 'legacy user'
has "$install" 'usermod -d /var/lib/zbond-web zbondweb' 'new home in the migration'

printf '2. the order inside the migration: stop, then move, then rewrite, then reload\n'
before 'systemctl stop "${legacy_units[@]}"' 'mv "$legacy_dir" /var/lib/zbond-web' 'stop before moving the data'
before 'mv "$legacy_dir" /var/lib/zbond-web' 'daemon-reload' 'daemon-reload after the units are moved aside'
before '"$f.pre-zbond"' 'daemon-reload' 'daemon-reload after the *.pre-zbond backups'
before 'usermod -l zbondweb zkfweb' 'usermod -d /var/lib/zbond-web zbondweb' 'rename the user, then its home'
before_last 'zkf-node.service.pre-zbond > "$u"' 'systemctl daemon-reload' 'daemon-reload after the node unit is rewritten'
before_last 'zkf-validators.service.pre-zbond > "$v"' 'systemctl daemon-reload' 'daemon-reload after the validators unit is rewritten'

printf '3. every renamed piece is rewritten in the migrated node/validators units\n'
for s in '/opt/zkf-web|/opt/zbond-web' '/var/lib/zkf-web|/var/lib/zbond-web' 'bin/zkf-node|bin/zbond-node' \
         'bin/zkf-validators.sh|bin/zbond-validators.sh' 'User=zkfweb|User=zbondweb' 'Group=zkfweb|Group=zbondweb' \
         'After=zkf-node.service|After=zbond-node.service' 'Requires=zkf-node.service|Requires=zbond-node.service'; do
  has "$install" "s|${s%%|*}|${s##*|}" 'sed rewrite'
done
has "$install" "install -m 0755 \"\$here/zbond-validators.sh\" /opt/zbond-web/bin/" 'the validators script is installed'
has "$install" "--block-ms 3000 --empty-ms 60000" 'the empty-block fix for older units'

printf '4. the conflicting data directories are refused, not merged\n'
has "$install" 'refusing to merge them' 'conflict refusal'
has "$install" 'exit 3' 'conflict exit code'
lacks "$install" 'rm -rf "$legacy_dir"' 'the old data must never be deleted'
lacks "$install" 'cp -r "$legacy_dir"' 'the old data must be moved, not copied'

printf '5. package.sh ships what install.sh needs\n'
pkg="$src/package.sh"
has "$pkg" 'install.sh' 'package: install.sh'
has "$pkg" 'zbond-webgate.service' 'package: webgate unit'
has "$pkg" 'zbond-validators.service' 'package: validators unit'
has "$pkg" 'zbond-validators.sh' 'package: validators script'
has "$pkg" 'legacy-env.sh' 'package: legacy-env.sh'
has "$pkg" 'zbond-node.service' 'package: node unit'

printf '6. behaviour: install.sh in a throwaway /etc + /var/lib + /opt\n'
if ! unshare -m --map-auto --map-root-user --propagation private true 2>/dev/null; then
  printf 'SKIP: no unprivileged user namespaces here; the migration itself was not executed\n'
  [ $fail -eq 0 ] || exit 1
  echo "INSTALL MIGRATION OK (static only)"
  exit 0
fi
work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
for scenario in fresh old-chain old-chain-noempty still-listening conflict bad-domain; do
  printf '   scenario %s\n' "$scenario"
  if ! unshare -m --map-auto --map-root-user --propagation private \
       bash "$here/install-migration-sandbox.sh" "$forum" "$scenario" "$work/$scenario"; then
    bad "scenario $scenario failed"
  fi
done

[ $fail -eq 0 ] || exit 1
echo "INSTALL MIGRATION OK"
