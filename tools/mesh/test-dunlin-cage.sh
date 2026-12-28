#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/cage.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
python tools/mesh/dunlin-cage.py --out "$tmp"
probe=target/release/examples/mesh_do
for name in head blink; do
    cmp "$tmp/$name.json" "assets/built/dunlin-b13/$name.json"
done
for path in "$tmp"/*.json; do
    "$probe" "$path" '{"command":"check","triangle_budget":8192}' --no-save --full | jq -e '.ok'
    "$probe" "$path" '{"command":"junk_report","all":true}' --no-save --full |
        jq -e '.slivers==0 and .folds<=58'
done
python tools/mesh/topology-flow.py "$tmp/head.json" --pose "$tmp/blink.json" \
    --box inner 19.73 1682.3 103 3 6 9 --box outer 43.29 1683.56 103 3 6 9 |
    jq -e '.whole.quads==4096 and .whole.boundary_edges==0 and
        all(.boxes[]; .interior_poles==0 and .pose_turn_deg.steepest[0].value<150 and .longest_ratio[0].value<1.32)'
blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-dunlin-cage.py -- "$tmp"
