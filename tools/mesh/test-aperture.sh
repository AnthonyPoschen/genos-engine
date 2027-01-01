#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/aperture.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Two front-facing plates, one 5 mm behind the other.
cat >"$tmp/head.json" <<'JSON'
{"format":"genos-mesh-document","version":1,"key":"bb02ac01ab220001","mesh":{
"vertices":[[1,0,0,0.005],[2,0.02,0,0.005],[3,0.02,0.02,0.005],[4,0,0.02,0.005],
[5,0.02,0,0],[6,0.04,0,0],[7,0.04,0.02,0],[8,0.02,0.02,0]],
"faces":[[1,[1,2,3,4]],[2,[5,6,7,8]]],"next_vertex":9,"next_face":3,
"parts":[{"name":"skin","vertices":[1,2,3,4],"relation":{"kind":"unique"}},
{"name":"globe","vertices":[5,6,7,8],"relation":{"kind":"unique"}}],
"uvs":[],"slots":[],"objects":[],"references":[],"saved_selections":[],"correctives":[],"part_seams":[],"clips":[],"bones":[],"weights":[],"seams":[],"selection":{"mode":"face","vertices":[],"edges":[],"faces":[]}}}
JSON
cat >"$tmp/samples" <<'JSON'
[{"name":"rim","part":"skin","at":[10,10,0],"pitch":-30},
 {"name":"inside","part":"globe","at":[30,10,0],"pitch":-30,"rim":"rim","min_mm":5}]
JSON
run() {
    jq "$1" "$tmp/samples" >"$tmp/check"
    local rc=0
    "$probe" "$tmp/head.json" "$tmp/check" >"$tmp/out" || rc=$?
    test "$rc" = "$2"
}
run '.' 0
jq -e '.ok and ((.samples[1].recess_mm - 5.77350269)|fabs)<1e-6' "$tmp/out"
run '.[1].min_mm=6' 1
run '.[1].max_mm=5.5' 1
run '.[1].max_mm=6' 0
run '.[1].max_mm=4' 2
run '.[1].part="skin"' 1
run '.[0].at[0]=50' 1
jq -e 'all(.samples[];.ok==false) and .samples[1].recess_mm==null' "$tmp/out"
run 'map(.pitch=0 | .yaw=180) | .[0:1]' 1
jq -e '.samples[0].front==false' "$tmp/out"
run '.[1].pitch=0' 2
run '.[1].rim="absent"' 2
run '.[1].name="rim"' 2
run '.[0].at[0]=null' 2
run '[]' 2
