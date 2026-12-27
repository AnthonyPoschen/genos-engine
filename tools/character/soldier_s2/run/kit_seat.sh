#!/bin/sh
# kit_seat.sh: place the pouches, hydration carrier and holster, add a loop in
# each item's back where it crosses a step in its mount, seat each back face
# 1.8 mm over its mount, move stray back-face vertices onto it, then add the
# holster's drop and leg strap.
# Run from genos-debug/s2 (dressed.json at its pre-pouch state).
set -e
cargo run -q --release -p genos-character-outfit --bin soldier-s2-pouches -- dressed.json kit steps/15_pouches.json --gap 0.0015 | tail -1
sh run.sh steps/15_pouches.json
cargo run -q --release -p genos-character-outfit --bin soldier-s2-conform -- dressed.json steps/15_refine.json --refine --flat 0.2 | grep -v " 0 of " || true
sh run.sh steps/15_refine.json
cargo run -q --release -p genos-character-outfit --bin soldier-s2-conform -- dressed.json steps/15_conform.json --gap 0.0018 | tail -1
sh run.sh steps/15_conform.json
for pass in 1 2; do
  cargo run -q --release -p genos-character-outfit --bin soldier-s2-contact -- dressed.json --only pouch_front_l,pouch_front_c,pouch_front_r,pouch_admin,pouch_side_l,pouch_side_r,pouch_dump,back,holster --fix steps/15_seat_fix_$pass.json | tail -1 || true
  sh run.sh steps/15_seat_fix_$pass.json
done
cargo run -q --release -p genos-character-outfit --bin soldier-s2-straps -- straps dressed.json kit steps/15_straps.json
sh run.sh steps/15_straps.json
# the leg strap presses the trousers in where they bulge between its edges
../../target/release/examples/mesh_do dressed.json '{"command":"push_inside","inner":"trousers","outer":"strap_holster","gap":0.0008,"reach":0.02}' | tail -c 120
echo
