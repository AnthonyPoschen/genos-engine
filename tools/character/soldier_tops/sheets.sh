#!/bin/sh
# The soldier tops review sheets (each at most 768 px wide).
# Usage (from the repository root): tools/character/soldier_tops/sheets.sh DOC.gmesh OUT_PREFIX
#   OUT_PREFIX_combos.png   the 8 combinations, front and side
#   OUT_PREFIX_sleeves.png  sleeve width against the arm, each top
#   OUT_PREFIX_bare.png     the vest on the bare torso (gear tightened)
#   OUT_PREFIX_poses.png    animator poses per combination
set -e
DOC=$1
P=$2
S="cargo run -q --release -p genos-character-outfit --bin soldier-tops-sheet --"
# The group overlay is drawn without depth: colour only views where the top is outermost.
G="--groups tshirt,combat_shirt,blouse"
F="0,1.15,0.05|0.75"
$S "$DOC" "${P}_combos.png" \
	"none / vest|top=none|rest|15|$F" "tshirt / vest|top=tshirt|rest|15|$F" "combat / vest|top=combat_shirt|rest|15|$F" "blouse / vest|top=blouse|rest|15|$F" \
	"none / vest|top=none|rest|90|$F" "tshirt / vest|top=tshirt|rest|90|$F" "combat / vest|top=combat_shirt|rest|90|$F" "blouse / vest|top=blouse|rest|90|$F" \
	"none / no vest|top=none+armour=none|rest|15|$F" "tshirt / no vest|top=tshirt+armour=none|rest|15|$F" "combat / no vest|top=combat_shirt+armour=none|rest|15|$F" "blouse / no vest|top=blouse+armour=none|rest|15|$F" \
	"none / no vest|top=none+armour=none|rest|90|$F" "tshirt / no vest|top=tshirt+armour=none|rest|90|$F" "combat / no vest|top=combat_shirt+armour=none|rest|90|$F" "blouse / no vest|top=blouse+armour=none|rest|90|$F"
A="0.33,1.25,0.08|0.32"
$S "$DOC" "${P}_sleeves.png" $G \
	"none arm|top=none+armour=none|rest|0|$A" "tshirt arm|top=tshirt+armour=none|rest|0|$A" "combat arm|top=combat_shirt+armour=none|rest|0|$A" "blouse arm|top=blouse+armour=none|rest|0|$A" \
	"none arm top|top=none+armour=none|rest|0|$A|70" "tshirt arm top|top=tshirt+armour=none|rest|0|$A|70" "combat arm top|top=combat_shirt+armour=none|rest|0|$A|70" "blouse arm top|top=blouse+armour=none|rest|0|$A|70"
B="0,1.25,0.0|0.45"
$S "$DOC" "${P}_bare.png" \
	"bare vest front|top=none|rest|10|$B" "bare vest side|top=none|rest|90|$B" "bare vest back|top=none|rest|180|$B" "bare vest 3/4|top=none|rest|45|$B|20" \
	"combat vest front|top=combat_shirt|rest|10|$B" "combat vest side|top=combat_shirt|rest|90|$B" "combat vest back|top=combat_shirt|rest|180|$B" "combat vest 3/4|top=combat_shirt|rest|45|$B|20"
F2="0,1.0,0.05|1.0"
$S "$DOC" "${P}_poses.png" \
	"none carry walk|top=none|carry_walk@041|30|$F2" "tshirt aim|top=tshirt|aim_grid@006|30|$F2" "combat reload|top=combat_shirt|reload@010|30|$F2" "blouse crouch|top=blouse|carry_crouch_walk@024|30|$F2" \
	"none nv aim|top=none+armour=none|aim_grid@006|30|$F2" "tshirt nv walk|top=tshirt+armour=none|carry_walk@041|30|$F2" "combat nv raise|top=combat_shirt+armour=none|pose_shoulder_raise|30|$F2" "blouse nv elbow|top=blouse+armour=none|pose_elbow_120|30|$F2"
