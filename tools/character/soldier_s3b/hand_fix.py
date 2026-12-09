#!/usr/bin/env python3
"""Local corrective sculpts on the bound, dressed soldier, one fault at a time.

Usage (from the repository root, after posed_check.py --clips-only):
  python3 -I tools/character/soldier_s3b/hand_fix.py probe DOC.gmesh POSE [POSE ...]
  python3 -I tools/character/soldier_s3b/hand_fix.py apply DOC.gmesh SPEC.json [--only NAME,...]
  python3 -I tools/character/soldier_s3b/hand_fix.py check DOC.gmesh [--sets normal,extreme]
  common: [--clips genos-debug/soldier/s3b/posed/pose_clips.json]
          [--mesh-do target/release/examples/mesh_do]

probe  poses DOC in each POSE (a clip of the pose clips) and prints each
       failing layer pair: the vertex count, the depth, the sampled inner
       vertices with their rest and posed centres, the posed normal of the
       inner layer there, and the bones that move them.
apply  edits DOC in place. Each entry of SPEC is one fault and one shape:
         {"name", "pose", "driver": {"bone", "axis", "trigger_deg", "falloff_deg"},
          "strokes": [{"select": [select commands], "delta": [x, y, z],
                        "radius": r, "falloff": "smooth"}],
          "mirror": true}
       For each entry: checkpoint at rest, run the strokes (select, then
       select_move with proportional falloff), then add_corrective_shape
       {base} on the driver bone. A stroke's delta is in the posed frame of
       POSE; it is turned into the rest frame of the driver bone's parent (the
       frame add_corrective_shape records in), measured on the vertices that
       follow only that parent. mirror: true records the same strokes on the
       right side as NAME_r (selection mirrored across x, delta and axis
       mirrored). The recording checkpoints are dropped after.
check  runs posed_check.py's sets on DOC and prints the failing pairs.

This is the "by hand" loop of skills/humanoid/RIG.md (a bone corrective from
a checkpoint): the strokes are chosen per fault from probe and posed renders,
not computed for the whole mesh as correctives.py does.
"""
import argparse
import json
import os
import subprocess
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bind import parts_of, swap, top_part  # noqa: E402

HERE = os.path.dirname(os.path.abspath(__file__))


def mesh_do(args, doc, cmds, save=False):
    path = doc + ".hand_fix.json"
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([args.mesh_do, doc, path, "--full"] + ([] if save else ["--no-save"]), capture_output=True, text=True)
    os.remove(path)
    if r.returncode != 0:
        print(r.stderr[-3000:])
        sys.exit(2)
    return json.loads(r.stdout[: r.stdout.rindex("}") + 1], strict=False)["replies"]


def clips(args):
    c = json.load(open(args.clips))
    return {x["name"]: x for x in c["normal"] + c["extreme"] + c.get("production", [])}


def doc_json(args, doc):
    """The document as JSON (faces, weights, bones), written beside DOC."""
    path = os.path.splitext(doc)[0] + ".json"
    if not os.path.exists(path) or os.path.getmtime(path) < os.path.getmtime(doc):
        mesh_do(args, doc, [{"command": "save", "path": path}])
        hist = path + ".history.json"
        if os.path.exists(hist):
            os.remove(hist)
    return json.load(open(path))["mesh"]


def rows(reply):
    return {r["id"]: np.array(r["position"]) for r in reply["vertices"]}


def normals(faces, pos):
    n = {}
    for _, c in faces:
        p = [pos[v] for v in c]
        fn = sum(np.cross(p[k] - p[0], p[k + 1] - p[0]) for k in range(1, len(c) - 1))
        for v in c:
            n[v] = n.get(v, 0) + fn
    return n


def unit(v):
    return v / (np.linalg.norm(v) + 1e-30)


def kabsch(a, b):
    ca, cb = a.mean(0), b.mean(0)
    u, _, vt = np.linalg.svd((a - ca).T @ (b - cb))
    d = np.sign(np.linalg.det(vt.T @ u.T))
    return vt.T @ np.diag([1, 1, d]) @ u.T


def parent_rotation(args, doc, mesh, pose, bone):
    """The posed rotation of BONE's parent in POSE (identity at rest)."""
    parent = next(b.get("parent") for b in mesh["bones"] if b["name"] == bone)
    if not parent:
        return np.eye(3), None
    for floor in (0.999, 0.9, 0.7, 0.5):
        only = [v for v, w in mesh["weights"] if w and dict(w).get(parent, 0) > floor]
        if len(only) >= 20:
            break
    if len(only) < 3:
        print(f"   {parent}: {len(only)} vertices follow it alone; delta taken as rest frame")
        return np.eye(3), parent
    rest = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
    posed = rows(mesh_do(args, doc, [clips(args)[pose], {"command": "sample_clip", "name": pose, "time": 0}])[-1])
    a = np.array([rest[v] for v in only])
    b = np.array([posed[v] for v in only])
    return kabsch(a, b), parent


def leaf_parts(mesh):
    leaf = {}
    for p in sorted(mesh["parts"], key=lambda p: len(p["vertices"]), reverse=True):
        for v in p["vertices"]:
            leaf[v] = p["name"]
    return leaf


def mirror_select(cmds, rest, root, under):
    """The select commands mirrored across x: centres and points mirrored,
    part names _l and _r swapped, and each id replaced by the vertex of its
    top part nearest its mirrored rest position."""
    out = []
    for c in cmds:
        c = dict(c)
        if c.get("by") == "ids":
            twins = []
            for v in c["vertices"]:
                q = rest[v] * [-1, 1, 1]
                same = list(under(swap(root[v])))
                twins.append(min(same, key=lambda u: float(np.linalg.norm(rest[u] - q))))
            c["vertices"] = twins
            out.append(c)
            continue
        if "center" in c:
            c["center"] = [-c["center"][0], c["center"][1], c["center"][2]]
        if "name" in c:
            c["name"] = swap(c["name"])
        out.append(c)
    return out


def probe(args):
    mesh = doc_json(args, args.doc)
    faces = mesh["faces"]
    rest = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
    weights = {v: w for v, w in mesh["weights"]}
    table = clips(args)
    leaf = leaf_parts(mesh)
    for pose in args.poses:
        rep = mesh_do(args, args.doc, [table[pose], {"command": "layer_check", "poses": "clips"}, {"command": "sample_clip", "name": pose, "time": 0}])
        check, posed = rep[-2], rows(rep[-1])
        n = normals(faces, posed)
        print(f"{pose}: {check['failing']} failing pairs")
        for p in check["pairs"]:
            w = p.get("worst_clip")
            if not w or not w["vertices"]:
                continue
            ids = w["sample"]
            rc = np.mean([rest[v] for v in ids], 0)
            pc = np.mean([posed[v] for v in ids], 0)
            nn = unit(sum(n[v] for v in ids))
            bones = {}
            for v in ids:
                for b, x in weights.get(v, []):
                    bones[b] = bones.get(b, 0) + x / len(ids)
            top = ", ".join(f"{b} {x:.2f}" for b, x in sorted(bones.items(), key=lambda t: -t[1])[:4])
            lo, hi = np.min([rest[v] for v in ids], 0), np.max([rest[v] for v in ids], 0)
            print(f"  {p['inner']} under {p['outer']}: {w['vertices']} v, {1000 * w['max_depth']:.1f} mm")
            print(f"    ids {ids}")
            print(f"    rest centre {np.round(rc, 4).tolist()} span {np.round(hi - lo, 3).tolist()}; posed centre {np.round(pc, 4).tolist()}; posed normal {np.round(nn, 2).tolist()}")
            print(f"    bones {top}")
            if args.detail:
                nbr = {}
                for _, c in faces:
                    for k, v in enumerate(c):
                        nbr.setdefault(v, set()).update((c[k - 1], c[(k + 1) % len(c)]))

                def jump(v):
                    a = dict(weights.get(v, []))
                    return max((sum(abs(a.get(b, 0) - dict(weights.get(u, [])).get(b, 0)) for b in set(a) | set(dict(weights.get(u, [])))) for u in nbr.get(v, ())), default=0)
                parts, under = parts_of(mesh)
                outer = sorted(under(p["outer"]))
                op = np.array([posed[v] for v in outer])
                for v in ids:
                    k = int(np.argmin(np.linalg.norm(op - posed[v], axis=1)))
                    print(f"      {v} ({leaf.get(v)}): rest {np.round(rest[v], 3).tolist()} n {np.round(unit(n[v]), 2).tolist()} {', '.join(f'{b} {x:.2f}' for b, x in weights.get(v, [])[:3])}; nearest outer {outer[k]} ({leaf.get(outer[k])}) {1000 * np.linalg.norm(op[k] - posed[v]):.1f} mm; weight jump {jump(v):.2f}")


def apply(args):
    spec = json.load(open(args.spec))
    if args.only:
        keep = set(args.only.split(","))
        spec = [s for s in spec if s["name"] in keep]
    mesh = doc_json(args, args.doc)
    rest = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
    root = top_part(mesh)
    _, under = parts_of(mesh)
    recorded = []
    for s in spec:
        if not s["strokes"]:
            continue
        d = s["driver"]
        sides = [("l", d["bone"], 1.0)]
        if s.get("mirror"):
            right = d["bone"][:-2] + "_r" if d["bone"].endswith("_l") else d["bone"]
            sides.append(("r", right, -1.0))
        for side, bone, sx in sides:
            name = s["name"] if side == "l" else s["name"] + "_r"
            rot, parent = parent_rotation(args, args.doc, mesh, s["pose"], bone)
            cmds = [{"command": "checkpoint", "name": f"before_{name}"}]
            for st in s["strokes"]:
                delta = np.array(st["delta"], float) * np.array([sx, 1, 1])
                local = rot.T @ delta
                cmds += [dict(c) for c in st["select"]] if sx > 0 else mirror_select(st["select"], rest, root, under)
                mv = {"command": "select_move", "delta": [round(float(x), 7) for x in local]}
                if st.get("radius"):
                    mv["proportional"] = {"radius": st["radius"], "falloff": st.get("falloff", "smooth"), "connected": st.get("connected", True)}
                cmds.append(mv)
            axis = np.array(d["axis"], float) * (np.array([1, -1, -1]) if sx < 0 else 1)
            cmds.append({"command": "add_corrective_shape", "name": name, "bone": bone, "axis": axis.tolist(), "trigger_deg": d["trigger_deg"], "falloff_deg": d.get("falloff_deg", abs(d["trigger_deg"]) * 0.5), "base": f"before_{name}"})
            rep = mesh_do(args, args.doc, cmds, save=True)
            r = rep[-1]
            print(f"{name}: {bone} axis {np.round(axis, 3).tolist()} at {d['trigger_deg']} deg (parent {parent}); {r['vertices']} vertices, largest offset {1000 * r['max_offset']:.1f} mm")
            recorded.append(f"before_{name}")
    # Drop the recording checkpoints: each holds the whole mesh.
    work = os.path.splitext(args.doc)[0] + ".json"
    mesh_do(args, args.doc, [{"command": "save", "path": work}])
    full = json.load(open(work))
    full["mesh"]["checkpoints"] = [c for c in full["mesh"]["checkpoints"] if c["name"] not in recorded]
    if full["mesh"].get("current_checkpoint") in recorded:
        full["mesh"]["current_checkpoint"] = None
    json.dump(full, open(work, "w"))
    r = subprocess.run([args.mesh_do, work, json.dumps({"command": "save", "path": args.doc}), "--no-save"], capture_output=True, text=True)
    if r.returncode != 0:
        print(r.stderr[-2000:])
        sys.exit(2)
    for f in (work + ".history.json", args.doc + ".history.json"):
        if os.path.exists(f):
            os.remove(f)


def check(args):
    out = os.path.join(os.path.dirname(args.doc), "posed")
    subprocess.run([sys.executable, "-I", os.path.join(HERE, "posed_check.py"), args.doc, "--sets", args.sets, "--out", out, "--mesh-do", args.mesh_do], check=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--clips", default="genos-debug/soldier/s3b/posed/pose_clips.json")
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("probe")
    p.add_argument("doc")
    p.add_argument("poses", nargs="+")
    p.add_argument("--detail", action="store_true", help="print each sampled vertex")
    a = sub.add_parser("apply")
    a.add_argument("doc")
    a.add_argument("spec")
    a.add_argument("--only")
    c = sub.add_parser("check")
    c.add_argument("doc")
    c.add_argument("--sets", default="normal,extreme")
    args = ap.parse_args()
    {"probe": probe, "apply": apply, "check": check}[args.cmd](args)


if __name__ == "__main__":
    main()
