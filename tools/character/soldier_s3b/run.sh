#!/bin/sh
# Stage S3b of docs/plans/soldier-v2.md: bind the dressed soldier
# (assets/source/soldier/dressed_cage.gmesh) to assets/rigs/humanoid.skeleton.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do` and
# `tools/character/soldier_s3a/run.sh --out DIR/fit`, which binds the body):
#   tools/character/soldier_s3b/run.sh [--out DIR] [--write]
#
# --out DIR   work folder (default ./genos-debug/soldier/s3b)
# --write     copy the bound document to assets/source/soldier/dressed_cage.gmesh
# --correctives  also record the bone-driven corrective shapes (correctives;
#               off by default: on 2026-12-10 they raised the failing pairs, 16 to 20)
# --bend LO,HI  passed to bind rules (a chest footprint on the torso fades out
#               from rest y HI down to LO; edge,FADE fades each chest kit part out
#               over FADE below its own lower edge; none keeps it)
# --chest-rule torso|all  passed to bind rules (torso: a chest footprint moves
#               only spine and pelvis to chest, and the carrier cloth rides the plates)
# --no-shapes  skip the hand-sculpted corrective shapes (shapes/*.json,
#               recorded with hand-fix apply after the weights)
#
# Prints the bind report (PASS or FAIL lines). The bound document is DIR/dressed.gmesh.
set -e
OUT=genos-debug/soldier/s3b
WRITE=0
CORR=0
SHAPES=1
BEND=
RULE=
while [ $# -gt 0 ]; do
	case "$1" in
	--out) OUT="$2"; shift 2 ;;
	--write) WRITE=1; shift ;;
	--correctives) CORR=1; shift ;;
	--no-shapes) SHAPES=0; shift ;;
	--bend) BEND="--bend $2"; shift 2 ;;
	--chest-rule) RULE="--chest-rule $2"; shift 2 ;;
	-h|--help) sed -n '2,24p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
T=tools/character/soldier_s3b
MESH_DO=target/release/examples/mesh_do
mkdir -p "$OUT"
cp assets/source/soldier/dressed_cage.gmesh "$OUT/dressed.gmesh"
$MESH_DO "$OUT/dressed.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/dressed.json\"}" --no-save > /dev/null
$MESH_DO "$OUT/fit/bound.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/fit/bound.json\"}" --no-save > /dev/null
cargo run -q --release -p genos-character --bin soldier-s3b -- bind prep "$OUT/dressed.json" "$OUT/fit/bound.json" assets/rigs/humanoid.skeleton "$OUT/bind_steps.json"
$MESH_DO "$OUT/dressed.json" "$OUT/bind_steps.json" > "$OUT/bind_reply.json"
cargo run -q --release -p genos-character --bin soldier-s3b -- bind rules "$OUT/dressed.json" $BEND $RULE
cargo run -q --release -p genos-character --bin soldier-s3b -- bind report "$OUT/dressed.json" || true
# Close the cuffs, collar, hems, boot and glove tops on the layer under them,
# rebuild the cover hides around the openings, and check the sight lines.
cargo run -q --release -p genos-character --bin soldier-s3b -- openings close "$OUT/dressed.json"
cargo run -q --release -p genos-character --bin soldier-s3b -- openings cover "$OUT/dressed.json"
cargo run -q --release -p genos-character --bin soldier-s3b -- openings check "$OUT/dressed.json" || true
$MESH_DO "$OUT/dressed.json" "{\"command\":\"save\",\"path\":\"$OUT/dressed.gmesh\"}" --no-save > /dev/null
if [ "$SHAPES" = 1 ]; then
	# One bone corrective per fault, sculpted by hand from the posed checks.
	cargo run -q --release -p genos-character-animation --bin posed-check -- "$OUT/dressed.gmesh" --clips-only --out "$OUT/posed"
	for f in $T/shapes/*.json; do
		cargo run -q --release -p genos-character --bin soldier-s3b -- hand-fix --clips "$OUT/posed/pose_clips.json" apply "$OUT/dressed.gmesh" "$f"
	done
fi
if [ "$CORR" = 1 ]; then
	# Correctives: stage 1 at the normal poses, stage 2 on top at the extremes.
	cargo run -q --release -p genos-character-animation --bin posed-check -- "$OUT/dressed.gmesh" --clips-only --out "$OUT/posed"
	cargo run -q --release -p genos-character --bin soldier-s3b -- correctives "$OUT/dressed.gmesh" "$OUT/stage1.gmesh" --stage 1 --clips "$OUT/posed/pose_clips.json"
	cargo run -q --release -p genos-character --bin soldier-s3b -- correctives "$OUT/stage1.gmesh" "$OUT/stage2.gmesh" --stage 2 --clips "$OUT/posed/pose_clips.json"
	cp "$OUT/stage2.gmesh" "$OUT/dressed.gmesh"
	rm -f "$OUT/stage1.gmesh" "$OUT/stage2.gmesh"
fi
if [ "$WRITE" = 1 ]; then cp "$OUT/dressed.gmesh" assets/source/soldier/dressed_cage.gmesh; fi
# The JSON copies hold the documents' keys; genos-assets check reports duplicated keys.
rm -f "$OUT/fit/bound.json" "$OUT"/*.history.json "$OUT"/fit/*.history.json
echo "bound: $OUT/dressed.gmesh ($OUT/dressed.json is a working copy; delete it before genos-assets check)"
