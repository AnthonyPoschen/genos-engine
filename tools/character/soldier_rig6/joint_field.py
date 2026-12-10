#!/usr/bin/env python3
"""Spread the weight steps at the crotch and the seat over a
smooth field, every soft layer alike (soldier rig round 6).

The production poses tore three places that rig round 5's waist field did
not reach or made worse:

- crotch: the waist field drops the other side's thigh from every vertex
  more than 1 cm off the centre line, so a centre vertex (thigh_l 0.45,
  thigh_r 0.45) sat 5 mm from one with thigh_l 0.88. A walk or a crouch
  stretched those 5 mm edges up to 9 times (56 mm). Here the other side's
  thigh fades out over CROTCH_FADE from the centre line instead.
- seat: hip flexion and the crouch stretch the back of the trousers between
  pelvis and thigh (2.5 times over 2 cm rows). A wider Gaussian (SEAT_SIGMA)
  spreads the change over more rows.
Not here: the armpit. The shirt's side and its sleeve root meet across one
4 cm edge (upper_arm 0.28 beside 0.68) that the carry and the run stretch
4.6 times; a 3 cm field there moved the worst patch, it did not lower it
(154 -> 140-173 mm). It needs more edge rings, not weights.

Each soft vertex (skin, cloth, the carrier's cloth; not the rigid kit) in a
zone takes the skin's weights averaged with a Gaussian round it, faded in
over the zone's edge. All layers over one patch read one field, so they
move alike.

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_rig6/joint_field.py DOC.json [--zones crotch,seat]
"""
import argparse
import os
import sys

import numpy as np
from scipy.spatial import cKDTree

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_tops"))
from geom import Doc, load, save  # noqa: E402

KEEP_PARTS = ["plate_front", "plate_back", "carrier_front", "carrier_back", "back", "holster", "helmet", "eyewear", "boots", "knee_pads",
              "pouch_dump", "pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "gloves",
              "shoulder_pad_l", "shoulder_pad_r", "eyeball_l", "eyeball_r", "head", "hands", "hand_l", "hand_r"]
ARM = ("upper_arm", "forearm", "hand", "thumb", "index", "middle", "ring", "pinky")
LEG = ("thigh", "shin", "foot", "toes")
SIDED = LEG + ARM + ("clavicle",)
CROTCH_FADE = 0.05
SEAT_SIGMA = 0.06
# zone: (centre, radii (x, y, z) of the ellipsoid, fade (fraction of the radius), sigma, mirror on x)
ZONES = {
    "crotch": ((0.0, 0.85, 0.02), (0.07, 0.15, 0.22), 0.3, 0.025, False),
    "seat": ((0.10, 0.88, -0.10), (0.11, 0.09, 0.08), 0.35, SEAT_SIGMA, True),
}


def normalize(w, keep=4):
    w = sorted(((b, x) for b, x in w.items() if x > 1e-6), key=lambda t: -t[1])[:keep]
    s = sum(x for _, x in w)
    return [[b, x / s] for b, x in w] if s > 0 else []


def side_of(bone):
    return 1 if bone.endswith("_l") else (-1 if bone.endswith("_r") else 0)


def zone_weight(p, centre, radii, fade):
    q = (p - centre) / radii
    r = float(np.linalg.norm(q))
    if r >= 1.0:
        return 0.0
    t = min(1.0, (1.0 - r) / fade)
    return t * t * (3 - 2 * t)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--zones", default="crotch,seat")
    a = ap.parse_args()
    doc = load(a.doc)
    d = Doc(doc)
    W = d.weights
    keep = set()
    for p in KEEP_PARTS:
        if p in d.parts:
            keep |= d.under(p)
    body = d.under("body") - keep
    skin = [v for v in sorted(body) if v in W]
    S = np.array([d.pos[v] for v in skin])
    tree = cKDTree(S)
    soft = [v for v in d.pos if v not in keep and v in W]
    for name in a.zones.split(","):
        centre, radii, fade, sigma, mirror = ZONES[name]
        centres = [np.array(centre)] + ([np.array(centre) * [-1, 1, 1]] if mirror else [])
        new = {}
        for v in soft:
            p = d.pos[v]
            z = max(zone_weight(p, c, np.array(radii), fade) for c in centres)
            if z <= 0:
                continue
            if sum(x for b, x in W[v] if b.startswith(ARM)) > 0.05:
                continue
            idx = tree.query_ball_point(p, 3 * sigma)
            if not idx:
                continue
            field, tot = {}, 0.0
            for i in idx:
                k = np.exp(-np.sum((S[i] - p) ** 2) / (2 * sigma * sigma))
                tot += k
                for b, x in W[skin[i]]:
                    field[b] = field.get(b, 0.0) + k * x
            field = {b: x / tot for b, x in field.items()}
            sv = 1 if p[0] > 0 else -1
            if name == "crotch":
                # The other side's thigh fades out over CROTCH_FADE from the centre line.
                f = min(1.0, abs(p[0]) / CROTCH_FADE)
                keep_other = 1.0 - f * f * (3 - 2 * f)
                field = {b: (x * keep_other if b.startswith(SIDED) and side_of(b) == -sv else x) for b, x in field.items()}
            else:
                field = {b: x for b, x in field.items() if not (b.startswith(SIDED) and side_of(b) == -sv)}
            old = dict(W[v])
            new[v] = normalize({b: (1 - z) * old.get(b, 0.0) + z * field.get(b, 0.0) for b in set(old) | set(field)})
        for v, w in new.items():
            W[v] = w
        print(f"{name}: {len(new)} vertices take the field (sigma {sigma * 100:.1f} cm)")
    doc["mesh"]["weights"] = [[v, d.weights[v]] for v in sorted(d.weights)]
    save(doc, a.doc)


if __name__ == "__main__":
    main()
