"""Soldier skeleton round 2: split the neck and the spine, and give every
bone its range of motion and the chains their share rules.

    python3 -I tools/character/soldier_skel2/skeleton.py [--in SKELETON] [--write]

--in      the skeleton to start from (default assets/rigs/humanoid.skeleton);
          a skeleton that already has neck_1 is rebuilt from its old bones
--write   write assets/rigs/humanoid.skeleton (otherwise print only)

The split (docs/systems/animation.md, skills/humanoid/RIG.md):
- `spine` -> `spine_1` (head at L3, the lumbar spine) + `spine_2` (head at the
  T12/L1 disc, the lower thoracic spine) under `chest` (head at T7). The
  T12/L1 joint is placed on the line from L3 to T7 by vertebral heights:
  2.5 lumbar levels of 4.0 cm below it, 5.5 thoracic levels of 2.6 cm above.
- `neck` -> `neck_1` (head at C7, C7 to C4) + `neck_2` (head at the C3/C4
  disc, C3 to C1) under `head` (head at C1). The C3/C4 joint is 4 of the
  6.5 cervical levels from C7 to C1.

The ranges are degrees, each [least, most] with 0 at rest, read on the
bone's swing-twist axes (`tools/character/joint_limits.py`). A limb joint's
limit has a `roll` that puts + flex on its anatomical flexion; the spine,
neck and head have roll 0 (+ flex forward, + side the top to the
character's right, + twist the face to the left, as a clip key's X, Z, Y).
Sources and the per-bone table: docs/systems/animation.md, "Joint limits".
"""
import argparse
import copy
import json
import math
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "soldier_a1"))
import joint_limits as jl  # noqa: E402
from rig import VIRTUAL, Skeleton  # noqa: E402

ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
SKELETON = os.path.join(ROOT, "assets", "rigs", "humanoid.skeleton")

# Where the new joints sit on the old bones (see the module text).
SPINE_2_AT = (2.5 * 4.0) / (2.5 * 4.0 + 5.5 * 2.6)
NECK_2_AT = 4.0 / 6.5

# The forearm, hand, finger, shin, foot and toe bones are cones: the swing
# at most the joint's largest clinical range in any direction, and the arm
# bones' twist open. A genos bone has no roll and the clip generators' IK
# turns each bone the least way, so a limb bone's swing is not in a fixed
# anatomical plane and its roll rides on the bone (the forearm keys up to 180
# of twist): a hinge box would clamp correct poses (docs/systems/animation.md).
# Per bone: shape, the direction the bone's tip moves in its anatomical
# flexion (None: roll 0, the key's axes), the direction it moves in + side,
# and the ranges [least, most]: flex as [-extension, flexion], side as
# [-(the other way), (towards side_to)], twist [-a, a]. Left side and centre;
# the right side is the mirror. Degrees; sources in docs/systems/animation.md.
FWD, BACK, UP, DOWN, OUT, IN = (0, 0, 1), (0, 0, -1), (0, 1, 0), (0, -1, 0), (1, 0, 0), (-1, 0, 0)
RIGHT = IN  # for a centre bone: the character's right is -X
SPEC = {
    # White & Panjabi segment ranges summed over each bone's joints (see the doc).
    "spine_1": ("box", None, None, [-15, 40], [-8, 8], [-5, 5]),
    "spine_2": ("box", None, None, [-10, 20], [-10, 10], [-10, 10]),
    "chest": ("box", None, None, [-10, 25], [-12, 12], [-25, 25]),
    "neck_1": ("box", None, None, [-36, 30], [-22, 22], [-22, 22]),
    "neck_2": ("box", None, None, [-14, 12], [-15, 15], [-30, 30]),
    "head": ("box", None, None, [-25, 20], [-8, 8], [-25, 25]),
    # Sternoclavicular: + flex is elevation, + side protraction.
    "clavicle_l": ("box", UP, FWD, [-10, 45], [-30, 25], [-30, 30]),
    # Glenohumeral with the scapula from the A-pose rest (36 degrees abducted):
    # + flex forward flexion, + side abduction.
    "upper_arm_l": ("cone", FWD, OUT, [-60, 160], [-60, 140], [-180, 180]),
    "upper_arm_twist_l": ("cone", FWD, OUT, [-15, 15], [-15, 15], [-180, 180]),
    # Elbow: + flex bends the hand forward and up; a hinge (side is the carrying angle's play).
    "forearm_l": ("cone", FWD, OUT, [-145, 145], [-145, 145], [-180, 180]),
    "forearm_twist_l": ("cone", FWD, OUT, [-15, 15], [-15, 15], [-180, 180]),
    # Wrist: + flex to the palm, + side to the thumb (radial deviation).
    "hand_l": ("cone", "palm", "thumb", [-85, 85], [-85, 85], [-90, 90]),
    # Fingers: + flex to the palm; + side to the thumb.
    "index_1_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    "middle_1_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    "ring_1_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    "pinky_1_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    "index_2_l": ("cone", "palm", "thumb", [-110, 110], [-110, 110], [-20, 20]),
    "middle_2_l": ("cone", "palm", "thumb", [-110, 110], [-110, 110], [-20, 20]),
    "ring_2_l": ("cone", "palm", "thumb", [-110, 110], [-110, 110], [-20, 20]),
    "pinky_2_l": ("cone", "palm", "thumb", [-110, 110], [-110, 110], [-20, 20]),
    "index_3_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    "middle_3_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    "ring_3_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    "pinky_3_l": ("cone", "palm", "thumb", [-90, 90], [-90, 90], [-20, 20]),
    # Thumb: CMC a cone, MCP and IP hinges.
    "thumb_1_l": ("cone", "palm", "thumb", [-70, 70], [-70, 70], [-30, 30]),
    "thumb_2_l": ("cone", "palm", "thumb", [-55, 55], [-55, 55], [-20, 20]),
    "thumb_3_l": ("cone", "palm", "thumb", [-85, 85], [-85, 85], [-20, 20]),
    # Hip: + flex the leg forward, + side adduction (towards the centre).
    "thigh_l": ("cone", FWD, IN, [-30, 125], [-45, 30], [-45, 45]),
    # Knee: + flex the heel back; a hinge.
    "shin_l": ("cone", BACK, IN, [-140, 140], [-140, 140], [-45, 45]),
    # Ankle: + flex is plantar flexion (the toes down), + side inversion.
    "foot_l": ("cone", DOWN, IN, [-55, 55], [-55, 55], [-35, 35]),
    # First MTP: + flex the toes down.
    "toes_l": ("cone", DOWN, IN, [-70, 70], [-70, 70], [-10, 10]),
}

# The share rules: (name, bones root first, flex, side, twist parts).
SHARES = [
    # A head turn: each part about the bone's share of the chain's range.
    ("head_turn", ["neck_1", "neck_2", "head"], [0.45, 0.20, 0.35], [0.49, 0.33, 0.18], [0.30, 0.40, 0.30]),
    # A torso turn (aim, carry): the twist mostly in the thoracic spine, little in the lumbar.
    ("torso_turn", ["spine_1", "spine_2", "chest"], [0.45, 0.25, 0.30], [0.27, 0.33, 0.40], [0.12, 0.25, 0.63]),
]


def mirror_vec(v):
    return np.array([-v[0], v[1], v[2]])


def split_bones(bones):
    """Rename spine and neck, and add spine_2 and neck_2 after them."""
    by = {b["name"]: b for b in bones}
    if "neck_1" in by:
        return bones
    out = []
    for b in bones:
        b = copy.deepcopy(b)
        if b["parent"] == "spine":
            b["parent"] = "spine_2"
        if b["parent"] == "neck":
            b["parent"] = "neck_2"
        if b["name"] == "spine":
            head, tail = np.array(b["position"]), np.array(b["tail"])
            mid = head + (tail - head) * SPINE_2_AT
            out.append({"name": "spine_1", "parent": b["parent"], "position": [round(v, 6) for v in head], "tail": [round(v, 6) for v in mid]})
            out.append({"name": "spine_2", "parent": "spine_1", "position": [round(v, 6) for v in mid], "tail": [round(v, 6) for v in tail]})
            continue
        if b["name"] == "neck":
            head, tail = np.array(b["position"]), np.array(b["tail"])
            mid = head + (tail - head) * NECK_2_AT
            out.append({"name": "neck_1", "parent": b["parent"], "position": [round(v, 6) for v in head], "tail": [round(v, 6) for v in mid]})
            out.append({"name": "neck_2", "parent": "neck_1", "position": [round(v, 6) for v in mid], "tail": [round(v, 6) for v in tail]})
            continue
        out.append(b)
    return out


def hand_dirs(by, side):
    """The palm normal (the way the fingers curl) and the thumb's side across the hand."""
    h = by["hand_" + side]
    t = np.array(h["tail"]) - np.array(h["position"])
    t /= np.linalg.norm(t)
    thumb = np.array(by["index_1_" + side]["position"]) - np.array(by["pinky_1_" + side]["position"])
    thumb -= t * thumb.dot(t)
    thumb /= np.linalg.norm(thumb)
    n = np.cross(t, thumb)
    curl = np.array(by["middle_3_" + side]["tail"]) - np.array(by["middle_1_" + side]["position"])
    if n.dot(curl) < 0:
        n = -n
    return n, thumb


def limit_for(by, name, spec, side):
    shape, flex_to, side_to, flex, sides, twist = spec
    b = by[name]
    t = np.array(b["tail"]) - np.array(b["position"])
    axes0 = jl.axes_of(t)
    t = axes0["twist"]
    if flex_to == "palm" or side_to == "thumb":
        palm, thumb = hand_dirs(by, side)
    def world(d):
        if d == "palm":
            return palm
        if d == "thumb":
            return thumb
        v = np.array(d, float)
        return mirror_vec(v) if side == "r" else v
    roll = 0.0
    if flex_to == "palm":
        # The hand's and the fingers' flexion axis lies across the hand.
        # The sign is read once on the hand bone (a curled finger tip points along the palm normal).
        h = by["hand_" + side]
        th = np.array(h["tail"]) - np.array(h["position"])
        th /= np.linalg.norm(th)
        axis = thumb if np.cross(thumb, th).dot(palm) > 0 else -thumb
        k = axis - t * axis.dot(t)
        k /= np.linalg.norm(k)
        roll = math.degrees(math.atan2(k.dot(axes0["side"]), k.dot(axes0["flex"])))
    elif flex_to is not None:
        to = world(flex_to)
        to = to - t * to.dot(t)
        k = np.cross(t, to / np.linalg.norm(to))
        roll = math.degrees(math.atan2(k.dot(axes0["side"]), k.dot(axes0["flex"])))
    axes = jl.rolled(axes0, roll)
    # + flex moves the tip to flex x t = side axis... check the sign on the real axes.
    probe = jl.qaxis(axes["flex"], 10.0)
    moved = jl.qmatrix(probe) @ t - t
    if flex_to is not None and flex_to != "palm":
        assert moved.dot(world(flex_to)) > 0, (name, "flex sign")
    s_lo, s_hi = sides
    if side_to is not None:
        moved = jl.qmatrix(jl.qaxis(axes["side"], 10.0)) @ t - t
        if moved.dot(world(side_to)) < 0:
            s_lo, s_hi = -s_hi, -s_lo
    elif side == "r":
        s_lo, s_hi = -s_hi, -s_lo
    tw = [-max(abs(twist[0]), abs(twist[1])), max(abs(twist[0]), abs(twist[1]))]
    return {"shape": shape, "roll": round(roll, 3), "flex": [float(flex[0]), float(flex[1])], "side": [float(s_lo), float(s_hi)], "twist": [float(tw[0]), float(tw[1])]}


def build(doc):
    doc = copy.deepcopy(doc)
    doc["bones"] = split_bones(doc["bones"])
    by = {b["name"]: b for b in doc["bones"]}
    for b in doc["bones"]:
        b.pop("limit", None)
    for name, spec in SPEC.items():
        if name.endswith("_l"):
            for side in ("l", "r"):
                bone = name[:-1] + side
                by[bone]["limit"] = limit_for(by, bone, spec, side)
        else:
            by[name]["limit"] = limit_for(by, name, spec, "c")
    # Bone groups: each split bone keeps the one bone's weight (upper_body
    # spine 0.3, chest 0.7), so a layer blends the split bones as the clip
    # generators blend the one bone they key.
    for group in doc["groups"].values():
        for one, (a, b, _) in VIRTUAL.items():
            if one in group:
                w = group.pop(one)
                group[a], group[b] = w, w
    doc["shares"] = [{"name": n, "bones": b, "flex": f, "side": s, "twist": t} for n, b, f, s, t in SHARES]
    return doc


def report(doc):
    sk = jl.Skeleton(doc)
    for b in doc["bones"]:
        lim = b.get("limit")
        if not lim:
            continue
        if b["name"].endswith("_r") or b["name"][-3:-1] in ("_2", "_3") and b["name"].startswith(("index", "middle", "ring", "pinky")):
            continue
        print(f"{b['name']:18s} {lim['shape']:4s} roll {lim['roll']:7.1f} flex {lim['flex']} side {lim['side']} twist {lim['twist']}")
    # The mirror: a mirrored turn reads the same flex, the side and twist negated.
    worst = 0.0
    for b in doc["bones"]:
        n = b["name"]
        if not n.endswith("_l") or not b.get("limit"):
            continue
        q = jl.qeuler((23.0, -17.0, 31.0))
        qm = np.array([q[0], q[1], -q[2], -q[3]])
        a, m = sk.turn(n, q), sk.turn(n[:-1] + "r", qm)
        worst = max(worst, abs(a["flex"] - m["flex"]), abs(a["side"] + m["side"]), abs(a["twist"] + m["twist"]))
        la, lr = b["limit"], sk.limit(n[:-1] + "r")
        worst = max(worst, abs(sk.excess(n, q) - sk.excess(n[:-1] + "r", qm)))
        assert la["flex"] == lr["flex"], n
    print(f"mirror: worst difference {worst:.4f} deg")
    for b in ("spine_1", "spine_2", "neck_1", "neck_2"):
        print(b, by_name(doc, b)["position"], by_name(doc, b)["tail"])


def by_name(doc, n):
    return next(b for b in doc["bones"] if b["name"] == n)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--in", dest="src", default=SKELETON)
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--merged", help="write the skeleton with one spine and one neck bone here (for a bind that runs the one-bone weight rules, then reweight.py) and stop")
    a = ap.parse_args()
    if a.merged:
        sk = Skeleton(a.src)
        bones = [{"name": n, "parent": b["parent"], "position": [float(v) for v in b["head"]], "tail": [float(v) for v in b["tail"]]} for n, b in ((n, sk.bones[n]) for n in sk.order)]
        with open(a.merged, "w") as f:
            json.dump(dict(sk.doc, bones=bones, shares=[], groups={}), f, indent=1)
        print("wrote", a.merged)
        return
    with open(a.src) as f:
        doc = json.load(f)
    new = build(doc)
    report(new)
    if a.write:
        with open(SKELETON, "w") as f:
            json.dump(new, f, indent=2)
            f.write("\n")
        print("wrote", SKELETON)


if __name__ == "__main__":
    main()
