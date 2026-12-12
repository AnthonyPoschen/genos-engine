#!/usr/bin/env python3
"""Posed layer check of the bound, dressed soldier (stage S3b).

Usage (from the repository root):
  python3 -I tools/character/soldier_s3b/posed_check.py DOC.gmesh
      [--sets rest,normal,production,extreme,sweep,surface] [--production BAKED.clips]
      [--out genos-debug/soldier/s3b/posed]
      [--mesh-do target/release/examples/mesh_do] [--clips-only]

Each set runs `layer_check {summary: true}` on a copy of DOC with the worn
options (hides and slot shapes such as ear_tuck apply):
- normal:  the range-of-motion poses a soldier plays (shoulder raise to
           horizontal, elbow 120, forearm twist 90, fist, hip flexion 90,
           crouch, wrist flexion 60 and extension 50, head nod and turn);
- extreme: arms overhead (127 degrees from the side), elbow 140, deep squat
           (hip 120, knee 140), wrist flexion 80 and extension 70, and the
           old test aim torso fold (spine 22 + chest 30 forward, 32 back);
- production: sampled keys of the production animator's baked clips
           (carry walk, run and crouch, the aim grid, fire, reload, pistol
           carry and reload; --production, PRODUCTION below);
- clips:   every key of the test clip sets (assets/test/anims/*.clips; old,
           not in the default sets);
- sweep:   the one-bone stress poses (each bone 30 degrees about each axis);
- surface: weight tears (edge stretch and turned-over faces on garments and
           kit, in patches of at least 2 cm2 or 3 elements; smaller patches
           are info) and exposed hidden regions (surface_check.py) in the
           normal, production and extreme poses. The gate is 0 in normal and
           production.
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
    }
    extreme = {
        "pose_arms_overhead": raise_arm(drop + 37),
        "pose_elbow_140": {"forearm_l": axis_angle(elbow_axis, 130)},
        "pose_deep_squat": base["pose_deep_squat"],
        "pose_wrist_flex_80": wrist(80),
        "pose_wrist_extend_70": wrist(-70),
        # The old test aim clips' torso fold (spine 22 and chest 30 degrees
        # forward, 52 in all; 32 back). The production aim grid bends the hips
        # and keeps the chest within 35 degrees, so these are limits now.
        "pose_spine_flex": {"spine": axis_angle([1, 0, 0], 22), "chest": axis_angle([1, 0, 0], 30)},
        "pose_spine_extend": {"spine": axis_angle([1, 0, 0], -8), "chest": axis_angle([1, 0, 0], -24)},
    }
    return normal, extreme


# Production poses: keys of the clips the production animator bakes
# (assets/anims/humanoid.anim with the humanoid_* clip sets;
# `tools/character/soldier_a1/scene_tests.sh --anim assets/anims/humanoid.anim
# -- a_production_animator_bakes_the_render_clips` writes them).
# Clip -> number of evenly spaced keys taken (0: every key).
PRODUCTION = {
    "carry_walk": 10, "carry_run": 7, "carry_crouch_walk": 9, "carry_crouch_idle": 1,
    "idle_to_aim": 1, "aim_grid": 0, "fire": 10, "reload": 15,
    "pistol_carry_walk": 5, "pistol_reload": 8,
}


def production_commands(path):
    """set_clip commands, one static pose per sampled key of the baked clips."""
    out = []
    for clip in json.load(open(path))["clips"]:
        want = PRODUCTION.get(clip["name"])
        if want is None:
            continue
        n = len(clip["tracks"][0]["keys"])
        rows = range(n) if want == 0 else sorted({round((n - 1) * (i + 1) / want) for i in range(want)})
        for i in rows:
            tracks = [{"bone": t["bone"], "keys": [dict(t["keys"][i], time=0.0)]} for t in clip["tracks"]]
            out.append({"command": "set_clip", "name": f"{clip['name']}@{i:03d}", "duration": 0, "tracks": tracks})
    return out


def clip_commands(table):
    """The poses as static clips; on the split skeleton (skeleton round 2) a
    `spine` or `neck` turn is split into its two bones by the share rule."""
    sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
    from rig import Skeleton  # noqa: PLC0415
    sk = Skeleton(os.path.join(HERE, "..", "..", "..", "assets", "rigs", "humanoid.skeleton"))
    out = []
    for name, rot in table.items():
        rot = dict(rot)
        for one in [b for b in rot if b in sk.virtual]:
            r1, r2 = sk.split(one, rot.pop(one))
            rot[sk.virtual[one]["bones"][0]], rot[sk.virtual[one]["bones"][1]] = r1, r2
        out.append({"command": "set_clip", "name": name, "duration": 0, "tracks": tracks(rot)})
    return out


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
    ap.add_argument("--sets", default="rest,normal,production,extreme,sweep,surface")
    ap.add_argument("--production", default="genos-debug/soldier/a3/baked/humanoid_baked.clips", help="the baked production clips (default %(default)s)")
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
        table = {"normal": clip_commands(normal), "extreme": clip_commands(extreme)}
        if os.path.exists(args.production):
            table["production"] = production_commands(args.production)
        json.dump(table, open(os.path.join(args.out, "pose_clips.json"), "w"))
        print(f"{len(normal)} normal, {len(extreme)} extreme and {len(table.get('production', []))} production pose clips -> {args.out}/pose_clips.json")
        return
    summary = {}
    for s in args.sets.split(","):
        if s == "normal":
            cmds = clip_commands(normal) + [{"command": "layer_check", "poses": "clips", "summary": True}]
        elif s == "extreme":
            cmds = clip_commands(extreme) + [{"command": "layer_check", "poses": "clips", "summary": True}]
        elif s == "production":
            cmds = production_commands(args.production) + [{"command": "layer_check", "poses": "clips", "summary": True}]
        elif s == "clips":
            refs = [registry_ref(f"assets/test/anims/test_humanoid_{c}.clips") for c in CLIP_SETS]
            cmds = [{"command": "set_clip_sets", "clip_sets": refs}, {"command": "layer_check", "poses": "clips", "summary": True}]
        elif s == "sweep":
            cmds = [{"command": "layer_check", "poses": "all", "summary": True}]
        elif s == "surface":
            groups = {"normal": clip_commands(normal), "production": production_commands(args.production), "extreme": clip_commands(extreme)}
            totals = surface_check.run(args, groups)
            for g, (t, e, small) in totals.items():
                print(f"surface {g}: {t} tear patches (>= 2 cm2 or >= 3 elements), {e} exposed hidden faces; info: {small} small patches")
            summary[s] = sum(t + e for g, (t, e, _) in totals.items() if g != "extreme")
            continue
        elif s == "rest":
            cmds = [{"command": "layer_check", "poses": "rest", "summary": True}]
        else:
            sys.exit(f"unknown set {s}")
        summary[s] = run_set(args, s, cmds)["failing"]
    print("summary: " + ", ".join(f"{k} {v}" for k, v in summary.items()))


if __name__ == "__main__":
    main()
