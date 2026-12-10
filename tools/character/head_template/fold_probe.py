"""fold_probe.py DOC [LIMIT] [--offset X Y Z]: the ear-zone fold check of the templates test
(base_head_open_and_closed_are_clean_quads_...): faces within 15 mm of parts ear_l and ear_r, the turn
inside a face and across an edge. Prints the count past 160 degrees (the test's limit), the worst turn,
and each hit past LIMIT (default 150) with the three nearest ear cage vertices (ring:spoke, mm).
--offset: the template's placement on a body (body = template + offset), as for ear_gate.py."""
import json
import sys
from collections import defaultdict

import numpy as np

args = sys.argv[1:]
off = np.zeros(3)
if "--offset" in args:
    i = args.index("--offset")
    off = np.array([float(v) for v in args[i + 1:i + 4]])
    del args[i:i + 4]
doc = json.load(open(args[0]))
lim = float(args[1]) if len(args) > 1 else 150.0
m = doc["mesh"] if "mesh" in doc else doc
V = {v[0]: np.array(v[1:4]) for v in m["vertices"]}
F = {f[0]: f[1] for f in m["faces"]}
P = {p["name"]: set(p["vertices"]) for p in m["parts"]}
ear = np.array([V[k] for n in ("ear_l", "ear_r") if n in P for k in P[n]])
zone = {k for k, p in V.items() if np.min(np.sum((ear - p) ** 2, axis=1)) < 0.015 ** 2}

import os
c = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../crates/meshkernel/src/templates/head_cage.json")))
names = "B1 B2 H0 H1 H2 H3 O1 O2 O3 O4 O5 C0 C1 C2 C3".split()
pts, labs = [], []
for n, r in zip(names, c["ear_rings"]):
    for k, p in enumerate(r):
        pts.append(p); labs.append(f"{n}:{k}")
for key, lab in (("ear_attach", "A"), ("ear_skin_mid", "M"), ("ear_skin_fillet", "Fi"), ("ear_floor", "F")):
    for i, p in enumerate(c[key]):
        pts.append(p); labs.append(f"{lab}:{2 * i}")
pts = np.array(pts)


def near(q):
    q = np.array([abs(q[0] - off[0]), q[1] - off[1], q[2] - off[2]])
    d = np.linalg.norm(pts - q, axis=1)
    o = np.argsort(d)[:3]
    return " ".join(f"{labs[i]}({d[i] * 1e3:.1f})" for i in o)


normals, edges, hits, worst = {}, defaultdict(list), [], 0.0
for f, cs in F.items():
    if not any(v in zone for v in cs):
        continue
    p = [V[k] for k in cs]
    fan = [np.cross(p[k] - p[0], p[k + 1] - p[0]) for k in range(1, len(p) - 1)]
    fan = [a / np.linalg.norm(a) for a in fan if np.linalg.norm(a) > 1e-18]
    inner = max(np.degrees(np.arccos(np.clip(np.dot(a, b), -1, 1))) for a in fan for b in fan)
    worst = max(worst, inner)
    if inner > min(lim, 160.0):
        hits.append((inner, "face", np.mean(p, 0)))
    n = sum(np.cross(p[k] - p[0], p[k + 1] - p[0]) for k in range(1, len(p) - 1))
    normals[f] = n / np.linalg.norm(n)
    for i, a in enumerate(cs):
        b = cs[(i + 1) % len(cs)]
        edges[(min(a, b), max(a, b))].append(f)
for e, fs in edges.items():
    if len(fs) == 2:
        t = np.degrees(np.arccos(np.clip(np.dot(normals[fs[0]], normals[fs[1]]), -1, 1)))
        worst = max(worst, t)
        if t > min(lim, 160.0):
            hits.append((t, "edge", 0.5 * (V[e[0]] + V[e[1]])))
hits.sort(key=lambda h: -h[0])
print(f"ear zone: {sum(h[0] > 160 for h in hits)} past 160, worst {worst:.1f}")
for t, kind, q in [h for h in hits if h[0] > lim][:12]:
    if q[0] > off[0]:
        p = q - off
        print(f"  {t:6.1f} {kind} x {p[0]*1e3:.1f} y {p[1]*1e3:.1f} z {p[2]*1e3:.1f} (template)  near {near(q)}")
