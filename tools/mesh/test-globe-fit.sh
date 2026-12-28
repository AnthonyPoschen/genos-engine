#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/globe-fit.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Six points on a 10 mm sphere at (-30, 1684, 100) plus unrelated geometry.
cat > "$tmp/head.json" <<'JSON'
{"mesh":{"parts":[{"name":"eye","vertices":[8,7,3,9,4,5]}],
"vertices":[[3,-0.03,1.694,0.1],[4,-0.03,1.674,0.1],[5,-0.03,1.684,0.11],
[6,0,0,0],[7,-0.03,1.684,0.09],[8,-0.04,1.684,0.1],[9,-0.02,1.684,0.1]]}}
JSON
run() { "$probe" "$tmp/head.json" eye -30 1684 100 "$@"; }
reject() {
    local expected=$1 status=0
    shift
    run "$@" >"$tmp/result" || status=$?
    test "$status" = "$expected"
}
run 10 | jq -e '.ok and .vertices==6 and .max_abs_error_mm<0.00001'
reject 1 11
reject 1 9
reject 2 0
reject 2 NaN
reject 2 10 --tolerance -0.1
reject 2 10 --tolerance 1e999
jq '.mesh.vertices[6][1] = -0.019 | .mesh.vertices[4][3] = 0.0905' "$tmp/head.json" >"$tmp/deformed"
mv "$tmp/deformed" "$tmp/head.json"
reject 1 10
jq -e '(.ok|not) and .min_vertex==7 and .max_vertex==9 and .max_abs_error_mm==1' "$tmp/result"
run 10 --tolerance 1 | jq -e '.ok'
cp "$tmp/head.json" "$tmp/deformed-base"
for change in '.mesh.parts=[]' '.mesh.parts[0].vertices=[]' '.mesh.parts[0].vertices+=[10]' \
    '.mesh.parts[0].vertices+=[8]' '.mesh.vertices[0][1]=null' '.mesh.vertices+=[.mesh.vertices[0]]'; do
    jq "$change" "$tmp/deformed-base" >"$tmp/head.json"
    reject 2 10
done
