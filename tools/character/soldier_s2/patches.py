"""Soldier v2 S2: small kit cages laid on the surface they sit on, each its own
document: coat sleeve pockets, MSV shoulder pads, MSV side panels, boot soles.

A patch is a grid of rays cast onto a target part (parallel, or out from a
limb axis); each hit moves out by the patch offset; the corners are rounded.
An offset shell of the cage faces gave stair-step rims on parts this small.
The sheets are solidified with mesh_do; the step list imports each document
under its parent part.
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

SHOULDER = {1: np.array([0.184, 1.418, -0.006]), -1: np.array([-0.184, 1.418, -0.006])}


def unit(v):
    v = np.asarray(v, float)
    return v / np.linalg.norm(v)


def rounded(s, t, k=0.55):
    return s * np.sqrt(1 - k * t * t / 2), t * np.sqrt(1 - k * s * s / 2)


def grid_faces(nu, nv, flip):
    q = []
    for j in range(nv):
        for i in range(nu):
            a = j * (nu + 1) + i
            f = [a, a + 1, a + nu + 2, a + nu + 1]
            q.append(f[::-1] if flip else f)
    return q


def cast(tri_pts, origins, dirs, reach=0.5):
    fwd, _ = L.ray_hits(np.asarray(origins, float), np.asarray(dirs, float), tri_pts, reach)
    return fwd


def parallel_patch(tri_pts, centre, normal, u_axis, size, n, offset):
    normal, u = unit(normal), unit(u_axis)
    v = np.cross(normal, u)
    pts = []
    for j in range(n[1] + 1):
        for i in range(n[0] + 1):
            s, t = rounded(-1 + 2 * i / n[0], -1 + 2 * j / n[1])
            o = centre + u * s * size[0] / 2 + v * t * size[1] / 2 + normal * 0.3
            pts.append(o)
    pts = np.array(pts)
    h = cast(tri_pts, pts, np.repeat(-normal[None], len(pts), 0), 0.6)
    h = np.where(np.isfinite(h), h, np.nanmedian(h[np.isfinite(h)]))
    out = pts - normal * (h[:, None] - offset)
    return out, grid_faces(n[0], n[1], flip=False)


def axis_patch(tri_pts, a, b, ref, t_range, ang_range, n, offset):
    """Rays out from the axis a->b: t along it (0 at a), angle about it from ref."""
    d = unit(b - a)
    r0 = unit(ref - np.dot(ref, d) * d)
    r1 = np.cross(d, r0)
    origins, dirs = [], []
    for j in range(n[1] + 1):
        for i in range(n[0] + 1):
            s, t = rounded(-1 + 2 * i / n[0], -1 + 2 * j / n[1])
            ang = (ang_range[0] + ang_range[1]) / 2 + s * (ang_range[1] - ang_range[0]) / 2
            tt = (t_range[0] + t_range[1]) / 2 + t * (t_range[1] - t_range[0]) / 2
            origins.append(a + d * tt)
            dirs.append(np.cos(ang) * r0 + np.sin(ang) * r1)
    origins, dirs = np.array(origins), np.array(dirs)
    h = cast(tri_pts, origins, dirs, 0.3)
    h = np.where(np.isfinite(h), h, np.nanmedian(h[np.isfinite(h)]))
    out = origins + dirs * (h[:, None] + offset)
    # wind outward: the first face normal against its ray
    f = grid_faces(n[0], n[1], flip=False)
    p0, p1, p3 = out[f[0][0]], out[f[0][1]], out[f[0][3]]
    if np.dot(np.cross(p1 - p0, p3 - p0), dirs[f[0][0]]) < 0:
        f = [x[::-1] for x in f]
    return out, f


def sole(foot_pts, n):
    """A rounded-box sole under one boot: footprint from the boot's lowest ring."""
    xz = foot_pts[:, [0, 2]]
    c = xz.mean(axis=0)
    w, vecs = np.linalg.eigh(np.cov((xz - c).T))
    major = vecs[:, 1]
    minor = vecs[:, 0]
    a = (xz - c) @ major
    bb = (xz - c) @ minor
    length = a.max() - a.min() + 0.010
    width = bb.max() - bb.min() + 0.010
    mid = c + major * (a.max() + a.min()) / 2 + minor * (bb.max() + bb.min()) / 2
    p, faces = docgen.box([0, 0, 0], [1, 1, 1], n)
    d = p / np.max(np.abs(p), axis=1)[:, None]
    norm = np.sum(np.abs(d) ** 6, axis=1) ** (1 / 6)
    p = d / norm[:, None] * 0.5
    top, bottom = -0.012, -0.045
    out = np.zeros_like(p)
    for k, q in enumerate(p):
        lx, ly, lz = q[0] * width, (q[1] + 0.5) * (top - bottom) + bottom, q[2] * length
        xz2 = mid + minor * lx + major * lz
        out[k] = [xz2[0], ly, xz2[1]]
    # keep the winding outward after the frame change
    f0 = faces[0]
    nrm = np.cross(out[f0[1]] - out[f0[0]], out[f0[3]] - out[f0[0]])
    cen = out[f0].mean(axis=0) - out.mean(axis=0)
    if np.dot(nrm, cen) < 0:
        faces = [x[::-1] for x in faces]
    return out, faces


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the coat, armour and boots")
    ap.add_argument("kitdir", help="folder for the patch documents (JSON)")
    ap.add_argument("out", help="import step list to write (JSON)")
    a = ap.parse_args()
    ids, pos, index, faces, parts = L.load(a.document)

    def tris(name):
        return pos[L.tris(L.part_faces(index, faces, parts, name)[0])]

    coat_t, armour_t = tris("coat"), tris("armour")
    _, boot_vs = L.part_faces(index, faces, parts, "boots")
    boot_p = pos[sorted(boot_vs)]
    made = []  # (doc name, parent, thickness, material)

    def save(name, pts, f, parent, thickness, material):
        doc = docgen.Doc(name)
        doc.add(None, pts, f)
        doc.write(os.path.join(a.kitdir, name + ".json"))
        made.append((name, parent, thickness, material, len(f)))

    for sgn, side in ((1, "l"), (-1, "r")):
        sh = SHOULDER[sgn]
        arm_vs = [index[v] for v in parts["arm_" + side]["vertices"]]
        arm_p = pos[arm_vs]
        near = arm_p[np.abs(arm_p[:, 1] - 1.218) < 0.02]
        elbow = np.array([sgn * 0.374, 1.218, near[:, 2].mean()])
        out_dir = np.array([sgn * 0.7, 0.7, 0.0])
        # sleeve pocket: the outer face of the upper arm, 0.30 to 0.62 down from the shoulder
        p, f = axis_patch(coat_t, sh, elbow, out_dir, (0.10, 0.19), (-0.45, 0.70), (8, 8), 0.005)
        save("sleeve_pocket_" + side, p, f, "coat", 0.004, "ocp_fabric")
        # shoulder pad: over the deltoid cap
        p, f = axis_patch(coat_t, sh - (elbow - sh) * 0.15, elbow, out_dir + np.array([0, 0.6, 0]), (0.0, 0.12), (-1.1, 1.3), (16, 12), 0.016)
        save("shoulder_pad_" + side, p, f, "armour", 0.006, "ocp_cordura")
        # side panel: on the cummerbund, under the armpit
        p, f = parallel_patch(armour_t, np.array([sgn * 0.2, 1.15, 0.02]), [sgn, 0, 0], [0, 0, 1], (0.13, 0.17), (12, 14), 0.0083)  # inner face 1.5 mm over the cummerbund
        save("side_panel_" + side, p, f, "armour", 0.006, "ocp_cordura")
        foot = boot_p[(np.sign(boot_p[:, 0]) == sgn) & (boot_p[:, 1] < -0.02)]
        p, f = sole(foot, 12)
        save("sole_" + side, p, f, "boots", 0.0, "rubber")
    # coat collar: a band round the neck from the coat's neckline up 5 cm, open at the front
    body_t = tris("body")
    p, f = axis_patch(body_t, np.array([0.0, 1.49, 0.025]), np.array([0.0, 1.56, 0.05]), np.array([0.0, 0.0, 1.0]),
                      (0.012, 0.070), (0.45, 2 * np.pi - 0.45), (22, 4), 0.016)
    save("collar", p, f, "coat", 0.003, "ocp_fabric")
    steps = []
    for name, parent, thickness, material, nf in made:
        steps.append({"command": "import_document", "path": os.path.join(a.kitdir, name + ".json"), "part": name, "parent": parent})
        if thickness:
            steps.append({"command": "select", "mode": "face", "by": "part", "name": name})
            steps.append({"command": "select_solidify", "thickness": thickness})
        steps.append({"command": "set_part_material", "name": name, "material": material})
    json.dump(steps, open(a.out, "w"))
    print({m[0]: m[4] for m in made})


if __name__ == "__main__":
    main()
