"""Soldier v2 S2: the IHPS helmet low cage as its own document.

A quad-sphere dome, cut at the high-cut rim (brow, above the ears, nape), fitted
radially over the hair and the head skin of the dressed document (not the
ears: the helmet option drives the ear_tuck slot shape) and smoothed so it
reads as a shell, not as the skull. Children: chin strap (2 mm over the skin
in front of the ears and under the chin, its ends up inside the shell on its
inner face), NVG shroud, two side rails and a counterweight, each a rounded
box bent onto the shell with its back face --seat over it. The shell and the
strap are sheets here; solidify them with mesh_do (helmet 8 mm, strap 1.5 mm,
both inward).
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
from pouches import rounded_box  # noqa: E402


def docgen_tris(quads):
    return np.array([(q[0], q[i], q[i + 1]) for q in quads for i in (1, 2)], dtype=int)

CENTRE = np.array([0.0, 1.665, 0.060])


def rim_height(d):
    """The rim (absolute y) for the direction d: brow at the front, cut up over
    the ears, low at the nape."""
    az = np.arctan2(d[0], d[2])  # 0 front, +-pi back
    a = abs(az)
    front, ear, back = 1.712, 1.706, 1.640
    if a < 1.0:
        return front + (ear - front) * (a / 1.0) ** 2
    if a < 1.9:
        return ear
    return ear + (back - ear) * min(1.0, (a - 1.9) / 0.7)


def first_hits(origin, dirs, tri_pts, reach):
    dirs = np.asarray(dirs, float)
    fwd, _ = L.ray_hits(np.repeat(origin[None], len(dirs), 0), dirs, tri_pts, reach)
    # a ray exactly through a shared edge or corner can slip between triangles: nudge it
    for jitter in (1e-5, -1e-5, 3e-5):
        miss = ~np.isfinite(fwd)
        if not miss.any():
            break
        dj = dirs[miss] + jitter * np.array([0.57, 0.31, -0.76])
        dj /= np.linalg.norm(dj, axis=1)[:, None]
        f2, _ = L.ray_hits(np.repeat(origin[None], len(dj), 0), dj, tri_pts, reach)
        fwd[np.nonzero(miss)[0]] = f2
    return fwd


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the hair part")
    ap.add_argument("out", help="helmet document to write (JSON)")
    ap.add_argument("--n", type=int, default=24, help="quads along a cube side of the dome (default 24)")
    ap.add_argument("--outer", type=float, default=0.029, help="outer shell over the hair or skin, metres (default 0.029)")
    ap.add_argument("--seat", type=float, default=0.0015, help="helmet items' back face over the shell, metres (default 0.0015)")
    ap.add_argument("--strap", type=float, default=0.0035, help="chin strap sheet over the skin, metres (default 0.0035; it is solidified 1.5 mm inward)")
    ap.add_argument("--smooth", type=int, default=40, help="radius smoothing passes (default 40)")
    a = ap.parse_args()

    ids, pos, index, faces, parts = L.load(a.document)
    # the ears are left out of the fit: the helmet takes the ear_tuck slot shape
    ear = set()
    for n in ("ear_l", "ear_r"):
        if n in parts:
            ear |= {index[v] for v in L.tree(parts, n)}
    head_cs = [c for c in L.part_faces(index, faces, parts, "head")[0] if not all(v in ear for v in c)]
    skin_cs, _ = L.part_faces(index, faces, parts, "body")
    skin_t = pos[L.tris(skin_cs)]
    hair_cs, _ = L.part_faces(index, faces, parts, "hair")
    head_t = pos[L.tris(head_cs)]
    hair_t = pos[L.tris(hair_cs)]

    d, quads = docgen.quad_sphere(a.n)
    s_head = first_hits(CENTRE, d, head_t, 0.25)
    s_hair = first_hits(CENTRE, d, hair_t, 0.25)
    s = np.where(np.isfinite(s_hair), np.maximum(s_hair, s_head), s_head)
    # neighbours for smoothing
    nb = [set() for _ in range(len(d))]
    for q in quads:
        for i in range(4):
            nb[q[i]].add(q[(i + 1) % 4])
            nb[q[i]].add(q[(i + 3) % 4])
    # a ray through the ear hole (the ears are left out) or under the neck
    # misses: fill it from its neighbours, not with the largest radius
    known = np.isfinite(s)
    s = np.where(known, s, np.nanmedian(s[known]))
    for _ in range(60):
        s = np.where(known, s, np.array([np.mean([s[j] for j in nb[i]]) for i in range(len(d))]))
    need = s + a.outer
    r = need.copy()
    for _ in range(a.smooth):
        r = np.array([0.5 * r[i] + 0.5 * np.mean([r[j] for j in nb[i]]) for i in range(len(d))])
        r = np.maximum(r, need)  # never inside the clearance
    p = CENTRE + d * r[:, None]
    dome_t = p[docgen_tris(quads)]
    # the shell: the upper half of a second quad sphere (its rows are closed
    # rings), each meridian stretched so the bottom ring meets the rim, then
    # cast onto the fitted dome. A cut through the dome's own quads left a
    # sawtooth rim.
    hd, hq = docgen.quad_sphere(a.n)
    cube = hd / np.max(np.abs(hd), axis=1)[:, None]
    keep = cube[:, 1] >= -1e-9
    hq = [q for q in hq if all(keep[v] for v in q)]
    used = sorted({v for q in hq for v in q})
    remap = {v: k for k, v in enumerate(used)}
    hd = hd[used]
    shell_faces = [[remap[v] for v in q] for q in hq]
    el = np.arcsin(np.clip(hd[:, 1], -1, 1))
    azv = hd * np.array([1.0, 0.0, 1.0])
    azv /= np.maximum(np.linalg.norm(azv, axis=1), 1e-9)[:, None]
    el_r = np.array([np.arcsin(np.clip((rim_height(v) - CENTRE[1]) / 0.125, -0.9, 0.9)) for v in azv])
    el2 = el_r + el * (np.pi / 2 - el_r) / (np.pi / 2)
    nd = azv * np.cos(el2)[:, None] + np.array([0.0, 1.0, 0.0]) * np.sin(el2)[:, None]
    top = np.abs(hd[:, 1] - 1.0) < 1e-9
    nd[top] = hd[top]
    rr = first_hits(CENTRE, nd, dome_t, 0.4)
    shell_pts = CENTRE + nd * rr[:, None]
    border = set(np.nonzero(np.abs(cube[used, 1]) < 1e-9)[0].tolist())
    # each rim vertex slides along its meridian on the dome surface until it
    # is at the rim height
    for v in border:
        az = azv[v]
        lo, hi = -1.2, 1.2
        for _ in range(30):
            e = 0.5 * (lo + hi)
            dd = az * np.cos(e) + np.array([0.0, np.sin(e), 0.0])
            rv = first_hits(CENTRE, dd[None], dome_t, 0.4)[0]
            if not np.isfinite(rv):
                break
            if CENTRE[1] + dd[1] * rv > rim_height(dd):
                hi = e
            else:
                lo = e
        if np.isfinite(rv):
            shell_pts[v] = CENTRE + dd * rv
    doc = docgen.Doc("helmet")
    doc.add("helmet_shell", shell_pts, shell_faces, material="ocp_fabric", color=[0.42, 0.40, 0.31])

    # the outer surface along any direction (the full dome before the rim cut;
    # the shell is solidified inward, so its outer face is this sheet)
    full_t = p[docgen_tris(quads)]

    def shell_r(dirs):
        dirs = np.asarray(dirs, float)
        dirs = dirs / np.linalg.norm(dirs, axis=1)[:, None]
        return first_hits(CENTRE, dirs, full_t, 0.4), dirs

    def wrapped(direction, size, n, up=(0.0, 1.0, 0.0), lift=a.seat):
        """A rounded box bent onto the shell: its back face lies `lift` over the
        outer surface at every point, its front `size[2]` further out."""
        d0 = np.asarray(direction, float)
        d0 /= np.linalg.norm(d0)
        ev = np.asarray(up, float) - (np.asarray(up, float) @ d0) * d0
        ev /= np.linalg.norm(ev)
        eu = np.cross(ev, d0)
        bp, bf = rounded_box(size, n)
        r0, _ = shell_r(d0[None])
        p0 = CENTRE + d0 * r0[0]
        q = p0 + bp[:, 0:1] * eu + bp[:, 1:2] * ev
        rr, dirs = shell_r(q - CENTRE)
        z = bp[:, 2] + size[2] / 2.0
        z = np.where(z < 0.3 * size[2], 0.0, z)  # a flat back: the rounded back rim lies on the shell too
        return CENTRE + dirs * (rr + lift + z)[:, None], bf

    inner = set()
    for nme in parts:
        if nme in ("lips", "jaw", "nostril_l", "nostril_r") or nme.startswith(("eye_", "eyeball_")):
            inner |= {index[v] for v in L.tree(parts, nme)}
    outer_skin_t = pos[L.tris([c for c in skin_cs if not all(v in inner for v in c)])]
    # chin strap: a ribbon in the plane through both rim points in front of the
    # ears and under the chin. Its top ends run up inside the shell and lie on
    # the shell's inner face (8 mm under the outer sheet), so the strap hangs
    # from the helmet; below the rim it lies --strap over the skin.
    rim_y = rim_height(np.array([1.0, 0.0, 0.3]))
    a_l = np.array([0.070, rim_y + 0.012, 0.078])
    a_r = np.array([-0.070, rim_y + 0.012, 0.078])
    # the chin cup sits under the front of the chin, as on the ACH and IHPS
    # straps: through the chin-neck crease (1.535 m, z 0.097) it cut 30 mm into the neck
    chin = np.array([0.0, 1.546, 0.135])
    centre = np.array([0.0, 1.650, 0.060])
    nrm = np.cross(a_r - a_l, chin - a_l)
    nrm /= np.linalg.norm(nrm)
    u = (a_l - centre) - np.dot(a_l - centre, nrm) * nrm
    u /= np.linalg.norm(u)
    w = np.cross(nrm, u)
    if np.dot(w, chin - centre) < 0:
        w = -w
    span = np.arccos(np.clip(np.dot((a_l - centre) / np.linalg.norm(a_l - centre), u), -1, 1))
    seg = 40
    pts = []
    angs = -0.25 + (np.pi + 0.5) * np.arange(seg + 1) / seg  # past each rim point, up inside the shell
    dirs = np.cos(angs)[:, None] * u[None] + np.sin(angs)[:, None] * w[None]
    # the first outer skin along each ray, within 13 cm (head template v2 has
    # inner parts, the mouth and the eye tucks, that a ray met first; a ray
    # that missed went on to the shoulder): a miss takes its neighbours' value
    hits = first_hits(centre, dirs, outer_skin_t, 0.13)
    ok = np.isfinite(hits)
    hits = np.interp(np.arange(len(hits)), np.nonzero(ok)[0], hits[ok]) if ok.any() else np.full(len(hits), 0.09)
    # each edge of the ribbon on its own ray: in the jaw's hollow the middle's
    # height put one edge under the skin
    for k in range(seg + 1):
        mid0 = centre + dirs[k] * hits[k]
        for e in (-1.0, 1.0):
            pe = mid0 + e * nrm * 0.009
            dirn = (pe - centre) / np.linalg.norm(pe - centre)
            hit = first_hits(centre, dirn[None], outer_skin_t, 0.13)[0]
            if not np.isfinite(hit):
                hit = float(np.linalg.norm(pe - centre))
            mid = centre + dirn * (hit + a.strap)
            # out over the eyewear temple arms where it crosses them
            mid = centre + dirn * (hit + a.strap + 0.0070 * float(np.clip(1.4 - abs(mid[1] - 1.688) / 0.016, 0, 1)))
            # inside the shell: onto its inner face
            dsh = (mid - CENTRE) / np.linalg.norm(mid - CENTRE)
            rs = first_hits(CENTRE, dsh[None], full_t, 0.4)[0]
            inner = CENTRE + dsh * (rs - 0.008 - a.seat)
            t = float(np.clip((mid[1] - (rim_y - 0.010)) / 0.012, 0, 1))
            pts.append(mid * (1 - t) + inner * t)
    del span
    strap_faces = [[2 * k, 2 * k + 2, 2 * k + 3, 2 * k + 1] for k in range(seg)]
    m0 = (pts[0] + pts[2] + pts[3] + pts[1]) / 4
    n0 = np.cross(pts[2] - pts[0], pts[1] - pts[0])
    if np.dot(n0, m0 - centre) < 0:
        strap_faces = [f[::-1] for f in strap_faces]
    doc.add("chin_strap", pts, strap_faces, parent=None, material="nylon_webbing")

    # NVG shroud on the brow, a rail along each side just over the rim, the
    # counterweight on the back: each bent onto the shell, back face --seat over it
    sp, sf = wrapped([0, 0.66, 1], [0.064, 0.044, 0.010], 4)
    doc.add("nvg_shroud", sp, sf, parent=None, material="anodized_aluminium")
    for side, name in ((1, "rail_l"), (-1, "rail_r")):
        rp, rf = wrapped([side, 0.62, 0.06], [0.096, 0.022, 0.009], 4)
        doc.add(name, rp, rf, parent=None, material="polymer_tan")
    cp, cf = wrapped([0, 0.18, -1], [0.076, 0.050, 0.020], 4)
    doc.add("counterweight", cp, cf, parent=None, material="coyote_cordura")
    doc.write(a.out)
    print(f"helmet: {len(shell_faces)} shell faces, strap {len(strap_faces)}, rim y front {rim_height(np.array([0, 0, 1])):.3f}")


if __name__ == "__main__":
    main()
