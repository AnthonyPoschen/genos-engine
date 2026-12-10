#!/bin/sh
# Copy tools/character/soldier_s2/run/ into genos-debug/s2/ and run there; it needs genos-debug/s1/body_cage.json (the S1 body, saved as JSON).
# build.sh: the whole S2 dressing from the S1 body. Run from genos-debug/s2.
set -e
rm -rf snaps steps
mkdir -p steps kit
python3 -I -c "
import json
d=json.load(open('../s1/body_cage.json')); d['key']='5e2a7c41d09b3f68'; json.dump(d,open('dressed.json','w'))"
sh part.sh 01 trousers body 0.007
sh ease.sh 01 trousers
sh fit.sh 01_trousers_eased trousers 0.02 body 0.007
sh part.sh 02 boots body 0.010 trousers 0.004
sh ease.sh 02 boots
sh fit.sh 02_boots_eased boots 0.02 body 0.010 trousers 0.004
FINISH=0.08 RADIUS=0.09 sh part.sh 03 coat body 0.012 trousers 0.006
SMOOTH=0.09 sh ease.sh 03 coat
python3 -I ../../tools/character/soldier_s2/kit.py coat_rim dressed.json steps/03_coat_rim.json
sh run.sh steps/03_coat_rim.json
sh fit.sh 03_coat_eased coat 0.09 body 0.012 trousers 0.006
python3 -I ../../tools/character/soldier_s2/coat_tuck.py dressed.json steps/03_coat_tuck.json
sh run.sh steps/03_coat_tuck.json
sh fit.sh 03_coat_tucked coat 0.02 body 0.012 trousers 0.006
python3 -I ../../tools/character/soldier_s2/kit.py gloves dressed.json steps/04_gloves.json
sh run.sh steps/04_gloves.json
python3 -I ../../tools/character/soldier_s2/glove_fit.py dressed.json steps/04_gloves_fit.json --offset 0.0042 --floor 0.0015 --passes 25 | tail -1
sh run.sh steps/04_gloves_fit.json
python3 -I ../../tools/character/layer_gaps.py dressed.json body gloves --min 0.0025 | head -1
sh part.sh 05 hair body 0.0015
sh eyewear.sh
sh helmet.sh
sh fit.sh 06_helmet_b chin_strap 0.008 body 0.0010
sh replay_armour.sh
sh finish_tail.sh
