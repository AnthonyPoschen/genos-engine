#!/bin/sh
# kit_seat.sh: place the pouches, hydration carrier and holster, lay the MOLLE
# webbing under them, seat each back face 1.5 mm over its mount, move stray
# back-face vertices onto it, then add the straps and belt loops.
# Run from genos-debug/s2 (dressed.json at its pre-pouch state).
set -e
T=../../tools/character/soldier_s2
python3 -I $T/pouches.py dressed.json kit steps/15_pouches.json --gap 0.0015 | tail -1
sh run.sh steps/15_pouches.json
python3 -I $T/straps.py bands dressed.json kit steps/15_bands.json | tail -1
sh run.sh steps/15_bands.json
python3 -I $T/conform.py dressed.json steps/15_conform.json --gap 0.0018 | tail -1
sh run.sh steps/15_conform.json
for pass in 1 2; do
  python3 -I $T/contact.py dressed.json --only pouch_front_l,pouch_front_c,pouch_front_r,pouch_admin,pouch_side_l,pouch_side_r,pouch_dump,back,holster --fix steps/15_seat_fix_$pass.json | tail -1 || true
  sh run.sh steps/15_seat_fix_$pass.json
done
python3 -I $T/straps.py straps dressed.json kit steps/15_straps.json
sh run.sh steps/15_straps.json
