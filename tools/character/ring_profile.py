"""ring_profile.py: write one mesh_do command list that scales the rings of a limb by a profile.

A limb made by a `lathe` keeps its rings. This groups the part's vertices on one side into rings
by their distance along the limb axis, and for each ring writes a `select` (vertex ids) and a
`select_scale` in the ring's own frame (axis, side, front) about the ring centroid. The profile
gives, at each axis distance, the side and front factors and an optional push along the side
or front direction. Factors between profile points are interpolated. One list is one intent:
read the render after it.
"""
import argparse
import json
import math

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("document", help="mesh document JSON")
parser.add_argument("--part", required=True, help="part whose rings to scale")
parser.add_argument("--side", choices=["+x", "-x"], default="+x", help="which half (default +x)")
parser.add_argument("--start", type=float, nargs=3, required=True, help="axis start point (x y z)")
parser.add_argument("--end", type=float, nargs=3, required=True, help="axis end point (x y z)")
parser.add_argument("--front", type=float, nargs=3, default=[0, 0, 1], help="the 'front' direction before it is made square to the axis (default +z)")
parser.add_argument("--ring", type=float, default=0.006, help="ring grouping width along the axis (m)")
parser.add_argument("--profile", required=True,
                    help='JSON list of [t, side_factor, front_factor, side_push, front_push]; t is the axis distance in m')
parser.add_argument("--chunk", type=int, default=0,
                    help="group rings by vertex id order in chunks of this size (a lathe makes its rings in id order); 0 groups by axis distance")
parser.add_argument("--max-t", type=float, default=1e9, help="leave vertices beyond this axis distance alone")
parser.add_argument("--out", required=True, help="output command list JSON")
args = parser.parse_args()

d = json.load(open(args.document))["mesh"]
V = {v[0]: v[1:] for v in d["vertices"]}
part = next(p for p in d["parts"] if p["name"] == args.part)
sign = 1 if args.side == "+x" else -1
ids = [i for i in part["vertices"] if i in V and V[i][0] * sign > 0]


def sub(a, b):
    return [a[k] - b[k] for k in range(3)]


def dot(a, b):
    return sum(a[k] * b[k] for k in range(3))


def norm(a):
    n = math.sqrt(dot(a, a))
    return [x / n for x in a]


def cross(a, b):
    return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]


axis = norm(sub(args.end, args.start))
f0 = args.front
front = norm(sub(f0, [axis[k] * dot(f0, axis) for k in range(3)]))
side = cross(front, axis)
prof = sorted(json.loads(args.profile))


def at(t):
    if t <= prof[0][0]:
        return prof[0][1:]
    for a, b in zip(prof, prof[1:]):
        if a[0] <= t <= b[0]:
            w = (t - a[0]) / (b[0] - a[0])
            return [a[k] + w * (b[k] - a[k]) for k in range(1, 5)]
    return prof[-1][1:]


ts = sorted((dot(sub(V[i], args.start), axis), i) for i in ids)
ts = [(t, i) for t, i in ts if t <= args.max_t]
rings = []
if args.chunk:
    by_id = sorted(ts, key=lambda x: x[1])
    rings = [by_id[k:k + args.chunk] for k in range(0, len(by_id), args.chunk)]
for t, i in ([] if args.chunk else ts):
    if rings and t - rings[-1][-1][0] <= args.ring:
        rings[-1].append((t, i))
    else:
        rings.append([(t, i)])
cmds = []
for group in rings:
    ring = [i for _, i in group]
    t = sum(t for t, _ in group) / len(group)
    c = [sum(V[i][k] for i in ring) / len(ring) for k in range(3)]
    fs, ff, ps, pf = at(t)
    cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": ring})
    if abs(fs - 1) > 1e-4 or abs(ff - 1) > 1e-4:
        cmds.append({"command": "select_scale", "axes": [axis, side, front], "factor": [1, fs, ff], "pivot": c})
    if abs(ps) > 1e-6 or abs(pf) > 1e-6:
        cmds.append({"command": "select_move", "delta": [side[k] * ps + front[k] * pf for k in range(3)]})
json.dump(cmds, open(args.out, "w"))
print(f"{len(rings)} rings, {len(ids)} vertices, side axis {[round(x, 3) for x in side]}, front {[round(x, 3) for x in front]} -> {args.out}")
