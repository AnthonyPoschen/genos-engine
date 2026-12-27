#!/bin/sh
# Soldier texture pass (review quality, before the sculpt and the 4096 bake):
# UVs for every part, 2048 atlases baked from the material recipes, and the
# map layers on top. Rerunnable.
#
# Usage (from the repository root, after
# `cargo build --release -p genos-meshkernel --example mesh_do --bin genos-mesh-build`):
#   sh tools/character/soldier_tex/run.sh [--from DOC.gmesh] [--body BODY.gmesh] [--out DIR]
#        [--maps DIR] [--param m.p=v ...] [--new-uvs] [--write]
#
# --from DOC    the dressed soldier (default assets/source/soldier/dressed_cage.gmesh)
# --body BODY   the bare body cage, textured on its own skin atlas with
#               config_body.json (default assets/source/soldier/body_cage.gmesh;
#               --body none skips it)
# --out DIR     work folder (default ./genos-debug/soldier/tex/run)
# --maps DIR    where the atlases go and where the documents point
#               (default assets/built/soldier/tex with --write, else OUT/maps)
# --param P     a material parameter override for every bake (repeat)
# --new-uvs     cut, unwrap and pack again even when every face has UVs (by
#               default a document that has them keeps them, so a rerun with
#               other --param values only bakes)
# --write       copy the textured documents over --from and --body
#
# Steps per document: soldier-tex-seams (cuts on garment seams and hidden lines),
# the engine unwrap (LSCM + area pass, cut where over the limits), soldier-tex-pack
# (density weights, one atlas per group), soldier-tex-bake (genos-mesh-build per run,
# merge, map layers), then mesh_do: the part materials and one part texture
# per root part (soldier-tex-commands).
set -e
FROM=assets/source/soldier/dressed_cage.gmesh
BODY=assets/source/soldier/body_cage.gmesh
OUT=genos-debug/soldier/tex/run
MAPS=
PARAMS=
WRITE=0
NEWUV=0
while [ $# -gt 0 ]; do
	case "$1" in
	--from) FROM="$2"; shift 2 ;;
	--body) BODY="$2"; shift 2 ;;
	--out) OUT="$2"; shift 2 ;;
	--maps) MAPS="$2"; shift 2 ;;
	--param) PARAMS="$PARAMS --param $2"; shift 2 ;;
	--write) WRITE=1; shift ;;
	--new-uvs) NEWUV=1; shift ;;
	-h|--help) sed -n '2,29p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
if [ -z "$MAPS" ]; then
	if [ "$WRITE" = 1 ]; then MAPS=assets/built/soldier/tex; else MAPS=$OUT/maps; fi
fi
T=tools/character/soldier_tex
MESH_DO=target/release/examples/mesh_do
TEX="nice -n 19 ionice -c 3 cargo run -q --release -p genos-character-outfit --bin"
mkdir -p "$OUT" "$MAPS"
ABS_OUT=$(cd "$OUT" && pwd)

# texture_doc SRC NAME CONFIG PREFIX: OUT/NAME.gmesh, maps MAPS/PREFIX<atlas>_*.png
texture_doc() {
	SRC=$1; N=$2; CFG=$3; PRE=$4
	cp "$SRC" "$OUT/$N.gmesh"
	$MESH_DO "$OUT/$N.gmesh" "{\"command\":\"save\",\"path\":\"$ABS_OUT/$N.json\"}" --no-save >/dev/null
	KEEP=--keep-complete
	if [ "$NEWUV" = 1 ]; then KEEP=; fi
	if $TEX soldier-tex-seams -- "$OUT/$N.json" --config "$CFG" $KEEP; then
		nice -n 19 $MESH_DO "$OUT/$N.json" '{"command":"unwrap_uvs","texture_size":2048}' | head -c 300; echo
		$TEX soldier-tex-pack -- "$OUT/$N.json" --config "$CFG" --report "$OUT/${N}_pack.txt"
	else
		[ $? = 10 ] || exit 1
	fi
	$T/heavy.sh 8G $TEX soldier-tex-bake -- "$OUT/$N.json" --config "$CFG" --out "$OUT/bake_$N" $PARAMS
	for f in "$OUT/bake_$N"/*_albedo.png "$OUT/bake_$N"/*_normal.png "$OUT/bake_$N"/*_orm.png "$OUT/bake_$N"/*_tint_mask.png; do
		cp "$f" "$MAPS/$PRE$(basename "$f")"
	done
	cp "$OUT/bake_$N/legend.json" "$MAPS/${PRE}materials.json"
	$MESH_DO "$OUT/$N.json" "{\"command\":\"save\",\"path\":\"$ABS_OUT/$N.gmesh\"}" --no-save >/dev/null
	$TEX soldier-tex-commands -- "$MAPS" --prefix "$PRE" --config "$CFG" >"$OUT/${N}_cmds.json"
	$MESH_DO "$OUT/$N.gmesh" "$OUT/${N}_cmds.json" | tail -c 300; echo
	# The JSON copies hold the document's key; genos-assets check reports duplicated keys.
	rm -f "$OUT/$N.json" "$OUT/$N.json.history.json" "$OUT/$N.gmesh.history.json" "$OUT/${N}_cmds.json"
}

texture_doc "$FROM" dressed $T/config.json soldier_
if [ "$BODY" != none ] && [ -f "$BODY" ]; then
	texture_doc "$BODY" body $T/config_body.json soldier_body_
fi
if [ "$WRITE" = 1 ]; then
	cp "$OUT/dressed.gmesh" "$FROM"
	if [ -f "$OUT/body.gmesh" ]; then cp "$OUT/body.gmesh" "$BODY"; fi
fi
echo "dressed: $OUT/dressed.gmesh  maps: $MAPS"
