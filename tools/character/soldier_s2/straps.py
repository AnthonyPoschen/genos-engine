"""Soldier v2 S2: MOLLE webbing, pouch straps, belt loops and the holster's
leg strap, as low cage parts laid on the dressed document.

Two steps, because the pouches seat on the webbing:

- `bands`: one row of MOLLE webbing (25 mm, 2 mm thick, 2.5 mm over the
  carrier) under the lower edge of each MOLLE pouch, 12 mm past each side.
  Part `molle_<item>`, a child of the pouch (a strap that runs under the
  carrier's own webbing cannot be judged by layer_check), no wider than the
  pouch for the three magazine pouches side by side. The hydration carrier
  and the admin pouch have theirs at their top edge; the side pouches have
  none (no row fits on the cummerbund under or over them). Run after pouches.py places the
  pouches and before conform.py seats them.
- `straps`: on each MOLLE pouch two straps (25 mm, 1.5 mm) come out of the
  pouch's lower edge, run down over the webbing row, round its lower edge and
  up behind it. The dump pouch and the holster hang on the belt by a loop that
  runs over the belt's front and over its top to the belt's inner edge; the holster
  also has a strap from the belt down to its top and a leg strap round the
  thigh. Part `strap_<item>`, a child of the item. Run after conform.py.

Every strip is a sheet whose normal points away from what it wraps (outer
face); the step list solidifies it inward. Distances along a strip are
measured from the surface under it (the carrier, or the coat under the belt),
cast along the item's outward axis. Writes one document per part into KITDIR
and a step list that imports, solidifies and colours them.
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import docgen  # noqa: E402
import layer_gaps as L  # noqa: E402

# item: (base surface parts, outward axis, MOLLE pouch)
# Only silhouette straps are geometry (SPEC "Straps"): MOLLE webbing, pouch
# straps and belt loops go to the S4 sculpt and the bake. `bands` and the MOLLE
# branch stay for a later option.
ITEMS = {
    "holster": ("belt,coat,trousers", [-1, 0, 0], False),
}
WEB = 0.025       # webbing and strap width
BAND_GAP = 0.0040  # webbing inner face over the carrier (room for a strap behind it)
BAND_T = 0.002     # webbing thickness
STRAP_T = 0.0015   # strap thickness
CLEAR = 0.0008     # strap inner face over what it lies on


class Scene:
    def __init__(self, path):
        self.ids, self.pos, self.index, self.faces, self.parts = L.load(path)

    def tris(self, names, skip=("molle_", "strap_")):
        """Triangles of the named parts and their children, less the webbing
        and straps (a strap's base is the carrier under the webbing)."""
        drop = set()
        for n, p in self.parts.items():
            if n.startswith(skip):
                drop |= {self.index[v] for v in p["vertices"]}
        cs = []
        for n in names.split(","):
            if n in self.parts:
                cs += [c for c in L.part_faces(self.index, self.faces, self.parts, n)[0] if not all(v in drop for v in c)]
        return self.pos[L.tris(cs)] if cs else np.zeros((0, 3, 3))

    def verts(self, name):
        return self.pos[sorted(self.index[v] for v in L.tree(self.parts, name))]


def cast_out(tri, pts, n, far=0.25):
    """The surface height along n under each point: cast from far out along -n."""
    pts = np.atleast_2d(pts)
    o = pts + n[None] * far
    hit, _ = L.ray_hits(o, np.repeat(-n[None], len(pts), 0), tri, 2 * far)
    return (o - n[None] * hit[:, None]) @ n


# MOLLE items whose straps and webbing are at the top edge (a hydration
# carrier hangs from its top)
TOP_EDGE = {"back", "pouch_admin"}
# items that share one webbing row (the three magazine pouches side by side)
SHARED_BAND = {}
SIDE_BY_SIDE = {"pouch_front_l", "pouch_front_c", "pouch_front_r"}


def frame(scene, item, axis):
    """The item's vertices, centre, outward axis n, `up` (toward the strap
    edge's opposite: the straps are at the -up edge) and width axis w."""
    v = scene.verts(item)
    _, _, vt = np.linalg.svd(v - v.mean(axis=0))
    ax = np.asarray(axis, float)
    n = vt[2] if vt[2] @ ax > 0 else -vt[2]
    if n @ ax < np.cos(np.radians(30)):
        n = ax  # a seated item bent round a thigh is as wide as it is deep: keep the axis
    up = np.array([0.0, 1.0, 0.0]) - n[1] * n
    up /= np.linalg.norm(up)
    if item in TOP_EDGE:
        up = -up
    w = np.cross(up, n)
    c = v.mean(axis=0)
    return v, c, n, up, w


def ribbon(rails, outward):
    """Two rails of points (k, 3) -> quads wound with their normal along `outward`
    (one vector, or one per quad)."""
    a, b = rails
    k = len(a)
    pts = np.concatenate([a, b])
    quads = [[i, i + 1, k + i + 1, k + i] for i in range(k - 1)]
    out = np.asarray(outward, float)
    p0, p1, p3 = pts[quads[0][0]], pts[quads[0][1]], pts[quads[0][3]]
    fn = np.cross(p1 - p0, p3 - p0)
    o = out if out.ndim == 1 else out[0]
    if fn @ o < 0:
        quads = [q[::-1] for q in quads]
    return pts, quads


def path_points(base_tri, origin, n, up, w, path, offset_w):
    """Points of a strap path [(s down from origin along -up, d over the base)]."""
    out = []
    for s, d in path:
        p = origin - up * s + w * offset_w
        # the highest base within 4 mm along the strap, so it rides over a hem's edge
        hs = cast_out(base_tri, np.array([p + up * e for e in (-0.004, 0.0, 0.004)]), n, far=0.10)
        h = np.nanmax(np.where(np.isfinite(hs), hs, np.nan)) if np.isfinite(hs).any() else origin @ n
        out.append(p + n * (h - p @ n + d))
    return np.array(out)


def strap(base_tri, origin, n, up, w, path, centre_w):
    rails = [path_points(base_tri, origin, n, up, w, path, centre_w + sw * WEB / 2) for sw in (-1, 1)]
    return ribbon(rails, n)


def bands(scene, kitdir):
    cmds = []
    done = set()
    for item, (base, axis, molle) in ITEMS.items():
        if not molle or item not in scene.parts:
            continue
        group = SHARED_BAND.get(item, item)
        if group in done:
            continue
        done.add(group)
        members = [k for k in ITEMS if SHARED_BAND.get(k, k) == group and k in scene.parts]
        # the frame of the middle member (an outer one is turned to the plate's curve)
        mid = members[len(members) // 2]
        v, c, n, up, w = frame(scene, mid, ITEMS[mid][1])
        v = np.concatenate([scene.verts(k) for k in members])
        c = v.mean(axis=0)
        base_t = scene.tris(base)
        bottom = (v - c) @ up
        width = (v - c) @ w
        y0 = bottom.min() + 0.005 - WEB / 2  # band centre, 5 mm under the pouch's lower edge
        over = 0.0 if item in SIDE_BY_SIDE else 0.012
        us = np.linspace(width.min() - over, width.max() + over, 9)
        rows = []
        for dv in (-WEB / 2, WEB / 2):
            ps = np.array([c + up * (y0 + dv) + w * u for u in us])
            h = cast_out(base_t, ps, n)
            ok = np.isfinite(h)
            if not ok.any():
                h[:] = c @ n
            else:  # a ray past the carrier's edge: the nearest column's height
                h = np.interp(np.arange(len(h)), np.nonzero(ok)[0], h[ok])
            rows.append(ps + n[None] * (h - ps @ n + BAND_GAP + BAND_T)[:, None])
        pts, quads = ribbon(rows, n)
        name = "molle_" + group
        doc = docgen.Doc(name)
        doc.add(None, pts, quads)
        path = os.path.join(kitdir, name + ".json")
        doc.write(path)
        # the row is a child of its (middle) pouch: a strap that passes under
        # the carrier's own webbing cannot be judged by a layer check
        cmds += [{"command": "import_document", "path": path, "part": name, "parent": mid},
                 {"command": "select", "mode": "face", "by": "part", "name": name},
                 {"command": "select_solidify", "thickness": BAND_T},
                 {"command": "set_part_material", "name": name, "material": "nylon_webbing"}]
        print(f"{name}: {len(quads)} quads, centre {np.round(c + up * y0, 3).tolist()}")
    return cmds


def belt_span(scene, pts, n):
    """Per point: the belt's outer and inner heights along n (inf when no belt)."""
    belt = scene.tris("belt")
    far = 0.06
    o = pts + n[None] * far
    d = np.repeat(-n[None], len(pts), 0)
    h1, _ = L.ray_hits(o, d, belt, 2 * far)
    o2 = o - n[None] * (h1[:, None] + 1e-4)
    h2, _ = L.ray_hits(np.where(np.isfinite(o2), o2, o), d, belt, 0.05)
    return (o @ n) - h1, (o @ n) - h1 - 1e-4 - h2


def belt_top(scene, x0, n, up, w, centre_w):
    """Height (along up, from x0) of the belt's top edge under a strap column."""
    for s in np.arange(0.35, -0.10, -0.001):
        p = x0 + up * s + w * centre_w
        bo, _ = belt_span(scene, p[None], n)
        if np.isfinite(bo[0]):
            return s
    return None


def straps(scene, kitdir):
    cmds = []
    for item, (base, axis, molle) in ITEMS.items():
        if item not in scene.parts:
            continue
        v, c, n, up, w = frame(scene, item, axis)
        base_t = scene.tris(base)
        width = (v - c) @ w
        bottom = ((v - c) @ up).min()
        top = ((v - c) @ up).max()
        pieces = []
        if molle:
            # the band under the pouch's lower edge, as bands() laid it
            y_band_low = bottom + 0.005 - WEB  # the band's lower edge
            front = BAND_GAP + BAND_T + CLEAR + STRAP_T  # sheet over the band's front
            behind = CLEAR  # sheet under the band, normal toward the carrier
            s0 = -(bottom + 0.004)  # 4 mm up inside the pouch, over the webbing
            s_b = -y_band_low
            path = ([(s, front) for s in np.linspace(s0, s_b - 0.002, 5)]
                    + [(s_b + 0.0025, front - 0.0003), (s_b + 0.004, (front + behind) / 2), (s_b + 0.0025, behind + 0.0003)]
                    + [(s, behind) for s in np.linspace(s_b - 0.002, s_b - 0.016, 4)])
            for sw in (-0.28, 0.28):
                pieces.append(strap(base_t, c, n, up, w, path, sw * (width.max() - width.min())))
        else:
            # a belt loop: up from inside the item, over the belt's front, over
            # its top and down behind it. Heights are over the coat under the belt.
            for cw in ((0.0,) if item == "holster" else (-0.035, 0.035)):
                s_top = belt_top(scene, c, n, up, w, cw)
                if s_top is None:
                    print(f"{item}: no belt over it")
                    continue
                p_mid = c + up * (s_top - 0.02) + w * cw
                bo, bi = belt_span(scene, p_mid[None], n)
                hb = cast_out(base_t, p_mid, n, far=0.10)[0]
                out_d = bo[0] - hb + CLEAR + STRAP_T
                if item == "holster":
                    out_d = CLEAR + STRAP_T + 0.0005  # the belt is in the holster's base: on its front
                in_d = max(bi[0] - hb - CLEAR - STRAP_T, 0.0002) if np.isfinite(bi[0]) else 0.0002
                start = -(top - 0.012) if item != "holster" else -(top - 0.015)
                st = -s_top
                path = [(start, out_d if item != "holster" else CLEAR + STRAP_T)]
                if item == "holster":
                    path += [(st + 0.075, CLEAR + STRAP_T), (st + 0.045, out_d)]
                if item == "holster":  # 3 mm steps down the drop strap, so it follows the hem
                    path = [path[0]] + [(s, CLEAR + STRAP_T) for s in np.arange(path[0][0] - 0.003, st + 0.075, -0.003)] + path[1:]
                if item == "holster":
                    path += [(st + 0.004, out_d)]
                    pieces.append(strap(base_t, c, n, up, w, path, cw))
                    continue
                path += [(st + 0.002, out_d), (st - 0.003, out_d - 0.001), (st - 0.005, (out_d + in_d) / 2),
                         (st - 0.004, (out_d + in_d) / 2)]  # ends on the belt's top: a run behind the belt is hidden and cannot be judged
                # the base under the belt is the coat; under the holster it is the trousers
                pieces.append(strap(base_t, c, n, up, w, path, cw))
            if item == "holster":
                pieces.append(leg_strap(scene, v, c, up))
        if not pieces:
            continue
        pts, quads = [], []
        for p, q in pieces:
            quads += [[k + len(pts) for k in f] for f in q]
            pts += list(p)
        name = "strap_" + item
        doc = docgen.Doc(name)
        doc.add(None, np.array(pts), quads)
        path = os.path.join(kitdir, name + ".json")
        doc.write(path)
        cmds += [{"command": "import_document", "path": path, "part": name, "parent": item},
                 {"command": "select", "mode": "face", "by": "part", "name": name},
                 {"command": "select_solidify", "thickness": STRAP_T},
                 {"command": "set_part_material", "name": name, "material": "nylon_webbing"}]
        print(f"{name}: {len(quads)} quads")
    return cmds


def leg_strap(scene, v, c, up):
    """A strap round the thigh 35 mm over the holster's lower edge (over the cargo pocket's top where the pocket is there): an open
    band over the trousers from the holster's back edge round the inside of
    the thigh to its front edge (as on a drop-leg holster, the strap does not
    pass over the holster's face)."""
    y = v[:, 1].min() + 0.035
    tr = scene.verts("trousers")
    side = np.sign(c[0])
    # over the cargo pocket's top, not across the pocket: over its box the
    # strap stood 7 to 10 mm off the cloth at the pocket's front and back
    for nme in scene.parts:
        if nme.startswith("cargo_pocket"):
            pk = scene.verts(nme)
            if np.mean(pk[:, 0]) * side > 0 and pk[:, 1].min() < y + WEB / 2 and pk[:, 1].max() > y - WEB / 2:
                y = pk[:, 1].max() + 0.006 + WEB / 2
    band = tr[(np.abs(tr[:, 1] - y) < 0.02) & (tr[:, 0] * side > 0.02)]
    centre = band.mean(axis=0)
    # the outer surface of this leg's trousers and the coat, per angle and per
    # edge row (vertex radii stood the strap up to 15 mm off between the
    # vertices; over the holster's face it bridged 18 mm off past its edges).
    # Faces of the other leg are left out.
    nb = 48
    step = 2 * np.pi / nb

    def near(names):
        t = scene.tris(names)
        cn = t.mean(axis=1)
        return t[(cn[:, 0] * side > 0.0) & (np.abs(cn[:, 1] - y) < 0.04)]

    def section(t, yy):
        pts = []
        for i, j in ((0, 1), (1, 2), (2, 0)):
            pa, pb = t[:, i], t[:, j]
            dy = pb[:, 1] - pa[:, 1]
            with np.errstate(divide="ignore", invalid="ignore"):
                f = (yy - pa[:, 1]) / dy
            m = (np.abs(dy) > 1e-12) & (f >= 0) & (f <= 1)
            pts.append(pa[m] + (pb[m] - pa[m]) * f[m][:, None])
        q = np.concatenate(pts) - centre
        return np.arctan2(q[:, 2], q[:, 0]), np.hypot(q[:, 0], q[:, 2])

    cloth = near("trousers,coat")
    angs = -np.pi + (np.arange(nb) + 0.5) * step

    def surface(yy):
        # the cloth's outer radius at each strap vertex's angle: the ray from
        # the centre against the section's segments (one per cut triangle).
        # The largest section radius within a bin each side stood the strap
        # 3 to 5 mm off where the radius changes fast with the angle (the
        # inner thigh, the back of the thigh)
        segs = []
        t = cloth
        for tri in t:
            d = tri[:, 1] - yy
            pts = []
            for i, j in ((0, 1), (1, 2), (2, 0)):
                if (d[i] < 0) != (d[j] < 0):
                    f = d[i] / (d[i] - d[j])
                    pts.append(tri[i] + (tri[j] - tri[i]) * f)
            if len(pts) == 2:
                segs.append((pts[0] - centre, pts[1] - centre))
        r = np.zeros(nb)
        if segs:
            p0 = np.array([sg[0][[0, 2]] for sg in segs])
            p1 = np.array([sg[1][[0, 2]] for sg in segs])
            e = p1 - p0
            for k in range(nb):
                dv = np.array([np.cos(angs[k]), np.sin(angs[k])])
                den = dv[0] * e[:, 1] - dv[1] * e[:, 0]
                with np.errstate(divide="ignore", invalid="ignore"):
                    tr = (p0[:, 0] * e[:, 1] - p0[:, 1] * e[:, 0]) / den
                    u = (p0[:, 0] * dv[1] - p0[:, 1] * dv[0]) / den
                m = np.isfinite(tr) & (tr > 0) & (u >= -1e-9) & (u <= 1 + 1e-9)
                if m.any():
                    r[k] = tr[m].max()
        ok = r > 0
        return np.interp(np.arange(nb), np.nonzero(ok)[0], r[ok])

    # the angles the holster covers at the strap's rows, and half a bin more
    covered = np.zeros(nb, bool)
    for yy in (y - WEB / 2, y, y + WEB / 2):
        ha, _ = section(near("holster"), yy)
        for k in range(nb):
            covered[k] |= bool(np.any(np.abs(np.angle(np.exp(1j * (ha - angs[k])))) < step))
    # the longest run of free angles, round the circle
    if covered.all() or not covered.any():
        run = list(range(nb))
    else:
        s0 = int(np.nonzero(covered)[0][-1]) + 1
        order = [(s0 + i) % nb for i in range(nb)]
        best, cur = [], []
        for k in order:
            if covered[k]:
                best, cur = (cur if len(cur) > len(best) else best), []
            else:
                cur.append(k)
        run = cur if len(cur) > len(best) else best
    lo, hi = surface(y - WEB / 2), surface(y + WEB / 2)
    # each row on its own section; where the cloth bulges between the rows the
    # strap does not lift: kit_seat.sh presses the trousers in under it, as a
    # tight leg strap does (lifting both rows by the bulge left the upper row
    # 5 mm off at the back of the thigh: contact 44 %)
    lift = CLEAR + STRAP_T
    ks = np.array(run)
    ds = np.stack([np.cos(angs[ks]), np.zeros(len(ks)), np.sin(angs[ks])], 1)
    rows = []
    for dy, r in ((-WEB / 2, lo + lift), (WEB / 2, hi + lift)):
        rows.append(np.array([centre[0], y + dy, centre[2]])[None] + ds * r[ks][:, None])
    # each strap vertex at the sheet height over the nearest cloth, not along
    # the ray from the leg's centre: where the cloth meets the ray at a slant
    # (the inner thigh) the radial height stood the strap 2.3 mm off
    import contact  # noqa: E402 (late: contact imports helmet)
    for r_ in rows:
        near_p = np.array(r_, float)
        g = contact.closest_dist(r_, cloth, 0.05, near_p)
        out = np.isfinite(g) & (g > 0)
        dv = r_[out] - near_p[out]
        r_[out] = near_p[out] + dv / np.linalg.norm(dv, axis=1)[:, None] * (CLEAR + STRAP_T)
    k = len(rows[0])
    pts = np.concatenate(rows)
    quads = [[i, i + 1, k + i + 1, k + i] for i in range(k - 1)]
    p0, p1, p3 = pts[0], pts[1], pts[k]
    if np.cross(p1 - p0, p3 - p0) @ (p0 - np.array([centre[0], p0[1], centre[2]])) < 0:
        quads = [q[::-1] for q in quads]
    return pts, quads


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("step", choices=["bands", "straps"], help="bands (before conform.py) or straps (after it)")
    ap.add_argument("document", help="dressed document (JSON)")
    ap.add_argument("kitdir", help="folder for the strap documents (JSON)")
    ap.add_argument("out", help="step list to write (JSON)")
    a = ap.parse_args()
    scene = Scene(a.document)
    cmds = bands(scene, a.kitdir) if a.step == "bands" else straps(scene, a.kitdir)
    json.dump(cmds, open(a.out, "w"))


if __name__ == "__main__":
    main()
