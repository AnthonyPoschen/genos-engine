"""Soldier skeleton round 2: the clip generators key one `spine` and one
`neck` bone; the skeleton has spine_1 + spine_2 and neck_1 + neck_2. This
turns the humanoid clip sets from one form to the other, in place.

    python3 -I tools/character/soldier_skel2/clipsets.py merge|split [FILES...] [--skeleton S]

merge  the split bones' tracks become one-bone tracks (the generators' form):
       the key is the first bone's turn times the second's
split  one-bone tracks become the real bones' tracks (the engine's form):
       the one bone and the bone on it (chest, head) are solved as one
       chain by the skeleton's share rule inside each bone's limit
       (tools/character/soldier_a1/rig.py `Skeleton.solve_chain`, skel3);
       a `neck_curve` pseudo track bends the neck chain and is taken out

split also holds a key that a solver left past its bone's limit by at
most HOLD_MAX degrees on the limit (skel4: the clavicle's 0.1 degree
residual on the up rows, the pistol corners' thighs); a key further past
is kept and printed, so `genos-assets check` still reports it.
FILES default to assets/anims/humanoid*.clips. A split after a merge keeps
each chain's whole turn (the chest's and the head's world turn); the parts
on the bones follow the share rule, not the keys the file had.
"""
import argparse
import glob
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
from rig import Skeleton  # noqa: E402

sys.path.insert(0, os.path.join(HERE, ".."))
import joint_limits as jl  # noqa: E402

HOLD_MAX = 1.0  # degrees


def hold_keys(clip, lim):
    """Hold each key past its limit by at most HOLD_MAX on the limit. Returns
    (keys held, the worst held, the worst left past)."""
    held, worst, left = 0, 0.0, 0.0
    for t in clip["tracks"]:
        if lim.limit(t["bone"]) is None:
            continue
        for k in t["keys"]:
            if "rotation" not in k:
                continue
            q = jl.qeuler(k["rotation"])
            e = lim.excess(t["bone"], q)
            if e <= 0.0:
                continue
            if e > HOLD_MAX:
                left = max(left, e)
                continue
            k["rotation"] = [round(float(v), 4) for v in jl.euler_of_matrix(jl.qmatrix(lim.clamp(t["bone"], q)))]
            held, worst = held + 1, max(worst, e)
    return held, worst, left


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("what", choices=["merge", "split"])
    ap.add_argument("files", nargs="*")
    ap.add_argument("--skeleton", default=os.path.join(ROOT, "assets", "rigs", "humanoid.skeleton"))
    a = ap.parse_args()
    sk = Skeleton(a.skeleton)
    if not sk.virtual:
        print("the skeleton has no split bones")
        return 1
    files = a.files or sorted(glob.glob(os.path.join(ROOT, "assets", "anims", "humanoid*.clips")))
    # The clips an anchored layer or the aim grid plays key the anchor in model space.
    anim = json.load(open(os.path.join(ROOT, "assets", "anims", "humanoid.anim")))
    model = {}
    for layer in anim.get("layers", []):
        anchor = layer.get("anchor") or ("chest" if layer.get("aim") else None)
        if not anchor:
            continue
        names = [s["clip"] for s in layer.get("graph", {}).get("states", [])]
        aim = layer.get("aim") or {}
        names += [c for row in aim.get("clips", []) for c in row] + ([aim["reference"]] if aim.get("reference") else [])
        for n in names:
            model.setdefault(n, set()).add(anchor)
    for path in files:
        doc = json.load(open(path))
        if doc.get("skeleton", {}).get("key") != sk.key:
            continue
        change = sk.merge_clip if a.what == "merge" else sk.split_clip
        doc["clips"] = [change(c) for c in doc["clips"]]
        if a.what == "split":
            lim = jl.Skeleton.load(a.skeleton)
            for c in doc["clips"]:
                if c["name"] in model:
                    c["model_space"] = sorted(model[c["name"]])
                held, worst, left = hold_keys(c, lim)
                if held or left:
                    print(f"hold {os.path.basename(path)}:{c['name']}: {held} keys held on their limit (worst {worst:.2f} deg past); worst left past {left:.2f}")
        with open(path, "w") as fh:
            json.dump(doc, fh, separators=(",", ":"))
        print(a.what, os.path.relpath(path, ROOT), len(doc["clips"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
