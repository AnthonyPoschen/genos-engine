#!/bin/sh
# run.sh STEP.json: run a step list of any length through do.sh in chunks of 1000.
set -e
python3 -I -c "
import json,sys
c=json.load(open(sys.argv[1]))
for k in range(0,len(c),1000): json.dump(c[k:k+1000],open(sys.argv[1][:-5]+'_c%d.json'%(k//1000),'w'))" "$1"
for c in "${1%.json}"_c*.json; do [ -f "$c" ] || continue; TAIL=1 sh do.sh "$c" > /dev/null; rm "$c"; done
