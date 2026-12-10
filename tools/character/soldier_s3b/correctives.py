#!/usr/bin/env python3
"""Bone-driven corrective shapes for the bound, dressed soldier (stage S3b).

Usage (from the repository root, after posed_check.py --clips-only):
  python3 -I tools/character/soldier_s3b/correctives.py DOC.gmesh OUT.gmesh
      [--stage 1|2] [--only NAME,...] [--iterations 12] [--clips genos-debug/soldier/s3b/posed/pose_clips.json]
      [--mesh-do target/release/examples/mesh_do]

For each shape in SHAPES (left side; the right side is its mirror, driven by
the _r bone with the trigger negated) it:
1. samples the trigger pose (the pose clip of that name);
2. on the skin inside the region (a ball round the joint, faded out over the
   outer 40 %), relaxes the posed skin with delta mush: the rest skin and the
   posed skin are smoothed the same way, and the rest detail (in each
   vertex's normal frame) goes back onto the smoothed posed skin. This takes
   out the pinch and the pulled flank that linear and dual quaternion
   skinning leave at a deep bend;
3. moves the cloth over the skin by the offset of its nearest skin point, so
   the layers keep their order (rigid kit does not move);
4. turns the posed offsets into the driver's parent rest frame, and records
   them from a checkpoint: checkpoint before_<name>, move the vertices
   (select, select_move), add_corrective_shape {name, bone, axis,
   trigger_deg, falloff_deg, base}. The rest pose goes back to the
   checkpoint.
It prints per shape the vertex count, the largest offset and the check that
the kernel's posed result matches the target (largest error).
"""
import argparse
import json
import os
import shutil
import subprocess
import sys
from collections import defaultdict

import numpy as np
from scipy.spatial import cKDTree

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_s3a"))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, ".."))
from bind import LOCKS, parts_of  # noqa: E402
from fit_skeleton import euler_matrix  # noqa: E402
from meshgeom import closest_on_triangles  # noqa: E402

# stage, name, driver bone (left), pose clip, joint (bone head the ball is
# round), ball radius (m), the share of the trigger angle where the shape
# starts. Stage 2 shapes are recorded on top of stage 1 (run the tool once
# per stage, the second on the first's output) and start where stage 1 is full.
SHAPES = [
    (1, "shoulder_raise", "upper_arm_l", "pose_shoulder_raise", "upper_arm_l", 0.20, 0.3),
    (1, "elbow_bend", "forearm_l", "pose_elbow_120", "forearm_l", 0.09, 0.35),
    (1, "wrist_flex", "hand_l", "pose_wrist_flex_60", "hand_l", 0.07, 0.4),
    (1, "knee_bend", "shin_l", "pose_crouch", "shin_l", 0.12, 0.35),
    (1, "spine_flex", "spine", "pose_spine_flex", "spine", 0.18, 0.3),
    (1, "spine_extend", "chest", "pose_spine_extend", "spine", 0.18, 0.3),
    (1, "groin_flex", "thigh_l", "pose_hip_flexion_90", "thigh_l", 0.16, 0.35),
    (3, "waist_flex", "spine", "pose_spine_flex", "spine", 0.0, 0.3),
    (3, "waist_extend", "chest", "pose_spine_extend", "spine", 0.0, 0.3),
    (2, "arms_overhead", "upper_arm_l", "pose_arms_overhead", "upper_arm_l", 0.20, 0.6),
    (2, "elbow_deep", "forearm_l", "pose_elbow_140", "forearm_l", 0.09, 0.92),
    (2, "wrist_deep", "hand_l", "pose_wrist_flex_80", "hand_l", 0.07, 0.75),
    (2, "knee_deep", "shin_l", "pose_deep_squat", "shin_l", 0.12, 0.71),
    (2, "groin_deep", "thigh_l", "pose_deep_squat", "thigh_l", 0.16, 0.75),
]


def swap(name):
    return name[:-2] + ("_r" if name.endswith("_l") else "_l") if name.endswith(("_l", "_r")) else name


def run(mesh_do, doc, cmds, tag, keep=False):
    path = doc + f".{tag}.json"
    json.dump(cmds, open(path, "w"))
    args = [mesh_do, doc, path, "--full"] + ([] if keep else ["--no-save"])
    r = subprocess.run(args, capture_output=True, text=True)
    os.remove(path)
    if r.returncode != 0:
        print(r.stderr[-3000:])
        sys.exit(2)
    return json.loads(r.stdout[: r.stdout.rindex("}") + 1], strict=False)["replies"]


def sample_rows(reply):
    out = {}
    for row in reply["vertices"]:
        if isinstance(row, dict):
            out[row["id"]] = np.array(row["position"])
        else:
            out[row[0]] = np.array(row[1:4])
    return out


def rotation_of(track_keys):
    return {t["bone"]: euler_matrix(t["keys"][0]["rotation"]) for t in track_keys}


def chain(bones, name):
    out = []
    while name:
        out.append(name)
        name = bones[name]["parent"]
    return out[::-1]


def driver_angle(r, axis):
    """The angle (degrees) of rotation r about axis, as the kernel's
    corrective_weight measures it (quaternion twist about the axis)."""
    w = np.sqrt(max(0.0, 1 + np.trace(r))) / 2
    v = np.array([r[2, 1] - r[1, 2], r[0, 2] - r[2, 0], r[1, 0] - r[0, 1]]) / (4 * w)
    return np.degrees(2 * np.arctan2(v @ axis, w))


def principal_axis(r):
    w = np.sqrt(max(0.0, 1 + np.trace(r))) / 2
    v = np.array([r[2, 1] - r[1, 2], r[0, 2] - r[2, 0], r[1, 0] - r[0, 1]]) / (4 * w)
    return v / np.linalg.norm(v)


def smooth(pos, ids, nbrs, iterations):
    """Uniform Laplacian over ids; neighbours outside ids stay fixed."""
    p = dict(pos)
    for _ in range(iterations):
        q = {}
        for v in ids:
            n = nbrs[v]
            q[v] = 0.5 * p[v] + 0.5 * np.mean([p[u] for u in n], axis=0)
        p.update(q)
    return p


def frames(p, ids, nbrs, vfaces, faces):
    out = {}
    for v in ids:
        n = np.zeros(3)
        for f in vfaces[v]:
            c = [p[u] for u in faces[f]]
            for k in range(1, len(c) - 1):
                n += np.cross(c[k] - c[0], c[k + 1] - c[0])
        n /= np.linalg.norm(n) + 1e-30
        u = p[min(nbrs[v])] - p[v]
        t = u - n * (u @ n)
        t /= np.linalg.norm(t) + 1e-30
        out[v] = np.array([t, np.cross(n, t), n])
    return out


GAP = 0.0015  # a pushed layer ends this far outside the layers under it
PUSH_CAP = 0.012  # the largest push of one vertex
PUSH_PASSES = 6


TUCK_BAND = (0.97, 1.26)  # the waist band a tuck shape moves (rest y)
TUCK_FADE = 0.03
TUCK_CAP = 0.03


def tuck(rest, P, layers, nbrs):
    """The waist tuck at a spine pose: inside the band, each layer is moved
    in under the layers over it (outermost first), so the trousers top, the
    coat hem, the belt and the carrier's lower edge keep their order. Kit
    does not move (rigid parts are not movable); the push field is capped
    and relaxed."""
    lo, hi = TUCK_BAND
    pc = dict(P)
    off = {}

    def fade(y):
        t = min(1.0, max(0.0, (y - lo) / TUCK_FADE), max(0.0, (hi - y) / TUCK_FADE))
        return t * t * (3 - 2 * t)

    for n in range(len(layers) - 2, 0, -1):
        order, movable, _ = layers[n]
        mine = [v for v in movable if lo <= rest[v][1] <= hi]
        if not mine:
            continue
        outer = [c for o, _, fs in layers[n + 1:] if o > order for c in fs if lo - 0.05 <= rest[c[0]][1] <= hi + 0.05]
        if not outer:
            continue
        tri = np.array([[pc[c[0]], pc[c[k]], pc[c[k + 1]]] for c in outer for k in range(1, len(c) - 1)])
        nrm = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        nrm /= np.linalg.norm(nrm, axis=1)[:, None] + 1e-30
        tree = cKDTree(tri.mean(axis=1))
        field = {v: np.zeros(3) for v in mine}
        for v in mine:
            p = pc[v]
            _, cand = tree.query(p, k=min(24, len(tri)))
            q = closest_on_triangles(p, tri[cand, 0], tri[cand, 1], tri[cand, 2])
            j = np.argmin(np.linalg.norm(q - p, axis=1))
            d = (p - q[j]) @ nrm[cand[j]]
            if d > -GAP and np.linalg.norm(p - q[j]) < 0.05:
                push = -(d + GAP) * nrm[cand[j]]
                nn = np.linalg.norm(push)
                field[v] = push * min(1.0, TUCK_CAP / nn) * fade(rest[v][1])
        mine_set = set(mine)
        for _ in range(PUSH_PASSES):
            field = {v: 0.5 * field[v] + 0.5 * np.mean([field.get(u, field[v]) for u in nbrs[v] if u in mine_set] or [field[v]], axis=0) for v in mine}
        for v, o in field.items():
            if np.linalg.norm(o) > 1e-5:
                off[v] = off.get(v, 0) + o
                pc[v] = pc[v] + o
    return off


def fade_of(p, centre, radius, side):
    d = np.linalg.norm(p - centre) / radius
    f = 1.0 if d < 0.6 else max(0.0, 1 - (d - 0.6) / 0.4)
    f = f * f * (3 - 2 * f)
    if side == "c":
        return f
    x = p[0] if side == "l" else -p[0]
    return f * min(1.0, max(0.0, 0.5 + x / 0.04))


def slot_layers(mesh, parts, under, faces, rigid):
    """The worn layers in slot order: (order, movable vertex ids, faces).
    Hidden regions (hides of the active options) are left out."""
    hidden = set()
    out = []
    for slot in mesh["slots"]:
        opt = next((o for o in slot["options"] if o["name"] == slot.get("active", slot.get("default"))), slot["options"][0])
        for h in opt.get("hides") or []:
            hidden |= under(h)
    for slot in sorted(mesh["slots"], key=lambda s: s["order"]):
        opt = next((o for o in slot["options"] if o["name"] == slot.get("active", slot.get("default"))), slot["options"][0])
        ids = set()
        for p in opt.get("parts") or []:
            ids |= under(p)
        if slot["name"] == "body":
            ids -= parts["eyeball_l"] | parts["eyeball_r"]
        ids -= hidden
        fs = [c for c in faces.values() if all(v in ids for v in c)]
        out.append((slot["order"], sorted(ids - rigid), fs))
    return out


def layer_push(rest, P, off, centre, radius, side, layers, nbrs):
    """Push each layer (slot order) in the ball out of the layers under it, at
    the posed positions with the offsets so far; returns the extra offsets."""
    pc = {}
    push = {}

    def at(v):
        if v not in pc:
            pc[v] = P[v] + off.get(v, 0) + push.get(v, 0)
        return pc[v]

    reach = radius * 1.3
    for n, (order, movable, _) in enumerate(layers):
        if order == 0 or not movable:
            continue
        mv = np.array([rest[v] for v in movable])
        mine = [movable[i] for i in np.nonzero(np.linalg.norm(mv - centre, axis=1) < radius)[0]]
        if not mine:
            continue
        inner = []
        for o, _, fs in layers[:n]:
            if o < order and fs:
                f0 = np.array([rest[c[0]] for c in fs])
                inner += [fs[i] for i in np.nonzero(np.linalg.norm(f0 - centre, axis=1) < reach)[0]]
        if not inner:
            continue
        tri = np.array([[at(c[0]), at(c[k]), at(c[k + 1])] for c in inner for k in range(1, len(c) - 1)])
        nrm = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        nrm /= np.linalg.norm(nrm, axis=1)[:, None] + 1e-30
        tree = cKDTree(tri.mean(axis=1))
        got = {}
        mine_set = set(mine)
        for v in mine:
            p = at(v)
            _, cand = tree.query(p, k=min(24, len(tri)))
            q = closest_on_triangles(p, tri[cand, 0], tri[cand, 1], tri[cand, 2])
            j = np.argmin(np.linalg.norm(q - p, axis=1))
            d = (p - q[j]) @ nrm[cand[j]]
            if d < GAP and np.linalg.norm(p - q[j]) < 0.03:
                got[v] = (GAP - d) * nrm[cand[j]] * fade_of(rest[v], centre, radius, side)
        # Cap each push, then relax the push field over the layer in the
        # ball (PUSH_PASSES Laplacian passes): single pushed vertices made
        # spikes and flaps (up to 60 mm at the armpit with arms overhead).
        field = {v: np.zeros(3) for v in mine}
        for v, o in got.items():
            n = np.linalg.norm(o)
            field[v] = o * min(1.0, PUSH_CAP / n) if n > 0 else o
        for _ in range(PUSH_PASSES):
            field = {v: 0.5 * field[v] + 0.5 * np.mean([field.get(u, field[v]) for u in nbrs[v] if u in mine_set] or [field[v]], axis=0) for v in mine}
        got = {v: o for v, o in field.items() if np.linalg.norm(o) > 1e-5}
        for v, o in got.items():
            push[v] = push.get(v, 0) + o
            pc.pop(v, None)
    return push


def drop_checkpoints(mesh_do, doc, work_json, names):
    """Remove the recording checkpoints: each holds a whole mesh (the
    document grew from 12 to 111 MB with 20 of them)."""
    run(mesh_do, doc, [{"command": "save", "path": work_json}], "save2")
    d = json.load(open(work_json))
    d["mesh"]["checkpoints"] = [c for c in d["mesh"]["checkpoints"] if c["name"] not in names]
    if d["mesh"].get("current_checkpoint") in names:
        d["mesh"]["current_checkpoint"] = None
    json.dump(d, open(work_json, "w"))
    r = subprocess.run([mesh_do, work_json, json.dumps({"command": "save", "path": doc}), "--no-save"], capture_output=True, text=True)
    if r.returncode != 0:
        print(r.stderr[-2000:])
        sys.exit(2)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("out")
    ap.add_argument("--stage", type=int, default=1)
    ap.add_argument("--only")
    ap.add_argument("--iterations", type=int, default=12)
    ap.add_argument("--clips", default="genos-debug/soldier/s3b/posed/pose_clips.json")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    args = ap.parse_args()
    base = os.path.splitext(args.out)[0]
    work_json = base + ".json"
    shutil.copyfile(args.doc, args.out)
    run(args.mesh_do, args.out, [{"command": "save", "path": work_json}], "save")
    doc = json.load(open(work_json))
    mesh = doc["mesh"]
    bones = {b["name"]: b for b in mesh["bones"]}
    parts, under = parts_of(mesh)
    rest = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
    faces = {f[0]: f[1] for f in mesh["faces"]}
    vfaces = defaultdict(list)
    nbrs = defaultdict(set)
    for fid, c in faces.items():
        for k, v in enumerate(c):
            vfaces[v].append(fid)
            nbrs[v].add(c[k - 1])
            nbrs[v].add(c[(k + 1) % len(c)])
    skin = under("body") - parts["eyeball_l"] - parts["eyeball_r"]
    rigid = set()
    for part, _, desc in LOCKS:
        rigid |= under(part) if desc else parts[part]
    cloth = [v for v in rest if v not in under("body") and v not in rigid]
    skin_faces = [c for c in faces.values() if all(v in skin for v in c)]
    tris = np.array([(c[0], c[k], c[k + 1]) for c in skin_faces for k in range(1, len(c) - 1)])
    layers = slot_layers(mesh, parts, under, faces, rigid)
    clips = json.load(open(args.clips))
    clip_cmd = {c["name"]: c for c in clips["normal"] + clips["extreme"]}
    wanted = [s[1:] for s in SHAPES if s[0] == args.stage and (not args.only or s[1] in args.only.split(","))]
    poses = sorted({s[2] for s in wanted})
    replies = run(args.mesh_do, args.out, [clip_cmd[p] for p in poses] + [{"command": "sample_clip", "name": p, "time": 0} for p in poses], "sample")
    posed = {p: sample_rows(r) for p, r in zip(poses, [r for r in replies if isinstance(r.get("vertices"), list)])}
    record = []
    targets = {}
    for name, driver_l, pose, joint_l, radius, start in wanted:
        rot = rotation_of(clip_cmd[pose]["tracks"])
        for side in ("lr" if driver_l.endswith("_l") else "c"):
            driver = driver_l if side == "l" else swap(driver_l)
            joint = joint_l if side == "l" else swap(joint_l)
            shape = f"{name}_{side}" if side != "c" else name
            r_drv = rot.get(driver, np.eye(3))
            axis = principal_axis(rot[driver_l])
            if side == "r":
                axis = axis * np.array([1, -1, -1])  # the mirror of a turn axis (Y and Z Euler negate)
            trigger = driver_angle(r_drv, axis)
            # Parent rotation at the pose (the offsets live in its rest frame).
            par = np.eye(3)
            for b in chain(bones, bones[driver]["parent"]):
                par = par @ rot.get(b, np.eye(3))
            centre = np.array(bones[joint]["position"])
            P = posed[pose]
            if args.stage == 3:
                off = tuck(rest, P, layers, nbrs)
                push = {}
                moved = {v: par.T @ o for v, o in off.items()}
                targets[shape] = (pose, {v: P[v] + off[v] for v in moved})
                big = max((np.linalg.norm(o) for o in moved.values()), default=0)
                print(f"{shape}: driver {driver} trigger {trigger:.1f} deg; tuck {len(moved)} vertices, largest {big * 1000:.1f} mm")
                cmds = [{"command": "checkpoint", "name": f"before_{shape}"}]
                for v, dd in moved.items():
                    cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [v]})
                    cmds.append({"command": "select_move", "delta": [round(float(x), 7) for x in dd]})
                cmds.append({"command": "add_corrective_shape", "name": shape, "bone": driver, "axis": [round(float(x), 6) for x in axis],
                             "trigger_deg": round(float(trigger), 3), "falloff_deg": round(abs(float(trigger)) * (1 - start), 3), "base": f"before_{shape}"})
                record += cmds
                continue
            region = [v for v in skin if np.linalg.norm(rest[v] - centre) < radius]
            ids = set(region)
            s_rest = smooth(rest, ids, nbrs, args.iterations)
            s_pose = smooth(P, ids, nbrs, args.iterations)
            f_rest = frames(s_rest, ids, nbrs, vfaces, faces)
            f_pose = frames(s_pose, ids, nbrs, vfaces, faces)
            off = {}
            for v in region:
                d = np.linalg.norm(rest[v] - centre) / radius
                fade = 1.0 if d < 0.6 else max(0.0, 1 - (d - 0.6) / 0.4)
                fade = fade * fade * (3 - 2 * fade)
                # Split at the centre line: the two sides' shapes add to 1 there.
                if side != "c":
                    x = rest[v][0] if side == "l" else -rest[v][0]
                    fade *= min(1.0, max(0.0, 0.5 + x / 0.04))
                local = f_rest[v] @ (rest[v] - s_rest[v])
                target = s_pose[v] + f_pose[v].T @ local
                off[v] = fade * (target - P[v])
            # Cloth over the region: the offset of the nearest skin point.
            near = [v for v in cloth if np.linalg.norm(rest[v] - centre) < radius * 1.15]
            if near:
                tri_pts = np.array([[rest[a], rest[b], rest[c]] for a, b, c in tris])
                cent = tri_pts.mean(axis=1)
                tree = cKDTree(cent)
                for v in near:
                    _, cand = tree.query(rest[v], k=16)
                    q = closest_on_triangles(rest[v], tri_pts[cand, 0], tri_pts[cand, 1], tri_pts[cand, 2])
                    j = np.argmin(np.linalg.norm(q - rest[v], axis=1))
                    a, b, c = tri_pts[cand[j]]
                    ta = tris[cand[j]]
                    # Barycentric shares of q.
                    v0, v1, v2 = b - a, c - a, q[j] - a
                    d00, d01, d11, d20, d21 = v0 @ v0, v0 @ v1, v1 @ v1, v2 @ v0, v2 @ v1
                    den = d00 * d11 - d01 * d01
                    wb = (d11 * d20 - d01 * d21) / den if den else 0
                    wc = (d00 * d21 - d01 * d20) / den if den else 0
                    wa = 1 - wb - wc
                    o = sum(w * off.get(t, np.zeros(3)) for w, t in zip((wa, wb, wc), ta))
                    if np.linalg.norm(o) > 1e-7:
                        off[v] = o
            push = layer_push(rest, P, off, centre, radius, side, layers, nbrs)
            for v, o in push.items():
                off[v] = off.get(v, np.zeros(3)) + o
            moved = {v: par.T @ o for v, o in off.items() if np.linalg.norm(o) > 2e-5}
            targets[shape] = (pose, {v: P[v] + off[v] for v in moved})
            big = max((np.linalg.norm(o) for o in moved.values()), default=0)
            print(f"{shape}: driver {driver} axis {np.round(axis, 3).tolist()} trigger {trigger:.1f} deg; {len(moved)} vertices ({sum(1 for v in moved if v not in skin)} cloth, {len(push)} pushed out), largest {big * 1000:.1f} mm")
            cmds = [{"command": "checkpoint", "name": f"before_{shape}"}]
            for v, d in moved.items():
                cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [v]})
                cmds.append({"command": "select_move", "delta": [round(float(x), 7) for x in d]})
            cmds.append({"command": "add_corrective_shape", "name": shape, "bone": driver, "axis": [round(float(x), 6) for x in axis],
                         "trigger_deg": round(float(trigger), 3), "falloff_deg": round(abs(float(trigger)) * (1 - start), 3), "base": f"before_{shape}"})
            record += cmds
    for k in range(0, len(record), 1000):
        reply = run(args.mesh_do, args.out, record[k:k + 1000], f"rec{k}", keep=True)
        for r in reply:
            if isinstance(r, dict) and "max_offset" in r:
                print(f"   recorded {r['name']}: {r['vertices']} vertices, largest {r['max_offset'] * 1000:.1f} mm")
    # Check: the kernel's pose now lands on the target.
    replies = run(args.mesh_do, args.out, [clip_cmd[p] for p in poses] + [{"command": "sample_clip", "name": p, "time": 0} for p in poses], "check")
    after = {p: sample_rows(r) for p, r in zip(poses, [r for r in replies if isinstance(r.get("vertices"), list)])}
    for shape, (pose, tgt) in targets.items():
        err = max((np.linalg.norm(after[pose][v] - t) for v, t in tgt.items()), default=0)
        print(f"   check {shape}: largest distance to the target in {pose} {err * 1000:.2f} mm")
    drop_checkpoints(args.mesh_do, args.out, work_json, {f"before_{t}" for t in targets})
    os.remove(work_json)
    print(f"out: {args.out}")


if __name__ == "__main__":
    main()
