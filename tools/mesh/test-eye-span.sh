#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/eye-span.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# A rectangular globe patch in front of a larger skin plane, offset from the origin.
cat > "$tmp/head.json" <<'JSON'
{"format":"genos-mesh-document","version":1,"key":"bb03ac01ab220001","mesh":{
"vertices":[[1,-0.05,1.64,0],[2,0.05,1.64,0],[3,0.05,1.74,0],[4,-0.05,1.74,0],
[5,-0.0145,1.6805,0.01],[6,-0.0035,1.6805,0.01],[7,-0.0035,1.6865,0.01],[8,-0.0145,1.6865,0.01]],
"faces":[[1,[1,2,3,4]],[2,[5,6,7,8]]],"next_vertex":9,"next_face":3,
"parts":[{"name":"skin","vertices":[1,2,3,4],"relation":{"kind":"unique"}},
{"name":"eye","vertices":[5,6,7,8],"relation":{"kind":"unique"}}],
"uvs":[],"slots":[],"objects":[],"references":[],"saved_selections":[],"clips":[],"bones":[],"weights":[],"seams":[],"selection":{"mode":"face","vertices":[],"edges":[],"faces":[]}}}
JSON
run() { "$probe" "$tmp/head.json" eye -10 1684 "$@"; }
run --skin skin --step 1 | jq -e '.ok and (has("columns")|not) and .width_mm==11 and .height_mm==6 and
    .offset_mm=={left:-4.5,right:6.5,bottom:-3.5,top:2.5}'
reject() {
    local expected=$1 status=0
    shift
    run "$@" >"$tmp/result" || status=$?
    test "$status" = "$expected"
}
reject 1 --skin skin --step 0.04
jq -e '(.ok|not) and .offset_mm.right==null and .offset_mm.top==2.5' "$tmp/result"
reject 1 --skin wrong
status=0
"$probe" "$tmp/head.json" eye 0 1684 --skin skin >"$tmp/result" || status=$?
test "$status" = 1
jq -e '(.ok|not) and .centre_hit=="skin" and .offset_mm==null' "$tmp/result"
reject 2 --skin eye
reject 2 --step 0
reject 2 --step NaN
reject 2 --step 1e999
reject 2 --mesh-do /bin/true
run --skin skin --step 1 --columns -4,0,6 | jq -e '.ok and
    [.columns[].x_offset_mm]==[-4,0,6] and
    all(.columns[]; .ok and .height_mm==6 and .bottom_mm== -3.5 and .top_mm==2.5)'
reject 1 --skin skin --step 1 --columns -5,5
jq -e '(.ok|not) and .height_mm==6 and .columns[0].centre_hit=="skin" and
    .columns[0].height_mm==null and .columns[1].height_mm==6' "$tmp/result"
reject 2 --columns ''
reject 2 --columns -4,NaN
reject 2 --columns 1,,2
