"""ear_gate.py: check the ear's shape and the lower lid's contact against references.

Reads a mesh document (JSON, as `mesh_do` writes it) that holds the head template or a
body with the template placed on it, and prints one line per check (PASS or FAIL) and
the overall verdict. Exit code 0 when every check passes, 1 when one fails.

The checks (left ear, part `ear_l`; the template's +X side):
  outline     the ear's side-view silhouette against the traced reference
              (assets/source/head/ear_lateral.csv), after both are turned to the long
              axis and scaled to the same length, at the breadth scale that fits best
              (the breadth itself is the ANSUR II norm in face_measure): IoU and mean
              outline distance (mm).
  relief      the surface seen from the side, less a 4 mm blur (ridges +, grooves -),
              read at the reference's landmarks: helix rim over the top and back and none
              on the lobe; scapha groove; antihelix ridge with its superior and inferior
              crura round the fossa triangularis; the helix crus a ridge between the cymba
              (above) and the cavum (below); concha depth; tragus and antitragus over the
              cavum with the intertragic notch between them; the incisura anterior
              lower than the tragus and the crus root (the concha opens to the front;
              a ring closed round the front, as on the ring ear, fails it).
  front root  the side-view profile across the ear's attached front edge (tragus to helix
              crus): no groove deeper than 0.15 mm (a ring round the front root is a
              fault; the preauricular skin runs into the tragus and the crus).
  front seam  on the same rows, the mean curvature along the side view across the front
              edge: its largest ripple (departure from its own 1 mm blur) within 2 mm
              behind to 4 mm in front of the edge, as a share of the curvature render's
              colour range (the head's 95th percentile). A band along the front (a
              staircase of creases with no groove) is a ripple near 1.3.
  back        horizontal sections through the concha: the concha's back wall leaves the
              skull near square (cranioconchal angle), then the scapha and helix turn back
              (the ear is not a flat plate hinged at its front).
  lower lid   the lid margin over the eyeball within 0.5 mm of it, and the lid skin round
              the opening at least 0.05 mm in front of it (no ball through the lid).

Usage:
  python3 -I tools/character/head_template/ear_gate.py DOC.json [--offset X Y Z]
      [--scale X Y Z] [--png OUT.png] [--debug]
  --offset, --scale: the template's placement on a body (body = template * scale + offset).
  --debug: print the per-sector rim values, the back lines, the outline areas, the
           front seam's ripple per row and its worst points.
  --png: write a 768 x 384 overlay: the relief with both outlines and the landmarks (left),
         the sections behind the ear (right).
"""
import argparse
import csv
import json
import math
import os
import sys

import numpy as np
from scipy import ndimage

HERE = os.path.dirname(os.path.abspath(__file__))
REF = os.path.join(HERE, "..", "..", "..", "assets", "source", "head", "ear_lateral.csv")
EAR_LENGTH_MM = 64.0
PX = 0.25e-3  # raster pixel, metres
# front seam: the largest curvature ripple, as a share of the curvature render's colour range.
# The 2026-12-09 template (a band along the front in clay and curvature) read 1.30; stacked
# edge loops 1.40 to 1.51; the seam field (no band in clay) 0.61 to 0.69.
SEAM_RIPPLE = 0.8


def load(path, offset, scale):
    m = json.load(open(path))["mesh"]
    off, sc = np.array(offset), np.array(scale)
    ids = {v[0]: k for k, v in enumerate(m["vertices"])}
    pts = (np.array([v[1:4] for v in m["vertices"]]) - off) / sc
    faces = [[ids[c] for c in f[1]] for f in m["faces"]]
    parts = {p["name"]: {ids[v] for v in p["vertices"] if v in ids} for p in m["parts"]}
    return pts, faces, parts


def tris(faces, keep=None):
    out = []
    for f in faces:
        if keep is not None and not all(c in keep for c in f):
            continue
        for k in range(1, len(f) - 1):
            out.append((f[0], f[k], f[k + 1]))
    return np.array(out, dtype=int)


def raster(p2, t, h, origin, shape, vals=None):
    """z-buffer: for each pixel the largest h over the triangles that cover it (NaN: none).
    With vals (one row of values per vertex), also those values interpolated on that triangle."""
    img = np.full(shape, np.nan)
    out = None if vals is None else np.full(shape + (vals.shape[1],), np.nan)
    a, b, c = p2[t[:, 0]], p2[t[:, 1]], p2[t[:, 2]]
    for k in range(len(t)):
        tri = np.array([a[k], b[k], c[k]])
        lo = np.floor((tri.min(0) - origin) / PX).astype(int)
        hi = np.ceil((tri.max(0) - origin) / PX).astype(int)
        lo = np.maximum(lo, 0)
        hi = np.minimum(hi, [shape[1] - 1, shape[0] - 1])
        if (hi < lo).any():
            continue
        xs = origin[0] + (np.arange(lo[0], hi[0] + 1) + 0.5) * PX
        ys = origin[1] + (np.arange(lo[1], hi[1] + 1) + 0.5) * PX
        X, Y = np.meshgrid(xs, ys)
        v0, v1 = tri[1] - tri[0], tri[2] - tri[0]
        den = v0[0] * v1[1] - v1[0] * v0[1]
        if abs(den) < 1e-14:
            continue
        dx, dy = X - tri[0][0], Y - tri[0][1]
        u = (dx * v1[1] - v1[0] * dy) / den
        v = (v0[0] * dy - dx * v0[1]) / den
        inside = (u >= -1e-9) & (v >= -1e-9) & (u + v <= 1 + 1e-9)
        if not inside.any():
            continue
        hv = h[t[k, 0]] + u * (h[t[k, 1]] - h[t[k, 0]]) + v * (h[t[k, 2]] - h[t[k, 0]])
        sub = img[lo[1]:hi[1] + 1, lo[0]:hi[0] + 1]
        cur = np.where(np.isnan(sub), -np.inf, sub)
        if out is not None:
            win = inside & (hv > cur)
            va = vals[t[k, 0]]
            vv = va + u[..., None] * (vals[t[k, 1]] - va) + v[..., None] * (vals[t[k, 2]] - va)
            out[lo[1]:hi[1] + 1, lo[0]:hi[0] + 1][win] = vv[win]
        sub[inside] = np.maximum(cur, hv)[inside]
    return img if out is None else (img, out)


def normals_and_curvature(pts, t):
    """Per vertex: the area-weighted normal and the mean curvature (1/m, + convex) from the
    cotangent Laplacian over barycentric areas, as the curvature render computes it."""
    p = pts[t]
    fn = np.cross(p[:, 1] - p[:, 0], p[:, 2] - p[:, 0])
    nrm = np.zeros_like(pts)
    for i in range(3):
        np.add.at(nrm, t[:, i], fn)
    nrm /= np.maximum(np.linalg.norm(nrm, axis=1), 1e-18)[:, None]
    lap = np.zeros_like(pts)
    area = np.zeros(len(pts))
    a = 0.5 * np.linalg.norm(fn, axis=1)
    for i in range(3):
        j, l = (i + 1) % 3, (i + 2) % 3
        u, w = p[:, j] - p[:, i], p[:, l] - p[:, i]
        cot = (u * w).sum(1) / np.maximum(np.linalg.norm(np.cross(u, w), axis=1), 1e-18)
        e = (p[:, l] - p[:, j]) * cot[:, None]
        np.add.at(lap, t[:, j], e)
        np.add.at(lap, t[:, l], -e)
        np.add.at(area, t[:, i], a / 3.0)
    curv = -(lap * nrm).sum(1) / np.maximum(4.0 * area, 1e-18)
    return nrm, curv


def frame(mask_pts):
    """Centroid and long axis of a filled outline's points; (centre, up, forward)."""
    c = mask_pts.mean(0)
    w, v = np.linalg.eigh(np.cov((mask_pts - c).T))
    up = v[:, np.argmax(w)]
    if up[1] < 0:
        up = -up
    fwd = np.array([up[1], -up[0]])
    if fwd[0] < 0:
        fwd = -fwd
    return c, up, fwd


def poly_mask(poly, origin, shape):
    from matplotlib.path import Path
    ys, xs = np.mgrid[0:shape[0], 0:shape[1]]
    q = np.stack([origin[0] + (xs.ravel() + 0.5) * PX, origin[1] + (ys.ravel() + 0.5) * PX], 1)
    return Path(poly).contains_points(q).reshape(shape)


def reference():
    rows = [r for r in csv.reader(line for line in open(REF) if not line.startswith("#"))][1:]
    # photo: x forward, y down -> (forward, up)
    outline = np.array([[float(r[2]), -float(r[3])] for r in rows if r[0] == "outline"])
    marks = {r[1]: np.array([float(r[2]), -float(r[3])]) for r in rows if r[0] == "mark"}
    return outline, marks


def normalise(outline, extra, filled):
    """Express outline and points in ear units: centre 0, long axis up, length 1."""
    c, up, fwd = frame(filled)
    rot = lambda p: np.stack([(p - c) @ fwd, (p - c) @ up], -1)
    o = rot(outline)
    length = o[:, 1].max() - o[:, 1].min()
    aspect = (o[:, 0].max() - o[:, 0].min()) / length
    return o / length, {k: rot(v) / length for k, v in extra.items()}, (c, up, fwd, length, aspect)


def outline_of(mask, origin):
    """Boundary pixels of a mask, as points (metres), ordered by angle round the centre."""
    edge = mask & ~ndimage.binary_erosion(mask)
    ys, xs = np.nonzero(edge)
    p = np.stack([origin[0] + (xs + 0.5) * PX, origin[1] + (ys + 0.5) * PX], 1)
    c = p.mean(0)
    return p[np.argsort(np.arctan2(p[:, 1] - c[1], p[:, 0] - c[0]))]


def poly_dist(a, b):
    """Mean distance from each point of a to the polyline b (closed)."""
    b2 = np.vstack([b, b[:1]])
    s0, s1 = b2[:-1], b2[1:]
    d = s1 - s0
    L = (d * d).sum(1) + 1e-18
    out = []
    for p in a:
        t = np.clip(((p - s0) * d).sum(1) / L, 0, 1)
        q = s0 + t[:, None] * d
        out.append(np.sqrt(((q - p) ** 2).sum(1)).min())
    return np.array(out)


def theil_sen(pts):
    """The median slope over all point pairs (robust to a few stray points)."""
    s = [(pts[j, 1] - pts[i, 1]) / (pts[j, 0] - pts[i, 0]) for i in range(len(pts)) for j in range(i + 1, len(pts)) if pts[j, 0] != pts[i, 0]]
    return float(np.median(s)) if s else float("nan")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--offset", type=float, nargs=3, default=[0.0, 0.0, 0.0])
    ap.add_argument("--scale", type=float, nargs=3, default=[1.0, 1.0, 1.0])
    ap.add_argument("--png", help="write the relief and sections overlay (768 x 384 PNG) here")
    ap.add_argument("--debug", action="store_true", help="print the per-sector rim values, the back lines and the outline areas")
    a = ap.parse_args()
    pts, faces, parts = load(a.doc, a.offset, a.scale)
    ear = parts["ear_l"]
    results = []

    def check(name, value, ok, unit=""):
        results.append(ok)
        print(f"{'PASS' if ok else 'FAIL'}  {name:28s} {value:8.2f} {unit}")

    # ---- side view: (z forward, y up), height = x ---------------------------------
    ear_t = tris(faces, ear)
    ev = np.array(sorted(ear))
    lo = pts[ev][:, [2, 1]].min(0) - 0.012
    hi = pts[ev][:, [2, 1]].max(0) + 0.012
    shape = (int((hi[1] - lo[1]) / PX) + 1, int((hi[0] - lo[0]) / PX) + 1)
    p2 = pts[:, [2, 1]]
    near = {k for k in range(len(pts)) if (lo - 0.015 <= p2[k]).all() and (p2[k] <= hi + 0.015).all() and pts[k, 0] > 0.0}
    all_t = tris(faces, near)
    height = raster(p2, all_t, pts[:, 0], lo, shape)
    ear_mask = ~np.isnan(raster(p2, ear_t, pts[:, 0], lo, shape))
    # the ear as seen: its faces where they stand more than 0.8 mm off the skin round the
    # ear (flush skin rings that belong to the ear part are not the ear's outline)
    skin_px = ~np.isnan(height) & ~ndimage.binary_dilation(ear_mask, iterations=int(2e-3 / PX))
    near_px = ndimage.binary_dilation(ear_mask, iterations=int(10e-3 / PX)) & skin_px
    sy, sx = np.nonzero(near_px)
    sk = np.linalg.lstsq(np.stack([np.ones_like(sx), sx, sy], 1).astype(float), height[sy, sx], rcond=None)[0]
    Yg, Xg = np.mgrid[0:shape[0], 0:shape[1]]
    ear_mask &= np.nan_to_num(height - (sk[0] + sk[1] * Xg + sk[2] * Yg), nan=0.0) > 0.8e-3
    ear_mask = ndimage.binary_opening(ear_mask, iterations=2)
    lab, n = ndimage.label(ear_mask)
    if n > 1:
        ear_mask = lab == (1 + int(np.argmax(ndimage.sum(ear_mask, lab, range(1, n + 1)))))
    ear_mask = ndimage.binary_closing(ear_mask, iterations=2)
    ear_mask = ndimage.binary_fill_holes(ear_mask)
    ys, xs = np.nonzero(ear_mask)
    filled = np.stack([lo[0] + (xs + 0.5) * PX, lo[1] + (ys + 0.5) * PX], 1)
    m_out = outline_of(ear_mask, lo)
    m_norm, _, (mc, mup, mfwd, mlen, m_aspect) = normalise(m_out, {}, filled)

    # the reference, in ear units, then placed on the model's frame
    r_out, r_marks = reference()
    from matplotlib.path import Path
    rgrid = np.mgrid[r_out[:, 0].min():r_out[:, 0].max():4.0, r_out[:, 1].min():r_out[:, 1].max():4.0].reshape(2, -1).T
    r_fill = rgrid[Path(r_out).contains_points(rgrid)]
    r_norm, r_mk, (_, _, _, _, r_aspect) = normalise(r_out, r_marks, r_fill)
    # the reference is one person's ear; the template keeps the ANSUR II breadth (gated by
    # face_measure), so the outline is compared at the same length and the best breadth
    best = (-1.0, 1.0)
    for wide in np.linspace(0.85, 1.35, 26):
        rm = np.array([mc + (q[0] * wide * mfwd + q[1] * mup) * mlen for q in r_norm])
        msk = poly_mask(rm, lo, shape)
        best = max(best, ((ear_mask & msk).sum() / max((ear_mask | msk).sum(), 1), wide))
    iou, wide = best
    r_model = np.array([mc + (q[0] * wide * mfwd + q[1] * mup) * mlen for q in r_norm])
    marks = {k: mc + (q[0] * wide * mfwd + q[1] * mup) * mlen for k, q in r_mk.items()}
    r_mask = poly_mask(r_model, lo, shape)
    scale_mm = EAR_LENGTH_MM / mlen * 1e-3  # model metres -> mm at a 64 mm ear
    dist = 0.5 * (poly_dist(m_out[::3], r_model).mean() + poly_dist(r_model, m_out).mean()) * scale_mm * 1e3
    if a.debug:
        print("areas px: model %d ref %d both %d; breadth scale %.2f" % (ear_mask.sum(), r_mask.sum(), (ear_mask & r_mask).sum(), wide))
    check("outline IoU", iou, iou >= 0.90)
    check("outline mean distance", dist, dist <= 1.2, "mm")

    # ---- relief: height over the ear's plane, less a 4 mm blur -----------------------
    hv = np.where(ear_mask, height, np.nan)
    ys, xs = np.nonzero(ear_mask & ~np.isnan(height))
    A = np.stack([np.ones_like(xs), xs, ys], 1).astype(float)
    coef = np.linalg.lstsq(A, height[ys, xs], rcond=None)[0]
    Y, X = np.mgrid[0:shape[0], 0:shape[1]]
    rel = hv - (coef[0] + coef[1] * X + coef[2] * Y)
    filled_rel = np.where(np.isnan(rel), 0.0, rel)
    w = ndimage.gaussian_filter(np.isfinite(rel).astype(float), 4e-3 / PX)
    blur = ndimage.gaussian_filter(filled_rel, 4e-3 / PX) / np.maximum(w, 1e-6)
    bp = (rel - blur) * 1e3  # mm
    relmm = rel * 1e3

    def at(name, r_mm=2.5, how="max", img=None):
        img = bp if img is None else img
        q = marks[name]
        cx, cy = (q - lo) / PX
        rr = r_mm * 1e-3 / PX * (mlen / (EAR_LENGTH_MM * 1e-3))
        y0, y1 = int(max(cy - rr, 0)), int(min(cy + rr + 1, shape[0]))
        x0, x1 = int(max(cx - rr, 0)), int(min(cx + rr + 1, shape[1]))
        win = img[y0:y1, x0:x1]
        gy, gx = np.mgrid[y0:y1, x0:x1]
        win = np.where((gx - cx) ** 2 + (gy - cy) ** 2 <= rr * rr, win, np.nan)
        if np.isnan(win).all():
            return float("nan")
        return float(np.nanmax(win) if how == "max" else np.nanmin(win) if how == "min" else np.nanmean(win))

    # helix rim: band 1.5 mm inside the model outline, top and back arc vs lobe
    dt = ndimage.distance_transform_edt(ear_mask) * PX * scale_mm * 1e3
    band = ear_mask & (dt > 0.8) & (dt < 3.0)
    bys, bxs = np.nonzero(band)
    bq = np.stack([lo[0] + (bxs + 0.5) * PX, lo[1] + (bys + 0.5) * PX], 1)
    bn = np.stack([(bq - mc) @ mfwd, (bq - mc) @ mup], 1) / mlen
    topback = (bn[:, 1] > -0.05) & (bn[:, 0] < 0.12)  # upper back of the ear's long axis
    lobe = bn[:, 1] < -0.36
    # rim score per angle: the band's max ridge in 10-degree sectors round the top and back
    ang = np.degrees(np.arctan2(bn[:, 1], bn[:, 0]))
    sectors = []
    for s0 in range(60, 200, 10):
        sel = topback & (ang >= s0) & (ang < s0 + 10)
        if sel.any():
            sectors.append(np.nanmax(bp[bys[sel], bxs[sel]]))
    if a.debug:
        print("rim sectors (60..200 by 10):", " ".join(f"{v:.2f}" for v in sectors))
    rim_share = float(np.mean(np.array(sectors) > 0.35)) if sectors else 0.0
    check("helix rim top and back", rim_share, rim_share >= 0.85, "share of sectors")

    # the lobe: no rolled rim. The ridge along its edge band (0.8 to 3 mm in) against
    # its inside (3.5 to 6 mm in): a rim stands above the inside; a soft lobe does not
    inner_band = ear_mask & (dt > 3.5) & (dt < 6.0)
    iys, ixs = np.nonzero(inner_band)
    iq = np.stack([lo[0] + (ixs + 0.5) * PX, lo[1] + (iys + 0.5) * PX], 1)
    i_lobe = ((iq - mc) @ mup) / mlen < -0.36
    if lobe.any() and i_lobe.any():
        lobe_rim = float(np.nanmedian(bp[bys[lobe], bxs[lobe]]) - np.nanmedian(bp[iys[i_lobe], ixs[i_lobe]]))
    else:
        lobe_rim = float("nan")
    check("lobe rimless (edge - inside)", lobe_rim, lobe_rim <= 0.2, "mm")
    scapha = at("scapha", 2.5, "min")
    check("scapha groove", scapha, scapha <= -0.35, "mm")
    ah = min(at("antihelix", 2.5), at("antihelix_low", 2.5))
    check("antihelix ridge", ah, ah >= 0.35, "mm")
    sup, inf, fos = at("superior_crus", 2.5), at("inferior_crus", 2.5), at("fossa", 2.5, "min")
    check("superior crus ridge", sup, sup >= 0.3, "mm")
    check("inferior crus ridge", inf, inf >= 0.3, "mm")
    check("fossa triangularis groove", fos, fos <= -0.3, "mm")
    crus = at("helix_crus", 2.5, "max", relmm)
    cym, cav = at("cymba", 2.5, "min", relmm), at("cavum", 3.0, "min", relmm)
    check("helix crus over cymba", crus - cym, crus - cym >= 1.5, "mm")
    check("helix crus over cavum", crus - cav, crus - cav >= 2.0, "mm")
    ah_top = max(at("antihelix", 3.0, "max", relmm), at("antihelix_low", 3.0, "max", relmm))
    check("concha depth (antihelix-cavum)", ah_top - cav, ah_top - cav >= 7.0, "mm")
    # the concha is a bowl with a floor, not a funnel: the area within 2.5 mm of the
    # cavum's deepest point, connected to it
    q = marks["cavum"]
    cx, cy = ((q - lo) / PX).astype(int)
    floor_mask = ear_mask & (np.nan_to_num(relmm, nan=1e9) <= cav + 2.5)
    lab, _ = ndimage.label(floor_mask)
    win = lab[max(cy - 12, 0):cy + 13, max(cx - 12, 0):cx + 13]
    ids = [v for v in np.unique(win) if v]
    px_mm2 = (PX * scale_mm * 1e3) ** 2
    floor_area = sum((lab == v).sum() for v in ids) * px_mm2
    check("concha floor area", floor_area, floor_area >= 50.0, "mm2")
    tr, at_, notch = at("tragus", 2.5, "max", relmm), at("antitragus", 2.5, "max", relmm), at("intertragic_notch", 2.0, "min", relmm)
    check("tragus over cavum", tr - cav, tr - cav >= 4.0, "mm")
    check("antitragus over cavum", at_ - cav, at_ - cav >= 3.0, "mm")
    # the concha opens to the front between the tragus and the crus root; a ring
    # round the whole ear (the rings-round-a-funnel ear) closes it with a ridge
    inc = at("incisura_anterior", 2.0, "min", relmm)
    check("incisura anterior (open front)", min(tr, crus) - inc, min(tr, crus) - inc >= 1.5, "mm")
    check("intertragic notch", min(tr, at_) - notch, min(tr, at_) - notch >= 1.5, "mm")

    # ---- front root: the ear runs into the cheek with no ring ---------------------------
    # On each row from the tragus up past the helix crus, the side-view profile
    # (height against z) from 4 mm in front of the traced ear's front edge to 2 mm behind it,
    # in 0.5 mm steps: the deepest groove (a low point with higher ground on both sides).
    # The ring round the root on the 2026-12-09 ears was a 0.3 to 0.7 mm groove; the
    # preauricular skin runs into the tragus and the crus with none.
    front_turn, front_at = 0.0, None
    y_lo = marks["tragus"][1]
    y_hi = marks["helix_crus"][1] + 4e-3 * mlen / (EAR_LENGTH_MM * 1e-3)
    for row in range(int((y_lo - lo[1]) / PX), int((y_hi - lo[1]) / PX) + 1, 4):
        cols = np.nonzero(r_mask[row])[0]  # the traced ear's front edge on this row
        if not len(cols):
            continue
        zf = lo[0] + (cols.max() + 0.5) * PX
        zs = np.arange(zf - 2e-3, zf + 4e-3 + 1e-9, 0.5e-3)
        ix = ((zs - lo[0]) / PX).astype(int)
        if ix.min() < 0 or ix.max() >= shape[1]:
            continue
        h = height[row, ix]
        if np.isnan(h).any():
            continue
        # a groove: a low point with higher ground on both sides of it
        left = np.maximum.accumulate(h)
        right = np.maximum.accumulate(h[::-1])[::-1]
        turn = float((np.minimum(left, right) - h).max() * 1e3)
        if turn > front_turn:
            front_turn, front_at = turn, (zf, lo[1] + (row + 0.5) * PX)
            front_prof = " ".join("%.1f" % (v * 1e3) for v in h)
    if a.debug and front_at:
        print("front root deepest groove %.2f mm at z %.1f y %.1f mm; heights back to front: %s" % (front_turn, front_at[0] * 1e3, front_at[1] * 1e3, front_prof))
    check("front root: no groove round it", front_turn, front_turn <= 0.15, "mm")

    # ---- front seam: the cheek runs into the tragus and the crus with no edge ------------
    # A soft band along the front attachment is a curvature ripple, not a groove: stacked
    # loops at the edge made a staircase of convex and concave lines 0.5 mm apart. On the
    # rows above (1 mm apart), the mean curvature (as the curvature render computes it)
    # every 0.5 mm along the side view from 4 mm behind the traced front edge to 8 mm in
    # front of it; the ripple is its largest departure from its own 1 mm blur within 2 mm
    # behind to 4 mm in front of the edge, as a share of the render's colour range (the
    # head's 95th percentile of |curvature|; part `head` when the head sits on a body). A share
    # near 1 draws a full-colour stripe.
    nrm, curv = normals_and_curvature(pts, tris(faces))
    head_v = sorted(parts["head"]) if "head" in parts else slice(None)  # the head alone when it sits on a body
    k_range = float(np.percentile(np.abs(curv[head_v]), 95))
    _, nk = raster(p2, all_t, pts[:, 0], lo, shape, np.column_stack([nrm, curv]))
    seam, seam_at, rows_ = 0.0, None, []
    for row in range(int((y_lo - lo[1]) / PX), int((y_hi - lo[1]) / PX) + 1, 4):
        cols = np.nonzero(r_mask[row])[0]
        if not len(cols):
            continue
        zf = lo[0] + (cols.max() + 0.5) * PX
        zs = np.arange(zf - 4e-3, zf + 8e-3 + 1e-9, 0.5e-3)
        ix = ((zs - lo[0]) / PX).astype(int)
        if ix.min() < 0 or ix.max() >= shape[1]:
            continue
        kv = nk[row, ix, 3]
        if np.isnan(kv).any():
            continue
        rip = np.abs(kv - ndimage.gaussian_filter1d(kv, 2.0, mode="nearest"))[4:17].max() / k_range
        rows_.append("%.1f:%.2f" % ((lo[1] + (row + 0.5) * PX) * 1e3, rip))
        if a.debug and rip > 0.5:
            rr_ = np.abs(kv - ndimage.gaussian_filter1d(kv, 2.0, mode="nearest")) / k_range
            for j in np.nonzero(rr_[4:17] > 0.5)[0] + 4:
                print("seam spike y %.1f z %.1f (edge %+.1f mm) x %.2f mm: ripple %.2f curv %.0f" % ((lo[1] + (row + 0.5) * PX) * 1e3, zs[j] * 1e3, (zs[j] - zf) * 1e3, height[row, ix[j]] * 1e3, rr_[j], kv[j]))
        if rip > seam:
            seam, seam_at = float(rip), (zf, lo[1] + (row + 0.5) * PX)
            seam_prof = " ".join("%.0f" % v for v in kv)
    if a.debug and seam_at:
        print("front seam rows (y mm: ripple): " + " ".join(rows_))
        print("front seam: colour range %.0f 1/m; worst ripple at z %.1f y %.1f mm; curvature back to front: %s" % (k_range, seam_at[0] * 1e3, seam_at[1] * 1e3, seam_prof))
    check("front seam: no ripple at edge", seam, seam <= SEAM_RIPPLE, "of range")

    # ---- back: horizontal sections through the concha ---------------------------------
    sections = []
    walls = []
    for name in ("cavum", "cymba"):
        y0 = marks[name][1]
        segs = []
        for f in faces:
            P = pts[f]
            hit = []
            for k in range(len(f)):
                p, q = P[k], P[(k + 1) % len(f)]
                if (p[1] - y0) * (q[1] - y0) < 0:
                    t = (y0 - p[1]) / (q[1] - p[1])
                    hit.append(p + t * (q - p))
            if len(hit) == 2:
                nrm = np.zeros(3)
                for k in range(len(f)):  # Newell normal (outward: the template winds outward)
                    a_, b_ = P[k], P[(k + 1) % len(f)]
                    nrm += np.cross(a_, b_)
                nrm /= max(np.linalg.norm(nrm), 1e-12)
                segs.append((hit[0], hit[1], all(c in ear for c in f), nrm[0] < -0.3 or nrm[2] < -0.3))
        # points every 0.2 mm along the section's segments
        sp, is_ear, facing_back = [], [], []
        for p, q, e, bk in segs:
            n = max(int(np.linalg.norm(q - p) / 2e-4), 1)
            for t in np.linspace(0, 1, n + 1):
                sp.append(p + t * (q - p))
                is_ear.append(e)
                facing_back.append(bk)
        sp, is_ear, facing_back = np.array(sp), np.array(is_ear), np.array(facing_back)
        zmin, zmax = sp[is_ear][:, 2].min(), sp[is_ear][:, 2].max()
        # the skull line: the skin 2 to 12 mm in front of and behind the ear
        near_skin = (~is_ear) & (sp[:, 0] > 0.03)
        skin = sp[near_skin & (((sp[:, 2] < zmin - 0.002) & (sp[:, 2] > zmin - 0.012)) | ((sp[:, 2] > zmax + 0.002) & (sp[:, 2] < zmax + 0.012)))]
        if len(skin) < 3:
            walls.append((float("nan"), float("nan")))
            continue
        b, a0 = np.polyfit(skin[:, 2], skin[:, 0], 1)  # the skull behind the ear: x = a0 + b z
        k = math.hypot(1.0, b)
        ep = sp[is_ear & facing_back]  # the ear's back surface (faces turned to the head or the back)
        d = (ep[:, 0] - a0 - b * ep[:, 2]) / k  # distance off the skull line
        along = (-ep[:, 2] - b * (ep[:, 0] - a0)) / k  # how far back along the skull
        # only the ear behind the concha's middle (the tragus's inner face also faces back)
        behind = along >= -marks[name][0] + 2e-3
        d, along = d[behind], along[behind]
        back = []
        for d0 in np.arange(0.5, 32.0, 0.5) * 1e-3:
            sel = np.abs(d - d0) < 0.3e-3
            if sel.any():
                back.append((d0, along[sel].max()))
        back = np.array(back)
        if a.debug:
            print(name, "back line (mm off skull, mm back):", " ".join(f"{a*1e3:.1f}:{b*1e3:.1f}" for a, b in back))
        sections.append((segs, a0, b, name))
        if len(back) < 10:
            walls.append((float("nan"), float("nan")))
            continue
        # the back wall 3 to 10 mm off the skull, and the outer 6 mm of the ear
        w = back[(back[:, 0] >= 3e-3) & (back[:, 0] <= 12e-3)]
        g = theil_sen(w)  # metres back per metre out
        # the scapha and helix behind the wall: from 12 mm out (or 10 mm inside the
        # tip) to the ear's most posterior point (past it the helix curls forward)
        d_far = back[np.argmax(back[:, 1]), 0]
        o = back[(back[:, 0] >= max(12e-3, d_far - 10e-3)) & (back[:, 0] <= d_far)]
        g2 = theil_sen(o) if len(o) >= 3 else float("nan")
        inner = math.degrees(math.atan2(1.0, g))  # 90: square off the skull
        outer = math.degrees(math.atan2(1.0, g2))
        walls.append((inner, inner - outer))
    cc, turn = walls[0]
    check("cranioconchal angle (cavum)", cc, 65.0 <= cc <= 115.0, "deg")
    check("scaphoconchal turn (cavum)", turn, turn >= 35.0, "deg")

    # ---- the lids against the eyeball ---------------------------------------------------
    ball = np.array([pts[k] for k in parts.get("eyeball_l", ())])
    margin = np.array([pts[k] for k in parts.get("eye_l_margin", ())])
    if len(ball) and len(margin):
        c = ball.mean(0)
        r = float(np.median(np.linalg.norm(ball - c, axis=1)))
        radial = np.hypot(margin[:, 0] - c[0], margin[:, 1] - c[1])
        over = radial <= r - 0.5e-3  # margin in front of the eyeball (not the canthal corners)
        gap = np.linalg.norm(margin - c, axis=1) - r
        lower = over & (margin[:, 1] < c[1])
        check("lower lid gap (max)", gap[lower].max() * 1e3, gap[lower].max() <= 0.5e-3, "mm")
        check("lid margin gap (max)", gap[over].max() * 1e3, gap[over].max() <= 0.5e-3, "mm")
        # the lid skin round the opening stays in front of the eyeball (no ball through the lid)
        from matplotlib.path import Path
        order = np.argsort(np.arctan2(margin[:, 1] - c[1], margin[:, 0] - c[0]))
        opening = Path(margin[order][:, :2])
        lid = np.array([pts[k] for k in parts.get("eye_l_rim", ()) - parts.get("eye_l_margin", set())])
        rad = np.hypot(lid[:, 0] - c[0], lid[:, 1] - c[1])
        sel = (rad < r) & (lid[:, 2] > c[2]) & ~opening.contains_points(lid[:, :2])
        clear = (np.linalg.norm(lid[sel] - c, axis=1) - r).min()
        check("lid skin over the eyeball (min)", clear * 1e3, clear >= 0.05e-3, "mm")

    ok = all(results)
    print(f"{'PASS' if ok else 'FAIL'}  ear gate: {sum(results)} of {len(results)} checks pass")
    if a.png:
        draw(a.png, bp, ear_mask, lo, m_out, r_model, marks, sections)
    sys.exit(0 if ok else 1)


def draw(path, bp, mask, lo, m_out, r_model, marks, sections):
    from PIL import Image, ImageDraw
    h, w = bp.shape
    rgb = np.zeros((h, w, 3), np.uint8) + 25
    v = np.clip(np.nan_to_num(bp) / 1.5, -1, 1)
    rgb[..., 0] = np.where(mask, 128 + 127 * np.maximum(v, 0) - 60 * np.maximum(-v, 0), 25)
    rgb[..., 1] = np.where(mask, 110 - 40 * np.abs(v), 25)
    rgb[..., 2] = np.where(mask, 128 + 127 * np.maximum(-v, 0) - 60 * np.maximum(v, 0), 25)
    im = Image.fromarray(rgb[::-1, ::-1])  # y up; forward to the left (as the side render)
    S = 384 / max(h, w)
    im = im.resize((int(w * S), int(h * S)))
    d = ImageDraw.Draw(im)
    to = lambda q: ((w - (q[0] - lo[0]) / PX) * S, (h - (q[1] - lo[1]) / PX) * S)
    d.line([to(q) for q in r_model] + [to(r_model[0])], fill=(255, 60, 60), width=2)
    d.point([to(q) for q in m_out], fill=(80, 255, 80))
    for k, q in marks.items():
        x, y = to(q)
        d.ellipse([x - 3, y - 3, x + 3, y + 3], outline=(255, 255, 0))
        d.text((x + 4, y - 6), k[:10], fill=(255, 255, 0))
    d.text((4, 4), "relief (red ridge, blue groove); red ref, green model", fill=(255, 255, 255))
    canvas = Image.new("RGB", (768, 384), (15, 15, 15))
    canvas.paste(im, (0, 0))
    d2 = ImageDraw.Draw(canvas)
    for i, (segs, a0, b, name) in enumerate(sections):
        ox = 384 + i * 192
        zc = np.mean([p[2] for p, q, e, bk in segs if e])
        sc = 192 / 0.045
        to = lambda p: (ox + 96 - (p[2] - zc) * sc, 330 - (p[0] - 0.04) * sc)  # forward to the left, lateral up
        for p, q, e, bk in segs:
            if abs(p[2] - zc) < 0.022 and p[0] > 0.035:
                d2.line([to(p), to(q)], fill=((255, 120, 0) if bk else (255, 220, 0)) if e else (150, 150, 150), width=1)
        d2.text((ox + 4, 8), f"{name} section, top view", fill=(255, 255, 255))
        d2.text((ox + 4, 20), "front left, out up", fill=(200, 200, 200))
    canvas.save(path)
    print(path)


if __name__ == "__main__":
    main()
