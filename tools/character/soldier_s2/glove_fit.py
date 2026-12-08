"""Fit a glove shell over the hand skin without the folds a plain normal offset
makes in the finger webs.

Input: the dressed document right after the glove faces were duplicated and
separated (the glove still lies on the skin). Each glove vertex is matched to
the body vertex under it and placed at body + body normal * offset. Where the
layer_check rule finds a body vertex through the glove (a web fold), the
offset of the glove vertices around it shrinks, and the pass repeats.

Writes a mesh_do step list of moves (one select and one select_move a vertex).
"""
import argparse
import json
import os
import sys

import numpy as np
from scipy.spatial import cKDTree

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import layer_gaps as L  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the unmoved glove part")
    ap.add_argument("out", help="step list to write")
    ap.add_argument("--part", default="gloves", help="glove part (default gloves)")
    ap.add_argument("--offset", type=float, default=0.004, help="glove offset over the skin, metres (default 0.004)")
    ap.add_argument("--floor", type=float, default=0.0026, help="smallest offset a web vertex may take, metres (default 0.0026)")
    ap.add_argument("--spread", type=float, default=0.008, help="radius around a through vertex whose glove offset shrinks, metres (default 0.008)")
    ap.add_argument("--passes", type=int, default=8, help="most passes (default 8)")
    a = ap.parse_args()

    ids, pos, index, faces, parts = L.load(a.document)
    body_cs, body_vs = L.part_faces(index, faces, parts, "body")
    glove_cs, glove_vs = L.part_faces(index, faces, parts, a.part)
    bsel, bn = L.vertex_normals(pos, body_cs, body_vs)
    bnorm = {int(v): bn[k] for k, v in enumerate(bsel)}
    bkd = cKDTree(pos[bsel])
    g = np.array(sorted(glove_vs))
    d, k = bkd.query(pos[g])
    if d.max() > 1e-6:
        sys.exit(f"the glove has moved off the skin ({d.max() * 1000:.2f} mm); run on the unmoved glove")
    under = bsel[k]
    t = np.full(len(g), a.offset)
    gkd = cKDTree(pos[g])
    start = pos.copy()
    hits = np.zeros(len(bsel), dtype=int)
    for p in range(a.passes):
        work = start.copy()
        for j, gv in enumerate(g):
            n = bnorm[int(under[j])]
            # a 0.03 mm slide off the normal: a ray along the normal would hit the
            # glove vertex exactly, where a hit on its corner triangles is luck
            side = np.cross(n, [0.31, 0.95, 0.17])
            side /= max(np.linalg.norm(side), 1e-12)
            work[gv] = start[under[j]] + n * t[j] + side * 3e-5
        tri = L.tris(glove_cs)
        fwd, back = L.ray_hits(work[bsel], bn, work[tri], 0.05)
        through = (back < fwd) & np.isfinite(back)
        short = np.isfinite(fwd) & ~through & (fwd < a.floor - 1e-6)
        print(f"pass {p + 1}: through {int(through.sum())}, under floor {int(short.sum())}")
        if not through.any():
            break
        for kk in np.nonzero(through)[0]:
            hits[kk] += 1
            for j in gkd.query_ball_point(start[bsel[kk]], a.spread):
                # shrink a web fold first; a fold that stays opens with a thicker glove
                t[j] = max(a.floor, t[j] * 0.8) if hits[kk] <= 5 else min(0.007, t[j] * 1.2)
    cmds = []
    for j, gv in enumerate(g):
        delta = work[gv] - start[gv]
        cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[gv])]})
        cmds.append({"command": "select_move", "delta": [round(float(x), 10) for x in delta]})
    json.dump(cmds, open(a.out, "w"))
    print(f"wrote {len(cmds) // 2} moves")


if __name__ == "__main__":
    main()
