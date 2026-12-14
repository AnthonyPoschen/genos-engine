#!/bin/sh
# The soldier's slot-combination gate: top x vest (the vest's pouches and the
# hydration carrier come off with it), contact of the carrier and the belt on
# what is under them, the shoulder pocket.
# Usage (from the repository root, after
# `cargo build --release -p genos-character-debug`):
#   sh tools/character/soldier_tops/gate.sh DOC.gmesh OUT_DIR [rest|clips|all] [TOPS]
# TOPS: the top options to try (default none,tshirt,combat_shirt,blouse).
# Run one combination set at a time. A failing set returns status 1.
set -e
DOC=$1
OUT=$2
POSES=${3:-clips}
TOPS=${4:-none,tshirt,combat_shirt,blouse}
POUCHES=pouch_front_l,pouch_front_c,pouch_front_r,pouch_admin,pouch_side_l,pouch_side_r,back
systemd-run --user --wait -q -P -p MemoryMax=8G --working-directory="$PWD" -- \
	target/release/genos-character-gate --gate --doc "$DOC" \
	--slot "top=$TOPS" --slot armour=msv,none \
	--follow armour:$POUCHES \
	--contact armour:tshirt,combat_shirt,blouse,belt,trousers,body \
	--contact belt:tshirt,combat_shirt,blouse,trousers,body \
	--except plate_front,plate_back,carrier_front,carrier_back,$POUCHES,pouch_dump \
	--poses "$POSES" --out "$OUT"
