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
            for c in doc["clips"]:
                if c["name"] in model:
                    c["model_space"] = sorted(model[c["name"]])
        with open(path, "w") as fh:
            json.dump(doc, fh, separators=(",", ":"))
        print(a.what, os.path.relpath(path, ROOT), len(doc["clips"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
