#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/edge-strain.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cat > "$tmp/rest" <<'JSON'
{"mesh":{"vertices":[[5,0,0,0],[2,1,0,0],[6,1,1,0],[9,0,1,0],[4,2,1,0]],
"faces":[[1,[5,2,6,9]],[3,[6,2,4]]],"parts":[{"name":"rim","vertices":[5,9]}]}}
JSON
run() {
    local expected=$1 status=0
    shift
    "$probe" "$tmp/rest" "$tmp/posed" "$@" >"$tmp/result" || status=$?
    test "$status" = "$expected"
}
jq '.mesh | .vertices|=reverse | .faces|=reverse | {mesh:.}' "$tmp/rest" >"$tmp/posed"
run 0 --min 1 --max 1
jq -e '.ok and .edges==6 and .minimum.ratio==1 and .maximum.ratio==1' "$tmp/result"
jq '.mesh.vertices[3]=[9,0,0,0.5] | .mesh.vertices[4]=[4,3,1,0]' "$tmp/rest" >"$tmp/posed"
run 0 --min 0.5 --max 2
jq -e '.ok and .minimum=={vertices:[5,9],rest_mm:1000,posed_mm:500,ratio:0.5}
           and .maximum.vertices==[4,6] and .maximum.ratio==2' "$tmp/result"
run 1 --max 1.99
jq -e '.ok==false' "$tmp/result"
run 1 --min 0.51
run 0 --part rim --max 0.5
jq -e '.edges==1 and .maximum.ratio==0.5' "$tmp/result"
run 2 --part missing
run 2 --min -1
run 2 --max NaN
run 2 --min 2 --max 1
jq '.mesh.vertices[3]=[9,0,0,0]' "$tmp/rest" >"$tmp/posed"
run 1 --min 0.1
jq -e '.minimum.ratio==0' "$tmp/result"
"$probe" "$tmp/posed" "$tmp/rest" && exit 1 || test "$?" = 2
for change in '.faces[0][1]|=reverse' '.faces[0][1][0]=17' '.vertices[1][0]=5' \
    '.vertices[1][3]=null' '.parts[0].vertices=[2,6]' '.faces=[]'; do
    jq ".mesh |= ($change)" "$tmp/rest" >"$tmp/posed"
    run 2 --part rim
done
jq '.mesh.parts[0].vertices=[5,6]' "$tmp/rest" >"$tmp/posed"
"$probe" "$tmp/posed" "$tmp/posed" --part rim && exit 1 || test "$?" = 2
