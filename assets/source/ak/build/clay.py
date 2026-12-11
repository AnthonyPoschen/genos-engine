"""clay.py DOC OUT.png [VIEWS_JSON]: clay renders (render_view, hard edges
40 degrees) of DOC from several views in one labelled sheet, 768 px wide.
VIEWS_JSON is a list of [label, yaw, pitch, [x, y, z] centre (m), extent (m)].
"""
import json
import os
import subprocess
import sys

from PIL import Image, ImageDraw

doc, out = sys.argv[1], sys.argv[2]
here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "../../../.."))
VIEWS = [["right", -90, 0, [0, -0.06, 0.2], 0.47], ["left", 90, 0, [0, -0.06, 0.2], 0.47],
         ["front 3/4 right, above", -50, 20, [0, -0.04, 0.2], 0.5], ["rear 3/4 left, above", 130, 25, [0, -0.04, 0.2], 0.5],
         ["receiver right", -90, 5, [0, -0.01, 0.16], 0.12], ["muzzle 3/4", -40, 15, [0, 0.01, 0.61], 0.06],
         ["magazine", -70, 0, [0, -0.1, 0.2], 0.12], ["selector, handle", -60, 25, [-0.016, 0.005, 0.15], 0.08]]
if len(sys.argv) > 3:
    VIEWS = json.loads(sys.argv[3])
tmp = out + ".parts"
os.makedirs(tmp, exist_ok=True)
cells = []
for i, (label, yaw, pitch, centre, extent) in enumerate(VIEWS):
    png = os.path.join(tmp, "%d.png" % i)
    cmd = {"command": "render_view", "yaw": yaw, "pitch": pitch, "center": centre, "extent": extent, "size": 384, "png": png, "hard_edges": 40}
    subprocess.run([os.path.join(root, "target/release/examples/mesh_do"), doc, json.dumps(cmd), "--no-save"], check=True, stdout=subprocess.DEVNULL)
    cells.append((label, Image.open(png).convert("RGB")))
cols = 2
w = 384
h = cells[0][1].height
rows = (len(cells) + cols - 1) // cols
sheet = Image.new("RGB", (cols * w, rows * h), (20, 20, 24))
draw = ImageDraw.Draw(sheet)
for i, (label, im) in enumerate(cells):
    x, y = (i % cols) * w, (i // cols) * h
    sheet.paste(im.resize((w, h)), (x, y))
    draw.text((x + 4, y + 4), label, fill=(255, 220, 80))
sheet.save(out)
print(out)
