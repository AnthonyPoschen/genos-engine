#!/bin/sh
# Soldier rig round 5: the blouse's neckline and collar, the shoulder pocket
# place, the waist weight field, the carrier cloth weights and the head
# template's ear-root fix, on the dressed soldier.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do`):
#   sh tools/character/soldier_rig5/run.sh [--from DOC.gmesh] [--out DIR] [--write]
#
# --from DOC  the dressed soldier at the end of the tops stage (default: the asset)
# --out DIR   work folder (default ./genos-debug/soldier/rig5/run)
# --write     copy the result to assets/source/soldier/dressed_cage.gmesh
#
# Then run the gate (tools/character/soldier_tops/gate.sh) per top.
set -e
FROM=assets/source/soldier/dressed_cage.gmesh
OUT=genos-debug/soldier/rig5/run
WRITE=0
while [ $# -gt 0 ]; do
	case "$1" in
	--from) FROM="$2"; shift 2 ;;
	--out) OUT="$2"; shift 2 ;;
	--write) WRITE=1; shift ;;
	-h|--help) sed -n '2,13p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
cargo build -q --release -p genos-character --bin character-fit
cargo build -q --release -p genos-character-outfit --bin soldier-tops-fit
MESH_DO=target/release/examples/mesh_do
mkdir -p "$OUT"
target/release/character-fit blouse-collar "$FROM" "$OUT/rig5.gmesh" --work "$OUT"
$MESH_DO "$OUT/rig5.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/rig5.json\"}" --no-save > /dev/null
target/release/character-fit smooth-field "$OUT/rig5.json" --region waist
target/release/character-fit smooth-parts "$OUT/rig5.json" --parts armour --hold plate_front,plate_back --passes 15 --drop-arms
$MESH_DO "$OUT/rig5.json" "{\"command\":\"save\",\"path\":\"$OUT/rig5.gmesh\"}" --no-save > /dev/null
target/release/character-fit pockets "$OUT/rig5.gmesh"
# The head template's ear-root fix (#567), as soldier_s1/85_head_ear_root_refit.sh gives the body.
target/release/character-fit head-refit "$OUT/rig5.gmesh" "$OUT/dressed.gmesh" --work "$OUT/head"
if [ "$WRITE" = 1 ]; then cp "$OUT/dressed.gmesh" assets/source/soldier/dressed_cage.gmesh; fi
# The JSON copies hold the document's key; genos-assets check reports duplicated keys.
rm -f "$OUT"/*.json "$OUT"/*.history.json
echo "dressed: $OUT/dressed.gmesh"
