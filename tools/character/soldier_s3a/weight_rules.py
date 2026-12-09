#!/usr/bin/env python3
"""Apply the RIG.md weight rules to a body bound by bone heat, as mesh_do
set_weights commands.

Usage (from the repository root):
  python3 -I tools/character/soldier_s3a/weight_rules.py BOUND.json SKELETON OUT.json

It writes OUT_0.json, OUT_1.json, ... (mesh_do takes at most 1024 commands a call).

Rules (skills/humanoid/RIG.md, "Weights"):
- eyes: the eyeballs on head alone (rigid kit rule).
- skull: the ears (ear_<s>) on head alone, and on the rest of the head part
  the neck's weight fades out (smoothstep) from the head bone's head (C1) to
  SKULL_BLEND above it, the freed weight to head. The skull above C1 does not
  bend; heat gave the ears 30 % neck.
- limbs keep their side: a vertex of leg_<s>, arm_<s> or hand_<s> (and the
  hand's finger parts) drops every bone of the other side (inner-thigh and
  hand-to-thigh bleed).
- fingers: a vertex of finger part hand_<s>_<f> keeps only that finger's
  bones and hand_<s> (no cross-finger bleed). Palm vertices keep what heat
  gave them.
- arm on the torso: a torso vertex (not arm, hand, leg or head) keeps the
  arm chain's weight (upper arm, twists, forearm, hand, fingers) only within
  10 cm of the arm's root ring, fading out (smoothstep) over that distance,
  and the clavicle's only down to 10 cm below the armpit (the arm root's
  lowest point). The freed weight goes to the vertex's spine bones (chest,
  spine, pelvis, neck) in proportion, or to chest. Plain heat gave the upper
  arm and the clavicle weight down to the waist (y = 1.10), and a shoulder
  raise pulled the flanks up into wings.
- leg on the torso: a torso vertex keeps the thigh's weight only up to
  LEG_REACH (10 cm) above the hip joint, fading out (smoothstep); the freed
  weight goes to the spine bones as above. Heat gave the belly 50 % thigh at
  the belt line (y = 1.04), and a hip flexion of 90 degrees pushed the skin
  and the trousers 4 to 5 cm through the belt (S3b).
- toes: part of each foot vertex's foot_<s> weight moves to toes_<s> by how
  far forward of the ball it is (none 2.5 cm behind the toe bone's head, all
  2.5 cm in front, smoothstep between).
Each vertex is then renormalized to sum 1, at most 4 influences.
"""
import argparse
import json
from collections import defaultdict

FINGERS = ["thumb", "index", "middle", "ring", "pinky"]
TOE_BLEND = 0.025
ARM_REACH = 0.10  # the arm and the clavicle blend into the torso over this distance
LEG_REACH = 0.10  # the thigh blends into the torso over this height above the hip joint
SKULL_BLEND = 0.03  # the neck fades out of the head part over this height above C1 (the ear canal)
ARM_CHAIN = ("upper", "forearm", "hand", "thumb", "index", "middle", "ring", "pinky")


def smoothstep(e0, e1, x):
    t = min(max((x - e0) / (e1 - e0), 0.0), 1.0)
    return t * t * (3 - 2 * t)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("bound")
    ap.add_argument("skeleton")
    ap.add_argument("out")
    args = ap.parse_args()
    mesh = json.load(open(args.bound))["mesh"]
    bones = {b["name"]: b for b in json.load(open(args.skeleton))["bones"]}
    pos = {v[0]: v[1:4] for v in mesh["vertices"]}
    parts = {p["name"]: set(p["vertices"]) for p in mesh["parts"]}
    weights = defaultdict(dict)
    for vid, infl in mesh["weights"]:
        for b, w in infl:
            weights[vid][b] = w

    side_of = {}
    for s in "lr":
        for p in (f"leg_{s}", f"arm_{s}", f"hand_{s}"):
            for v in parts[p]:
                side_of[v] = s
    finger_of = {}
    for s in "lr":
        for f in FINGERS:
            for v in parts[f"hand_{s}_{f}"]:
                finger_of[v] = (s, f)
    eyes = parts.get("eyeball_l", set()) | parts.get("eyeball_r", set())
    ears = parts.get("ear_l", set()) | parts.get("ear_r", set())
    skull = parts.get("head", set()) - eyes - ears
    c1_y = bones["head"]["position"][1]
    limbs = set().union(*[parts[p] for p in parts if p.startswith(("arm_", "hand_", "leg_"))])
    torso = parts["body"] - limbs - parts["head"] - eyes
    arm_root = {s: [pos[i] for i in sorted(parts[f"arm_{s}"])[:24]] for s in "lr"}
    armpit_y = {s: min(p[1] for p in arm_root[s]) for s in "lr"}
    hip_y = bones["thigh_l"]["position"][1]

    out = []
    changed = 0
    for vid, w in weights.items():
        new = dict(w)
        if vid in eyes or vid in ears:
            new = {"head": 1.0}
        elif vid in skull and new.get("neck", 0.0) > 0:
            t = smoothstep(c1_y, c1_y + SKULL_BLEND, pos[vid][1])
            new["head"] = new.get("head", 0.0) + new["neck"] * t
            new["neck"] *= 1 - t
        else:
            if vid in side_of:
                other = "_r" if side_of[vid] == "l" else "_l"
                new = {b: x for b, x in new.items() if not b.endswith(other)}
            if vid in finger_of:
                s, f = finger_of[vid]
                keep = {f"{f}_{k}_{s}" for k in (1, 2, 3)} | {f"hand_{s}"}
                new = {b: x for b, x in new.items() if b in keep}
            if vid in torso:
                for s in "lr":
                    d = min(sum((pos[vid][k] - p[k]) ** 2 for k in range(3)) ** 0.5 for p in arm_root[s])
                    keep_arm = 1 - smoothstep(0.0, ARM_REACH, d)
                    keep_clav = smoothstep(armpit_y[s] - ARM_REACH, armpit_y[s], pos[vid][1])
                    freed = 0.0
                    for b in list(new):
                        if b.endswith("_" + s) and b.split("_")[0] in ARM_CHAIN:
                            freed += new[b] * (1 - keep_arm)
                            new[b] *= keep_arm
                        elif b == f"clavicle_{s}":
                            freed += new[b] * (1 - keep_clav)
                            new[b] *= keep_clav
                    # The leg off the waist: thigh weight fades out from the hip
                    # joint up over LEG_REACH; the freed weight goes to the spine bones.
                    keep_leg = 1 - smoothstep(hip_y, hip_y + LEG_REACH, pos[vid][1])
                    if f"thigh_{s}" in new and keep_leg < 1:
                        freed += new[f"thigh_{s}"] * (1 - keep_leg)
                        new[f"thigh_{s}"] *= keep_leg
                        if new[f"thigh_{s}"] <= 1e-9:
                            del new[f"thigh_{s}"]
                    if freed > 0:
                        spine = {b: x for b, x in new.items() if b in ("chest", "spine", "pelvis", "neck")}
                        total = sum(spine.values())
                        if total > 0:
                            for b, x in spine.items():
                                new[b] += freed * x / total
                        else:
                            new["chest"] = new.get("chest", 0.0) + freed
            for s in "lr":
                foot = new.get(f"foot_{s}", 0.0)
                if foot > 0:
                    ball = bones[f"toes_{s}"]["position"][2]
                    t = smoothstep(ball - TOE_BLEND, ball + TOE_BLEND, pos[vid][2])
                    if t > 0:
                        new[f"foot_{s}"] = foot * (1 - t)
                        new[f"toes_{s}"] = new.get(f"toes_{s}", 0.0) + foot * t
            if not new:
                # Everything was another side's or finger's: fall back to the part's own hand or limb root.
                if vid in finger_of:
                    new = {f"hand_{finger_of[vid][0]}": 1.0}
                else:
                    new = {max(w, key=w.get): 1.0}
        new = dict(sorted(new.items(), key=lambda kv: -kv[1])[:4])
        total = sum(new.values())
        new = {b: x / total for b, x in new.items() if x / total > 1e-6}
        total = sum(new.values())
        new = {b: x / total for b, x in new.items()}
        if new.keys() != w.keys() or any(abs(new[b] - w[b]) > 1e-9 for b in new):
            changed += 1
            out.append({"command": "set_weights", "vertices": [vid], "weights": [{"bone": b, "weight": x} for b, x in new.items()]})
    # mesh_do takes at most 1024 commands a call: write OUT_0.json, OUT_1.json, ...
    stem = args.out[:-5] if args.out.endswith(".json") else args.out
    names = []
    for k in range(0, len(out), 1000):
        name = f"{stem}_{k // 1000}.json"
        json.dump(out[k:k + 1000], open(name, "w"))
        names.append(name)
    print(f"{changed} vertices changed -> {' '.join(names)}")


if __name__ == "__main__":
    main()
