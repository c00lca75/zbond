#!/usr/bin/env bash
# Checks that a deployed web version serves exactly the build of this checkout (А-36.14, А-37.5).
# A web page cannot verify its own code; this script does it from outside:
#   1. downloads SITE/release.json and every file it lists;
#   2. checks that each downloaded file has the hash that release.json claims;
#   3. compares the site's release hash with web/dist/release.json, built locally from the same commit (web/build.sh).
# Usage: web/verify-release.sh https://zbond.example.org [path/to/local/release.json]
# Exit 0 only if every file matches and the release hashes are equal.
set -euo pipefail
site="${1:?usage: verify-release.sh SITE_URL [LOCAL_RELEASE_JSON]}"
local_rel="${2:-$(cd "$(dirname "$0")" && pwd)/dist/release.json}"
[ -f "$local_rel" ] || { echo "no local $local_rel: run web/build.sh first" >&2; exit 2; }
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
curl -fsS --max-time 30 "${site%/}/release.json" -o "$tmp/release.json"
python3 -I - "$site" "$tmp" "$local_rel" <<'PY'
import hashlib, json, os, sys, urllib.parse, urllib.request
site, tmp, local_rel = sys.argv[1].rstrip('/'), sys.argv[2], sys.argv[3]
try:
    from blake3 import blake3 as B3
except ImportError:
    B3 = None
def h(b, like):
    if like.startswith('sha256:'):
        return 'sha256:' + hashlib.sha256(b).hexdigest()
    if B3 is None:
        sys.exit('the release uses BLAKE3: pip install blake3')
    return B3(b).hexdigest()
rel = json.load(open(os.path.join(tmp, 'release.json')))
bad = 0
for e in rel['files']:
    p = e['path']
    if '/' in p or p.startswith('.'):
        sys.exit(f'refusing a suspicious path in release.json: {p!r}')
    data = urllib.request.urlopen(site + '/' + urllib.parse.quote(p), timeout=60).read()
    got = h(data, e['hash'])
    ok = got == e['hash']
    bad += not ok
    print(f"{'OK ' if ok else 'BAD'} {p}  {len(data)} bytes")
lst = ''.join(f"{e['hash']}  {e['path']}\n" for e in rel['files']).encode()
if h(lst, rel['release']) != rel['release']:
    print('BAD release hash does not match the file list'); bad += 1
mine = json.load(open(local_rel))['release']
print(f"site release   {rel['release']}")
print(f"local release  {mine}")
if rel['release'] != mine:
    print('BAD the site serves another build than this checkout'); bad += 1
if bad:
    sys.exit(f'{bad} problem(s): do not use this site')
print('RELEASE VERIFIED: the site serves the build of this checkout')
PY
