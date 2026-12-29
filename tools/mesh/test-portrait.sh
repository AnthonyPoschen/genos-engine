#!/usr/bin/env bash
set -euo pipefail
name=Evan
version=dunlin-b19
strips=10170
if [[ $# == 1 && $1 == --b20 ]]; then
    name=William
    version=dunlin-b20
    strips=8995
elif [[ $# == 1 && $1 == --fresh ]]; then
    name=Portrait
    version=fresh-portrait
    strips=7170
elif (( $# )); then
    echo "Usage: $0 [--b20|--fresh]  Check B19 by default, B20 or the independent fit with photo contours"
    [[ $1 == --help ]] && exit 0
    exit 2
fi
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/portrait.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
doc=assets/built/$version/$name.gmesh
probe=target/release/examples/mesh_do
"$probe" "$doc" '{"command":"check","triangle_budget":130000}' --no-save --full |
    jq -e --argjson strips "$strips" '.failures==["topology: \($strips) open boundary loops"] and
        .topology.boundary_edges==($strips*8) and .uv.mapped_faces==.topology.faces and
        .uv.out_of_range_faces==0 and .uv.mirrored_faces==0 and .uv.stretch_p95<2'
save_roundtrip() {
    "$probe" "$1" "$(jq -nc --arg path "$tmp/$(basename "$1" .gmesh).json" '{command:"save",path:$path}')" --no-save --full
}
save_roundtrip "$doc"
if [[ $version != dunlin-b19 ]]; then
    save_roundtrip assets/built/dunlin-b19/Evan.gmesh
fi
blender -b "assets/source/$version/$name.blend" --python-exit-code 1 -P tools/mesh/verify-portrait.py -- "$tmp/$name.json" "$tmp/Evan.json"
