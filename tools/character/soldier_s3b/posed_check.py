#!/usr/bin/env python3
"""Posed layer check of the bound, dressed soldier (stage S3b).

Usage (from the repository root):
  python3 -I tools/character/soldier_s3b/posed_check.py DOC.gmesh
      [--sets normal,extreme,clips,sweep] [--out genos-debug/soldier/s3b/posed]
      [--mesh-do target/release/examples/mesh_do] [--clips-only]

Each set runs `layer_check {summary: true}` on a copy of DOC with the worn
options (hides and slot shapes such as ear_tuck apply):
- normal:  the range-of-motion poses a soldier plays (shoulder raise to
           horizontal, elbow 120, forearm twist 90, fist, hip flexion 90,
           crouch, wrist flexion 60 and extension 50, head nod and turn,
           spine flexion and extension as in aiming down and up);
- extreme: arms overhead (127 degrees from the side), elbow 140, deep squat
           (hip 120, knee 140), wrist flexion 80 and extension 70;
- clips:   every key of the test clip sets (assets/test/anims/*.clips);
- sweep:   the one-bone stress poses (each bone 30 degrees about each axis);
- surface: weight tears (edge stretch and turned-over faces on garments and
           kit) and exposed hidden regions (surface_check.py) in the normal
           poses, the aim clips (assets/test/anims/test_humanoid_aim.clips)
           and the extreme poses. The gate is 0 in normal and aim.
Every pose keys the left side and mirrors it to the right.

Prints per set the failing pairs (inner, outer, worst pose, vertices, depth)
and writes OUT/<set>.json. --clips-only writes OUT/pose_clips.json (the
set_clip commands of the normal and extreme poses) and exits; the corrective
and render scripts read it.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_s3a"))
from fit_skeleton import euler_matrix  # noqa: E402
from pose_check import axis_angle, poses as s3a_poses, tracks, unit  # noqa: E402

sys.path.insert(0, HERE)
import surface_check  # noqa: E402

CLIP_SETS = ["aim", "combat", "directional", "hands", "locomotion", "pistol", "rifle"]


def pose_table(bones):
    P = lambda n: np.array(bones[n]["position"])  # noqa: E731
    base = s3a_poses(bones)
    u = unit(P("forearm_l") - P("upper_arm_l"))
    f = unit(P("hand_l") - P("forearm_l"))
    elbow_axis = unit(np.cross(u, f))
    drop = np.degrees(np.arcsin(-u[1] / np.linalg.norm(u[:2])))
    hand = P("hand_l")
    a = unit(P("middle_1_l") - hand)
    b = P("index_1_l") - P("pinky_1_l")
    b = unit(b - a * (b @ a))
    n = np.cross(a, b)
    palmar = n if n @ np.array([-1.0, 0, 0]) > 0 else -n
    # Wrist flexion turns the fingers toward the palm.
    flex = 1.0 if (axis_angle(b, 30) @ a) @ palmar > a @ palmar else -1.0

    def wrist(deg):
        return {"hand_l": axis_angle(b, flex * deg)}

    def raise_arm(total):
        return {"clavicle_l": axis_angle([0, 0, 1], total / 3), "upper_arm_l": axis_angle([0, 0, 1], total * 2 / 3)}

    normal = {
        "pose_shoulder_raise": base["pose_shoulder_raise"],
        "pose_elbow_120": base["pose_elbow_120"],
        "pose_forearm_twist_90": base["pose_forearm_twist_90"],
        "pose_fist": base["pose_fist"],
        "pose_hip_flexion_90": {"thigh_l": euler_matrix((-90, 0, 0))},
        "pose_crouch": {"spine": axis_angle([1, 0, 0], 10), "thigh_l": euler_matrix((-90, 0, 8)), "shin_l": axis_angle([1, 0, 0], 100), "foot_l": axis_angle([1, 0, 0], -10)},
        "pose_wrist_flex_60": wrist(60),
        "pose_wrist_extend_50": wrist(-50),
        "pose_head_nod_30": {"neck": axis_angle([1, 0, 0], 15), "head": axis_angle([1, 0, 0], 15)},
        "pose_head_turn_60": {"neck": axis_angle([0, 1, 0], 30), "head": axis_angle([0, 1, 0], 30)},
        # Aiming down and up (the test aim clips: spine 22 and chest 32 degrees forward; chest 24 back).
        "pose_spine_flex": {"spine": axis_angle([1, 0, 0], 22), "chest": axis_angle([1, 0, 0], 30)},
        "pose_spine_extend": {"spine": axis_angle([1, 0, 0], -8), "chest": axis_angle([1, 0, 0], -24)},
    }
    extreme = {
        "pose_arms_overhead": raise_arm(drop + 37),
        "pose_elbow_140": {"forearm_l": axis_angle(elbow_axis, 130)},
        "pose_deep_squat": base["pose_deep_squat"],
        "pose_wrist_flex_80": wrist(80),
        "pose_wrist_extend_70": wrist(-70),
    }
    return normal, extreme


def clip_commands(table):
    return [{"command": "set_clip", "name": name, "duration": 0, "tracks": tracks(rot)} for name, rot in table.items()]


def registry_ref(path):
    for line in open("asset-registry.jsonl"):
        row = json.loads(line)
        if row.get("path") == path:
            return {"path": path, "key": row["key"]}
    sys.exit(f"{path} is not in asset-registry.jsonl")


def run_set(args, name, cmds):
    work = os.path.join(args.out, f"check_{name}.gmesh")
    shutil.copyfile(args.doc, work)
    path = os.path.join(args.out, f"check_{name}_commands.json")
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([args.mesh_do, work, path, "--no-save", "--full"], capture_output=True, text=True)
    os.remove(work)
    if r.returncode != 0:
        print(r.stderr[-2000:])
        sys.exit(2)
    reply = json.loads(r.stdout[: r.stdout.rindex("}") + 1])
    check = [x for x in reply["replies"] if isinstance(x, dict) and "failing" in x][-1]
    json.dump(check, open(os.path.join(args.out, f"{name}.json"), "w"), indent=1)
    print(f"{name}: {check['failing']} of {check['checked']} pairs fail over {check['poses']} poses (clip sets {check['clip_sets']}; problems {len(check['problems'])})")
    for p in check["pairs"]:
        w = p.get("worst") or {}
        print(f"   {p['inner']:>16s} under {p['outer']:<16s} rest {p['rest']:3d}  worst {p['worst_frame']}: {w.get('vertices')} v, {1000 * (w.get('max_depth') or 0):.1f} mm")
    return check


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--sets", default="normal,extreme,clips,sweep,surface")
    ap.add_argument("--out", default="genos-debug/soldier/s3b/posed")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    ap.add_argument("--clips-only", action="store_true")
    ap.add_argument("--list", type=int, default=3, help="surface: tear patches listed per pose (default %(default)s)")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    bones = {b["name"]: b for b in json.load(open(args.skeleton))["bones"]}
    normal, extreme = pose_table(bones)
    if args.clips_only:
        json.dump({"normal": clip_commands(normal), "extreme": clip_commands(extreme)}, open(os.path.join(args.out, "pose_clips.json"), "w"))
        print(f"{len(normal)} normal and {len(extreme)} extreme pose clips -> {args.out}/pose_clips.json")
        return
    summary = {}
    for s in args.sets.split(","):
        if s == "normal":
            cmds = clip_commands(normal) + [{"command": "layer_check", "poses": "clips", "summary": True}]
        elif s == "extreme":
            cmds = clip_commands(extreme) + [{"command": "layer_check", "poses": "clips", "summary": True}]
        elif s == "clips":
            refs = [registry_ref(f"assets/test/anims/test_humanoid_{c}.clips") for c in CLIP_SETS]
            cmds = [{"command": "set_clip_sets", "clip_sets": refs}, {"command": "layer_check", "poses": "clips", "summary": True}]
        elif s == "sweep":
            cmds = [{"command": "layer_check", "poses": "all", "summary": True}]
        elif s == "surface":
            aim = json.load(open("assets/test/anims/test_humanoid_aim.clips"))["clips"]
            groups = {"normal": clip_commands(normal), "aim": [dict(c, command="set_clip") for c in aim], "extreme": clip_commands(extreme)}
            totals = surface_check.run(args, groups)
            for g, (t, e) in totals.items():
                print(f"surface {g}: {t} tear faults, {e} exposed hidden faces")
            summary[s] = sum(t + e for g, (t, e) in totals.items() if g != "extreme")
            continue
        elif s == "rest":
            cmds = [{"command": "layer_check", "poses": "rest", "summary": True}]
        else:
            sys.exit(f"unknown set {s}")
        summary[s] = run_set(args, s, cmds)["failing"]
    print("summary: " + ", ".join(f"{k} {v}" for k, v in summary.items()))


if __name__ == "__main__":
    main()
