"""The soldier's upper body for authoring (soldier v2 A3): the rifle and pistol
frames on the `weapon` bone, the eye, the shoulder pocket, the magazine
pouch, the engine's layer blend, and the arm solver.

The engine lays an upper-body layer over the base through the `upper_body`
bone group (spine 0.3, chest 0.7, the rest 1), then holds the layer's `chest`
turn in the root's frame (the layer's `anchor`). `Pose.world` does the same,
so a pose authored here is the pose the animator plays.
"""
import json
import os
import sys

import numpy as np
from scipy.spatial.transform import Rotation, Slerp

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
from rig import Skeleton, euler_matrix, matrix_euler  # noqa: E402,F401

# The character's weapon socket on the `weapon` bone (soldier-v2 plan, S3b).
SOCKET = (-0.609728, 0.940439, 0.131846, 27.458, 31.422, -3.877)
# Points on the bound soldier at rest (body_cage.gmesh): the right eyeball's
# centre on `head`; the right shoulder pocket (the front of the chest between
# the clavicle and the deltoid, at the skin) on `clavicle_r`; where the left
# wrist is when the hand holds a magazine in the carrier's front pouch, on
# `chest` (the carrier and its pouch sockets are the kit stream's; until they
# exist this point stands in for `mag_pouch_l`).
EYE_R = np.array([-0.032, 1.669, 0.1314])
POCKET_R = np.array([-0.15, 1.40, 0.14])
MAG_POUCH_L = np.array([0.07, 1.27, 0.245])
# The rifle (bore along +Z, +Y up): the sight line's height (the M4's front
# sight post tip and the optic's axis, 0.108 to 0.116), the eye relief along
# the bore from the grip (eye 9 cm behind the grip), the butt pad's middle
# (standing, the butt sits high: its top is level with the top of the shoulder), and the stock as a box.
SIGHT_Y = 0.112
EYE_Z = -0.09
BUTT = np.array([0.0, -0.01, -0.305])
STOCK = (np.array([-0.016, -0.066, -0.31]), np.array([0.016, 0.067, -0.142]))
# The support hand in the rifle's frame (the A2 aim pose's, which fits the
# handguard): Euler degrees.
SUPPORT_L = (79.89, -54.98, -167.24)
# The pistol: sight line height over the bore (the sight socket's) and the
# rear sight's place along it.
PISTOL_SIGHT = np.array([0.0, 0.026, -0.062])

UPPER = ("chest", "neck", "head", "clavicle_l", "clavicle_r", "upper_arm_l", "upper_arm_r", "upper_arm_twist_l", "upper_arm_twist_r",
         "forearm_l", "forearm_r", "forearm_twist_l", "forearm_twist_r", "hand_l", "hand_r", "weapon")
MASK = {"spine": 0.3, "chest": 0.7}


def rot(e):
    return euler_matrix(e)


def quat_slerp(a, b, t):
    r = Rotation.from_matrix(np.stack([a, b]))
    return Slerp([0.0, 1.0], r)([t]).as_matrix()[0]


def angle(a, b):
    return float(np.degrees(np.linalg.norm(Rotation.from_matrix(a.T @ b).as_rotvec())))


def look(d, up=(0.0, 1.0, 0.0), roll=0.0):
    """The rotation whose +Z is `d`, +Y as near `up` as it goes, then turned `roll` degrees about +Z."""
    z = np.asarray(d, float) / np.linalg.norm(d)
    x = np.cross(up, z)
    x /= np.linalg.norm(x)
    y = np.cross(z, x)
    m = np.stack([x, y, z], axis=1)
    return m @ rot((0, 0, roll))


def aim_dir(yaw, pitch):
    """The aim direction: `yaw` degrees to the left (+X), `pitch` up, as the animator's look."""
    return rot((0, yaw, 0)) @ rot((-pitch, 0, 0)) @ np.array([0.0, 0.0, 1.0])


def first_keys(clip):
    rot_, off = {}, {}
    for t in clip["tracks"]:
        k = t["keys"][0]
        rot_[t["bone"]] = np.array(k["rotation"], float)
        if "offset" in k:
            off[t["bone"]] = np.array(k["offset"], float)
    return rot_, off


class Weapon:
    """A weapon document's sockets, held by its `grip_r` on the character's `weapon` socket."""

    def __init__(self, path):
        doc = json.load(open(path))
        self.sockets = {s["name"]: np.array(s["position"], float) for s in doc["sockets"]}
        self.grip = self.sockets["grip_r"]
        # The weapon's frame on the weapon bone: the character's socket, less the
        # grip socket's own turn (held.rs: socket then the grip's inverse).
        self.grip_rot = np.array(next((s.get("rotation", [0.0, 0.0, 0.0]) for s in doc["sockets"] if s["name"] == "grip_r")), float)
        self.pos = np.array(SOCKET[:3])
        self.rs = rot(SOCKET[3:]) @ rot(self.grip_rot).T


class Pose:
    """Local turns (matrices) of every bone over a base clip pose, as the engine lays a layer."""

    def __init__(self, sk, base_rot, base_off, weapon_key):
        self.sk = sk
        self.base = {b: rot(base_rot.get(b, (0, 0, 0))) for b in sk.order}
        self.off = {b: np.asarray(v, float) for b, v in base_off.items()}
        self.layer = {"weapon": rot(weapon_key)}
        self.chest = np.eye(3)

    def copy(self):
        p = Pose.__new__(Pose)
        p.sk, p.base, p.off, p.layer, p.chest = self.sk, self.base, self.off, dict(self.layer), self.chest.copy()
        return p

    def locals(self):
        out = dict(self.base)
        for b in ("spine",) + UPPER:
            lay = self.layer.get(b, np.eye(3)) if b != "chest" else self.chest
            m = MASK.get(b, 1.0)
            out[b] = lay if m >= 1.0 else quat_slerp(out[b], lay, m)
        return out

    def world(self):
        loc = self.locals()
        # The anchor: the chest's model-space turn is the layer's.
        w = self._fk(loc)
        loc["chest"] = w["spine"][0].T @ self.chest
        return self._fk(loc)

    def _fk(self, loc):
        eul = {b: matrix_euler(m) for b, m in loc.items()}
        return self.sk.pose(eul, self.off)

    def set_world(self, w, bone, r_world):
        """Key `bone` so its world turn is `r_world` (its parent's from `w`)."""
        parent = self.sk.bones[bone]["parent"]
        self.layer[bone] = w[parent][0].T @ r_world

    def keys(self):
        """The layer clip's tracks (the chest keyed as its model turn: the clip has no pelvis or spine turn)."""
        out = {"chest": matrix_euler(self.chest)}
        for b in UPPER:
            if b != "chest":
                out[b] = matrix_euler(self.layer.get(b, np.eye(3)))
        return out


def point(sk, w, bone, p):
    return sk.point(w, bone, p)


def hold(sk, pose, w, weapon, r_weapon_frame, at, q):
    """Hand-right world turn and wrist so the weapon's frame is `r_weapon_frame` with its point `q` at `at`."""
    wk = pose.layer["weapon"]
    r_wb = r_weapon_frame @ weapon.rs.T
    t_wb = at - r_wb @ (weapon.pos + weapon.rs @ (q - weapon.grip))
    r_h = r_wb @ wk.T
    hw = sk.head("weapon")
    t_h = t_wb + r_wb @ hw - r_h @ hw
    wrist = r_h @ sk.head("hand_r") + t_h
    return r_h, wrist


def weapon_frame(sk, w, weapon):
    """The weapon's frame in the world and a function of its points."""
    r_wb, t_wb = w["weapon"]
    r = r_wb @ weapon.rs

    def at(q):
        return r_wb @ (weapon.pos + weapon.rs @ (np.asarray(q, float) - weapon.grip)) + t_wb
    return r, at


def solve_arm(sk, pose, side, wrist, r_hand, pole):
    """Key the arm so its wrist lands on `wrist` with the hand's world turn
    `r_hand`: the elbow toward `pole` (a direction) from the shoulder-wrist
    line, the elbow a hinge, the forearm's roll taking the hand's twist.
    Returns the wrist miss (m) and the wrist's bend (degrees)."""
    ua, fa, hd, cl = f"upper_arm_{side}", f"forearm_{side}", f"hand_{side}", f"clavicle_{side}"
    w = pose.world()
    u0 = sk.head(fa) - sk.head(ua)
    f0 = sk.head(hd) - sk.head(fa)
    n0 = np.cross(u0, f0)
    n0 /= np.linalg.norm(n0)
    l1, l2 = np.linalg.norm(u0), np.linalg.norm(f0)
    s = point(sk, w, ua, sk.head(ua))
    d_vec = wrist - s
    d = min(np.linalg.norm(d_vec), (l1 + l2) * 0.999)
    axis = d_vec / np.linalg.norm(d_vec)
    perp = np.asarray(pole, float) - axis * (np.asarray(pole, float) @ axis)
    perp /= np.linalg.norm(perp)
    x = (l1 * l1 - l2 * l2 + d * d) / (2 * d)
    h = np.sqrt(max(l1 * l1 - x * x, 0.0))
    elbow = s + axis * x + perp * h
    wr = s + axis * d
    u1 = (elbow - s) / l1
    f1 = (wr - elbow) / l2
    n1 = np.cross(u1, f1)
    n1 /= np.linalg.norm(n1)
    # Upper arm: the rest (direction, bend axis) to the new ones.
    a0 = np.stack([u0 / l1, n0, np.cross(u0 / l1, n0)], axis=1)
    a1 = np.stack([u1, n1, np.cross(u1, n1)], axis=1)
    r_ua = a1 @ a0.T
    # Forearm: a hinge about the bend axis, then its roll (pronation) to the hand.
    v = r_ua.T @ f1
    fa_dir = f0 / l2
    ang = np.degrees(np.arctan2(np.cross(fa_dir, v) @ n0, fa_dir @ v))
    r_fa = r_ua @ Rotation.from_rotvec(np.radians(ang) * n0).as_matrix()
    # The hand's twist about the forearm goes to the forearm (swing-twist).
    rel = Rotation.from_matrix(r_fa.T @ r_hand).as_quat()
    axis_l = fa_dir
    proj = (rel[:3] @ axis_l) * axis_l
    tw = np.array([*proj, rel[3]])
    tw /= np.linalg.norm(tw)
    twist = Rotation.from_quat(tw).as_rotvec()
    tw_deg = np.degrees(np.linalg.norm(twist) * np.sign(twist @ axis_l))
    tw_deg = float(np.clip(tw_deg, -110.0, 110.0))
    r_fa = r_fa @ Rotation.from_rotvec(np.radians(tw_deg) * axis_l).as_matrix()
    pose.layer[ua] = w[cl][0].T @ r_ua
    pose.layer[fa] = r_ua.T @ r_fa
    pose.layer[hd] = r_fa.T @ r_hand
    w2 = pose.world()
    miss = float(np.linalg.norm(point(sk, w2, hd, sk.head(hd)) - wrist))
    return miss, wrist_bend(sk, pose, side)


def wrist_bend(sk, pose, side):
    """The wrist's bend (degrees): the hand's turn from the forearm less its twist about the hand's own axis."""
    hd = f"hand_{side}"
    axis = sk.bones[hd]["tail"] - sk.head(hd)
    axis /= np.linalg.norm(axis)
    m = pose.layer[hd]
    return float(np.degrees(np.arccos(np.clip(axis @ (m @ axis), -1.0, 1.0))))


def full_keys(pose):
    """Every bone's local Euler key and the base offsets: the pose the animator plays, as one full-body key."""
    loc = pose.locals()
    w = pose._fk(loc)
    loc["chest"] = w["spine"][0].T @ pose.chest
    return {b: matrix_euler(m) for b, m in loc.items()}, pose.off


def elbow_bend(sk, pose, side):
    """The elbow's bend (degrees from straight)."""
    w = pose.world()
    s = point(sk, w, f"upper_arm_{side}", sk.head(f"upper_arm_{side}"))
    e = point(sk, w, f"forearm_{side}", sk.head(f"forearm_{side}"))
    h = point(sk, w, f"hand_{side}", sk.head(f"hand_{side}"))
    a, b = e - s, h - e
    return float(np.degrees(np.arccos(np.clip(a @ b / np.linalg.norm(a) / np.linalg.norm(b), -1.0, 1.0))))


def _turn(d, d0, a, b):
    """The turn (degrees) of `d` from `d0` in the plane of the axes `a` (toward) and `b` (from)."""
    return float(np.degrees(np.arctan2(d[a], d[b]) - np.arctan2(d0[a], d0[b])))


def posture(sk, w):
    """The aim's posture numbers (degrees), each in its parent's frame:
    `neck`: the neck's forward bend from the chest (+ forward);
    `clavicle_r`: the right clavicle's forward turn (protraction + forward, retraction -);
    `clavicle_r_up`: its turn up (elevation, + up);
    `fold`: the chest's forward bend from the pelvis (+ forward)."""
    rc = w["chest"][0]
    d = rc.T @ (point(sk, w, "head", sk.head("head")) - point(sk, w, "neck", sk.head("neck")))
    neck = _turn(d, sk.head("head") - sk.head("neck"), 2, 1)
    d = rc.T @ (point(sk, w, "upper_arm_r", sk.head("upper_arm_r")) - point(sk, w, "clavicle_r", sk.head("clavicle_r")))
    flip = np.array([-1.0, 1.0, 1.0])
    d0 = (sk.head("upper_arm_r") - sk.head("clavicle_r")) * flip
    clav = _turn(d * flip, d0, 2, 0)
    lift = _turn(d * flip, d0, 1, 0)
    up = w["pelvis"][0].T @ rc @ np.array([0.0, 1.0, 0.0])
    fold = float(np.degrees(np.arctan2(up[2], up[1])))
    return {"neck": neck, "clavicle_r": clav, "clavicle_r_up": lift, "fold": fold}
