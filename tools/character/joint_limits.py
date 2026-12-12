"""Joint limits and share rules read from a `.skeleton` file: the same
swing-twist split as the engine (`crates/math/src/joint_limit.rs`).

A bone has no roll: its rest frame is the world axes, and a joint's turn is
the bone's local rotation (in its parent's frame). The turn is split about
the bone's rest direction (head to tail, the twist axis t) into a twist about
t and a swing; the swing's rotation vector is read on the flex axis (world X
made square to t) and the side axis (flex x t). For an upward bone: flex + is
the top forward (a clip key's +X), side + is the top to -X (the character's
right, a key's +Z), twist + turns the front to +X (a key's +Y).

    import joint_limits as jl
    sk = jl.Skeleton.load("assets/rigs/humanoid.skeleton")
    turn = sk.turn("neck_1", quat)          # {"flex", "side", "twist"} degrees
    sk.excess("neck_1", quat)               # degrees past the limit, 0 inside
    sk.clamp("neck_1", quat)                # the nearest quaternion inside
    sk.share("head_turn")                   # {"bones": [...], "flex": [...], ...}
"""
import json
import math

import numpy as np


def qmul(a, b):
    """Hamilton product, quaternions as (w, x, y, z)."""
    aw, ax, ay, az = a
    bw, bx, by, bz = b
    return np.array([
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
    ])


def qconj(q):
    return np.array([q[0], -q[1], -q[2], -q[3]])


def qaxis(axis, degrees):
    axis = np.asarray(axis, float)
    n = np.linalg.norm(axis)
    if n < 1e-12:
        return np.array([1.0, 0.0, 0.0, 0.0])
    h = math.radians(degrees) * 0.5
    return np.concatenate([[math.cos(h)], axis / n * math.sin(h)])


def qeuler(e):
    """A clip key's Euler degrees (X, Y, Z), applied Z after Y after X."""
    return qmul(qmul(qaxis((0, 0, 1), e[2]), qaxis((0, 1, 0), e[1])), qaxis((1, 0, 0), e[0]))


def qmatrix(q):
    w, x, y, z = q / np.linalg.norm(q)
    return np.array([
        [1 - 2 * (y * y + z * z), 2 * (x * y - w * z), 2 * (x * z + w * y)],
        [2 * (x * y + w * z), 1 - 2 * (x * x + z * z), 2 * (y * z - w * x)],
        [2 * (x * z - w * y), 2 * (y * z + w * x), 1 - 2 * (x * x + y * y)],
    ])


def qfrom_matrix(m):
    m = np.asarray(m, float)
    t = np.trace(m)
    if t > 0:
        s = math.sqrt(t + 1.0) * 2
        q = [0.25 * s, (m[2, 1] - m[1, 2]) / s, (m[0, 2] - m[2, 0]) / s, (m[1, 0] - m[0, 1]) / s]
    elif m[0, 0] > m[1, 1] and m[0, 0] > m[2, 2]:
        s = math.sqrt(1.0 + m[0, 0] - m[1, 1] - m[2, 2]) * 2
        q = [(m[2, 1] - m[1, 2]) / s, 0.25 * s, (m[0, 1] + m[1, 0]) / s, (m[0, 2] + m[2, 0]) / s]
    elif m[1, 1] > m[2, 2]:
        s = math.sqrt(1.0 + m[1, 1] - m[0, 0] - m[2, 2]) * 2
        q = [(m[0, 2] - m[2, 0]) / s, (m[0, 1] + m[1, 0]) / s, 0.25 * s, (m[1, 2] + m[2, 1]) / s]
    else:
        s = math.sqrt(1.0 + m[2, 2] - m[0, 0] - m[1, 1]) * 2
        q = [(m[1, 0] - m[0, 1]) / s, (m[0, 2] + m[2, 0]) / s, (m[1, 2] + m[2, 1]) / s, 0.25 * s]
    q = np.array(q)
    return q / np.linalg.norm(q)


def euler_of_matrix(m):
    """Euler degrees (X, Y, Z) with R = Rz . Ry . Rx (a clip key)."""
    m = np.asarray(m, float)
    y = math.degrees(math.asin(max(-1.0, min(1.0, -m[2, 0]))))
    x = math.degrees(math.atan2(m[2, 1], m[2, 2]))
    z = math.degrees(math.atan2(m[1, 0], m[0, 0]))
    return np.array([x, y, z])


def axes_of(along):
    t = np.asarray(along, float)
    n = np.linalg.norm(t)
    t = np.array([0.0, 1.0, 0.0]) if n < 1e-12 else t / n
    x = np.array([1.0, 0.0, 0.0])
    f = x - t * x.dot(t)
    if f.dot(f) < 1e-6:
        f = np.cross([0.0, 0.0, 1.0], t)
    f = f / np.linalg.norm(f)
    return {"twist": t, "flex": f, "side": np.cross(f, t)}


def rolled(axes, degrees):
    """The flex and side axes turned about the twist axis (a limit's `roll`)."""
    if not degrees:
        return axes
    a = math.radians(degrees)
    f = axes["flex"] * math.cos(a) + axes["side"] * math.sin(a)
    f = f / np.linalg.norm(f)
    return {"twist": axes["twist"], "flex": f, "side": np.cross(f, axes["twist"])}


def decompose(q, axes):
    q = np.asarray(q, float)
    q = q / np.linalg.norm(q)
    if q[0] < 0:
        q = -q
    t = axes["twist"]
    along = q[1:].dot(t)
    twist = 2.0 * math.atan2(along, q[0])
    tq = np.concatenate([[q[0]], t * along])
    tq = tq / np.linalg.norm(tq) if np.linalg.norm(tq) > 0 else np.array([1.0, 0, 0, 0])
    s = qmul(q, qconj(tq))
    if s[0] < 0:
        s = -s
    v = s[1:]
    sin = np.linalg.norm(v)
    rv = np.zeros(3) if sin < 1e-9 else v * (2.0 * math.atan2(sin, s[0]) / sin)
    return {"flex": math.degrees(rv.dot(axes["flex"])), "side": math.degrees(rv.dot(axes["side"])), "twist": math.degrees(twist)}


def compose(turn, axes):
    rv = axes["flex"] * math.radians(turn["flex"]) + axes["side"] * math.radians(turn["side"])
    swing = qaxis(rv, math.degrees(np.linalg.norm(rv))) if np.linalg.norm(rv) > 1e-12 else np.array([1.0, 0, 0, 0])
    return qmul(swing, qaxis(axes["twist"], turn["twist"]))


def _reach(limit, turn):
    def over(v, r):
        end = r[1] if v >= 0 else -r[0]
        return 0.0 if v == 0 else (math.inf if end <= 0 else v / end)
    a, b = over(turn["flex"], limit["flex"]), over(turn["side"], limit["side"])
    return max(abs(a), abs(b)) if limit["shape"] == "box" else math.hypot(a, b)


def clamp_turn(limit, turn):
    twist = min(max(turn["twist"], limit["twist"][0]), limit["twist"][1])
    if limit["shape"] == "box":
        return {"flex": min(max(turn["flex"], limit["flex"][0]), limit["flex"][1]),
                "side": min(max(turn["side"], limit["side"][0]), limit["side"][1]), "twist": twist}
    r = _reach(limit, turn)
    if r <= 1.0:
        return dict(turn, twist=twist)
    return {"flex": turn["flex"] / r, "side": turn["side"] / r, "twist": twist}


def excess_turn(limit, turn):
    c = clamp_turn(limit, turn)
    return max(math.hypot(turn["flex"] - c["flex"], turn["side"] - c["side"]), abs(turn["twist"] - c["twist"]))


class Skeleton:
    def __init__(self, doc):
        self.doc = doc
        self.bones = {b["name"]: b for b in doc["bones"]}
        self.shares = {r["name"]: r for r in doc.get("shares", [])}

    @classmethod
    def load(cls, path):
        with open(path) as f:
            return cls(json.load(f))

    def axes(self, bone):
        b = self.bones[bone]
        tail = b.get("tail")
        d = np.array(tail) - np.array(b["position"]) if tail else np.array([0.0, 1.0, 0.0])
        return rolled(axes_of(d), (b.get("limit") or {}).get("roll", 0.0))

    def limit(self, bone):
        return self.bones[bone].get("limit") if bone in self.bones else None

    def turn(self, bone, q):
        return decompose(q, self.axes(bone))

    def excess(self, bone, q):
        lim = self.limit(bone)
        return 0.0 if lim is None else excess_turn(lim, self.turn(bone, q))

    def clamp(self, bone, q):
        lim = self.limit(bone)
        if lim is None:
            return np.asarray(q, float)
        return compose(clamp_turn(lim, self.turn(bone, q)), self.axes(bone))

    def share(self, name):
        return self.shares[name]

    def split(self, name, turn):
        """`turn` ({flex, side, twist} degrees, asked of the whole chain) by
        the rule's parts: one {flex, side, twist} per bone, root first."""
        r = self.shares[name]
        return [{k: turn[k] * r[k][i] for k in ("flex", "side", "twist")} for i in range(len(r["bones"]))]
