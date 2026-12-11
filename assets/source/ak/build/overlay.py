"""overlay.py DOC OUT_PREFIX [--photo FILE --landmarks FILE]: render DOC from the
right in the primary photograph's frame (references/landmarks.json: px_per_mm
and the origin pixel), then write OUT_PREFIX_overlay.png (768 px wide): the
photograph in grey with the model's silhouette edge in red, and the
silhouette IoU against the photograph's dark pixels (the background is light).
"""
import json
import os
import subprocess
import sys

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage

doc, prefix = sys.argv[1], sys.argv[2]
here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "../../../.."))
lm = json.load(open(os.path.join(here, "../references/landmarks.json")))
photo_path = os.path.join(here, "..", lm["photo"])
photo = Image.open(photo_path).convert("L")
W, H = photo.size
ppm = lm["px_per_mm"] * 1000.0
ox, oy = lm["origin_px"]
cz = (W / 2.0 - ox) / ppm
cy = (oy - H / 2.0) / ppm
extent = (W / 2.0) / ppm
png = prefix + "_render.png"
cmd = {"command": "render_view", "yaw": -90, "pitch": 0, "center": [0, cy, cz], "extent": extent, "size": W, "png": png}
if len(sys.argv) > 3 and sys.argv[3].startswith("{"):
    cmd.update(json.loads(sys.argv[3]))
subprocess.run([os.path.join(root, "target/release/examples/mesh_do"), doc, json.dumps(cmd), "--no-save"], check=True, stdout=subprocess.DEVNULL)
rim = Image.open(png).convert("RGB")
if rim.width != W:
    rim = rim.resize((W, round(rim.height * W / rim.width)), Image.NEAREST)
r = np.asarray(rim).astype(int)
top = (r.shape[0] - H) // 2
r = r[top:top + H]
bg = r[0, 0]
model = np.abs(r - bg).sum(axis=2) > 30
ph = np.asarray(photo).astype(int)
dark = ndimage.binary_opening(ph < 150, iterations=1)
dark = ndimage.binary_fill_holes(dark) if "--fill" in sys.argv else dark
inter = (model & dark).sum()
union = (model | dark).sum()
iou = inter / max(union, 1)
edge = model ^ ndimage.binary_erosion(model, iterations=2)
out = np.stack([ph * 0.8] * 3, axis=2)
out[edge] = [255, 30, 30]
img = Image.fromarray(out.clip(0, 255).astype(np.uint8))
img = img.resize((768, int(H * 768 / W)), Image.LANCZOS)
ImageDraw.Draw(img).text((6, 4), "IoU %.3f (photo dark < 150)" % iou, fill=(255, 255, 0))
img.save(prefix + "_overlay.png")
print("iou %.3f" % iou, prefix + "_overlay.png")
