#!/usr/bin/env python3
"""The soldier's production upper-body clips (soldier v2 A3).

Usage (from the repository root):
  python3 -I tools/character/soldier_a3/upper.py [--write] [--out DIR] [--rifle PATH] [--pistol PATH]
      [--body GMESH] [--mesh-do PATH] [--skeleton PATH]

--write     write the clip sets under assets/anims (default: under DIR)
--out DIR   work folder (default ./genos-debug/soldier/a3/clips)
--rifle     the rifle document (default assets/meshes/m4_rifle.json)
--pistol    the pistol document (default assets/meshes/pistol.json)
--body      the soldier body, for the face points of the cheek weld
            (default assets/source/soldier/body_cage.gmesh)
--mesh-do   the mesh_do binary that exports the body
            (default target/release/examples/mesh_do)

It writes:
  humanoid_locomotion.clips  `aim_idle` (upper body replaced; the legs are
                             A1's), `carry` and `regrip` (rifle)
  humanoid_aim.clips         `aim_c` and the 8 poses 45 degrees round it
  humanoid_combat.clips      `fire` (recoil and return) and `reload`
  humanoid_hands.clips       `relaxed_l`, `relaxed_r`, `fist_l`, `fist_r`
  humanoid_m4.clips          `grip_r`, `support_l` (the handguard), and the
                             foregrip options' `support_l_vertical`,
                             `support_l_angled`
  humanoid_pistol.clips      the pistol option's set: `grip_r`, `support_l`,
                             `carry`, `regrip`, `aim_idle`, `aim_c` and its
                             grid, `fire`

The aim: the rifle's sight line goes through the right eye with the eye 9 cm
behind the grip, the butt's upper half in the shoulder pocket, the head
upright (its forward axis on the aim, so the animator's look leaves it), and
the cheek on the stock. A least-squares solve finds the chest, neck, head
cant and right clavicle. The aim grid turns the whole upper body about the
chest (half of the turn in the spine). The carry is the low ready of TC 3-22.9
(figure 6-5): chest upright with a slight lean, the butt just under the
pocket, the muzzle 35 degrees down, the elbows in, the head up. It prints
each gate (PASS or FAIL) and a summary.
"""
import argparse
import json
import os
import secrets
import subprocess
import sys

import numpy as np
from scipy.optimize import least_squares
from scipy.spatial.transform import Rotation

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from body import (BUTT, EYE_R, EYE_Z, MAG_POUCH_L, PISTOL_SIGHT, POCKET_R, SIGHT_Y, STOCK, SUPPORT_L, Pose, Skeleton, Weapon,  # noqa: E402
                  aim_dir, angle, first_keys, hold, look, matrix_euler, point, posture, rot, solve_arm, weapon_frame)
import skin as skin_mod  # noqa: E402

LEAN = 8.0        # chest forward lean in the aim, degrees
BLADE = -18.0     # chest yaw in the aim (to the right: the bladed stance)
POLE_R = (-0.35, -1.0, -0.25)   # right elbow: down, out a little, back
POLE_L = (0.15, -1.0, 0.1)      # left elbow: down under the handguard
# The aim's posture limits (TC 3-22.9 figure 6-7: the head nearly upright, the
# rifle brought up to the eye, the chest not folded).
NECK_MAX = 20.0      # the neck's forward bend from the chest, degrees
CLAVICLE_MAX = 12.0  # the right clavicle's forward (or back) turn, degrees
CLAVICLE_UP_MAX = 10.0  # the right clavicle's turn up (a shrug), degrees
SHOULDER_TOP = 0.065  # the right shoulder's skin top at least this far under the eye, m
FOLD_MAX = 35.0      # the chest's forward bend from the pelvis at every grid pose, degrees
FAILS = []
# Full-body poses for the renders: name -> [(time, Pose)].
PREVIEW = {}


def preview_set(sk):
    from body import full_keys
    clips = []
    for name, frames in PREVIEW.items():
        tracks = {}
        dur = max(t for t, _ in frames) or 1.0
        for t, p in frames:
            eul, off = full_keys(p)
            for b, e in eul.items():
                k = {"time": round(t, 4), "rotation": [round(float(v), 4) for v in e]}
                if b in off:
                    k["offset"] = [round(float(v), 5) for v in off[b]]
                tracks.setdefault(b, []).append(k)
        if len(frames) == 1:
            for b in tracks:
                tracks[b].append(dict(tracks[b][0], time=1.0))
        clips.append({"name": name, "duration": dur, "tracks": [{"bone": b, "keys": k} for b, k in tracks.items()]})
    return {"format": "genos-clip-set", "version": 1, "clips": clips}


def gate(ok, text):
    print(("PASS " if ok else "FAIL ") + text)
    if not ok:
        FAILS.append(text)


def face_points(body, mesh_do, work):
    path = os.path.join(work, "face_points.json")
    if os.path.exists(path):
        return np.array(json.load(open(path)))
    os.makedirs(work, exist_ok=True)
    tmp = os.path.join(work, "face.gmesh")
    subprocess.run(["cp", body, tmp], check=True)
    subprocess.run([mesh_do, tmp, json.dumps([{"command": "save", "path": os.path.join(work, "face.json")}])], check=True, capture_output=True)
    doc = json.load(open(os.path.join(work, "face.json")))["mesh"]
    v = {x[0]: x[1:4] for x in doc["vertices"]}
    ids = [i for p in doc["parts"] if p["name"] in ("head", "jaw") for i in p["vertices"]]
    pts = np.array([v[i] for i in ids])
    keep = pts[(pts[:, 0] < 0.01) & (pts[:, 1] > 1.55) & (pts[:, 1] < 1.69) & (pts[:, 2] > 0.0)]
    json.dump(np.round(keep, 5).tolist(), open(path, "w"))
    for f in ("face.gmesh", "face.json", "face.json.history.json"):
        if os.path.exists(os.path.join(work, f)):
            os.remove(os.path.join(work, f))
    return keep


def stock_gap(face_world, r_rifle, at0):
    """Signed distance (m) from the face to the stock box: < 0 is into the stock."""
    q = (face_world - at0) @ r_rifle  # rifle-frame points, at0 = the rifle's origin in the world
    lo, hi = STOCK
    out = np.maximum(np.maximum(lo - q, q - hi), 0.0)
    outside = np.linalg.norm(out, axis=1)
    inside = np.min(np.minimum(q - lo, hi - q), axis=1)
    d = np.where(np.all((q > lo) & (q < hi), axis=1), -inside, outside)
    return float(d.min())


def base_pose(sk, clip, weapon_key, cancel=False):
    r, o = first_keys(clip)
    p = Pose(sk, r, o, weapon_key)
    if cancel:
        # The aim stance turns the pelvis; the spine turns back, so the chest's base is square.
        w = sk.pose({b: r.get(b, (0, 0, 0)) for b in sk.order}, o)
        p.base["spine"] = w["pelvis"][0].T
    return p


def place(sk, pose, weapon, r_frame, at, q, left_q, r_left, pole_r=POLE_R, pole_l=POLE_L):
    """Both hands on the weapon: its frame `r_frame` with point `q` at `at`; the left wrist on `left_q`."""
    r_h, wrist = hold(sk, pose, pose.world(), weapon, r_frame, at, q)
    miss_r, bend_r = solve_arm(sk, pose, "r", wrist, r_h, pole_r)
    w = pose.world()
    rr, at_ = weapon_frame(sk, w, weapon)
    target = at_(left_q)
    miss_l, bend_l = solve_arm(sk, pose, "l", target, rr @ r_left, pole_l)
    return miss_r, miss_l, bend_r, bend_l


def solve_aim(sk, base, rifle, face, d=(0, 0, 1.0)):
    """The rifle aim along `d`: chest, neck, head cant and right clavicle by least squares."""
    d = np.asarray(d, float)
    r_rifle = look(d)

    def build(x):
        p = base.copy()
        p.chest = rot((x[0], x[1], x[2]))
        p.layer["neck"] = rot((x[3], x[4], x[5]))
        p.layer["clavicle_r"] = rot((0.0, x[7], x[8]))
        p.layer["clavicle_l"] = rot((0.0, -6.0, 0.0))
        w = p.world()
        p.set_world(w, "head", look(d, roll=x[6]))
        w = p.world()
        eye = point(sk, w, "head", EYE_R)
        origin = eye - r_rifle @ np.array([0.0, SIGHT_Y, EYE_Z])
        return p, w, eye, origin

    def resid(x):
        p, w, eye, origin = build(x)
        butt = origin + r_rifle @ BUTT
        pocket = point(sk, w, "clavicle_r", POCKET_R)
        hw = w["head"]
        fw = face @ hw[0].T + hw[1]
        gap = stock_gap(fw, r_rifle, origin)
        r = list((butt - pocket) / 0.004)
        r += [(x[0] - LEAN) / 6, (x[1] - BLADE) / 12, x[2] / 6, x[3] / 15, x[4] / 15, x[5] / 15, x[6] / 8, x[7] / 12, x[8] / 12]
        r.append((gap + 0.005) / 0.003)
        return r

    x0 = np.array([LEAN, BLADE, 0, 10, 0, 0, 0, 0, 0], float)
    sol = least_squares(resid, x0, diff_step=1e-3)
    p, w, eye, origin = build(sol.x)
    butt = origin + r_rifle @ BUTT
    pocket = point(sk, w, "clavicle_r", POCKET_R)
    fw = face @ w["head"][0].T + w["head"][1]
    gap = stock_gap(fw, r_rifle, origin)
    info = {"x": np.round(sol.x, 2).tolist(), "butt_miss": float(np.linalg.norm(butt - pocket)), "cheek": gap}
    left = rifle.sockets["foregrip_l"]
    m = place(sk, p, rifle, r_rifle, origin, np.zeros(3), left, rot(SUPPORT_L))
    info.update(miss_r=m[0], miss_l=m[1], wrist_r=m[2], wrist_l=m[3])
    return p, info


def carry_pose(sk, base, rifle, down=35.0, inward=6.0, below=0.03):
    """The low ready: chest upright (lean 5), head up, butt just under the pocket, muzzle `down` degrees."""
    p = base.copy()
    p.chest = rot((5.0, -16.0, 0.0))
    p.layer["neck"] = rot((-2.0, 4.0, 0.0))
    p.layer["clavicle_r"] = rot((0.0, 4.0, -3.0))
    p.layer["clavicle_l"] = rot((0.0, -20.0, 0.0))
    w = p.world()
    p.set_world(w, "head", look((0, 0, 1.0)))
    w = p.world()
    r_rifle = look(aim_dir(inward, -down))
    pocket = point(sk, w, "clavicle_r", POCKET_R) + np.array([0.0, -below, 0.0])
    origin = pocket - r_rifle @ BUTT
    m = place(sk, p, rifle, r_rifle, origin, np.zeros(3), rifle.sockets["foregrip_l"], rot(SUPPORT_L), pole_r=(0.15, -1.0, -0.6), pole_l=(0.1, -1.0, 0.0))
    return p, {"miss_r": m[0], "miss_l": m[1], "wrist_r": m[2], "wrist_l": m[3]}


def grid_pose(sk, center, yaw, pitch, spine_share=0.5):
    """The aim turned by (yaw, pitch) about the chest; the spine takes `spine_share` of the turn."""
    turn = rot((0, yaw, 0)) @ rot((-pitch, 0, 0))
    rv = Rotation.from_matrix(turn).as_rotvec()
    s = Rotation.from_rotvec(rv * spine_share).as_matrix()
    p = center.copy()
    p.chest = turn @ center.chest
    return p, s


def clip_from(name, keyframes, duration, spine=None):
    """`keyframes`: [(time, Pose.keys())]; `spine`: optional [(time, matrix)]."""
    tracks = {}
    for t, keys in keyframes:
        for b, e in keys.items():
            tracks.setdefault(b, []).append({"time": round(t, 4), "rotation": [round(float(v), 4) for v in e]})
    if spine:
        tracks["spine"] = [{"time": round(t, 4), "rotation": [round(float(v), 4) for v in matrix_euler(m)]} for t, m in spine]
        # The chest key is local: under the spine's turn.
        sp = dict((round(t, 4), m) for t, m in spine)
        for k in tracks["chest"]:
            k["rotation"] = [round(float(v), 4) for v in matrix_euler(sp[k["time"]].T @ rot(k["rotation"]))]
    for keys in tracks.values():
        unwrap(keys)
    return {"name": name, "duration": duration, "tracks": [{"bone": b, "keys": k} for b, k in tracks.items()]}


def unwrap(keys):
    """Each key's Euler angles as the equivalent triple nearest the key before:
    the kernel interpolates each angle linearly, so a jump to the other triple
    (x + 180, 180 - y, z + 180) or across 360 turns the bone the long way."""
    prev = None
    for k in keys:
        x, y, z = k["rotation"]
        if prev is not None:
            best = None
            for cand in ((x, y, z), (x + 180.0, 180.0 - y, z + 180.0)):
                c = [v + 360.0 * round((p - v) / 360.0) for v, p in zip(cand, prev)]
                d = sum((a - b) ** 2 for a, b in zip(c, prev))
                if best is None or d < best[0]:
                    best = (d, c)
            x, y, z = best[1]
            k["rotation"] = [round(float(v), 4) for v in (x, y, z)]
        prev = k["rotation"]


def eye_line(sk, pose, weapon, sight):
    """The right eye's distance (m) from the sight line, and its place along the bore from the sight point."""
    w = pose.world()
    r, at = weapon_frame(sk, w, weapon)
    eye = point(sk, w, "head", EYE_R)
    o = at(sight)
    d = r @ np.array([0.0, 0.0, 1.0])
    v = eye - o
    along = float(v @ d)
    return float(np.linalg.norm(v - d * along)), along


def lerp_pose(sk, a, b, t):
    """Each layer key slerped from `a` to `b` (chest by its model turn)."""
    from body import quat_slerp
    p = a.copy()
    p.chest = quat_slerp(a.chest, b.chest, t)
    for k in set(a.layer) | set(b.layer):
        p.layer[k] = quat_slerp(a.layer.get(k, np.eye(3)), b.layer.get(k, np.eye(3)), t)
    return p


def smooth(x):
    x = min(max(x, 0.0), 1.0)
    return x * x * (3 - 2 * x)


def reload_clip(sk, aim, rifle, step=1 / 120):
    """The magazine change (2.2 s): the rifle comes off the shoulder into the
    workspace, canted so the magazine well faces the left hand; the left hand
    strips the magazine, goes to the pouch, brings a new one, seats it, hits
    the bolt catch, and goes back to the handguard as the rifle returns."""
    w = aim.world()
    r0, at0 = weapon_frame(sk, w, rifle)
    origin0 = at0(np.zeros(3))
    chest0 = w["chest"]
    # The workspace, in the chest's frame: muzzle 20 down, canted 35 to the right, the butt off the shoulder.
    r_ws = r0 @ rot((20.0, 0.0, 0.0)) @ rot((0.0, 0.0, -35.0))
    origin_ws = origin0 + chest0[0] @ np.array([0.03, -0.12, 0.10])
    support = rot(SUPPORT_L)
    # The hand keeps the support turn (in the canted rifle's frame) at the pouch: a turn to a world grip pose spun it 10 degrees a tick.
    mag = rifle.sockets["magazine"]
    # (time, rifle share toward the workspace, left wrist: ("rifle", point) or ("chest", point), hand turn: ("rifle"|"world", matrix))
    plan = [
        (0.0, 0.0, ("rifle", rifle.sockets["foregrip_l"]), ("rifle", support)),
        (0.35, 1.0, ("rifle", mag + np.array([0.05, -0.08, 0.0])), ("rifle", support @ rot((0, 0, 40)))),
        (0.55, 1.0, ("rifle", mag + np.array([0.06, -0.22, 0.0])), ("rifle", support @ rot((0, 0, 40)))),
        (0.9, 1.0, ("chest", MAG_POUCH_L), ("rifle", support @ rot((0, 0, 40)))),
        (1.05, 1.0, ("chest", MAG_POUCH_L), ("rifle", support @ rot((0, 0, 40)))),
        (1.45, 1.0, ("rifle", mag + np.array([0.05, -0.20, 0.0])), ("rifle", support @ rot((0, 0, 40)))),
        (1.65, 1.0, ("rifle", mag + np.array([0.05, -0.09, 0.0])), ("rifle", support @ rot((0, 0, 40)))),
        (1.85, 1.0, ("rifle", np.array([0.04, 0.02, 0.02])), ("rifle", support)),
        (2.2, 0.0, ("rifle", rifle.sockets["foregrip_l"]), ("rifle", support)),
    ]
    head_up = look((0, 0, 1.0))
    frames, pouch_miss, misses = [], [], []
    times = np.round(np.arange(0.0, 2.2 + 1e-6, step), 4)
    for t in times:
        i = max(j for j in range(len(plan)) if plan[j][0] <= t + 1e-9)
        a, b = plan[i], plan[min(i + 1, len(plan) - 1)]
        s = smooth((t - a[0]) / (b[0] - a[0])) if b[0] > a[0] else 0.0
        share = a[1] + (b[1] - a[1]) * s
        from body import quat_slerp
        p = aim.copy()
        r_frame = quat_slerp(r0, r_ws, share)
        org = origin0 + (origin_ws - origin0) * share
        # The head leaves the stock and stays up while the rifle is down.
        w = p.world()
        p.set_world(w, "head", quat_slerp(w["head"][0], head_up, share))
        r_h, wrist = hold(sk, p, p.world(), rifle, r_frame, org, np.zeros(3))
        mr, _ = solve_arm(sk, p, "r", wrist, r_h, POLE_R)
        w = p.world()
        rr, at = weapon_frame(sk, w, rifle)

        def where(spec):
            return at(spec[1]) if spec[0] == "rifle" else point(sk, w, "chest", spec[1])

        def turn(spec):
            return rr @ spec[1] if spec[0] == "rifle" else w["chest"][0] @ spec[1]
        target = where(a[2]) + (where(b[2]) - where(a[2])) * s
        hand = quat_slerp(turn(a[3]), turn(b[3]), s)
        ml, _ = solve_arm(sk, p, "l", target, hand, POLE_L)
        misses.append(max(mr, ml))
        if 0.89 <= t <= 1.06:
            w = p.world()
            pouch_miss.append(float(np.linalg.norm(point(sk, w, "hand_l", sk.head("hand_l")) - point(sk, w, "chest", MAG_POUCH_L))))
        frames.append((float(t), p.keys()))
        PREVIEW.setdefault("reload", []).append((float(t), p))
    return clip_from("reload", frames, 2.2), min(pouch_miss), max(misses)


def fire_clip(sk, aim, name="fire", kick=3.0, back=1.0, duration=0.25):
    """Recoil and return: the chest turns `kick` degrees up and `back` to the
    right about its head in 0.03 s, and eases back to the aim by `duration`."""
    frames = []
    times = [0.0, 0.03, 0.06, 0.1, 0.15, 0.2, duration]
    shape = [0.0, 1.0, 0.75, 0.42, 0.16, 0.04, 0.0]
    for t, a in zip(times, shape):
        p = aim.copy()
        p.chest = rot((-kick * a, -back * a, 0.0)) @ aim.chest
        frames.append((t, p.keys()))
    return clip_from(name, frames, duration)


def regrip_clip(sk, relaxed, carry, rifle, name="regrip", duration=0.45, step=1 / 60):
    """From the relaxed arms (the rifle in the right hand, the left arm down) to the carry."""
    frames = []
    w_c = carry.world()
    r_c, at_c = weapon_frame(sk, w_c, rifle)
    for t in np.round(np.arange(0.0, duration + 1e-6, step), 4):
        s = smooth(t / duration)
        p = lerp_pose(sk, relaxed, carry, s)
        # The left hand comes to the handguard by 80 % of the time.
        s_l = smooth(t / (0.8 * duration))
        p.layer["upper_arm_l"] = lerp_pose(sk, relaxed, carry, s_l).layer["upper_arm_l"]
        p.layer["forearm_l"] = lerp_pose(sk, relaxed, carry, s_l).layer["forearm_l"]
        p.layer["hand_l"] = lerp_pose(sk, relaxed, carry, s_l).layer["hand_l"]
        frames.append((float(t), p.keys()))
    return clip_from(name, frames, duration)


def relaxed_pose(sk, base, weapon_key):
    """The base's own arms as a layer pose (idle arms, rifle in the right hand)."""
    p = base.copy()
    for b in ("neck", "head", "clavicle_l", "clavicle_r", "upper_arm_l", "upper_arm_r", "upper_arm_twist_l", "upper_arm_twist_r",
              "forearm_l", "forearm_r", "forearm_twist_l", "forearm_twist_r", "hand_l", "hand_r"):
        p.layer[b] = base.base[b]
    p.layer["weapon"] = rot(weapon_key)
    w = p.world()
    # The chest's model turn as the base has it.
    loc = p.locals()
    p.chest = w["spine"][0] @ loc["chest"]
    return p


def scaled(clip, name, share):
    """A hand pose with each key's turn scaled by `share` (axis-angle)."""
    tracks = []
    for t in clip["tracks"]:
        keys = []
        for k in t["keys"]:
            rv = Rotation.from_matrix(rot(k["rotation"])).as_rotvec() * share
            keys.append({"time": k["time"], "rotation": [round(float(v), 4) for v in matrix_euler(Rotation.from_rotvec(rv).as_matrix())]})
        tracks.append({"bone": t["bone"], "keys": keys})
    return {"name": name, "duration": clip.get("duration", 0), "tracks": tracks}


def mix(a, b, name, share_b, bones=None):
    """`a` with the bones in `bones` (default all) slerped toward `b` by `share_b`."""
    from body import quat_slerp
    kb = {t["bone"]: t["keys"][0]["rotation"] for t in b["tracks"]}
    tracks = []
    for t in a["tracks"]:
        e = t["keys"][0]["rotation"]
        if t["bone"] in kb and (bones is None or t["bone"] in bones):
            e = matrix_euler(quat_slerp(rot(e), rot(kb[t["bone"]]), share_b))
        tracks.append({"bone": t["bone"], "keys": [{"time": 0, "rotation": [round(float(v), 4) for v in e]}]})
    return {"name": name, "duration": 0, "tracks": tracks}


def pistol_aim(sk, base, pistol):
    """Isosceles: chest square with a lean, head up, arms out, the sight line through the right eye."""
    p = base.copy()
    p.chest = rot((10.0, 0.0, 0.0))
    p.layer["neck"] = rot((4.0, 0.0, 0.0))
    p.layer["clavicle_r"] = rot((0.0, 10.0, 0.0))
    p.layer["clavicle_l"] = rot((0.0, -16.0, 0.0))
    w = p.world()
    p.set_world(w, "head", look((0, 0, 1.0)))
    w = p.world()
    eye = point(sk, w, "head", EYE_R)
    r_frame = look((0, 0, 1.0))
    shoulder = point(sk, w, "upper_arm_r", sk.head("upper_arm_r"))
    shoulder_l = point(sk, w, "upper_arm_l", sk.head("upper_arm_l"))
    reach = np.linalg.norm(sk.head("forearm_r") - sk.head("upper_arm_r")) + np.linalg.norm(sk.head("hand_r") - sk.head("forearm_r"))
    lo, hi = 0.2, 0.9
    for _ in range(40):
        mid = (lo + hi) / 2
        origin = eye + np.array([0, 0, mid]) - r_frame @ PISTOL_SIGHT
        _, wrist = hold(sk, p, w, pistol, r_frame, origin, np.zeros(3))
        left = origin + r_frame @ pistol.sockets["foregrip_l"]
        if max(np.linalg.norm(wrist - shoulder), np.linalg.norm(left - shoulder_l)) > 0.97 * reach:
            hi = mid
        else:
            lo = mid
    origin = eye + np.array([0, 0, lo]) - r_frame @ PISTOL_SIGHT
    m = place(sk, p, pistol, r_frame, origin, np.zeros(3), pistol.sockets["foregrip_l"], rot((0.0, 0.0, -90.0)) @ rot(SUPPORT_L), pole_r=(-0.6, -1.0, 0.0), pole_l=(0.6, -1.0, 0.0))
    return p, {"miss_r": m[0], "miss_l": m[1], "wrist_r": m[2], "wrist_l": m[3], "eye_to_sight": lo}


def pistol_carry(sk, base, pistol):
    """Compressed ready: the pistol at the chest, both hands, muzzle 45 degrees down and forward."""
    p = base.copy()
    p.chest = rot((5.0, 0.0, 0.0))
    p.layer["clavicle_r"] = rot((0.0, 4.0, 0.0))
    p.layer["clavicle_l"] = rot((0.0, -4.0, 0.0))
    w = p.world()
    p.set_world(w, "head", look((0, 0, 1.0)))
    w = p.world()
    r_frame = look(aim_dir(0.0, -15.0))
    at = point(sk, w, "chest", np.array([-0.02, 1.22, 0.30]))
    m = place(sk, p, pistol, r_frame, at, pistol.grip, pistol.sockets["foregrip_l"], rot((0.0, 0.0, -90.0)) @ rot(SUPPORT_L), pole_r=(-0.5, -1.0, -0.3), pole_l=(0.5, -1.0, -0.3))
    return p, {"miss_r": m[0], "miss_l": m[1], "wrist_r": m[2], "wrist_l": m[3]}


def existing_key(path):
    try:
        return json.load(open(path))["key"]
    except (OSError, KeyError, ValueError):
        return secrets.token_hex(8)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--out", default="genos-debug/soldier/a3/clips")
    ap.add_argument("--rifle", default="assets/meshes/m4_rifle.json")
    ap.add_argument("--pistol", default="assets/meshes/pistol.json")
    ap.add_argument("--body", default="assets/source/soldier/body_cage.gmesh")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--skin", default="genos-debug/soldier/a3/render/bound.gmesh")
    args = ap.parse_args()
    sk = Skeleton(args.skeleton)
    rifle, pistol = Weapon(args.rifle), Weapon(args.pistol)
    face = face_points(args.body, args.mesh_do, os.path.join(args.out, "work"))
    skin = skin_mod.load(args.skin, args.mesh_do, os.path.join(args.out, "work")) if os.path.exists(args.skin) else None
    loco_path = "assets/anims/humanoid_locomotion.clips"
    loco = json.load(open(loco_path))
    clips = {c["name"]: c for c in loco["clips"]}
    weapon_key = first_keys(clips["idle"])[0]["weapon"]

    # The rifle aim.
    aim_base = base_pose(sk, clips["aim_idle"], weapon_key, cancel=True)
    aim, info = solve_aim(sk, aim_base, rifle, face)
    dist, along = eye_line(sk, aim, rifle, np.array([0.0, SIGHT_Y, 0.0]))
    print(f"aim: chest/neck/cant/clavicle {info['x']}; wrists miss r {info['miss_r'] * 100:.2f} l {info['miss_l'] * 100:.2f} cm, bend r {info['wrist_r']:.0f} l {info['wrist_l']:.0f} deg")
    gate(dist < 0.01, f"aim_c: eye {dist * 100:.2f} cm from the sight line, {-along * 100:.1f} cm behind the grip")
    gate(info["butt_miss"] < 0.01, f"aim_c: butt {info['butt_miss'] * 100:.2f} cm from the shoulder pocket")
    gate(-0.012 <= info["cheek"] <= 0.005, f"aim_c: cheek weld, face {info['cheek'] * 100:+.2f} cm from the stock (- is pressed in)")
    gate(max(info["miss_r"], info["miss_l"]) < 0.005, "aim_c: both wrists on the rifle")
    pos = posture(sk, aim.world())
    gate(pos["neck"] <= NECK_MAX, f"aim_c: neck bends {pos['neck']:.1f} deg forward (at most {NECK_MAX:.0f})")
    gate(abs(pos["clavicle_r"]) <= CLAVICLE_MAX, f"aim_c: right clavicle {pos['clavicle_r']:+.1f} deg forward (- is back; at most {CLAVICLE_MAX:.0f} either way)")
    gate(pos["clavicle_r_up"] <= CLAVICLE_UP_MAX, f"aim_c: right clavicle {pos['clavicle_r_up']:+.1f} deg up (at most {CLAVICLE_UP_MAX:.0f})")
    if skin is None:
        print(f"UNSURE aim_c: no bound body at {args.skin} for the shoulder hump gate")
    else:
        top = skin_mod.shoulder_top(skin, sk, aim.world())
        gate(top >= SHOULDER_TOP, f"aim_c: right shoulder skin top {top * 100:.1f} cm under the eye (at least {SHOULDER_TOP * 100:.1f}: no hump)")
    PREVIEW["aim_c"] = [(0.0, aim)]

    # The carry.
    carry_base = base_pose(sk, clips["idle"], weapon_key)
    carry, cinfo = carry_pose(sk, carry_base, rifle)
    w = carry.world()
    rr, at = weapon_frame(sk, w, rifle)
    muzzle = np.degrees(np.arcsin(-(rr @ [0, 0, 1])[1]))
    pocket = point(sk, w, "clavicle_r", POCKET_R)
    butt = at(BUTT)
    chest_lean = np.degrees(np.arcsin(-(w["chest"][0] @ [0, 0, 1])[1]))
    head_pitch = np.degrees(np.arcsin(-(w["head"][0] @ [0, 0, 1])[1]))
    elbows = [point(sk, w, f"forearm_{s}", sk.head(f"forearm_{s}")) for s in "rl"]
    gate(30 <= muzzle <= 45, f"carry: muzzle {muzzle:.1f} deg down")
    gate(0.0 <= pocket[1] - butt[1] <= 0.05 and abs(pocket[2] - butt[2]) < 0.05, f"carry: butt {(pocket[1] - butt[1]) * 100:.1f} cm under the pocket, {(butt[2] - pocket[2]) * 100:+.1f} cm ahead")
    gate(0 <= chest_lean <= 12, f"carry: chest lean {chest_lean:.1f} deg forward")
    gate(abs(head_pitch) <= 5, f"carry: head pitch {head_pitch:.1f} deg (looking forward)")
    gate(max(cinfo["miss_r"], cinfo["miss_l"]) < 0.005, f"carry: wrists on the rifle (r {cinfo['miss_r'] * 100:.2f}, l {cinfo['miss_l'] * 100:.2f} cm); wrist bend r {cinfo['wrist_r']:.0f} l {cinfo['wrist_l']:.0f} deg")
    PREVIEW["carry"] = [(0.0, carry)]
    print(f"carry: elbows r x {elbows[0][0]:+.3f} l x {elbows[1][0]:+.3f} m (shoulders at -/+0.207), heights {elbows[0][1]:.2f} {elbows[1][1]:.2f}")

    # The aim grid.
    grid = {}
    for name, (yaw, pitch) in {"aim_c": (0, 0), "aim_u": (0, 45), "aim_d": (0, -45), "aim_l": (45, 0), "aim_r": (-45, 0),
                               "aim_ul": (45, 45), "aim_ur": (-45, 45), "aim_dl": (45, -45), "aim_dr": (-45, -45)}.items():
        p, s = grid_pose(sk, aim, yaw, pitch)
        # The check: the rifle's bore on the aim, on a pose with the spine's share in the spine.
        wp = p.world()
        rr, _ = weapon_frame(sk, wp, rifle)
        err = np.degrees(np.arccos(np.clip(rr @ [0, 0, 1] @ aim_dir(yaw, pitch), -1, 1)))
        dist, _ = eye_line(sk, p, rifle, np.array([0.0, SIGHT_Y, 0.0]))
        gate(err < 1.0 and dist < 0.01, f"{name}: bore {err:.2f} deg off the aim, eye {dist * 100:.2f} cm from the sight line")
        q = p.copy()
        q.base = dict(q.base, spine=q.base["spine"] @ s)
        fold = posture(sk, q.world())["fold"]
        gate(fold <= FOLD_MAX, f"{name}: chest {fold:.1f} deg forward of the pelvis (at most {FOLD_MAX:.0f})")
        grid[name] = clip_from(name, [(0.0, p.keys())], 0, spine=[(0.0, s)])
        if name in ("aim_ul", "aim_dr"):
            q = p.copy()
            q.base = dict(q.base, spine=q.base["spine"] @ s)
            PREVIEW[name] = [(0.0, q)]

    # Fire, reload, re-grip.
    fire = fire_clip(sk, aim)
    reload, pouch, reload_miss = reload_clip(sk, aim, rifle)
    gate(pouch <= 0.01, f"reload: left wrist {pouch * 100:.2f} cm from the magazine pouch")
    gate(reload_miss < 0.01, f"reload: hands on their targets within {reload_miss * 100:.2f} cm")
    relaxed = relaxed_pose(sk, carry_base, weapon_key)
    regrip = regrip_clip(sk, relaxed, carry, rifle)

    # aim_idle: A1's legs, the new upper body, the spine square over the turned pelvis.
    aim_idle = clips["aim_idle"]
    keys = aim.keys()
    spine = matrix_euler(aim_base.base["spine"])
    kept = [t for t in aim_idle["tracks"] if t["bone"] not in keys and t["bone"] != "spine"]
    # The clip's spine squares the chest's parent (spine world = identity), so its chest key is the chest's model turn.
    upper = []
    for b, e in keys.items():
        k = {"time": 0.0, "rotation": [round(float(v), 4) for v in e]}
        upper.append({"bone": b, "keys": [k, dict(k, time=aim_idle["duration"])]})
    k = {"time": 0.0, "rotation": [round(float(v), 4) for v in spine]}
    upper.append({"bone": "spine", "keys": [k, dict(k, time=aim_idle["duration"])]})
    aim_idle = dict(aim_idle, tracks=kept + upper)

    def layer_clip(name, pose, duration=1.0):
        c = clip_from(name, [(0.0, pose.keys()), (duration, pose.keys())], duration)
        return c

    carry_clip = layer_clip("carry", carry)

    # Hands: the test fixture's curls are the source (made per ANIMATION.md, "Hand poses").
    th = {c["name"]: c for c in json.load(open("assets/test/anims/test_humanoid_hands.clips"))["clips"]}
    tr = {c["name"]: c for c in json.load(open("assets/test/anims/test_humanoid_rifle.clips"))["clips"]}
    tp = {c["name"]: c for c in json.load(open("assets/test/anims/test_humanoid_pistol.clips"))["clips"]}
    hands = [dict(th[n], name=n) for n in ("relaxed_l", "relaxed_r", "fist_l", "fist_r")]
    support = dict(tr["support_l"], name="support_l")
    m4 = [dict(tr["grip_r"], name="grip_r"), support,
          mix(support, th["fist_l"], "support_l_vertical", 0.85),
          mix(support, th["fist_l"], "support_l_angled", 0.35)]

    # The pistol set.
    pa_base = base_pose(sk, clips["aim_idle"], weapon_key, cancel=True)
    paim, pinfo = pistol_aim(sk, pa_base, pistol)
    dist, along = eye_line(sk, paim, pistol, PISTOL_SIGHT)
    gate(dist < 0.01, f"pistol aim: eye {dist * 100:.2f} cm from the sight line, {-along * 100:.0f} cm behind the rear sight")
    gate(max(pinfo["miss_r"], pinfo["miss_l"]) < 0.01, f"pistol aim: wrists r {pinfo['miss_r'] * 100:.2f} l {pinfo['miss_l'] * 100:.2f} cm; bend r {pinfo['wrist_r']:.0f} l {pinfo['wrist_l']:.0f}")
    PREVIEW["pistol_aim"] = [(0.0, paim)]
    pcarry, pcinfo = pistol_carry(sk, carry_base, pistol)
    PREVIEW["pistol_carry"] = [(0.0, pcarry)]
    gate(max(pcinfo["miss_r"], pcinfo["miss_l"]) < 0.01, f"pistol carry: wrists r {pcinfo['miss_r'] * 100:.2f} l {pcinfo['miss_l'] * 100:.2f} cm; bend r {pcinfo['wrist_r']:.0f} l {pcinfo['wrist_l']:.0f}")
    pgrid = []
    for name, (yaw, pitch) in {"aim_c": (0, 0), "aim_u": (0, 45), "aim_d": (0, -45), "aim_l": (45, 0), "aim_r": (-45, 0),
                               "aim_ul": (45, 45), "aim_ur": (-45, 45), "aim_dl": (45, -45), "aim_dr": (-45, -45)}.items():
        p, s = grid_pose(sk, paim, yaw, pitch)
        pgrid.append(clip_from(name, [(0.0, p.keys())], 0, spine=[(0.0, s)]))
    paim_idle_upper = []
    for b, e in paim.keys().items():
        kk = {"time": 0.0, "rotation": [round(float(v), 4) for v in e]}
        paim_idle_upper.append({"bone": b, "keys": [kk, dict(kk, time=aim_idle["duration"])]})
    paim_idle_upper.append(next(t for t in upper if t["bone"] == "spine"))
    pistol_set = [dict(tp["grip_r"], name="grip_r"), dict(tp["support_l"], name="support_l"), layer_clip("carry", pcarry),
                  regrip_clip(sk, relaxed, pcarry, pistol), dict(aim_idle, tracks=kept + paim_idle_upper), *pgrid,
                  fire_clip(sk, paim, kick=5.0, back=0.5, duration=0.22)]

    # Write.
    loco["clips"] = [c for c in loco["clips"] if c["name"] not in ("aim_idle", "carry", "regrip")] + [aim_idle, carry_clip, regrip]
    skel = {"path": "assets/rigs/humanoid.skeleton", "key": sk.key}
    sets = {
        "humanoid_locomotion.clips": loco["clips"],
        "humanoid_aim.clips": list(grid.values()),
        "humanoid_combat.clips": [fire, reload],
        "humanoid_hands.clips": hands,
        "humanoid_m4.clips": m4,
        "humanoid_pistol.clips": pistol_set,
    }
    folder = "assets/anims" if args.write else args.out
    os.makedirs(folder, exist_ok=True)
    for name, cl in sets.items():
        key = existing_key(os.path.join("assets/anims", name))
        doc = {"format": "genos-clip-set", "version": 1, "key": key, "skeleton": skel, "clips": cl}
        with open(os.path.join(folder, name), "w") as fh:
            json.dump(doc, fh, separators=(",", ":"))
    print(f"wrote {len(sets)} clip sets to {folder}")
    os.makedirs(args.out, exist_ok=True)
    json.dump(preview_set(sk), open(os.path.join(args.out, "preview.clips"), "w"), separators=(",", ":"))
    print(f"wrote {os.path.join(args.out, 'preview.clips')}")
    print(f"SUMMARY {'PASS' if not FAILS else 'FAIL'}: {len(FAILS)} gate(s) failed")
    return 1 if FAILS else 0


if __name__ == "__main__":
    sys.exit(main())
