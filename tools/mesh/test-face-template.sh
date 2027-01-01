#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/template.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
python tools/mesh/dunlin-cage.py --b15 --out "$tmp/source"
python tools/mesh/face_template.py "$tmp/source" --out "$tmp/base"
python tools/mesh/face_template.py "$tmp/source" --out "$tmp/variant" --profile assets/source/dunlin-b16/planes.json
for name in head blink; do
    cmp "$tmp/base/$name.json" "assets/built/dunlin-b16/$name.json"
done
for model in base variant; do
    for path in "$tmp/$model"/*.json; do
        probe=target/release/examples/mesh_do
        "$probe" "$path" '{"command":"check","triangle_budget":20000}' --no-save --full | jq -e '.ok'
        "$probe" "$path" '{"command":"junk_report","all":true}' --no-save --full |
            jq -e '.slivers==0 and .folds<=57'
    done
    python tools/mesh/topology-flow.py "$tmp/$model/head.json" --pose "$tmp/$model/blink.json" \
        --box inner 19.73 1682.3 103 3 6 9 --box outer 43.29 1683.56 103 3 6 9 |
        jq -e '.whole.quads==8080 and .whole.boundary_edges==0 and
            all(.boxes[]; .interior_poles==0 and .pose_turn_deg.steepest[0].value<150 and .longest_ratio[0].value<1.32)'
    blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-dunlin-cage.py -- "$tmp/$model"
done
python tools/mesh/face_flow.py "$tmp/source/head.json" "$tmp/base/head.json" |
    jq -e 'to_entries | .[0].value as $before | .[1].value as $after |
        $before.face.six_plus==4 and $after.face.six_plus==0 and
        all(["brow","cheek"][]; . as $r | $after[$r].bend_p95<$before[$r].bend_p95 and
        $after[$r].spacing_ratio_p95<$before[$r].spacing_ratio_p95 and
        $after[$r].face_turn_p95<$before[$r].face_turn_p95)'
blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-ear-views.py -- \
    assets/built/dunlin-b14/head.json "$tmp/base/head.json" assets/source/dunlin-b10/validation.npz
