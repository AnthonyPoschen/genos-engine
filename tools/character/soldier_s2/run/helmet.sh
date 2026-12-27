#!/bin/sh
# helmet.sh: (re)build kit/helmet.json from the dressed document, solidify it and
# import it (dressed.json must be at its pre-helmet state, with the eyewear in: the chin
# strap lifts over the temple arms). Run from genos-debug/s2.
set -e
cargo run -q --release -p genos-character-outfit --bin soldier-s2-helmet -- dressed.json kit/helmet.json
../../target/release/examples/mesh_do kit/helmet.json '[{"command":"select","mode":"face","by":"part","name":"helmet_shell"},{"command":"select_solidify","thickness":0.008},{"command":"select","mode":"face","by":"part","name":"chin_strap"},{"command":"select_solidify","thickness":0.002},{"command":"select","mode":"face","by":"part","name":"chin_buckle"},{"command":"select_solidify","thickness":0.004},{"command":"select","mode":"face","by":"part","name":"chin_cup"},{"command":"select_solidify","thickness":0.003}]' > /dev/null
rm -f kit/helmet.json.history.json
printf '%s\n' '[{"command":"import_document","path":"kit/helmet.json"}]' > steps/06_helmet.json
sh run.sh steps/06_helmet.json
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json body helmet_shell --min 0.012 | head -1
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json hair helmet_shell --min 0.012 | head -1
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json body chin_strap --min 0.0015 | head -1
sh fit.sh 06_helmet chin_strap 0.006 body 0.0010
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json eyewear helmet --min 0.0015 | head -1
