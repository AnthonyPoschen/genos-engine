#!/usr/bin/env python3
"""Pose a bound soldier body at the S3 extreme poses and measure what dual
quaternion skinning keeps: joint volume and cross-sections.

Usage (from the repository root):
  python3 -I tools/character/soldier_s3a/pose_check.py BOUND.gmesh SKELETON
      [--mesh-do target/release/examples/mesh_do] [--out genos-debug/soldier/s3a/poses]
      [--limit 0.05] [--no-renders]

It adds the pose clips (pose_shoulder_raise, pose_elbow_120, pose_forearm_twist_90,
pose_deep_squat, pose_fist) to a copy of the document, samples each, renders
it (front, side and a close-up, with the bones), and prints PASS or FAIL per
measure (exit 1 on a FAIL). Every pose keys the left side and mirrors it to
the right (swap _l and _r, negate the Y and Z Euler angles), so the left and
right numbers also test the mirror rule.

Measures (the old P3 gates): for each joint, the closed volume of a band of
skin rings around it (lathe rings of the arm and leg, the knuckle rings of
each finger), posed over rest, and the area of each ring in the band, posed
over rest. A loss over --limit (default 5 %) fails.
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
from collections import defaultdict

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__))))
from fit_skeleton import euler_matrix, matrix_euler  # noqa: E402

FINGERS = ["thumb", "index", "middle", "ring", "pinky"]


def axis_angle(axis, deg):
    a = np.asarray(axis, float)
    a /= np.linalg.norm(a)
    t = np.radians(deg)
    k = np.array([[0, -a[2], a[1]], [a[2], 0, -a[0]], [-a[1], a[0], 0]])
    return np.eye(3) + np.sin(t) * k + (1 - np.cos(t)) * k @ k


def unit(v):
    v = np.asarray(v, float)
    return v / np.linalg.norm(v)


def poses(bones):
    P = lambda n: np.array(bones[n]["position"])  # noqa: E731
    out = {}
    u = unit(P("forearm_l") - P("upper_arm_l"))
    f = unit(P("hand_l") - P("forearm_l"))
    elbow_axis = unit(np.cross(u, f))
    # Shoulder raise 90: the arm out to the side at 90 degrees from the body
    # (horizontal), from the A-pose's 54 degrees below horizontal: a third by
    # the clavicle (scapular rhythm), the rest by the upper arm.
    drop = np.degrees(np.arcsin(-u[1] / np.linalg.norm(u[:2])))
    out["pose_shoulder_raise"] = {"clavicle_l": axis_angle([0, 0, 1], drop / 3), "upper_arm_l": axis_angle([0, 0, 1], drop * 2 / 3)}
    out["pose_elbow_120"] = {"forearm_l": axis_angle(elbow_axis, 120)}
    out["pose_forearm_twist_90"] = {"hand_l": axis_angle(f, 90), "forearm_twist_l": axis_angle(f, 45)}
    out["pose_deep_squat"] = {
        "spine": axis_angle([1, 0, 0], 15),
        "chest": axis_angle([1, 0, 0], 10),
        "thigh_l": euler_matrix((-120, 0, 12)),
        "shin_l": axis_angle([1, 0, 0], 140),
        "foot_l": axis_angle([1, 0, 0], -20),
    }
    # Fist: curl each finger about the axis across the knuckles; thumb about
    # the axis across its own length and the palm normal.
    hand = P("hand_l")
    a = unit(P("middle_1_l") - hand)
    b = P("index_1_l") - P("pinky_1_l")
    b = unit(b - a * (b @ a))
    n = np.cross(a, b)
    palmar = n if n @ np.array([-1.0, 0, 0]) > 0 else -n  # the left palm faces the body (-X)
    fist = {}
    T = lambda n: np.array(bones[n]["tail"])  # noqa: E731
    bend = lambda u, v: np.degrees(np.arccos(np.clip(u @ v / np.linalg.norm(u) / np.linalg.norm(v), -1, 1)))  # noqa: E731
    for finger in ["index", "middle", "ring", "pinky"]:
        root, tip = P(f"{finger}_1_l"), T(f"{finger}_3_l")
        sign = 1.0 if (axis_angle(b, 30) @ (tip - root)) @ palmar > (tip - root) @ palmar else -1.0
        # Fist flexion from straight: MCP 85, PIP 100, DIP 65 degrees, less the rest curl.
        segs = [P(f"{finger}_1_l") - hand] + [T(f"{finger}_{k}_l") - P(f"{finger}_{k}_l") for k in (1, 2, 3)]
        for k, target in enumerate((85, 100, 65), start=1):
            fist[f"{finger}_{k}_l"] = axis_angle(b, sign * max(target - bend(segs[k - 1], segs[k]), 0.0))
    t = unit(P("thumb_2_l") - P("thumb_1_l"))
    ax = unit(np.cross(t, palmar))
    tip = np.array(bones["thumb_3_l"]["tail"])
    target = P("ring_1_l")
    sign = 1.0 if np.linalg.norm(P("thumb_2_l") + axis_angle(ax, 30) @ (tip - P("thumb_2_l")) - target) < np.linalg.norm(tip - target) else -1.0
    for k, ang in enumerate((25, 40, 45), start=1):
        fist[f"thumb_{k}_l"] = axis_angle(ax, sign * ang)
    out["pose_fist"] = fist
    return out


def tracks(rotations):
    """Left-side rotations to clip tracks, mirrored to the right side."""
    out = []
    for bone, r in rotations.items():
        e = [float(x) for x in matrix_euler(r)]
        assert np.allclose(euler_matrix(e), r, atol=1e-9)
        out.append({"bone": bone, "keys": [{"time": 0, "rotation": [round(x, 5) for x in e]}]})
        if bone.endswith("_l"):
            out.append({"bone": bone[:-2] + "_r", "keys": [{"time": 0, "rotation": [round(e[0], 5), round(-e[1], 5), round(-e[2], 5)]}]})
    return out


# Joint bands: (label, kind, part, ring range, the rings whose areas are checked).
BANDS = {
    "pose_shoulder_raise": [("shoulder", "lathe", "arm", (0, 7), (1, 2, 3, 4))],
    "pose_elbow_120": [("elbow", "lathe", "arm", (3, 13), (5, 6, 10, 11))],
    "pose_forearm_twist_90": [("forearm", "lathe", "arm", (9, 18), (12, 13, 14, 15, 16, 17))],
    "pose_deep_squat": [("knee", "lathe", "leg", (6, 16), (7, 8, 14, 15)), ("thigh", "lathe", "leg", (14, 20), (16, 17, 18))],
    # Rings beside each knuckle: MCP at ring 1, PIP 12, DIP 18 (thumb MCP 6, IP 14).
    "pose_fist": [("thumb", "finger", "thumb", (0, 21), (4, 5, 7, 8, 13, 15))]
    + [(f, "finger", f, (0, 25), (2, 3, 10, 11, 13, 14, 17, 19)) for f in FINGERS[1:]],
}


def rings_of(mesh, parts, kind, part, side):
    if kind == "lathe":
        ids = sorted(parts[f"{part}_{side}"])
        if part == "leg":
            ids = ids[:504]
        return [ids[k:k + 24] for k in range(0, len(ids), 24)]
    ids = parts[f"hand_{side}_{part}"]
    adj = defaultdict(set)
    for _, f in mesh["faces"]:
        for k in range(len(f)):
            adj[f[k]].add(f[(k + 1) % len(f)])
            adj[f[(k + 1) % len(f)]].add(f[k])
    root = [v for v in ids if any(n not in ids for n in adj[v])]
    level = {v: 0 for v in root}
    frontier = list(root)
    while frontier:
        nxt = []
        for v in frontier:
            for n in adj[v]:
                if n in ids and n not in level:
                    level[n] = level[v] + 1
                    nxt.append(n)
        frontier = nxt
    rings = defaultdict(list)
    for v, k in level.items():
        rings[k].append(v)
    return [rings[k] for k in sorted(rings)]


def band_volume(faces, verts, keep):
    tri = []
    edges = defaultdict(int)
    for f in faces:
        if all(v in keep for v in f):
            # Both diagonals of a quad at half weight: the volume then does
            # not depend on the corner a face starts at, so a mirrored face
            # measures the same.
            starts = range(len(f)) if len(f) == 4 else [0]
            for s0 in starts:
                g = f[s0:] + f[:s0]
                for k in range(1, len(g) - 1):
                    tri.append((g[0], g[k], g[k + 1], 1.0 / len(starts)))
            for k in range(len(f)):
                edges[(f[k], f[(k + 1) % len(f)])] += 1
    boundary = [(a, b) for (a, b) in edges if (b, a) not in edges]
    # Close each boundary loop with a fan from its centroid.
    loops = defaultdict(list)
    nxt = {a: b for a, b in boundary}
    seen = set()
    vol = 0.0
    for a0, _ in boundary:
        if a0 in seen:
            continue
        loop = []
        a = a0
        while a not in seen:
            seen.add(a)
            loop.append(a)
            a = nxt[a]
        c = np.mean([verts[v] for v in loop], axis=0)
        for i in range(len(loop)):
            u, w = loop[i], loop[(i + 1) % len(loop)]
            vol += np.dot(c, np.cross(verts[w], verts[u])) / 6
    for a, b, c, w in tri:
        vol += w * np.dot(verts[a], np.cross(verts[b], verts[c])) / 6
    return abs(vol)


def ring_area(faces, verts, ring, nxt_ring):
    rs, ns = set(ring), set(nxt_ring)
    s = np.zeros(3)
    for f in faces:
        if all(v in rs or v in ns for v in f) and any(v in ns for v in f):
            for k in range(len(f)):
                u, w = f[k], f[(k + 1) % len(f)]
                if u in rs and w in rs:
                    s += np.cross(verts[u], verts[w])
    return 0.5 * np.linalg.norm(s)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("skeleton")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--out", default="genos-debug/soldier/s3a/poses")
    ap.add_argument("--limit", type=float, default=0.05)
    ap.add_argument("--no-renders", action="store_true")
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    bones = {b["name"]: b for b in json.load(open(args.skeleton))["bones"]}
    work = os.path.join(args.out, "posed.gmesh")
    shutil.copyfile(args.doc, work)
    plan = poses(bones)
    cmds = [{"command": "set_clip", "name": name, "duration": 0, "tracks": tracks(rot)} for name, rot in plan.items()]
    cmds.append({"command": "save", "path": os.path.join(args.out, "posed.json")})
    for name in plan:
        cmds.append({"command": "sample_clip", "name": name, "time": 0})
    cmd_path = os.path.join(args.out, "pose_commands.json")
    json.dump(cmds, open(cmd_path, "w"))
    run = subprocess.run([args.mesh_do, work, cmd_path, "--full"], capture_output=True, text=True)
    if run.returncode != 0:
        print(run.stderr)
        sys.exit(2)
    reply = json.loads(run.stdout[: run.stdout.rindex("}") + 1])["replies"]
    # Views centred on a posed bone's head (or the midpoint of two), so a
    # close-up follows the joint into the pose.
    views = {
        "pose_shoulder_raise": [("front", 0, ["chest"], 0.75), ("armpit", 0, ["upper_arm_l"], 0.2), ("back", 180, ["upper_arm_l"], 0.2)],
        "pose_elbow_120": [("front", 0, ["chest"], 0.75), ("elbow_side", 90, ["forearm_l"], 0.16), ("elbow_top", -1, ["forearm_l"], 0.16)],
        "pose_forearm_twist_90": [("front", 0, ["chest"], 0.75), ("forearm", 90, ["forearm_twist_l"], 0.16), ("forearm_front", 0, ["forearm_twist_l"], 0.16)],
        "pose_deep_squat": [("front", 0, ["pelvis"], 0.95), ("side", 90, ["pelvis"], 0.95), ("knee", 90, ["shin_l"], 0.2), ("groin", 0, ["thigh_l", "thigh_r"], 0.25)],
        "pose_fist": [("hand_back", 90, ["middle_1_l"], 0.075), ("hand_front", 0, ["middle_1_l"], 0.075), ("hand_palm", -90, ["middle_1_l"], 0.075)],
    }
    samples = [r for r in reply if isinstance(r.get("vertices"), list)]
    if not args.no_renders:
        renders = []
        for (name, vs), sample in zip(views.items(), samples):
            heads = {b["name"]: b["position"] for b in sample["bones"]} if isinstance(sample.get("bones"), list) else {}
            for tag, yaw, at, extent in vs:
                center = np.mean([heads[b] for b in at], axis=0).tolist()
                c = {"command": "render_view", "clip": name, "time": 0, "size": 900, "center": center, "extent": extent, "bones": True,
                     "png": os.path.join(args.out, f"{name}_{tag}.png")}
                if yaw == -1:
                    c["yaw"], c["pitch"] = 0, 89
                else:
                    c["yaw"] = yaw
                if name == "pose_fist" or tag in ("forearm", "forearm_front"):
                    c["part"] = "hand_l" if name == "pose_fist" else ["arm_l", "hand_l"]
                    c["bones"] = [b for b in bones if b.endswith("_l") and (b.startswith(tuple(FINGERS)) or b.startswith(("hand", "forearm")))]
                renders.append(c)
        render_path = os.path.join(args.out, "pose_renders.json")
        json.dump(renders, open(render_path, "w"))
        r = subprocess.run([args.mesh_do, work, render_path, "--no-save"], capture_output=True, text=True)
        if r.returncode != 0:
            print(r.stderr)
            sys.exit(2)
    doc = json.load(open(os.path.join(args.out, "posed.json")))["mesh"]
    # The copy holds the body's document key: remove it, so genos-assets
    # check does not report a duplicated key.
    os.remove(os.path.join(args.out, "posed.json"))
    rest = {v[0]: np.array(v[1:4]) for v in doc["vertices"]}
    faces = [f for _, f in doc["faces"]]
    parts = {p["name"]: set(p["vertices"]) for p in doc["parts"]}
    ok = True
    report = {}
    for (name, _), sample in zip(plan.items(), samples):
        posed = dict(rest)
        for row in sample["vertices"]:
            if isinstance(row, dict):
                posed[row["id"]] = np.array(row["position"])
            else:
                posed[row[0]] = np.array(row[1:4])
        for label, kind, part, (r0, r1), checked in BANDS[name]:
            for side in "lr":
                rings = rings_of(doc, parts, kind, part, side)
                keep = set(v for r in rings[r0:r1 + 1] for v in r)
                v_rest = band_volume(faces, rest, keep)
                v_pose = band_volume(faces, posed, keep)
                vr = v_pose / v_rest
                areas = []
                for k in checked:
                    a0 = ring_area(faces, rest, rings[k], rings[k + 1])
                    a1 = ring_area(faces, posed, rings[k], rings[k + 1])
                    areas.append(a1 / a0)
                worst = min(areas)
                good = vr >= 1 - args.limit and worst >= 1 - args.limit
                ok &= good
                report[f"{name}/{label}_{side}"] = {"volume": vr, "areas": areas}
                print(("PASS " if good else "FAIL ") + f"{name} {label}_{side}: volume {vr*100:.1f} %, cross-sections {min(areas)*100:.1f} to {max(areas)*100:.1f} % of rest")
    json.dump(report, open(os.path.join(args.out, "pose_check.json"), "w"), indent=1)
    print("renders and report:", args.out)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
