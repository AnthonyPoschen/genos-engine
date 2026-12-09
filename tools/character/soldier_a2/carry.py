#!/usr/bin/env python3
"""The rifle carry (soldier v2 A2): `carry`, the upper body at the low ready.

Usage (from the repository root):
  python3 -I tools/character/soldier_a2/carry.py [--write] [--pitch DEG] [--yaw DEG] [--drop M]
      [--rifle PATH] [--weapon-socket x,y,z,rx,ry,rz] [--skeleton PATH] [--out DIR]

--write          replace `carry` in assets/anims/humanoid_locomotion.clips
                 (default: write DIR/humanoid_locomotion.clips)
--pitch DEG      the muzzle's turn down from the aim (default 32)
--yaw DEG        the muzzle's turn in, to the left (default 22)
--drop M         how far the stock comes down from the shoulder (default 0.06)
--rifle PATH     the rifle document with grip_r and foregrip_l sockets
                 (default assets/meshes/m4_rifle.json; the master rifle)
--weapon-socket  the character's weapon socket (default: the one
                 tools/character/soldier_a1/scene_tests.sh uses)
--out DIR        work folder (default ./genos-debug/soldier/a2/clips)

`carry` is `aim_idle` at time 0 (spine to hands and the weapon bone, the pose
the aim, fire and reload clips start from) with the rifle turned down and in
about the stock's back end, and the stock lowered. The rifle and both hands
move as one: the right hand keeps its grip, and the left wrist goes on the
rifle's `foregrip_l` with the hand turned as at `aim_idle`. Each arm is solved again
with the elbow in the plane it bends in at `aim_idle`. The spine, chest, neck,
head and clavicles keep `aim_idle`. It prints how far each wrist is from its
socket (the gate is 1 cm) and the rifle's angle below level.
"""
import argparse
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
from rig import Skeleton, axis_angle, between, euler_matrix, matrix_euler  # noqa: E402

SOCKET = "-0.609728,0.940439,0.131846,27.458,31.422,-3.877"
UPPER = ("spine", "chest", "neck", "head", "clavicle_l", "clavicle_r", "upper_arm_l", "upper_arm_r",
         "upper_arm_twist_l", "upper_arm_twist_r", "forearm_l", "forearm_r", "forearm_twist_l", "forearm_twist_r",
         "hand_l", "hand_r", "weapon")


def first_keys(clip):
    return {t["bone"]: (np.array(t["keys"][0]["rotation"], float), np.array(t["keys"][0].get("offset", (0, 0, 0)), float)) for t in clip["tracks"]}


def rifle_sockets(path):
    doc = json.load(open(path))
    return {s["name"]: np.array(s["position"], float) for s in doc["sockets"]}


class Rifle:
    """Where a rifle point lands: the rifle's grip_r on the character's weapon socket, on the weapon bone."""

    def __init__(self, sk, socket, sockets):
        n = [float(x) for x in socket.split(",")]
        self.pos, self.rot = np.array(n[:3]), euler_matrix(n[3:])
        self.grip = sockets["grip_r"]
        self.sockets = sockets
        self.sk = sk

    def point(self, world, q):
        rest = self.pos + self.rot @ (np.asarray(q, float) - self.grip)
        return self.sk.point(world, "weapon", rest)

    def axis(self, world, d):
        return world["weapon"][0] @ self.rot @ np.asarray(d, float)


def solve_arm(sk, world, side, wrist, hand_rot):
    """Upper arm and forearm world rotations so the wrist lands on `wrist`, the
    elbow kept in the plane it bends in now; the hand's world rotation is `hand_rot`."""
    ua, fa, hd = f"upper_arm_{side}", f"forearm_{side}", f"hand_{side}"
    s = sk.point(world, ua, sk.head(ua))
    e = sk.point(world, fa, sk.head(fa))
    w = sk.point(world, hd, sk.head(hd))
    a, b = np.linalg.norm(e - s), np.linalg.norm(w - e)
    d_vec = wrist - s
    d = min(np.linalg.norm(d_vec), a + b - 1e-5)
    axis = d_vec / np.linalg.norm(d_vec)
    # The bend plane's normal, from the elbow now.
    pole = e - s - axis * ((e - s) @ axis)
    pole /= np.linalg.norm(pole)
    x = (a * a - b * b + d * d) / (2 * d)
    h = np.sqrt(max(a * a - x * x, 0.0))
    elbow = s + axis * x + pole * h
    r_ua = between(e - s, elbow - s) @ world[ua][0]
    # The forearm follows the upper arm's turn, then turns to the wrist.
    r_fa0 = r_ua @ world[ua][0].T @ world[fa][0]
    rest_dir = sk.head(hd) - sk.head(fa)
    r_fa = between(r_fa0 @ rest_dir, wrist - elbow) @ r_fa0
    return r_ua, r_fa, hand_rot


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--pitch", type=float, default=32.0)
    ap.add_argument("--yaw", type=float, default=22.0)
    ap.add_argument("--drop", type=float, default=0.06)
    ap.add_argument("--rifle", default="assets/meshes/m4_rifle.json")
    ap.add_argument("--weapon-socket", default=SOCKET)
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--out", default="genos-debug/soldier/a2/clips")
    args = ap.parse_args()
    sk = Skeleton(args.skeleton)
    loco_path = "assets/anims/humanoid_locomotion.clips"
    loco = json.load(open(loco_path))
    aim = next(c for c in loco["clips"] if c["name"] == "aim_idle")
    keys = first_keys(aim)
    rot = {b: k[0] for b, k in keys.items()}
    off = {b: k[1] for b, k in keys.items() if np.any(k[1])}
    world = sk.pose(rot, off)
    rifle = Rifle(sk, args.weapon_socket, rifle_sockets(args.rifle))
    fore_l = rifle.sockets["foregrip_l"]
    wrist_l = sk.point(world, "hand_l", sk.head("hand_l"))
    aim_miss = np.linalg.norm(rifle.point(world, fore_l) - wrist_l)
    # The stock's back end: the rifle's rearmost point on its axis (the M4's stock is about 0.33 m behind the grip).
    stock = rifle.point(world, rifle.grip + np.array([0.0, 0.07, -0.30]))
    forward = rifle.axis(world, (0, 0, 1))
    up = rifle.axis(world, (0, 1, 0))
    side = np.cross(up, forward)
    q = axis_angle((0, 1, 0), args.yaw) @ axis_angle(side, args.pitch)
    shift = np.array([0.0, -args.drop, 0.0])

    def moved(r, t):
        # The rigid turn about the stock, then the drop: world point p -> q (p - stock) + stock + shift.
        return q @ r, q @ (t - stock) + stock + shift

    hand_r = moved(*world["hand_r"])
    hand_l = moved(*world["hand_l"])
    target_r = hand_r[0] @ sk.head("hand_r") + hand_r[1]
    # The left wrist goes on the moved rifle's foregrip_l (aim_idle leaves it a few cm off; the IK closes that).
    rifle_moved = moved(*world["weapon"])
    target_l = rifle_moved[0] @ (rifle.pos + rifle.rot @ (fore_l - rifle.grip)) + rifle_moved[1]
    new_world = dict(world)
    for s, tgt, hr in (("r", target_r, hand_r[0]), ("l", target_l, hand_l[0])):
        r_ua, r_fa, r_hd = solve_arm(sk, world, s, tgt, hr)
        parent = world[f"clavicle_{s}"][0]
        rot[f"upper_arm_{s}"] = matrix_euler(parent.T @ r_ua)
        rot[f"forearm_{s}"] = matrix_euler(r_ua.T @ r_fa)
        rot[f"hand_{s}"] = matrix_euler(r_fa.T @ r_hd)
    new_world = sk.pose(rot, off)
    miss_r = np.linalg.norm(sk.point(new_world, "hand_r", sk.head("hand_r")) - target_r)
    wrist_l2 = sk.point(new_world, "hand_l", sk.head("hand_l"))
    miss_l = np.linalg.norm(rifle.point(new_world, fore_l) - wrist_l2)
    fwd2 = rifle.axis(new_world, (0, 0, 1))
    below = np.degrees(np.arcsin(-fwd2[1]))
    yaw2 = np.degrees(np.arctan2(fwd2[0], fwd2[2]))
    muzzle = rifle.point(new_world, rifle.sockets.get("muzzle", rifle.grip + np.array([0, 0, 0.5])))
    print(f"aim_idle: left wrist {aim_miss * 100:.2f} cm from foregrip_l")
    print(f"carry: right wrist {miss_r * 100:.2f} cm from its target, left wrist {miss_l * 100:.2f} cm from foregrip_l")
    print(f"carry: rifle {below:.1f} deg below level, {yaw2:.1f} deg yaw (+ left), muzzle at {np.round(muzzle, 3).tolist()}")
    tracks = []
    for t in aim["tracks"]:
        if t["bone"] not in UPPER:
            continue
        k = {"time": 0.0, "rotation": [round(float(v), 4) for v in rot[t["bone"]]]}
        if t["bone"] in off:
            k["offset"] = [round(float(v), 5) for v in off[t["bone"]]]
        tracks.append({"bone": t["bone"], "keys": [k, dict(k, time=1.0)]})
    for b in UPPER:
        if b not in {t["bone"] for t in tracks} and b in rot:
            k = {"time": 0.0, "rotation": [round(float(v), 4) for v in rot[b]]}
            tracks.append({"bone": b, "keys": [k, dict(k, time=1.0)]})
    carry = {"name": "carry", "duration": 1.0, "tracks": tracks}
    loco["clips"] = [c for c in loco["clips"] if c["name"] != "carry"] + [carry]
    path = loco_path if args.write else os.path.join(args.out, "humanoid_locomotion.clips")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w") as fh:
        json.dump(loco, fh, separators=(",", ":"))
    print(f"wrote {path}")


if __name__ == "__main__":
    main()
