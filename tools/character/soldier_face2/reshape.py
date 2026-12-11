#!/usr/bin/env python3
"""Reshape the soldier's lower face and neck with one smooth displacement field.

Usage: reshape.py FIELD.json BODY.json BODY_OUT.json [DOC.json DOC_OUT.json ...]

The field is built on the body cage's skin (BODY.json, the bare body; the head
template's frame is BODY minus the offset in FIELD.json). Each term moves the
skin along its own inward normal (or a stated direction) by a peak amount in
mm, weighted by Gaussians and ramps round anatomical landmarks. The field is
then smoothed over the skin. Every other document (the dressed soldier) takes
the field at each vertex from the nearest body skin vertices (inverse-distance
weights), so the clothes, the collar, the chin strap and the chin cup keep
their place over the skin. Parts in FIELD.json "skip" do not move (eyeballs,
ears, eyewear, the helmet shell).

The field file lists the terms; see field.json beside this script for the
terms used on the soldier (2026-12-11).
"""

from __future__ import annotations

import json
import math
import sys

import numpy as np
from scipy.spatial import cKDTree


def g(d, s):
    return np.exp(-0.5 * (d / s) ** 2)


def smoothstep(a, b, x):
    t = np.clip((x - a) / (b - a), 0.0, 1.0)
    return t * t * (3 - 2 * t)


def vertex_normals(pos, faces):
    n = np.zeros_like(pos)
    for c in faces:
        p = pos[c]
        for k in range(1, len(c) - 1):
            f = np.cross(p[k] - p[0], p[k + 1] - p[0])
            for i in (c[0], c[k], c[k + 1]):
                n[i] += f
    ln = np.linalg.norm(n, axis=1, keepdims=True)
    return n / np.maximum(ln, 1e-12)


def seg_param(p, a, b):
    """Parameter t along a->b and the distance of p to the segment's line."""
    ab = b - a
    t = ((p - a) @ ab) / (ab @ ab)
    foot = a + np.clip(t, 0, 1)[:, None] * ab
    return t, np.linalg.norm(p - foot, axis=1)


def term(kind, t, P, N):
    """Displacement (m) of points P (head frame, x mirrored to |x|) with normals N for one term."""
    ax = np.abs(P[:, 0])
    sx = np.where(P[:, 0] < 0, -1.0, 1.0)
    Pm = P.copy()
    Pm[:, 0] = ax
    amp = t["mm"] / 1000.0
    if kind == "blob":
        c = np.array(t["center"])
        s = np.array(t["sigma"])
        w = np.exp(-0.5 * np.sum(((Pm - c) / s) ** 2, axis=1))
    elif kind == "line":
        a, b = np.array(t["from"]), np.array(t["to"])
        u, r = seg_param(Pm, a, b)
        lo, hi = t.get("span", [0.0, 1.0])
        fade = t.get("fade", 0.1)
        w = smoothstep(lo - fade, lo + fade, u) * (1 - smoothstep(hi - fade, hi + fade, u)) * g(r, t["sigma"])
    elif kind == "under_border":
        # below the jaw border line (from -> to, in |x|, y, z): weight by depth under it
        a, b = np.array(t["from"]), np.array(t["to"])
        k = np.clip((a[2] - Pm[:, 2]) / (a[2] - b[2]), -0.3, 1.3)
        yb = a[1] + (b[1] - a[1]) * k
        xb = a[0] + (b[0] - a[0]) * np.clip(k, 0, 1)
        d = yb - Pm[:, 1]
        d0, d1, d2, d3 = t["depth"]
        w = smoothstep(d0, d1, d) * (1 - smoothstep(d2, d3, d))
        z0, z1 = t["z"]
        w *= smoothstep(z0 - 0.01, z0 + 0.01, Pm[:, 2]) * (1 - smoothstep(z1 - 0.01, z1 + 0.01, Pm[:, 2]))
        if t.get("x_min", 0.0) > 0:
            w *= smoothstep(t["x_min"], t["x_min"] + 0.015, ax)
        w *= 1 - smoothstep(xb + 0.012, xb + 0.03, ax)
    elif kind == "neck_sides":
        ys = np.array(t["y"])
        ms = np.array(t["profile"])
        w = np.interp(Pm[:, 1], ys, ms) * smoothstep(t["x"][0], t["x"][1], ax)
        z0, z1 = t["z"]
        w *= smoothstep(z0 - 0.015, z0 + 0.015, Pm[:, 2]) * (1 - smoothstep(z1 - 0.015, z1 + 0.015, Pm[:, 2]))
        amp = 0.001
    elif kind == "jaw_edge":
        # a step across the jaw's lower border: out above it, in under it, along the
        # horizontal radius from a vertical axis behind the jaw (x 0, z axis_z)
        rz = Pm[:, 2] - t["axis_z"]
        th = np.degrees(np.arctan2(ax, rz))
        b = np.array(t["border"], dtype=float)
        yb = t["gn_y"] + np.interp(th, b[:, 0], b[:, 1]) / 1000.0
        h = (Pm[:, 1] - yb) * 1000.0
        (ao, co, so), (ai, ci, si) = t["out"], t["in"]
        prof = ao * g(h - co, so) - ai * g(h - ci, si)
        t0, t1, t2, t3 = t["theta"]
        w = smoothstep(t0, t1, th) * (1 - smoothstep(t2, t3, th))
        rl = np.maximum(np.hypot(ax, rz), 1e-6)
        out = np.zeros_like(P)
        out[:, 0] = (ax / rl) * sx
        out[:, 2] = rz / rl
        return (prof * w / 1000.0)[:, None] * out
    elif kind == "lift_to_line":
        # the submental: lift points under a target line in (z, y) up onto it; "mm" is a cap
        (z0, y0), (z1, y1) = t["from"], t["to"]
        k = (Pm[:, 2] - z0) / (z1 - z0)
        yt = y0 + (y1 - y0) * np.clip(k, 0, 1)
        d = yt - Pm[:, 1]
        # lift d (1 - d / D): the depth under the line becomes d^2 / D, so rows keep their order
        D = t["depth"]
        dc = np.clip(d, 0.0, D)
        w = smoothstep(-0.15, 0.1, k) * (1 - smoothstep(0.95, 1.2, k))
        w *= 1 - smoothstep(t["x"][0], t["x"][1], ax)
        lift = dc * (1 - dc / D) * w
        out = np.zeros_like(P)
        out[:, 1] = lift
        return out
    else:
        raise SystemExit(f"unknown term kind {kind}")
    if t.get("dir") == "medial":
        d = np.stack([-sx, np.zeros_like(sx), np.zeros_like(sx)], axis=1)
    elif isinstance(t.get("dir"), list):
        d = np.tile(np.array(t["dir"], dtype=float), (len(P), 1))
        d[:, 0] *= sx
    else:
        d = -N  # inward
    return (amp * w)[:, None] * d


def build_field(field, body):
    mesh = body["mesh"]
    off = np.array(field["offset"])
    ids = [v[0] for v in mesh["vertices"]]
    index = {i: n for n, i in enumerate(ids)}
    pos = np.array([v[1:4] for v in mesh["vertices"]], dtype=float)
    faces = [[index[c] for c in f[1]] for f in mesh["faces"]]
    N = vertex_normals(pos, faces)
    skip = set()
    for p in mesh["parts"]:
        if any(p["name"].startswith(s) for s in field["skip"]):
            skip |= set(p["vertices"])
    skin = np.array([n for n, i in enumerate(ids) if i not in skip])
    P = pos[skin] - off
    D = np.zeros_like(P)
    for t in field["terms"]:
        if t.get("off"):
            continue
        D += term(t["kind"], t, P, N[skin])
    # smooth over the skin graph
    nbr = {}
    for f in faces:
        for k in range(len(f)):
            a, b = f[k], f[(k + 1) % len(f)]
            nbr.setdefault(a, set()).add(b)
            nbr.setdefault(b, set()).add(a)
    local = {g_: n for n, g_ in enumerate(skin)}
    adj = [[local[j] for j in nbr.get(i, ()) if j in local] for i in skin]
    for _ in range(field.get("smooth", 3)):
        avg = np.array([D[a].mean(axis=0) if a else D[k] for k, a in enumerate(adj)])
        D = 0.5 * D + 0.5 * avg
    # pin the boundary rows of the field: nothing moves past the region box
    lo, hi = np.array(field["region"][0]), np.array(field["region"][1])
    Pa = P.copy()
    Pa[:, 0] = np.abs(Pa[:, 0])
    inside = np.all((Pa >= lo) & (Pa <= hi), axis=1)
    D[~inside] = 0.0
    return pos[skin], D, skip


def apply(doc, field, src_pos, src_D, body_skip_names):
    mesh = doc["mesh"]
    skip = set()
    for p in mesh["parts"]:
        if any(p["name"].startswith(s) for s in field["skip"]):
            skip |= set(p["vertices"])
    keep = set()
    for p in mesh["parts"]:
        if p["name"] in field.get("follow", []):
            keep |= set(p["vertices"])
    skip -= keep
    tree = cKDTree(src_pos)
    moved = 0
    pts = np.array([v[1:4] for v in mesh["vertices"]], dtype=float)
    dist, idx = tree.query(pts, k=6)
    w = 1.0 / np.maximum(dist, 1e-5) ** 2
    w /= w.sum(axis=1, keepdims=True)
    D = np.einsum("nk,nkj->nj", w, src_D[idx])
    D[dist[:, 0] > field.get("max_reach", 0.06)] = 0.0
    big = 0.0
    for n, v in enumerate(mesh["vertices"]):
        if v[0] in skip:
            continue
        d = D[n]
        m = float(np.linalg.norm(d))
        if m > 1e-7:
            v[1] += float(d[0])
            v[2] += float(d[1])
            v[3] += float(d[2])
            moved += 1
            big = max(big, m)
    return moved, big


def main():
    if len(sys.argv) < 4 or len(sys.argv) % 2:
        sys.exit(__doc__)
    field = json.load(open(sys.argv[1]))
    body = json.load(open(sys.argv[2]))
    src_pos, src_D, _ = build_field(field, body)
    print(f"field: {int((np.linalg.norm(src_D, axis=1) > 1e-6).sum())} skin vertices, largest move {np.linalg.norm(src_D, axis=1).max()*1000:.2f} mm")
    pairs = [(sys.argv[2], sys.argv[3])] + [(sys.argv[i], sys.argv[i + 1]) for i in range(4, len(sys.argv), 2)]
    for src, dst in pairs:
        doc = body if src == sys.argv[2] else json.load(open(src))
        moved, big = apply(doc, field, src_pos, src_D, field["skip"])
        json.dump(doc, open(dst, "w"))
        print(f"{dst}: {moved} vertices moved, largest {big*1000:.2f} mm")


if __name__ == "__main__":
    main()
