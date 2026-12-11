"""Soldier skeleton round 3: the rifle aim's centre and chosen grid rows only
(upper.py's solve, nothing written), with the numbers the grid gates read.

    python3 -I tools/character/soldier_skel3/steep_probe.py [--wear carrier] [--rows aim_d,aim_u] [--skin BOUND.gmesh]
"""
import argparse
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a3"))
import upper as U  # noqa: E402
from body import past_limits, posture, stance, point, weapon_frame, aim_dir, pocket_of, BUTT, SIGHT_Y, EYE_R, neck_rom  # noqa: E402

GRID = {"aim_c": (0, 0), "aim_u": (0, 45), "aim_d": (0, -45), "aim_l": (45, 0), "aim_r": (-45, 0),
        "aim_ul": (45, 45), "aim_ur": (-45, 45), "aim_dl": (45, -45), "aim_dr": (-45, -45)}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--wear", default="carrier")
    ap.add_argument("--rows", default="aim_d,aim_u")
    ap.add_argument("--skin", default="genos-debug/soldier/skel3/bound_skel2.gmesh")
    ap.add_argument("--out", default="genos-debug/soldier/skel3/probe_work")
    ap.add_argument("--set", action="append", default=[], help="NAME=VALUE: an upper.py constant for this run")
    ap.add_argument("--no-skin", action="store_true")
    a = ap.parse_args()
    import json
    for kv in a.set:
        k, v = kv.split("=")
        setattr(U, k, float(v))
    U.WEAR = a.wear
    sk = U.SK = U.Skeleton("assets/rigs/humanoid.skeleton")
    rifle = U.Weapon("assets/meshes/m4_rifle.json")
    fitted = U.foregrip_target("assets/meshes/m4_rifle.json")
    if fitted is not None:
        rifle.sockets["foregrip_l"] = fitted[1]
    face = U.face_points("assets/source/soldier/body_cage.gmesh", "target/release/examples/mesh_do", os.path.join(a.out, "work"))
    skin = None if a.no_skin else U.skin_mod.load(a.skin, "target/release/examples/mesh_do", os.path.join(a.out, "work"))
    clips = {c["name"]: c for c in json.load(open("assets/anims/humanoid_locomotion.clips"))["clips"]}
    wk = U.first_keys(clips["idle"])[0]["weapon"]
    base = U.stance_base(sk, clips["aim_idle"], wk)
    aim, info = U.solve_aim(sk, base, rifle, face, skin)
    base = U.stance_base(sk, clips["aim_idle"], wk, chest_yaw=U.yaw_of(aim.chest))
    aim, info = U.solve_aim(sk, base, rifle, face, skin)
    if a.wear == "carrier":
        U.clear_pole(sk, aim, "r", U.AIM_POLE_R)
        U.clear_pole(sk, aim, "l", U.POLE_L)
    w = aim.world()
    print(f"aim_c: face yaw {info['face_yaw']:+.1f} pitch {info['face_pitch']:+.1f}; curve {info['curve']}; butt {info['butt_miss'] * 100:.2f} cm; cheek {info['cheek'] * 100:+.2f}; "
          f"wrist r {info['wrist_r']:.0f} l {info['wrist_l']:.0f}; past {past_limits(sk, w)}; x {info['x']}")
    up = {"rifle": rifle, "face": face, "skin": skin, "start": info["sol"]}
    for name in a.rows.split(","):
        yaw, pitch = GRID[name]
        clip, wp = U.grid_clip(sk, aim, name, yaw, pitch, upper=up)
        rr, at = weapon_frame(sk, wp, rifle)
        err = np.degrees(np.arccos(np.clip(rr @ [0, 0, 1] @ aim_dir(yaw, pitch), -1, 1)))
        q = rr.T @ (point(sk, wp, "clavicle_r", pocket_of(U.WEAR)) - at(np.zeros(3)))
        miss = float(np.linalg.norm(q - np.array([0.0, np.clip(q[1], -0.066, 0.065), BUTT[2]])))
        eye = point(sk, wp, "head", EYE_R)
        v = eye - at(np.array([0.0, SIGHT_Y, 0.0]))
        dist = float(np.linalg.norm(v - (rr @ [0, 0, 1]) * (v @ (rr @ [0, 0, 1]))))
        s = stance(sk, wp, yaw)
        print(f"  {name}: pocket in the rifle frame {np.round(q * 100, 1).tolist()} cm (butt at {np.round(BUTT * 100, 1).tolist()}); x {up.get('info', {}).get(name, {}).get('x')} eye_z {up.get('info', {}).get(name, {}).get('eye_z')} butt_up {up.get('info', {}).get(name, {}).get('butt_up')}")
        gi = up.get("info", {}).get(name, {})
        print(f"{name}: bore {err:.2f} eye {dist * 100:.2f} cm butt {miss * 100:.2f} cm | fold {posture(sk, wp)['fold']:+.1f} lean {s['lean']:+.1f} roll {s['head_roll']:+.1f} | "
              f"neck {neck_rom(sk, wp)['flexion']:+.1f} | face {gi.get('face_yaw', 0):+.1f}/{gi.get('face_pitch', 0):+.1f} curve {gi.get('curve')} wrist r {gi.get('wrist_r', 0):.0f} | past {past_limits(sk, wp)} left {sk.left_off}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
