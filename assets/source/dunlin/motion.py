"""Original in-place loops for Dunlin. Distances here are in millimetres."""

from math import cos, pi, sin, sqrt, tau

import numpy as np
from forms import smooth
from rig import SIDES
from scipy.spatial.transform import Rotation


def turn(angles):
    return Rotation.from_euler("xyz", angles, degrees=True)


def euler(rotation):
    return rotation.as_euler("xyz", degrees=True)


def unit(v):
    return v / np.linalg.norm(v)


def align(rest, posed):
    a, b = unit(rest), unit(posed)
    return Rotation.from_quat([*np.cross(a, b), 1 + a @ b])


def legs(j, pose, offset, targets):
    """Pin each ankle with a forward knee pole, then restore the sole angle."""
    pelvis = turn(pose["pelvis"])
    for side, s in SIDES.items():
        thigh, shin, foot, toes = [
            name + "_" + side for name in ("thigh", "shin", "foot", "toes")
        ]
        a, b = j[shin] - j[thigh], j[foot] - j[shin]
        hip = j["pelvis"] + offset + pelvis.apply(j[thigh] - j["pelvis"])
        ankle, pitch, bend = targets[side]
        delta = ankle - hip
        d = np.linalg.norm(delta)
        along = (a @ a - b @ b + d * d) / (2 * d)
        axis = unit(delta)
        pole = np.array([s * 0.13, 0, 1])
        direction = unit(pole - (pole @ axis) * axis)
        knee = along * axis + sqrt(max(0, a @ a - along**2)) * direction
        upper, lower = align(a, knee), align(b, delta - knee)
        pose[thigh] = euler(pelvis.inv() * upper)
        pose[shin] = euler(upper.inv() * lower)
        pose[foot] = euler(lower.inv() * turn([pitch, 0, 0]))
        pose[toes] = [-bend, 0, 0]


def forearm(j, pose, side, roll, wrist):
    # Roll around the elbow to wrist line. The intermediate bone is a
    # sibling of the hand so the wrist receives the full turn only once.
    axis = unit(j["hand_" + side] - j["forearm_" + side])
    twist = Rotation.from_rotvec(axis * roll, degrees=True)
    pose["forearm_twist_" + side] = euler(twist**0.55)
    pose["hand_" + side] = euler(twist * turn(wrist))


def fingers(pose, side, digit, spread, curl):
    for k, angle in enumerate(curl, 1):
        pose[f"{digit}_{k}_{side}"] = [spread if k == 1 else 0, 0, SIDES[side] * angle]


def relaxed(pose, side, t, amount):
    for i, name in enumerate(("index", "middle", "ring", "pinky")):
        c = amount * sin(t - 0.33 * i)
        fingers(
            pose, side, name, 0.55 * (i - 1), [2.8 - i + c, 2 - i + 1.6 * c, 0.6 * c]
        )
    s = SIDES[side]
    for i in (1, 2, 3):
        pose[f"thumb_{i}_{side}"] = [
            amount * cos(t - 0.3 * i),
            0,
            -s * amount * sin(t - 0.28 * i),
        ]


def stride(j, side, phase):
    """Roll over the heel, plant the ball, lift, and swing through."""
    ankle = j["foot_" + side]
    ball = j["toes_" + side]
    heel = np.array([ankle[0], 0, -134])
    u = smooth((phase - 0.60) / 0.40)
    pitch = (
        -13 * (1 - smooth(phase / 0.12))
        + 38 * smooth((phase - 0.365) / 0.26)
        - 51 * smooth((phase - 0.625) / 0.325)
    )
    pivot = heel if pitch < 0 else ball
    target = pivot + turn([pitch, 0, 0]).apply(ankle - pivot)
    target[0] = SIDES[side] * 78
    target[2] += 1280 * (0.25 - phase + u)
    target[1] += (
        83 * smooth((phase - 0.58) / 0.15) * (1 - smooth((phase - 0.73) / 0.27))
    )
    return target, pitch, max(0, pitch) * (1 - smooth((phase - 0.60) / 0.16))


def walk(j, p):
    t = tau * p
    offset = np.array([26 * sin(t + 0.13), -36 - 17 * cos(2 * t - 0.62), 0])
    yaw = 6.2 * cos(t - 0.11)
    roll = 2.65 * sin(t + 0.04)
    pose = {
        "pelvis": [0, -yaw, roll],
        "spine_1": [1.3, 0.55 * yaw, -0.6 * roll],
        "spine_2": [1, 0.7 * yaw, -0.4 * roll],
        "chest": [0.7, 0.6 * yaw, -0.32 * roll],
        "neck_1": [-0.55, -0.23 * yaw, 0.14 * roll],
        "neck_2": [-0.55, -0.26 * yaw, 0.1 * roll],
        "head": [-1.6 + 0.55 * sin(2 * t - 0.6), -0.32 * yaw, 0.08 * roll],
    }
    targets = {}
    for side, s in SIDES.items():
        q = (p + (0 if s == 1 else 0.5)) % 1
        targets[side] = stride(j, side, q)
        a = tau * q
        swing = cos(a - 0.18)
        pose["clavicle_" + side] = [0, s * 2.4 * swing, -s * 1.8]
        pose["upper_arm_" + side] = [
            6 + 17 * swing,
            -s * 4.3,
            s * (5.6 + 2.8 * sin(a) ** 2),
        ]
        pose["forearm_" + side] = [-5 + 4.8 * cos(a - 0.58), s * 1.4, 0]
        forearm(
            j,
            pose,
            side,
            s * (7 + 4 * sin(a - 0.47)),
            [-1 + 4 * cos(a - 0.76), 0, -s * 4],
        )
        relaxed(pose, side, a - 1.1, 2.4)
    legs(j, pose, offset, targets)
    return pose, offset


def rest(j, p):
    t = tau * p
    breath = sin(t - 0.25) + 0.14 * sin(2 * t + 0.1)
    shift = sin(t + 0.75)
    offset = np.array([22 * shift, -6.5 + 1.7 * breath, 1.9 * sin(t - 0.5)])
    look = 10 * (smooth((p - 0.19) / 0.19) - smooth((p - 0.57) / 0.23))
    pose = {
        "pelvis": [0, 0.7 * shift, -1.35 * shift],
        "spine_1": [-0.25 * breath, 0.4 * look, 0.8 * shift],
        "spine_2": [-0.35 * breath, 0.08 * look, 0.6 * shift],
        "chest": [-0.45 * breath, -0.12 * look, 0.5 * shift],
        "neck_1": [0.4 * breath, 0.21 * look, -0.3 * shift],
        "neck_2": [0.35 * breath, 0.22 * look, -0.3 * shift],
        "head": [0.34 * breath + 1.5 * cos(t - 0.45), 0.57 * look, 0.9 * cos(t)],
    }
    for side, s in SIDES.items():
        pose["clavicle_" + side] = [0, 0, s * (-1 + 0.85 * breath)]
        pose["upper_arm_" + side] = [
            2 + 1.4 * sin(t + s),
            -3 * s,
            s * (4.6 - 0.6 * breath),
        ]
        pose["forearm_" + side] = [-2.4 + cos(t - s), s, 0]
        forearm(j, pose, side, s * (7 + 1.7 * shift), [1.4 * cos(t + 0.5), 0, -s * 5])
        relaxed(pose, side, t + s, 1.25)
    legs(j, pose, offset, {side: (j["foot_" + side], 0, 0) for side in SIDES})
    return pose, offset


def precision(j, p):
    pose, offset = rest(j, p)
    lift = smooth((p - 0.04) / 0.22) - smooth((p - 0.75) / 0.22)
    glance = smooth((p - 0.055) / 0.24) - smooth((p - 0.695) / 0.2)
    for name, goal in (
        ("spine_1", [0.6, -1, 0]),
        ("spine_2", [0.6, -2, 0]),
        ("chest", [0.4, -3, 0]),
        ("neck_1", [3, -2, 0]),
        ("neck_2", [4, -3, 0]),
        ("head", [7, -5, -3]),
    ):
        pose[name] = (1 - glance) * np.array(pose[name]) + glance * np.array(goal)
    pose["clavicle_r"] = [0, 5 * lift, 1 - 5 * lift]
    pose["upper_arm_r"] = [2 - 25 * lift, 3 + 21 * lift, -4 - 5 * lift]
    pose["forearm_r"] = [-2 - 105 * lift, -1, 0]
    forearm(j, pose, "r", -7 + 44 * lift, [-22 * lift, 0, 5 + 4 * lift])
    pinch = smooth((p - 0.31) / 0.13) - smooth((p - 0.57) / 0.115)
    # Opposition starts at the base, with a later bend of the tip.
    # Hold the pads against one another while the other fingers settle.
    for i, name in enumerate(("index", "middle", "ring", "pinky")):
        opening = smooth((p - 0.13 - 0.019 * i) / 0.14) - smooth(
            (p - 0.72 - 0.017 * i) / 0.13
        )
        if i == 0:
            v = opening * np.array([6, 25, 17]) - pinch * np.array([16.61, 42, 27])
            spread = -4 * opening
        else:
            settle = smooth((p - 0.33 - 0.04 * i) / 0.15) - smooth(
                (p - 0.58 - 0.02 * i) / 0.12
            )
            v = opening * np.array([6, 27, 16]) - settle * np.array(
                [1.5 * i, 3 * i, 1.4 * i]
            )
            spread = opening * (i - 1.2) * 2.4
        fingers(pose, "r", name, spread, v)
    pose["thumb_1_r"] = [-6 * lift + 16 * pinch, 0, 9 * lift - 5 * pinch]
    pose["thumb_2_r"] = [0, 0, -3 * lift + 4 * pinch]
    pose["thumb_3_r"] = [0, 0, -20 * pinch]
    return pose, offset


def count(j, p):
    """Lift the left hand, unfurl each digit in turn and let the hand fall."""
    pose, offset = rest(j, p)
    lift = smooth((p - 0.03) / 0.193) - smooth((p - 0.782) / 0.195)
    tilt = sin(2 * pi * (p - 0.21)) * lift
    pose["clavicle_l"] = [0, -4 * lift, -1 + 3 * lift]
    pose["upper_arm_l"] = [2 - 17 * lift, -3 - 10 * lift, 4 + 14 * lift + 1.8 * tilt]
    pose["forearm_l"] = [-2 - 113 * lift, 1, -3 * lift]
    forearm(
        j,
        pose,
        "l",
        7 + 73 * lift + 5 * tilt,
        [-4 * lift, 0, -5 + 42 * lift + 3 * tilt],
    )
    for i, name in enumerate(("index", "middle", "ring", "pinky")):
        t = p - 0.109 * i
        open_hand = smooth((t - 0.158) / 0.071) - smooth(
            (p - 0.777 - 0.016 * i) / 0.092
        )
        curl = np.array([-39, -14, -13]) * lift + open_hand * np.array([44, 41, 29])
        fingers(pose, "l", name, (i - 1.4) * 3.35 * open_hand, curl)
    thumb = smooth((p - 0.599) / 0.091) - smooth((p - 0.791) / 0.104)
    pose["thumb_1_l"] = [12 * lift - 24 * thumb, 0, 6 * lift - 14 * thumb]
    pose["thumb_2_l"] = [0, 0, 3 * lift - 7 * thumb]
    pose["thumb_3_l"] = [0, 0, 6 * lift - 7 * thumb]
    return pose, offset


def animate(joints):
    clips = []
    for name, seconds, frames, action in [
        ("idle", 4.8, 72, rest),
        ("walk_f", 1.08, 64, walk),
        ("precision", 4.0, 96, precision),
        ("count", 5.0, 120, count),
    ]:
        tracks = {}
        for i in range(frames + 1):
            pose, offset = action(joints, i / frames)
            for bone, angles in pose.items():
                key = {
                    "time": round(seconds * i / frames, 7),
                    "rotation": np.round(angles, 5).tolist(),
                }
                if bone == "pelvis":
                    key["offset"] = np.round(offset / 1000, 8).tolist()
                tracks.setdefault(bone, []).append(key)
        clips.append(
            {
                "name": name,
                "duration": seconds,
                "tracks": [
                    {"bone": bone, "keys": keys} for bone, keys in tracks.items()
                ],
            }
        )
    return clips
