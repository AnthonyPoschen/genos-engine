"""Soldier skeleton round 3: every humanoid clip key past its bone's limit,
the anchored chest included (genos-assets skips a `model_space` bone), and
the turn each chain solve left off.

    python3 -I tools/character/soldier_skel3/limit_probe.py [FILES...] [--resplit] [--slack 0.05]

--resplit  merge the split tracks and solve them again with rig.py
           `solve_chain` first (in memory; the files do not change)
--slack    degrees past a limit that count (default 0.05, as genos-assets)

Prints one line per clip with a key past a limit (the worst key per bone),
then `PASS` or `FAIL` and the count.
"""
import argparse
import glob
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
sys.path.insert(0, os.path.join(HERE, ".."))
import joint_limits as jl  # noqa: E402
from rig import Skeleton  # noqa: E402


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("files", nargs="*")
    ap.add_argument("--resplit", action="store_true")
    ap.add_argument("--slack", type=float, default=0.05)
    a = ap.parse_args()
    path = os.path.join(ROOT, "assets", "rigs", "humanoid.skeleton")
    sk, lim = Skeleton(path), jl.Skeleton.load(path)
    files = a.files or sorted(glob.glob(os.path.join(ROOT, "assets", "anims", "humanoid*.clips")))
    bad = 0
    left_worst = 0.0
    for f in files:
        doc = json.load(open(f))
        if doc.get("skeleton", {}).get("key") != sk.key:
            continue
        for clip in doc["clips"]:
            if a.resplit:
                clip = sk.split_clip(sk.merge_clip(clip))
                lo = sk.clip_left_off.get(clip["name"], {})
                if any(v > 0.05 for v in lo.values()):
                    print(f"LEFT {os.path.basename(f)}:{clip['name']} " + " ".join(f"{k} {v:.1f}" for k, v in lo.items()))
                    left_worst = max([left_worst] + list(lo.values()))
            worst = {}
            for t in clip["tracks"]:
                if lim.limit(t["bone"]) is None:
                    continue
                for k in t["keys"]:
                    e = lim.excess(t["bone"], jl.qeuler(k.get("rotation", (0, 0, 0))))
                    if e > a.slack and e > worst.get(t["bone"], (0, 0))[0]:
                        worst[t["bone"]] = (e, k["time"])
            if worst:
                bad += len(worst)
                ms = set(clip.get("model_space", []))
                print(f"{os.path.basename(f)}:{clip['name']} " + " ".join(f"{b}{'(ms)' if b in ms else ''} {e:.1f}@{t:.2f}" for b, (e, t) in sorted(worst.items())))
    print(f"{'PASS' if bad == 0 else 'FAIL'} past-limit bones {bad}; worst left off {left_worst:.2f} deg")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
