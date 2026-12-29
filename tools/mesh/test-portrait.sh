#!/usr/bin/env bash
set -euo pipefail
if (( $# )); then
    echo "Usage: $0   Check B19 packed maps, native UVs and hair strips"
    [[ $1 == --help ]] && exit 0
    exit 2
fi
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/portrait.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
doc=assets/built/dunlin-b19/Evan.gmesh
probe=target/release/examples/mesh_do
"$probe" "$doc" '{"command":"check","triangle_budget":130000}' --no-save --full |
    jq -e '.failures==["topology: 10170 open boundary loops"] and
        .topology.boundary_edges==81360 and .uv.mapped_faces==.topology.faces and
        .uv.out_of_range_faces==0 and .uv.mirrored_faces==0 and .uv.stretch_p95<2'
"$probe" "$doc" "$(jq -nc --arg path "$tmp/Evan.json" '{command:"save",path:$path}')" --no-save --full
blender -b assets/source/dunlin-b19/Evan.blend --python-exit-code 1 -P tools/mesh/verify-portrait.py -- "$tmp/Evan.json"
