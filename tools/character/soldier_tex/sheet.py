#!/usr/bin/env python3
"""Put images in one labelled contact sheet, at most --width pixels wide.

Usage: sheet.py OUT.png --cols N [--width 768] [--title TEXT] LABEL=PATH [LABEL=PATH ...]
An optional crop is PATH@x0,y0,x1,y1 (fractions of the image).
"""

from __future__ import annotations

import argparse

from PIL import Image, ImageDraw


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("out")
    ap.add_argument("items", nargs="+")
    ap.add_argument("--cols", type=int, default=4)
    ap.add_argument("--width", type=int, default=768)
    ap.add_argument("--title", default="")
    a = ap.parse_args()
    cells = []
    for it in a.items:
        label, path = it.split("=", 1)
        crop = None
        if "@" in path:
            path, c = path.rsplit("@", 1)
            crop = [float(x) for x in c.split(",")]
        im = Image.open(path).convert("RGB")
        if crop:
            w, h = im.size
            im = im.crop((int(crop[0] * w), int(crop[1] * h), int(crop[2] * w), int(crop[3] * h)))
        cells.append((label, im))
    cw = a.width // a.cols
    rows = (len(cells) + a.cols - 1) // a.cols
    ch = max(int(im.size[1] * cw / im.size[0]) for _, im in cells)
    top = 18 if a.title else 0
    sheet = Image.new("RGB", (cw * a.cols, top + rows * (ch + 14)), (24, 24, 28))
    d = ImageDraw.Draw(sheet)
    if a.title:
        d.text((4, 3), a.title, fill=(255, 255, 255))
    for i, (label, im) in enumerate(cells):
        r, c = divmod(i, a.cols)
        t = im.resize((cw, int(im.size[1] * cw / im.size[0])), Image.LANCZOS)
        x, y = c * cw, top + r * (ch + 14)
        sheet.paste(t, (x, y + 14))
        d.text((x + 3, y + 1), label, fill=(255, 230, 120))
    sheet.save(a.out)
    print(a.out, sheet.size)


if __name__ == "__main__":
    main()
