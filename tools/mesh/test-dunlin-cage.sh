#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/cage.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
if (( $# > 1 )) || [[ $# == 1 && $1 != --anatomical && $1 != --b15 ]]; then
    echo "Usage: $0 [--anatomical|--b15]   Test B13, B14 or B15"
    [[ $1 == --help ]] && exit 0
    exit 2
fi
version=b13
budget=8192
folds=58
quads=4096
if [[ ${1:-} == --anatomical ]]; then
    version=b14
    folds=63
    quads=4092
elif [[ ${1:-} == --b15 ]]; then
    version=b15
    budget=20000
    quads=7878
    folds=56
fi
python tools/mesh/dunlin-cage.py --out "$tmp" "$@"
probe=target/release/examples/mesh_do
for name in head blink; do
    cmp "$tmp/$name.json" "assets/built/dunlin-$version/$name.json"
done
for path in "$tmp"/*.json; do
    "$probe" "$path" "{\"command\":\"check\",\"triangle_budget\":$budget}" --no-save --full | jq -e '.ok'
    "$probe" "$path" '{"command":"junk_report","all":true}' --no-save --full |
        jq -e --argjson limit "$folds" '.slivers==0 and .folds<=$limit'
done
python tools/mesh/topology-flow.py "$tmp/head.json" --pose "$tmp/blink.json" \
    --box inner 19.73 1682.3 103 3 6 9 --box outer 43.29 1683.56 103 3 6 9 |
    jq -e --argjson count "$quads" '.whole.quads==$count and .whole.boundary_edges==0 and
        all(.boxes[]; .interior_poles==0 and .pose_turn_deg.steepest[0].value<150 and .longest_ratio[0].value<1.32)'
blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-dunlin-cage.py -- "$tmp"
if [[ $version == b15 ]]; then
    blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-ear-views.py -- \
        assets/built/dunlin-b14/head.json "$tmp/head.json" assets/source/dunlin-b10/validation.npz
fi
