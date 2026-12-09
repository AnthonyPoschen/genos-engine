"""Tuck the coat's hem under the belt: write a mesh_do step list.

The coat ends under the belt (the belt covers 0.97 to 1.06 m). On the torso
(|x| < --torso), each coat vertex under --top is pulled toward the trousers
until it is --gap over them (full under --full, fading to nothing at --top),
so the cloth lies on the hips under the belt instead of flaring out; a hem
vertex under --hem moves up to --hem, so the hem stays hidden under the belt.
Re-fit the coat's clearances after it (fit.sh).
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import contact  # noqa: E402
import layer_gaps as L  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the coat and the trousers")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--gap", type=float, default=0.007, help="coat over the trousers at the waist, metres (default 0.007; SPEC minimum 6 mm)")
    ap.add_argument("--full", type=float, default=1.035, help="full pull under this height, metres (default 1.035)")
    ap.add_argument("--top", type=float, default=1.075, help="no pull over this height, metres (default 1.075)")
    ap.add_argument("--hem", type=float, default=0.986, help="lowest hem height, metres (default 0.986: 14 mm over the belt's lower edge)")
    ap.add_argument("--torso", type=float, default=0.24, help="torso half width: the sleeves are left alone, metres (default 0.24)")
    a = ap.parse_args()
    ids, pos, index, faces, parts = L.load(a.document)
    cv = np.array(sorted({index[v] for v in L.tree(parts, "coat")}))
    p = pos[cv]
    m = (p[:, 1] < a.top) & (np.abs(p[:, 0]) < a.torso)
    tt = pos[L.tris(L.part_faces(index, faces, parts, "trousers")[0])]
    near = np.array(p[m], float)
    g = contact.closest_dist(p[m], tt, 0.06, near)
    steps = []
    moved = 0
    for k, (v, q, gap) in enumerate(zip(cv[m], p[m], g)):
        w = float(np.clip((a.top - q[1]) / (a.top - a.full), 0, 1))
        d = np.zeros(3)
        if np.isfinite(gap) and gap > a.gap:
            to = near[k] - q
            ln = np.linalg.norm(to)
            if ln > 1e-9:
                d += to / ln * (gap - a.gap) * w
        if q[1] < a.hem:
            d[1] += a.hem - q[1]
        if np.linalg.norm(d) > 1e-5:
            steps.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[v])]})
            steps.append({"command": "select_move", "delta": [round(float(x), 7) for x in d]})
            moved += 1
    json.dump(steps, open(a.out, "w"))
    print(f"coat_tuck: {moved} of {len(cv)} coat vertices moved (median gap over the trousers before {np.median(g[np.isfinite(g)]) * 1000:.1f} mm)")


if __name__ == "__main__":
    main()
