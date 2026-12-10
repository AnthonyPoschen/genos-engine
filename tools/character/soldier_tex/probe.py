#!/usr/bin/env python3
"""Probe a baked atlas by part: per owning part, the texel count and the
mean of a channel (AO, roughness, metallic, albedo luma) over its texels.

Usage: probe.py DOC.json BAKE_DIR ATLAS [--config config.json] [--channel ao|rough|metal|luma] [--top N]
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
    ap.add_argument("--channel", default="ao")
    ap.add_argument("--top", type=int, default=25)
    a = ap.parse_args()
    cfg = load_config(a.config)
    doc = Doc(a.doc)
    owners = doc.owners()
    uv = {(f, v): (u, w) for f, v, u, w in doc.mesh["uvs"]}
    runs = [r for r in cfg["runs"] if r["atlas"] == a.atlas]
    lows = {x for r in runs for x in r["low"]}
    faces = [k for k, p in enumerate(owners) if (doc.root(p) if p else "body") in lows]
    size = Image.open(Path(a.bake) / f"{a.atlas}_orm.png").size[0]
    owner, _, _ = rasterize(doc, faces, uv, size, vertex_normals(doc))
    orm = np.asarray(Image.open(Path(a.bake) / f"{a.atlas}_orm.png").convert("RGB")).astype(float) / 255
    alb = np.asarray(Image.open(Path(a.bake) / f"{a.atlas}_albedo.png").convert("RGB")).astype(float) / 255
    ch = {"ao": orm[..., 0], "rough": orm[..., 1], "metal": orm[..., 2], "luma": alb @ np.array([0.3, 0.59, 0.11])}[a.channel]
    acc = defaultdict(list)
    ys, xs = np.nonzero(owner >= 0)
    for y, x in zip(ys, xs):
        acc[owners[owner[y, x]]].append(ch[y, x])
    rows = sorted(((p, len(v), float(np.mean(v)), float(np.percentile(v, 10))) for p, v in acc.items()), key=lambda r: r[2])
    for p, n, m, p10 in rows[: a.top]:
        print(f"{str(p):32s} texels {n:8d}  mean {m:.3f}  p10 {p10:.3f}")


if __name__ == "__main__":
    main()
