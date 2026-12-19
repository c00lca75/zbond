#!/usr/bin/env bash
# Builds the web version for the public Zcash testnet and packs what a server needs into one tarball:
#   zkf-webgate (release, x86_64 Linux, glibc ≥ 2.39 — Ubuntu 24.04 / Debian 13), web/dist, Caddyfile, systemd unit;
#   and the optional forum chain: zkf, zkf-node, zkf-testnet, chain-init.sh with its two units.
#   deploy/web-testnet/package.sh [OUT_DIR]      → OUT_DIR/zkf-web-testnet.tar.gz (+ .sha256)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; forum="$here/../.."
OUT="${1:-$forum/target/deploy}"
cd "$forum"
web/build.sh
cargo build -q --release --locked -p zkf-webgate -p zkf-testnet
cargo build -q --release --locked -p zkf-devnet --features testnet   # zkf, zkf-node: the forum chain (chain-init.sh)
st="$(mktemp -d)"; trap 'rm -rf "$st"' EXIT
mkdir -p "$st/zkf-web/bin" "$st/zkf-web/dist"
cp target/release/zkf-webgate target/release/zkf target/release/zkf-node target/release/zkf-testnet "$st/zkf-web/bin/"
cp -r web/dist/. "$st/zkf-web/dist/"
chmod 0755 "$st/zkf-web/bin/"*; chmod -R a+rX "$st/zkf-web"   # not the build machine's umask
cp "$here/Caddyfile" "$here/zkf-webgate.service" "$here/zkf-webgate-main.service" "$here/install.sh" "$here/README.md" "$here/chain-init.sh" \
   "$here/zkf-node.service" "$here/zkf-validators.service" "$here/zkf-validators.sh" "$st/zkf-web/"
git rev-parse HEAD > "$st/zkf-web/COMMIT" 2>/dev/null || true
mkdir -p "$OUT"
tar -C "$st" -czf "$OUT/zkf-web-testnet.tar.gz" zkf-web
( cd "$OUT" && sha256sum zkf-web-testnet.tar.gz > zkf-web-testnet.tar.gz.sha256 )
echo "packed: $OUT/zkf-web-testnet.tar.gz"; cat "$OUT/zkf-web-testnet.tar.gz.sha256"
echo "release.json (engine/UI hashes):"; cat web/dist/release.json
