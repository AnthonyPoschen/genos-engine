"""ear_views.py DOC OUTDIR LABEL: render the template's ear views with mesh_do and write one 768 px contact sheet.

Build the renderer first: cargo build --release -p genos-meshkernel --example mesh_do.

Rows: (1) ear close-up at ear height: side straight clay, side curvature, side flat;
(2) close-up 3/4 front, 3/4 back, back (clay); (3) head side, head 3/4 back curvature, head back.
"""
import json
import os
import subprocess
import sys
from PIL import Image, ImageDraw

W = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..")
doc, out, label = sys.argv[1], sys.argv[2], sys.argv[3]
ear_c = [0.07, 0.122, -0.03]
head_c = [0.0, 0.135, 0.0]
views = [
    ("side", dict(yaw=90, center=ear_c, extent=0.045)),
    ("side_curv", dict(yaw=90, center=ear_c, extent=0.045, shading="curvature")),
    ("side_flat", dict(yaw=90, center=ear_c, extent=0.045, hard_edges=1)),
    ("q_front", dict(yaw=40, center=ear_c, extent=0.05)),
    ("q_back", dict(yaw=140, center=ear_c, extent=0.05)),
    ("back", dict(yaw=180, center=[0.05, 0.122, -0.03], extent=0.05)),
    ("head_side", dict(yaw=90, center=head_c, extent=0.14)),
    ("head_qback", dict(yaw=135, center=head_c, extent=0.14, shading="curvature")),
    ("head_back", dict(yaw=180, center=head_c, extent=0.14)),
]
cmds = []
for name, opt in views:
    c = {"command": "render_view", "part": "head", "size": 256, "png": f"{out}/{name}.png"}
    c.update(opt)
    cmds.append(c)
r = subprocess.run([f"{W}/target/release/examples/mesh_do", doc, json.dumps(cmds), "--no-save"], capture_output=True, text=True)
if r.returncode:
    print(r.stdout[-2000:], r.stderr[-2000:])
    sys.exit(1)
im = Image.new("RGB", (768, 768), (20, 20, 20))
d = ImageDraw.Draw(im)
for k, (n, _) in enumerate(views):
    tile = Image.open(f"{out}/{n}.png").convert("RGB").resize((256, 256))
    x, y = (k % 3) * 256, (k // 3) * 256
    im.paste(tile, (x, y))
    d.text((x + 4, y + 4), f"{label} {n}", fill=(255, 220, 0))
im.save(f"{out}/ear_sheet.png")
print(f"{out}/ear_sheet.png")
