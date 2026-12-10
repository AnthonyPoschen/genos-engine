"""iou.py DOC OUT_PREFIX: render DOC from the right in the primary
photograph's frame (1.256 px/mm), cut both silhouettes, print the IoU and
write OUT_PREFIX_overlay.png (green: both, red: photo only, blue: model only).

The photograph's background is white: a pixel is the rifle where it is
darker than 200, with specks under 150 px filled; real openings (the trigger guard) stay open."""
import json
import os
import subprocess
import sys

import numpy as np
from PIL import Image
from scipy import ndimage

sys.path.insert(0, os.path.dirname(__file__))
from wkit import Y, Z, PX_PER_M  # noqa: E402

doc, prefix = sys.argv[1], sys.argv[2]
root = os.path.abspath(os.path.join(os.path.dirname(__file__), "../../../.."))
photo_path = os.path.join(root, "assets/source/m4/references/side_m4a1_peo_soldier.jpg")
photo = np.asarray(Image.open(photo_path).convert("L")).astype(int)
H, W = photo.shape
cz, cy = Z(W / 2.0), Y(H / 2.0)
extent = (W / 2.0) / PX_PER_M
png = prefix + "_render.png"
cmd = {"command": "render_view", "yaw": -90, "pitch": 0, "center": [0, cy, cz], "extent": extent, "size": W, "png": png}
subprocess.run([os.path.join(root, "target/release/examples/mesh_do"), doc, json.dumps(cmd), "--no-save"], check=True, stdout=subprocess.DEVNULL)
r = np.asarray(Image.open(png).convert("RGB")).astype(int)
top = (W - H) // 2
r = r[top:top + H]
bg = r[0, 0]
model = np.abs(r - bg).sum(axis=2) > 30
ph = photo < 200
ph = ndimage.binary_opening(ph, iterations=1)
# Fill specks (glints inside the rifle), not real openings such as the
# trigger guard: a hole over 150 px stays open.
holes = ndimage.binary_fill_holes(ph) & ~ph
lab, n = ndimage.label(holes)
sizes = ndimage.sum(holes, lab, range(1, n + 1))
for k, size in enumerate(sizes, start=1):
    if size <= 150:
        ph[lab == k] = True
inter = (ph & model).sum()
union = (ph | model).sum()
filled = ndimage.binary_fill_holes(ph)
fmodel = ndimage.binary_fill_holes(model)
print("IoU %.4f (openings kept; photo %d px, model %d px); IoU %.4f with openings filled in both" % (inter / union, ph.sum(), model.sum(), (filled & fmodel).sum() / (filled | fmodel).sum()))
over = np.zeros((H, W, 3), np.uint8) + 30
over[ph & model] = (90, 200, 90)
over[ph & ~model] = (220, 60, 60)
over[~ph & model] = (60, 110, 230)
Image.fromarray(over).save(prefix + "_overlay.png")
