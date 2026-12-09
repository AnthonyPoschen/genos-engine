#!/usr/bin/env python3
"""Report on a bound body's skin weights: influences, sums, and bleed.

Usage (from the repository root):
  python3 -I tools/character/soldier_s3a/weights_report.py BOUND.json [--limit 0.01]

Prints PASS or FAIL per check; exit 1 on a FAIL.
- influences: at most 4 per vertex, each vertex sums to 1.
- finger bleed: a vertex of finger part hand_<s>_<f> takes at most --limit
  in all from another finger's bones (the palm and the hand bone are allowed).
- side bleed: a vertex of leg_l / arm_l / hand_l takes at most --limit from
  a bone of the other side (inner-thigh bleed), and the same for _r.
- eyes: the eyeballs are on head alone.
- ears: every ear vertex (ear_l, ear_r) is on head alone.
- mirror: each vertex and its x-mirror carry mirrored weights within 1e-6.
"""
import argparse
import json
import sys
from collections import defaultdict

import numpy as np

FINGERS = ["thumb", "index", "middle", "ring", "pinky"]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("bound")
    ap.add_argument("--limit", type=float, default=0.01)
    args = ap.parse_args()
    mesh = json.load(open(args.bound))["mesh"]
    parts = {p["name"]: set(p["vertices"]) for p in mesh["parts"]}
    weights = defaultdict(dict)
    for row in mesh["weights"]:
        vid, infl = row[0], row[1]
        for i in infl:
            if isinstance(i, dict):
                weights[vid][i["bone"]] = i["weight"]
            else:
                weights[vid][i[0]] = i[1]
    ok = True
    most = max(len(w) for w in weights.values())
    worst_sum = max(abs(sum(w.values()) - 1) for w in weights.values())
    unweighted = len({v[0] for v in mesh["vertices"]} - set(weights))
    good = most <= 4 and worst_sum < 1e-6 and unweighted == 0
    print(("PASS " if good else "FAIL ") + f"influences: at most {most} a vertex, sums off by at most {worst_sum:.1e}, {unweighted} unweighted")
    ok &= good

    for s in "lr":
        worst = (0.0, None, None)
        count = 0
        for f in FINGERS:
            mine = {f"{f}_{k}_{s}" for k in (1, 2, 3)}
            others = {f"{g}_{k}_{s}" for g in FINGERS if g != f for k in (1, 2, 3)}
            for v in parts[f"hand_{s}_{f}"]:
                bleed = sum(w for b, w in weights[v].items() if b in others)
                if bleed > args.limit:
                    count += 1
                if bleed > worst[0]:
                    worst = (bleed, v, f)
        good = count == 0
        print(("PASS " if good else "FAIL ") + f"finger bleed {s}: {count} vertices over {args.limit}; worst {worst[0]:.3f} (vertex {worst[1]}, {worst[2]})")
        ok &= good

    for s, o in (("l", "r"), ("r", "l")):
        count = 0
        worst = (0.0, None)
        for part in (f"leg_{s}", f"arm_{s}", f"hand_{s}"):
            for v in parts[part]:
                bleed = sum(w for b, w in weights[v].items() if b.endswith("_" + o))
                if bleed > args.limit:
                    count += 1
                if bleed > worst[0]:
                    worst = (bleed, v)
        good = count == 0
        print(("PASS " if good else "FAIL ") + f"side bleed into {s}: {count} vertices over {args.limit}; worst {worst[0]:.3f} (vertex {worst[1]})")
        ok &= good

    eyes = parts.get("eyeball_l", set()) | parts.get("eyeball_r", set())
    off = [v for v in eyes if weights[v].get("head", 0) < 1 - 1e-9]
    print(("PASS " if not off else "FAIL ") + f"eyes: {len(eyes) - len(off)} of {len(eyes)} eyeball vertices on head alone")
    ok &= not off

    ears = parts.get("ear_l", set()) | parts.get("ear_r", set())
    least = min((weights[v].get("head", 0) for v in ears), default=1.0)
    off = [v for v in ears if weights[v].get("head", 0) < 1 - 1e-9]
    print(("PASS " if not off else "FAIL ") + f"ears: {len(ears) - len(off)} of {len(ears)} ear vertices on head alone (least head {least:.3f})")
    ok &= not off

    ids = [v[0] for v in mesh["vertices"]]
    xyz = np.array([v[1:4] for v in mesh["vertices"]])
    swap = lambda b: b[:-2] + ("_r" if b.endswith("_l") else "_l") if b.endswith(("_l", "_r")) else b  # noqa: E731
    worst, unpaired = 0.0, 0
    for n, vid in enumerate(ids):
        gap = np.linalg.norm(xyz - xyz[n] * (-1.0, 1.0, 1.0), axis=1)
        if gap.min() > 1e-6:
            unpaired += 1
            continue
        twin = ids[int(gap.argmin())]
        mine = {swap(b): w for b, w in weights[vid].items()}
        theirs = weights[twin]
        for b in set(mine) | set(theirs):
            worst = max(worst, abs(mine.get(b, 0) - theirs.get(b, 0)))
    good = worst < 1e-6 and unpaired == 0
    print(("PASS " if good else "FAIL ") + f"mirror: largest weight difference to the x-mirror vertex {worst:.1e}, {unpaired} vertices with no mirror")
    ok &= good

    # Share of the body each bone takes, for a glance.
    share = defaultdict(float)
    for w in weights.values():
        for b, x in w.items():
            share[b] += x
    zero = [b["name"] for b in mesh["bones"] if share[b["name"]] < 1e-9]
    print(f"   bones with no weight: {', '.join(zero) if zero else 'none'}")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
