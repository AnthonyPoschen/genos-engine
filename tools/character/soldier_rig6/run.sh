#!/bin/sh
# Soldier rig round 6: the crotch and seat weight fields on the dressed
# soldier. --seat adds the trouser seat's flexion corrective (not in the
# asset: it added 12 tear
# patches and 4 exposed faces at the gate's worst pose).
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do`):
#   sh tools/character/soldier_rig6/run.sh [--seat --clips POSE_CLIPS.json] [--from DOC.gmesh] [--out DIR] [--write]
#
# --seat        add the seat corrective (character-fit seat-spec, then soldier-s3b hand-fix)
# --clips FILE  the pose clips of a fresh bake (posed-check --clips-only); --seat needs it
# --from DOC    the dressed soldier after rig round 5 (default: the asset)
# --out DIR     work folder (default ./genos-debug/soldier/rig6/run)
# --write       copy the result to assets/source/soldier/dressed_cage.gmesh
set -e
FROM=assets/source/soldier/dressed_cage.gmesh
OUT=genos-debug/soldier/rig6/run
CLIPS=
SEAT=0
WRITE=0
while [ $# -gt 0 ]; do
	case "$1" in
	--from) FROM="$2"; shift 2 ;;
	--out) OUT="$2"; shift 2 ;;
	--clips) CLIPS="$2"; shift 2 ;;
	--seat) SEAT=1; shift ;;
	--write) WRITE=1; shift ;;
	-h|--help) sed -n '2,15p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
if [ "$SEAT" = 1 ] && [ -z "$CLIPS" ]; then echo "--seat needs --clips" >&2; exit 2; fi
cargo build -q --release -p genos-character --bin character-fit
MESH_DO=target/release/examples/mesh_do
mkdir -p "$OUT"
OUT=$(realpath "$OUT")
cp "$FROM" "$OUT/rig6.gmesh"
$MESH_DO "$OUT/rig6.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/rig6.json\"}" --no-save > /dev/null
target/release/character-fit joint-field "$OUT/rig6.json" --zones crotch,seat
if [ "$SEAT" = 1 ]; then target/release/character-fit seat-spec "$OUT/rig6.json" "$OUT/seat.json"; fi
$MESH_DO "$OUT/rig6.json" "{\"command\":\"save\",\"path\":\"$OUT/rig6.gmesh\"}" --no-save > /dev/null
if [ "$SEAT" = 1 ]; then cargo run -q --release -p genos-character --bin soldier-s3b -- hand-fix --clips "$CLIPS" apply "$OUT/rig6.gmesh" "$OUT/seat.json"; fi
if [ "$WRITE" = 1 ]; then cp "$OUT/rig6.gmesh" assets/source/soldier/dressed_cage.gmesh; fi
# The JSON copies hold the document's key; genos-assets check reports duplicated keys.
rm -f "$OUT"/*.json "$OUT"/*.history.json
echo "dressed: $OUT/rig6.gmesh"
