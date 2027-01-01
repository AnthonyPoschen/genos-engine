#!/bin/sh
# replay_armour.sh: rebuild everything from the armour on (dressed.json at its pre-armour state).
set -e
RADIUS=0.02 sh part.sh 08 armour coat 0.008
cargo run -q --release -p genos-character-outfit --bin soldier-s2-kit -- armour_parts dressed.json steps/09_armour_parts.json
sh run.sh steps/09_armour_parts.json
sh fit.sh 09_armour armour 0.02 coat 0.008
sh part.sh 10 belt coat 0.002
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json belt armour --min 0.002 | head -1
sh part.sh 11 knee_pads trousers 0.003
cargo run -q --release -p genos-character-outfit --bin soldier-s2-kit -- budget_fill dressed.json steps/12_cargo_pockets.json
sh run.sh steps/12_cargo_pockets.json
cargo run -q --release -p genos-character-outfit --bin soldier-s2-patches -- dressed.json kit steps/13_patches.json
sh run.sh steps/13_patches.json
sh fit.sh 14_armour armour 0.02 coat 0.008
sh fit.sh 14_trousers trousers 0.01 body 0.007
sh fit.sh 14_knee knee_pads 0.02 trousers 0.003
sh kit_seat.sh
cargo run -q --release -p genos-character-outfit --bin soldier-s2-slots -- steps/16_slots.json
sh run.sh steps/16_slots.json
