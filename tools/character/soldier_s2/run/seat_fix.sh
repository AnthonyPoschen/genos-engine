#!/bin/sh
# seat_fix.sh: a second conform pass, then push each item clear where its mount pokes through. Run from genos-debug/s2.
set -e
for pair in "armour pouch_front_l" "armour pouch_front_c" "armour pouch_front_r" "armour pouch_admin" "armour pouch_side_l" "coat pouch_side_l" "armour pouch_side_r" "coat pouch_side_r" "armour pouch_dump" "belt pouch_dump" "coat pouch_dump" "trousers pouch_dump" "armour back" "trousers holster"; do
  set -- $pair
  sh fit.sh "15_seat_$1_$2" "$2" 0.015 "$1" 0.0015 | tail -1
done
