#!/bin/sh
# Step 85: swap the soldier body's head for the head template after the ear-root fold fix
# (issue #567; same placement as step 84), then gate it on the body.
#
# Usage: tools/character/soldier_s1/85_head_ear_root_refit.sh [--write] [--out DIR]
#   --write    save the result over assets/source/soldier/body_cage.gmesh (default: dry run)
#   --out DIR  work directory (default ./genos-debug/soldier/s1_85)
# Needs: cargo build --release -p genos-meshkernel --example mesh_do --example face_measure
#
# The swap list (85_head_ear_root_swap.json) holds face ids of the body it was made from, so this
# script makes it again from the current body_cage.gmesh. The swap deletes the old head and adds
# the template, so weights, shape keys and sockets on head vertices are lost: run it before the
# rig is bound, or bind the head again after it.
set -e
cd "$(dirname "$0")/../../.."
WRITE=0
OUT=genos-debug/soldier/s1_85
while [ $# -gt 0 ]; do
  case "$1" in
    --write) WRITE=1 ;;
    --out) OUT=$2; shift ;;
    -h|--help) sed -n 2,14p "$0"; exit 0 ;;
    *) echo "unknown argument $1"; exit 2 ;;
  esac
  shift
done
M=target/release/examples/mesh_do
FM=target/release/examples/face_measure
S=tools/character/soldier_s1
OFF="0 1.535 0.0599"
mkdir -p "$OUT"
rm -f "$OUT/body.json" "$OUT/body.json.history.json"
$M "$OUT/body.json" "{\"command\":\"load\",\"path\":\"$PWD/assets/source/soldier/body_cage.gmesh\"}" > /dev/null
cargo run -q --release -p genos-character-outfit --bin soldier-s1-head-v2-swap -- "$OUT/body.json" $S/85_head_ear_root_swap.json
$M "$OUT/body.json" $S/85_head_ear_root_swap.json | head -c 400; echo
echo "== ear folds (body; 0 past 160 to pass)"
cargo run -q --release -p genos-character --bin fold-probe -- "$OUT/body.json" 160 --offset $OFF
echo "== ear gate (body)"
cargo run -q --release -p genos-character --bin ear-gate -- "$OUT/body.json" --offset $OFF --png "$OUT/gate_body.png" | grep -E "FAIL|seam|groove|ear gate"
echo "== face_measure (body)"
$FM "$OUT/body.json" --offset $OFF --photos assets/source/head/profile_side.csv assets/source/head/outline_front.csv > "$OUT/measure_body.txt" || true
grep -E "FAIL|of .* fail" "$OUT/measure_body.txt" | tail -5
echo "== torso_profile"
cargo run -q --release -p genos-character --bin torso-profile -- "$OUT/body.json" 2>&1 | tail -3
if [ $WRITE = 1 ]; then
  # mesh_do saves a document only under its own name: save body.gmesh, then copy it over the asset.
  $M "$OUT/body.json" "{\"command\":\"save\",\"path\":\"$PWD/$OUT/body.gmesh\"}" > /dev/null
  cp "$OUT/body.gmesh" assets/source/soldier/body_cage.gmesh
  echo "written: assets/source/soldier/body_cage.gmesh (run genos-assets check)"
fi
