"""plate_overlay.py: put a render_view picture of a body over a reference plate at the same scale.

The render must come from `render_view` with a known `center` (only its y is used; x is 0 for
front and back, z for the side) and `extent`. The plate is scaled by the figure's crown and sole
rows, so the mesh height maps onto the drawn height. The output shows the plate with the mesh
outline in red and its fill tinted, and beside it the plate and the render at the same scale.
"""
import argparse

import numpy as np
from PIL import Image, ImageFilter

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("--render", required=True, help="render_view PNG (square)")
parser.add_argument("--center-y", type=float, required=True, help="render_view center y (m)")
parser.add_argument("--center-h", type=float, default=0.0, help="render_view center on the image's horizontal axis (m)")
parser.add_argument("--extent", type=float, required=True, help="render_view extent (m): half the image height")
parser.add_argument("--height", type=float, default=1.78, help="mesh height from floor to crown (m), default 1.78")
parser.add_argument("--plate", required=True, help="reference plate image")
parser.add_argument("--crown-row", type=int, required=True, help="plate row of the crown (pixels)")
parser.add_argument("--sole-row", type=int, required=True, help="plate row of the soles (pixels)")
parser.add_argument("--centre-col", type=int, required=True, help="plate column of the mesh's horizontal 0 (pixels)")
parser.add_argument("--mirror", action="store_true", help="flip the render left to right first")
parser.add_argument("--out", required=True, help="output PNG")
args = parser.parse_args()

render = Image.open(args.render).convert("RGB")
if args.mirror:
    render = render.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
r = np.asarray(render).astype(int)
size = r.shape[0]
s_r = size / (2.0 * args.extent)
s_p = (args.sole_row - args.crown_row) / args.height
scale = s_p / s_r
plate = Image.open(args.plate).convert("RGB")
# Render row 0 is world y = center_y + extent; plate row of world y is sole - y * s_p.
top = args.sole_row - (args.center_y + args.extent) * s_p
left = args.centre_col - (size / 2.0 + args.center_h * s_r) * scale
new = int(round(size * scale))
scaled = render.resize((new, new), Image.Resampling.LANCZOS)
sa = np.asarray(scaled).astype(int)
bg = r[0, 0]
mask = np.abs(sa - bg).sum(2) > 30
canvas = np.asarray(plate).astype(float).copy()
ox, oy = int(round(left)), int(round(top))
h, w = canvas.shape[:2]
ys, xs = np.nonzero(mask)
keep = (ys + oy >= 0) & (ys + oy < h) & (xs + ox >= 0) & (xs + ox < w)
ys, xs = ys[keep], xs[keep]
canvas[ys + oy, xs + ox] = canvas[ys + oy, xs + ox] * 0.7 + np.array([0, 160, 200]) * 0.3
m_img = Image.fromarray((mask * 255).astype(np.uint8))
edge = np.asarray(m_img.filter(ImageFilter.FIND_EDGES)) > 0
ey, ex = np.nonzero(edge)
keep = (ey + oy >= 0) & (ey + oy < h) & (ex + ox >= 0) & (ex + ox < w)
for dy in (0, 1):
    for dx in (0, 1):
        yy = np.clip(ey[keep] + oy + dy, 0, h - 1)
        xx = np.clip(ex[keep] + ox + dx, 0, w - 1)
        canvas[yy, xx] = [230, 20, 20]
over = Image.fromarray(canvas.clip(0, 255).astype(np.uint8))
# Crop to the figure, then put the plate and the render side by side.
y0 = max(0, args.crown_row - 80)
y1 = min(h, args.sole_row + 60)
half = int(0.55 * (args.sole_row - args.crown_row))
x0 = max(0, args.centre_col - half)
x1 = min(w, args.centre_col + half)
over = over.crop((x0, y0, x1, y1))
side = Image.new("RGB", (new, new), tuple(int(v) for v in bg))
side.paste(scaled, (0, 0))
side_canvas = Image.new("RGB", (w, h), tuple(int(v) for v in bg))
side_canvas.paste(scaled, (ox, oy))
side_crop = side_canvas.crop((x0, y0, x1, y1))
plate_crop = plate.crop((x0, y0, x1, y1))
out = Image.new("RGB", (3 * (x1 - x0), y1 - y0))
out.paste(plate_crop, (0, 0))
out.paste(over, (x1 - x0, 0))
out.paste(side_crop, (2 * (x1 - x0), 0))
out.thumbnail((2400, 1400))
out.save(args.out)
print(f"scale {scale:.3f} plate px/m {s_p:.1f} offset ({ox}, {oy}) -> {args.out}")
