#!/bin/sh
# Lit before | after sheets for the face and neck stage (the real renderer, textured, headless).
#
# Usage: tools/character/soldier_face2/sheets.sh BEFORE.gmesh AFTER.gmesh OUT_DIR [--keep-before]
#   OUT_DIR/sheet_face.png   face front, three-quarter, side, low side, neck: before | after
#   OUT_DIR/sheet_helmet.png helmet three-quarter and the full figure with the helmet: before | after
# --keep-before reuses OUT_DIR/before/*.png from an earlier run.
# Needs: cargo build --release -p genos-editor; runs under the shared heavy lock, one view at a time.
set -e
cd "$(dirname "$0")/../../.."
BEFORE=$1
AFTER=$2
OUT=$3
T=tools/character/soldier_face2
LOCK=$(sh -c 'H=$(pwd); case "$H" in */.claude/worktrees/*) echo "${H%%/.claude/worktrees/*}";; *) echo "$H";; esac')/genos-debug/agents/heavy.lock
if [ "$4" != "--keep-before" ]; then
	flock "$LOCK" sh tools/character/soldier_tex/render.sh "$BEFORE" $T/views.txt "$OUT/before" 384x512
fi
flock "$LOCK" sh tools/character/soldier_tex/render.sh "$AFTER" $T/views.txt "$OUT/after" 384x512
S="cargo run -q --release -p genos-character-outfit --bin soldier-tex-sheet --"
B=$OUT/before
A=$OUT/after
K="@0.1,0.12,0.9,0.95"
$S "$OUT/sheet_face.png" --cols 4 --title "Soldier face and neck, lit and textured: before | after (2026-12-11)" \
	"front_before=$B/face_front.png$K" "front_after=$A/face_front.png$K" \
	"3/4_before=$B/face_34.png$K" "3/4_after=$A/face_34.png$K" \
	"side_before=$B/face_side.png$K" "side_after=$A/face_side.png$K" \
	"low_side_before=$B/face_low_side.png$K" "low_side_after=$A/face_low_side.png$K" \
	"neck_before=$B/neck.png@0.05,0.1,0.95,0.8" "neck_after=$A/neck.png@0.05,0.1,0.95,0.8"
$S "$OUT/sheet_helmet.png" --cols 4 --title "With the helmet and eyewear: before | after" \
	"helmet_before=$B/helmet_34.png@0.08,0.06,0.92,0.75" "helmet_after=$A/helmet_34.png@0.08,0.06,0.92,0.75" \
	"full_before=$B/full_helmet.png@0.2,0.03,0.8,0.97" "full_after=$A/full_helmet.png@0.2,0.03,0.8,0.97"
ls "$OUT"/sheet_*.png
