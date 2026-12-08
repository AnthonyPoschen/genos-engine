#!/bin/sh
# ease.sh N PART: give a cloth part its ease (ease.py), smooth it, and step it. Run from genos-debug/s2.
set -e
n=$1; part=$2
python3 -I ../../tools/character/soldier_s2/ease.py dressed.json "$part" "steps/${n}_ease_${part}.json"
sh run.sh "steps/${n}_ease_${part}.json"
printf '[{"command":"select","mode":"face","by":"part","name":"%s"},{"command":"select_smooth","mode":"taubin","scale":%s,"fade":0.01}]\n' "$part" "${SMOOTH:-0.05}" > "steps/${n}_ease_${part}_smooth.json"
sh run.sh "steps/${n}_ease_${part}_smooth.json"
