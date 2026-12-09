"""The mesh kernel's pose maths for clip authoring and checks (soldier v2 A1).

A bone is a rest head with no rest rotation. A key turns it about that head
by Euler degrees (R = Rz . Ry . Rx, in the parent's frame), then moves the
head by `offset` metres in the parent's frame
(crates/meshcheck/src/skin.rs, `about` and `moved`). Rest frames are the world
axes, so a bone's local rotation is its parent's world rotation inverse times
its own world rotation.
"""
import json

import numpy as np

# Points of the left foot relative to the ankle (foot_l head) at rest,
# measured on the bound S1 body: the heel's back edge and the toe tip on the
# floor, and the ball joint (the toes head, 2 cm up), which the foot turns
# about while the heel lifts and the toes stay flat.
HEEL = np.array([0.0, -0.08, -0.060])
BALL = np.array([0.0005, -0.0592, 0.1413])
TOE = np.array([0.0, -0.08, 0.195])


def rx(d):
    a = np.radians(d)
    c, s = np.cos(a), np.sin(a)
    return np.array([[1, 0, 0], [0, c, -s], [0, s, c]])


def ry(d):
    a = np.radians(d)
    c, s = np.cos(a), np.sin(a)
    return np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])


def rz(d):
    a = np.radians(d)
    c, s = np.cos(a), np.sin(a)
    return np.array([[c, -s, 0], [s, c, 0], [0, 0, 1]])


def euler_matrix(e):
    return rz(e[2]) @ ry(e[1]) @ rx(e[0])


def matrix_euler(m):
    """Euler degrees [x, y, z] with m = Rz . Ry . Rx."""
    y = np.degrees(np.arcsin(np.clip(-m[2, 0], -1.0, 1.0)))
    x = np.degrees(np.arctan2(m[2, 1], m[2, 2]))
    z = np.degrees(np.arctan2(m[1, 0], m[0, 0]))
    return np.array([x, y, z])


def axis_angle(axis, deg):
    axis = np.asarray(axis, float)
    axis = axis / np.linalg.norm(axis)
    a = np.radians(deg)
    k = np.array([[0, -axis[2], axis[1]], [axis[2], 0, -axis[0]], [-axis[1], axis[0], 0]])
    return np.eye(3) + np.sin(a) * k + (1 - np.cos(a)) * k @ k


def between(u, v):
    """The smallest rotation taking direction u to direction v."""
    u = np.asarray(u, float) / np.linalg.norm(u)
    v = np.asarray(v, float) / np.linalg.norm(v)
    c = float(np.clip(u @ v, -1.0, 1.0))
    axis = np.cross(u, v)
    if np.linalg.norm(axis) < 1e-12:
        return np.eye(3)
    return axis_angle(axis, np.degrees(np.arccos(c)))


class Skeleton:
    def __init__(self, path):
        doc = json.load(open(path))
        self.key = doc["key"]
        self.bones = {}
        order = []
        pending = list(doc["bones"])
        while pending:
            for b in list(pending):
                if b["parent"] is None or b["parent"] in self.bones:
                    self.bones[b["name"]] = {"parent": b["parent"], "head": np.array(b["position"], float), "tail": np.array(b["tail"], float)}
                    order.append(b["name"])
                    pending.remove(b)
        self.order = order

    def head(self, name):
        return self.bones[name]["head"]

    def pose(self, rotations, offsets=None):
        """World (R, t) of every bone: a point p at rest goes to R p + t."""
        offsets = offsets or {}
        out = {}
        for name in self.order:
            b = self.bones[name]
            r = euler_matrix(rotations[name]) if name in rotations else np.eye(3)
            t = b["head"] - r @ b["head"] + np.asarray(offsets.get(name, (0.0, 0.0, 0.0)))
            if b["parent"] is None:
                out[name] = (r, t)
            else:
                pr, pt = out[b["parent"]]
                out[name] = (pr @ r, pr @ t + pt)
        return out

    def point(self, world, bone, rest_point):
        r, t = world[bone]
        return r @ np.asarray(rest_point) + t


def rotation_at(keys, time):
    """Held at the ends, linear in each angle between keys (clip.rs rotation_at)."""
    return _linear(keys, time, "rotation")


def offset_at(keys, time):
    return _linear(keys, time, "offset")


def _linear(keys, time, field):
    get = lambda k: np.array(k.get(field, (0.0, 0.0, 0.0)), float)  # noqa: E731
    if time <= keys[0]["time"]:
        return get(keys[0])
    for a, b in zip(keys, keys[1:]):
        if time <= b["time"]:
            span = b["time"] - a["time"]
            t = (time - a["time"]) / span if span > 0 else 0.0
            return get(a) + (get(b) - get(a)) * t
    return get(keys[-1])


def sample(skeleton, clip, time):
    """World pose of `clip` (the clip-set JSON form) at `time`, wrapped."""
    d = clip["duration"]
    at = time % d if d > 0 else 0.0
    rot = {t["bone"]: rotation_at(t["keys"], at) for t in clip["tracks"]}
    off = {t["bone"]: offset_at(t["keys"], at) for t in clip["tracks"] if any("offset" in k for k in t["keys"])}
    return skeleton.pose(rot, off)
