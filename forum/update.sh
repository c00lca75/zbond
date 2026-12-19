#!/usr/bin/env bash
# Update everything and start again: stops what deploy/local-up.sh started from this checkout, pulls the latest
# commits of the current branch, rebuilds (web app, wasm engine, gateway, node, validators) and starts local-up.sh.
#   ./update.sh                 (from forum/; arguments and env such as NETWORK=main, CHAIN=0, FORCE=1 go to local-up.sh)
#   NO_START=1 ./update.sh      only pull and build, start nothing
# Your accounts live in the browser and stay. local-up.sh asks whether to start the forum chain from scratch.
set -euo pipefail
forum="$(cd "$(dirname "$0")" && pwd)"; cd "$forum"

echo "== stopping the running local-up (if any)"
pkill -f "deploy/local-up\.sh" 2>/dev/null || true
pkill -f "$forum/deploy/web-testnet/zbond-validators.sh" 2>/dev/null || true
pkill -f "$forum/target/release/zbond" 2>/dev/null || true   # zbond-webgate, zbond-node, zbond validators of this checkout
for _ in $(seq 20); do pgrep -f "$forum/target/release/zbond" >/dev/null || break; sleep 0.5; done

echo "== pulling $(git rev-parse --abbrev-ref HEAD)"
if ! git diff --quiet || ! git diff --cached --quiet; then
  echo "you have local changes in tracked files; commit or stash them first (git stash), then run ./update.sh again" >&2
  git status --short --untracked-files=no >&2; exit 2
fi
before="$(git rev-parse HEAD)"
git pull --ff-only
[ "$before" = "$(git rev-parse HEAD)" ] && echo "   already up to date" || git log --oneline "$before..HEAD" | sed 's/^/   /'

if [ "${NO_START:-0}" = 1 ]; then
  echo "== build"
  web/build.sh >/dev/null
  cargo build -q --release --locked -p zbond-webgate -p zbond-testnet
  cargo build -q --release --locked -p zbond-devnet --features testnet
  echo "== built; start with deploy/local-up.sh"; exit 0
fi
exec "$forum/deploy/local-up.sh" "$@"   # builds everything again, then runs
