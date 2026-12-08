#!/bin/sh
# kit_place.sh: place the pouches, hydration carrier and holster, seat them on
# their mounts, push them clear where a mount pokes through, set the slots and
# check. Run from genos-debug/s2 (dressed.json at its pre-pouch state).
set -e
python3 -I ../../tools/character/soldier_s2/pouches.py dressed.json kit steps/15_pouches.json --gap 0.003 | tail -1
sh run.sh steps/15_pouches.json
python3 -I ../../tools/character/soldier_s2/conform.py dressed.json steps/15_conform.json --gap 0.005 > /dev/null
sh run.sh steps/15_conform.json
sh seat_fix.sh | grep -v "under 1.5 mm: 0$" || true
sh fit.sh 15_seat2_holster holster 0.03 trousers 0.0015 | tail -1
sh fit.sh 15_seat2_dump pouch_dump 0.03 belt 0.0015 | tail -1
sh fit.sh 15_seat2_back back 0.03 armour 0.0015 | tail -1
python3 -I ../../tools/character/soldier_s2/slots.py steps/16_slots.json
sh run.sh steps/16_slots.json
sh seats.sh 0.010 || true
