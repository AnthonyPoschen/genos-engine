#!/usr/bin/env python3
"""Gap from each worn part near the head and neck to the skin, before and after a reshape.

Usage: layer_gaps.py BEFORE.json AFTER.json

For the collars, the chin strap, the chin cup and the eyewear: the median and the
smallest distance (mm) of the part's vertices to the nearest skin vertex, and the
count of vertices inside the skin (on the inner side of the nearest skin normal).
A reshape that keeps every layer on its skin shows the same numbers before and after.
"""

import json
import sys

import numpy as np
from scipy.spatial import cKDTree

SKIN = ("body", "head", "jaw", "lips", "nose", "neck_ring", "scalp")
PARTS = ("combat_shirt_collar", "collar", "hem_collar", "tshirt", "combat_shirt", "chin_cup", "chin_strap", "chin_buckle", "eyewear", "eyewear_lens", "nose_pads")


def measure(path):
    m = json.load(open(path))["mesh"]
    ids = [v[0] for v in m["vertices"]]
    ix = {i: n for n, i in enumerate(ids)}
    P = np.array([v[1:4] for v in m["vertices"]])
    N = np.zeros_like(P)
    for _, c in m["faces"]:
        c = [ix[i] for i in c]
        for k in range(1, len(c) - 1):
            f = np.cross(P[c[k]] - P[c[0]], P[c[k + 1]] - P[c[0]])
            N[[c[0], c[k], c[k + 1]]] += f
    N /= np.maximum(np.linalg.norm(N, axis=1, keepdims=True), 1e-12)
    parts = {p["name"]: [ix[i] for i in p["vertices"]] for p in m["parts"]}
    skin = sorted({i for n in SKIN for i in parts.get(n, [])})
    tree = cKDTree(P[skin])
    res = {}
    for n in PARTS:
        vs = [i for i in parts.get(n, []) if P[i][1] > 1.45]
        if not vs:
            continue
        d, j = tree.query(P[vs])
        s = np.array(skin)[j]
        inside = ((P[vs] - P[s]) * N[s]).sum(axis=1) < -0.0005
        res[n] = (np.median(d) * 1000, d.min() * 1000, int(inside.sum()), len(vs))
    return res


def main():
    a, b = measure(sys.argv[1]), measure(sys.argv[2])
    print(f"{'part (above 1.45 m)':22s} {'median before':>13s} {'after':>6s} {'min before':>10s} {'after':>6s} {'inside before':>13s} {'after':>6s}")
    for n in a:
        x, y = a[n], b.get(n, (0, 0, 0, 0))
        print(f"{n:22s} {x[0]:13.2f} {y[0]:6.2f} {x[1]:10.2f} {y[1]:6.2f} {x[2]:13d} {y[2]:6d}  of {x[3]}")


if __name__ == "__main__":
    main()
