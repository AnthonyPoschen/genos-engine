#!/usr/bin/env python3
"""Carry the head-template refit (#567, the ear-root fold) into the dressed,
bound soldier (soldier rig round 5).

`tools/character/soldier_s1/85_head_ear_root_refit.sh` swaps the body's head
for the fixed template. The dressed document holds the same body, bound and
dressed, so it takes the same swap here, and what the swap loses is put
back:

1. Delete the old head, the eyeballs and the top row of the neck bridge
   (as soldier_s1/head_v2_swap.py), add the template at the same place, and
   bridge its neck ring to the neck's ring only (the dressed document has
   other open edges: every garment edge).
2. Weights: each new vertex takes the weights of the nearest old head
   vertex; the ears and the eyes go on `head` alone; `neck` fades out of
   the head over SKULL_FADE above C1 (skills/humanoid/RIG.md, "The skull
   does not bend").
3. `ear_tuck` again, as soldier_s2/regions.py makes it: each ear vertex
   folds toward the head (TUCK of its height over the root plane over
   1.68 m, none under 1.66 m), except where the hair lies over the ear,
   fading in over 10 mm from a vertex that stays.
The helmet and eyewear sockets are on the `head` bone, not on head
vertices, so they stay.

Usage (from the repository root):
  python3 -I tools/character/soldier_rig5/head_refit.py DOC.gmesh OUT.gmesh [--work DIR]
"""
import argparse
import json
import os
import subprocess
import sys

import numpy as np
from scipy.spatial import cKDTree

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, Surface, load  # noqa: E402

MESH_DO = "target/release/examples/mesh_do"
AT = [0, 1.535, 0.0599]
C1 = 1.622  # the head bone's head (atlas)
SKULL_FADE = 0.03
ROOT_X = 0.075
TUCK = 0.6


def mesh_do(doc, cmds, save_doc=False):
    path = doc + ".cmds.json"
    json.dump(cmds, open(path, "w"))
    r = subprocess.run([MESH_DO, doc, path, "--full"] + ([] if save_doc else ["--no-save"]), capture_output=True, text=True)
    os.remove(path)
    if r.returncode != 0:
        sys.exit(r.stderr[-3000:] + r.stdout[-1000:])
    return json.loads(r.stdout[: r.stdout.rindex("}") + 1], strict=False)["replies"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("out")
    ap.add_argument("--work", default="genos-debug/soldier/rig5/head")
    a = ap.parse_args()
    os.makedirs(a.work, exist_ok=True)
    stem = os.path.splitext(os.path.basename(a.out))[0]
    g = os.path.join(a.work, stem + ".gmesh")
    j = os.path.join(a.work, stem + ".json")
    subprocess.run(["cp", a.doc, g], check=True)
    mesh_do(g, [{"command": "save", "path": j}])
    old = Doc(load(j))
    head = old.under("head")
    ring = old.parts["neck_ring"]
    eyes = old.parts["eyeball_l"] | old.parts["eyeball_r"]
    old_head = [f for f, c in old.faces.items() if all(v in head for v in c)]
    eye_f = [f for f, c in old.faces.items() if all(v in eyes for v in c)]
    bridge = [f for f, c in old.faces.items() if sum(v in ring for v in c) >= 2 and not all(v in head for v in c)]
    assert len(bridge) == 28, len(bridge)
    neck_loop = sorted({v for f in bridge for v in old.faces[f]} - head)
    old_ids = sorted(head - eyes)
    old_tree = cKDTree(np.array([old.pos[v] for v in old_ids]))
    heads = list(dict.fromkeys([n for n, p in old.parent.items() if p == "head"] + ["head", "eyeball_l", "eyeball_r"]))
    cmds = [{"command": "select", "mode": "face", "by": "ids", "faces": sorted(set(old_head + eye_f + bridge))}, {"command": "select_delete"}]
    cmds += [{"command": "remove_part", "name": n} for n in heads]
    cmds += [{"command": "add_template", "kind": "head", "part": "head", "at": AT}, {"command": "set_part_parent", "name": "head", "parent": "body"},
             {"command": "save", "path": j}]
    mesh_do(g, cmds, save_doc=True)
    doc = load(j)
    d = Doc(doc)
    new_head = d.under("head")
    # The template's open ring: edges of head faces used once.
    from collections import Counter
    ec = Counter()
    for f, c in d.faces.items():
        if all(v in new_head for v in c):
            for i in range(len(c)):
                e = (min(c[i], c[(i + 1) % len(c)]), max(c[i], c[(i + 1) % len(c)]))
                ec[e] += 1
    head_loop = sorted({v for e, n in ec.items() if n == 1 for v in e})
    assert len(head_loop) == 28, len(head_loop)
    # Weights.
    W = d.weights
    ears = set()
    for n in ("ear_l", "ear_r"):
        ears |= d.under(n)
    new_eyes = d.under("eyeball_l") | d.under("eyeball_r")
    for v in new_head:
        p = d.pos[v]
        if v in ears or v in new_eyes:
            W[v] = [["head", 1.0]]
            continue
        _, k = old_tree.query(p)
        w = dict(old.weights[old_ids[k]])
        # The skull does not bend: neck fades out over SKULL_FADE above C1.
        t = float(np.clip((p[1] - C1) / SKULL_FADE, 0, 1))
        if t > 0:
            nk = w.get("neck", 0.0) * (1 - t)
            moved = w.get("neck", 0.0) - nk
            w["neck"] = nk
            w["head"] = w.get("head", 0.0) + moved
        s = sum(x for x in w.values() if x > 1e-6)
        W[v] = [[b, x / s] for b, x in sorted(w.items(), key=lambda t: -t[1]) if x > 1e-6][:4]
    doc["mesh"]["weights"] = [[v, W[v]] for v in sorted(W)]
    json.dump(doc, open(j, "w"))
    # Bridge the two rings, then ear_tuck.
    hair = Surface(d.tris(d.part_faces("hair"))) if "hair" in d.parts else None
    tuck = [{"command": "select", "mode": "vertex", "by": "ids", "vertices": head_loop + neck_loop}, {"command": "loop_bridge", "segments": 1},
            {"command": "checkpoint", "name": "before_ear_tuck"}]
    moved = 0
    for side, sgn in (("ear_l", 1.0), ("ear_r", -1.0)):
        ks = sorted(d.under(side))
        stays = set()
        if hair is not None:
            for k in ks:
                o = np.array([sgn * 0.3, d.pos[k][1], d.pos[k][2]])
                if hair.ray(o, np.array([-sgn, 0.0, 0.0]), 0.3) is not None:
                    stays.add(k)
        stay = np.array([d.pos[k] for k in sorted(stays)])
        for k in ks:
            x = d.pos[k][0]
            h = sgn * x - ROOT_X
            if h <= 0 or k in stays:
                continue
            wy = float(np.clip((d.pos[k][1] - 1.66) / 0.02, 0, 1))
            if len(stay):
                wy *= float(np.clip(np.min(np.linalg.norm(stay - d.pos[k], axis=1)) / 0.010, 0, 1))
            nh = h * (1 - wy * (1 - TUCK))
            if nh >= h:
                continue
            tuck += [{"command": "select", "mode": "vertex", "by": "ids", "vertices": [k]}, {"command": "select_move", "delta": [round(float(sgn * (ROOT_X + nh) - x), 7), 0.0, 0.0]}]
            moved += 1
    tuck += [{"command": "record_slot_shape", "name": "ear_tuck", "base": "before_ear_tuck"}, {"command": "save", "path": g}]
    # mesh_do takes at most 1024 commands a run: run the list in parts, saving between them.
    for i in range(0, len(tuck), 1000):
        mesh_do(j, tuck[i:i + 1000], save_doc=True)
    print(f"head: {len(new_head)} vertices (was {len(head)}), rings {len(head_loop)}+{len(neck_loop)} bridged, ear_tuck {moved} vertices")
    if os.path.abspath(g) != os.path.abspath(a.out):
        subprocess.run(["cp", g, a.out], check=True)
        os.remove(g)
    for p in (j, j + ".history.json"):
        if os.path.exists(p):
            os.remove(p)


if __name__ == "__main__":
    main()
