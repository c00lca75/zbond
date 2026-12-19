#!/usr/bin/env bash
# Builds the web version of zbondd (D-88, docs/architecture/55-web-only-client.md) into web/dist/:
#   index.html app.js style.css   — the zbondd UI (crates/zbondd/ui-src, ZBOND_TARGET=web: api-web.js, OnboardingWeb.vue)
#   engine.js wasi.js             — the Worker running zbondd and its WASI host (web/runtime)
#   zbondd_web.wasm                 — zbondd itself (web/engine → wasm32-wasip1)
#   trusted.html/.js/.css         — the trusted window (web/pages)
#   release.json                  — BLAKE3 of every file + the release hash (BLAKE3 of the sorted list) for ReleaseAttest
# Needs: rustup target wasm32-wasip1, zig (pip install ziglang; ZIG=…/ziglang/zig) for secp256k1-sys, node + npm.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
forum="$here/.."
out="$here/dist"
: "${ZIG:=$(python3 -c 'import ziglang,os;print(os.path.join(os.path.dirname(ziglang.__file__),"zig"))' 2>/dev/null || command -v zig)}"
export ZIG CC_wasm32_wasip1="$here/tools/zcc" AR_wasm32_wasip1="$here/tools/zar"
tgt="${CARGO_TARGET_DIR:-$here/target}"

"$here/tools/patch-halo2.sh" >/dev/null
# The engine embeds crates/zbondd/ui/* with ui.lock and refuses to start when they differ ("UI bundle does not match
# ui.lock"): stop here instead of shipping such an engine. After rebuilding the native UI (ui-src: npm run build):
#   cargo run -q -p zbondd -- --print-ui-lock > crates/zbondd/ui/ui.lock
if ! (cd "$forum" && cargo run -q -p zbondd -- --print-ui-lock) | diff -q - "$forum/crates/zbondd/ui/ui.lock" >/dev/null; then
  echo "crates/zbondd/ui/ui.lock does not match crates/zbondd/ui/*: run  cargo run -q -p zbondd -- --print-ui-lock > crates/zbondd/ui/ui.lock" >&2
  exit 1
fi
# Reproducible across machines and checkout paths (web/verify-release.sh compares a site with a local build):
# the absolute paths that panic locations embed are remapped to fixed prefixes.
# Cargo hashes the absolute path of path dependencies outside the engine's workspace (forum/crates/*, the patched
# halo2, escrow-sdk) into symbol names, so the build always goes through one fixed path, a symlink to this checkout.
cargo_home="$(realpath -m "${CARGO_HOME:-$HOME/.cargo}")"
fixed=/tmp/zbond-web-build
mkdir -p "$fixed"; ln -sfn "$(realpath "$forum/..")" "$fixed/repo"   # the repository root (escrow-sdk/ is a sibling of forum/)
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$fixed/repo=/zbond --remap-path-prefix=$cargo_home=/cargo"
cargo build -q --locked --release --target wasm32-wasip1 --manifest-path "$fixed/repo/forum/web/engine/Cargo.toml" --target-dir "$tgt"

rm -rf "$out"; mkdir -p "$out"
# npm ci again whenever package-lock.json changed (an update), not only on the first build
(cd "$forum/crates/zbondd/ui-src" && { [ node_modules/.package-lock.json -nt package-lock.json ] || npm ci --no-audit --no-fund; } && ZBOND_TARGET=web npx vite build --logLevel warn)
cp "$tgt/wasm32-wasip1/release/zbondd_web.wasm" "$out/"
cp "$here/runtime/engine.js" "$here/runtime/wasi.js" "$here/runtime/passkey.js" "$out/"
cp "$here/pages/notify-sw.js" "$here/pages/trusted.html" "$here/pages/trusted.js" "$here/pages/trusted.css" "$here/pages/logo-mark.png" "$here/pages/icon-64.png" "$here/pages/icon-192.png" "$out/"

# the build id the app page, the secure window and the engine share (worker name; an older engine stops itself)
# time = the commit's (reproducible: web/verify-release.sh rebuilds a release), hash = what this build ships
build="$(git -C "$forum" log -1 --format=%ct)-$(cat "$out/zbondd_web.wasm" "$out/app.js" "$out/trusted.js" "$out/engine.js" | sha256sum | cut -c1-12)"
for f in app.js trusted.js engine.js; do
  grep -q __ZBOND_BUILD__ "$out/$f" || { echo "$f: no __ZBOND_BUILD__ placeholder" >&2; exit 1; }
  sed -i "s/__ZBOND_BUILD__/$build/g" "$out/$f"
done
python3 - "$out" <<'PY'
import sys, os, json, hashlib
d = sys.argv[1]
try:
    from blake3 import blake3 as H
except ImportError:
    H = None
files = sorted(f for f in os.listdir(d) if f != 'release.json')
def h(b):
    return H(b).hexdigest() if H else 'sha256:' + hashlib.sha256(b).hexdigest()
ent = [{'path': f, 'hash': h(open(os.path.join(d, f), 'rb').read())} for f in files]
lst = ''.join(f"{e['hash']}  {e['path']}\n" for e in ent).encode()
json.dump({'files': ent, 'release': h(lst)}, open(os.path.join(d, 'release.json'), 'w'), indent=1)
print('release', h(lst))
PY
ls -la "$out"
