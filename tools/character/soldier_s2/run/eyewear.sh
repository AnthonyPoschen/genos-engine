#!/bin/sh
# eyewear.sh: (re)build kit/eyewear.json from the dressed document, solidify it and
# import it (dressed.json must be at its pre-eyewear state; it goes in before the helmet). Run from genos-debug/s2.
set -e
cargo run -q --release -p genos-character-outfit --bin soldier-s2-eyewear -- dressed.json kit/eyewear.json
../../target/release/examples/mesh_do kit/eyewear.json '[{"command":"select","mode":"face","by":"part","name":"eyewear_lens"},{"command":"select_solidify","thickness":0.0025},{"command":"select","mode":"face","by":"part","name":"nose_pads"},{"command":"select_solidify","thickness":0.002},{"command":"select","mode":"face","by":"part","name":"temple_l"},{"command":"select_solidify","thickness":0.002},{"command":"select","mode":"face","by":"part","name":"temple_r"},{"command":"select_solidify","thickness":0.002}]' > /dev/null
rm -f kit/eyewear.json.history.json
printf '%s\n' '[{"command":"import_document","path":"kit/eyewear.json"}]' > steps/07_eyewear.json
sh run.sh steps/07_eyewear.json
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json body eyewear --min 0.006 | head -1
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json body eyewear_lens --min 0.006 | head -1
cargo run -q --release -p genos-character --bin layer-gaps -- dressed.json hair eyewear --min 0.0015 | head -1
