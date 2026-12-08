#!/bin/sh
# replay_armour.sh: rebuild everything from the armour on (dressed.json at its pre-armour state).
set -e
RADIUS=0.05 sh part.sh 08 armour coat 0.008
python3 -I ../../tools/character/soldier_s2/kit.py armour_parts dressed.json steps/09_armour_parts.json
sh run.sh steps/09_armour_parts.json
sh fit.sh 09_armour armour 0.03 coat 0.008
sh part.sh 10 belt coat 0.002
python3 -I ../../tools/character/layer_gaps.py dressed.json belt armour --min 0.002 | head -1
sh part.sh 11 knee_pads trousers 0.003
python3 -I ../../tools/character/soldier_s2/kit.py budget_fill dressed.json steps/12_cargo_pockets.json
sh run.sh steps/12_cargo_pockets.json
python3 -I ../../tools/character/soldier_s2/patches.py dressed.json kit steps/13_patches.json
sh run.sh steps/13_patches.json
sh fit.sh 14_armour armour 0.03 coat 0.008
sh fit.sh 14_trousers trousers 0.01 body 0.007
sh fit.sh 14_knee knee_pads 0.02 trousers 0.003
python3 -I ../../tools/character/soldier_s2/pouches.py dressed.json kit steps/15_pouches.json --gap 0.0042
sh run.sh steps/15_pouches.json
python3 -I ../../tools/character/soldier_s2/conform.py dressed.json steps/15_conform.json
sh run.sh steps/15_conform.json
sh seats.sh 0.006 || true
python3 -I ../../tools/character/soldier_s2/slots.py steps/16_slots.json
sh run.sh steps/16_slots.json
python3 -I ../../tools/character/soldier_s2/budget.py dressed.json
../../target/release/examples/mesh_do dressed.json '{"command":"layer_check","poses":"rest","summary":true}' --no-save 2>&1 | grep -o '{"ok".*'
