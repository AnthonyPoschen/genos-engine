#!/usr/bin/env python3
"""Put a render's outline over a reference figure at the same scale (soldier v2 A3).

Usage (from the repository root):
  python3 -I tools/character/soldier_a3/ref_overlay.py --render PNG --ref PNG --crown ROW --sole ROW --head-col COL
      [--mirror] [--label TEXT] --out PNG

--render    a render on a dark background (render_view or a sheet cell)
--ref       the reference figure (dark lines on white), for example a crop of
            TC 3-22.9 figure 6-5 (low ready) or 6-7 (ready, the aim)
--crown, --sole   the reference figure's crown and sole rows (pixels)
--head-col  the reference head's centre column (pixels)
--mirror    flip the render left to right first (the figure faces the other way)
--label     text drawn at the top
--out       the overlay: the reference with the render's outline in red and
            its body tinted, beside the render at the same scale

The render is scaled so its crown and soles (the lit pixels' top and bottom
rows) land on the reference's, and moved so its head's centre column (the
lit pixels in its top 6 %) lands on --head-col.
"""
import argparse

import numpy as np
from PIL import Image, ImageDraw, ImageFilter


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--render", required=True)
    ap.add_argument("--ref", required=True)
    ap.add_argument("--crown", type=int, required=True)
    ap.add_argument("--sole", type=int, required=True)
    ap.add_argument("--head-col", type=int, required=True)
    ap.add_argument("--mirror", action="store_true")
    ap.add_argument("--label", default="")
    ap.add_argument("--out", required=True)
    args = ap.parse_args()
    ren = Image.open(args.render).convert("RGB")
    if args.mirror:
        ren = ren.transpose(Image.Transpose.FLIP_LEFT_RIGHT)
    r = np.asarray(ren).astype(int)
    bg = r[0, 0]
    mask = np.abs(r - bg).sum(axis=2) > 40
    rows = np.where(mask.any(axis=1))[0]
    top, bottom = rows[0], rows[-1]
    head_rows = mask[top:top + max(2, int((bottom - top) * 0.06))]
    cols = np.where(head_rows.any(axis=0))[0]
    head_c = (cols[0] + cols[-1]) / 2
    scale = (args.sole - args.crown) / max(bottom - top, 1)
    ref = Image.open(args.ref).convert("RGB")
    m = Image.fromarray((mask * 255).astype(np.uint8)).resize((max(1, int(mask.shape[1] * scale)), max(1, int(mask.shape[0] * scale))))
    ren_s = ren.resize(m.size)
    ox = int(round(args.head_col - head_c * scale))
    oy = int(round(args.crown - top * scale))
    canvas = Image.new("L", ref.size, 0)
    canvas.paste(m, (ox, oy))
    edge = canvas.filter(ImageFilter.FIND_EDGES).point(lambda v: 255 if v > 60 else 0)
    out = ref.copy()
    tint = Image.new("RGB", ref.size, (255, 120, 120))
    out = Image.composite(Image.blend(out, tint, 0.35), out, canvas)
    out.paste((220, 0, 0), mask=edge)
    side = Image.new("RGB", ref.size, (30, 30, 36))
    side.paste(ren_s, (ox, oy))
    sheet = Image.new("RGB", (ref.width * 2, ref.height + 16), (255, 255, 255))
    sheet.paste(out, (0, 16))
    sheet.paste(side, (ref.width, 16))
    ImageDraw.Draw(sheet).text((4, 2), args.label, fill=(0, 0, 0))
    sheet.thumbnail((768, 768))
    sheet.save(args.out)
    print(args.out)


if __name__ == "__main__":
    main()
