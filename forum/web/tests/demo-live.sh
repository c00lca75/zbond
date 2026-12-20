#!/usr/bin/env bash
# Records the demo of the LIVE site: a virtual 2560×1440 screen (Xvfb), two real Chromium windows side by side
# (web/tests/demo-live.js), the screen captured by ffmpeg. Then web/tests/demo-edit.py cuts the video.
#   web/tests/demo-live.sh OUT_DIR      env: SITE (https://zbond.cc), XVFB (path to Xvfb), FUND_CMD, BUYER, SELLER…
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
OUT="${1:?OUT_DIR}"; mkdir -p "$OUT"
SITE="${SITE:-https://zbond.cc}"
XVFB="${XVFB:-Xvfb}"
DISP=${DISP:-:77}
"$XVFB" "$DISP" -screen 0 3840x1440x24 -nolisten tcp > "$OUT/xvfb.log" 2>&1 & xp=$!
trap 'kill $xp 2>/dev/null || true' EXIT
sleep 2
# the left 2560×1440 holds the buyer's and the seller's windows; a third window (an arbiter) sits right of it
date +%s%3N > "$OUT/rec-start.ms"
ffmpeg -hide_banner -loglevel error -f x11grab -draw_mouse 0 -framerate 20 -video_size 2560x1440 -i "$DISP+0,0" \
  -c:v libx264 -preset ultrafast -crf 16 -pix_fmt yuv420p "$OUT/screen.mkv" < /dev/null & fp=$!
trap 'kill -INT $fp 2>/dev/null; sleep 2; kill $xp 2>/dev/null || true' EXIT
DISPLAY="$DISP" node "$here/demo-live.js" "$SITE" "$OUT" 2>&1 | tee "$OUT/run.log"
grep -q 'DEMO OK' "$OUT/run.log"
