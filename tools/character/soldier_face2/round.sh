#!/bin/sh
# One reshape round on the bare body: apply field.json, then the gates and a clay sheet.
#
# Usage: tools/character/soldier_face2/round.sh TAG [FIELD.json] [--no-clay]
#   reads  genos-debug/soldier/face2/before_body.json (the body cage before this stage, as JSON)
#   writes genos-debug/soldier/face2/TAG/body_cage.json, gate output, clay_TAG.png
# Needs: cargo build --release -p genos-meshkernel --example mesh_do --example face_measure
set -e
cd "$(dirname "$0")/../../.."
TAG=$1
FIELD=${2:-tools/character/soldier_face2/field.json}
F=genos-debug/soldier/face2
T=tools/character/soldier_face2
OFF="0 1.535 0.0599"
PY="nice -n 19 python3 -I"
mkdir -p $F/$TAG
$PY $T/reshape.py "$FIELD" $F/before_body.json $F/$TAG/body_cage.json
echo "== jaw gate"
$PY $T/jaw_gate.py $F/$TAG/body_cage.json --out $F/$TAG | grep -E "FAIL|pass|checks fail|not gated"  || true
echo "== face_measure"
nice -n 19 target/release/examples/face_measure $F/$TAG/body_cage.json --offset $OFF --photos assets/source/head/profile_side.csv assets/source/head/outline_front.csv > $F/$TAG/measure.txt || true
grep -E "FAIL|norms fail" $F/$TAG/measure.txt || true
echo "== ear gate"
$PY tools/character/head_template/ear_gate.py $F/$TAG/body_cage.json --offset $OFF --png $F/$TAG/ear_gate.png | grep -E "FAIL|ear gate" || true
echo "== ear folds"
$PY tools/character/head_template/fold_probe.py $F/$TAG/body_cage.json 160 --offset $OFF | tail -2
if [ "$3" != "--no-clay" ]; then
	$PY $T/clay.py $F/before_body.json $F/$TAG/body_cage.json $F/clay_$TAG.png --label "clay, before | after ($TAG)"
fi
