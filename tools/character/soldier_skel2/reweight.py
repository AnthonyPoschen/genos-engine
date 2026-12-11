"""Soldier skeleton round 2: move a bound document from one neck and one
spine bone to neck_1 + neck_2 and spine_1 + spine_2, keeping every other
weight, shape and socket.

    python3 -I tools/character/soldier_skel2/reweight.py DOC.json [--skeleton S] [--neck-blend M] [--spine-blend M]

DOC.json  a document saved as JSON by mesh_do (changed in place)

- Bones: `spine` is renamed `spine_1` and `neck` `neck_1`, with their tails
  at the new joints; `spine_2` and `neck_2` are added after them with the
  skeleton's head and tail; `chest` hangs from `spine_2` and `head` from
  `neck_2`.
- Weights: a vertex's old `spine` weight goes to spine_2 by a smoothstep of
  its place along the old spine bone across the T12/L1 joint (to
  `--spine-blend` each side), the rest to spine_1; the old `neck` weight the
  same across the C3/C4 joint (`--neck-blend`), on a plane leaning 25 degrees
  forward so the skin under the chin goes with neck_2. The split is a function of
  the place along the bone only, so it is mirror exact. A vertex keeps at
  most four bones (the smallest dropped, the rest scaled to sum to 1).
- Bone correctives: a corrective on `neck` moves to the bone that takes most
  of its axis in the skeleton's head_turn rule (a twist to neck_2, a nod to
  neck_1), one on `spine` to spine_1; its trigger and falloff are scaled by
  that bone's part of the one bone's turn, so it fires at the same whole turn.
"""
import argparse
import json
import os
import sys

import numpy as np

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
sys.path.insert(0, os.path.join(HERE, "..", "soldier_a1"))
from rig import Skeleton  # noqa: E402


# How far a point 1 m in front of the joint counts up the bone (the cut plane's forward lean, tan of its angle).
TILT = {"neck": 0.47, "spine": 0.0}


def smoothstep(e0, e1, x):
    t = np.clip((x - e0) / (e1 - e0), 0.0, 1.0)
    return t * t * (3 - 2 * t)


# The neck field: the soft layers between the collar and the jaw line.
NECK_ZONE = (1.42, 1.64)  # heights (m): fades in over NECK_FADE inside each end
NECK_FADE = 0.025
NECK_BONES = ("neck_1", "neck_2", "head", "chest", "clavicle_l", "clavicle_r")
RIGID = ("helmet", "eyewear", "eyeball_l", "eyeball_r", "ear", "plate_front", "plate_back", "carrier_front", "carrier_back", "back")


def neck_field(m, pos, sk, sigma):
    """Spread the weight steps round the neck (the skin's ring to the head
    part, the chin over the throat) over a Gaussian of `sigma`, every soft
    layer alike: each soft vertex in NECK_ZONE that is not all `head` (the
    skull keeps its rule) takes the skin's neck-bone weights averaged round
    it. The skin field is the body, neck ring, jaw and head parts' own
    vertices; the weights of other bones are kept."""
    from scipy.spatial import cKDTree
    parts = {p["name"]: set(p["vertices"]) for p in m["parts"]}
    rigid = set().union(*[s for n, s in parts.items() if n.startswith(RIGID)])
    skin_parts = [n for n in parts if n in ("body", "head", "jaw", "neck_ring")]
    skin = sorted(set().union(*[parts[n] for n in skin_parts]) - rigid)
    W = {e[0]: dict((b, x) for b, x in e[1]) for e in m["weights"]}
    skin = [v for v in skin if v in W and NECK_ZONE[0] - 3 * sigma <= pos[v][1] <= NECK_ZONE[1] + 3 * sigma]
    S = np.array([pos[v] for v in skin])
    tree = cKDTree(S)
    lo, hi = NECK_ZONE
    new = {}
    for v, w in W.items():
        if v in rigid:
            continue
        y = pos[v][1]
        if not lo < y < hi or w.get("head", 0.0) >= 0.999 or not any(b in w for b in NECK_BONES[:2]):
            continue
        t = min(1.0, (y - lo) / NECK_FADE, (hi - y) / NECK_FADE)
        z = t * t * (3 - 2 * t)
        idx = tree.query_ball_point(pos[v], 3 * sigma)
        if not idx:
            continue
        field, tot = {}, 0.0
        for i in idx:
            k = np.exp(-np.sum((S[i] - pos[v]) ** 2) / (2 * sigma * sigma))
            for b, x in W[skin[i]].items():
                if b in NECK_BONES:
                    field[b] = field.get(b, 0.0) + k * x
            tot += k
        own = sum(x for b, x in w.items() if b in NECK_BONES)
        share = sum(field.values())
        if share <= 0:
            continue
        # The neck bones' field, scaled to the vertex's own neck-bone total; the other bones kept.
        mixed = {b: x for b, x in w.items() if b not in NECK_BONES}
        for b in set(field) | {b for b in w if b in NECK_BONES}:
            mixed[b] = (1 - z) * w.get(b, 0.0) + z * field.get(b, 0.0) / share * own
        kept = sorted(((b, x) for b, x in mixed.items() if x > 1e-7), key=lambda q: -q[1])[:4]
        total = sum(x for _, x in kept)
        new[v] = [[b, x / total] for b, x in kept]
    for e in m["weights"]:
        if e[0] in new:
            e[1] = new[e[0]]
    print(f"neck field: {len(new)} vertices (sigma {sigma * 100:.1f} cm)")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("doc")
    ap.add_argument("--skeleton", default=os.path.join(ROOT, "assets", "rigs", "humanoid.skeleton"))
    ap.add_argument("--neck-blend", type=float, default=0.015)
    ap.add_argument("--neck-smooth", type=float, default=0.012, help="the neck field's Gaussian (m); 0 leaves the weights as split")
    ap.add_argument("--spine-blend", type=float, default=0.04)
    a = ap.parse_args()
    sk = Skeleton(a.skeleton)
    doc = json.load(open(a.doc))
    m = doc["mesh"]
    names = [b["name"] for b in m["bones"]]
    if "neck_1" in names:
        print("already split")
        return
    real = sk.real
    blend = {"spine": a.spine_blend, "neck": a.neck_blend}
    # Bones.
    out = []
    for b in m["bones"]:
        if b["name"] in sk.virtual:
            one, two = sk.virtual[b["name"]]["bones"]
            out.append(dict(b, name=one, tail=[float(v) for v in real[one]["tail"]]))
            out.append({"name": two, "parent": one, "position": [float(v) for v in real[two]["head"]], "tail": [float(v) for v in real[two]["tail"]], "dqs_blend": b.get("dqs_blend", 1)})
            continue
        if b.get("parent") in sk.virtual:
            b = dict(b, parent=sk.virtual[b["parent"]]["bones"][1])
        out.append(b)
    m["bones"] = out
    # Weights.
    pos = {v[0]: np.array(v[1:4], float) for v in m["vertices"]}
    moved = {k: 0 for k in sk.virtual}
    for entry in m["weights"]:
        vid, ws = entry
        w = dict((b, x) for b, x in ws)
        for name, v in sk.virtual.items():
            if name not in w:
                continue
            one, two = v["bones"]
            head, tail = sk.bones[name]["head"], sk.bones[name]["tail"]
            d = tail - head
            along = float((pos[vid] - head) @ d / (d @ d)) * np.linalg.norm(d)
            # The cut plane leans forward: tissue in front of the spine sits a little
            # higher on it than its height says (the chin and the throat move with
            # the upper neck; the belly with the lower thoracic spine).
            along += TILT[name] * float(pos[vid][2] - (head[2] + d[2] * v["at"]))
            cut = v["at"] * np.linalg.norm(d)
            s = float(smoothstep(cut - blend[name], cut + blend[name], along))
            x = w.pop(name)
            w[one] = w.get(one, 0.0) + x * (1 - s)
            w[two] = w.get(two, 0.0) + x * s
            moved[name] += 1
        kept = sorted(((b, x) for b, x in w.items() if x > 1e-7), key=lambda t: -t[1])[:4]
        total = sum(x for _, x in kept)
        entry[1] = [[b, x / total] for b, x in kept]
    if a.neck_smooth > 0:
        neck_field(m, pos, sk, a.neck_smooth)
    # Correctives.
    shares = {r["name"]: r for r in sk.doc.get("shares", [])}
    axis_of = {0: "flex", 1: "twist", 2: "side"}
    for c in m.get("correctives", []):
        name = c.get("bone")
        if name not in sk.virtual:
            continue
        one, two = sk.virtual[name]["bones"]
        part = sk.virtual[name]["part"]
        k = axis_of[int(np.argmax(np.abs(c["axis"])))]
        bone, share = (one, part[k]) if part[k] >= 0.5 else (two, 1.0 - part[k])
        c["bone"] = bone
        c["trigger_deg"] = round(c["trigger_deg"] * share, 3)
        c["falloff_deg"] = round(c["falloff_deg"] * share, 3)
        print(f"corrective {c['name']}: {name} -> {bone}, trigger {c['trigger_deg']}, falloff {c['falloff_deg']}")
    del shares
    json.dump(doc, open(a.doc, "w"), separators=(",", ":"))
    print("split weights:", moved)


if __name__ == "__main__":
    main()
