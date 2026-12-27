#!/bin/sh
# run.sh STEP.json: run a step list of any length through do.sh in chunks of 1000.
set -e
cargo run -q --release -p genos-character-outfit --bin soldier-s2-work -- chunk "$1"
for c in "${1%.json}"_c*.json; do [ -f "$c" ] || continue; TAIL=1 sh do.sh "$c" > /dev/null; rm "$c"; done
