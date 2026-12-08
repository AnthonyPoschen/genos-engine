#!/bin/sh
# finish_tail.sh: the chin strap and hair rim passes, the eyewear over the
# hair, then the body regions, ear_tuck and option effects, the budget, the
# layer check and the contact gate. Run from genos-debug/s2.
set -e
sh fit.sh 17_strap chin_strap 0.006 body 0.0018
python3 -I ../../tools/character/soldier_s2/kit.py hair_rim dressed.json steps/18_hair_rim.json
sh run.sh steps/18_hair_rim.json
sh fit.sh 18_hair hair 0.01 body 0.0015
sh fit.sh 18_eyewear eyewear 0.01 hair 0.0016
python3 -I ../../tools/character/soldier_s2/regions.py dressed.json steps/19_regions.json
sh run.sh steps/19_regions.json
python3 -I ../../tools/character/soldier_s2/budget.py dressed.json
../../target/release/examples/mesh_do dressed.json '{"command":"layer_check","poses":"rest","summary":true}' --no-save 2>&1 | grep -o '{"ok".*'
python3 -I ../../tools/character/soldier_s2/contact.py dressed.json --json contact.json || true
