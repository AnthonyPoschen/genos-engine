#!/usr/bin/env python3
"""Fit the standard humanoid skeleton (skills/humanoid/RIG.md) to the soldier
v2 body cage, and write it as a genos-skeleton document.

Usage (from the repository root):
  python3 -I tools/character/soldier_s3a/fit_skeleton.py BODY.json OUT.skeleton
      [--groups-from assets/test/rigs/test_humanoid.skeleton]

BODY.json is the body document saved as JSON
(`mesh_do body_cage.gmesh '{"command":"save","path":"BODY.json"}' --no-save`).
OUT keeps its key when it exists. Every joint comes from a measurement of the
body (section centres, ring centroids, the hand template's knuckle rings);
the anatomical offsets are named constants below. The left side is fitted;
the right side is its exact mirror (x -> -x), so mirrored clips need no
per-bone correction.
"""
import argparse
import json
import os
import sys
from collections import defaultdict

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from meshgeom import Skin  # noqa: E402

# Anatomical depths and heights (metres) for a 1.78 m adult male.
HIP_Y = 0.900  # hip joint centre: greater trochanter level (SPEC)
KNEE_Y = 0.490  # knee flexion axis: the narrowest section between thigh and calf, a little above
# Knee axis: this share of the knee depth behind the front surface (through
# the femoral condyles). At 0.38 the body kept a 4 degree rest bend, but a
# deep squat lost 12 to 14 % of the knee volume; at 0.50 it keeps 97 to 99 %.
KNEE_BACK = 0.50
ANKLE_Y = 0.080  # ankle axis: between the malleoli (widest ankle section)
BALL_Z = 0.145  # ball of the foot: the widest forefoot section
PELVIS_Y = 0.950  # pelvis pivot: between the hip joints and the top of the sacrum
L3_Y, L3_DEPTH = 1.080, 0.065  # spine head: L3 body centre, this far in front of the back skin
T7_Y, T7_DEPTH = 1.290, 0.075  # chest head: T7 body centre
# neck head: the C7/T1 joint. ANSUR II puts the cervicale (the C7 spine) 0.231 m
# and the tragion about 0.13 m under the vertex (male means at 1.756 m), so
# the cervicale is 0.10 m under the ear canal; the atlanto-occipital joint
# (C1 below) is 3 cm under the canal, and C7/T1 sits about 1 cm over the
# cervicale tip: 1.530 m on this 1.779 m body, a 9 cm rise to C1. It was
# 1.475 m (the acromion height) and the neck bone 0.155 m (S3b, 2026-12-10).
C7_Y, C7_DEPTH = 1.530, 0.060
C1_BELOW_EAR, C1_BEHIND_EAR = 0.030, 0.010  # head head: the atlanto-occipital joint under the ear canal
CONCHA_FLOOR = 0.002  # ear canal: the concha vertices within this of the ear's innermost x
SC_X, SC_Y, SC_DEPTH = 0.025, 1.445, 0.018  # sternoclavicular joint beside the sternal notch
ACROMION_X = 0.2155  # acromion tip: half the S1 biacromial breadth (0.431 m at the acromion line)
GH_BELOW_ACROMION, GH_INSIDE_ACROMION = 0.030, 0.018  # glenohumeral centre (MESH.md)
GRIP = (0.095, -0.012, 0.025)  # closed-grip centre in the right hand frame: along, across (index +), palmar
FIXTURE_SOCKET_TURN = (22.0, 16.0, 0.0)  # test_fixtures.rs WEAPON_SOCKET rotation (Euler degrees)
WEAPON_LENGTH = 0.25
THUMB_METACARPAL = 0.046  # CMC to MCP (hand template)
# Hand template knuckle rings after the body's one subdivision, counted from
# the finger part's root ring: PIP and DIP at the template's dorsal crease
# rings (12, 18); the thumb's MCP and IP at its crease rings (6, 14). The
# finger MCP is at ring 1, under the knuckle bump that S1 put on the palm's
# last row (the metacarpal head): the template's MCP crease ring (4) sits
# 1.5 cm past the bump, on the proximal phalanx.
FINGER_LEVELS = (1, 12, 18, 24)
THUMB_LEVELS = (6, 14, 20)


def euler_matrix(deg):
    """R = Rz Ry Rx, the mesh kernel's Euler order (meshcheck skin.rs `about`)."""
    x, y, z = np.radians(deg)
    rx = np.array([[1, 0, 0], [0, np.cos(x), -np.sin(x)], [0, np.sin(x), np.cos(x)]])
    ry = np.array([[np.cos(y), 0, np.sin(y)], [0, 1, 0], [-np.sin(y), 0, np.cos(y)]])
    rz = np.array([[np.cos(z), -np.sin(z), 0], [np.sin(z), np.cos(z), 0], [0, 0, 1]])
    return rz @ ry @ rx


def matrix_euler(r):
    y = np.arcsin(-np.clip(r[2, 0], -1, 1))
    x = np.arctan2(r[2, 1], r[2, 2])
    z = np.arctan2(r[1, 0], r[0, 0])
    return np.degrees([x, y, z])


def mirror(p):
    return [-p[0], p[1], p[2]]


def r6(p):
    return [round(float(c), 6) for c in p]


def section(skin, y, keep):
    seg = skin.slice_plane([0, y, 0], [0, 1, 0]).reshape(-1, 3)
    return seg[keep(seg)]


def midline(skin, y):
    """Back and front skin z on the centre line at height y."""
    zs = []
    for a, b in skin.slice_plane([0, y, 0], [0, 1, 0]):
        if (a[0] < 0) != (b[0] < 0):
            w = a[0] / (a[0] - b[0])
            zs.append(a[2] + w * (b[2] - a[2]))
    return min(zs), max(zs)


def axis_fit(points):
    c = points.mean(0)
    _, _, vt = np.linalg.svd(points - c)
    d = vt[0]
    return c, d / np.linalg.norm(d)


def closest_on_line(p, c, d):
    return c + d * np.dot(p - c, d)


def ear_canal(skin):
    """The ear canal: the deepest floor of the left concha (the ear vertices
    nearest the skull, not the root ring or the fillet skin). A head with no
    ear part takes the mean of the head's side band at ear height."""
    if "ear_l" not in skin.parts:
        head = skin.part_points("head")
        return head[(head[:, 1] > 1.58) & (head[:, 1] < 1.72) & (head[:, 0] > 0.072)].mean(0)
    ids = skin.parts["ear_l"] - skin.parts.get("ear_root_l", set()) - skin.parts.get("ear_skin_l", set())
    ear = np.array([skin.pos[i] for i in sorted(ids)])
    return ear[ear[:, 0] < ear[:, 0].min() + CONCHA_FLOOR].mean(0)


def lines_meet(c1, d1, c2, d2):
    """Midpoint of the closest points of two lines."""
    w = c1 - c2
    a, b, c = d1 @ d1, d1 @ d2, d2 @ d2
    d, e = d1 @ w, d2 @ w
    den = a * c - b * b
    s = (b * e - c * d) / den
    t = (a * e - b * d) / den
    return 0.5 * ((c1 + s * d1) + (c2 + t * d2))


def finger_rings(skin, adj, part):
    ids = skin.parts[part]
    root = [v for v in ids if any(n not in ids for n in adj[v])]
    level = {v: 0 for v in root}
    frontier = list(root)
    while frontier:
        nxt = []
        for v in frontier:
            for n in adj[v]:
                if n in ids and n not in level:
                    level[n] = level[v] + 1
                    nxt.append(n)
        frontier = nxt
    rings = defaultdict(list)
    for v, k in level.items():
        rings[k].append(skin.pos[v])
    return {k: np.mean(v, axis=0) for k, v in rings.items()}


def hand_frame(wrist, middle, index, pinky):
    """Hand axes: along the hand, across the knuckles (index side), palm normal."""
    a = middle - wrist
    a /= np.linalg.norm(a)
    b = index - pinky
    b -= a * (b @ a)
    b /= np.linalg.norm(b)
    return np.array([a, b, np.cross(a, b)])


def fit(body, fixture):
    skin = Skin(body)
    adj = defaultdict(set)
    for f in skin.faces:
        for k in range(len(f)):
            adj[f[k]].add(f[(k + 1) % len(f)])
            adj[f[(k + 1) % len(f)]].add(f[k])
    j = {}

    # Legs (left, +X).
    left = lambda s: s[:, 0] > 0.012  # noqa: E731
    back, front = midline(skin, HIP_Y)
    knee_s = section(skin, KNEE_Y, left)
    ankle_s = section(skin, ANKLE_Y, left)
    ball_s = skin.slice_plane([0, 0, BALL_Z], [0, 0, 1]).reshape(-1, 3)
    ball_s = ball_s[(ball_s[:, 0] > 0.02) & (ball_s[:, 1] < 0.2)]
    leg_x = 0.5 * (knee_s[:, 0].min() + knee_s[:, 0].max())
    j["thigh"] = np.array([leg_x, HIP_Y, 0.5 * (back + front)])
    kz0, kz1 = knee_s[:, 2].min(), knee_s[:, 2].max()
    j["shin"] = np.array([leg_x, KNEE_Y, kz1 - KNEE_BACK * (kz1 - kz0)])
    j["foot"] = np.array([0.5 * (ankle_s[:, 0].min() + ankle_s[:, 0].max()), ANKLE_Y, 0.5 * (ankle_s[:, 2].min() + ankle_s[:, 2].max())])
    j["toes"] = np.array([0.5 * (ball_s[:, 0].min() + ball_s[:, 0].max()), 0.5 * (ball_s[:, 1].min() + ball_s[:, 1].max()), BALL_Z])
    toe_tip = skin.part_points("leg_l")
    toe_tip = toe_tip[np.argmax(toe_tip[:, 2])]
    j["toes_tail"] = np.array([j["toes"][0], j["toes"][1] - 0.006, toe_tip[2] - 0.012])

    # Spine on the centre line, from the back skin.
    hips_mid = np.array([0.0, HIP_Y, j["thigh"][2]])
    j["root"] = np.array([0.0, 0.0, hips_mid[2]])
    j["pelvis"] = np.array([0.0, PELVIS_Y, 0.5 * sum(midline(skin, PELVIS_Y)) - 0.02])
    j["spine"] = np.array([0.0, L3_Y, midline(skin, L3_Y)[0] + L3_DEPTH])
    j["chest"] = np.array([0.0, T7_Y, midline(skin, T7_Y)[0] + T7_DEPTH])
    j["neck"] = np.array([0.0, C7_Y, midline(skin, C7_Y)[0] + C7_DEPTH])
    head = skin.part_points("head")
    ear = ear_canal(skin)
    j["head"] = np.array([0.0, ear[1] - C1_BELOW_EAR, ear[2] - C1_BEHIND_EAR])
    crown = head[np.argmax(head[:, 1])]
    j["head_tail"] = np.array([0.0, crown[1], j["head"][2]])

    # Arm: ring centroids of the 24-vertex lathe rings.
    arm_ids = sorted(skin.parts["arm_l"])
    rings = [np.mean([skin.pos[i] for i in arm_ids[k:k + 24]], axis=0) for k in range(0, len(arm_ids), 24)]
    rings = np.array(rings)
    upper_c, upper_d = axis_fit(rings[2:8])
    fore_c, fore_d = axis_fit(rings[9:18])
    if upper_d[1] > 0:
        upper_d = -upper_d
    if fore_d[1] > 0:
        fore_d = -fore_d
    # Acromion: the top of the shoulder in the frontal slice through the arm, at ACROMION_X.
    seg = skin.slice_plane([0, 0, upper_c[2]], [0, 0, 1]).reshape(-1, 3)
    near = seg[(seg[:, 1] > 1.38) & (np.abs(seg[:, 0] - ACROMION_X) < 0.004)]
    acromion = np.array([ACROMION_X, near[:, 1].max(), upper_c[2]])
    guess = acromion - np.array([GH_INSIDE_ACROMION, GH_BELOW_ACROMION, 0.0])
    j["upper_arm"] = closest_on_line(guess, upper_c, upper_d)
    j["forearm"] = lines_meet(upper_c, upper_d, fore_c, fore_d)
    wrist = skin.part_points("hand_l_wrist_ring").mean(0)
    j["hand"] = wrist
    j["upper_arm_twist"] = 0.5 * (j["upper_arm"] + j["forearm"])
    j["forearm_twist"] = 0.5 * (j["forearm"] + j["hand"])
    back_c, front_c = midline(skin, SC_Y)
    front_sc = skin.ray(np.array([SC_X, SC_Y, 0.0]), [0, 0, 1])
    j["clavicle"] = np.array([SC_X, SC_Y, front_sc - SC_DEPTH])

    # Fingers from the template's knuckle rings.
    for finger in ["index", "middle", "ring", "pinky"]:
        r = finger_rings(skin, adj, f"hand_l_{finger}")
        for n, lv in enumerate(FINGER_LEVELS[:3], start=1):
            j[f"{finger}_{n}"] = r[lv]
        j[f"{finger}_tail"] = r[FINGER_LEVELS[3]]
    r = finger_rings(skin, adj, "hand_l_thumb")
    mcp = r[THUMB_LEVELS[0]]
    meta = mcp - r[0]
    meta /= np.linalg.norm(meta)
    j["thumb_1"] = mcp - THUMB_METACARPAL * meta
    j["thumb_2"] = mcp
    j["thumb_3"] = r[THUMB_LEVELS[1]]
    j["thumb_tail"] = r[THUMB_LEVELS[2]]

    # Weapon: the bone head is the closed-grip centre (GRIP in this right
    # hand's frame); the bore (the bone's direction) and the socket's turn
    # are the fixture's, carried from the fixture's right hand frame into
    # this one (held.rs: a weapon's grip_r lands on the weapon socket).
    fx = {b["name"]: b for b in fixture["bones"]}
    P = lambda n: np.array(fx[n]["position"])  # noqa: E731
    f_frame = hand_frame(P("hand_r"), P("middle_1_r"), P("index_1_r"), P("pinky_1_r"))
    m = lambda p: np.array(mirror(p))  # noqa: E731
    n_frame = hand_frame(m(j["hand"]), m(j["middle_1"]), m(j["index_1"]), m(j["pinky_1"]))
    turn = n_frame.T @ f_frame
    # Palmar is minus the frame's third axis (the curled fingers go that way).
    w_head = m(j["hand"]) + n_frame.T @ np.array([GRIP[0], GRIP[1], -GRIP[2]])
    socket_turn = turn @ euler_matrix(FIXTURE_SOCKET_TURN)
    bore = socket_turn @ np.array([0.0, 0.0, 1.0])
    weapon = (w_head, w_head + WEAPON_LENGTH * bore, matrix_euler(socket_turn))
    return j, weapon, {"acromion": acromion, "ear": ear, "rings": rings, "fore_axis": (fore_c, fore_d), "upper_axis": (upper_c, upper_d)}


def bones_from(j, weapon):
    out = []

    def add(name, parent, head, tail):
        out.append({"name": name, "parent": parent, "position": r6(head), "tail": r6(tail)})

    add("root", None, j["root"], j["root"] + np.array([0.0, 0.0, 0.15]))
    add("pelvis", "root", j["pelvis"], j["spine"])
    add("spine", "pelvis", j["spine"], j["chest"])
    add("chest", "spine", j["chest"], j["neck"])
    add("neck", "chest", j["neck"], j["head"])
    add("head", "neck", j["head"], j["head_tail"])
    for side, f in (("l", lambda p: p), ("r", mirror)):
        s = "_" + side
        add("clavicle" + s, "chest", f(j["clavicle"]), f(j["upper_arm"]))
        add("upper_arm" + s, "clavicle" + s, f(j["upper_arm"]), f(j["forearm"]))
        add("upper_arm_twist" + s, "upper_arm" + s, f(j["upper_arm_twist"]), f(j["forearm"]))
        add("forearm" + s, "upper_arm" + s, f(j["forearm"]), f(j["hand"]))
        add("forearm_twist" + s, "forearm" + s, f(j["forearm_twist"]), f(j["hand"]))
        add("hand" + s, "forearm" + s, f(j["hand"]), f(j["middle_1"]))
        for finger in ["thumb", "index", "middle", "ring", "pinky"]:
            parent = "hand" + s
            for n in (1, 2, 3):
                tail = j[f"{finger}_{n + 1}"] if n < 3 else j[f"{finger}_tail"]
                add(f"{finger}_{n}{s}", parent, f(j[f"{finger}_{n}"]), f(tail))
                parent = f"{finger}_{n}{s}"
        add("thigh" + s, "pelvis", f(j["thigh"]), f(j["shin"]))
        add("shin" + s, "thigh" + s, f(j["shin"]), f(j["foot"]))
        add("foot" + s, "shin" + s, f(j["foot"]), f(j["toes"]))
        add("toes" + s, "foot" + s, f(j["toes"]), f(j["toes_tail"]))
    add("weapon", "hand_r", weapon[0], weapon[1])
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("body", help="the body document saved as JSON")
    ap.add_argument("out", help="the .skeleton file to write (keeps its key)")
    ap.add_argument("--groups-from", default="assets/test/rigs/test_humanoid.skeleton",
                    help="skeleton whose bone groups and weapon bone (in its right hand's frame) are copied")
    args = ap.parse_args()
    fixture = json.load(open(args.groups_from))
    j, weapon, info = fit(args.body, fixture)
    key = None
    if os.path.exists(args.out):
        key = json.load(open(args.out)).get("key")
    doc = {"format": "genos-skeleton", "version": 1, "key": key, "bones": bones_from(j, weapon), "groups": fixture["groups"]}
    with open(args.out, "w") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")
    print(f"wrote {args.out}: {len(doc['bones'])} bones; acromion {r6(info['acromion'])}, ear {r6(info['ear'])}")
    print(f"weapon socket: bone weapon, position {r6(weapon[0])}, rotation {[round(float(a), 3) for a in weapon[2]]}")


if __name__ == "__main__":
    main()
