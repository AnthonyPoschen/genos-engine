#!/usr/bin/env bash
set -euo pipefail
probe="$(dirname "$0")/portrait-regression.sh"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
# Skin, two 3-4-5 half-extent eye patches, and two inclined side plates.
cat >"$tmp/head" <<'JSON'
{"format":"genos-mesh-document","version":1,"key":"bb08ac01ab220001","mesh":{
"vertices":[[1,-0.05,-0.05,0],[2,0.05,-0.05,0],[3,0.05,0.05,0],[4,-0.05,0.05,0],
[5,-0.014,-0.003,0.01],[6,-0.006,-0.003,0.01],[7,-0.006,0.003,0.01],[8,-0.014,0.003,0.01],
[9,0.006,-0.003,0.01],[10,0.014,-0.003,0.01],[11,0.014,0.003,0.01],[12,0.006,0.003,0.01],
[13,0.05,-0.01,0.03],[14,0.06,-0.01,0.04],[15,0.06,0.01,0.04],[16,0.05,0.01,0.03],
[17,-0.05,-0.01,0.03],[18,-0.06,-0.01,0.04],[19,-0.06,0.01,0.04],[20,-0.05,0.01,0.03]],
"faces":[[1,[1,2,3,4]],[2,[5,6,7,8]],[3,[9,10,11,12]],[4,[13,14,15,16]],[5,[17,18,19,20]]],
"next_vertex":21,"next_face":6,
"parts":[{"name":"skin","vertices":[1,2,3,4],"relation":{"kind":"unique"}},
{"name":"a","vertices":[5,6,7,8],"relation":{"kind":"unique"}},
{"name":"b","vertices":[9,10,11,12],"relation":{"kind":"unique"}}],
"uvs":[],"slots":[],"objects":[],"references":[],"saved_selections":[],"clips":[],"bones":[],"weights":[],"seams":[],"selection":{"mode":"face","vertices":[],"edges":[],"faces":[]}}}
JSON
cat >"$tmp/config" <<'JSON'
{"apertures":"samples","aperture_count":4,"sections":"rows","section_count":15,"skin":"skin",
"eyes":[{"part":"a","centre_mm":[-10,0,10],"radius_mm":5},{"part":"b","centre_mm":[10,0,10],"radius_mm":5}],
"columns_mm":[-1,1],"step_mm":0.3,"max_change_mm":0.2,"radius_tolerance_mm":0.01}
JSON
cat >"$tmp/samples" <<'JSON'
[{"name":"x","part":"a","at":[-10,0,0]},{"name":"y","part":"b","at":[10,0,0]},
{"name":"left","part":"skin","at":[-20,0,0],"rim":"x","min_mm":5},
{"name":"right","part":"skin","at":[20,0,0],"rim":"y","min_mm":5}]
JSON
cat >"$tmp/ears" <<'JSON'
{"bowl":[0,31],"helix":[0,38],"scapha":[0,36],"upper_branch":[0,35],"lower_branch":[0,36],
"fossa":[0,34],"tragus":[0,34],"antitragus":[0,35],"notch":[0,33]}
JSON
jq -n '[range(-20;-17) as $y | range(-20;21;10) as $x |
  {name:"\($x)_\($y)",part:"skin",at:[$x,$y,0]}]' >"$tmp/rows"
check() {
    local expected=$1 status=0
    jq "$2" "$tmp/head" >"$tmp/candidate"
    shift 2
    "$probe" "$tmp/head" "$tmp/candidate" "$tmp/config" "$@" >"$tmp/result" || status=$?
    test "$expected" = "$status"
}
check 0 '.' --ears "$tmp/ears"
jq -e '.ok and (.ears|length)==14 and (.measurements|length)==37' "$tmp/result"
check 0 '.mesh.vertices[:4][][3]=0.0002'
jq -e '.ok and .ears==[]' "$tmp/result"
check 1 '.mesh.vertices[6][1]= -0.013'
jq -e '(.globes.candidate[0].ok|not) and any(.measurements[]; .name=="a/right" and (.ok|not))' "$tmp/result"
check 1 '.mesh.vertices[6][3]=0.0104'
jq -e '(.globes.candidate[0].ok|not) and all(.measurements[]; .ok)' "$tmp/result"
check 1 '.mesh.vertices[17][1]= -0.04 | .mesh.vertices[18][1]= -0.04' --ears "$tmp/ears"
jq -e '[.ears[] | select(.ok|not) | .side] | unique==["right"]' "$tmp/result"
check 1 '.mesh.vertices[:4][][3]=0.002'
jq -e 'any(.measurements[]; .name=="0_-20" and (.ok|not))
  and any(.measurements[];.name=="left/recess" and (.ok|not))' "$tmp/result"
check 2 '.' --mesh-do /bin/false
check 2 '.' --ears "$tmp/samples"
echo '[]' >"$tmp/rows"
check 2 '.'
