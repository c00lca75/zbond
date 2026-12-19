#!/usr/bin/env bash
# Builds the web version for the public Zcash testnet and packs what a server needs into one tarball:
#   zbond-webgate (release, x86_64 Linux, glibc ≥ 2.39 — Ubuntu 24.04 / Debian 13), web/dist, Caddyfile, systemd unit;
#   and the optional forum chain: zbond, zbond-node, zbond-testnet, chain-init.sh with its two units.
#   deploy/web-testnet/package.sh [OUT_DIR]      → OUT_DIR/zbond-web-testnet.tar.gz (+ .sha256)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; forum="$here/../.."
OUT="${1:-$forum/target/deploy}"
cd "$forum"
web/build.sh
cargo build -q --release --locked -p zbond-webgate -p zbond-testnet
cargo build -q --release --locked -p zbond-devnet --features testnet   # zbond, zbond-node: the forum chain (chain-init.sh)
st="$(mktemp -d)"; trap 'rm -rf "$st"' EXIT
mkdir -p "$st/zbond-web/bin" "$st/zbond-web/dist"
cp target/release/zbond-webgate target/release/zbond target/release/zbond-node target/release/zbond-testnet "$st/zbond-web/bin/"
cp -r web/dist/. "$st/zbond-web/dist/"
chmod 0755 "$st/zbond-web/bin/"*; chmod -R a+rX "$st/zbond-web"   # not the build machine's umask
cp "$here/Caddyfile" "$here/zbond-webgate.service" "$here/zbond-webgate-main.service" "$here/install.sh" "$here/README.md" "$here/chain-init.sh" \
   "$here/zbond-node.service" "$here/zbond-validators.service" "$here/zbond-validators.sh" "$here/../legacy-env.sh" "$st/zbond-web/"
git rev-parse HEAD > "$st/zbond-web/COMMIT" 2>/dev/null || true
mkdir -p "$OUT"
tar -C "$st" -czf "$OUT/zbond-web-testnet.tar.gz" zbond-web
( cd "$OUT" && sha256sum zbond-web-testnet.tar.gz > zbond-web-testnet.tar.gz.sha256 )
echo "packed: $OUT/zbond-web-testnet.tar.gz"; cat "$OUT/zbond-web-testnet.tar.gz.sha256"
echo "release.json (engine/UI hashes):"; cat web/dist/release.json
