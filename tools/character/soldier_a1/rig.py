"""The mesh kernel's pose maths for clip authoring and checks (soldier v2 A1).

A bone is a rest head with no rest rotation. A key turns it about that head
by Euler degrees (R = Rz . Ry . Rx, in the parent's frame), then moves the
head by `offset` metres in the parent's frame
(crates/meshcheck/src/skin.rs, `about` and `moved`). Rest frames are the world
axes, so a bone's local rotation is its parent's world rotation inverse times
its own world rotation.
"""
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
import joint_limits as jl  # noqa: E402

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


# Split bones the clip generators see as one (soldier skeleton round 2): the
# generator keys `spine` and `neck`; the skeleton has spine_1 + spine_2 and
# neck_1 + neck_2. The one bone and the bone on it (`chest`, `head`) make a
# chain (skel3): the product of their keys is the chain's whole turn, and
# `solve_chain` puts that turn on the chain's three real bones by the
# skeleton's share rule, inside each bone's limit. A part that one bone
# cannot take goes to the other bones of the chain; what the chain cannot
# take is left off, and the solve returns it (the generators then give it to
# the hips, the knees and the feet).
VIRTUAL = {"spine": ("spine_1", "spine_2", "torso_turn"), "neck": ("neck_1", "neck_2", "head_turn")}
CHAIN_TOP = {"spine": "chest", "neck": "head"}
# A chain's curve (skel3): a pseudo key ("neck_curve": flex, 0, side degrees)
# that bends the first bone one way and the bones above it back by the same
# amount (each by its share), so the top bone moves and does not turn (the
# lower neck forward, the upper neck and the head back up). Only the
# generators' one-bone form has it; the split takes it out.
CURVE = {"neck": "neck_curve"}
CHAIN_MARGIN = 0.25  # degrees inside each limit that the solve keeps
COMPONENTS = ("flex", "side", "twist")


def _sorted(bones):
    out, done, pending = [], set(), list(bones)
    while pending:
        for b in list(pending):
            if b["parent"] is None or b["parent"] in done:
                out.append(b)
                done.add(b["name"])
                pending.remove(b)
    return out


class Skeleton:
    """The bones of a `.skeleton` file, with `spine` and `neck` as one bone
    each when the file splits them (VIRTUAL; `virtual=False` keeps the split)."""

    def __init__(self, path, virtual=True):
        doc = json.load(open(path))
        self.key = doc["key"]
        self.doc = doc
        real = {b["name"]: b for b in doc["bones"]}
        self.real = {}
        self.real_order = []
        for b in _sorted(doc["bones"]):
            self.real[b["name"]] = {"parent": b["parent"], "head": np.array(b["position"], float), "tail": np.array(b["tail"], float)}
            self.real_order.append(b["name"])
        self.virtual = {}
        if virtual:
            shares = {r["name"]: r for r in doc.get("shares", [])}
            for v, (a, b, rule) in VIRTUAL.items():
                if a in real and b in real and v not in real:
                    r = shares.get(rule)
                    part = {k: 0.5 for k in ("flex", "side", "twist")}
                    if r:
                        i, j = r["bones"].index(a), r["bones"].index(b)
                        part = {k: (r[k][i] / (r[k][i] + r[k][j]) if r[k][i] + r[k][j] > 0 else 0.5) for k in ("flex", "side", "twist")}
                    head, mid, tail = self.real[a]["head"], self.real[b]["head"], self.real[b]["tail"]
                    at = float((mid - head) @ (tail - head) / ((tail - head) @ (tail - head)))
                    self.virtual[v] = {"bones": (a, b), "part": part, "at": at}
        self.limits = jl.Skeleton(doc)
        self.chains = {}
        shares = {r["name"]: r for r in doc.get("shares", [])}
        for v, (a, b, rule) in VIRTUAL.items():
            top, r = CHAIN_TOP[v], shares.get(rule)
            if top in real and a in real and b in real and r and r["bones"] == [a, b, top]:
                self.chains[v] = {"bones": (a, b, top), "rule": r,
                                  "axes": jl.axes_of(self.real[top]["tail"] - self.real[a]["head"]),
                                  "bone_axes": [self.limits.axes(x) for x in (a, b, top)],
                                  "limits": [self.limits.limit(x) for x in (a, b, top)]}
        self.left_off = {}
        self.bones = {}
        order = []
        hidden = {x for v in self.virtual.values() for x in v["bones"]}
        alias = {v["bones"][1]: name for name, v in self.virtual.items()}
        for name in self.real_order:
            b = self.real[name]
            parent = alias.get(b["parent"], b["parent"])
            if name in hidden:
                v = next(k for k, x in self.virtual.items() if name in x["bones"])
                if name == self.virtual[v]["bones"][0]:
                    second = self.real[self.virtual[v]["bones"][1]]
                    self.bones[v] = {"parent": parent, "head": b["head"], "tail": second["tail"]}
                    order.append(v)
                continue
            self.bones[name] = {"parent": parent, "head": b["head"], "tail": b["tail"]}
            order.append(name)
        self.order = order

    def head(self, name):
        return self.bones[name]["head"] if name in self.bones else self.real[name]["head"]

    def split(self, name, r):
        """A key matrix of the one bone `name` as the two split bones' key matrices (r = r1 @ r2)."""
        if name in self.chains:
            (r1, r2), _ = self.solve_chain(name, r, top=False)
            return r1, r2
        v = self.virtual[name]
        b = self.bones[name]
        axes = jl.axes_of(b["tail"] - b["head"])
        turn = jl.decompose(jl.qfrom_matrix(r), axes)
        r1 = jl.qmatrix(jl.compose({k: turn[k] * v["part"][k] for k in turn}, axes))
        return r1, r1.T @ r

    def solve_chain(self, name, r, top=True, curve=(0.0, 0.0)):
        """The chain `name`'s whole turn `r` (the one bone's key times the top
        bone's key) on its real bones: ([r1, r2, r3], degrees left off). The
        share rule gives each bone its part of the flex, the side and the
        twist; a part past a bone's limit goes to the bones with room (each by
        its room), and the last bone takes what is left so the product is `r`.
        When no bone has room the last bone is held at its limit and the rest
        of the turn is left off. `top=False`: the top bone is not keyed (held
        at rest), so the chain is the two split bones ([r1, r2]). `curve`
        (flex, side degrees): the first bone takes that much more, the bones
        above it that much less (each by its share)."""
        c = self.chains[name]
        rule, axes, lims = c["rule"], c["bone_axes"], c["limits"]
        n = 3 if top else 2
        whole = jl.decompose(jl.qfrom_matrix(r), c["axes"])
        parts = [{k: whole[k] * rule[k][i] / (sum(rule[k][:n]) or 1.0) for k in COMPONENTS} for i in range(n)]
        for k, c in zip(("flex", "side"), curve):
            if c:
                rest = sum(rule[k][1:n]) or 1.0
                parts[0][k] += c
                for i in range(1, n):
                    parts[i][k] -= c * rule[k][i] / rest
        m = CHAIN_MARGIN

        def band(i, k):
            lo, hi = lims[i][k] if lims[i] else (-180.0, 180.0)
            return lo + m, hi - m

        for i in range(n - 1):
            for k in COMPONENTS:
                lo, hi = band(i, k)
                parts[i][k] = min(max(parts[i][k], lo), hi)
        last = n - 1
        for _ in range(12):
            mats = [jl.qmatrix(jl.compose(parts[i], axes[i])) for i in range(last)]
            above = np.eye(3)
            for x in mats:
                above = above @ x
            rl = above.T @ r
            d = jl.decompose(jl.qfrom_matrix(rl), axes[last])
            over = {}
            for k in COMPONENTS:
                lo, hi = band(last, k)
                over[k] = d[k] - min(max(d[k], lo), hi)
            if max(abs(v) for v in over.values()) < 1e-3:
                return mats + [rl], 0.0
            moved = False
            for k, e in over.items():
                if abs(e) < 1e-3:
                    continue
                room = []
                for i in range(last):
                    lo, hi = band(i, k)
                    room.append(max(0.0, hi - parts[i][k]) if e > 0 else max(0.0, parts[i][k] - lo))
                total = sum(room)
                if total < 1e-6:
                    continue
                step = min(abs(e), total)
                for i in range(last):
                    parts[i][k] += float(np.sign(e)) * step * room[i] / total
                moved = True
            if not moved:
                break
        held = jl.qmatrix(jl.compose({k: min(max(d[k], band(last, k)[0]), band(last, k)[1]) for k in COMPONENTS}, axes[last]))
        got = above @ held
        left = float(np.degrees(np.arccos(np.clip((np.trace(got.T @ r) - 1.0) / 2.0, -1.0, 1.0))))
        return mats + [held], left

    def split_rotations(self, rotations, offsets=None):
        """Euler keys with one-bone names as the real bones' keys (an offset
        goes on the first). A chain's one bone and top bone are solved
        together (`solve_chain`); the degrees each chain left off are in
        `self.left_off`."""
        rot_, off = dict(rotations), dict(offsets or {})
        self.left_off = {}
        for name, v in self.virtual.items():
            a, b = v["bones"]
            if name in rot_ and name in self.chains:
                top = self.chains[name]["bones"][2]
                whole = euler_matrix(rot_.pop(name)) @ euler_matrix(rot_.get(top, (0.0, 0.0, 0.0)))
                c = rot_.pop(CURVE[name], (0.0, 0.0, 0.0)) if name in CURVE else (0.0, 0.0, 0.0)
                (r1, r2, r3), left = self.solve_chain(name, whole, curve=(float(c[0]), float(c[2])))
                rot_[a], rot_[b], rot_[top] = matrix_euler(r1), matrix_euler(r2), matrix_euler(r3)
                self.left_off[name] = left
            elif name in rot_:
                r1, r2 = self.split(name, euler_matrix(rot_.pop(name)))
                rot_[a], rot_[b] = matrix_euler(r1), matrix_euler(r2)
            if name in off:
                off[a] = off.pop(name)
        return rot_, off

    def merge_rotations(self, rotations, offsets=None):
        """Split bones' Euler keys as the one bone's key (r1 @ r2)."""
        rot_, off = dict(rotations), dict(offsets or {})
        for name, v in self.virtual.items():
            a, b = v["bones"]
            if a in rot_ or b in rot_:
                r = euler_matrix(rot_.pop(a, (0.0, 0.0, 0.0))) @ euler_matrix(rot_.pop(b, (0.0, 0.0, 0.0)))
                rot_[name] = matrix_euler(r)
            if a in off:
                off[name] = off.pop(a)
            off.pop(b, None)
        return rot_, off

    def pose(self, rotations, offsets=None):
        """World (R, t) of every bone: a point p at rest goes to R p + t. The
        one-bone keys are solved on the real bones first. A chain's one bone
        has the frame its own key gives on its parent (rigid, as the
        generators key it): the top bone's key read on it gives the top
        bone's world turn."""
        given, given_off = dict(rotations), dict(offsets or {})
        rotations, offsets = self.split_rotations(rotations, offsets)
        out = {}
        for name in self.real_order:
            b = self.real[name]
            r = euler_matrix(rotations[name]) if name in rotations else np.eye(3)
            t = b["head"] - r @ b["head"] + np.asarray(offsets.get(name, (0.0, 0.0, 0.0)))
            if b["parent"] is None:
                out[name] = (r, t)
            else:
                pr, pt = out[b["parent"]]
                out[name] = (pr @ r, pr @ t + pt)
        for name, v in self.virtual.items():
            if name in self.chains:
                a = v["bones"][0]
                pr, pt = out[self.real[a]["parent"]]
                r = euler_matrix(given.get(name, (0.0, 0.0, 0.0)))
                t = self.real[a]["head"] - r @ self.real[a]["head"] + np.asarray(given_off.get(name, (0.0, 0.0, 0.0)))
                out[name] = (pr @ r, pr @ t + pt)
            else:
                out[name] = out[v["bones"][1]]
        return out

    def point(self, world, bone, rest_point):
        if bone in self.virtual:
            v, b = self.virtual[bone], self.bones[bone]
            along = float((np.asarray(rest_point) - b["head"]) @ (b["tail"] - b["head"]) / ((b["tail"] - b["head"]) @ (b["tail"] - b["head"])))
            if v["bones"][0] in world:
                bone = v["bones"][0] if along < v["at"] else v["bones"][1]
        r, t = world[bone]
        return r @ np.asarray(rest_point) + t

    def split_clip(self, clip):
        """A clip (clip-set JSON form) with its one-bone tracks as real-bone
        tracks: a chain's one-bone and top tracks are solved together at the
        union of their key times (`solve_chain`). The worst degrees each
        chain left off are in `self.clip_left_off[clip name]`."""
        if not self.virtual:
            return clip
        by = {t["bone"]: t for t in clip["tracks"]}
        done = set()
        tracks = []
        worst = {}
        for name, v in self.virtual.items():
            if name not in by:
                continue
            a, b = v["bones"]
            t = by[name]
            top = self.chains[name]["bones"][2] if name in self.chains else None
            keyed_top = top is not None and top in by
            times = sorted({k["time"] for k in t["keys"]} | ({k["time"] for k in by[top]["keys"]} if keyed_top else set()))
            has_off = any("offset" in k for k in t["keys"])
            bend = by.get(CURVE.get(name))
            ka, kb, kt = [], [], []
            for time in times:
                whole = euler_matrix(rotation_at(t["keys"], time))
                if top is not None:
                    if keyed_top:
                        whole = whole @ euler_matrix(rotation_at(by[top]["keys"], time))
                    c = rotation_at(bend["keys"], time) if bend else (0.0, 0.0, 0.0)
                    rs, left = self.solve_chain(name, whole, top=keyed_top, curve=(float(c[0]), float(c[2])))
                    worst[name] = max(worst.get(name, 0.0), left)
                else:
                    rs = list(self.split(name, whole))
                x = {"time": time, "rotation": [round(float(q), 4) for q in matrix_euler(rs[0])]}
                if has_off:
                    x["offset"] = [float(q) for q in offset_at(t["keys"], time)]
                ka.append(x)
                kb.append({"time": time, "rotation": [round(float(q), 4) for q in matrix_euler(rs[1])]})
                if keyed_top:
                    kt.append({"time": time, "rotation": [round(float(q), 4) for q in matrix_euler(rs[2])]})
            done |= {name} | ({top} if keyed_top else set()) | ({bend["bone"]} if bend else set())
            tracks += [{"bone": a, "keys": _unwrap(ka)}, {"bone": b, "keys": _unwrap(kb)}]
            if keyed_top:
                tracks.append({"bone": top, "keys": _unwrap(kt)})
        tracks = [t for t in clip["tracks"] if t["bone"] not in done] + tracks
        self.clip_left_off = getattr(self, "clip_left_off", {})
        self.clip_left_off[clip["name"]] = worst
        return dict(clip, tracks=tracks)

    def merge_clip(self, clip):
        """A clip keyed on the split bones as one-bone tracks (keys at the union of both tracks' times)."""
        if not self.virtual:
            return clip
        by = {t["bone"]: t for t in clip["tracks"]}
        tracks = [t for t in clip["tracks"] if not any(t["bone"] in v["bones"] for v in self.virtual.values())]
        for name, v in self.virtual.items():
            a, b = v["bones"]
            if a not in by and b not in by:
                continue
            ta, tb = by.get(a, {"keys": []}), by.get(b, {"keys": []})
            times = sorted({k["time"] for k in ta["keys"]} | {k["time"] for k in tb["keys"]})
            keys = []
            for time in times:
                ra = rotation_at(ta["keys"], time) if ta["keys"] else np.zeros(3)
                rb = rotation_at(tb["keys"], time) if tb["keys"] else np.zeros(3)
                k = {"time": time, "rotation": [round(float(x), 4) for x in matrix_euler(euler_matrix(ra) @ euler_matrix(rb))]}
                if ta["keys"] and any("offset" in x for x in ta["keys"]):
                    k["offset"] = [float(x) for x in offset_at(ta["keys"], time)]
                keys.append(k)
            tracks.append({"bone": name, "keys": keys})
        return dict(clip, tracks=tracks)


def _unwrap(keys):
    """Each Euler angle within 180 degrees of the key before it."""
    for p, k in zip(keys, keys[1:]):
        k["rotation"] = [round(float(v + 360.0 * round((u - v) / 360.0)), 4) for u, v in zip(p["rotation"], k["rotation"])]
    return keys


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
