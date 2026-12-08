"""Soldier v2 S1 fix after the S3a skeleton fit: move the elbow down the arm and
bring the shoulder girdle forward. Writes a mesh_do step list of moves.

Elbow: the arm's lathe rings above the elbow slide along the upper-arm axis
(0 at the shoulder joint, +--elbow at the elbow), the rings below are re-laid from
the new elbow to the unchanged wrist (their shape, taper and twist kept). The
elbow loops move as a set.

Girdle: the arm moves forward by --forward at the shoulder joint, fading to 0 at
the wrist (the hand stays); torso vertices near the arm root follow with a
cosine falloff over --radius.

Joints as body_landmarks.py measures them (the S3a fit rules).
"""
import argparse
import json

import numpy as np


def axis(points):
    c = points.mean(0)
    _, _, vt = np.linalg.svd(points - c)
    return c, vt[0] / np.linalg.norm(vt[0])


def meet(c1, d1, c2, d2):
    w = c1 - c2
    a, b, c = d1 @ d1, d1 @ d2, d2 @ d2
    dd, e = d1 @ w, d2 @ w
    den = a * c - b * b
    return 0.5 * ((c1 + d1 * (b * e - c * dd) / den) + (c2 + d2 * (a * e - b * dd) / den))


def rotation(a, b):
    a, b = a / np.linalg.norm(a), b / np.linalg.norm(b)
    v = np.cross(a, b)
    c = float(np.dot(a, b))
    if np.linalg.norm(v) < 1e-12:
        return np.eye(3)
    k = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]])
    return np.eye(3) + k + k @ k / (1 + c)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="body document (JSON)")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--elbow", type=float, default=0.05, help="how far the elbow moves down the arm, metres (default 0.05)")
    ap.add_argument("--forward", type=float, default=0.045, help="girdle move forward at the shoulder joint, metres (default 0.045)")
    ap.add_argument("--radius", type=float, default=0.12, help="torso falloff around the arm root, metres (default 0.12)")
    a = ap.parse_args()

    m = json.load(open(a.document))["mesh"]
    P = {v[0]: np.array(v[1:], float) for v in m["vertices"]}
    parts = {q["name"]: q["vertices"] for q in m["parts"]}
    parent = {q["name"]: q.get("parent") for q in m["parts"]}

    def tree(n):
        out = set(parts[n])
        for k, p in parent.items():
            if p == n:
                out |= tree(k)
        return out

    new = {}
    root_rings = []
    for side, sgn in (("l", 1.0), ("r", -1.0)):
        ids = sorted(parts["arm_" + side])
        rings = [ids[k:k + 24] for k in range(0, len(ids), 24)]
        cent = np.array([np.mean([P[i] for i in r], axis=0) for r in rings])
        uc, ud = axis(cent[2:8])
        fc, fd = axis(cent[9:18])
        if ud[1] > 0:
            ud = -ud
        if fd[1] > 0:
            fd = -fd
        # shoulder joint: as body_landmarks.py (acromion line at x 0.2155, 3 cm down, 1.8 cm in)
        top = max((P[i] for i in ids[:48]), key=lambda p: p[1])
        g = np.array([sgn * (0.2155 - 0.018), top[1] - 0.030, uc[2]])
        S = uc + ud * np.dot(g - uc, ud)
        E = meet(uc, ud, fc, fd)
        W = np.mean([P[i] for i in parts[f"hand_{side}_wrist_ring"]], axis=0)
        Lu, Lf = np.linalg.norm(E - S), np.linalg.norm(W - E)
        E2 = E + ud * a.elbow
        d2 = (W - E2) / np.linalg.norm(W - E2)
        L2 = np.linalg.norm(W - E2)
        R = rotation(fd, d2)
        total = Lu + Lf
        for r, c in zip(rings, cent):
            u = np.dot(c - S, ud) / Lu
            for i in r:
                p = P[i]
                if u <= 1.0:
                    q = p + ud * max(u, 0.0) * a.elbow
                    s = max(u, 0.0) * Lu / total
                else:
                    rel = p - E
                    ax = np.dot(rel, fd)
                    q = E2 + d2 * (ax * L2 / Lf) + R @ (rel - fd * ax)
                    s = (Lu + np.dot(c - E, fd)) / total
                q = q + np.array([0, 0, a.forward * (1.0 - min(max(s, 0.0), 1.0))])
                new[i] = q
        root_rings.append(np.array([P[i] for i in rings[0]]))
    # torso near the arm roots
    skip = set()
    for n in ("arm_l", "arm_r", "hand_l", "hand_r", "head", "eyeball_l", "eyeball_r", "leg_l", "leg_r"):
        skip |= tree(n)
    roots = np.concatenate(root_rings)
    for i in tree("body") - skip:
        p = P[i]
        dmin = np.min(np.linalg.norm(roots - p, axis=1))
        if dmin < a.radius:
            w = 0.5 * (1 + np.cos(np.pi * dmin / a.radius))
            new[i] = p + np.array([0, 0, a.forward * w])
    cmds = []
    for i, q in new.items():
        d = q - P[i]
        if np.linalg.norm(d) > 1e-7:
            cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(i)]})
            cmds.append({"command": "select_move", "delta": [round(float(x), 7) for x in d]})
    json.dump(cmds, open(a.out, "w"))
    print(f"{len(cmds) // 2} vertices moved")


if __name__ == "__main__":
    main()
