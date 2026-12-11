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
# the clavicle and the deltoid, at the skin) on `clavicle_r`; the carrier's
# `mag_pouch_l` socket on `chest` (soldier-v2-s3b ef17b633: the centre of the
# front-left magazine pouch's opening, +Y out of it), and the left wrist when
# the hand takes a magazine from that pouch: 3 cm over the opening, the
# fingers in the pouch.
EYE_R = np.array([-0.032, 1.669, 0.1314])
POCKET_R = np.array([-0.15, 1.40, 0.14])
MAG_POUCH_SOCKET = np.array([0.0898, 1.2608, 0.2200])
MAG_POUCH_L = MAG_POUCH_SOCKET + np.array([0.0, 0.03, 0.0])
# The plate carrier's front at the shoulder pocket, ahead of the skin (the
# plate's face at z 0.21 there, the skin at 0.158; the pocket point is 1.8 cm
# inside the skin), m.
CARRIER_FRONT = 0.07
# The butt's place by what is worn (A3 round 4): the character's
# `shoulder_pocket_r` socket, which the outermost worn layer that gives one
# overrides: the skin pocket, or a point on the coat's or the plate
# carrier's face over it, toward the collarbone (soldier-v2-s3b ef17b633: the faces slope back
# going up; the skin's 1.5 cm up (where the pad's low half sits); the coat's 3 cm in, 3.5 up,
# 3.5 out; the carrier's 4 cm in, 4.5 up, 5 out).
# Each is POCKET_R moved (inboard +X, up, forward) at rest on `clavicle_r`. The carry's
# butt rests on the same face lower down (CARRY_AHEAD: the face 3 cm under
# the pocket, 1.5 cm off it).
# A7: the dressed soldier's own sockets (assets/source/soldier/dressed_cage.gmesh
# at bd016c9f: the skin's, the default top's (combat_shirt; the tshirt is within
# 0.4 cm) and the default armour's (msv)). The tops stage moved them 4 to 4.5 cm
# inboard; the round 4 numbers left the editor's aim butt 2.7 cm off the worn
# pocket (aim_stance_gates).
WEAR_POCKET = {"body": (0.0395, 0.0323, 0.0118), "coat": (0.0398, 0.0338, 0.0142), "carrier": (0.0451, 0.0343, 0.0256)}
CARRY_AHEAD = {"body": 0.015, "coat": 0.055, "carrier": CARRIER_FRONT + 0.015}


def pocket_of(wear):
    """The `shoulder_pocket_r` (rest, on `clavicle_r`) when `wear` is the outermost layer that gives one."""
    inboard, up, out = WEAR_POCKET[wear]
    return POCKET_R + np.array([inboard, up, out])
# The carrier and its pouches as boxes on `chest` at rest (min, max, layer,
# rule), from the dressed cage on soldier-v2-s3b ef17b633 (each part's
# bounds). The arm is a capsule along each bone, its radius by share of the
# bone: the coat's sleeve ("sleeve": 5th percentile of the coat's distance
# from the bone at rest, then the glove past the cuff) or the arm itself
# ("skin": the body's median distance). Two rules (A3 round 4, lead review):
# "clear": at least CLEAR_MIN between them: the side pouches (where the arm
# swings past) by the sleeve, the plates' edges and the back by the arm.
# "contact": a soldier's sleeve rubs the front pouches and the cummerbund in
# a low ready; the sleeve may press into them by at most CONTACT_MAX. The
# front pouches are where the left hand goes in a reload.
KIT = {
    "pouch_side_l": ((0.179, 1.08, -0.046), (0.272, 1.219, 0.081), "sleeve", "clear"),
    "pouch_side_r": ((-0.275, 1.071, -0.025), (-0.19, 1.23, 0.058), "sleeve", "clear"),
    "side_panel_l": ((0.168, 1.065, -0.045), (0.222, 1.235, 0.085), "sleeve", "contact"),
    "side_panel_r": ((-0.221, 1.065, -0.045), (-0.168, 1.235, 0.085), "sleeve", "contact"),
    "plate_front": ((-0.149, 1.094, 0.147), (0.149, 1.39, 0.238), "skin", "clear"),
    "pouch_front_l": ((0.042, 1.124, 0.18), (0.136, 1.261, 0.274), "sleeve", "contact"),
    "pouch_front_c": ((-0.04, 1.126, 0.209), (0.04, 1.261, 0.283), "sleeve", "contact"),
    "pouch_front_r": ((-0.136, 1.124, 0.181), (-0.042, 1.261, 0.274), "sleeve", "contact"),
    "pouch_admin": ((-0.1, 1.265, 0.219), (0.1, 1.352, 0.267), "sleeve", "contact"),
    "plate_back": ((-0.15, 1.098, -0.16), (0.15, 1.423, -0.07), "skin", "clear"),
    "back": ((-0.11, 1.117, -0.212), (0.11, 1.378, -0.104), "skin", "clear"),
}
FRONT_POUCHES = ("pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin")
RADIUS = {
    "sleeve": {"upper_arm": ((0.0, 0.067), (0.3, 0.085), (1.0, 0.068)), "forearm": ((0.0, 0.07), (0.5, 0.065), (0.88, 0.059), (0.9, 0.03), (1.0, 0.03))},
    "skin": {"upper_arm": ((0.0, 0.053), (1.0, 0.053)), "forearm": ((0.0, 0.04), (0.9, 0.035), (1.0, 0.03))},
}
CLEAR_MIN = 0.01  # a "clear" box: the sleeve or the arm at least this far from it, m
CONTACT_MAX = 0.005  # a "contact" box: the sleeve at most this far into it, m
NEED = {"clear": CLEAR_MIN, "contact": -CONTACT_MAX}
ARMHOLE = 0.25  # the upper arm's share at the carrier's armhole (not checked)
TWIST_MAX = 12.0  # spine on the pelvis, chest on the spine: twist about the bone, degrees
WAIST_MAX = 20.0  # the chest's twist on the pelvis, degrees
# The rifle (bore along +Z, +Y up): the sight line's height (the M4's front
# sight post tip and the optic's axis, 0.108 to 0.116), the eye relief along
# the bore from the grip (eye 9 cm behind the grip), the butt pad's middle
# (standing, the butt sits high: its top is level with the top of the shoulder), and the stock as a box.
SIGHT_Y = 0.112
EYE_Z = -0.09
# The stock's position (A3 round 4): the mesh has the stock 4 cm out on the
# buffer tube (the butt pad at -0.305, the tube's end at -0.262). Shouldered
# on a plate carrier the soldier collapses it by STOCK_IN (two of the M4's
# 1.65 cm positions); the clips hold the butt and the comb there. The weapons
# stream owns the stock: m4_rifle.json needs this stock position (a slot
# option or a joint) so the pad does not show STOCK_IN inside the vest.
STOCK_IN = 0.033
BUTT = np.array([0.0, -0.01, -0.305 + STOCK_IN])
STOCK = (np.array([-0.016, -0.066, -0.31 + STOCK_IN]), np.array([0.016, 0.067, -0.142 + STOCK_IN]))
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
        if "neck_curve" in self.layer:  # skel3: the neck chain's curve (rig.py CURVE), a pseudo key
            out["neck_curve"] = self.layer["neck_curve"]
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
        if "neck_curve" in self.layer:
            out["neck_curve"] = matrix_euler(self.layer["neck_curve"])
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


CLAMPED = {}  # skel3: the most degrees `solve_arm(clamp_hand=True)` turned each hand back inside its limit


def solve_arm(sk, pose, side, wrist, r_hand, pole, twists=None, clamp_hand=False):
    """Key the arm so its wrist lands on `wrist` with the hand's world turn
    `r_hand`: the elbow toward `pole` (a direction) from the shoulder-wrist
    line, the elbow a hinge, the forearm's roll taking the hand's twist.
    `twists` (a dict, optional) keeps each side's last twist: the twist is
    taken on the turn nearest it, so a hand that rolls past 180 degrees from
    the forearm does not flip the forearm, and the roll eases into its
    110 degree limit past 80 (the pistol's overhand rack). `clamp_hand`:
    the hand's key is held inside its skeleton limit (the hand's turn gives
    way; CLAMPED keeps the most degrees).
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
    if twists is not None:
        last = twists.get(side)
        if last is not None:
            tw_deg += 360.0 * round((last - tw_deg) / 360.0)
        twists[side] = tw_deg
        # The forearm's roll eases into its limit past 80 degrees (no stop in one tick); the hand takes the rest.
        mag = abs(tw_deg)
        if mag > 80.0:
            tw_deg = float(np.sign(tw_deg) * (80.0 + 30.0 * np.tanh((mag - 80.0) / 30.0)))
    tw_deg = float(np.clip(tw_deg, -110.0, 110.0))
    r_fa = r_fa @ Rotation.from_rotvec(np.radians(tw_deg) * axis_l).as_matrix()
    pose.layer[ua] = w[cl][0].T @ r_ua
    pose.layer[fa] = r_ua.T @ r_fa
    pose.layer[hd] = r_fa.T @ r_hand
    if clamp_hand:
        # skel3: a reach (the pouch, a press) keeps the hand inside its limit; its turn gives way.
        q = jl.qfrom_matrix(pose.layer[hd])
        if LIMITS.excess(hd, q) > 0.0:
            CLAMPED[hd] = max(CLAMPED.get(hd, 0.0), LIMITS.excess(hd, q))
            pose.layer[hd] = jl.qmatrix(LIMITS.clamp(hd, q))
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


def _twist(r_parent, r_child, axis):
    """The child's twist on its parent about the rest direction `axis` (degrees, + counter-clockwise seen from the axis's tip)."""
    q = Rotation.from_matrix(r_parent.T @ r_child).as_quat()
    a = np.asarray(axis, float) / np.linalg.norm(axis)
    return float(np.degrees(2.0 * np.arctan2(q[:3] @ a, q[3])))


def twists(sk, w):
    """The torso's twist (degrees): `spine` on the pelvis, `chest` on the spine,
    `waist` (the chest on the pelvis), each about the bone's own rest
    direction, and `neck` on the chest for reference. The plate carrier is
    rigid on the chest and the belt on the pelvis, so the waist twist is what
    the cloth between them takes."""
    spine = sk.head("chest") - sk.head("spine")
    chest = sk.bones["chest"]["tail"] - sk.head("chest")
    neck = sk.head("head") - sk.head("neck")
    return {"spine": _twist(w["pelvis"][0], w["spine"][0], spine), "chest": _twist(w["spine"][0], w["chest"][0], chest),
            "waist": _twist(w["pelvis"][0], w["chest"][0], chest), "neck": _twist(w["chest"][0], w["neck"][0], neck)}


# The bladed rifle stance (A7, from the user's three reference photos). One
# definition, used by upper.py and the engine gate (`stance` in
# crates/scene-program/src/mesh_snapshot_gates.rs).
LATERAL_MAX = 3.0        # the spine's and the chest's side bend, summed, degrees
HEAD_ROLL_MAX = 10.0     # the head's roll from level in the world, degrees
LEAN_MAX = 10.0          # the torso's forward lean (the pelvis to C7, from rest), degrees
SHOULDER_LINE = (20.0, 35.0)  # the shoulder line's turn from square, the left shoulder forward, degrees
FRONT_FOOT_MAX = 15.0    # the front (left) foot from the target line, degrees
REAR_FOOT = (35.0, 55.0)  # the rear (right) foot turned out from the target line, degrees
STAGGER = (0.20, 0.40)   # the left ankle ahead of the right along the target line, m
WIDTH = (0.25, 0.40)     # the ankles apart across the target line, m
KNEE_SOFT = (5.0, 30.0)  # each knee's bend in the stance, degrees
ELBOW_DROP = (0.03, 0.20)  # the right elbow under the right shoulder joint, m
ELBOW_OUT = 0.02         # and at least this far out of it, in the chest's frame, m


def _heading(v):
    return float(np.degrees(np.arctan2(v[0], v[2])))


def _wrap(a):
    return (a + 180.0) % 360.0 - 180.0


def stance(sk, w, aim_yaw=0.0):
    """The rifle stance's numbers (degrees, metres) in the frame of the aim
    heading `aim_yaw` (degrees, + left): `lateral` the spine's side bend on
    the pelvis plus the chest's on the spine (each the bone's rest direction
    in its parent's frame, + toward the left), `head_roll` the head's roll
    from level (+ the right ear down), `lean` the forward lean of the line
    from the pelvis to the neck joint (C7) from its rest lean, in the aim's
    vertical plane, `shoulders` the line between the shoulder joints turned
    from square (+ the left shoulder forward), `front_foot` the left foot's
    heading (ankle to ball) from the aim (+ left), `rear_foot` the right
    foot's turn out (+ to the right), `stagger` the left ankle ahead of the
    right, `width` the ankles apart across the aim, `knee_l`, `knee_r` the
    knees' bend, `elbow_drop` the right elbow under the right shoulder joint
    and `elbow_out` out of it (to the right in the chest's frame)."""
    fwd = np.array([np.sin(np.radians(aim_yaw)), 0.0, np.cos(np.radians(aim_yaw))])
    lat = np.array([fwd[2], 0.0, -fwd[0]])

    def at(b):
        return point(sk, w, b, sk.head(b))

    def side(parent, child, axis):
        return _turn(w[parent][0].T @ w[child][0] @ axis, axis, 0, 1)

    spine = sk.head("chest") - sk.head("spine")
    chest = sk.bones["chest"]["tail"] - sk.head("chest")
    lateral = side("pelvis", "spine", spine) + side("spine", "chest", chest)
    ear = w["head"][0] @ np.array([1.0, 0.0, 0.0])
    torso, torso0 = at("neck") - at("pelvis"), sk.head("neck") - sk.head("pelvis")
    lean = float(np.degrees(np.arctan2(torso @ fwd, torso[1]) - np.arctan2(torso0[2], torso0[1])))
    s = at("upper_arm_l") - at("upper_arm_r")
    feet = {x: (at(f"foot_{x}"), _heading(at(f"toes_{x}") - at(f"foot_{x}"))) for x in "lr"}
    apart = feet["l"][0] - feet["r"][0]

    def knee(x):
        a, b = at(f"shin_{x}") - at(f"thigh_{x}"), at(f"foot_{x}") - at(f"shin_{x}")
        return float(np.degrees(np.arccos(np.clip(a @ b / np.linalg.norm(a) / np.linalg.norm(b), -1.0, 1.0))))

    return {"lateral": float(lateral), "head_roll": float(np.degrees(np.arcsin(np.clip(ear[1], -1.0, 1.0)))), "lean": lean,
            "shoulders": float(np.degrees(np.arctan2(s @ fwd, s @ lat))),
            "front_foot": _wrap(feet["l"][1] - aim_yaw), "rear_foot": _wrap(aim_yaw - feet["r"][1]),
            "stagger": float(apart @ fwd), "width": float(apart @ lat), "knee_l": knee("l"), "knee_r": knee("r"),
            "elbow_drop": float(at("upper_arm_r")[1] - at("forearm_r")[1]),
            "elbow_out": float(-(w["chest"][0].T @ (at("forearm_r") - at("upper_arm_r")))[0])}


# The joint limits and the share rules are the skeleton's
# (assets/rigs/humanoid.skeleton, each bone's `limit` and the `shares`;
# tools/character/joint_limits.py reads them as the engine does). Nothing
# here keeps a copy: the clip generators and the engine gates
# (crates/scene-program/src/body_rom_gates.rs) read the same file.
sys.path.insert(0, os.path.join(HERE, ".."))
import joint_limits as jl  # noqa: E402

LIMITS = jl.Skeleton.load(os.path.join(HERE, "..", "..", "..", "assets", "rigs", "humanoid.skeleton"))
NECK_BONES = ("neck_1", "neck_2", "head")
JOINT_SLACK = 0.05  # degrees: a joint is past its limit beyond this


def chain_range(rule):
    """The turn a share rule's chain can take on each axis ({flex, side,
    twist}: (least, most) degrees) with every bone inside its limit."""
    r = LIMITS.share(rule)
    out = {}
    for k in ("flex", "side", "twist"):
        lo, hi = -180.0, 180.0
        for i, b in enumerate(r["bones"]):
            p, lim = r[k][i], LIMITS.limit(b)
            if p > 0 and lim:
                lo, hi = max(lo, lim[k][0] / p), min(hi, lim[k][1] / p)
        out[k] = (lo, hi)
    return out


NECK = chain_range("head_turn")
# The head's turn on the chest the solvers may ask (the smaller end of each
# range: the chain's flex is asymmetric, extension to flexion).
NECK_FLEX_MAX = min(-NECK["flex"][0], NECK["flex"][1])
NECK_SIDE_MAX = min(-NECK["side"][0], NECK["side"][1])
NECK_TWIST_MAX = min(-NECK["twist"][0], NECK["twist"][1])
# The clavicle's protraction and elevation the solvers may ask (its limit's side and flex ends).
_CL = LIMITS.limit("clavicle_l")
CLAVICLE_FWD_MAX = min(-_CL["side"][0], _CL["side"][1])
CLAVICLE_UP_MAX = _CL["flex"][1]


def local_quat(sk, w, bone):
    """`bone`'s local turn (its parent's world turn inverse times its own) as (w, x, y, z)."""
    parent = sk.real[bone]["parent"]
    r = w[parent][0].T @ w[bone][0] if parent else w[bone][0]
    return jl.qfrom_matrix(r)


def past_limits(sk, w, bones=None):
    """How far each limited bone of the world pose `w` is past its skeleton
    limit (degrees), the bones past JOINT_SLACK only: {bone: degrees}."""
    out = {}
    for b in bones or sk.real_order:
        if LIMITS.limit(b) and b in w:
            e = LIMITS.excess(b, local_quat(sk, w, b))
            if e > JOINT_SLACK:
                out[b] = e
    return out


def neck_rom(sk, w):
    """The head's turn on the chest from rest (degrees): `twist` about the
    rest neck (C7 to C1, + to the left), and the swing's parts: `flexion`
    (+ forward) and `side` (+ the top of the head to the right). Each part
    is the worse of the head's turn and the neck's (neck_2's world turn on
    the chest: an S-curve, the neck bent one way and the head back,
    stretches the skin while the head's sum stays small)."""
    a, b = _on_chest(sk, w, "head"), _on_chest(sk, w, "neck")
    return {k: a[k] if abs(a[k]) >= abs(b[k]) else b[k] for k in a}


def _on_chest(sk, w, bone):
    d = Rotation.from_matrix(w["chest"][0].T @ w[bone][0]).as_quat()
    if d[3] < 0:
        d = -d
    a = sk.head("head") - sk.head("neck")
    a = a / np.linalg.norm(a)
    along = float(d[:3] @ a)
    t = np.array([*(a * along), d[3]])
    t /= max(np.linalg.norm(t), 1e-12)
    s = (Rotation.from_quat(d) * Rotation.from_quat(t).inv()).as_rotvec()
    return {"flexion": float(np.degrees(s[0])), "side": float(np.degrees(s[2])), "twist": float(np.degrees(2.0 * np.arctan2(along, d[3])))}


def clavicles(sk, w):
    """Each clavicle's turn in the chest's frame (degrees): `fwd_l`, `fwd_r`
    (protraction +) and `up_l`, `up_r` (elevation +), from the shoulder
    joint's place about the clavicle's root."""
    rc = w["chest"][0]
    out = {}
    for s, flip in (("l", 1.0), ("r", -1.0)):
        f = np.array([flip, 1.0, 1.0])
        d = rc.T @ (point(sk, w, f"upper_arm_{s}", sk.head(f"upper_arm_{s}")) - point(sk, w, f"clavicle_{s}", sk.head(f"clavicle_{s}"))) * f
        d0 = (sk.head(f"upper_arm_{s}") - sk.head(f"clavicle_{s}")) * f
        out[f"fwd_{s}"] = _turn(d, d0, 2, 0)
        out[f"up_{s}"] = _turn(d, d0, 1, 0)
    return out


def rom_ok(n, c, past=None):
    """The neck chain and both clavicles inside their range (`past`, from
    `past_limits`: every bone inside its skeleton limit)."""
    inside = lambda v, r: r[0] - JOINT_SLACK <= v <= r[1] + JOINT_SLACK  # noqa: E731
    return (inside(n["flexion"], NECK["flex"]) and inside(n["side"], NECK["side"]) and inside(n["twist"], NECK["twist"])
            and max(abs(c["fwd_l"]), abs(c["fwd_r"])) <= CLAVICLE_FWD_MAX and max(c["up_l"], c["up_r"]) <= CLAVICLE_UP_MAX and not past)


def rom_text(n, c, past=None):
    r = lambda k: f"{NECK[k][0]:.0f} to {NECK[k][1]:.0f}"  # noqa: E731
    return (f"neck flexion {n['flexion']:+.1f} ({r('flex')}) side {n['side']:+.1f} ({r('side')}) twist {n['twist']:+.1f} ({r('twist')}) deg; "
            f"clavicles fwd l {c['fwd_l']:+.1f} r {c['fwd_r']:+.1f} up l {c['up_l']:+.1f} r {c['up_r']:+.1f} ({CLAVICLE_FWD_MAX:.0f}/{CLAVICLE_UP_MAX:.0f})"
            + (f"; past the skeleton limits: {', '.join(f'{b} {e:.1f}' for b, e in past.items())}" if past else ""))


def _box_distance(points, lo, hi):
    """The distance from each point to the box (0 inside)."""
    return np.linalg.norm(np.maximum(np.maximum(np.asarray(lo) - points, points - np.asarray(hi)), 0.0), axis=1)


def clearance(sk, w, skip=()):
    """The arm's margin over each kit box's rule (m; < 0 fails): each arm
    bone a capsule (RADIUS, by the box's layer) from its head to the next
    bone's head, against each KIT box on the chest, its clearance less NEED
    of the box's rule (a "contact" box lets the sleeve CONTACT_MAX in).
    `skip` holds (bone, box) pairs not checked (the left forearm and the
    front pouches in a reload). Returns {(bone, box): margin}."""
    out = {}
    r, t = w["chest"]
    for side in "lr":
        for bone, end in ((f"upper_arm_{side}", f"forearm_{side}"), (f"forearm_{side}", f"hand_{side}")):
            p, q = point(sk, w, bone, sk.head(bone)), point(sk, w, end, sk.head(end))
            # The capsule's axis in the chest's rest frame, sampled every 5 mm.
            n = int(np.ceil(np.linalg.norm(q - p) / 0.005)) + 1
            # The upper arm from a quarter of its length: above that is the armhole, the carrier's opening for the arm.
            share = np.linspace(ARMHOLE if bone.startswith("upper") else 0.0, 1.0, n)
            line = (share[:, None] * (q - p) + p - t) @ r
            radius = {k: np.interp(share, *np.array(v[bone.rsplit("_", 1)[0]]).T) for k, v in RADIUS.items()}
            for box, (lo, hi, layer, rule) in KIT.items():
                if (bone, box) not in skip:
                    out[(bone, box)] = float((_box_distance(line, lo, hi) - radius[layer]).min()) - NEED[rule]
    return out


def solve_leg(sk, loc, off, side, ankle, r_foot, knee):
    """Re-key one leg in the locals `loc` (with offsets `off`) so the ankle is
    at `ankle` with the foot's world turn `r_foot`, the knee toward `knee` (a
    point): each bone turns the least from its world turn before."""
    from rig import between
    th, sh, ft = f"thigh_{side}", f"shin_{side}", f"foot_{side}"
    w = sk.pose({b: matrix_euler(m) for b, m in loc.items()}, off)
    hip = point(sk, w, th, sk.head(th))
    l1 = np.linalg.norm(sk.head(sh) - sk.head(th))
    l2 = np.linalg.norm(sk.head(ft) - sk.head(sh))
    d_vec = ankle - hip
    d = min(np.linalg.norm(d_vec), (l1 + l2) * 0.9999)
    axis = d_vec / np.linalg.norm(d_vec)
    perp = (knee - hip) - axis * ((knee - hip) @ axis)
    perp /= np.linalg.norm(perp)
    x = (l1 * l1 - l2 * l2 + d * d) / (2 * d)
    k = hip + axis * x + perp * np.sqrt(max(l1 * l1 - x * x, 0.0))
    r_t0, r_s0 = w[th][0], w[sh][0]
    u0 = (sk.head(sh) - sk.head(th)) / l1
    f0 = (sk.head(ft) - sk.head(sh)) / l2
    r_t = between(r_t0 @ u0, k - hip) @ r_t0
    cand = r_t @ r_t0.T @ r_s0
    r_s = between(cand @ f0, hip + axis * d - k) @ cand
    loc[th] = w["pelvis"][0].T @ r_t
    loc[sh] = r_t.T @ r_s
    loc[ft] = r_s.T @ r_foot
