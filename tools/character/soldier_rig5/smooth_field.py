#!/usr/bin/env python3
"""Spread sharp weight steps over a smooth field, every layer alike (soldier
rig round 5).

Most production-pose tears are sharp weight steps: two neighbour vertices on
different bones stretch the edge between them when the bones turn apart (the
seat of the trousers in a crouch, the waist band in the aim's chest twist).
A step in one layer that the layer over it does not have also pushes one
through the other. This pass gives every soft vertex in a region (skin and
cloth, not the rigid kit) the weights of a smooth field: the skin's weights
averaged with a Gaussian of SIGMA round the vertex. All layers over one patch
read the same field, so they move alike, and the field has no step narrower
than about 2 SIGMA.

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_rig5/smooth_field.py DOC.json [--region NAME ...]

Regions (REGIONS): `waist` (the seat, the belly and the waist band under the
carrier, y 0.80 to 1.22 m, the arms and hands left out).
"""
import argparse
import json
import os
import sys

import numpy as np
from scipy.spatial import cKDTree

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, load, save  # noqa: E402

# name: (y low, y high, fade, sigma, bones the field may hold)
REGIONS = {
    "waist": (0.80, 1.22, 0.04, 0.04),
}
# Kit that stays on its own bone or rides the plates: never smoothed.
KEEP_PARTS = ["plate_front", "plate_back", "carrier_front", "carrier_back", "back", "holster", "helmet", "eyewear", "boots", "knee_pads",
              "pouch_dump", "pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "mag_pouch_l"]
ARM = ("upper_arm", "forearm", "hand", "thumb", "index", "middle", "ring", "pinky")
SIDED = ("thigh", "shin", "foot", "toes", "clavicle") + ARM


def normalize(w, keep=4):
    w = sorted(((b, x) for b, x in w.items() if x > 1e-6), key=lambda t: -t[1])[:keep]
    s = sum(x for _, x in w)
    return [[b, x / s] for b, x in w] if s > 0 else []


def side_of(bone):
    if bone.endswith("_l"):
        return 1
    if bone.endswith("_r"):
        return -1
    return 0


def smooth(d, name):
    lo, hi, fade, sigma = REGIONS[name]
    body = d.under("body") - d.parts.get("eyeball_l", set()) - d.parts.get("eyeball_r", set())
    keep = set()
    for p in KEEP_PARTS:
        if p in d.parts:
            keep |= d.under(p)
    for p in ("gloves",):
        if p in d.parts:
            keep |= d.under(p)
    W = d.weights
    arm = lambda v: sum(x for b, x in W.get(v, []) if b.startswith(ARM))  # noqa: E731
    skin = [v for v in sorted(body) if lo - fade - 3 * sigma <= d.pos[v][1] <= hi + fade + 3 * sigma and arm(v) < 0.3]
    S = np.array([d.pos[v] for v in skin])
    tree = cKDTree(S)
    targets = [v for v in d.pos if v not in keep and lo - fade <= d.pos[v][1] <= hi + fade and v in W and arm(v) < 0.3]
    new = {}
    for v in targets:
        p = d.pos[v]
        idx = tree.query_ball_point(p, 3 * sigma)
        if not idx:
            continue
        field = {}
        tot = 0.0
        sv = 1 if p[0] > 0.01 else (-1 if p[0] < -0.01 else 0)
        for i in idx:
            k = np.exp(-np.sum((S[i] - p) ** 2) / (2 * sigma * sigma))
            tot += k
            for b, x in W[skin[i]]:
                field[b] = field.get(b, 0.0) + k * x
        field = {b: x / tot for b, x in field.items()}
        # A limb bone of the other side does not reach across the middle.
        if sv:
            field = {b: x for b, x in field.items() if not (b.startswith(SIDED) and side_of(b) == -sv)}
        y = p[1]
        t = min(1.0, max(0.0, (y - (lo - fade)) / fade), max(0.0, (hi + fade - y) / fade))
        a = t * t * (3 - 2 * t)
        old = dict(W[v])
        mix = {b: (1 - a) * old.get(b, 0.0) + a * field.get(b, 0.0) for b in set(old) | set(field)}
        new[v] = normalize(mix)
    for v, w in new.items():
        W[v] = w
    return len(new)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--region", nargs="*", default=["waist"])
    ap.add_argument("--sigma", type=float, default=None)
    a = ap.parse_args()
    doc = load(a.doc)
    d = Doc(doc)
    for r in a.region:
        if a.sigma:
            REGIONS[r] = REGIONS[r][:3] + (a.sigma,)
        print(f"{r}: {smooth(d, r)} vertices take the smooth field")
    doc["mesh"]["weights"] = [[v, d.weights[v]] for v in sorted(d.weights)]
    save(doc, a.doc)


if __name__ == "__main__":
    main()
