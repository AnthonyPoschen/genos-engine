#!/usr/bin/env bash
set -euo pipefail
if (( $# )); then
    echo "Usage: $0   Regenerate and check B17"
    [[ $1 == --help ]] && exit 0
    exit 2
fi
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/planes.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
python tools/mesh/facial-planes.py --out "$tmp"
probe=target/release/examples/mesh_do
source_dir=assets/source/dunlin-b17
cheeks() {
    python tools/mesh/topology-flow.py "$1" --box R 58 1643 68 14 14 22 --box L -58 1643 68 14 14 22
}
cheeks "$source_dir/ridge.json" | jq -e 'all(.boxes[]; .turn_deg.steepest[0].value > 70)'
python tools/mesh/quad_planes.py "$source_dir/draft.json" | jq -e 'all(.[]; .above>40 and .max_deg>100)'
for path in "$tmp"/*.json; do
    cmp "$path" "assets/built/dunlin-b17/${path##*/}"
    "$probe" "$path" '{"command":"check","triangle_budget":3000}' --no-save --full |
        jq -e '.ok and .topology.boundary_edges==0 and .topology.faces==1456'
    "$probe" "$path" '{"command":"junk_report","all":true}' --no-save --full |
        jq -e '.slivers==0 and .folds<=58'
    cheeks "$path" | jq -e 'all(.boxes[]; .quads>0 and (.turn_deg.steepest[0].value // 999)<25)'
    python tools/mesh/quad_planes.py "$path" | jq -e 'all(.[]; .above<=12 and .max_deg<45)'
done
blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-planes.py -- "$tmp"
