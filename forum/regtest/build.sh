#!/usr/bin/env bash
# Build zebrad, lightwalletd and a patched zingo-cli into PREFIX/bin.
# Usage: build.sh PREFIX [WORKDIR]
#   WORKDIR (default PREFIX/build) holds sources and build dirs; delete it afterwards
#   (about 4 GB while building). Needs: cargo (Rust 1.9x), Go >= 1.24, curl, patch.
# Measured on 4 CPUs: zebrad ~10 min, zingo-cli ~4 min, lightwalletd ~40 s.
set -euo pipefail
PREFIX="$(realpath -m "${1:?usage: build.sh PREFIX [WORKDIR]}")"
W="$(realpath -m "${2:-$PREFIX/build}")"
HERE="$(cd "$(dirname "$0")" && pwd)"
GO="${GO:-$(command -v go || echo /usr/local/go/bin/go)}"
mkdir -p "$PREFIX/bin" "$W"

# 1. zebrad 8.0.0-rc.1 (crates.io).
[ -x "$PREFIX/bin/zebrad" ] || CARGO_TARGET_DIR="$W/target-zebrad" \
  cargo install --locked --root "$PREFIX" zebrad@8.0.0-rc.1

# 2. lightwalletd v0.6.3 (first tag with Ironwood / ZIP 229 v6 tx support).
if [ ! -x "$PREFIX/bin/lightwalletd" ]; then
  [ -d "$W/lightwalletd" ] || git clone -q --branch v0.6.3 https://github.com/zcash/lightwalletd "$W/lightwalletd"
  (cd "$W/lightwalletd" && GOPATH="$W/gopath" GOCACHE="$W/gocache" "$GO" build -o "$PREFIX/bin/lightwalletd" .)
fi

# 3. zingo-cli 0.5.0 + zingo_common_components 0.4.0 patched so the regtest NU7
#    height comes from ZINGO_REGTEST_NU7 (upstream hard-codes NU7 = None on regtest).
#    Feature nakednet-test-mode: talk to lightwalletd directly (the default `nym`
#    build goes online only through the Nym mixnet).
if [ ! -x "$PREFIX/bin/zingo-cli" ]; then
  cd "$W"
  for c in zingo-cli/0.5.0 zingo_common_components/0.4.0; do
    n="${c%/*}"; v="${c#*/}"
    [ -d "$n-$v" ] || { curl -sSfL "https://crates.io/api/v1/crates/$c/download" | tar xz; }
  done
  (cd zingo_common_components-0.4.0 && { patch -N -p1 < "$HERE/zingo-nu7-env.patch" || true; })
  grep -q '^\[patch.crates-io\]' zingo-cli-0.5.0/Cargo.toml || cat >> zingo-cli-0.5.0/Cargo.toml <<'EOF'

[patch.crates-io]
zingo_common_components = { path = "../zingo_common_components-0.4.0" }
EOF
  # zingolib's build.rs downloads the Sapling params into $HOME/.zcash-params with
  # its own TLS roots; behind a TLS-intercepting proxy fetch them with curl first.
  P="$W/home/.zcash-params"; mkdir -p "$P"
  # braces: `A || B && C` is `(A || B) && C`, which emptied an existing file on a second run
  [ -s "$P/sapling-spend.params" ] || { curl -sSfL https://download.z.cash/downloads/sapling-spend.params.part.1 \
      https://download.z.cash/downloads/sapling-spend.params.part.2 -o "$P/s1" -o "$P/s2" \
      && cat "$P/s1" "$P/s2" > "$P/sapling-spend.params" && rm -f "$P/s1" "$P/s2"; }
  [ -s "$P/sapling-output.params" ] || curl -sSfL -o "$P/sapling-output.params" \
      https://download.z.cash/downloads/sapling-output.params
  # resolved before HOME changes: prefix assignments run left to right, so $HOME below would already be $W/home
  ch="${CARGO_HOME:-$HOME/.cargo}"; rh="${RUSTUP_HOME:-$HOME/.rustup}"
  (cd zingo-cli-0.5.0 && HOME="$W/home" CARGO_HOME="$ch" RUSTUP_HOME="$rh" CARGO_TARGET_DIR="$W/target-zingo" \
     cargo build --release --no-default-features --features nakednet-test-mode --bin zingo-cli)
  cp "$W/target-zingo/release/zingo-cli" "$PREFIX/bin/"
fi
ls -l "$PREFIX/bin"
