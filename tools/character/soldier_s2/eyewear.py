"""Soldier v2 S2: the APEL eyewear low cage as its own document.

One wrapped lens (a smoothed wrap curve zc(x) less ky (y - yc)^2, that clears
the face skin by --lens and the eyeballs by --eye, with a nose cut-out) and two
temple arms that run back above the ear at --arm over the hair or skin. Both
are sheets here; solidify them with mesh_do (2 mm).
"""
import argparse
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import docgen  # noqa: E402
import layer_gaps as L  # noqa: E402


def cast(tri_pts, origins, direction):
    d = np.repeat(np.asarray(direction, float)[None], len(origins), 0)
    fwd, _ = L.ray_hits(np.asarray(origins, float), d, tri_pts, 0.4)
    return fwd


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the hair part")
    ap.add_argument("out", help="eyewear document to write (JSON)")
    ap.add_argument("--lens", type=float, default=0.006, help="lens over the face skin, metres (default 0.006)")
    ap.add_argument("--eye", type=float, default=0.012, help="lens over the eyeball front, metres (default 0.012)")
    ap.add_argument("--arm", type=float, default=0.0055, help="temple arm sheet over the hair or skin, metres (default 0.0055)")
    a = ap.parse_args()

    ids, pos, index, faces, parts = L.load(a.document)
    body_cs, _ = L.part_faces(index, faces, parts, "body")
    hair_cs, _ = L.part_faces(index, faces, parts, "hair")
    body_t = pos[L.tris(body_cs)]
    both_t = np.concatenate([body_t, pos[L.tris(hair_cs)]])
    eye_vs = set()
    for n in ("eyeball_l", "eyeball_r"):
        eye_vs |= {index[v] for v in parts[n]["vertices"]}
    eye_front = max(pos[v][2] for v in eye_vs)

    nx, ny = 28, 8
    xs = np.linspace(-0.072, 0.072, nx + 1)
    yc = 1.668
    ky = 2.0

    def ybot(x):
        # the bridge arches over the nose; the outer ends taper up
        return 1.649 + 0.016 * np.exp(-(x / 0.013) ** 2) + 0.010 * max(0.0, (abs(x) - 0.052) / 0.020) ** 2

    def ytop(x):
        return 1.688 - 0.008 * max(0.0, (abs(x) - 0.048) / 0.024) ** 2

    grid = np.array([[x, ybot(x) + (ytop(x) - ybot(x)) * j / ny] for j in range(ny + 1) for x in xs])
    hit = cast(body_t, [[x, y, 0.4] for x, y in grid], [0, 0, -1])
    skin_z = 0.4 - hit
    need = np.where(np.isfinite(skin_z), skin_z + a.lens, -1.0)
    # over each eye the lens clears the eyeball; the bridge clears the skin only
    over_eye = np.abs(np.abs(grid[:, 0]) - 0.034) < 0.022
    need = np.where(over_eye, np.maximum(need, eye_front + a.eye), need)
    # one wrap curve zc(x) that clears every row: smoothed over a short window,
    # so it follows the face round to the temples instead of a flat plate
    req = (need + ky * (grid[:, 1] - yc) ** 2).reshape(ny + 1, nx + 1).max(axis=0)
    zc = req.copy()
    for _ in range(12):
        zc = np.maximum(req, np.convolve(np.pad(zc, 1, mode="edge"), np.ones(3) / 3, mode="valid"))
    # and at least this much wrap: the ends 3 cm behind the centre
    zc = np.maximum(zc, zc.max() - 0.030 * (xs / 0.072) ** 2 - 0.004)
    z0 = float(zc.max())
    pts = np.array([[x, y, zc[i % (nx + 1)] - ky * (y - yc) ** 2] for i, (x, y) in enumerate(grid)])
    quads = []
    for j in range(ny):
        for i in range(nx):
            a0 = j * (nx + 1) + i
            quads.append([a0, a0 + 1, a0 + nx + 2, a0 + nx + 1])
    used = sorted({v for q in quads for v in q})
    remap = {v: k for k, v in enumerate(used)}
    doc = docgen.Doc("eyewear")
    doc.add("eyewear_lens", pts[used], [[remap[v] for v in q] for q in quads], material="lens_clear", color=[0.75, 0.80, 0.85])

    for side, name in ((1, "temple_l"), (-1, "temple_r")):
        x_edge = side * 0.072
        y_mid = 1.676
        z_front = (zc[0] if side < 0 else zc[-1]) - ky * (y_mid - yc) ** 2
        zs = np.linspace(z_front, 0.020, 11)
        arm_pts = []
        for y in (1.672, 1.680):
            for z in zs:
                h = cast(both_t, [[side * 0.25, y, z]], [-side, 0, 0])[0]
                xsurf = side * (0.25 - h) if np.isfinite(h) else x_edge
                x = xsurf + side * a.arm
                if side * x < side * x_edge:
                    x = x_edge
                arm_pts.append([x, y, z])
        n = len(zs)
        fq = [[k, k + 1, n + k + 1, n + k] for k in range(n - 1)]
        if side < 0:
            fq = [q[::-1] for q in fq]
        doc.add(name, arm_pts, fq, material="polymer_black", color=[0.08, 0.08, 0.08])
    doc.write(a.out)
    print(f"eyewear: lens {len(quads)} quads, z0 {z0:.4f}, eye front {eye_front:.4f}")


if __name__ == "__main__":
    main()
