"""Carry a template change onto a body that already holds the template.

Compares two saved template documents (old and new, same vertex ids), matches each
moved template vertex to the nearest body vertex in the named part (after the placement
transform), and writes a mesh_do step list that moves those body vertices by the change.
Use it after a template fix so the body keeps its own edits elsewhere.
"""
import argparse
import json
import math


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("old", help="old template document (JSON), for example assets/templates/base_head.json before the fix")
    ap.add_argument("new", help="new template document (JSON) with the same vertex ids")
    ap.add_argument("body", help="body document (JSON) that holds the placed template")
    ap.add_argument("out", help="step list to write (JSON, for mesh_do)")
    ap.add_argument("--part", default="head", help="body part that holds the template (default head)")
    ap.add_argument("--scale", type=float, nargs=3, default=[1.06, 1.0, 1.0], help="placement scale (default 1.06 1 1, soldier v2)")
    ap.add_argument("--offset", type=float, nargs=3, default=[0.0, 1.535, 0.0599], help="placement offset in metres (default 0 1.535 0.0599, soldier v2)")
    ap.add_argument("--match", type=float, default=0.006, help="largest match distance in metres (default 0.006)")
    a = ap.parse_args()

    old = {v[0]: v[1:] for v in json.load(open(a.old))["mesh"]["vertices"]}
    new = {v[0]: v[1:] for v in json.load(open(a.new))["mesh"]["vertices"]}
    body = json.load(open(a.body))["mesh"]
    part = set(next(p["vertices"] for p in body["parts"] if p["name"] == a.part))
    bv = {v[0]: v[1:] for v in body["vertices"] if v[0] in part}

    cmds = []
    used = set()
    skipped = 0
    for t, p in old.items():
        if t not in new:
            continue
        d = [(new[t][k] - p[k]) * a.scale[k] for k in range(3)]
        if math.dist(d, [0.0, 0.0, 0.0]) < 1e-6:
            continue
        placed = [p[k] * a.scale[k] + a.offset[k] for k in range(3)]
        b, dist = min(((b, math.dist(q, placed)) for b, q in bv.items()), key=lambda x: x[1])
        if dist > a.match or b in used:
            skipped += 1
            continue
        used.add(b)
        cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [b]})
        cmds.append({"command": "select_move", "delta": d})
    json.dump(cmds, open(a.out, "w"))
    print(f"moved {len(used)} body vertices, skipped {skipped}")


if __name__ == "__main__":
    main()
