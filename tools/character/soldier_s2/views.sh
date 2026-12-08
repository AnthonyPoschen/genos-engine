#!/bin/sh
# views.sh DOC PART OUT.png [CENTER_Y EXTENT]: front, 3/4, side and back of one part
# (and the whole dressed figure when PART is "all"), side by side.
# Run from genos-debug/s2.
set -e
cy=${4:-0.9}
ex=${5:-1.0}
if [ "$2" = all ]; then sel=''; else sel="\"part\":\"$2\","; fi
../../target/release/examples/mesh_do "$1" "[{\"command\":\"render_view\",$sel\"yaw\":0,\"size\":700,\"center\":[0,$cy,0.03],\"extent\":$ex,\"png\":\"v_0.png\"},{\"command\":\"render_view\",$sel\"yaw\":35,\"size\":700,\"center\":[0,$cy,0.03],\"extent\":$ex,\"png\":\"v_1.png\"},{\"command\":\"render_view\",$sel\"yaw\":90,\"size\":700,\"center\":[0,$cy,0.03],\"extent\":$ex,\"png\":\"v_2.png\"},{\"command\":\"render_view\",$sel\"yaw\":180,\"size\":700,\"center\":[0,$cy,0.03],\"extent\":$ex,\"png\":\"v_3.png\"}]" --no-save > /dev/null
python3 -I -c "
import sys
from PIL import Image
ims=[Image.open(f'v_{i}.png').convert('RGB').resize((450,450)) for i in range(4)]
W=Image.new('RGB',(1800,450))
for i,im in enumerate(ims): W.paste(im,(i*450,0))
W.save(sys.argv[1])" "$3"
