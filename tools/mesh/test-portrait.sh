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
elif [[ ${1:-} == --generated && ( $# == 2 || ( $# == 4 && $3 == --profile ) ) ]]; then
    if [[ $# == 4 ]]; then profile=$(realpath "$4"); fi
    doc=$(realpath "$2")
    name=$(basename "$doc" .gmesh)
    version=generated
elif (( $# )); then
    echo "Usage: $0 [--b20|--fresh|--generated FILE.gmesh [--profile CSV]]  Check B19 by default, B20 or the independent fit with photo contours, or a generated mesh alongside its packed studio and optional eye-relative profile"
    [[ $1 == --help ]] && exit 0
    exit 2
fi
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/portrait.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
if [[ $version != generated ]]; then
    doc=assets/built/$version/$name.gmesh
    studio=assets/source/$version/$name.blend
fi
probe=target/release/examples/mesh_do
save_roundtrip() {
    "$probe" "$1" "$(jq -nc --arg path "$tmp/$(basename "$1" .gmesh).json" '{command:"save",path:$path}')" --no-save --full
}
save_roundtrip "$doc"
baseline="$tmp/Evan.json"
budget=130000
if [[ $version == generated ]]; then
    strips=$(jq '[.mesh.parts[] | select(.name=="Scalp" or .name=="Brows") | (.vertices|length)] | add // 0 | . / 8' "$tmp/$name.json")
    atlas=$(jq -r ".mesh.texture" "$tmp/$name.json")
    studio=$(dirname "$atlas")/$name.blend
    baseline=--generated
    budget=$((64640 + strips * 6))
elif [[ $version != dunlin-b19 ]]; then
    save_roundtrip assets/built/dunlin-b19/Evan.gmesh
fi
"$probe" "$doc" "{\"command\":\"check\",\"triangle_budget\":$budget}"  --no-save --full |
    jq -e --argjson strips "$strips" '.failures==(if $strips==0 then [] else ["topology: \($strips) open boundary loops"] end) and
        .topology.boundary_edges==($strips*8) and .uv.mapped_faces==.topology.faces and
        .uv.out_of_range_faces==0 and .uv.mirrored_faces==0 and .uv.stretch_p95<2'
blender -b "$studio" --python-exit-code 1 -P tools/mesh/verify-portrait.py -- "$tmp/$name.json" "$baseline" ${profile:+"$profile"}
