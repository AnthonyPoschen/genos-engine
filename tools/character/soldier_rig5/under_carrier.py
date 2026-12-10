#!/usr/bin/env python3
"""The layers under the carrier take the carrier's weights (soldier rig
round 5).

After the carrier's cloth is smoothed between its stiff panels
(smooth_parts.py), the layers under it (skin, every top, the belt) still
had their own weights there, and the aim pushed the combat shirt up to
46 mm through the carrier. Under the carrier, each vertex of those layers
takes the weights of the carrier's inner surface over it (the mean of the
FOLLOW_K nearest carrier vertices, by inverse distance); the share fades
out over FOLLOW_FADE past the carrier's edge.

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_rig5/under_carrier.py DOC.json
"""
import argparse
import os
import sys

import numpy as np
from scipy.spatial import cKDTree

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, Surface, load, save  # noqa: E402

UNDER = ["body"]
TOPS = ["tshirt", "combat_shirt", "blouse"]
CARRIER_SKIP = ["plate_front", "plate_back"]
REACH = 0.05
FOLLOW_K = 6
FOLLOW_FADE = 0.03
ARM = ("upper_arm", "forearm", "hand", "thumb", "index", "middle", "ring", "pinky")


def normalize(w, keep=4):
    w = sorted(((b, x) for b, x in w.items() if x > 1e-6), key=lambda t: -t[1])[:keep]
    s = sum(x for _, x in w)
    return [[b, x / s] for b, x in w] if s > 0 else []


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    a = ap.parse_args()
    doc = load(a.doc)
    d = Doc(doc)
    arm_v = d.under("armour")
    for p in CARRIER_SKIP:
        arm_v -= d.under(p)
    A = sorted(arm_v)
    AS = Surface(d.tris([f for f, c in d.faces.items() if all(v in arm_v for v in c)]))
    tree = cKDTree(np.array([d.pos[v] for v in A]))
    W = d.weights
    under = set()
    for p in UNDER:
        if p in d.parts:
            under |= d.under(p)
    under -= d.parts.get("eyeball_l", set()) | d.parts.get("eyeball_r", set())
    faces = [f for f, c in d.faces.items() if all(v in under for v in c)]
    nrm = d.normals(faces)
    inside = {}
    for v in under:
        if v not in nrm or v not in W:
            continue
        if sum(x for b, x in W[v] if b.startswith(ARM)) > 0.3:
            continue
        hit = AS.ray(d.pos[v] + nrm[v] * 1e-4, nrm[v], REACH)
        if hit is not None:
            inside[v] = 1.0
    # Fade: vertices near (not under) the footprint by distance to the nearest footprint vertex.
    IN = np.array([d.pos[v] for v in inside])
    itree = cKDTree(IN)
    for v in under:
        if v in inside or v not in W or v not in nrm:
            continue
        dist, _ = itree.query(d.pos[v])
        if dist < FOLLOW_FADE and sum(x for b, x in W[v] if b.startswith(ARM)) <= 0.3:
            t = 1 - dist / FOLLOW_FADE
            inside[v] = t * t * (3 - 2 * t)
    for v, share in inside.items():
        ds, ks = tree.query(d.pos[v], k=FOLLOW_K)
        cw = {}
        for dd, k in zip(ds, ks):
            for b, x in W[A[k]]:
                cw[b] = cw.get(b, 0.0) + x / (dd + 0.003)
        s = sum(cw.values())
        cw = {b: x / s for b, x in cw.items()}
        old = dict(W[v])
        W[v] = normalize({b: (1 - share) * old.get(b, 0) + share * cw.get(b, 0) for b in set(old) | set(cw)})
    # Each top takes the weights of its nearest skin vertex where that skin follows the carrier, so the layers move alike.
    skin = sorted(inside)
    stree = cKDTree(np.array([d.pos[v] for v in skin]))
    body_all = sorted(under)
    btree = cKDTree(np.array([d.pos[v] for v in body_all]))
    tops = 0
    for t in TOPS:
        if t not in d.parts:
            continue
        for v in d.under(t):
            if v not in W:
                continue
            _, j = btree.query(d.pos[v])
            s_v = body_all[j]
            if s_v in inside:
                share = inside[s_v]
                old = dict(W[v])
                new = dict(W[s_v])
                W[v] = normalize({b: (1 - share) * old.get(b, 0) + share * new.get(b, 0) for b in set(old) | set(new)})
                tops += 1
    print(f"tops: {tops} vertices take their skin's carrier weights")
    doc["mesh"]["weights"] = [[v, d.weights[v]] for v in sorted(d.weights)]
    save(doc, a.doc)
    print(f"under the carrier: {sum(1 for s in inside.values() if s >= 1)} vertices take its weights, {sum(1 for s in inside.values() if s < 1)} in the fade")


if __name__ == "__main__":
    main()
