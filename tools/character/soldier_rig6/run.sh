#!/bin/sh
# Soldier rig round 6: the crotch and seat weight fields and the trouser
# seat's flexion corrective, on the dressed soldier.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do` and
# `python3 -I tools/character/soldier_s3b/posed_check.py DOC --clips-only --out DIR`
# on a fresh bake):
#   sh tools/character/soldier_rig6/run.sh --clips DIR/pose_clips.json [--from DOC.gmesh] [--out DIR] [--write]
#
# --clips FILE  the pose clips (the seat shape's pose; required)
# --from DOC    the dressed soldier after rig round 5 (default: the asset)
# --out DIR     work folder (default ./genos-debug/soldier/rig6/run)
# --write       copy the result to assets/source/soldier/dressed_cage.gmesh
set -e
FROM=assets/source/soldier/dressed_cage.gmesh
OUT=genos-debug/soldier/rig6/run
CLIPS=
WRITE=0
while [ $# -gt 0 ]; do
	case "$1" in
	--from) FROM="$2"; shift 2 ;;
	--out) OUT="$2"; shift 2 ;;
	--clips) CLIPS="$2"; shift 2 ;;
	--write) WRITE=1; shift ;;
	-h|--help) sed -n '2,15p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
[ -n "$CLIPS" ] || { echo "--clips is required" >&2; exit 2; }
T=tools/character/soldier_rig6
MESH_DO=target/release/examples/mesh_do
mkdir -p "$OUT"
cp "$FROM" "$OUT/rig6.gmesh"
$MESH_DO "$OUT/rig6.gmesh" "{\"command\":\"save\",\"path\":\"$PWD/$OUT/rig6.json\"}" --no-save > /dev/null
python3 -I $T/joint_field.py "$OUT/rig6.json" --zones crotch,seat
python3 -I $T/seat_spec.py "$OUT/rig6.json" "$OUT/seat.json"
$MESH_DO "$OUT/rig6.json" "{\"command\":\"save\",\"path\":\"$PWD/$OUT/rig6.gmesh\"}" --no-save > /dev/null
python3 -I tools/character/soldier_s3b/hand_fix.py --clips "$CLIPS" apply "$OUT/rig6.gmesh" "$OUT/seat.json"
if [ "$WRITE" = 1 ]; then cp "$OUT/rig6.gmesh" assets/source/soldier/dressed_cage.gmesh; fi
# The JSON copies hold the document's key; genos-assets check reports duplicated keys.
rm -f "$OUT"/*.json "$OUT"/*.history.json
echo "dressed: $OUT/rig6.gmesh"
