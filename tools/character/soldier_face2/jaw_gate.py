#!/usr/bin/env python3
"""Jaw, chin and neck gate: does the lower face read lean and defined?

Usage: jaw_gate.py DOC [--offset X Y Z] [--out DIR] [--json]

DOC is a mesh document (.json or .gmesh) that holds a head and a neck (a body
cage or a dressed soldier). The gate subdivides the skin once (mesh_do, as
face_measure does), so it reads the surface, not the cage. Measures are in mm
and degrees, in the head template's frame (--offset, default the soldier's
0 1.535 0.0599, is taken off): +Y up, +Z forward, X = 0 the midline.

Checks (bands in assets/source/head/MEASUREMENTS.md, "Jaw, chin and neck"):
  cervicomental_angle   the midline profile: the angle at the cervical point
                        between the submental line and the front of the neck
  submental_fullness    the submental outline's bulge below the chord from
                        menton to the cervical point (soft fat under the jaw)
  chin_corner_radius    the profile arc where the chin front turns into the
                        submental plane (20 to 80 percent of the turn)
  chin_bulge            the soft chin ahead of the line from the lower lip to
                        the menton (a ball of a chin)
  jaw_border_turn_*     the turn of the outline across the jaw's lower border
                        in 12 mm of arc, in radial sections from the chin to
                        the gonial angle (a soft jaw blends into the neck)
  neck_circumference    the axial section 6 cm under the menton (ANSUR II)
  neck_to_jaw_width     neck breadth 6 cm under the menton over bigonial breadth
  scm_front_hollow      the hollow between the two sternocleidomastoid ridges
                        over the sternal notch (the convex hull deficit)

The exit code is 0 when every gated check passes, 1 otherwise. With --out,
the gate writes profile.png (the midline profile and the radial sections).
"""

from __future__ import annotations

import argparse
import json
import math
import os
import subprocess
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
MESH_DO = os.path.join(ROOT, "target", "release", "examples", "mesh_do")

SKIN = {
    "body", "head", "jaw", "lips", "nose", "nostril_l", "nostril_r", "scalp", "neck_ring",
    "ear_l", "ear_r", "ear_rim_l", "ear_rim_r", "ear_root_l", "ear_root_r", "ear_skin_l", "ear_skin_r",
    "ear_slit_l", "ear_slit_r", "eye_l_margin", "eye_l_rim", "eye_l_tuck", "eye_r_margin", "eye_r_rim",
    "eye_r_tuck", "arm_l", "arm_r",
}

# (name, low, high, source); None is an open end.
BANDS = [
    ("submental_fullness", None, 1.5, "Ellenbogen and Karlin 1980: a straight submental line, no fat pad between the chin and the throat (the 2026-12-11 head: 2.0)"),
    ("submental_drop", 0.0, 12.0, "primary photo: the throat 5.7 mm under the chin's lower point (the 2026-12-11 head: 19.6)"),
    ("cervicomental_angle", 80.0, 125.0, "guard: Ellenbogen 105 to 120 with the head level; the primary photo reads about 130 with the head bent down"),
    ("jaw_border_turn_mid", 30.0, None, "Ellenbogen: a distinct lower border of the mandible (convex turn in 10 mm; the 2026-12-11 head: 11.6)"),
    ("jaw_border_turn_gonial", 20.0, None, "Ellenbogen: the mandibular angle visible under the ear (convex turn in 10 mm; the 2026-12-11 head: 4.5)"),
    ("mandibular_plane_angle", 12.0, 35.0, "the gonial angle above the chin: FH to mandibular plane 25 +-5 (cephalometric norm, bone)"),
    ("neck_circumference", 375.0, 425.0, "guard: ANSUR II neck circumference, men 1.76 to 1.80 m: 399.1 +-25.2"),
    ("neck_to_jaw_width", 0.85, 1.10, "primary photo front: neck 0.86 of the jaw; a muscular neck about as wide as the jaw"),
    ("scm_front_hollow", 2.0, None, "guard: Ellenbogen, the sternocleidomastoid's front border visible; a hollow over the sternal notch"),
]


def load(path):
    """The document's skin, subdivided once, as (vertices, triangles)."""
    work = os.path.join(ROOT, "genos-debug", "soldier", "face2", "gate_work")
    os.makedirs(work, exist_ok=True)
    stem = "gate_" + os.path.basename(path).rsplit(".", 1)[0]
    ext = path.rsplit(".", 1)[1]
    src = os.path.join(work, stem + "." + ext)
    sub = os.path.join(work, stem + ".json")
    with open(path, "rb") as f, open(src, "wb") as g:
        g.write(f.read())
    if ext == "json":
        doc = json.load(open(src))
    else:
        subprocess.run([MESH_DO, src, json.dumps({"command": "save", "path": sub}), "--no-save"], check=True, capture_output=True)
        doc = json.load(open(sub))
    keep = set()
    other = set()
    for p in doc["mesh"]["parts"]:
        (keep if p["name"] in SKIN else other).update(p["vertices"])
    drop = sorted(other - keep)
    cmds = []
    if drop:
        cmds.append({"command": "select", "by": "ids", "vertices": drop})
        cmds.append({"command": "select_delete"})
    cmds.append({"command": "subdivide", "levels": 1})
    cmds.append({"command": "save", "path": sub})
    r = subprocess.run([MESH_DO, src, json.dumps(cmds), "--no-save"], capture_output=True, text=True)
    if r.returncode != 0:
        sys.exit("mesh_do failed: " + r.stdout[-400:] + r.stderr[-400:])
    mesh = json.load(open(sub))["mesh"]
    ids = {v[0]: n for n, v in enumerate(mesh["vertices"])}
    verts = np.array([v[1:4] for v in mesh["vertices"]], dtype=float)
    tris = []
    for _, c in mesh["faces"]:
        for k in range(1, len(c) - 1):
            tris.append((ids[c[0]], ids[c[k]], ids[c[k + 1]]))
    for f in (() if os.environ.get("JAW_KEEP") else (sub, src)):
        for g in (f, f + ".history.json"):
            if os.path.exists(g):
                os.remove(g)
    return verts, np.array(tris)


def section(verts, tris, origin, normal):
    """Segments where the plane (origin, normal) cuts the triangles."""
    d = (verts - origin) @ normal
    t = verts[tris]
    dt = d[tris]
    sgn = np.sign(dt)
    cut = (sgn.min(axis=1) < 0) & (sgn.max(axis=1) > 0)
    out = []
    for tri, dd in zip(t[cut], dt[cut]):
        pts = []
        for a, b in ((0, 1), (1, 2), (2, 0)):
            if (dd[a] < 0) != (dd[b] < 0):
                s = dd[a] / (dd[a] - dd[b])
                pts.append(tri[a] + s * (tri[b] - tri[a]))
        if len(pts) == 2:
            out.append(pts)
    return np.array(out)


def rays_2d(segs2, center, angles):
    """For each angle, the nearest hit of a ray from center on the 2D segments (None if none)."""
    a = segs2[:, 0]
    b = segs2[:, 1]
    e = b - a
    res = []
    for ang in angles:
        d = np.array([math.cos(ang), math.sin(ang)])
        # center + t d = a + s e
        den = d[0] * (-e[:, 1]) - d[1] * (-e[:, 0])
        w = a - center
        with np.errstate(divide="ignore", invalid="ignore"):
            t = (w[:, 0] * (-e[:, 1]) - w[:, 1] * (-e[:, 0])) / den
            s = (d[0] * w[:, 1] - d[1] * w[:, 0]) / den
        ok = (np.abs(den) > 1e-12) & (s >= 0) & (s <= 1) & (t > 0)
        if not ok.any():
            res.append(None)
            continue
        tt = t[ok].min()
        res.append(center + tt * d)
    return res


def turn_deg(u, v):
    c = (u @ v) / (np.linalg.norm(u) * np.linalg.norm(v))
    return math.degrees(math.acos(max(-1.0, min(1.0, c))))


def resample(poly, step):
    seg = np.linalg.norm(np.diff(poly, axis=0), axis=1)
    s = np.concatenate([[0], np.cumsum(seg)])
    n = max(2, int(s[-1] / step) + 1)
    ss = np.linspace(0, s[-1], n)
    return np.stack([np.interp(ss, s, poly[:, i]) for i in range(poly.shape[1])], axis=1)


def max_turn(poly, window):
    """Largest tangent turn (degrees) over `window` of arc length, and where (index)."""
    step = 0.0005
    p = resample(poly, step)
    k = max(1, int(window / step / 2))
    best, at = 0.0, 0
    for i in range(k + 1, len(p) - k - 1):
        t1 = p[i - k + 1] - p[i - k]
        t2 = p[i + k] - p[i + k - 1]
        tn = turn_deg(t1, t2)
        if tn > best:
            best, at = tn, i
    return best, p[at], p


def behind(a, b, p):
    """Signed distance of p from the line a->b (2D), positive to the right."""
    d = b - a
    return ((p[0] - a[0]) * d[1] - (p[1] - a[1]) * d[0]) / np.linalg.norm(d)


def fit_dir(pts):
    c = pts.mean(axis=0)
    _, _, vt = np.linalg.svd(pts - c)
    return vt[0]


def chains(segs2):
    """Join 2D segments that share end points into polylines (lists of points)."""
    key = lambda p: (round(p[0] * 1e6), round(p[1] * 1e6))
    adj = {}
    pts = {}
    for a, b in segs2:
        ka, kb = key(a), key(b)
        if ka == kb:
            continue
        pts[ka], pts[kb] = a, b
        adj.setdefault(ka, []).append(kb)
        adj.setdefault(kb, []).append(ka)
    seen = set()
    out = []
    starts = [k for k, v in adj.items() if len(v) == 1] + list(adj)
    for s0 in starts:
        if s0 in seen:
            continue
        line = [s0]
        seen.add(s0)
        cur = s0
        while True:
            nxt = [k for k in adj[cur] if k not in seen]
            if not nxt:
                break
            cur = nxt[0]
            seen.add(cur)
            line.append(cur)
        out.append(np.array([pts[k] for k in line]))
    return out


def walk_down(segs2, start, length):
    """The outline through the point nearest `start`, walked the way y falls, for `length` of arc."""
    best = None
    for c in chains(segs2):
        d = np.linalg.norm(c - start, axis=1)
        i = int(np.argmin(d))
        if best is None or d[i] < best[0]:
            best = (d[i], c, i)
    _, c, i = best
    fwd = c[i:]
    back = c[: i + 1][::-1]
    # take the direction whose next few millimetres fall
    def fall(p):
        return p[0][1] - p[min(len(p) - 1, 8)][1] if len(p) > 1 else -1
    line = fwd if fall(fwd) >= fall(back) else back
    arc = arc_len(line)
    return line[arc <= length]


def midline(verts, tris, notes):
    """The midline profile from the lower lip down the front of the neck, (z, y) points."""
    segs = section(verts, tris, np.array([0.0003, 0.0, 0.0]), np.array([1.0, 0, 0]))
    s2 = segs[:, :, [2, 1]]  # (z, y)
    mid = s2.reshape(-1, 2)
    lip = mid[(mid[:, 1] > 0.045) & (mid[:, 1] < 0.07)]
    li = lip[np.argmax(lip[:, 0])]
    return walk_down(s2, li, 0.2)


def corner(poly, lo, hi, window=0.010, sign=0):
    """Index of the largest tangent turn over `window` of arc, between arc lengths lo and hi.

    Walking down an outline, sign -1 keeps only convex turns (the outline turns in: a border),
    sign +1 only concave turns (a crease, the cervical point); 0 keeps both.
    """
    arc = arc_len(poly)
    best, at = -1.0, None
    for i in range(len(poly)):
        if not (lo <= arc[i] <= hi):
            continue
        a = np.searchsorted(arc, arc[i] - window / 2)
        b = np.searchsorted(arc, arc[i] + window / 2)
        if a < 1 or b >= len(poly):
            continue
        t1, t2 = poly[a] - poly[a - 1], poly[b] - poly[b - 1]
        tn = turn_deg(t1, t2)
        if sign and sign * (t1[0] * t2[1] - t1[1] * t2[0]) <= 0:
            continue
        if tn > best:
            best, at = tn, i
    return at, best


def circle_radius(pts):
    """Least-squares circle radius through 2D points."""
    A = np.column_stack([2 * pts[:, 0], 2 * pts[:, 1], np.ones(len(pts))])
    b = (pts ** 2).sum(axis=1)
    cx, cy, c = np.linalg.lstsq(A, b, rcond=None)[0]
    return math.sqrt(max(0.0, c + cx * cx + cy * cy))


def chin_and_neck(prof, out, notes):
    """Landmarks and measures on the midline profile (z, y), walked down from the lower lip."""
    z, y = prof[:, 0], prof[:, 1]
    arc = arc_len(prof)
    li = 0
    # pogonion: the most forward point 1 to 4.5 cm under the lower lip
    win = np.where((y < y[li] - 0.01) & (y > y[li] - 0.045))[0]
    pg = int(win[np.argmax(z[win])])
    # gnathion: the 45 degree tangent point (most of z - y) within 5 cm of arc after pg
    after = np.where((arc > arc[pg]) & (arc < arc[pg] + 0.05))[0]
    gn = int(after[np.argmax(z[after] - y[after])])
    # the cervical point: the sharpest corner 1 to 7 cm of arc behind gn
    c, _ = corner(prof, arc[gn] + 0.010, arc[gn] + 0.070, 0.012, sign=1)
    sub = prof[(arc >= arc[gn] + 0.003) & (arc <= arc[c] - 0.004)]
    nk = prof[(arc >= arc[c] + 0.005) & (arc <= arc[c] + 0.030)]
    if len(sub) >= 3 and len(nk) >= 3:
        ds = fit_dir(sub)
        dn = fit_dir(nk)
        if ds @ (prof[gn] - prof[c]) < 0:
            ds = -ds
        if dn @ (nk[-1] - prof[c]) < 0:
            dn = -dn
        out["cervicomental_angle"] = turn_deg(ds, dn)
        # the pad between the chin and the throat: 25 to 90 percent of the way from gn to c (not the chin's own corner)
        L = np.linalg.norm(prof[c] - prof[gn])
        mid = [p for p in prof[gn:c + 1] if 0.25 <= ((p - prof[gn]) @ (prof[c] - prof[gn])) / L / L <= 0.9]
        out["submental_fullness"] = max([0.0] + [-behind(prof[gn], prof[c], p) for p in mid]) * 1000
        out["submental_length"] = float(np.linalg.norm(prof[c] - prof[gn])) * 1000
        # the submental line's slope: how far the throat drops under the chin (0 = level)
        out["submental_drop"] = (prof[gn][1] - prof[c][1]) * 1000
        notes.append("submental (z,y mm; out of the chord): " + " ".join(
            f"{p[0]*1000:.0f},{p[1]*1000:.0f}({-behind(prof[gn], prof[c], p)*1000:+.1f})" for p in prof[gn:c + 1:3]))
    out["chin_height_li_gn"] = (y[li] - y[gn]) * 1000
    notes.append("midline (z, y mm): " + "  ".join(f"{k} {prof[i][0]*1000:.1f},{prof[i][1]*1000:.1f}" for k, i in (("li", li), ("pg", pg), ("gn", gn), ("c", c))))
    return {"li": prof[li], "pg": prof[pg], "gn": prof[gn], "c": prof[c]}


def arc_len(p):
    return np.concatenate([[0], np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))])


ZC = -0.03  # the vertical axis of the radial sections, behind the jaw


def jaw_border(verts, tris, marks, out, notes, plots):
    """Radial vertical sections round an axis behind the jaw: where the jaw's lower border turns, and how sharply."""
    gn = marks["gn"]
    pts = {}
    for name, deg in (("mid", 35.0), ("gonial", 62.0)):
        th = math.radians(deg)
        u = np.array([math.sin(th), 0.0, math.cos(th)])
        n = np.cross(u, [0.0, 1.0, 0.0])
        segs = section(verts, tris, np.array([0.0, 0.0, ZC]), n)
        if not len(segs):
            continue
        r = (segs - np.array([0.0, 0.0, ZC])) @ u
        s2 = np.stack([r, segs[:, :, 1]], axis=2)
        s2 = s2[s2[:, :, 0].min(axis=1) > 0.0]
        flat = s2.reshape(-1, 2)
        band = flat[np.abs(flat[:, 1] - (gn[1] + 0.06)) < 0.003]
        if not len(band):
            continue
        poly = walk_down(s2, band[np.argmax(band[:, 0])], 0.16)
        plots[name] = poly
        rows = []
        for dy in (0.06, 0.05, 0.04, 0.03, 0.02, 0.01, 0.0, -0.01, -0.02):
            k = int(np.argmin(np.abs(poly[:, 1] - (gn[1] + dy))))
            rows.append(f"{dy*1000:+.0f}:{poly[k][0]*1000:.0f}")
        notes.append(f"section {name} r by height over gn (mm): " + " ".join(rows))
        arc = arc_len(poly)
        # the border: the sharpest turn while the outline is between 1 cm under gn and 6 cm over it
        zone = np.where((poly[:, 1] < gn[1] + 0.055) & (poly[:, 1] > gn[1] - 0.010))[0]
        if not len(zone):
            continue
        i, t = corner(poly, arc[zone[0]], arc[zone[-1]], 0.010, sign=-1)
        if i is None:
            continue
        out[f"jaw_border_turn_{name}"] = t
        p = poly[i]
        pts[name] = np.array([p[0] * u[0], p[1], ZC + p[0] * u[2]])
        out[f"jaw_border_height_{name}"] = (p[1] - gn[1]) * 1000
        notes.append(f"jaw border {name} ({deg:.0f} deg): turn {t:.1f} deg at x {pts[name][0]*1000:.1f} y {p[1]*1000:.1f} z {pts[name][2]*1000:.1f}")
    if "gonial" in pts and out.get("jaw_border_turn_gonial", 0.0) >= 10.0:
        gp = pts["gonial"]
        horiz = math.hypot(gp[0], gp[2] - gn[0])
        out["mandibular_plane_angle"] = math.degrees(math.atan2(gp[1] - gn[1], horiz))
    return pts


def axial(verts, tris, y):
    segs = section(verts, tris, np.array([0.0, y, 0.0]), np.array([0.0, 1.0, 0.0]))
    return segs[:, :, [0, 2]] if len(segs) else segs


NECK_Y = -0.025  # the front of the ring: under the larynx (head frame; body 1.51 m)
NECK_TILT = math.radians(15.0)  # the neck's axis leans forward; ANSUR measures square to it


def neck_ring(verts, tris, y_front):
    """The neck loop in the plane square to the neck axis through the front of the neck at y_front."""
    n = np.array([0.0, math.cos(NECK_TILT), math.sin(NECK_TILT)])
    o = np.array([0.0, y_front, 0.05])
    segs = section(verts, tris, o, n)
    e1 = np.array([1.0, 0.0, 0.0])
    e2 = np.cross(n, e1)
    s2 = np.stack([(segs - o) @ e1, (segs - o) @ e2], axis=2)
    best = None
    for c in chains(s2):
        if len(c) < 10:
            continue
        cen = c.mean(axis=0)
        L = arc_len(c)[-1] + np.linalg.norm(c[0] - c[-1])
        if abs(cen[0]) < 0.02 and (best is None or L < best[0]) and np.linalg.norm(c[0] - c[-1]) < 0.01:
            best = (L, c)
    return best


def neck(verts, tris, marks, pts, out, notes, plots):
    c = marks["c"]
    # under the larynx: 2.5 cm under the cervical point
    ring = neck_ring(verts, tris, NECK_Y)
    if ring:
        L, poly = ring
        out["neck_circumference"] = L * 1000
        out["neck_breadth"] = (poly[:, 0].max() - poly[:, 0].min()) * 1000
        plots["neck"] = poly
    # bigonial breadth: the jaw's breadth 3 cm over the chin's lower point, at the ramus (z -2 to 1.5 cm)
    gy = marks["gn"][1] + 0.03
    V = verts[(np.abs(verts[:, 1] - gy) < 0.004) & (verts[:, 2] > -0.02) & (verts[:, 2] < 0.015)]
    if True:
        if len(V):
            out["bigonial_breadth"] = (V[:, 0].max() - V[:, 0].min()) * 1000
            if "neck_breadth" in out:
                out["neck_to_jaw_width"] = out["neck_breadth"] / out["bigonial_breadth"]
    # the hollow over the sternal notch between the two sternocleidomastoid heads
    y2 = c[1] - 0.07
    s = axial(verts, tris, y2)
    if len(s):
        center = np.array([0.0, 0.0])
        hits = rays_2d(s, center, np.radians(np.linspace(30, 150, 241)))
        front = np.array([h for h in hits if h is not None])
        left = front[front[:, 0] > 0.01]
        right = front[front[:, 0] < -0.01]
        if len(left) and len(right):
            pl = left[np.argmax(left[:, 1])]
            pr = right[np.argmax(right[:, 1])]
            midz = front[np.argmin(np.abs(front[:, 0]))][1]
            out["scm_front_hollow"] = ((pl[1] + pr[1]) / 2 - midz) * 1000


def judge(out):
    fails = 0
    lines = []
    for name, lo, hi, src in BANDS:
        v = out.get(name)
        if v is None:
            lines.append(f"{name:24s}   missing  FAIL  {src}")
            fails += 1
            continue
        ok = (lo is None or v >= lo) and (hi is None or v <= hi)
        fails += 0 if ok else 1
        band = f"[{'' if lo is None else lo:>6} .. {'' if hi is None else hi:<6}]"
        lines.append(f"{name:24s} {v:8.2f}  {band}  {'pass' if ok else 'FAIL'}  {src}")
    for k in sorted(out):
        if k not in {b[0] for b in BANDS}:
            lines.append(f"{k:24s} {out[k]:8.2f}  (not gated)")
    return fails, lines


def draw(plots, marks, path):
    from PIL import Image, ImageDraw
    w, h = 768, 400
    img = Image.new("RGB", (w, h), (250, 250, 250))
    dr = ImageDraw.Draw(img)
    panels = [("midline", plots.get("midline")), ("mid (35 deg)", plots.get("mid")), ("gonial (62 deg)", plots.get("gonial")), ("neck ring", plots.get("neck"))]
    pw = w // len(panels)
    for k, (name, poly) in enumerate(panels):
        dr.text((k * pw + 4, 4), name, fill=(0, 0, 0))
        if poly is None or not len(poly):
            continue
        x0 = k * pw + pw / 2
        sc = 2500.0
        cz, cy = (poly[:, 0].max() + poly[:, 0].min()) / 2, (poly[:, 1].max() + poly[:, 1].min()) / 2
        pts = [(x0 + (p[0] - cz) * sc, h / 2 - (p[1] - cy) * sc) for p in poly]
        dr.line(pts, fill=(40, 40, 160), width=2)
        if name == "midline":
            for m, p in marks.items():
                q = (x0 + (p[0] - cz) * sc, h / 2 - (p[1] - cy) * sc)
                dr.ellipse([q[0] - 3, q[1] - 3, q[0] + 3, q[1] + 3], fill=(200, 30, 30))
                dr.text((q[0] + 5, q[1] - 5), m, fill=(200, 30, 30))
    img.save(path)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--offset", nargs=3, type=float, default=[0.0, 1.535, 0.0599])
    ap.add_argument("--out")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args()
    verts, tris = load(os.path.abspath(a.doc))
    verts = verts - np.array(a.offset)
    # the region of interest only (speed): the head and neck
    keep = np.all((verts[tris][:, :, 1] > -0.16) & (verts[tris][:, :, 1] < 0.12), axis=1)
    tris = tris[keep]
    out, notes, plots = {}, [], {}
    prof = midline(verts, tris, notes)
    plots["midline"] = prof
    marks = chin_and_neck(prof, out, notes)
    pts = jaw_border(verts, tris, marks, out, notes, plots)
    neck(verts, tris, marks, pts, out, notes, plots)
    fails, lines = judge(out)
    if a.json:
        print(json.dumps({k: round(v, 3) for k, v in out.items()}))
    else:
        print("\n".join(lines))
        print("\n".join("note " + n for n in notes))
        print(f"{fails} of {len(BANDS)} checks fail")
    if a.out:
        os.makedirs(a.out, exist_ok=True)
        draw(plots, marks, os.path.join(a.out, "profile.png"))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
