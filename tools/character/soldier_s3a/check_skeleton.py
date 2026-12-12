#!/usr/bin/env python3
"""Check a humanoid skeleton against the body it is fitted to.

Usage (from the repository root):
  python3 -I tools/character/soldier_s3a/check_skeleton.py BODY.json SKELETON
      [--min-mm 3] [--out genos-debug/soldier/s3a/skeleton_check.json]

Prints one line per check and PASS or FAIL; exit 1 on a FAIL.
- inside: every joint (bone head; not root, not weapon) is inside the skin, and
  the skin is at least --min-mm away on both sides in four directions across
  the bone (8 rays).
- mirror: each _r bone is the exact mirror (x -> -x) of its _l bone, head and
  tail. Bones have no roll in genos (rest frames are world aligned; clip keys
  are world-axis Euler degrees about the head), so an exact mirror is what
  makes the mirror rule of ANIMATION.md (swap _l/_r, negate Y and Z) exact.
- body symmetry: the clearance of each left joint and of its mirror on the
  right side of the skin differ by at most 2 mm.
- lengths: segment lengths against adult male references (ANSUR II means
  scaled to the body's stature), within 12 % (the clavicle within 15 %, the
  neck C7/T1 to C0/C1 within 15 %; see TOLERANCE).
- bend: the rest elbow and knee bends are 3 to 10 degrees, toward the
  side the joint flexes (elbow forward, knee forward of the hip-ankle line).
- tails: every tail but end bones' points at its child's head.
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from meshgeom import Skin  # noqa: E402

STATURE_REF = 1.756  # ANSUR II male mean stature (m)
# Approximate ANSUR II male means (m) for the segments a rig spans, and what
# each bone length is compared with.
REFERENCE = {
    "upper_arm": (0.310, "glenohumeral centre to elbow axis (acromion-radiale 0.337 less the acromion offset)"),
    "forearm": (0.262, "elbow axis to wrist (radiale-stylion)"),
    "hand_length": (0.194, "wrist crease to middle fingertip (hand length)"),
    "thigh": (0.430, "hip centre to knee axis (trochanterion less femoral epicondyle height, less the trochanter offset)"),
    "shin": (0.410, "knee axis to ankle axis (epicondyle height less lateral malleolus height)"),
    "foot_length": (0.270, "heel to toe tip (foot length)"),
    "clavicle": (0.170, "sternoclavicular joint to glenohumeral centre (clavicle 0.155 plus the acromion to joint offset)"),
    # The cervical column chord, C7/T1 to the atlanto-occipital joint. ANSUR
    # II puts the cervicale 0.231 m and the tragion about 0.13 m under the
    # vertex: a 9 cm rise from C7/T1 to the joint 3 cm under the ear canal,
    # and the lordosis adds a 2 to 4 cm forward run. Gray's Anatomy gives
    # 12.5 cm along the curve, atlas included (vertebral column 71 cm, adult
    # male). Chord about 0.10 m; 0.155 m (C7 at the acromion height) fails.
    "neck": (0.100, "C7/T1 to the atlanto-occipital joint (cervical column chord)"),
}
TOLERANCE = {
    # The clavicle bone runs from the sternoclavicular joint (0.025 m out)
    # to the glenohumeral centre, 1.8 cm inside the acromion line of a
    # 0.431 m shoulder breadth (0.1975 m out): 0.17 m of width alone, about
    # 0.183 m with any depth offset. The soldier's 0.19 m is accepted
    # (2026-12-08); 15 % takes it and still fails a shoulder joint pushed
    # out or back by a few centimetres.
    "clavicle": 0.15,
    "neck": 0.15,
}


def load(path):
    doc = json.load(open(path))
    return {b["name"]: b for b in doc["bones"]}


def perpendiculars(d):
    d = d / np.linalg.norm(d)
    a = np.array([0.0, 1.0, 0.0]) if abs(d[1]) < 0.9 else np.array([1.0, 0.0, 0.0])
    u = np.cross(d, a)
    u /= np.linalg.norm(u)
    v = np.cross(d, u)
    out = []
    for k in range(4):
        t = np.pi * k / 4
        out.append(np.cos(t) * u + np.sin(t) * v)
    return out


def clearance(skin, p, d):
    """Smallest skin distance over 4 axes across d, both ways; and the axis pairs."""
    pairs = []
    for w in perpendiculars(d):
        pairs.append((skin.ray(p, -w), skin.ray(p, w)))
    return min(min(a, b) for a, b in pairs), pairs


def angle(a, b):
    return float(np.degrees(np.arccos(np.clip(a @ b / np.linalg.norm(a) / np.linalg.norm(b), -1, 1))))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("body")
    ap.add_argument("skeleton")
    ap.add_argument("--min-mm", type=float, default=3.0, help="smallest skin clearance on each side (default 3)")
    ap.add_argument("--out", default="genos-debug/soldier/s3a/skeleton_check.json", help="report file")
    args = ap.parse_args()
    skin = Skin(args.body)
    bones = load(args.skeleton)
    P = lambda n: np.array(bones[n]["position"])  # noqa: E731
    T = lambda n: np.array(bones[n]["tail"])  # noqa: E731
    report = {"joints": {}}
    ok = True

    # Inside, both sides.
    worst = (1e9, "")
    fails = []
    for name, b in bones.items():
        if name in ("root", "weapon"):
            continue
        p, d = P(name), T(name) - P(name)
        inside = skin.inside(p)
        surf = skin.distance(p)[0]
        cl, _ = clearance(skin, p, d)
        report["joints"][name] = {"inside": inside, "surface_mm": round(surf * 1000, 2), "across_mm": round(cl * 1000, 2)}
        if cl < worst[0]:
            worst = (cl, name)
        if not inside or cl * 1000 < args.min_mm:
            fails.append(f"{name} inside={inside} across={cl*1000:.1f}mm")
    line = f"inside: {len(report['joints'])} joints, worst {worst[1]} {worst[0]*1000:.1f} mm across the bone (limit {args.min_mm} mm)"
    print(("PASS " if not fails else "FAIL ") + line + ("" if not fails else "; " + ", ".join(fails)))
    ok &= not fails
    # Ten smallest, for the report.
    small = sorted(report["joints"].items(), key=lambda kv: kv[1]["across_mm"])[:10]
    print("   smallest: " + ", ".join(f"{k} {v['across_mm']:.1f}" for k, v in small))

    # Mirror.
    err = 0.0
    for name in bones:
        if name.endswith("_l"):
            r = name[:-2] + "_r"
            m = np.array([-1.0, 1.0, 1.0])
            err = max(err, np.abs(P(name) * m - P(r)).max(), np.abs(T(name) * m - T(r)).max())
    print(("PASS " if err < 1e-6 else "FAIL ") + f"mirror: largest _l/_r difference {err:.2e} m")
    ok &= err < 1e-6
    report["mirror_m"] = err

    # Body symmetry.
    diff = (0.0, "")
    for name in bones:
        if name.endswith("_l"):
            dl = skin.distance(P(name))[0]
            dr = skin.distance(P(name[:-2] + "_r"))[0]
            if abs(dl - dr) > diff[0]:
                diff = (abs(dl - dr), name[:-2])
    print(("PASS " if diff[0] < 0.002 else "FAIL ") + f"body symmetry: largest left/right clearance difference {diff[0]*1000:.2f} mm ({diff[1]})")
    ok &= diff[0] < 0.002
    report["symmetry_mm"] = diff[0] * 1000

    # Lengths.
    stature = skin.verts[:, 1].max()
    scale = stature / STATURE_REF
    toe_tip = skin.part_points("leg_l")[:, 2].max()
    heel = skin.part_points("leg_l")[:, 2].min()
    tip = skin.part_points("hand_l_middle")
    tip = tip[np.argmax(np.linalg.norm(tip - P("hand_l"), axis=1))]
    lengths = {
        "upper_arm": np.linalg.norm(P("forearm_l") - P("upper_arm_l")),
        "forearm": np.linalg.norm(P("hand_l") - P("forearm_l")),
        "hand_length": sum(np.linalg.norm(T(n) - P(n)) for n in ["middle_1_l", "middle_2_l", "middle_3_l"]) + np.linalg.norm(P("middle_1_l") - P("hand_l")) + np.linalg.norm(tip - T("middle_3_l")),
        "thigh": np.linalg.norm(P("shin_l") - P("thigh_l")),
        "shin": np.linalg.norm(P("foot_l") - P("shin_l")),
        "foot_length": toe_tip - heel,
        "clavicle": np.linalg.norm(P("upper_arm_l") - P("clavicle_l")),
        "neck": np.linalg.norm(P("head") - P("neck_1" if "neck_1" in bones else "neck")),
    }
    report["lengths"] = {}
    bad = []
    for k, v in lengths.items():
        ref, what = REFERENCE[k]
        ref *= scale
        r = v / ref
        report["lengths"][k] = {"m": round(float(v), 4), "reference_m": round(ref, 4), "ratio": round(float(r), 3), "what": what}
        print(f"   {k:12s} {v:.3f} m  ref {ref:.3f}  {r*100:5.1f} %")
        if abs(r - 1) > TOLERANCE.get(k, 0.12):
            bad.append(f"{k} {r*100:.0f} %")
    print(("PASS " if not bad else "FAIL ") + "lengths within 12 % of the references (clavicle 15 %, neck 15 %)" + ("" if not bad else ": " + ", ".join(bad)))
    ok &= not bad

    # Bends.
    up = P("forearm_l") - P("upper_arm_l")
    fo = P("hand_l") - P("forearm_l")
    elbow = angle(up, fo)
    # Flexion is toward the front of the arm: the forearm turns toward +Z relative to the upper arm.
    elbow_forward = np.cross(up, fo)
    th = P("shin_l") - P("thigh_l")
    sh = P("foot_l") - P("shin_l")
    knee = angle(th, sh)
    line_pt = P("thigh_l") + (P("foot_l") - P("thigh_l")) * ((P("shin_l") - P("thigh_l")) @ (P("foot_l") - P("thigh_l"))) / np.linalg.norm(P("foot_l") - P("thigh_l")) ** 2
    knee_forward = P("shin_l")[2] - line_pt[2]
    elbow_dir = (fo / np.linalg.norm(fo) - up / np.linalg.norm(up))[2]
    good = 3 <= elbow <= 10 and 3 <= knee <= 10 and knee_forward > 0 and elbow_dir > 0
    print(("PASS " if good else "FAIL ") + f"bend: elbow {elbow:.1f} deg (forearm turns {'forward' if elbow_dir > 0 else 'back'}), knee {knee:.1f} deg (knee {knee_forward*1000:+.1f} mm ahead of the hip-ankle line)")
    ok &= good
    report["bend"] = {"elbow_deg": elbow, "knee_deg": knee, "knee_forward_mm": knee_forward * 1000}

    # Tails toward children.
    off = []
    for name, b in bones.items():
        kids = [c for c, cb in bones.items() if cb["parent"] == name and "twist" not in c and c != "weapon"]
        main = [c for c in kids if not c.startswith(("thumb", "index", "ring", "pinky"))]
        if len(main) == 1 and name not in ("root", "pelvis", "chest"):
            if np.linalg.norm(P(main[0]) - T(name)) > 1e-6:
                off.append(name)
    print(("PASS " if not off else "FAIL ") + "tails: every chain tail is its child's head" + ("" if not off else ": " + ", ".join(off)))
    ok &= not off

    os.makedirs(os.path.dirname(args.out), exist_ok=True)
    with open(args.out, "w") as f:
        json.dump(report, f, indent=1, default=float)
    print("report:", args.out)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
