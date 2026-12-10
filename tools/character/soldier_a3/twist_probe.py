#!/usr/bin/env python3
"""The torso's twist at each key of baked clips (soldier v2 A3, round 5).

Usage (from the repository root):
  python3 -I tools/character/soldier_a3/twist_probe.py [--clips NAMES] [--skeleton PATH] BAKED

BAKED       the baked clips (`a_production_animator_bakes_the_render_clips`
            writes genos-debug/soldier/a3/baked/humanoid_baked.clips)
--clips     comma-separated clip names (default aim_grid,fire,reload)
--skeleton  the rig (default assets/rigs/humanoid.skeleton)

The twist has one definition, the one the gates use (`torso` in
crates/scene-program/src/mesh_snapshot_gates.rs, `twists` in body.py): the
child's turn on its parent, twist part about the child's rest bone direction.
Columns: the pelvis on the root, the spine on the pelvis, the chest on the
spine, the chest on the pelvis (the waist: the gate's limit is 20), the chest
on the root, all about their bone; then the waist about the spine bone, and the
keys' Euler y (a key's Euler y is not a twist: do not gate on it). It prints
the worst of each column per clip.
"""
import argparse
import json
import math


def qmul(a, b):
    ax, ay, az, aw = a
    bx, by, bz, bw = b
    return (aw * bx + ax * bw + ay * bz - az * by, aw * by - ax * bz + ay * bw + az * bx, aw * bz + ax * by - ay * bx + az * bw, aw * bw - ax * bx - ay * by - az * bz)


def axis_turn(ax, deg):
    h = math.radians(deg) / 2
    s = math.sin(h)
    return (ax[0] * s, ax[1] * s, ax[2] * s, math.cos(h))


def euler_q(e):
    """A clip key's turn: Rz . Ry . Rx, as the mesh kernel builds it."""
    return qmul(qmul(axis_turn((0, 0, 1), e[2]), axis_turn((0, 1, 0), e[1])), axis_turn((1, 0, 0), e[0]))


def conj(q):
    return (-q[0], -q[1], -q[2], q[3])


def twist(rel, ax):
    n = math.sqrt(sum(v * v for v in ax))
    a = [v / n for v in ax]
    d = 2 * math.degrees(math.atan2(rel[0] * a[0] + rel[1] * a[1] + rel[2] * a[2], rel[3]))
    return (d + 180) % 360 - 180


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("baked")
    ap.add_argument("--clips", default="aim_grid,fire,reload")
    ap.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    args = ap.parse_args()
    sk = {b["name"]: b["position"] for b in json.load(open(args.skeleton))["bones"]}

    def bone(a, b):
        return [sk[b][i] - sk[a][i] for i in range(3)]
    pelvis, spine, chest = bone("pelvis", "spine"), bone("spine", "chest"), bone("chest", "neck")
    want = args.clips.split(",")
    names = ["pel/root", "spn/pel", "chs/spn", "chs/pel", "chs/root", "waist@spn"]
    print(f"{'pose':16} " + " ".join(f"{n:>9}" for n in names) + " | euler y: pelvis spine chest")
    for clip in json.load(open(args.baked))["clips"]:
        if clip["name"] not in want:
            continue
        tr = {t["bone"]: t["keys"] for t in clip["tracks"]}
        worst = [(0.0, 0)] * len(names)
        n = len(tr["chest"])
        for i in range(n):
            q = {b: euler_q(tr[b][i]["rotation"]) for b in ("root", "pelvis", "spine", "chest")}
            w_pel = qmul(q["root"], q["pelvis"])
            w_chs = qmul(qmul(w_pel, q["spine"]), q["chest"])
            row = [twist(q["pelvis"], pelvis), twist(q["spine"], spine), twist(q["chest"], chest),
                   twist(qmul(conj(w_pel), w_chs), chest), twist(qmul(conj(q["root"]), w_chs), chest), twist(qmul(conj(w_pel), w_chs), spine)]
            worst = [max(w, (v, i), key=lambda x: abs(x[0])) for w, v in zip(worst, row)]
            if n <= 12 or i % (n // 6) == 0:
                ey = " ".join(f"{tr[b][i]['rotation'][1]:+6.1f}" for b in ("pelvis", "spine", "chest"))
                print(f"{clip['name'] + '@%03d' % i:16} " + " ".join(f"{v:+9.1f}" for v in row) + " | " + ey)
        print(f"{clip['name']} worst: " + ", ".join(f"{nm} {v:+.1f}@{i}" for nm, (v, i) in zip(names, worst)))


if __name__ == "__main__":
    main()
