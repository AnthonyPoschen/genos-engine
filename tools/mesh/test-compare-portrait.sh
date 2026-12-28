#!/usr/bin/env bash
set -euo pipefail
tool="$(dirname "$0")/compare-portrait.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/old" <<'JSON'
[
 {"name":"tip","kind":"outline","x":0,"y":1,"dy":0,"target":5,"z":9,"delta":4,"part":"face"},
 {"name":"alar wing","kind":"paired","x":2,"y":0,"dy":1,"target":4,"z":3,"delta":-1,"side_delta":5,"part":"face"}
]
JSON
jq '.[0] += {delta:0,z:5} | .[1] += {delta:2,z:6,side_delta:-2,part:"nose"} | reverse' "$tmp/old" > "$tmp/new"
run() { "$tool" "$tmp/old" "$tmp/new" --after-part 'alar wing=nose' "$@"; }
run | jq -e '
    .outline[0].depth_mm.improvement==4 and
    .paired[0].depth_mm=={before:-1,after:2,improvement:-1} and
    .paired[0].side_mm.improvement==3 and .estimate==[] and .rear==[]'
reject() {
    local status=0
    "$@" >"$tmp/out" 2>"$tmp/err" || status=$?
    test "$status" = 2 && test ! -s "$tmp/out" || { echo "unexpected result: $*" >&2; exit 1; }
}
reject "$tool" "$tmp/old" "$tmp/new"
reject run --before-part 'misspelled=eye'
reject run --after-part 'alar wing=face'
for change in '.[0].part="cover"' 'del(.[1].part)' 'del(.[1])' '.+.[0:1]' \
              '.[1].side_delta=null' '.[1].delta=null' '.[1].z=99' '.[1] += {target:99,z:98}' \
              '.[1].dy=2' '.[1].x=1'; do
    jq "$change" "$tmp/old" > "$tmp/bad"
    reject "$tool" "$tmp/bad" "$tmp/new" --after-part 'alar wing=nose'
done
