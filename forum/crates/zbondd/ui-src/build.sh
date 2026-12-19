#!/usr/bin/env bash
# Builds the zbondd web UI (FE-1 §8c) from ui-src/ into ui/ and regenerates ui/ui.lock.
#   - npm ci: exact versions from the committed package-lock.json (integrity-checked); no `npm install`.
#   - vite build: runtime-only Vue, precompiled templates, static hoisting off; outputs ui/{index.html,app.js,style.css}.
#   - ui.lock: `zbondd --print-ui-lock` over the files embedded in the binary (BLAKE3 per file; release hash = BLAKE3(ui.lock)).
# The Rust build never runs npm: the built bundle in ui/ is committed.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
ui="$here/../ui"
forum="$here/../../.."

cd "$here"
npm ci --no-audit --no-fund
npm run build
rm -f "$ui/net.js"   # pre-Vue file, no longer embedded

cd "$forum"
# with the zcash feature: the walks and live tests need it, and a build without it would replace theirs
cargo build -q -p zbondd --features zcash
./target/debug/zbondd --print-ui-lock > "$ui/ui.lock.new"
mv "$ui/ui.lock.new" "$ui/ui.lock"
cargo build -q -p zbondd --features zcash   # re-embed the new ui.lock
echo "ui.lock:"; cat "$ui/ui.lock"
