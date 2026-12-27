#!/bin/sh
# fit.sh TAG OUTER RADIUS INNER MIN [INNER MIN ...]: push OUTER out to MIN over each
# INNER (up to 4 passes each), with a push falloff of RADIUS. Run from genos-debug/s2.
set -e
tag=$1; outer=$2; radius=$3
shift 3
while [ $# -ge 2 ]; do
  for pass in 1 2 3 4; do
    f="steps/${tag}_fix_$1_$pass.json"
    cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json "$1" "$outer" --min "$2" --radius "$radius" --fix "$f" | head -1
    if [ "$(cat "$f")" = "[]" ]; then rm "$f"; break; fi
    sh run.sh "$f"
  done
  cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json "$1" "$outer" --min "$2" | head -1
  shift 2
done
