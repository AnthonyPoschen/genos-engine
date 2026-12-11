#!/usr/bin/env python3
"""Soldier skeleton round 4: bone-driven corrective shapes that take the
neck skin's stretch out of the poses the game plays.

    python3 -I tools/character/soldier_skel4/neck_correctives.py DOC.gmesh POSE_CLIPS.json OUT.gmesh
        [--poses PREFIX,...] [--max 1.12] [--rounds 6] [--mesh-do PATH] [--top combat_shirt]

DOC.gmesh         the bound, dressed soldier (not changed); its shapes so far are kept
POSE_CLIPS.json   posed_check.py --clips-only output: the production keys
                  of the baked clips (`production`) and the look clips
                  (`look`, optional: tools/character/soldier_skel3/look_clips.py)
OUT.gmesh         the soldier with the correctives (and a .log beside it)
--poses           pose name prefixes to fit and to judge (default all production poses)
--max             the stretch the relaxed neck aims for (default 1.12; the gate is 1.15)
--rounds          greedy rounds (default 6)

The neck's edges are the body skin's and the worn top's edges whose two
ends have at least NECK_WEIGHT of `neck_1` and `neck_2` (as the engine's
`body_rom_gates.rs` probe). In each round:
1. Pose every judged pose with mesh_do (`sample_clip`; the shapes so far are on).
2. Take the pose whose worst neck edge stretches most. Relax its neck in
   the posed frame: the skin vertices of the neck band move in their
   surface's tangent plane until each edge is near its rest length (the
   band's border rows stay); each top vertex takes the move of its nearest
   skin vertex, so the layers move together.
3. Give the move to the neck or head bone and axis (`neck_1`, `neck_2`,
   `head`; flex, side bend or twist) that turns furthest in that pose: the
   move in the rest frame of that bone's parent (the kernel adds it turned
   by the parent), the trigger the bone's angle in the pose, a smoothstep
   from 0 (falloff = trigger). A bone, axis and sign that has a shape gets
   one more (a later trigger) only when the pose's angle is at least 25 %
   past it.
4. Keep the shape when the worst stretch over every judged pose does not
   rise and the pose itself drops; else drop it and leave that pose out
   (as a pose with no neck or head turn over 3 degrees).
Prints each round and the worst stretch per pose family before and after.
"""
import argparse
import json
import os
import subprocess
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
import joint_limits as jl  # noqa: E402

NECK_WEIGHT = 0.3   # body_rom_gates.rs NECK_WEIGHT
DRIVERS = (("neck_1", "side", (0.0, 0.0, 1.0)), ("neck_1", "twist", (0.0, 1.0, 0.0)), ("neck_1", "flex", (1.0, 0.0, 0.0)),
           ("neck_2", "side", (0.0, 0.0, 1.0)), ("neck_2", "twist", (0.0, 1.0, 0.0)), ("neck_2", "flex", (1.0, 0.0, 0.0)),
           ("head", "side", (0.0, 0.0, 1.0)), ("head", "twist", (0.0, 1.0, 0.0)), ("head", "flex", (1.0, 0.0, 0.0)))


def mesh_do(binary, doc, cmds, save=False):
    path = os.path.splitext(doc)[0] + ".nc_cmds.json"
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([binary, doc, path, "--full"] + ([] if save else ["--no-save"]), capture_output=True, text=True)
    os.remove(path)
    if r.returncode != 0:
        raise SystemExit(r.stderr[-3000:])
    return json.loads(r.stdout[: r.stdout.rindex("}") + 1], strict=False)["replies"]


def local_rot(clip):
    """Each bone's local turn (a matrix) from a one-key pose clip."""
    out = {}
    for t in clip["tracks"]:
        k = t["keys"][0]
        out[t["bone"]] = jl.qmatrix(jl.qeuler(k.get("rotation", (0, 0, 0))))
    return out


def world_rot(bones, local, bone):
    r = np.eye(3)
    chain = []
    while bone:
        chain.append(bone)
        bone = bones[bone]
    for b in reversed(chain):
        r = r @ local.get(b, np.eye(3))
    return r


def axis_angle(m, axis):
    """The corrective's angle (degrees): the turn's part about `axis` (the kernel's corrective_weight)."""
    q = np.asarray(jl.qfrom_matrix(m), float)  # (w, x, y, z)
    if q[0] < 0:
        q = -q
    proj = q[1:] @ np.asarray(axis, float)
    return float(np.degrees(2.0 * np.arctan2(proj, q[0])))


def edges_of(faces, keep):
    out = set()
    for c in faces:
        for i, a in enumerate(c):
            b = c[(i + 1) % len(c)]
            if a in keep and b in keep:
                out.add((min(a, b), max(a, b)))
    return sorted(out)


def stretch(pos, edges, rest_len):
    return max((np.linalg.norm(pos[a] - pos[b]) / rest_len[(a, b)] for a, b in edges), default=1.0)


def relax(pos, rest_len, edges, free, normals, target, iters=300):
    """Move the free vertices so every edge is within `target` of its rest
    length (both ways), by least squares: the edge ratios past the band, the
    move off the posed surface (along the normal, at 2 mm a unit) and a small
    pull to stay (5 cm a unit)."""
    from scipy.optimize import least_squares
    from scipy.sparse import lil_matrix
    free = [v for v in free]
    at = {v: i for i, v in enumerate(free)}
    es = [e for e in edges if e[0] in at or e[1] in at]
    p0 = np.array([pos[v] for v in free])
    nrm = np.array([normals[v] for v in free])
    lens = np.array([rest_len[e] for e in es])

    def unpack(x):
        return p0 + x.reshape(-1, 3)

    def ends(q):
        a = np.array([q[at[e[0]]] if e[0] in at else pos[e[0]] for e in es])
        b = np.array([q[at[e[1]]] if e[1] in at else pos[e[1]] for e in es])
        return a, b

    def resid(x):
        q = unpack(x)
        a, b = ends(q)
        ratio = np.linalg.norm(a - b, axis=1) / lens
        over = np.maximum(ratio - target, 0.0) + np.minimum(ratio - 1.0 / target, 0.0)
        d = q - p0
        return np.concatenate([over * 10.0, (d * nrm).sum(1) / 0.004, d.ravel() / 0.1])
    n = len(free)
    sp = lil_matrix((len(es) + n + 3 * n, 3 * n), dtype=int)
    for k, e in enumerate(es):
        for v in e:
            if v in at:
                sp[k, 3 * at[v]:3 * at[v] + 3] = 1
    for i in range(n):
        sp[len(es) + i, 3 * i:3 * i + 3] = 1
        for c in range(3):
            sp[len(es) + n + 3 * i + c, 3 * i + c] = 1
    sol = least_squares(resid, np.zeros(3 * n), jac_sparsity=sp, max_nfev=iters, x_scale=0.002)
    q = unpack(sol.x)
    return {v: q[i] for i, v in enumerate(free)}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("doc")
    ap.add_argument("clips")
    ap.add_argument("out")
    ap.add_argument("--poses", default="")
    ap.add_argument("--max", type=float, default=1.12)
    ap.add_argument("--rounds", type=int, default=6)
    ap.add_argument("--mesh-do", default="target/release/examples/mesh_do")
    ap.add_argument("--top", default="combat_shirt")
    a = ap.parse_args()
    work = os.path.splitext(a.out)[0] + "_work"
    os.makedirs(work, exist_ok=True)
    log = open(os.path.splitext(a.out)[0] + ".log", "w")

    def say(text):
        print(text)
        log.write(text + "\n")
        log.flush()
    doc_json = os.path.join(work, "doc.json")
    mesh_do(a.mesh_do, doc_json, [{"command": "load", "path": os.path.abspath(a.doc)}, {"command": "save", "path": doc_json}])
    mesh = json.load(open(doc_json))["mesh"]
    for f in (doc_json, doc_json + ".history.json"):  # a scratch copy: genos-assets would see its key twice
        if os.path.exists(f):
            os.remove(f)
    rest = {v[0]: np.array(v[1:4], float) for v in mesh["vertices"]}
    faces = [c for _, c in mesh["faces"]]
    bones = {b["name"]: b.get("parent") for b in mesh["bones"]}
    weights = {v: dict(w) for v, w in mesh["weights"] if w}
    parts = {p["name"]: p for p in mesh["parts"]}
    hidden = set()
    for slot in mesh["slots"]:
        for o in slot["options"]:
            if o["name"] == slot.get("default"):
                hidden |= set(o.get("hides", []))

    def part_verts(name):
        """The part's vertices and its children's, the hidden parts left out."""
        out, todo = set(), [name]
        while todo:
            n = todo.pop()
            if n in hidden or n not in parts:
                continue
            out |= set(parts[n]["vertices"])
            todo += [c for c, q in parts.items() if q.get("parent") == n]
        return out
    skin = part_verts("body")
    top = part_verts(a.top)
    on_neck = {v for v, w in weights.items() if w.get("neck_1", 0) + w.get("neck_2", 0) >= NECK_WEIGHT}
    skin_edges = edges_of([c for c in faces if all(v in skin for v in c)], on_neck)
    top_edges = edges_of([c for c in faces if all(v in top for v in c)], on_neck)
    rest_len = {e: np.linalg.norm(rest[e[0]] - rest[e[1]]) for e in skin_edges + top_edges}
    skin_edges = [e for e in skin_edges if rest_len[e] > 1e-6]
    top_edges = [e for e in top_edges if rest_len[e] > 1e-6]
    # The band: the skin with any neck weight, its border rows (no neck edge on one side) stay.
    band = {v for v in skin if weights.get(v, {}).get("neck_1", 0) + weights.get(v, {}).get("neck_2", 0) > 0.02}
    band_edges = edges_of([c for c in faces if all(v in skin for v in c)], band)
    for e in band_edges:
        rest_len.setdefault(e, np.linalg.norm(rest[e[0]] - rest[e[1]]))
    nbr = {}
    for x, y in band_edges:
        nbr.setdefault(x, set()).add(y)
        nbr.setdefault(y, set()).add(x)
    outside = {v for v in skin if v not in band}
    touch = {}
    for c in faces:
        for v in c:
            if v in band:
                touch.setdefault(v, set()).update(c)
    border = {v for v in band if touch.get(v, set()) & outside}
    free = band - border
    top_band = [v for v in top if weights.get(v, {}).get("neck_1", 0) + weights.get(v, {}).get("neck_2", 0) > 0.02]
    top_band_set = set(top_band)
    top_band_edges = edges_of([c for c in faces if all(v in top for v in c)], top_band_set)
    for e in top_band_edges:
        rest_len.setdefault(e, np.linalg.norm(rest[e[0]] - rest[e[1]]))
    top_touch = {}
    for c in faces:
        if all(v in top for v in c):
            for v in c:
                if v in top_band_set:
                    top_touch.setdefault(v, set()).update(c)
    top_border = {v for v in top_band_set if top_touch.get(v, set()) - top_band_set}
    sk = np.array(sorted(band))
    sk_pos = np.array([rest[v] for v in sk])
    nearest = {v: int(sk[np.argmin(np.linalg.norm(sk_pos - rest[v], axis=1))]) for v in top_band}
    say(f"neck: {len(skin_edges)} skin and {len(top_edges)} top edges; band {len(band)} skin vertices ({len(free)} free), {len(top_band)} top vertices")

    clips = json.load(open(a.clips))
    poses = [c for c in clips.get("production", []) + clips.get("look", [])]
    if a.poses:
        pre = a.poses.split(",")
        poses = [c for c in poses if any(c["name"].startswith(x) for x in pre)]
    say(f"{len(poses)} poses")
    shapes = []

    keep = band | set(nearest)

    def pose_all(doc):
        """Every judged pose's band and top vertices (three poses a mesh_do run: each reply holds every vertex)."""
        out = {}
        for i in range(0, len(poses), 3):
            chunk = poses[i:i + 3]
            cmds = []
            for c in chunk:
                cmds.append(dict(c, command="set_clip"))
                cmds.append({"command": "sample_clip", "name": c["name"], "time": 0})
            replies = mesh_do(a.mesh_do, doc, cmds)
            for c, rep in zip(chunk, replies[1::2]):
                out[c["name"]] = {r["id"]: np.array(r["position"]) for r in rep["vertices"] if r["id"] in keep}
        return out

    def judge(posed):
        return {n: (stretch(p, skin_edges, rest_len), stretch(p, top_edges, rest_len)) for n, p in posed.items()}

    def family(scores):
        fam = {}
        for n, (s, t) in scores.items():
            f = n.split("@")[0]
            fam[f] = max(fam.get(f, (0, 0)), (s, t))
        return " ".join(f"{f} {s:.3f}/{t:.3f}" for f, (s, t) in sorted(fam.items()))
    cur = os.path.join(work, "cur.gmesh")
    with open(a.doc, "rb") as src, open(cur, "wb") as dst:
        dst.write(src.read())
    posed = pose_all(cur)
    scores = judge(posed)
    worst = max(max(v) for v in scores.values())
    say(f"before: worst {worst:.3f}; {family(scores)}")
    by_name = {c["name"]: c for c in poses}
    used = {}
    skip = set()
    for rnd in range(a.rounds):
        left = [n for n in scores if n not in skip]
        if not left:
            break
        name = max(left, key=lambda n: max(scores[n]))
        if max(scores[name]) <= a.max:
            say(f"round {rnd}: every pose within {a.max}")
            break
        p = posed[name]
        loc = local_rot(by_name[name])
        # The posed normals of the band (area-weighted face normals).
        normals = {}
        for c in faces:
            if not all(v in p for v in c):
                continue
            pts = [p[v] for v in c]
            fn = sum(np.cross(pts[k] - pts[0], pts[k + 1] - pts[0]) for k in range(1, len(c) - 1))
            for v in c:
                normals[v] = normals.get(v, 0) + fn
        normals = {v: n / (np.linalg.norm(n) + 1e-30) for v, n in normals.items()}
        moved = relax(p, rest_len, band_edges, [v for v in free if v in normals], normals, a.max)
        delta = {v: moved[v] - p[v] for v in moved}
        delta.update({v: delta[nearest[v]] for v in nearest if nearest[v] in delta})
        # The top over it: moved with its skin, then relaxed on its own edges (its border rows stay).
        shifted = {v: p[v] + delta.get(v, 0.0) for v in nearest}
        top_free = [v for v in nearest if v in normals and v not in top_border]
        top_moved = relax({**p, **shifted}, rest_len, top_band_edges, top_free, normals, a.max)
        delta.update({v: top_moved[v] - p[v] for v in top_moved})
        rp = {**p, **{v: p[v] + d for v, d in delta.items()}}
        ws = max(skin_edges, key=lambda e: np.linalg.norm(rp[e[0]] - rp[e[1]]) / rest_len[e])
        say(f"  relaxed in the pose: skin {stretch(rp, skin_edges, rest_len):.3f} top {stretch(rp, top_edges, rest_len):.3f}; worst skin edge {ws} free {[v in free for v in ws]} weights {[{k: round(x, 2) for k, x in weights[v].items()} for v in ws]}")
        # The driver: the neck bone and axis that turns furthest in the pose (a new trigger only well past an old one).
        cands = []
        for bone, kind, axis in DRIVERS:
            ang = axis_angle(loc.get(bone, np.eye(3)), axis)
            key = (bone, kind, np.sign(ang))
            if abs(ang) < 3.0 or (key in used and abs(ang) < 1.25 * max(used[key])):
                continue
            cands.append((abs(ang), bone, kind, axis, ang))
        if not cands:
            say(f"round {rnd}: {name}: no free driver; left out")
            skip.add(name)
            continue
        _, bone, kind, axis, ang = max(cands)
        r_parent = world_rot(bones, loc, bones[bone])
        deltas = {str(v): [round(float(x), 6) for x in r_parent.T @ d] for v, d in delta.items() if np.linalg.norm(d) > 2e-5}
        sname = f"skel4_neck_{bone}_{kind}_{'p' if ang > 0 else 'n'}{abs(ang):.0f}"
        shape = {"command": "add_corrective_shape", "name": sname, "bone": bone, "axis": list(axis), "trigger_deg": round(ang, 3), "falloff_deg": round(abs(ang), 3), "deltas": deltas}
        trial = os.path.join(work, f"trial_{rnd}.gmesh")
        with open(cur, "rb") as src, open(trial, "wb") as dst:
            dst.write(src.read())
        mesh_do(a.mesh_do, trial, [shape], save=True)
        t_posed = pose_all(trial)
        t_scores = judge(t_posed)
        t_worst = max(max(v) for v in t_scores.values())
        say(f"round {rnd}: {name} ({max(scores[name]):.3f}) -> shape {sname}, {len(deltas)} vertices, largest move {max(np.linalg.norm(d) for d in delta.values()) * 1000:.1f} mm; worst {worst:.3f} -> {t_worst:.3f}")
        t_named = max(t_scores[name])
        if t_worst > worst + 1e-4 or t_named >= max(scores[name]) - 1e-3:
            say(f"  not kept ({name} {t_named:.3f}); left out")
            skip.add(name)
            continue
        used.setdefault((bone, kind, np.sign(ang)), []).append(abs(ang))
        os.replace(trial, cur)
        shapes.append(sname)
        posed, scores, worst = t_posed, t_scores, t_worst
    say(f"after: worst {worst:.3f}; {family(scores)}")
    say(f"shapes: {shapes}")
    with open(cur, "rb") as src, open(a.out, "wb") as dst:
        dst.write(src.read())
    return 0


if __name__ == "__main__":
    sys.exit(main())
