#!/bin/sh
# Renders for soldier v2 A2: the bound body (S3a weights) with the rifle on the
# `weapon` bone, playing clips baked from the production animator.
#
# Usage (from the repository root):
#   tools/character/soldier_a2/render.sh --rifle PATH --rules DIR [--out DIR] [--tag TAG]
#
# --rifle PATH  the rifle document with grip_r (the master rifle,
#               assets/meshes/m4_rifle.json, as a JSON file)
# --rules DIR   S3a tools folder below a character package (or executable overrides)
#               (branch soldier-v2-s3a, tools/character/soldier_s3a)
# --out DIR     work folder (default ./genos-debug/soldier/a2)
# --tag TAG     a name for this round of sheets (default r1)
#
# Before it: cargo build --release -p genos-meshkernel --example mesh_do, and
# the baked clips (tools/character/soldier_a1/scene_tests.sh --anim
# assets/anims/humanoid.anim -- bakes) in ./genos-debug/soldier/a2/baked/.
set -e
OUT=genos-debug/soldier/a2
TAG=r1
RIFLE=
RULES=
while [ $# -gt 0 ]; do
	case "$1" in
	--rifle) RIFLE="$2"; shift 2 ;;
	--rules) RULES="$2"; shift 2 ;;
	--out) OUT="$2"; shift 2 ;;
	--tag) TAG="$2"; shift 2 ;;
	-h|--help) sed -n '2,17p' "$0"; exit 0 ;;
	*) echo "unknown argument $1" >&2; exit 2 ;;
	esac
done
[ -n "$RIFLE" ] && [ -n "$RULES" ] || { echo "give --rifle and --rules" >&2; exit 2; }
rules() {
    name="soldier-s3a-$1"
    shift
    if [ -x "$RULES/$name" ]; then
        "$RULES/$name" "$@"
    else
        cargo run -q --release --manifest-path "$RULES/../Cargo.toml" --bin "$name" -- "$@"
    fi
}
MESH_DO=target/release/examples/mesh_do
SKEL=assets/rigs/humanoid.skeleton
mkdir -p "$OUT"
rules commands bones "$SKEL" "$OUT/bones.json" > /dev/null
cp assets/source/soldier/body_cage.gmesh "$OUT/bound.gmesh"
$MESH_DO "$OUT/bound.gmesh" "$OUT/bones.json" > /dev/null
$MESH_DO "$OUT/bound.gmesh" "[{\"command\":\"auto_weights\",\"count\":4},{\"command\":\"save\",\"path\":\"$OUT/bound.json\"}]" > /dev/null
rm -f "$OUT"/rules_*.json
rules weight-rules "$OUT/bound.json" "$SKEL" "$OUT/rules.json"
for f in "$OUT"/rules_*.json; do $MESH_DO "$OUT/bound.gmesh" "$f" > /dev/null; done
rm -f "$OUT/bound.json"
cargo run -q --release -p genos-character-animation -- place-rifle "$RIFLE" "$OUT/rifle_placed.json"
cp "$OUT/bound.gmesh" "$OUT/armed.gmesh"
$MESH_DO "$OUT/armed.gmesh" "[{\"command\":\"import_document\",\"path\":\"$OUT/rifle_placed.json\",\"part\":\"rifle\",\"bone\":\"weapon\"}]" > "$OUT/import.log"
rm -f "$OUT/rifle_placed.json"
cargo run -q --release -p genos-character-animation -- render-sheets "$OUT/baked/humanoid_baked.clips" --body "$OUT/armed.gmesh" --out "$OUT/sheets" --tag "$TAG" --frames 6 \
	--only carry_walk,carry_run,carry_crouch_walk,walk_to_aim,idle_to_aim --group carry
