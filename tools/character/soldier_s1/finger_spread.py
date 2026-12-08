"""Spread the fingers of both hands so a glove fits between them: each finger
turns away from the middle of the hand, by --spread metres at its tip relative to
its neighbours, fading to nothing at the knuckle (the palm does not move).
Writes a mesh_do step list of moves."""
import argparse
import json

import numpy as np

# lateral move at the fingertip, in units of --spread (index toward the thumb)
SHARE = {"index": 1.5, "middle": 0.5, "ring": -0.5, "pinky": -1.5}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("document", help="body document (JSON)")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--spread", type=float, default=0.002, help="added gap between neighbouring fingertips, metres (default 0.002)")
    ap.add_argument("--ramp", type=float, default=0.035, help="distance from the knuckle over which the move grows, metres (default 0.035)")
    a = ap.parse_args()
    m = json.load(open(a.document))["mesh"]
    P = {v[0]: np.array(v[1:], float) for v in m["vertices"]}
    parts = {q["name"]: q["vertices"] for q in m["parts"]}
    wrist_of = {}
    cmds = []
    for side in ("l", "r"):
        wrist = np.mean([P[i] for i in parts[f"hand_{side}_wrist_ring"]], axis=0)
        wrist_of[side] = wrist
        roots = {}
        for f in SHARE:
            pts = np.array([P[i] for i in parts[f"hand_{side}_{f}"]])
            d = np.linalg.norm(pts - wrist, axis=1)
            roots[f] = pts[d <= np.percentile(d, 10)].mean(axis=0)
        lateral = roots["index"] - roots["pinky"]
        lateral /= np.linalg.norm(lateral)
        for f, share in SHARE.items():
            for i in parts[f"hand_{side}_{f}"]:
                w = min(max(np.linalg.norm(P[i] - roots[f]) / a.ramp, 0.0), 1.0)
                delta = lateral * share * a.spread * w
                if np.linalg.norm(delta) > 1e-7:
                    cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(i)]})
                    cmds.append({"command": "select_move", "delta": [round(float(x), 7) for x in delta]})
    json.dump(cmds, open(a.out, "w"))
    print(f"{len(cmds) // 2} vertices moved")


if __name__ == "__main__":
    main()
