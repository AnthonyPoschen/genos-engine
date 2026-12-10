#!/usr/bin/env python3
"""Smooth the weights of kit cloth over its own mesh (soldier rig round 5).

The carrier's cloth between its stiff panels and the shoulder pads tore in
the carry walk and the aim: neighbour vertices on different bones (bone heat
gave the pads 0.5 to 0.9 `clavicle` in steps). This pass smooths the weights
of the named parts over their mesh edges (Laplacian, ALPHA per pass); the
vertices of the parts left out (the plates, the plate bags, the pouches) hold
their weights and anchor the smoothing at the edges they share.

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_rig5/smooth_parts.py DOC.json --parts armour --hold plate_front,carrier_front,... [--passes N] [--drop-arms]
"""
import argparse
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, load, save  # noqa: E402

ALPHA = 0.5
ARM = ("upper_arm", "forearm", "hand", "thumb", "index", "middle", "ring", "pinky")


def normalize(w, keep=4):
    w = sorted(((b, x) for b, x in w.items() if x > 1e-6), key=lambda t: -t[1])[:keep]
    s = sum(x for _, x in w)
    return [[b, x / s] for b, x in w] if s > 0 else []


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--parts", required=True)
    ap.add_argument("--hold", default="")
    ap.add_argument("--passes", type=int, default=20)
    ap.add_argument("--drop-arms", action="store_true", help="drop the arm bones from the smoothed vertices")
    a = ap.parse_args()
    doc = load(a.doc)
    d = Doc(doc)
    move = set()
    for p in a.parts.split(","):
        move |= d.under(p)
    hold = set()
    for p in a.hold.split(","):
        if p and p in d.parts:
            hold |= d.under(p)
    move -= hold
    region = move | hold
    nb = {}
    for c in d.faces.values():
        if not any(v in move for v in c):
            continue
        for i, v in enumerate(c):
            for u in (c[i - 1], c[(i + 1) % len(c)]):
                if u in region:
                    nb.setdefault(v, set()).add(u)
    W = {v: dict(d.weights[v]) for v in region if v in d.weights}
    if a.drop_arms:
        for v in move:
            if v in W:
                W[v] = {b: x for b, x in W[v].items() if not b.startswith(ARM)} or W[v]
    for _ in range(a.passes):
        nw = {}
        for v in move:
            ns = [u for u in nb.get(v, ()) if u in W]
            if v not in W or not ns:
                continue
            avg = {}
            for u in ns:
                for b, x in W[u].items():
                    avg[b] = avg.get(b, 0.0) + x / len(ns)
            nw[v] = {b: (1 - ALPHA) * W[v].get(b, 0.0) + ALPHA * avg.get(b, 0.0) for b in set(W[v]) | set(avg)}
        W.update(nw)
    for v in move:
        if v in W:
            d.weights[v] = normalize(W[v])
    doc["mesh"]["weights"] = [[v, d.weights[v]] for v in sorted(d.weights)]
    save(doc, a.doc)
    print(f"smoothed {len(move)} vertices of {a.parts} over {a.passes} passes, {len(hold & region)} held")


if __name__ == "__main__":
    main()
