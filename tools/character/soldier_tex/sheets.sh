#!/bin/sh
# The texture pass review sheets (each at most 768 px wide), from lit
# renders through the editor's GPU viewer (render.sh, views.txt).
#
# Usage (from the repository root):
#   sh tools/character/soldier_tex/sheets.sh BEFORE.gmesh AFTER.gmesh OUT_DIR [TUNED.gmesh]
#
#   OUT_DIR/sheet_full.png        front, 3/4, side, back: before over after
#   OUT_DIR/sheet_close.png       face, low side face, chest, glove, boots: before | after
#   OUT_DIR/sheet_tops.png        bare face, blouse, T-shirt (after)
#   OUT_DIR/sheet_params.png      chest: default recipes | TUNED (a tint and wear change)
# BEFORE is the untextured document; TUNED is the same document baked with
# other recipe parameters (run.sh --param).
set -e
BEFORE=$1
AFTER=$2
OUT=$3
TUNED=${4:-}
T=tools/character/soldier_tex
S="cargo run -q --release -p genos-character-outfit --bin soldier-tex-sheet --"
sh $T/render.sh "$BEFORE" $T/views.txt "$OUT/before"
sh $T/render.sh "$AFTER" $T/views.txt "$OUT/after"
B=$OUT/before
A=$OUT/after
C="@0.08,0.12,0.92,0.97"
$S "$OUT/sheet_full.png" --cols 4 --title "Soldier, lit (GPU viewer, lavapipe): top untextured, bottom textured" \
	"before_front=$B/full_front.png$C" "before_3/4=$B/full_34.png$C" "before_side=$B/full_side.png$C" "before_back=$B/full_back.png$C" \
	"after_front=$A/full_front.png$C" "after_3/4=$A/full_34.png$C" "after_side=$A/full_side.png$C" "after_back=$A/full_back.png$C"
K="@0,0.05,1,0.95"
$S "$OUT/sheet_close.png" --cols 4 --title "Close-ups at about 30 cm: before | after" \
	"face_before=$B/face.png$K" "face_after=$A/face.png$K" "face_side_before=$B/face_low_side.png$K" "face_side_after=$A/face_low_side.png$K" \
	"chest_before=$B/chest.png$K" "chest_after=$A/chest.png$K" "glove_before=$B/glove.png$K" "glove_after=$A/glove.png$K" \
	"boots_before=$B/boots.png$K" "boots_after=$A/boots.png$K"
$S "$OUT/sheet_tops.png" --cols 3 --title "Textured: face without helmet and eyewear, blouse, T-shirt" \
	"face_bare=$A/face_bare.png$K" "blouse=$A/blouse.png$K" "tshirt=$A/tshirt.png$K"
if [ -n "$TUNED" ]; then
	grep -P "^(chest|full_34)\t" $T/views.txt >"$OUT/views_tuned.txt"
	sh $T/render.sh "$TUNED" "$OUT/views_tuned.txt" "$OUT/tuned"
	$S "$OUT/sheet_params.png" --cols 4 --title "Recipe parameters still tune the maps: default | tuned (run.sh --param ...)" \
		"default=$A/full_34.png$C" "tuned=$OUT/tuned/full_34.png$C" "default_chest=$A/chest.png$K" "tuned_chest=$OUT/tuned/chest.png$K"
fi
ls "$OUT"/sheet_*.png
