#!/usr/bin/env python3
"""Pack the unwrapped UV islands of the dressed soldier into the atlases.

Usage: pack.py DOC.json [--config config.json] [--report OUT.json]

Each face goes to an atlas by its root part (config `atlas_roots`). Each
island is first scaled so its UV area per square metre of surface is its
density weight squared (config `density_weights`; hidden regions take
`hidden_weight`), so the texel density is even inside a weight class. The
islands of one atlas are then placed on shelves, tallest first, at the
largest common scale that fits the unit square with `pack_gap_px` between
islands. Writes DOC.json back and prints, per atlas, the density in pixels
per centimetre at weight 1, the share of the square used and the island
count. Also prints the UV stretch (largest over smallest singular value of
each triangle's map, area weighted p50 and p95).
"""

from __future__ import annotations

import argparse
import json
import math
import sys
from collections import defaultdict
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from doc import Doc, atlas_of, load_config  # noqa: E402


def islands_of(doc: Doc, uv: dict):
    """Faces joined across an edge whose two corners have the same UV on both faces."""
    edge = {}
    parent = list(range(len(doc.faces)))

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for k, f in enumerate(doc.faces):
        fid = doc.face_ids[k]
        for i in range(len(f)):
            a, b = f[i], f[(i + 1) % len(f)]
            key = (min(a, b), max(a, b))
            ua, ub = uv[(fid, a)], uv[(fid, b)]
            if key in edge:
                j, va, vb = edge[key]
                gid = doc.face_ids[j]
                if np.allclose(uv[(gid, a)], ua, atol=1e-9) and np.allclose(uv[(gid, b)], ub, atol=1e-9):
                    ra, rb = find(k), find(j)
                    if ra != rb:
                        parent[ra] = rb
            else:
                edge[key] = (k, a, b)
    out = defaultdict(list)
    for k in range(len(doc.faces)):
        out[find(k)].append(k)
    return list(out.values())


def tri_stretch(p, t):
    """Singular value ratio of the map from a 3D triangle to its UV triangle."""
    e1, e2 = p[1] - p[0], p[2] - p[0]
    n1 = np.linalg.norm(e1)
    if n1 < 1e-12:
        return None
    x = e1 / n1
    nrm = np.cross(e1, e2)
    if np.linalg.norm(nrm) < 1e-14:
        return None
    y = np.cross(nrm / np.linalg.norm(nrm), x)
    P = np.array([[n1, np.dot(e2, x)], [0.0, np.dot(e2, y)]])
    T = np.array([t[1] - t[0], t[2] - t[0]]).T
    try:
        J = T @ np.linalg.inv(P)
    except np.linalg.LinAlgError:
        return None
    s = np.linalg.svd(J, compute_uv=False)
    if s[1] < 1e-14:
        return None
    return s[0] / s[1], 0.5 * abs(np.linalg.det(P))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--config")
    ap.add_argument("--report")
    a = ap.parse_args()
    cfg = load_config(a.config)
    doc = Doc(a.doc)
    uv = {(f, v): np.array([u, w]) for f, v, u, w in doc.mesh["uvs"]}
    per_face = atlas_of(doc, cfg)
    isl = islands_of(doc, uv)
    size = cfg["atlas_size"]
    gap = cfg["pack_gap_px"] / size

    # Per island: its atlas (the most faces), weight, scaled 2D points.
    items = defaultdict(list)
    for faces in isl:
        votes = defaultdict(float)
        area3 = 0.0
        areauv = 0.0
        wsum = 0.0
        for k in faces:
            at, w = per_face[k]
            ar = doc.face_area(k)
            votes[at] += ar
            area3 += ar
            wsum += w * ar
            fid = doc.face_ids[k]
            t = np.array([uv[(fid, v)] for v in doc.faces[k]])
            areauv += 0.5 * abs(np.sum(t[:, 0] * np.roll(t[:, 1], -1) - np.roll(t[:, 0], -1) * t[:, 1]))
        atlas = max(votes, key=votes.get)
        w = wsum / max(area3, 1e-12)
        k_scale = math.sqrt(area3 * w * w / max(areauv, 1e-18))
        pts = {}
        for k in faces:
            fid = doc.face_ids[k]
            for v in doc.faces[k]:
                pts[(fid, v)] = uv[(fid, v)] * k_scale
        arr = np.array(list(pts.values()))
        lo, hi = arr.min(0), arr.max(0)
        wdt, hgt = hi - lo
        rot = wdt < hgt  # lay tall islands on their side: shelves stay low
        for key in pts:
            q = pts[key] - lo
            pts[key] = np.array([q[1], q[0]]) if rot else q
        dims = (hgt, wdt) if rot else (wdt, hgt)
        items[atlas].append({"pts": pts, "w": dims[0], "h": dims[1], "faces": faces})

    def shelf(its, s):
        x = y = gap
        row = 0.0
        place = []
        for it in its:
            w, h = it["w"] * s, it["h"] * s
            if x + w + gap > 1.0:
                x = gap
                y += row + gap
                row = 0.0
            if w + 2 * gap > 1.0:
                return None
            place.append((x, y))
            x += w + gap
            row = max(row, h)
        if y + row + gap > 1.0:
            return None
        return place

    report = {}
    newuv = {}
    for atlas, its in items.items():
        its.sort(key=lambda it: -it["h"])
        lo, hi = 1e-3, 1e4
        for _ in range(60):
            mid = math.sqrt(lo * hi)
            if shelf(its, mid) is None:
                hi = mid
            else:
                lo = mid
        place = shelf(its, lo)
        used = 0.0
        for it, (x, y) in zip(its, place):
            for key, q in it["pts"].items():
                newuv[key] = (x + q[0] * lo, y + q[1] * lo)
            used += it["w"] * it["h"] * lo * lo
        report[atlas] = {"islands": len(its), "px_per_cm_at_w1": round(lo * size / 100.0, 2), "bbox_share": round(used, 3)}

    doc.mesh["uvs"] = [[f, v, newuv[(f, v)][0], newuv[(f, v)][1]] for f, v, _, _ in doc.mesh["uvs"]]
    # A face of no part (the neck ring between the head and the body parts)
    # would draw no part texture: its corners join `orphan_part`.
    orphans = [k for k, p in enumerate(doc.owners()) if p is None]
    if orphans:
        target = next(p for p in doc.mesh["parts"] if p["name"] == cfg["orphan_part"])
        have = set(target["vertices"])
        target["vertices"] = sorted(have | {v for k in orphans for v in doc.faces[k]})
    report["orphan_faces_joined"] = len(orphans)
    doc.path.write_text(json.dumps(doc.data))

    # Stretch, area weighted.
    rs, ws = [], []
    for k, f in enumerate(doc.faces):
        fid = doc.face_ids[k]
        p = doc.face_points(k)
        t = np.array([newuv[(fid, v)] for v in f])
        for i in range(1, len(f) - 1):
            r = tri_stretch(p[[0, i, i + 1]], t[[0, i, i + 1]])
            if r:
                rs.append(r[0])
                ws.append(r[1])
    rs, ws = np.array(rs), np.array(ws)
    o = np.argsort(rs)
    c = np.cumsum(ws[o]) / ws.sum()
    report["stretch_p50"] = round(float(rs[o][np.searchsorted(c, 0.5)]), 3)
    report["stretch_p95"] = round(float(rs[o][np.searchsorted(c, 0.95)]), 3)
    print(json.dumps(report))
    if a.report:
        Path(a.report).write_text(json.dumps(report, indent=1))


if __name__ == "__main__":
    main()
