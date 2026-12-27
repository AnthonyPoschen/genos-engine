#!/bin/sh
# part.sh N PART INNER MIN [INNER2 MIN2 ...]: build one cage from soldier-s2-kit, optionally
# finish it (FINISH=wavelength), then push it out to the clearance over each INNER
# with a falloff of RADIUS (default 0.02). Run from genos-debug/s2.
set -e
n=$1; part=$2
cargo run -q --release -p genos-character-outfit --bin soldier-s2-kit -- "$part" dressed.json "steps/${n}_${part}.json"
sh run.sh "steps/${n}_${part}.json"
if [ -n "$FINISH" ]; then
  cargo run -q --release -p genos-character-outfit --bin soldier-s2-kit -- "$part" dressed.json "steps/${n}_${part}_finish.json" --finish "$FINISH"
  sh run.sh "steps/${n}_${part}_finish.json"
fi
shift 2
sh fit.sh "${n}_${part}" "$part" "${RADIUS:-0.02}" "$@"
