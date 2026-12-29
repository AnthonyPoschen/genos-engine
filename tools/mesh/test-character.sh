#!/usr/bin/env bash
set -euo pipefail
if (( $# )); then
    echo "Usage: $0   Regenerate B18, compare the ear to B17 and test the saved expressions"
    [[ $1 == --help ]] && exit 0
    exit 2
fi
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/character.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
python tools/mesh/facial-planes.py --character --out "$tmp"
probe=target/release/examples/mesh_do
for path in "$tmp"/*.json; do
    cmp "$path" "assets/built/dunlin-b18/${path##*/}"
    "$probe" "$path" '{"command":"check","triangle_budget":4000}' --no-save --full |
        jq -e '.ok and .topology.boundary_edges==0 and .topology.faces==1986'
    "$probe" "$path" '{"command":"junk_report","all":true}' --no-save --full |
        jq -e '.slivers==0 and .folds<=50'
    python tools/mesh/topology-flow.py "$path" --box R 58 1643 68 14 14 22 --box L -58 1643 68 14 14 22 |
        jq -e 'all(.boxes[]; .quads>0 and (.turn_deg.steepest[0].value // 999)<10)'
    python tools/mesh/quad_planes.py "$path" | jq -e 'all(.[]; .above<=8 and .max_deg<56)'
done
blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-ear-views.py -- \
    assets/built/dunlin-b17/head.json "$tmp/head.json" assets/source/dunlin-b10/validation.npz
blender -b assets/source/dunlin-b18/B18.blend --python-exit-code 1 -P tools/mesh/verify-character.py -- "$tmp"
