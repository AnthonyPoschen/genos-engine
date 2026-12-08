"""Soldier v2 S2: the IHPS helmet low cage as its own document.

A quad-sphere dome, cut at the high-cut rim (brow, above the ears, nape), fitted
radially over the hair and the head skin of the dressed document and smoothed
so it reads as a shell, not as the skull. Children: chin strap (2 mm over the
skin, under the chin), NVG shroud, two side rails. The shell and the strap are
sheets here; solidify them with mesh_do (helmet 8 mm, strap 1.5 mm).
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

CENTRE = np.array([0.0, 1.665, 0.060])


def rim_height(d):
    """The rim (absolute y) for the direction d: brow at the front, cut up over
    the ears, low at the nape."""
    az = np.arctan2(d[0], d[2])  # 0 front, +-pi back
    a = abs(az)
    front, ear, back = 1.712, 1.700, 1.640
    if a < 1.0:
        return front + (ear - front) * (a / 1.0) ** 2
    if a < 1.9:
        return ear
    return ear + (back - ear) * min(1.0, (a - 1.9) / 0.7)


def first_hits(origin, dirs, tri_pts, reach):
    fwd, _ = L.ray_hits(np.repeat(origin[None], len(dirs), 0), dirs, tri_pts, reach)
    return fwd


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the hair part")
    ap.add_argument("out", help="helmet document to write (JSON)")
    ap.add_argument("--n", type=int, default=26, help="quads along a cube side of the dome (default 26)")
    ap.add_argument("--outer", type=float, default=0.029, help="outer shell over the hair or skin, metres (default 0.029)")
    ap.add_argument("--smooth", type=int, default=40, help="radius smoothing passes (default 40)")
    a = ap.parse_args()

    ids, pos, index, faces, parts = L.load(a.document)
    head_cs, _ = L.part_faces(index, faces, parts, "head")
    skin_cs, _ = L.part_faces(index, faces, parts, "body")
    skin_t = pos[L.tris(skin_cs)]
    hair_cs, _ = L.part_faces(index, faces, parts, "hair")
    head_t = pos[L.tris(head_cs)]
    hair_t = pos[L.tris(hair_cs)]

    d, quads = docgen.quad_sphere(a.n)
    s_head = first_hits(CENTRE, d, head_t, 0.25)
    s_hair = first_hits(CENTRE, d, hair_t, 0.25)
    s = np.where(np.isfinite(s_hair), np.maximum(s_hair, s_head), s_head)
    s = np.where(np.isfinite(s), s, np.nanmax(s[np.isfinite(s)]))
    need = s + a.outer
    # neighbours for smoothing
    nb = [set() for _ in range(len(d))]
    for q in quads:
        for i in range(4):
            nb[q[i]].add(q[(i + 1) % 4])
            nb[q[i]].add(q[(i + 3) % 4])
    r = need.copy()
    for _ in range(a.smooth):
        r = np.array([0.5 * r[i] + 0.5 * np.mean([r[j] for j in nb[i]]) for i in range(len(d))])
        r = np.maximum(r, need)  # never inside the clearance
    p = CENTRE + d * r[:, None]
    keep_v = np.array([p[i][1] > rim_height(d[i]) for i in range(len(d))])
    kept = [q for q in quads if sum(keep_v[v] for v in q) >= 3]
    used = sorted({v for q in kept for v in q})
    remap = {v: k for k, v in enumerate(used)}
    shell_pts = p[used]
    shell_faces = [[remap[v] for v in q] for q in kept]
    # the rim: boundary vertices onto the rim height, along their meridian
    edges = {}
    for q in shell_faces:
        for i in range(4):
            e = tuple(sorted((q[i], q[(i + 1) % 4])))
            edges[e] = edges.get(e, 0) + 1
    border = {v for e, k in edges.items() if k == 1 for v in e}
    for v in border:
        dv = (shell_pts[v] - CENTRE) / np.linalg.norm(shell_pts[v] - CENTRE)
        target = rim_height(dv)
        shell_pts[v][1] = target
    doc = docgen.Doc("helmet")
    doc.add("helmet_shell", shell_pts, shell_faces, material="ocp_fabric", color=[0.42, 0.40, 0.31])

    # chin strap: a ribbon in the plane through both rim points in front of the ears and under the chin
    a_l = np.array([0.074, 1.700, 0.040])
    a_r = np.array([-0.074, 1.700, 0.040])
    chin = np.array([0.0, 1.560, 0.120])
    centre = np.array([0.0, 1.650, 0.045])
    nrm = np.cross(a_r - a_l, chin - a_l)
    nrm /= np.linalg.norm(nrm)
    u = (a_l - centre) - np.dot(a_l - centre, nrm) * nrm
    u /= np.linalg.norm(u)
    w = np.cross(nrm, u)
    if np.dot(w, chin - centre) < 0:
        w = -w
    seg = 40
    pts = []
    for k in range(seg + 1):
        ang = np.pi * k / seg  # 0 at the left rim, pi at the right rim, through the chin
        dirn = np.cos(ang) * u + np.sin(ang) * w
        hit = first_hits(centre, dirn[None], skin_t, 0.25)[0]
        if not np.isfinite(hit):
            hit = 0.09
        lift = 0.0035 + 0.0090 * float(np.clip((centre[1] + dirn[1] * hit - 1.650) / 0.020, 0, 1))  # out over the temple arms
        mid = centre + dirn * (hit + lift)
        pts.append(mid - nrm * 0.009)
        pts.append(mid + nrm * 0.009)
    strap_faces = [[2 * k, 2 * k + 2, 2 * k + 3, 2 * k + 1] for k in range(seg)]
    # wind outward
    m0 = (pts[0] + pts[2] + pts[3] + pts[1]) / 4
    n0 = np.cross(pts[2] - pts[0], pts[1] - pts[0])
    if np.dot(n0, m0 - centre) < 0:
        strap_faces = [f[::-1] for f in strap_faces]
    doc.add("chin_strap", pts, strap_faces, parent=None, material="nylon_webbing")

    def on_shell(direction, lift):
        dirn = np.asarray(direction, float)
        dirn /= np.linalg.norm(dirn)
        k = int(np.argmax(d @ dirn))
        return CENTRE + dirn * (r[k] + lift)

    shroud_c = on_shell([0, 0.42, 1], 0.010)
    bp, bf = docgen.box(shroud_c, [0.060, 0.042, 0.018], 3)
    doc.add("nvg_shroud", bp, bf, parent=None, material="anodized_aluminium")
    for side, name in ((1, "rail_l"), (-1, "rail_r")):
        c = on_shell([side, 0.75, 0.10], 0.005)
        rp, rf = docgen.box(c, [0.014, 0.026, 0.110], 3)
        doc.add(name, rp, rf, parent=None, material="polymer_tan")
    doc.write(a.out)
    print(f"helmet: {len(shell_faces)} shell faces, strap {len(strap_faces)}, rim y front {rim_height(np.array([0, 0, 1])):.3f}")


if __name__ == "__main__":
    main()
