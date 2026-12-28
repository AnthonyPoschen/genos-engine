#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p genos-debug
tmp=$(mktemp -d genos-debug/flow.XXXXXX)
trap 'rm -rf "$tmp"' EXIT
audit() { python tools/mesh/topology-flow.py "$@"; }

# A two-quad hinge rotates through 90 degrees and its free side doubles
# in width. The sparse, reordered IDs ensure positions follow native IDs.
cat >"$tmp/rest" <<'JSON'
{"format":"genos-mesh-document","version":1,"mesh":{
  "vertices":[[5,0,0,0],[6,1,0,0],[8,1,1,0],[10,0,1,0],[11,2,0,0],[12,2,1,0]],
  "faces":[[14,[5,6,8,10]],[19,[6,11,12,8]]],
  "parts":[{"name":"fixed","vertices":[5,6,8,10]}]}}
JSON
jq '.mesh.vertices[4:] = [[12,1,1,2],[11,1,0,2]] | .mesh.faces |= reverse' "$tmp/rest" >"$tmp/pose"
audit "$tmp/rest" --pose "$tmp/pose" --box end 1500 500 0 1 1 1 --turn-deg 89 --top 1 |
    jq -e '
        .whole.boundary_edges==6 and .whole.interior_poles==0 and
        .whole.area_mm2==2000000 and .whole.valence=={"2":4,"3":2} and
        .parts.fixed.quads==1 and .parts.fixed.longest_ratio[0].value==1 and
        .boxes.end.quads==1 and .boxes.end.longest_ratio[0].value==2 and
        .boxes.end.turn_deg.above==0 and .boxes.end.pose_turn_deg.above==1 and
        .boxes.end.pose_turn_deg.steepest[0]=={"edge":[6,8],"rest_mm":[1000,500,0],"value":90}'
jq '.mesh.faces[0][1] |= reverse' "$tmp/pose" >"$tmp/bad"
if audit "$tmp/rest" --pose "$tmp/bad" >"$tmp/out" 2>&1; then exit 1; fi
grep -q 'identical topology' "$tmp/out"
if audit "$tmp/bad" >"$tmp/out" 2>&1; then exit 1; fi
grep -q 'inconsistent winding' "$tmp/out"

audit assets/built/dunlin-b12/head.json --box outer 43.29 1683.56 103 3 6 9 |
    jq -e '.whole.quads==63776 and .whole.boundary_edges==0 and
           .parts.ear_mass.quads==10304 and .unassigned_quads==224 and .whole.interior_poles==216 and
           .boxes.outer.turn_deg.steepest[0].edge==[42536,42537]'
