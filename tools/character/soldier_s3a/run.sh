#!/bin/sh
# Stage S3a of docs/plans/soldier-v2.md: fit the humanoid skeleton to the
# soldier body, check it, bind the body, and check the poses.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do`):
#   tools/character/soldier_s3a/run.sh [--out DIR] [--write-skeleton]
#
# --out DIR          work folder (default ./genos-debug/soldier/s3a)
# --write-skeleton   copy the fitted skeleton to assets/rigs/humanoid.skeleton
#                    (it keeps its key); without it the skeleton stays in DIR
#
# Every step prints PASS or FAIL lines; the renders go to DIR and DIR/poses.
set -e
OUT=genos-debug/soldier/s3a
WRITE=0
while [ $# -gt 0 ]; do
	case "$1" in
	--out) OUT="$2"; shift 2 ;;
	--write-skeleton) WRITE=1; shift ;;
	-h|--help) sed -n '2,14p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
T=tools/character/soldier_s3a
MESH_DO=target/release/examples/mesh_do
BODY=assets/source/soldier/body_cage.gmesh
mkdir -p "$OUT"
cp "$BODY" "$OUT/body.gmesh"
$MESH_DO "$OUT/body.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/body.json\"}" --no-save > /dev/null
SKEL="$OUT/humanoid.skeleton"
[ -f assets/rigs/humanoid.skeleton ] && [ ! -f "$SKEL" ] && cp assets/rigs/humanoid.skeleton "$SKEL"
cargo run -q --release -p genos-character --bin soldier-s3a-fit-skeleton -- "$OUT/body.json" "$SKEL"
cargo run -q --release -p genos-character --bin soldier-s3a-check-skeleton -- "$OUT/body.json" "$SKEL" --out "$OUT/skeleton_check.json" || true
if [ "$WRITE" = 1 ]; then cp "$SKEL" assets/rigs/humanoid.skeleton; fi
# Bind: the bones, bone heat (4 influences), then the RIG.md weight rules.
cargo run -q --release -p genos-character --bin soldier-s3a-commands -- bones "$SKEL" "$OUT/bones.json" > /dev/null
cp "$BODY" "$OUT/bound.gmesh"
$MESH_DO "$OUT/bound.gmesh" "$OUT/bones.json" > /dev/null
$MESH_DO "$OUT/bound.gmesh" "[{\"command\":\"auto_weights\",\"count\":4},{\"command\":\"save\",\"path\":\"$OUT/bound.json\"}]" > /dev/null
rm -f "$OUT"/rules_*.json
cargo run -q --release -p genos-character --bin soldier-s3a-weight-rules -- "$OUT/bound.json" "$SKEL" "$OUT/rules.json"
for f in "$OUT"/rules_*.json; do $MESH_DO "$OUT/bound.gmesh" "$f" > /dev/null; done
$MESH_DO "$OUT/bound.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/bound.json\"}" --no-save > /dev/null
cargo run -q --release -p genos-character --bin soldier-s3a-weights-report -- "$OUT/bound.json" || true
# Skeleton over the body, then the poses.
cargo run -q --release -p genos-character --bin soldier-s3a-commands -- renders "$OUT" "$OUT/renders.json" > /dev/null
$MESH_DO "$OUT/bound.gmesh" "$OUT/renders.json" --no-save > /dev/null
cargo run -q --release -p genos-character --bin soldier-s3a-pose-check -- "$OUT/bound.gmesh" "$SKEL" --out "$OUT/poses" || true
# The JSON copies hold the body's document key; genos-assets check reports duplicated keys.
rm -f "$OUT/body.json" "$OUT/bound.json"
echo "renders: $OUT/skel_*.png, $OUT/poses/*.png"
