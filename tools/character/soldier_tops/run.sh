#!/bin/sh
# Soldier tops stage (after S3b): the top slot options none, tshirt,
# combat_shirt (default) and blouse, and the gear fitted to each.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do`):
#   tools/character/soldier_tops/run.sh [--from DOC.gmesh] [--out DIR] [--write]
#
# --from DOC  the bound S3b document with the old coat (default: the asset
#             at the commit before this stage, read with git show into DIR)
# --out DIR   work folder (default ./genos-debug/soldier/tops/work)
# --write     copy the result to assets/source/soldier/dressed_cage.gmesh
#
# Steps: soldier-tops-tops (tops, blouse, hides), soldier-tops-fit (gear fit to each top, cloth
# under kit, surface sockets). Then run tools/character/soldier_tops/gate.sh.
set -e
OUT=genos-debug/soldier/tops/work
FROM=
WRITE=0
while [ $# -gt 0 ]; do
	case "$1" in
	--from) FROM="$2"; shift 2 ;;
	--out) OUT="$2"; shift 2 ;;
	--write) WRITE=1; shift ;;
	-h|--help) sed -n '2,15p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
MESH_DO=target/release/examples/mesh_do
mkdir -p "$OUT"
if [ -z "$FROM" ]; then
	echo "give --from: the S3b document (for example git show d4547fba:assets/source/soldier/dressed_cage.gmesh, after git lfs smudge)" >&2
	exit 2
fi
cp "$FROM" "$OUT/base.gmesh"
$MESH_DO "$OUT/base.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/base.json\"}" --no-save > /dev/null
cargo run -q --release -p genos-character-outfit --bin soldier-tops-tops -- "$OUT/base.json" "$OUT/tops.json"
$MESH_DO "$OUT/tops.json" "{\"command\":\"save\",\"path\":\"$OUT/tops.gmesh\"}" --no-save > /dev/null
cargo run -q --release -p genos-character-outfit --bin soldier-tops-fit -- "$OUT/tops.gmesh" "$OUT/dressed.gmesh" --work "$OUT"
if [ "$WRITE" = 1 ]; then cp "$OUT/dressed.gmesh" assets/source/soldier/dressed_cage.gmesh; fi
# The JSON copies hold the document's key; genos-assets check reports duplicated keys.
rm -f "$OUT"/*.json "$OUT"/*.history.json
echo "dressed: $OUT/dressed.gmesh"
