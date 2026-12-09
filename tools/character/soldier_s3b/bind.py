#!/usr/bin/env python3
"""Stage S3b of docs/plans/soldier-v2.md: bind the dressed soldier to the
humanoid skeleton.

Usage (from the repository root; run.sh calls the steps in order):
  python3 -I tools/character/soldier_s3b/bind.py prep DRESSED.json BOUND.json SKELETON OUT_COMMANDS.json
  python3 -I tools/character/soldier_s3b/bind.py rules DRESSED.json OUT_COMMANDS.json
  python3 -I tools/character/soldier_s3b/bind.py report DRESSED.json

prep   writes the S3a body weights (BOUND.json: the body bound by
       tools/character/soldier_s3a/run.sh; same vertex ids) and the bones into
       DRESSED.json, links the skeleton, and writes the kernel steps: split
       the knee pads into a left and a right part, transfer_weights from the
       body to every cloth and strap part, smooth_weights on each, then
       lock_part_bone for each rigid part, then the sockets.
rules  writes the weight rules after the kernel steps: glove fingers on
       their own finger's bones, limb vertices on their own side, straps on
       their anchor bones, the x-mirror (each vertex gets the mean of its
       weights and its mirror twin's, sides swapped), 4 influences.
report prints PASS or FAIL for: every vertex weighted, at most 4
       influences summing to 1, each rigid part on its one bone, no glove
       cross-finger weight, no cross-side weight on limbs, the weight mirror,
       and every socket on a bone.
"""
import argparse
import json
import sys

import numpy as np
from scipy.spatial import cKDTree

SKELETON_PATH = "assets/rigs/humanoid.skeleton"

# Cloth: the body's weights by nearest surface, then smoothed.
CLOTH = ["trousers", "coat", "boots", "gloves", "hair", "belt", "armour", "back", "knee_pads", "chin_strap", "chin_cup", "chin_buckle", "temple_l", "temple_r"]
SMOOTH_STEPS, SMOOTH_STRENGTH = 2, 0.5
# Rigid kit: one bone each. The helmet's and the eyewear's hard parts are on
# head; the chin strap and the eyewear arms ride the skin (a rigid strap cut
# 24 mm into the neck at a 60 degree head turn; rigid arms 1.3 mm into the
# skin over the ear, which keeps some neck weight).
LOCKS = [
    ("helmet_shell", "head", True),
    ("counterweight", "head", True),
    ("nvg_shroud", "head", True),
    ("rail_l", "head", True),
    ("rail_r", "head", True),
    ("eyewear_lens", "head", True),
    ("nose_pads", "head", True),
    ("plate_front", "chest", True),
    ("plate_back", "chest", True),
    ("back", "chest", True),
    ("pouch_front_l", "chest", True),
    ("pouch_front_c", "chest", True),
    ("pouch_front_r", "chest", True),
    ("pouch_admin", "chest", True),
    ("pouch_side_l", "chest", True),
    ("pouch_side_r", "chest", True),
    ("pouch_dump", "pelvis", True),
    ("holster", "thigh_r", True),
]
# Straps: the body's weights, kept on the bones they are anchored to.
STRAPS = {
    "shoulder_pad_l": ["chest", "clavicle_l"],
    "shoulder_pad_r": ["chest", "clavicle_r"],
    "side_panel_l": ["chest", "spine"],
    "side_panel_r": ["chest", "spine"],
    "belt": ["pelvis", "spine"],
    # The knee pads are strapped on: they bend with the knee (a pad rigid on
    # the shin let the trousers through it in a crouch).
    "knee_pad_l": ["thigh_l", "shin_l"],
    "knee_pad_r": ["thigh_r", "shin_r"],
    "temple_l": ["head", "neck"],
    "temple_r": ["head", "neck"],
}
# Layers under rigid kit take its bone: the skin within FOOT of a rigid
# part takes that part's bone, fading back to its own weights by
# FOOT + FOOT_FADE, and each lower layer takes its nearest skin's share. A chest plate over a coat on chest and
# spine let the coat through the plate's lower edge when the spine bent.
FOOT, FOOT_FADE = 0.045, 0.04
# The plate carrier's own cloth (not the plates, pads or panels) rides the
# torso: heat gave its low edge thigh weight.
CARRIER = ("armour", ["chest", "spine", "clavicle_l", "clavicle_r"])
# Sockets: name -> (bone, position or a part whose centre it takes, rotation).
WEAPON = ([-0.609728, 0.940439, 0.131846], [27.458, 31.422, -3.877])
SOCKET_BONES = {
    "pouch_front_l": "chest", "pouch_front_c": "chest", "pouch_front_r": "chest", "pouch_admin": "chest",
    "pouch_side_l": "chest", "pouch_side_r": "chest", "pouch_dump": "pelvis",
    "back": "chest", "holster": "thigh_r",
}
FINGERS = ["thumb", "index", "middle", "ring", "pinky"]


def load(path):
    return json.load(open(path))


def parts_of(mesh):
    parts = {p["name"]: set(p["vertices"]) for p in mesh["parts"]}
    children = {}
    for p in mesh["parts"]:
        children.setdefault(p.get("parent"), []).append(p["name"])

    def under(name):
        out = set(parts[name])
        for c in children.get(name, []):
            out |= under(c)
        return out

    return parts, under


def swap(bone):
    if bone.endswith("_l"):
        return bone[:-2] + "_r"
    if bone.endswith("_r"):
        return bone[:-2] + "_l"
    return bone


def body_ids(parts, under):
    return under("body")


TWIN_TOL = 0.0025  # the gloves' fit leaves twins up to 2.5 mm apart


def top_part(mesh):
    """Each vertex's top-level part (its garment or kit item)."""
    parents = {p["name"]: p.get("parent") for p in mesh["parts"]}
    out = {}
    for p in mesh["parts"]:
        top = p["name"]
        while parents.get(top):
            top = parents[top]
        for v in p["vertices"]:
            out.setdefault(v, top)
    return out


def twins(mesh, pos, ids):
    """Mutual nearest x-mirror pairs (left vertex, right vertex) of one part
    within TWIN_TOL, and the count of vertices off the centre line with no twin."""
    top = top_part(mesh)
    ids = [v for v in ids if abs(pos[v][0]) > 1e-6]
    pts = np.array([pos[v] for v in ids])
    d, k = cKDTree(pts).query(pts * [-1, 1, 1])
    pairs = []
    lonely = 0
    for n, v in enumerate(ids):
        t = ids[k[n]]
        if d[n] > TWIN_TOL or top.get(v) != top.get(t) or k[k[n]] != n:
            lonely += 1
        elif t == v or pos[v][0] > 0:
            # t == v: a vertex on the centre line is its own twin.
            pairs.append((v, t))
    return pairs, lonely


def skin_owner(mesh, parts, under, pos, ids):
    """For each id: (side, finger) of the nearest finger skin, and the side
    of the nearest limb skin (arm, forearm, hand, leg, foot), or None."""
    body = under("body")
    bids = sorted(body - parts["eyeball_l"] - parts["eyeball_r"])
    tree = cKDTree(np.array([pos[v] for v in bids]))
    finger, limb = {}, {}
    for s in "lr":
        for f in FINGERS:
            for v in parts.get(f"hand_{s}_{f}", ()):
                finger[v] = (s, f)
        for name in (f"arm_{s}", f"hand_{s}", f"leg_{s}"):
            for v in under(name):
                limb[v] = s
    for v in parts.get("feet", ()):
        limb[v] = "l" if pos[v][0] > 0 else "r"
    _, k = tree.query(np.array([pos[v] for v in ids]))
    near = [bids[x] for x in k]
    return {v: finger.get(n) for v, n in zip(ids, near)}, {v: limb.get(n) for v, n in zip(ids, near)}


def prep(args):
    doc = load(args.doc)
    bound = load(args.bound)["mesh"]
    mesh = doc["mesh"]
    parts, under = parts_of(mesh)
    body = body_ids(parts, under)
    bw = {v: w for v, w in bound["weights"]}
    missing = [v for v in body if v not in bw]
    if missing:
        sys.exit(f"{len(missing)} body vertices have no weight in {args.bound}")
    # A document bound before (run.sh --write) binds again from the same start.
    mesh["parts"] = [p for p in mesh["parts"] if p["name"] not in ("knee_pad_l", "knee_pad_r")]
    mesh["bones"] = bound["bones"]
    mesh["weights"] = [[v, bw[v]] for v in sorted(body)]
    key = None
    for line in open("asset-registry.jsonl"):
        row = json.loads(line)
        if row.get("path") == SKELETON_PATH:
            key = row["key"]
    doc["skeleton"] = {"path": SKELETON_PATH, "key": key}
    json.dump(doc, open(args.doc, "w"))
    pos = {v[0]: v[1:4] for v in mesh["vertices"]}
    pads = sorted(parts["knee_pads"])
    cmds = [
        {"command": "add_part", "name": "knee_pad_l", "parent": "knee_pads", "vertices": [v for v in pads if pos[v][0] > 0]},
        {"command": "add_part", "name": "knee_pad_r", "parent": "knee_pads", "vertices": [v for v in pads if pos[v][0] < 0]},
    ]
    for part in CLOTH:
        cmds.append({"command": "transfer_weights", "from": "body", "to": part})
    for part in CLOTH:
        cmds.append({"command": "smooth_weights", "vertices": sorted(under(part)), "steps": SMOOTH_STEPS, "strength": SMOOTH_STRENGTH})
    for part, bone, desc in LOCKS:
        cmds.append({"command": "lock_part_bone", "part": part, "bone": bone, "descendants": desc})
    cmds += sockets(doc, mesh, parts, under, pos)
    json.dump(cmds, open(args.out, "w"))
    print(f"prep: {len(body)} body vertices weighted, {len(mesh['bones'])} bones, skeleton key {key}; {len(cmds)} steps -> {args.out}")


def centre(ids, pos):
    p = np.array([pos[v] for v in ids])
    c = 0.5 * (p.min(0) + p.max(0))
    return [round(float(x), 6) for x in c]


def sockets(doc, mesh, parts, under, pos):
    out = []
    for s in doc["sockets"]:
        bone = SOCKET_BONES.get(s["name"])
        if bone:
            out.append({"command": "set_socket", "name": s["name"], "bone": bone, "position": s["position"], "rotation": s.get("rotation", [0, 0, 0])})
    out.append({"command": "set_socket", "name": "weapon", "bone": "weapon", "position": WEAPON[0], "rotation": WEAPON[1]})
    # A helmet option's origin goes on the shell's centre; an eyewear
    # option's on the bridge (the nose pads' centre).
    out.append({"command": "set_socket", "name": "helmet", "bone": "head", "position": centre(under("helmet_shell"), pos), "rotation": [0, 0, 0]})
    out.append({"command": "set_socket", "name": "eyewear", "bone": "head", "position": centre(under("nose_pads"), pos), "rotation": [0, 0, 0]})
    for c in out:
        c["position"][0] = 0.0 if abs(c["position"][0]) < 1e-4 else c["position"][0]
    return out


def slot_order(mesh, under):
    """Each vertex's slot order (the lowest slot whose active option holds it)."""
    out = {}
    for slot in sorted(mesh["slots"], key=lambda s: s["order"]):
        opt = next((o for o in slot["options"] if o["name"] == slot.get("active", slot.get("default"))), slot["options"][0])
        for p in opt.get("parts") or []:
            for v in under(p):
                out.setdefault(v, slot["order"])
    return out


def footprints(mesh, parts, under, pos, weights):
    """Vertex -> (bone, share) for the layers under rigid kit (the largest share).

    The share is measured on the skin (the distance from a skin vertex to the
    kit part) and every lower layer takes the share of its nearest skin
    vertex, so all the layers over one patch of skin move alike (a share
    measured per layer left the coat and the trousers on different bones
    where they overlap). The skin is the segment the bone moves: the torso
    for chest, spine and pelvis, the head part for head, the leg for a thigh
    (with the torso, the holster's footprint put the hip skin on the thigh
    and a hip flexion pushed it through the belt)."""
    order = slot_order(mesh, under)
    rigid = set()
    for part, _, desc in LOCKS:
        rigid |= under(part) if desc else parts[part]
    skip = parts.get("eyeball_l", set()) | parts.get("eyeball_r", set())
    skin = sorted(under("body") - skip)
    free = [v for v in pos if v not in rigid and v not in skip and v in order]
    near = dict(zip(free, (skin[k] for k in cKDTree(np.array([pos[v] for v in skin])).query(np.array([pos[v] for v in free]))[1])))
    segment = {"head": under("head") - skip}
    for s in "lr":
        segment[f"thigh_{s}"] = under(f"leg_{s}")
    # Skin that moves with an arm keeps its weights: the side pouches' share
    # on the armpit skin put the coat's underarm on chest, and a shoulder
    # raise stretched it into a web under the arm.
    arm = {v for v in skin if sum(x for b, x in weights.get(v, {}).items() if b.startswith(("upper_arm", "clavicle", "forearm"))) > 0.05}
    out = {}
    for part, bone, desc in LOCKS:
        ids = sorted(under(part) if desc else parts[part])
        top = min(order.get(v, 99) for v in ids)
        seg = sorted(segment.get(bone, parts["body"]) - arm)
        d, _ = cKDTree(np.array([pos[v] for v in ids])).query(np.array([pos[v] for v in seg]), distance_upper_bound=FOOT + FOOT_FADE)
        share = {}
        for v, dist in zip(seg, d):
            if np.isfinite(dist):
                t = min(1.0, max(0.0, (FOOT + FOOT_FADE - dist) / FOOT_FADE))
                share[v] = t * t * (3 - 2 * t)
        for v in free:
            x = share.get(near[v], 0.0)
            if x > 0 and order[v] < top and x > out.get(v, (None, 0.0))[1]:
                out[v] = (bone, x)
    return out


def normalize(w, keep=4):
    w = sorted(((b, x) for b, x in w.items() if x > 1e-9), key=lambda t: -t[1])[:keep]
    s = sum(x for _, x in w)
    return [[b, x / s] for b, x in w] if s > 0 else []


def rules(args):
    doc = load(args.doc)
    mesh = doc["mesh"]
    parts, under = parts_of(mesh)
    pos = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
    weights = {v: dict((b, x) for b, x in w) for v, w in mesh["weights"]}
    body = body_ids(parts, under)
    rigid = set()
    for part, _, desc in LOCKS:
        rigid |= under(part) if desc else parts[part]
    kit = [v for v in pos if v not in body]
    finger_of, limb_of = skin_owner(mesh, parts, under, pos, kit)
    changed = 0
    gloves = under("gloves")
    strap_of = {v: CARRIER[1] for v in under(CARRIER[0])}
    strap_of.update({v: bones for strap, bones in STRAPS.items() for v in under(strap)})
    for v in kit:
        if v in rigid or v not in weights:
            continue
        w = dict(weights[v])
        if v in gloves and finger_of[v]:
            s, f = finger_of[v]
            allowed = {f"{f}_{i}_{s}" for i in (1, 2, 3)} | {f"hand_{s}"}
            w = {b: x for b, x in w.items() if b in allowed} or {f"hand_{s}": 1.0}
        if limb_of[v]:
            s = limb_of[v]
            other = "_r" if s == "l" else "_l"
            w = {b: x for b, x in w.items() if not b.endswith(other)} or w
        if v in strap_of:
            bones = strap_of[v]
            w = {b: x for b, x in w.items() if b in bones} or {bones[0]: 1.0}
        new = dict(normalize(w))
        if new != weights[v]:
            weights[v] = new
            changed += 1
    # The x-mirror: the cloth was fitted side by side, so a twin is the
    # mutual nearest mirror point of the same part within TWIN_TOL. The
    # right twin takes the left vertex's weights with the sides swapped.
    pairs, lonely = twins(mesh, pos, kit)
    worst = 0.0
    for v, t in pairs:
        a, b = weights[v], {swap(x): y for x, y in weights[t].items()}
        worst = max(worst, max(abs(a.get(x, 0) - b.get(x, 0)) for x in set(a) | set(b)))
        if t == v:
            # Mean with the mirror; past 4 bones drop the smallest side pair
            # together (a cut at 4 would keep one side of it).
            m = {x: 0.5 * (a.get(x, 0) + b.get(x, 0)) for x in set(a) | set(b)}
            while len(m) > 4:
                low = min(m, key=m.get)
                m.pop(swap(low), None)
                m.pop(low, None)
            weights[v] = dict(normalize(m))
        elif (finger_of[v] or "  ")[1] != (finger_of[t] or "  ")[1]:
            continue  # the twins lie over different fingers: each keeps its own finger
        else:
            weights[t] = {swap(x): y for x, y in a.items()}
    foot = footprints(mesh, parts, under, pos, weights)
    for v, (bone, share) in foot.items():
        w = {b: x * (1 - share) for b, x in weights[v].items()}
        w[bone] = w.get(bone, 0.0) + share
        weights[v] = dict(normalize(w))
    print(f"footprints: {len(foot)} vertices under rigid kit ({sum(1 for v in foot if v in body)} skin) take its bone")
    mesh["weights"] = [[v, normalize(weights[v])] for v in sorted(weights)]
    json.dump(doc, open(args.doc, "w"))
    print(f"rules: {changed} kit vertices changed; {len(pairs)} twin pairs (worst weight gap {worst:.3g} before the mirror), {lonely} kit vertices with no twin")


def report(args):
    doc = load(args.doc)
    mesh = doc["mesh"]
    parts, under = parts_of(mesh)
    pos = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
    weights = {v: dict((b, x) for b, x in w) for v, w in mesh["weights"]}
    ok = True

    def line(good, text):
        nonlocal ok
        ok &= good
        print(("PASS " if good else "FAIL ") + text)

    unweighted = [v for v in pos if v not in weights or not weights[v]]
    line(not unweighted, f"weighted: {len(pos) - len(unweighted)} of {len(pos)} vertices")
    most = max(len(w) for w in weights.values())
    off = max(abs(sum(w.values()) - 1) for w in weights.values())
    line(most <= 4 and off < 1e-6, f"influences: at most {most}, sums off by at most {off:.1e}")
    bad = []
    for part, bone, desc in LOCKS:
        ids = under(part) if desc else parts[part]
        if any(weights.get(v) != {bone: 1.0} for v in ids):
            bad.append(part)
    line(not bad, f"rigid: {len(LOCKS)} parts each on one bone" + (": " + ", ".join(bad) if bad else ""))
    foot = footprints(mesh, parts, under, pos, weights)
    for strap, bones in STRAPS.items():
        stray = [v for v in under(strap) if v not in foot and set(weights.get(v, {})) - set(bones)]
        line(not stray, f"strap {strap}: on {'+'.join(bones)} only, but under rigid kit ({len(stray)} stray)")
    body = under("body")
    kit = [v for v in pos if v not in body]
    finger_of, limb_of = skin_owner(mesh, parts, under, pos, kit)
    cross = 0
    for v in under("gloves"):
        if finger_of[v]:
            own = finger_of[v][1]
            cross += any(b.split("_")[0] in FINGERS and b.split("_")[0] != own for b in weights[v])
    line(cross == 0, f"gloves: {cross} glove vertices over a finger with another finger's weight")
    side = sum(1 for v in kit if limb_of[v] and any(b.endswith("_r" if limb_of[v] == "l" else "_l") for b in weights[v]))
    line(side == 0, f"limb side: {side} kit vertices over an arm, hand or leg with the other side's weight")
    pairs, lonely = twins(mesh, pos, kit)
    pairs = [(v, t) for v, t in pairs if (finger_of[v] or "  ")[1] == (finger_of[t] or "  ")[1]]
    one_sided = [(v, t) for v, t in pairs if foot.get(v, (None, 0)) != (lambda f: (swap(f[0]) if f[0] else None, f[1]))(foot.get(t, (None, 0)))]
    pairs = [p for p in pairs if p not in set(one_sided)]
    worst = 0.0
    for v, t in pairs:
        a, b = weights[v], {swap(x): y for x, y in weights[t].items()}
        worst = max(worst, max(abs(a.get(x, 0) - b.get(x, 0)) for x in set(a) | set(b)))
    line(worst < 1e-3, f"mirror: {len(pairs)} twin pairs (mirror within {TWIN_TOL * 1000:.1f} mm, same part) match within {worst:.1e}; {lonely} kit vertices with no twin, {len(one_sided)} pairs under one-sided kit")
    socks = {s["name"]: s.get("bone") for s in doc["sockets"]}
    line(all(socks.values()) and {"weapon", "holster", "back", "helmet", "eyewear"} <= set(socks), "sockets: " + ", ".join(f"{k}->{b}" for k, b in socks.items()))
    print("report: " + ("PASS" if ok else "FAIL"))
    return ok


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="what", required=True)
    p = sub.add_parser("prep")
    p.add_argument("doc")
    p.add_argument("bound")
    p.add_argument("skeleton")
    p.add_argument("out")
    r = sub.add_parser("rules")
    r.add_argument("doc")
    r.add_argument("out", nargs="?")
    q = sub.add_parser("report")
    q.add_argument("doc")
    args = ap.parse_args()
    if args.what == "prep":
        prep(args)
    elif args.what == "rules":
        rules(args)
    else:
        sys.exit(0 if report(args) else 1)


if __name__ == "__main__":
    main()
