#!/usr/bin/env python3
"""Soldier skeleton round 4: solve chosen rifle aim-grid rows again and put
them into the clip sets, without the whole regeneration (upper.py takes
about 40 minutes a worn layer).

    python3 -I tools/character/soldier_skel4/grid_rows.py --wear carrier|coat|body --rows aim_dr[,aim_dl]
        [--skin BOUND.gmesh] [--out DIR] [--write]

It solves the centre aim as upper.py does (steep_probe.py's set-up), then
each row with upper.py `grid_clip`, splits the one-bone tracks onto the
real bones (rig.py `split_clip`, as clipsets.py split), marks the chest as
the anchor and holds a key at most clipsets.py HOLD_MAX past its limit.
--wear body writes humanoid_aim.clips, coat and carrier humanoid_<wear>.clips.
Without --write the sets go to --out. Prints each row's leg keys past
their limits (they must be 0) and upper.py's grid gates for the row.
"""
import argparse
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a3"))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_skel2"))
import upper as U  # noqa: E402
from clipsets import hold_keys  # noqa: E402

GRID = {"aim_u": (0, 45), "aim_d": (0, -45), "aim_l": (45, 0), "aim_r": (-45, 0),
        "aim_ul": (45, 45), "aim_ur": (-45, 45), "aim_dl": (45, -45), "aim_dr": (-45, -45)}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--wear", required=True, choices=["carrier", "coat", "body"])
    ap.add_argument("--rows", required=True)
    ap.add_argument("--skin", default="genos-debug/soldier/skel4/bound_skel2.gmesh")
    ap.add_argument("--out", default="genos-debug/soldier/skel4/grid_rows")
    ap.add_argument("--write", action="store_true")
    a = ap.parse_args()
    U.WEAR = a.wear
    sk = U.SK = U.Skeleton("assets/rigs/humanoid.skeleton")
    work = os.path.join(a.out, a.wear)
    os.makedirs(work, exist_ok=True)
    rifle = U.Weapon("assets/meshes/m4_rifle.json")
    fitted = U.foregrip_target("assets/meshes/m4_rifle.json")
    if fitted is not None:
        rifle.sockets["foregrip_l"] = fitted[1]
    face = U.face_points("assets/source/soldier/body_cage.gmesh", "target/release/examples/mesh_do", work)
    skin = U.skin_mod.load(a.skin, "target/release/examples/mesh_do", work)
    loco = {c["name"]: c for c in json.load(open("assets/anims/humanoid_locomotion.clips"))["clips"]}
    # The locomotion set is split; the generators read the one-bone form.
    loco = {n: sk.merge_clip(c) for n, c in loco.items()}
    wk = U.first_keys(loco["idle"])[0]["weapon"]
    base = U.stance_base(sk, loco["aim_idle"], wk)
    aim, info = U.solve_aim(sk, base, rifle, face, skin)
    base = U.stance_base(sk, loco["aim_idle"], wk, chest_yaw=U.yaw_of(aim.chest))
    aim, info = U.solve_aim(sk, base, rifle, face, skin)
    if a.wear == "carrier":
        U.clear_pole(sk, aim, "r", U.AIM_POLE_R)
        U.clear_pole(sk, aim, "l", U.POLE_L)
    up = {"rifle": rifle, "face": face, "skin": skin, "start": info["sol"]}
    path = "assets/anims/humanoid_aim.clips" if a.wear == "body" else f"assets/anims/humanoid_{a.wear}.clips"
    doc = json.load(open(path))
    lim = U.LIMITS
    for name in a.rows.split(","):
        yaw, pitch = GRID[name]
        clip, _ = U.grid_clip(sk, aim, name, yaw, pitch, upper=up)
        legs = {b: round(U.key_past(clip, b), 2) for b in U.LEGS if U.key_past(clip, b) > 0}
        clip = sk.split_clip(clip)
        clip["model_space"] = ["chest"]
        held, worst, left = hold_keys(clip, lim)
        print(f"{name}: leg keys past their limits {legs or 'none'}; split hold {held} keys (worst {worst:.2f}), left past {left:.2f}")
        doc["clips"] = [clip if c["name"] == name else c for c in doc["clips"]]
    out = path if a.write else os.path.join(a.out, os.path.basename(path))
    json.dump(doc, open(out, "w"), separators=(",", ":"))
    print("wrote", out)
    print("FAILS:", "; ".join(U.FAILS) if U.FAILS else "none")
    return 0


if __name__ == "__main__":
    sys.exit(main())
