"""Soldier skeleton round 3: the neck chain's weights by place and in order
(chest, neck_1, neck_2, head). skel2 left skin under the jaw on head 0.55
and neck_1 0.28 (and chest 0.11): a turn of neck_2 then pulled it between
two bones that are not neighbours, and the edge stretched 1.32 times.

    python3 -I tools/character/soldier_skel3/neck_weights.py DOC.json [--tilt 0.5] [--zone 1.40,1.72]

DOC.json  a bound document saved as JSON by mesh_do (changed in place)

Rules, on every soft vertex (not the helmet, the eyewear, the eyes, the
ears, the plates) between the --zone heights that has a neck-bone weight:
1. By place: the vertex's chain weight (its chest, neck_1, neck_2 and head
   weights summed) goes to two neighbouring chain bones by its height on a
   plane that leans forward (--tilt m up per m forward of the neck's axis:
   the skin under the jaw counts as high as the upper neck). KNOTS are the
   heights where it is all chest, all neck_1, all neck_2, all head. The new
   weights fade in over FADE inside the zone's ends. A vertex all on the
   head keeps its weights.
2. In order: while a vertex's chain bones have a gap, the end bone farther
   from their weighted mean place (chest 0, neck_1 1, neck_2 2, head 3)
   moves its weight one bone toward it. Other bones' weights are kept.
The rules read the place's height and depth only, so a mirror-exact input
stays mirror exact. Prints the vertices changed and the gaps before and after.
"""
import argparse
import json
import os
import sys

import numpy as np

CHAIN = ("chest", "neck_1", "neck_2", "head")
# Heights (m, on the leaning plane) where the weight is all chest, all neck_1, all neck_2 and all head
# (the soldier's joints: C7 1.53, C3/C4 1.587, the head 1.622; skel3 measured: a blend over 5 cm
# a step left the reload's jaw skin at 1.33, over 9 to 13 cm at 1.19). NECK_KNOTS overrides them (a trial).
KNOTS = tuple(float(x) for x in os.environ.get("NECK_KNOTS", "1.46,1.55,1.65,1.78").split(","))
AXIS_Z = 0.04  # the neck's axis, front to back (m)
FADE = 0.025
RIGID = ("helmet", "eyewear", "eyeball_l", "eyeball_r", "ear", "plate_front", "plate_back", "carrier_front", "carrier_back", "back")


def gap(w):
    on = [i for i, b in enumerate(CHAIN) if w.get(b, 0.0) > 1e-4]
    return (max(on) - min(on) + 1 - len(on)) if on else 0


def in_order(w):
    """While the chain bones a vertex is on have a gap, the end bone farther
    from their weighted mean place moves its weight one bone toward it."""
    w = dict(w)
    while gap(w) > 0:
        on = [i for i, b in enumerate(CHAIN) if w.get(b, 0.0) > 1e-4]
        tot = sum(w.get(CHAIN[i], 0.0) for i in on)
        u = sum(i * w.get(CHAIN[i], 0.0) for i in on) / tot
        lo, hi = min(on), max(on)
        i, to = (lo, lo + 1) if u - lo > hi - u else (hi, hi - 1)
        w[CHAIN[to]] = w.get(CHAIN[to], 0.0) + w.pop(CHAIN[i])
    return w


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("doc")
    ap.add_argument("--tilt", type=float, default=0.5)
    ap.add_argument("--zone", default="1.40,1.72")
    a = ap.parse_args()
    z0, z1 = (float(x) for x in a.zone.split(","))
    doc = json.load(open(a.doc))
    m = doc["mesh"]
    xyz = {v[0]: v[1:4] for v in m["vertices"]}
    rigid = set()
    for p in m["parts"]:
        if p["name"].startswith(RIGID):
            rigid |= set(p["vertices"])
    changed, gaps_before, gaps_after, moved = 0, 0, 0, 0.0
    for e in m["weights"]:
        v = e[0]
        x, y, z = xyz.get(v, (0.0, 0.0, 0.0))
        if v in rigid or not (z0 <= y <= z1):
            continue
        w = {b: q for b, q in e[1]}
        if not any(b in w for b in CHAIN[1:3]):
            continue
        before = dict(w)
        gaps_before += gap(w) > 0
        # 1. By place.
        if w.get("head", 0.0) < 0.999:
            h = y + a.tilt * (z - AXIS_Z)
            u = float(np.interp(h, KNOTS, range(len(CHAIN))))
            tot = sum(w.get(b, 0.0) for b in CHAIN)
            lo = int(np.floor(u))
            hi = min(lo + 1, len(CHAIN) - 1)
            f = u - lo
            want = {b: 0.0 for b in CHAIN}
            want[CHAIN[lo]] += tot * (1 - f)
            want[CHAIN[hi]] += tot * f
            t = min(1.0, (y - z0) / FADE, (z1 - y) / FADE)
            k = t * t * (3 - 2 * t)
            for b in CHAIN:
                w[b] = (1 - k) * w.get(b, 0.0) + k * want[b]
        # 2. In order.
        w = in_order({b: q for b, q in w.items() if q > 1e-7})
        kept = sorted(((b, q) for b, q in w.items() if q > 1e-7), key=lambda t_: -t_[1])
        if len(kept) > 4:
            # Five bones: the smallest chain bone goes to its neighbour toward the chain's middle, then in order again.
            small = min((t_ for t_ in kept if t_[0] in CHAIN), key=lambda t_: t_[1])
            i = CHAIN.index(small[0])
            on = [k_ for k_, b in enumerate(CHAIN) if w.get(b, 0.0) > 0]
            to = CHAIN[i + 1] if i < np.mean(on) else CHAIN[i - 1]
            w[to] = w.get(to, 0.0) + w.pop(small[0])
            w = in_order(w)
            kept = sorted(((b, q) for b, q in w.items() if q > 1e-7), key=lambda t_: -t_[1])
        kept = kept[:4]
        total = sum(q for _, q in kept)
        new = {b: q / total for b, q in kept}
        gaps_after += gap(new) > 0
        d = max(abs(new.get(b, 0.0) - before.get(b, 0.0)) for b in set(new) | set(before))
        if d > 1e-9:
            changed += 1
            moved = max(moved, d)
            e[1] = [[b, q] for b, q in new.items()]
    json.dump(doc, open(a.doc, "w"), separators=(",", ":"))
    print(f"neck weights: {changed} vertices changed (largest weight change {moved:.2f}); vertices with a gap in the chain {gaps_before} -> {gaps_after}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
