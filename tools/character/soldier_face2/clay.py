#!/usr/bin/env python3
"""Clay and curvature views of the soldier's face and neck (mesh_do render_view, CPU), before | after.

Usage: clay.py BEFORE.json AFTER.json OUT.png [--label TEXT]

Rows: front, three-quarter, side, low side (from under the jaw), side curvature,
front curvature. Each view is before | after, 192 px each, two views a row (768 px wide).
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

from PIL import Image, ImageDraw

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))
MESH_DO = os.path.join(ROOT, "target", "release", "examples", "mesh_do")
C = [0.0, 1.575, 0.03]
VIEWS = [
    ("front", dict(yaw=0, pitch=0, center=C, extent=0.105)),
    ("three-quarter", dict(yaw=40, pitch=0, center=C, extent=0.105)),
    ("side", dict(yaw=90, pitch=0, center=C, extent=0.105)),
    ("low side", dict(yaw=65, pitch=-25, center=C, extent=0.105)),
    ("side curvature", dict(yaw=90, pitch=0, center=C, extent=0.105, shading="curvature")),
    ("back three-quarter", dict(yaw=125, pitch=-5, center=C, extent=0.105)),
]


def render(doc, out_dir, tag):
    cmds = []
    paths = []
    for name, opt in VIEWS:
        p = os.path.join(out_dir, f"{tag}_{name.replace(' ', '_')}.png")
        c = {"command": "render_view", "size": 384, "png": p}
        c.update(opt)
        cmds.append(c)
        paths.append(p)
    r = subprocess.run(["nice", "-n", "19", MESH_DO, doc, json.dumps(cmds), "--no-save"], capture_output=True, text=True)
    if r.returncode:
        sys.exit(r.stdout[-1500:] + r.stderr[-1500:])
    return paths


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("before")
    ap.add_argument("after")
    ap.add_argument("out")
    ap.add_argument("--label", default="")
    a = ap.parse_args()
    d = os.path.splitext(a.out)[0] + "_views"
    os.makedirs(d, exist_ok=True)
    b = render(a.before, d, "before")
    f = render(a.after, d, "after")
    cell = 192
    rows = (len(VIEWS) + 1) // 2
    sheet = Image.new("RGB", (4 * cell, 20 + rows * (cell + 14)), (24, 24, 24))
    dr = ImageDraw.Draw(sheet)
    dr.text((6, 4), a.label or "before | after", fill=(255, 220, 90))
    for k, (name, _) in enumerate(VIEWS):
        y = 20 + (k // 2) * (cell + 14)
        for j, (tag, p) in enumerate((("before", b[k]), ("after", f[k]))):
            x = ((k % 2) * 2 + j) * cell
            im = Image.open(p).convert("RGB").resize((cell, cell))
            sheet.paste(im, (x, y + 14))
            dr.text((x + 4, y + 1), f"{tag}: {name}", fill=(255, 220, 90))
    sheet.save(a.out)
    print(a.out, sheet.size)


if __name__ == "__main__":
    main()
