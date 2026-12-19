#!/usr/bin/env bash
# Web build only (D-88): copy halo2_proofs 0.4.2 from the cargo registry to web/target/patched/ and remove its
# `compile_error!` for `multicore` on wasm32 without atomics, turning its `multicore` gates off on wasm32 (other crates
# of the graph enable `orchard/multicore` by default and their manifests are not ours to change); maybe-rayon is
# sequential there, so the prover is the plain single-threaded one (same as `default-features = false`). The source file is hash-pinned before and after the edit.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
out="$here/target/patched/halo2_proofs-0.4.2"
src="$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/halo2_proofs-0.4.2 2>/dev/null | head -1 || true)"
if [ -z "$src" ]; then
  (cd "$here/../" && cargo fetch -q) ; src="$(ls -d "${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/halo2_proofs-0.4.2 | head -1)"
fi
want_before=ec65ea5a455d2c4ef12097391850af1a98f44464652d55c24bc58d8e3214e1e8
got="$(sha256sum "$src/src/multicore.rs" | cut -d' ' -f1)"
[ "$got" = "$want_before" ] || { echo "halo2_proofs multicore.rs hash $got != pinned $want_before" >&2; exit 1; }
rm -rf "$out"; mkdir -p "$(dirname "$out")"; cp -r "$src" "$out"; chmod -R u+w "$out"
python3 - "$out/src" <<'PY'
import sys, pathlib
root = pathlib.Path(sys.argv[1])
p = root / 'multicore.rs'; s = p.read_text()
block = '''#[cfg(all(
    feature = "multicore",
    target_arch = "wasm32",
    not(target_feature = "atomics")
))]
compile_error!(
    "The multicore feature flag is not supported on wasm32 architectures without atomics"
);
'''
assert s.count(block) == 1
p.write_text(s.replace(block, '// zbond web build: on wasm32 `multicore` means the sequential code (maybe-rayon is sequential there)\n'))
# every `feature = "multicore"` gate: off on wasm32, where maybe-rayon has no parallel API
n = 0
for f in (root / 'multicore.rs', root / 'plonk' / 'verifier' / 'batch.rs'):
    t = f.read_text(); n += t.count('feature = "multicore"')
    f.write_text(t.replace('feature = "multicore"', 'all(feature = "multicore", not(target_arch = "wasm32"))'))
assert n == 8, n
PY
echo "patched: $out"
