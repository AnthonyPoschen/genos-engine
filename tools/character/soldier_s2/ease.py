"""Give a cloth cage its ease: push each vertex of a part out along the body
normal under it by a profile of the garment (bagginess at the knee, blousing
over the boot top, sleeve and cuff volume, boot shaft volume). Writes a
mesh_do step list of moves; smooth and re-fit the clearances after it.

Profiles (extra metres over the shell already built):
  trousers  0 at the seat, 9 mm at the knee and shin, 16 mm bloused over the
            boot top (0.21 to 0.27 m), 0 inside the boot (under 0.20 m)
  coat      3 mm on the torso, 13 mm on the sleeves (from |x| 0.17), 18 mm
            on the cuff (the last 7 cm before the wrist); at 7 mm the sleeves
            read as skin
  boots     5 mm on the shaft (0.08 to 0.21 m), 4 mm over the toe box
"""
import argparse
import json

import numpy as np
from scipy.spatial import cKDTree


def interp(y, table):
    ys = [t[0] for t in table]
    vs = [t[1] for t in table]
    return float(np.interp(y, ys, vs))


TROUSERS = [(0.0, 0.0), (0.200, 0.0), (0.215, 0.004), (0.235, 0.016), (0.265, 0.014), (0.30, 0.009), (0.50, 0.009), (0.70, 0.006), (0.85, 0.002), (0.95, 0.0), (2.0, 0.0)]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON)")
    ap.add_argument("part", choices=["trousers", "coat", "boots"], help="cloth part to ease")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--scale", type=float, default=1.0, help="scale on the whole profile (default 1)")
    a = ap.parse_args()
    m = json.load(open(a.document))["mesh"]
    ids = [v[0] for v in m["vertices"]]
    P = {v[0]: np.array(v[1:], float) for v in m["vertices"]}
    parts = {q["name"]: q for q in m["parts"]}

    def tree(n):
        out = set(parts[n]["vertices"])
        for k, q in parts.items():
            if q.get("parent") == n:
                out |= tree(k)
        return out

    body = tree("body") - tree("eyeball_l") - tree("eyeball_r")
    normal = {i: np.zeros(3) for i in body}
    for _, cs in m["faces"]:
        if all(c in body for c in cs):
            p = [P[c] for c in cs]
            n = np.zeros(3)
            for k in range(len(p)):
                n += np.cross(p[k], p[(k + 1) % len(p)])
            for c in cs:
                normal[c] += n
    bids = sorted(body)
    bpos = np.array([P[i] for i in bids])
    bn = np.array([normal[i] / max(np.linalg.norm(normal[i]), 1e-12) for i in bids])
    kd = cKDTree(bpos)
    wrists = [np.mean([P[i] for i in parts[f"hand_{s}_wrist_ring"]["vertices"]], axis=0) for s in ("l", "r")]
    arm_x = 0.17
    cmds = []
    for i in sorted(tree(a.part)):
        p = P[i]
        _, k = kd.query(p, k=6)
        n = bn[k].mean(axis=0)
        n /= max(np.linalg.norm(n), 1e-12)
        if a.part == "trousers":
            extra = interp(p[1], TROUSERS)
        elif a.part == "coat":
            dw = min(np.linalg.norm(p - w) for w in wrists)
            if abs(p[0]) > arm_x and p[1] > 1.0:
                extra = 0.013 + 0.005 * float(np.clip((0.12 - dw) / 0.05, 0, 1))
            else:
                extra = 0.003
        else:
            extra = 0.0
            if 0.08 < p[1] < 0.215:
                extra = 0.005
            elif p[1] <= 0.08 and p[2] > 0.10:
                extra = 0.004
        extra *= a.scale
        if extra > 1e-5:
            cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(i)]})
            cmds.append({"command": "select_move", "delta": [round(float(x), 7) for x in n * extra]})
    json.dump(cmds, open(a.out, "w"))
    print(f"{a.part}: {len(cmds) // 2} vertices eased")


if __name__ == "__main__":
    main()
