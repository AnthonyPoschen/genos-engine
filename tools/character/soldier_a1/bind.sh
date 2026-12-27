#!/bin/sh
# Bind the soldier body (assets/source/soldier/body_cage.gmesh) to
# assets/rigs/humanoid.skeleton the way stage S3a does (bones, bone heat with
# 4 influences, then the RIG.md weight rules), for the locomotion renders.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do`):
#   tools/character/soldier_a1/bind.sh [--out DIR]
#
# --out DIR   work folder (default ./genos-debug/soldier/a1); writes DIR/bound.gmesh
set -e
OUT=genos-debug/soldier/a1
while [ $# -gt 0 ]; do
	case "$1" in
	--out) OUT="$2"; shift 2 ;;
	-h|--help) sed -n '2,10p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
MESH_DO=target/release/examples/mesh_do
SKEL=assets/rigs/humanoid.skeleton
mkdir -p "$OUT"
# The weight rules know one spine and one neck bone: bind on those, then
# split them (skeleton round 2, soldier-skel2-reweight).
cargo run -q --release -p genos-character --bin soldier-skel2-skeleton -- --in "$SKEL" --merged "$OUT/merged.skeleton" > /dev/null
cargo run -q --release -p genos-character --bin soldier-s3a-commands -- bones "$OUT/merged.skeleton" "$OUT/bones.json" > /dev/null
cp assets/source/soldier/body_cage.gmesh "$OUT/bound.gmesh"
$MESH_DO "$OUT/bound.gmesh" "$OUT/bones.json" > /dev/null
$MESH_DO "$OUT/bound.gmesh" "[{\"command\":\"auto_weights\",\"count\":4},{\"command\":\"save\",\"path\":\"$OUT/bound.json\"}]" > /dev/null
rm -f "$OUT"/rules_*.json
cargo run -q --release -p genos-character --bin soldier-s3a-weight-rules -- "$OUT/bound.json" "$OUT/merged.skeleton" "$OUT/rules.json"
for f in "$OUT"/rules_*.json; do $MESH_DO "$OUT/bound.gmesh" "$f" > /dev/null; done
$MESH_DO "$OUT/bound.gmesh" "{\"command\":\"save\",\"path\":\"$PWD/$OUT/bound.json\"}" --no-save > /dev/null
cargo run -q --release -p genos-character --bin soldier-skel2-reweight -- "$OUT/bound.json" --skeleton "$SKEL" > /dev/null
$MESH_DO "$OUT/bound.json" "{\"command\":\"save\",\"path\":\"$PWD/$OUT/bound.gmesh\"}" --no-save > /dev/null
# The JSON copy holds the body's document key; genos-assets check reports duplicated keys.
rm -f "$OUT/bound.json"
echo "bound: $OUT/bound.gmesh"
