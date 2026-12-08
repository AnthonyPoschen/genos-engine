"""refit_template.py: carry a template fix into a body that was built on the old template.

The body document placed a template (add_template) and then edited it. This finds each
placed template vertex in a snapshot taken right after the placement, maps it to the old
template by position (after undoing the placement transform), and writes mesh_do lists that
move the body's vertex by the template change (new minus old), carried through the
placement transform. Later edits stay on top. Lists are split to stay under 1000 commands.
"""
import argparse
import json
import math

ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
ap.add_argument("--placed", required=True, help="body snapshot right after the template was placed")
ap.add_argument("--old", required=True, help="document holding only the old template (add_template)")
ap.add_argument("--new", required=True, help="document holding only the new template (add_template)")
ap.add_argument("--at", type=float, nargs=3, default=[0, 0, 0], help="placement offset (m)")
ap.add_argument("--scale", type=float, nargs=3, default=[1, 1, 1], help="placement scale per axis, applied before the rotation")
ap.add_argument("--axis", type=float, nargs=3, default=[0, 1, 0], help="placement rotation axis")
ap.add_argument("--degrees", type=float, default=0.0, help="placement rotation angle")
ap.add_argument("--mirror-x", action="store_true", help="the placed template is the X mirror of the old/new documents")
ap.add_argument("--extra-scale", type=float, nargs=3, default=[1, 1, 1], help="a scale applied to the placed template later (per axis)")
ap.add_argument("--part", required=True, help="the placed template's part in the body")
ap.add_argument("--side", choices=["+x", "-x", "all"], default="all", help="only body vertices on this side")
ap.add_argument("--out", required=True, help="output prefix; writes PREFIX_0.json, PREFIX_1.json, ...")
ap.add_argument("--applied", help="a template document already carried into the body; the change is then new minus applied (same ids as --old and --new)")
ap.add_argument("--body", help="the current body document; with --absolute, the vertices of that part go exactly to the new template, dropping later edits")
ap.add_argument("--absolute", help="a part (for example hand_l_thumb) whose later edits fought the template change")
a = ap.parse_args()


def load(p):
    d = json.load(open(p))["mesh"]
    return {v[0]: v[1:] for v in d["vertices"]}, {p["name"]: p["vertices"] for p in d["parts"]}


def rot(v, axis, deg):
    t = math.radians(deg)
    n = math.sqrt(sum(x * x for x in axis))
    k = [x / n for x in axis]
    c, s = math.cos(t), math.sin(t)
    d = sum(k[i] * v[i] for i in range(3))
    cr = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]]
    return [v[i] * c + cr[i] * s + k[i] * d * (1 - c) for i in range(3)]


PV, PP = load(a.placed)
OV, _ = load(a.old)
NV, _ = load(a.new)
AV = load(a.applied)[0] if a.applied else None
sx = -1 if a.mirror_x else 1
ids = [i for i in PP[a.part] if i in PV]
if a.side != "all":
    sg = 1 if a.side == "+x" else -1
    ids = [i for i in ids if PV[i][0] * sg > -1e-9]
old = list(OV.items())
cmds = []
worst = 0.0
if a.absolute:
    BV, BP = load(a.body)
    ids = [i for i in ids if i in BP.get(a.absolute, []) and i in BV]
    for i in ids:
        p = [PV[i][k] - a.at[k] for k in range(3)]
        p = rot(p, a.axis, -a.degrees)
        p = [p[k] / a.scale[k] for k in range(3)]
        p[0] *= sx
        j, _ = min(old, key=lambda kv: sum((kv[1][k] - p[k]) ** 2 for k in range(3)))
        q = list(NV[j])
        q[0] *= sx
        q = [q[k] * a.scale[k] for k in range(3)]
        q = rot(q, a.axis, a.degrees)
        q = [q[k] + a.at[k] for k in range(3)]
        cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [i]})
        cmds.append({"command": "select_move", "delta": [q[k] - BV[i][k] for k in range(3)]})
    ids = []
for i in ids:
    p = [PV[i][k] - a.at[k] for k in range(3)]
    p = rot(p, a.axis, -a.degrees)
    p = [p[k] / a.scale[k] for k in range(3)]
    p[0] *= sx
    j, q = min(old, key=lambda kv: sum((kv[1][k] - p[k]) ** 2 for k in range(3)))
    worst = max(worst, math.sqrt(sum((q[k] - p[k]) ** 2 for k in range(3))))
    base = AV if a.applied else OV
    dlt = [NV[j][k] - base[j][k] for k in range(3)]
    if max(abs(x) for x in dlt) < 1e-7:
        continue
    dlt[0] *= sx
    dlt = [dlt[k] * a.scale[k] for k in range(3)]
    dlt = rot(dlt, a.axis, a.degrees)
    dlt = [dlt[k] * a.extra_scale[k] for k in range(3)]
    cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [i]})
    cmds.append({"command": "select_move", "delta": dlt})
for n, k in enumerate(range(0, len(cmds), 900)):
    json.dump(cmds[k:k + 900], open(f"{a.out}_{n}.json", "w"))
print(f"{len(ids)} placed vertices, {len(cmds) // 2} moved, worst match {worst * 1000:.3f} mm")
