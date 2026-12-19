#!/usr/bin/env bash
# А-111: over HTTP the relay is the blob folder `b/` and nothing else. A report of 19.12 wrote a file at the relay
# root, made folders, and renamed one file over another (which replaced it and removed the first) with no account,
# because every plain name outside `b/` went to the folder on disk as it was. All of that is 404 now, what such a
# report left in the folder is not served either, and `b/` answers as before.
#   web/tests/relay-namespace.sh [path/to/zbond-webgate]   (run from forum/; prints NAMESPACE OK)
set -euo pipefail
BIN="${1:-target/debug/zbond-webgate}"; D="$(mktemp -d)"; mkdir -p "$D/relay/b" "$D/relay/i1107_test/sub1"
printf 'root-level-test' > "$D/relay/I1107_ROOT_TEST.txt"
printf 'AAAA-original' > "$D/relay/i1107_test/a.bin"; printf 'BBBB-original' > "$D/relay/i1107_test/b.bin"
PORT=$((20000 + RANDOM % 20000))
"$BIN" --listen 127.0.0.1:$PORT --relay "$D/relay" > "$D/log" 2>&1 & G=$!
trap 'kill $G 2>/dev/null; rm -rf "$D"' EXIT
U=http://127.0.0.1:$PORT
for _ in $(seq 50); do curl -s -o /dev/null "$U/gate.json" && break; sleep 0.1; done
c() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
want() { [ "$1" = "$2" ] || { echo "FAIL: $3: HTTP $1, want $2"; exit 1; }; }
# the report's proof of concept, request for request
want "$(c -X PUT --data-binary 'root-level-test' "$U/relay/write?p=I1107_ROOT_TEST.txt")" 404 "write at the relay root"
want "$(c "$U/relay/list?p=/")" 404 "list the root"
want "$(c "$U/relay/list?p=")" 404 "list the root (no name)"
want "$(c "$U/relay/list?p=i1107_test")" 404 "list a folder outside b/"
want "$(c -X PUT --data-binary 'BBBB-new' "$U/relay/write?p=i1107_test/b.bin")" 404 "overwrite a file outside b/"
want "$(c -X POST "$U/relay/rename?from=i1107_test/a.bin&to=i1107_test/b.bin")" 404 "rename a file over another"
want "$(c "$U/relay/read?p=i1107_test/b.bin")" 404 "read what the report left"
want "$(c "$U/relay/stat?p=i1107_test/a.bin")" 404 "stat what the report left"
want "$(c -X POST "$U/relay/rename?from=i1107_test&to=i1107_test2")" 404 "move a whole folder"
want "$(c -X POST "$U/relay/rename?from=i1107_test/a.bin&to=b/x.tmp")" 404 "move a file into b/"
want "$(c -X POST "$U/relay/mkdir?p=i1107_test/sub2")" 404 "mkdir inside a folder outside b/"
want "$(c -X POST "$U/relay/mkdir?p=i1107_test2")" 404 "mkdir outside b/"
want "$(c -X POST "$U/relay/unlink?p=I1107_ROOT_TEST.txt")" 404 "unlink outside b/"
# names that only look like the blob folder
for look in B bb 'b.'; do
  want "$(c -X PUT --data-binary 'x' "$U/relay/write?p=$look/x.tmp")" 404 "write into the lookalike $look/"
done
# the blob folder does not move
want "$(c -X POST "$U/relay/rename?from=b&to=gone")" 404 "move the blob folder away"
# the folder is as the report left it
[ "$(cat "$D/relay/I1107_ROOT_TEST.txt")" = "root-level-test" ] || { echo "FAIL: the root file was changed"; exit 1; }
[ "$(cat "$D/relay/i1107_test/a.bin")" = "AAAA-original" ] || { echo "FAIL: a.bin was removed"; exit 1; }
[ "$(cat "$D/relay/i1107_test/b.bin")" = "BBBB-original" ] || { echo "FAIL: b.bin was replaced"; exit 1; }
for x in i1107_test2 i1107_test/sub2 gone; do
  [ ! -e "$D/relay/$x" ] || { echo "FAIL: $x was made"; exit 1; }
done
# `b/` answers as before: a client stages a file, renames it, stats, reads, lists and removes it
want "$(c -X POST "$U/relay/mkdir?p=b")" 409 "the blob folder is there"
want "$(c -X PUT --data-binary 'staged' "$U/relay/write?p=b/a.tmp")" 200 "stage in b/"
want "$(c -X POST "$U/relay/rename?from=b/a.tmp&to=b/b.tmp")" 200 "rename in b/"
want "$(c "$U/relay/stat?p=b/b.tmp")" 200 "stat in b/"
want "$(c "$U/relay/read?p=b/b.tmp")" 200 "read in b/"
want "$(c "$U/relay/list?p=b")" 200 "list b/"
want "$(c -X POST "$U/relay/unlink?p=b/b.tmp")" 200 "unlink in b/"
want "$(c "$U/relay/read?p=b/nothing.bin")" 404 "a name that is not there"
echo "NAMESPACE OK"
