"""Soldier skeleton round 3: head-turn and look clips for the neck close-ups.
Each clip is one pose of a source clip (the idle carry) with the head turned
on the chest by the look's turn, put on neck_1, neck_2 and head by the
skeleton's head_turn rule (rig.py `solve_chain`), each bone inside its limit.

    python3 -I tools/character/soldier_skel3/look_clips.py FROM.clips OUT.clips [--clip m4_rifle_idle] [--time 0]

Writes look_left and look_right (60 degrees of twist), look_up (40 back),
look_down (45 forward) and look_ahead (none), and prints each bone's part and
the degrees the chain left off.
"""
import argparse
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
sys.path.insert(0, os.path.join(HERE, ".."))
import joint_limits as jl  # noqa: E402
from rig import Skeleton, euler_matrix, matrix_euler, rotation_at  # noqa: E402

LOOKS = {"look_ahead": {}, "look_left": {"twist": 60.0}, "look_right": {"twist": -60.0}, "look_up": {"flex": -40.0}, "look_down": {"flex": 45.0}}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("src")
    ap.add_argument("out")
    ap.add_argument("--clip", default="m4_rifle_idle")
    ap.add_argument("--time", type=float, default=0.0)
    a = ap.parse_args()
    sk = Skeleton("assets/rigs/humanoid.skeleton")
    doc = json.load(open(a.src))
    src = next(c for c in doc["clips"] if c["name"] == a.clip)
    keys = {t["bone"]: rotation_at(t["keys"], a.time) for t in src["tracks"]}
    whole0 = euler_matrix(keys.get("neck_1", (0, 0, 0))) @ euler_matrix(keys.get("neck_2", (0, 0, 0))) @ euler_matrix(keys.get("head", (0, 0, 0)))
    axes = sk.chains["neck"]["axes"]
    out = []
    for name, turn in LOOKS.items():
        t = {k: turn.get(k, 0.0) for k in ("flex", "side", "twist")}
        whole = whole0 @ jl.qmatrix(jl.compose(t, axes))
        (r1, r2, r3), left = sk.solve_chain("neck", whole)
        k = dict(keys)
        k["neck_1"], k["neck_2"], k["head"] = matrix_euler(r1), matrix_euler(r2), matrix_euler(r3)
        tracks = [{"bone": b, "keys": [{"time": 0.0, "rotation": [round(float(x), 4) for x in e]}]} for b, e in k.items()]
        for tr in src["tracks"]:
            off = [kk for kk in tr["keys"] if "offset" in kk]
            if off:
                next(x for x in tracks if x["bone"] == tr["bone"])["keys"][0]["offset"] = off[0]["offset"]
        out.append({"name": name, "duration": 0.01, "tracks": tracks})
        parts = [jl.decompose(jl.qfrom_matrix(m), sk.chains["neck"]["bone_axes"][i]) for i, m in enumerate((r1, r2, r3))]
        print(name, " ".join(f"{b} " + "/".join(f"{p[c]:+.1f}" for c in ("flex", "side", "twist")) for b, p in zip(("neck_1", "neck_2", "head"), parts)), f"left off {left:.1f}")
    json.dump({"format": "genos-clip-set", "version": 1, "clips": out}, open(a.out, "w"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
