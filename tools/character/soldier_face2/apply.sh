#!/bin/sh
# Face and neck stage (2026-12-11): reshape the soldier's jaw, chin, cheeks, brow and neck
# with field.json on the body cage and the dressed soldier, then gate the result.
#
# Usage: tools/character/soldier_face2/apply.sh [--from-body B.gmesh] [--from-dressed D.gmesh] [--out DIR] [--write]
#   --from-body B      the body cage before this stage (default assets/source/soldier/body_cage.gmesh)
#   --from-dressed D   the dressed soldier before this stage (default assets/source/soldier/dressed_cage.gmesh)
#   --out DIR          work folder (default ./genos-debug/soldier/face2/final)
#   --write            copy the results over the two assets (then run the texture pass:
#                      tools/character/soldier_tex/run.sh --write, and genos-assets check)
# Run it once on the assets before the stage: the field moves vertices by position, so a
# second run on its own output moves them again.
# Needs: cargo build --release -p genos-meshkernel --example mesh_do --example face_measure
set -e
cd "$(dirname "$0")/../../.."
BODY=assets/source/soldier/body_cage.gmesh
DRESSED=assets/source/soldier/dressed_cage.gmesh
OUT=genos-debug/soldier/face2/final
WRITE=0
while [ $# -gt 0 ]; do
	case "$1" in
	--from-body) BODY=$2; shift ;;
	--from-dressed) DRESSED=$2; shift ;;
	--out) OUT=$2; shift ;;
	--write) WRITE=1 ;;
	-h|--help) sed -n 2,13p "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
	shift
done
mkdir -p "$OUT"
OUT=$(realpath "$OUT")
M=target/release/examples/mesh_do
T=tools/character/soldier_face2
OFF="0 1.535 0.0599"
cargo build -q --release -p genos-character --bin character-fit --bin jaw-gate --bin ear-gate --bin fold-probe
mkdir -p "$OUT/in"
cp "$BODY" "$OUT/in/body_cage.gmesh"
cp "$DRESSED" "$OUT/in/dressed_cage.gmesh"
for n in body_cage dressed_cage; do
	$M "$OUT/in/$n.gmesh" "{\"command\":\"save\",\"path\":\"$OUT/in/$n.json\"}" --no-save >/dev/null
done
nice -n 19 target/release/character-fit reshape $T/field.json "$OUT/in/body_cage.json" "$OUT/body_cage.json" "$OUT/in/dressed_cage.json" "$OUT/dressed_cage.json"
for n in body_cage dressed_cage; do
	$M "$OUT/$n.json" "{\"command\":\"save\",\"path\":\"$OUT/$n.gmesh\"}" --no-save >/dev/null
done
echo "== layers over the skin (before | after)"
nice -n 19 target/release/character-fit layer-gaps "$OUT/in/dressed_cage.json" "$OUT/dressed_cage.json"
echo "== jaw gate: before"
nice -n 19 target/release/jaw-gate "$OUT/in/body_cage.json" | grep -E "FAIL|checks fail" || true
echo "== jaw gate: after"
nice -n 19 target/release/jaw-gate "$OUT/body_cage.json" --out "$OUT" | grep -E "pass|FAIL|checks fail" || true
echo "== face_measure (after)"
nice -n 19 target/release/examples/face_measure "$OUT/body_cage.json" --offset $OFF --photos assets/source/head/profile_side.csv assets/source/head/outline_front.csv >"$OUT/measure.txt" || true
grep -E "FAIL|norms fail" "$OUT/measure.txt" || true
echo "== ear gate and ear folds (after, body and dressed)"
for n in body_cage dressed_cage; do
	nice -n 19 target/release/ear-gate "$OUT/$n.json" --offset $OFF --png "$OUT/ear_gate_$n.png" | grep -E "FAIL|ear gate" || true
	nice -n 19 target/release/fold-probe "$OUT/$n.json" 160 --offset $OFF | tail -1
done
# The JSON copies hold the documents' keys; genos-assets check reports duplicated keys.
rm -f "$OUT"/*.json "$OUT"/*.history.json "$OUT"/in/*.json "$OUT"/in/*.history.json
if [ $WRITE = 1 ]; then
	cp "$OUT/body_cage.gmesh" assets/source/soldier/body_cage.gmesh
	cp "$OUT/dressed_cage.gmesh" assets/source/soldier/dressed_cage.gmesh
	echo "written: assets/source/soldier/body_cage.gmesh, dressed_cage.gmesh (run the texture pass and genos-assets check)"
fi
