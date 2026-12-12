"""Soldier skeleton round 3: make the body cage an exact mirror again (face2
left 86 vertices up to 0.095 mm off their mirror twin), and move the same
vertices of the dressed cage the same way.

    python3 -I tools/character/soldier_skel3/symmetrize.py BODY.json [--dressed DRESSED.json] [--tol 0.0005]

BODY.json, DRESSED.json  mesh_do `save` JSON copies, changed in place
--tol  metres: a vertex and its mirror twin closer than this are made exact
       (the pair is set to the mean of the vertex and its twin's mirror);
       a vertex closer than this to x = 0 with no other twin goes onto x = 0

Prints the number of pairs moved, the worst move, and the vertices left
without a twin (`FAIL` when there are any).
"""
import argparse
import json
import sys

import numpy as np
from scipy.spatial import cKDTree


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("body")
    ap.add_argument("--dressed")
    ap.add_argument("--tol", type=float, default=0.0005)
    a = ap.parse_args()
    doc = json.load(open(a.body))
    verts = doc["mesh"]["vertices"]
    ids = [v[0] for v in verts]
    p = np.array([v[1:] for v in verts], float)
    tree = cKDTree(p)
    mirror = p * np.array([-1.0, 1.0, 1.0])
    dist, twin = tree.query(mirror)
    new = p.copy()
    moved, lone = 0, []
    for i, (d, j) in enumerate(zip(dist, twin)):
        if d == 0.0:
            continue
        if d > a.tol:
            lone.append((ids[i], float(d)))
            continue
        if j == i or abs(p[i][0]) < a.tol and abs(p[j][0]) < a.tol and i == j:
            new[i][0] = 0.0
        else:
            m = 0.5 * (p[i] + mirror[j])
            new[i] = m
        moved += 1
    # A centre vertex is its own twin: x = 0 exactly.
    for i, j in enumerate(twin):
        if j == i and new[i][0] != 0.0 and abs(new[i][0]) < a.tol:
            new[i][0] = 0.0
    shift = np.linalg.norm(new - p, axis=1)
    print(f"body: {moved} vertices moved, worst {shift.max() * 1000:.4f} mm; {len(lone)} without a twin")
    for v, d in lone[:10]:
        print(f"FAIL vertex {v}: mirror twin {d * 1000:.3f} mm off")
    for k, v in enumerate(verts):
        v[1:] = [float(x) for x in new[k]]
    # Check: every vertex has an exact twin.
    t2 = cKDTree(new)
    d2, _ = t2.query(new * np.array([-1.0, 1.0, 1.0]))
    print(f"body: worst mirror miss after {d2.max():.3e} m")
    json.dump(doc, open(a.body, "w"))
    if a.dressed:
        dd = json.load(open(a.dressed))
        dv = dd["mesh"]["vertices"]
        q = np.array([v[1:] for v in dv], float)
        changed = np.nonzero(shift > 0)[0]
        dt = cKDTree(q)
        dq, at = dt.query(p[changed])
        hit = 0
        for c, d, k in zip(changed, dq, at):
            if d < 1e-9:
                dv[k][1:] = [float(x) for x in new[c]]
                hit += 1
        print(f"dressed: {hit} of {len(changed)} moved vertices found at the same place and moved")
        json.dump(dd, open(a.dressed, "w"))
    return 1 if lone else 0


if __name__ == "__main__":
    sys.exit(main())
