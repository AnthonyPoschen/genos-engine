#!/usr/bin/env python3
"""Probe a baked atlas by part: per owning part, the texel count and the
mean of a channel (AO, roughness, metallic, albedo luma) over its texels.

Usage: probe.py DOC.json BAKE_DIR ATLAS [--config config.json] [--channel ao|rough|metal|luma] [--top N]

Use --check-mounts on the kit atlas to catch black patches under removable gear.
Use --prefix soldier_ to read the installed maps.
"""

from __future__ import annotations

import argparse
import sys
from collections import defaultdict
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from doc import Doc, load_config  # noqa: E402
from raster import rasterize  # noqa: E402
from seams import vertex_normals  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("bake")
    ap.add_argument("atlas")
    ap.add_argument("--config")
    ap.add_argument("--channel", default="ao", choices=("ao", "rough", "metal", "luma"))
    ap.add_argument("--top", type=int, default=25)
    ap.add_argument("--prefix", default="", help="file name prefix before the atlas name")
    ap.add_argument("--check-mounts", action="store_true", help="require mean AO above 0.1 on each removable kit mount")
    a = ap.parse_args()
    if a.check_mounts and (a.atlas != "kit" or a.channel != "ao"):
        ap.error("--check-mounts requires kit and --channel ao")
    cfg = load_config(a.config)
    doc = Doc(a.doc)
    owners = doc.owners()
    uv = {(f, v): (u, w) for f, v, u, w in doc.mesh["uvs"]}
    runs = [r for r in cfg["runs"] if r["atlas"] == a.atlas]
    lows = {x for r in runs for x in r["low"]}
    faces = [k for k, p in enumerate(owners) if (doc.root(p) if p else "body") in lows]
    maps = Path(a.bake) / f"{a.prefix}{a.atlas}"
    orm = np.asarray(Image.open(f"{maps}_orm.png").convert("RGB")).astype(float) / 255
    size = orm.shape[0]
    owner, _, _ = rasterize(doc, faces, uv, size, vertex_normals(doc))
    alb = np.asarray(Image.open(f"{maps}_albedo.png").convert("RGB")).astype(float) / 255
    ch = {"ao": orm[..., 0], "rough": orm[..., 1], "metal": orm[..., 2], "luma": alb @ np.array([0.3, 0.59, 0.11])}[a.channel]
    acc = defaultdict(list)
    ys, xs = np.nonzero(owner >= 0)
    for y, x in zip(ys, xs):
        acc[owners[owner[y, x]]].append(ch[y, x])
    rows = sorted(((p, len(v), float(np.mean(v)), float(np.percentile(v, 10))) for p, v in acc.items()), key=lambda r: r[2])
    for p, n, m, p10 in rows[: a.top]:
        print(f"{str(p):32s} texels {n:8d}  mean {m:.3f}  p10 {p10:.3f}")
    if a.check_mounts:
        # Both sides of the cloth share a region. Its inward face can be black
        # even in a good bake, so catch near-total occlusion across the region.
        mounts = {name for slot in doc.mesh["slots"] if slot.get("optional")
                  for option in slot["options"] for name in option.get("hides", [])
                  if name.startswith(("armour_under_", "belt_under_"))}
        if not mounts:
            sys.exit("No removable kit mounts in this mesh")
        means = {p: m for p, _, m, _ in rows}
        failed = sorted(p for p in mounts if means.get(p, 0) <= 0.1)
        print(f"{len(mounts)} mounts, {len(failed)} dark or unmapped")
        if failed:
            sys.exit(", ".join(failed))


if __name__ == "__main__":
    main()
