#!/bin/sh
# finish_tail.sh: the chin strap and hair rim passes, a last seat of every mounted item (the
# later pushes move kit), then the body regions, ear_tuck and option effects, the budget,
# the layer check and the contact gate. Run from genos-debug/s2.
set -e
sh fit.sh 17_strap chin_strap 0.006 body 0.0010
cargo run -q --release -p genos-character-outfit --bin soldier-s2-kit -- hair_rim dressed.json steps/18_hair_rim.json
sh run.sh steps/18_hair_rim.json
sh fit.sh 18_hair hair 0.01 body 0.0015
cargo run -q --release -p genos-character-outfit --bin soldier-s2-contact -- dressed.json --only pouch_front_l,pouch_front_c,pouch_front_r,pouch_admin,pouch_side_l,pouch_side_r,pouch_dump,back,holster,nvg_shroud,rail_l,rail_r,counterweight --fix steps/18_seat_fix.json | tail -1 || true
sh run.sh steps/18_seat_fix.json
# where a mount's edge or step pokes through a seated item, push only those item
# vertices out (6 mm falloff; 15 mm lifted the pouches off again: contact 9 of 23)
for pair in "armour pouch_side_l" "armour pouch_side_r" "armour back" "armour pouch_front_c" "armour pouch_front_l" "armour pouch_front_r" "belt pouch_dump 0.010" "armour pouch_dump" "trousers holster" "trousers strap_holster 0.004" "coat holster" "belt holster" "hair eyewear" "body hair"; do
  set -- $pair
  sh fit.sh "18_unpoke_$1_$2" "$2" "${3:-0.006}" "$1" 0.0003 | tail -1
done
# a side panel corner under a side pouch: the panel is kit, so it gives way (push_inside moves the inner layer)
../../target/release/examples/mesh_do dressed.json '[{"command":"push_inside","inner":"side_panel_l","outer":"pouch_side_l","gap":0.004,"reach":0.02},{"command":"push_inside","inner":"side_panel_r","outer":"pouch_side_r","gap":0.004,"reach":0.02}]' | tail -c 200
echo
# the carrier's side (rim curl under the arm) back into its window, then the
# side panels and side pouches onto it; twice (one pass left the carrier 14 mm
# off the coat under the arm on head template v2)
for pass in 1 2; do
  cargo run -q --release -p genos-character-outfit --bin soldier-s2-contact -- dressed.json --only armour --fix steps/18_cummerbund_$pass.json | tail -1 || true
  sh run.sh steps/18_cummerbund_$pass.json
  cargo run -q --release -p genos-character-outfit --bin soldier-s2-contact -- dressed.json --only side_panel_l,side_panel_r --fix steps/18_panels_$pass.json | tail -1 || true
  sh run.sh steps/18_panels_$pass.json
  cargo run -q --release -p genos-character-outfit --bin soldier-s2-contact -- dressed.json --only pouch_side_l,pouch_side_r --fix steps/18_side_pouches_$pass.json | tail -1 || true
  sh run.sh steps/18_side_pouches_$pass.json
done
cargo run -q --release -p genos-character-outfit --bin soldier-s2-regions -- dressed.json steps/19_regions.json
sh run.sh steps/19_regions.json
cargo run -q --release -p genos-character-outfit --bin soldier-s2-budget -- dressed.json
../../target/release/examples/mesh_do dressed.json '{"command":"layer_check","poses":"rest","summary":true}' --no-save 2>&1 | grep -o '{"ok".*'
cargo run -q --release -p genos-character-outfit --bin soldier-s2-contact -- dressed.json --json contact.json || true
