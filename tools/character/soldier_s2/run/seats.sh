#!/bin/sh
# seats.sh [MAX]: the mount check for every rigid kit item. Run from genos-debug/s2.
m=${1:-0.006}
G="python3 -I ../../tools/character/layer_gaps.py dressed.json"
$G armour pouch_front_l --seat $m
$G armour pouch_front_c --seat $m
$G armour pouch_front_r --seat $m
$G armour pouch_admin --seat $m
$G armour,coat,belt pouch_side_l --seat $m
$G armour,coat,belt pouch_side_r --seat $m
$G armour,belt,coat pouch_dump --seat $m
$G armour back --seat $m
$G trousers holster --seat $m
