"""torso_smooth.py BODY.json OUT.json [--sigma-x 0.02] [--sigma-y 0.025]: write a mesh_do list that
lays the torso's front and back into smooth masses.

The S1 torso's front profile was a polyline of cage-density steps (a point on the
pectoral, a dent under it, a step at the rib edge, lumps down the belly). Each skin
vertex of the torso that faces forward (or back) gets the Gaussian-weighted mean
depth of its neighbours on the same side (sigma-x across, sigma-y down the body),
faded to no change at the edge of the region (|x| 0.16 m, y 0.92 to 1.43 m), so the
masses stay and the steps go. Arms, hands and legs are not moved. Check the result
with tools/character/torso_profile.py.
"""
import argparse
import json
import math

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("body")
ap.add_argument("out")
ap.add_argument("--sigma-x", type=float, default=0.02)
ap.add_argument("--sigma-y", type=float, default=0.025)
a = ap.parse_args()

d = json.load(open(a.body))["mesh"]
V = {v[0]: v[1:4] for v in d["vertices"]}
F = [f[1] for f in d["faces"]]
P = {p["name"]: set(p["vertices"]) for p in d["parts"]}
skip = set()
for n in P:
    if n.startswith(("arm_", "hand_", "leg_", "head", "eye", "ear")):
        skip |= P[n]
N = {v: [0.0, 0.0, 0.0] for v in V}
for c in F:
    n = [0.0, 0.0, 0.0]
    for i in range(len(c)):
        p, q = V[c[i]], V[c[(i + 1) % len(c)]]
        n[0] += (p[1] - q[1]) * (p[2] + q[2])
        n[1] += (p[2] - q[2]) * (p[0] + q[0])
        n[2] += (p[0] - q[0]) * (p[1] + q[1])
    for v in c:
        for k in range(3):
            N[v][k] += n[k]
X1, Y0, Y1 = 0.16, 0.92, 1.43


def fade(p):
    fx = min(1.0, max(0.0, (X1 - abs(p[0])) / 0.03))
    fy = min(1.0, max(0.0, (p[1] - Y0) / 0.04), max(0.0, (Y1 - p[1]) / 0.04))
    return fx * fy


cmds = []
moved = 0
for side in (1, -1):
    region = []
    for v, p in V.items():
        if v in skip or abs(p[0]) > X1 or not (Y0 <= p[1] <= Y1):
            continue
        n = N[v]
        l = math.sqrt(sum(x * x for x in n)) or 1.0
        if side * n[2] / l > 0.4:
            region.append(v)
    for v in region:
        p = V[v]
        w_sum = z_sum = 0.0
        for u in region:
            q = V[u]
            dx, dy = (q[0] - p[0]) / a.sigma_x, (q[1] - p[1]) / a.sigma_y
            if abs(dx) > 3 or abs(dy) > 3:
                continue
            w = math.exp(-0.5 * (dx * dx + dy * dy))
            w_sum += w
            z_sum += w * q[2]
        n = N[v]
        facing = side * n[2] / (math.sqrt(sum(x * x for x in n)) or 1.0)
        # no change where the side of the torso begins, full change facing front (or back)
        turn = min(1.0, max(0.0, (facing - 0.4) / 0.35))
        dz = (z_sum / w_sum - p[2]) * fade(p) * turn
        if abs(dz) > 1e-5:
            cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [v]})
            cmds.append({"command": "select_move", "delta": [0.0, 0.0, dz]})
            moved += 1
json.dump(cmds, open(a.out, "w"))
print(moved, "vertices moved")
