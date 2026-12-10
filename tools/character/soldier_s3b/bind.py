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
    # The knee pads are strapped on: they bend with the knee (a pad rigid on
    # the shin let the trousers through it in a crouch).
    "knee_pad_l": ["thigh_l", "shin_l"],
    "knee_pad_r": ["thigh_r", "shin_r"],
    # The chin strap rides the skin of the head and neck only: with the
    # clavicle's share it moved into the eyewear arms at a shoulder raise.
    "chin_strap": ["head", "neck", "chest"],
    "chin_cup": ["head", "neck", "chest"],
    "chin_buckle": ["head", "neck", "chest"],
    "temple_l": ["head", "neck"],
    "temple_r": ["head", "neck"],
}
# Layers under rigid kit take its bone: the skin within FOOT of a rigid
# part takes that part's bone, fading back to its own weights by
# FOOT + FOOT_FADE, and each lower layer takes its nearest skin's share. A chest plate over a coat on chest and
# spine let the coat through the plate's lower edge when the spine bent.
FOOT, FOOT_FADE = 0.07, 0.04
ARM_FADE = (0.05, 0.30)  # the footprint share fades out as the skin's arm weight rises over this
# A chest footprint on the torso stops above the spine joint: the share fades
# out from BEND[1] down to BEND[0] (rest y). With no fade the plates, the
# hydration carrier and the pouches put the whole lower back (skin, coat,
# carrier, belt top) on chest 1.0 down to the belt, across the spine joint;
# aiming down lifted the carrier's lower back and tore it open.
BEND = (1.06, 1.16)
# The other chest footprint rule (`--bend edge,FADE`): each chest kit part
# keeps its footprint down to its own lower edge (the lowest of its vertices
# within EDGE_REACH across, rest x), then fades out over FADE below it.
# On 10 Dec (production poses) edge,0.02 had 2 % fewer tear patches and 13 %
# more exposed faces than BEND, and broke the weight mirror; BEND stays.
EDGE_REACH = 0.04
# The chest footprint rule. "torso": the footprint moves only the torso
# bones under the chest (TORSO_BELOW) to chest and keeps the arm, clavicle
# and neck weights, and the carrier's own cloth over the plates takes it
# too. "all" (round 4): it scales every weight down, fades out with the
# skin's arm weight (ARM_FADE) and skips the carrier cloth. The production
# aim turns the chest 37 degrees about the spine; with "all" the carrier
# front kept spine 0.40 over the chest plate and tore 61 mm. On 10 Dec "torso"
# cut the production tear patches by 6 % and the exposed faces by 4 %, added
# one layer pair and broke the weight mirror (0.05), so "all" stays.
CHEST_RULE = "all"
TORSO_BELOW = ("spine", "pelvis")
# The plate carrier's own cloth (not the plates, pads or panels) rides the
# torso: heat gave its low edge thigh weight. Its lower band (cummerbund)
# takes the pelvis with the skin under it (waist_band).
CARRIER = ("armour", ["chest", "spine", "pelvis", "clavicle_l", "clavicle_r"])
# Sockets: name -> (bone, position or a part whose centre it takes, rotation).
WEAPON = ([-0.609728, 0.940439, 0.131846], [27.458, 31.422, -3.877])
SOCKET_BONES = {
    "pouch_front_l": "chest", "pouch_front_c": "chest", "pouch_front_r": "chest", "pouch_admin": "chest",
    "pouch_side_l": "chest", "pouch_side_r": "chest", "pouch_dump": "pelvis",
    "back": "chest", "holster": "thigh_r",
}
FINGERS = ["thumb", "index", "middle", "ring", "pinky"]
# Skin the default outfit covers is hidden (skills/humanoid/SLOTS.md): a skin
# vertex is covered when a ray along its normal meets the garment within
# COVER_REACH; the region is the covered set less one ring at its edge, so a
# band of skin stays drawn under each garment edge (collar, cuffs, boot tops).
# region -> (skin parts it is cut from, garments that cover it, slots whose
# option hides it).
COVER_REACH = 0.05
# One garment and one slot per region: an option hides only the skin its own
# garment covers, so a slot turned off shows that skin again (a region shared
# by the coat and the trousers stayed hidden with the coat off).
COVER = {
    "torso_cover_coat": (["body"], ["coat"], ["top"]),
    "torso_cover_trousers": (["body"], ["trousers"], ["bottom"]),
    "arm_cover_l": (["arm_l"], ["coat"], ["top"]),
    "arm_cover_r": (["arm_r"], ["coat"], ["top"]),
    "leg_cover_l": (["leg_l"], ["trousers"], ["bottom"]),
    "leg_cover_r": (["leg_r"], ["trousers"], ["bottom"]),
    "leg_cover_boots_l": (["leg_l"], ["boots"], ["boots"]),
    "leg_cover_boots_r": (["leg_r"], ["boots"], ["boots"]),
    # Cloth under cloth and kit, by the same rule: the layer under is not
    # drawn where the one over it covers it.
    "trousers_under_coat": (["trousers"], ["coat"], ["top"]),
    "trousers_under_belt": (["trousers"], ["belt"], ["belt"]),
    "trousers_under_armour": (["trousers"], ["armour"], ["armour"]),
    "trousers_under_boots": (["trousers"], ["boots"], ["boots"]),
    "coat_under_belt": (["coat"], ["belt"], ["belt"]),
    "coat_under_armour": (["coat"], ["armour"], ["armour"]),
    "coat_under_back": (["coat"], ["back"], ["back"]),
    "coat_under_pouch_dump": (["coat"], ["pouch_dump"], ["pouch_dump"]),
    "belt_under_armour": (["belt"], ["armour"], ["armour"]),
    "belt_under_pouch_dump": (["belt"], ["pouch_dump"], ["pouch_dump"]),
    "belt_under_holster": (["belt"], ["holster"], ["holster"]),
    **{f"armour_under_{k}": (["armour"], [k], [k]) for k in ("pouch_front_l", "pouch_front_c", "pouch_front_r", "pouch_admin", "pouch_side_l", "pouch_side_r", "pouch_dump", "back")},
}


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
    mesh["parts"] = [p for p in mesh["parts"] if p["name"] not in ("knee_pad_l", "knee_pad_r", *COVER, *OLD_COVER)]
    # Bone correctives were sculpted on the old weights: drop them (run.sh
    # records shapes/*.json again after the weights). Slot shapes stay.
    mesh["correctives"] = [c for c in mesh.get("correctives", []) if "bone" not in c]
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
    regions = cover_regions(mesh, parts, under, pos)
    skel = {b["name"]: np.array(b["position"]) for b in json.load(open(args.skeleton))["bones"]}
    for side in "lr":
        crease = elbow_crease(skel, side, pos, regions[f"arm_cover_{side}"])
        regions[f"arm_cover_{side}"] = sorted(set(regions[f"arm_cover_{side}"]) - crease)
        print(f"elbow crease {side}: {len(crease)} skin vertices stay drawn")
    hides = {}
    regions = {n: ids for n, ids in regions.items() if ids}
    for name, ids in regions.items():
        cmds.append({"command": "add_part", "name": name, "parent": COVER[name][0][0] if COVER[name][0][0] in ("trousers", "coat", "belt", "armour") else "body", "vertices": ids})
        for slot in COVER[name][2]:
            hides.setdefault(slot, []).append(name)
    for slot in mesh["slots"]:
        if slot["name"] in hides:
            opt = next(o for o in slot["options"] if o["name"] == slot.get("default"))
            keep = [h for h in (opt.get("hides") or []) if h not in COVER and h not in OLD_COVER]
            c = {"command": "set_option_effects", "slot": slot["name"], "option": opt["name"], "hides": keep + hides[slot["name"]]}
            if opt.get("shapes"):
                c["shapes"] = opt["shapes"]
            cmds.append(c)
    print("cover regions: " + ", ".join(f"{n} {len(v)}" for n, v in regions.items()))
    for part in CLOTH:
        cmds.append({"command": "transfer_weights", "from": "body", "to": part})
    for part in CLOTH:
        cmds.append({"command": "smooth_weights", "vertices": sorted(under(part)), "steps": SMOOTH_STEPS, "strength": SMOOTH_STRENGTH})
    for part, bone, desc in LOCKS:
        cmds.append({"command": "lock_part_bone", "part": part, "bone": bone, "descendants": desc})
    cmds += sockets(doc, mesh, parts, under, pos)
    json.dump(cmds, open(args.out, "w"))
    print(f"prep: {len(body)} body vertices weighted, {len(mesh['bones'])} bones, skeleton key {key}; {len(cmds)} steps -> {args.out}")


CREASE = (0.06, 0.0)  # elbow crease: within this far along the arm of the joint, in front of this


def elbow_crease(skel, side, pos, ids):
    """The arm skin at the front of the elbow. It stays drawn under the
    sleeve: with it hidden, the sleeve's deep crease at a bent elbow showed
    the sleeve's inside."""
    u = skel[f"forearm_{side}"] - skel[f"upper_arm_{side}"]
    u /= np.linalg.norm(u)
    front = np.array([0.0, 0.0, 1.0]) - u[2] * u
    front /= np.linalg.norm(front)
    e = skel[f"forearm_{side}"]
    along, ahead = CREASE
    return {v for v in ids if abs((np.asarray(pos[v]) - e) @ u) < along and (np.asarray(pos[v]) - e) @ front > ahead}


def cover_regions(mesh, parts, under, pos):
    """The covered skin regions of COVER (vertex ids), each eroded one ring."""
    faces = [c for _, c in mesh["faces"]]
    nbrs = {}
    normal = {}
    for c in faces:
        p = [np.asarray(pos[v]) for v in c]
        n = sum(np.cross(p[k] - p[0], p[k + 1] - p[0]) for k in range(1, len(c) - 1))
        for k, v in enumerate(c):
            normal[v] = normal.get(v, 0) + n
            nbrs.setdefault(v, set()).update((c[k - 1], c[(k + 1) % len(c)]))
    body = under("body")
    out = {}
    for name, (skin_parts, garments, _) in COVER.items():
        skin = sorted(set().union(*((parts[p] if p in ("body",) else under(p)) for p in skin_parts)) - set().union(*(under(g) for g in garments)))
        gids = set().union(*(under(g) for g in garments))
        tri = np.array([[pos[c[0]], pos[c[k]], pos[c[k + 1]]] for c in faces if all(v in gids for v in c) for k in range(1, len(c) - 1)], float)
        tree = cKDTree(tri.mean(axis=1))
        covered = set()
        for v in skin:
            o = np.asarray(pos[v], float)
            d = normal[v] / (np.linalg.norm(normal[v]) + 1e-30)
            cand = tree.query_ball_point(o, COVER_REACH + 0.03)
            if not cand:
                continue
            t = tri[cand]
            e1, e2 = t[:, 1] - t[:, 0], t[:, 2] - t[:, 0]
            h = np.cross(d, e2)
            a = np.einsum("ij,ij->i", e1, h)
            ok = np.abs(a) > 1e-12
            f = np.where(ok, 1.0 / np.where(ok, a, 1), 0)
            sv = o - t[:, 0]
            u = f * np.einsum("ij,ij->i", sv, h)
            q = np.cross(sv, e1)
            w = f * (q @ d)
            dist = f * np.einsum("ij,ij->i", e2, q)
            if np.any(ok & (u >= 0) & (w >= 0) & (u + w <= 1) & (dist > 0) & (dist < COVER_REACH)):
                covered.add(v)
        out[name] = covered
    # One ring at the edge stays drawn: drop covered vertices next to skin
    # that the same slot does not hide (the hands, feet and forearms hidden
    # by S2 count for their own slot). Another slot's cover does not count:
    # that slot can be off.
    for name, covered in out.items():
        slots = set(COVER[name][2])
        s2 = set().union(*(under(r) for r, slot in S2_SLOT.items() if slot in slots and r in parts))
        host = set().union(*(under(p) for p in COVER[name][0]))
        if host <= body:
            host, every = body, set().union(s2, *(c for n, c in out.items() if set(COVER[n][2]) == slots and set().union(*(under(p) for p in COVER[n][0])) <= body))
        else:
            every = set().union(*(c for n, c in out.items() if COVER[n][0] == COVER[name][0] and set(COVER[n][2]) == slots))
        edge = {v for v in covered if any(u in host and u not in every for u in nbrs.get(v, ()))}
        out[name] = sorted(covered - edge)
    return out


# The S2 hides (skin cut out under gloves, boots and long sleeves) and the slot
# whose option hides each.
S2_SLOT = {"hands": "gloves", "feet": "boots", "forearm_l": "top", "forearm_r": "top"}
# Region names of earlier binds, removed when a bound document binds again.
OLD_COVER = ("torso_cover",)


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
    # The left hand takes a magazine out of the front-left magazine pouch in
    # a reload: the centre of the pouch's top (its opening), +y out of it.
    pouch = [pos[v] for v in parts["pouch_front_l"]]
    top = max(p[1] for p in pouch)
    mouth = np.mean([p for p in pouch if p[1] > top - 0.005], axis=0)
    out.append({"command": "set_socket", "name": "mag_pouch_l", "bone": "chest", "position": [round(float(mouth[0]), 6), round(float(top), 6), round(float(mouth[2]), 6)], "rotation": [0, 0, 0]})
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


def footprints(mesh, parts, under, pos, weights, bend=BEND, torso=False):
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
    # The share fades out as the arm's weight on the skin rises (ARM_FADE): a
    # hard cut at 5 % put chest 1.0 beside spine 0.9 on the side panels and
    # the coat, and aiming up and down tore them apart by 35 to 46 mm.
    lo, hi = ARM_FADE
    keep = {}
    for v in skin:
        a = sum(x for b, x in weights.get(v, {}).items() if b.startswith(("upper_arm", "clavicle", "forearm")))
        t = min(1.0, max(0.0, (a - lo) / (hi - lo)))
        keep[v] = 1 - t * t * (3 - 2 * t)
    arm = {v for v, k in keep.items() if k <= 0}
    # torso: a chest footprint moves only the torso share (spine, pelvis) to
    # chest and keeps the arm and clavicle weights, so it needs no arm fade;
    # the carrier's own cloth over the plates rides them too (CARRIER_RIDES).
    ride = set()
    if torso:
        keep = {v: 1.0 for v in keep}
        arm = set()
        ride = {v for v in under(CARRIER[0]) if v not in rigid}
    out = {}
    for part, bone, desc in LOCKS:
        ids = sorted(under(part) if desc else parts[part])
        top = min(order.get(v, 99) for v in ids)
        seg = sorted(segment.get(bone, parts["body"]) - arm)
        d, _ = cKDTree(np.array([pos[v] for v in ids])).query(np.array([pos[v] for v in seg]), distance_upper_bound=FOOT + FOOT_FADE)
        share = {}
        edge = bone == "chest" and bend and bend[0] == "edge"
        if edge:
            kit = np.array([pos[v] for v in ids])
            order_x = np.argsort(kit[:, 0])
            kx = kit[order_x, 0]
            ky = kit[order_x, 1]
        for v, dist in zip(seg, d):
            if np.isfinite(dist):
                t = min(1.0, max(0.0, (FOOT + FOOT_FADE - dist) / FOOT_FADE))
                share[v] = t * t * (3 - 2 * t) * keep[v]
                if edge:
                    i0, i1 = np.searchsorted(kx, pos[v][0] - EDGE_REACH), np.searchsorted(kx, pos[v][0] + EDGE_REACH)
                    low = ky[i0:i1].min() if i1 > i0 else ky.min()
                    b = min(1.0, max(0.0, (pos[v][1] - (low - bend[1])) / bend[1]))
                    share[v] *= b * b * (3 - 2 * b)
                elif bone == "chest" and bend:
                    b = min(1.0, max(0.0, (pos[v][1] - bend[0]) / (bend[1] - bend[0])))
                    share[v] *= b * b * (3 - 2 * b)
        for v in free:
            x = share.get(near[v], 0.0)
            if x > 0 and (order[v] < top or (bone == "chest" and v in ride)) and x > out.get(v, (None, 0.0))[1]:
                out[v] = (bone, x)
    return out


RIM_REACH = 0.05  # the carrier's arm opening rim blends toward the arm within this
RIM_SHARE = 0.6  # the share of the skin's weights at the rim itself
RIM_STANDOFF = 0.02  # the carrier sits about this far off the skin


def carrier_rules(mesh, parts, under, pos, weights, rigid, rim_share=RIM_SHARE):
    """The plate carrier's arm opening and lower edge.

    - The rim of each arm opening takes RIM_SHARE of the skin's weights under
      it (clavicle, upper arm), falling off to 0 at RIM_REACH: a carrier on
      chest, spine and the clavicles let the coat 22 mm through the opening
      at a 90 degree raise.
    - The coat under the carrier near the opening (not the sleeve) moves to
      chest as it goes in under the carrier, over the same distance.
    The carrier's lower edge is in the waist band (waist_band).
    On 10 Dec rim shares 0, 0.3 and 0.6 gave the same posed check: the
    footprints after this rule set the same vertices. The coat at a shoulder
    raise is fixed by a corrective (shapes/02_shoulder.json)."""
    # The carrier is a closed shell: its arm opening is where it passes the
    # arm root, the skin ring where the upper arm takes 30 to 70 % (above
    # the armpit). Distances run from that ring, less the carrier's stand-off.
    carrier = sorted(under("armour") - rigid - set().union(*(under(p) for p in ("side_panel_l", "side_panel_r"))))
    rim = sorted(v for v in under("body") if pos[v][1] > 1.3 and 0.3 <= sum(x for b, x in weights[v].items() if b.startswith("upper_arm")) <= 0.7)
    if not rim:
        print("carrier: no arm root found")
        return
    rim_tree = cKDTree(np.array([pos[v] for v in rim]))
    skin = sorted(under("body") - parts["eyeball_l"] - parts["eyeball_r"])
    skin_tree = cKDTree(np.array([pos[v] for v in skin]))
    n_rim = n_coat = 0
    d, _ = rim_tree.query(np.array([pos[v] for v in carrier]))
    for v, dist in zip(carrier, d - RIM_STANDOFF):
        w = dict(weights[v])
        if dist < RIM_REACH:
            t = min(1.0, max(0.0, dist) / RIM_REACH)
            a = rim_share * (1 - t * t * (3 - 2 * t))
            sk = weights[skin[skin_tree.query(pos[v])[1]]]
            w = {b: (1 - a) * w.get(b, 0) + a * sk.get(b, 0) for b in set(w) | set(sk)}
            n_rim += 1
        weights[v] = dict(normalize(w))
    coat = [v for v in under("coat") if v not in rigid]
    car_tree = cKDTree(np.array([pos[v] for v in carrier]))
    for v in coat:
        dr, _ = rim_tree.query(pos[v])
        dr = max(0.0, dr - RIM_STANDOFF)
        if dr > RIM_REACH:
            continue
        dc, _ = car_tree.query(pos[v])
        w = weights[v]
        if dc > 0.025 or sum(x for b, x in w.items() if b.startswith(("upper_arm", "forearm"))) > 0.5:
            continue
        t = min(1.0, dr / RIM_REACH)
        b = t * t * (3 - 2 * t)
        nw = {k: (1 - b) * x for k, x in w.items()}
        nw["chest"] = nw.get("chest", 0) + b
        weights[v] = dict(normalize(nw))
        n_coat += 1
    print(f"carrier: {len(rim)} rim vertices; {n_rim} carrier vertices blend toward the arm, {n_coat} coat vertices under the opening toward chest")


WAIST = (0.95, 1.25, 0.03)  # rest y band and its fade
WAIST_K, WAIST_REACH = 8, 0.02  # the skin a soft layer vertex averages: up to 8 vertices within 2 cm of the nearest


def waist_band(mesh, parts, under, pos, weights, rigid):
    """In the waist band every soft layer (trousers, coat, belt, the
    carrier's cloth) takes the weights of its nearest skin vertex (after the
    footprints), so the layers bend alike and keep their order. Belt, coat
    and carrier each on their own bones folded into one another by up to
    48 mm when the spine bent 22 and the chest 30 degrees (aiming down)."""
    lo, hi, fade = WAIST
    skin = sorted(under("body") - parts["eyeball_l"] - parts["eyeball_r"])
    tree = cKDTree(np.array([pos[v] for v in skin]))
    soft = [v for g in ("trousers", "coat", "belt", "armour") for v in under(g) if v not in rigid and lo - fade <= pos[v][1] <= hi + fade]
    # The mean of the skin within WAIST_REACH (by inverse distance), not the
    # nearest skin vertex: one row off on the nearest pick copied a step in
    # the skin's weights onto the cloth.
    dist, k = tree.query(np.array([pos[v] for v in soft]), k=WAIST_K)
    for v, ds, ks in zip(soft, dist, k):
        y = pos[v][1]
        t = min(1.0, max(0.0, (y - (lo - fade)) / fade), max(0.0, (hi + fade - y) / fade))
        a = t * t * (3 - 2 * t)
        if sum(x for b, x in weights[skin[ks[0]]].items() if b.startswith(("upper_arm", "forearm", "hand"))) > 0.5:
            continue  # a sleeve beside the hip (the hands hang in the band at rest) follows its arm
        near = [(d, i) for d, i in zip(ds, ks) if d <= ds[0] + WAIST_REACH]
        sk = {}
        for d, i in near:
            for b, x in weights[skin[i]].items():
                sk[b] = sk.get(b, 0) + x / (d + 0.005)
        # The waist does not follow the arms: the armpit skin's arm weights
        # on the side panels under the side pouches made 3 cm spikes at a
        # shoulder raise.
        sk = {b: x for b, x in sk.items() if not b.startswith(("upper_arm", "forearm", "hand", "clavicle"))} or sk
        sk = dict(normalize(sk, keep=6))
        w = weights[v]
        weights[v] = dict(normalize({b: (1 - a) * w.get(b, 0) + a * sk.get(b, 0) for b in set(w) | set(sk)}))
    print(f"waist: {len(soft)} soft layer vertices take their skin's weights")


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
    carrier_rules(mesh, parts, under, pos, weights, rigid, args.rim_share)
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
    foot = footprints(mesh, parts, under, pos, weights, args.bend, args.chest_rule == "torso")
    for v, (bone, share) in foot.items():
        if bone == "chest" and args.chest_rule == "torso":
            w = dict(weights[v])
            moved = 0.0
            for b in TORSO_BELOW:
                if b in w:
                    moved += w[b] * share
                    w[b] *= 1 - share
        else:
            w = {b: x * (1 - share) for b, x in weights[v].items()}
            moved = share
        w[bone] = w.get(bone, 0.0) + moved
        weights[v] = dict(normalize(w))
    print(f"footprints: {len(foot)} vertices under rigid kit ({sum(1 for v in foot if v in body)} skin) take its bone")
    waist_band(mesh, parts, under, pos, weights, rigid)
    # The mirror again where the kit over both twins mirrors (the footprints
    # and the waist band read the nearest skin, which can pick a vertex one
    # row off on one side).
    again = 0
    for v, t in pairs:
        fv, ft = foot.get(v, (None, 0)), foot.get(t, (None, 0))
        if t != v and (abs(fv[1] - ft[1]) < 0.05 or (fv[0] is not None and ft[0] is not None)) and (fv[0] is None or swap(fv[0]) == ft[0] or fv[0] == ft[0]) and (finger_of[v] or "  ")[1] == (finger_of[t] or "  ")[1]:
            weights[t] = {swap(x): y for x, y in weights[v].items()}
            again += 1
        elif t == v:
            # A vertex on the middle line: the mean with its own mirror (the
            # waist band's mean over the nearest skin can lean to one side).
            a = weights[v]
            m = {x: 0.5 * (a.get(x, 0) + a.get(swap(x), 0)) for x in set(a) | {swap(x) for x in a}}
            while len(m) > 4:
                low = min(m, key=m.get)
                m.pop(swap(low), None)
                m.pop(low, None)
            weights[v] = dict(normalize(m))
    print(f"mirror again: {again} twin pairs")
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
    foot = footprints(mesh, parts, under, pos, weights, getattr(args, "bend", BEND), getattr(args, "chest_rule", CHEST_RULE) == "torso")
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


def parse_bend(text):
    if text == "none":
        return None
    a, b = text.split(",")
    return ("edge", float(b)) if a == "edge" else (float(a), float(b))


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
    r.add_argument("--rim-share", type=float, default=RIM_SHARE, help="share of the skin's weights at the carrier's arm opening rim (default %(default)s)")
    r.add_argument("--chest-rule", choices=["torso", "all"], default=CHEST_RULE, help="torso: a chest footprint moves only spine and pelvis to chest, and the carrier cloth over the plates takes it; all: the round 4 rule (default %(default)s)")
    r.add_argument("--bend", type=parse_bend, default=BEND, help="LO,HI: a chest footprint on the torso fades out from rest y HI down to LO; edge,FADE: each chest kit part's footprint fades out over FADE below its own lower edge; none keeps it (default %(default)s)")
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
