#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/face-section.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Flat through X=+/-10 mm. Negative X then recedes, positive X projects.
cat >"$tmp/head.json" <<'JSON'
{"format":"genos-mesh-document","version":1,"key":"bb04ac01ab220001","mesh":{
"vertices":[[1,-0.04,0,-0.03],[2,-0.01,0,0],[3,0.01,0,0],[4,0.04,0,0.015],
[5,-0.04,0.02,-0.03],[6,-0.01,0.02,0],[7,0.01,0.02,0],[8,0.04,0.02,0.015]],
"faces":[[1,[1,2,6,5]],[2,[2,3,7,6]],[3,[3,4,8,7]]],"next_vertex":9,"next_face":4,
"parts":[{"name":"face","vertices":[1,2,3,4,5,6,7,8],"relation":{"kind":"unique"}}],
"uvs":[],"slots":[],"objects":[],"references":[],"saved_selections":[],"correctives":[],"part_seams":[],"clips":[],"bones":[],"weights":[],"seams":[],"selection":{"mode":"face","vertices":[],"edges":[],"faces":[]}}}
JSON
jq -cn '[ (14,8) as $y | (25,0,-25,15,-15) as $x |
    {name:"\($x)_\($y)",part:"face",at:[$x,$y,0]} ]' >"$tmp/good"
run() { "$probe" "$tmp/head.json" "$tmp/check" "$@"; }
cp "$tmp/good" "$tmp/check"
run | jq -e '(.rows|map(.y_mm)==[8,14]) and all(.rows[];
    ((.negative.drop_mm-10)|fabs)<0.001 and ((.positive.drop_mm+5)|fabs)<0.001 and
    ((.negative.centre_drop_mm-5)|fabs)<0.001 and .positive.steepest.from_mm==15 and
    ((.positive.steepest.slope+0.5)|fabs)<0.001 and (.positive.segments|length)==2)'
reject() {
    local expected=$1 status=0
    jq "$2" "$tmp/good" >"$tmp/check"
    shift 2
    run "$@" >"$tmp/result" || status=$?
    test "$status" = "$expected"
    test ! -s "$tmp/result"
}
reject 2 'del(.[0])'
reject 2 'map(select(.at[0]!=0))'
reject 2 '. + [.[0]+{name:"duplicate_x"}]'
reject 2 '.[0].pitch=1'
reject 2 '.' --inner 5
reject 2 '.' --inner 25
reject 2 '.' --outer NaN
reject 1 '.[0].part="cover"'
