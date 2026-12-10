#!/usr/bin/env python3
"""Soldier tops (stage "tops" after S3b): the top slot gets the options
none, tshirt, combat_shirt (default) and blouse.

Usage (from the repository root, on a bound document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_tops/tops.py DOC.json OUT.json

- tshirt and combat_shirt are skin-offset modules: the body's torso and arm
  faces copied with the same topology, moved out along the vertex normals
  (OFFSET), with the body's skin weights copied exactly. Where the trousers'
  waist or the glove top is under the copy, the copy goes over that layer
  (LIFT_GAP) and the lift fades over LIFT_PASSES rings. Each open edge (neck,
  sleeve ends, hem) gets a neck or hem band (the last ring BAND_EXTRA further
  out) and a lip down to 1 mm over the layer under it (part hem_<top>).
- blouse is the old loose coat with the air let out: each vertex goes to
  EASE over the layer under it (body, gloves, trousers), keeping a part of its
  own variation; the collar and the closed cuffs stay; the sleeve pockets
  follow the sleeve.
- Hides, one garment and one slot each: <top>_skin (the copied skin less one
  ring at its edge), trousers_under_<top>; the blouse keeps the old cover
  regions under its own names.
Prints a short summary.
"""
import argparse
import sys
import os

import numpy as np
from scipy.spatial import cKDTree

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from geom import Doc, Surface, load, save  # noqa: E402

WAIST_Y = 1.0  # the tight tops start at the torso ring at 1.011 m (under the belt)
LIFT_GAP = 0.0025  # a tight top over the trousers' waist or the glove top
LIFT_PASSES = 2
BAND_EXTRA = 0.0015  # neck band and hems stand this much further out
LIP_GAP = 0.001  # the lip ends this far over the layer under it
COVER_REACH = 0.05
# name -> offset torso, offset sleeve, sleeve end (upper arm 0..1, forearm 1..2), neck
TOPS = {
    "tshirt": {"offset": 0.0025, "sleeve": 0.0025, "arm_end": 0.5, "collar": False, "material": "cotton_jersey", "sleeve_material": None},
    "combat_shirt": {"offset": 0.003, "sleeve": 0.0035, "arm_end": 1.84, "collar": True, "material": "cotton_jersey", "sleeve_material": "ocp_fabric"},
}
# The mock collar of the combat shirt runs up the neck to y < COLLAR_Y0 - COLLAR_TILT * z.
COLLAR_Y0 = 1.552
COLLAR_TILT = 0.2
# Blouse ease over the layer under it (realistic: torso 8-15 mm, sleeve 5-8 mm).
EASE_TORSO = 0.012
EASE_SLEEVE = 0.0065
EASE_WAIST = 0.004
WAIST_TOP = 1.07
WAIST_FADE = 0.05
KEEP_VARIATION = 0.3
TAN = [0.62, 0.53, 0.4]  # tan 499
OCP = [0.45, 0.43, 0.33]  # the coat's colour
CUFF_CENTRES = [(0.541, 1.034, 0.107), (-0.541, 1.034, 0.107)]


def adjacency(faces):
    nb = {}
    for c in faces.values():
        for i in range(len(c)):
            a, b = c[i], c[(i + 1) % len(c)]
            nb.setdefault(a, set()).add(b)
            nb.setdefault(b, set()).add(a)
    return nb


def boundary_loops(faces):
    count = {}
    nxt = {}
    for c in faces:
        for i in range(len(c)):
            a, b = c[i], c[(i + 1) % len(c)]
            key = (min(a, b), max(a, b))
            count[key] = count.get(key, 0) + 1
            nxt[(a, b)] = True
    edges = [(a, b) for (a, b) in nxt if count[(min(a, b), max(a, b))] == 1]
    succ = {a: b for a, b in edges}
    loops, seen = [], set()
    for a, _ in edges:
        if a in seen:
            continue
        loop, v = [], a
        while v not in seen and v in succ:
            seen.add(v)
            loop.append(v)
            v = succ[v]
        loops.append(loop)
    return loops


def newell(P):
    n = np.zeros(3)
    for i in range(len(P)):
        a, b = P[i], P[(i + 1) % len(P)]
        n += np.array([(a[1] - b[1]) * (a[2] + b[2]), (a[2] - b[2]) * (a[0] + b[0]), (a[0] - b[0]) * (a[1] + b[1])])
    return n / (np.linalg.norm(n) or 1.0)


def bones(d):
    return {b["name"]: (np.array(b["position"]), np.array(b["tail"])) for b in d.m["bones"]}


def arm_param(p, side, bn):
    a, t = bn[f"upper_arm_{side}"]
    tu = (p - a) @ (t - a) / ((t - a) @ (t - a))
    if tu <= 1.0:
        return tu
    a, t = bn[f"forearm_{side}"]
    return 1.0 + (p - a) @ (t - a) / ((t - a) @ (t - a))


def skin_selection(d, cfg, bn):
    body = d.under("body") - d.parts["eyeball_l"] - d.parts["eyeball_r"]
    head = d.under("head")
    arms = {"l": d.under("arm_l"), "r": d.under("arm_r")}
    hands = d.under("hands") | d.under("hand_l") | d.under("hand_r")
    excl = head | hands | d.under("leg_l") | d.under("leg_r") | d.parts["feet"] | arms["l"] | arms["r"]
    sel = {v for v in body - excl if d.pos[v][1] >= WAIST_Y}
    sleeve = set()
    # The arm is a lathe: 24 ids a ring, in id order. Cut on whole rings.
    for s, ids in arms.items():
        ids = sorted(ids - hands)
        rings = {}
        for v in ids:
            rings.setdefault((v - ids[0]) // 24, []).append(v)
        for ring in rings.values():
            if np.mean([arm_param(d.pos[v], s, bn) for v in ring]) < cfg["arm_end"]:
                sleeve.update(ring)
    collar = set()
    if cfg["collar"]:
        for v in head:
            p = d.pos[v]
            if p[1] < COLLAR_Y0 - COLLAR_TILT * p[2]:
                collar.add(v)
    return sel | sleeve | collar, sleeve, collar


def build_tight(d, name, cfg, bn, lower, ids):
    sel, sleeve, collar = skin_selection(d, cfg, bn)
    bfaces = d.part_faces("body", d.under("body"))
    # Faces of the skin whose corners are all selected (head faces for the collar too).
    fids = [f for f, c in d.faces.items() if all(v in sel for v in c)]
    bset = set(bfaces)
    nrm = d.normals(bfaces + [f for f in d.part_faces("head") if f not in bset])
    used = sorted({v for f in fids for v in d.faces[f]})
    nb = adjacency({f: d.faces[f] for f in fids})
    base = {v: cfg["sleeve"] if v in sleeve else cfg["offset"] for v in used}
    # Lift over the layers under the top (trousers waist, glove top).
    req = dict(base)
    lifted = 0
    for v in used:
        t = lower.ray(d.pos[v] + nrm[v] * 1e-4, nrm[v], 0.05)
        if t is not None:
            req[v] = max(req[v], t + LIFT_GAP)
            lifted += 1
    off = dict(req)
    for _ in range(LIFT_PASSES):
        off = {v: max(req[v], np.mean([off[u] for u in nb[v]])) for v in used}
    loops = boundary_loops([d.faces[f] for f in fids])
    edge = {v for lp in loops for v in lp}
    newid = {}
    for v in used:
        newid[v] = ids["v"]
        ids["v"] += 1
        extra = BAND_EXTRA if v in edge else 0.0
        p = d.pos[v] + nrm[v] * (off[v] + extra)
        d.m["vertices"].append([newid[v], *map(float, p)])
        d.m["weights"].append([newid[v], [list(w) for w in d.weights[v]]])
    new_faces = []
    for f in fids:
        new_faces.append([ids["f"], [newid[v] for v in d.faces[f]]])
        ids["f"] += 1
    d.m["faces"].extend(new_faces)
    # Lips: from each open edge down to LIP_GAP over the layer under it.
    lip_ids = []
    for lp in loops:
        lip = {}
        for v in lp:
            lip[v] = ids["v"]
            ids["v"] += 1
            under = req[v] - LIFT_GAP if req[v] > base[v] else 0.0  # 0 on skin, else the layer under it
            p = d.pos[v] + nrm[v] * (under + LIP_GAP)
            d.m["vertices"].append([lip[v], *map(float, p)])
            d.m["weights"].append([lip[v], [list(w) for w in d.weights[v]]])
            lip_ids.append(lip[v])
        for i in range(len(lp)):
            a, b = lp[i], lp[(i + 1) % len(lp)]
            # The skin face has a -> b; the band faces outward from the opening: (b, a, lip a, lip b).
            d.m["faces"].append([ids["f"], [newid[b], newid[a], lip[a], lip[b]]])
            ids["f"] += 1
    verts = [newid[v] for v in used]
    parts = [{"name": name, "parent": None, "vertices": verts + lip_ids, "material": cfg["material"]}]
    if cfg["sleeve_material"]:
        for s in "lr":
            arm = d.under(f"arm_{s}")
            parts.append({"name": f"{name}_sleeve_{s}", "parent": name, "vertices": [newid[v] for v in used if v in sleeve and v in arm], "material": cfg["sleeve_material"]})
        if collar:
            ring = {u for v in collar for u in nb.get(v, ()) if u not in collar}
            parts.append({"name": f"{name}_collar", "parent": name, "vertices": [newid[v] for v in used if v in collar or v in ring], "material": cfg["sleeve_material"]})
    parts.append({"name": f"hem_{name}", "parent": name, "vertices": lip_ids + [newid[v] for v in edge], "material": None})
    # The skin the top covers, less one ring at its edge.
    # A face with an edge corner stays drawn: one ring of skin under each open edge.
    region = {v for v in used if v not in edge}
    # A hidden face whose normal ray misses the top within COVER_REACH (the
    # gate's exposed check) stays drawn.
    newpos = {newid[v]: d.pos[v] + nrm[v] * (off[v] + (BAND_EXTRA if v in edge else 0.0)) for v in used}
    top_tris = np.array([[newpos[newid[c[0]]], newpos[newid[c[k]]], newpos[newid[c[k + 1]]]] for c in (d.faces[f] for f in fids) for k in range(1, len(c) - 1)])
    S = Surface(top_tris)
    dropped = 0
    for f in fids:
        c = d.faces[f]
        if not all(v in region for v in c):
            continue
        P = np.array([d.pos[v] for v in c])
        n = newell(P)
        if S.ray(P.mean(0), n, COVER_REACH) is None:
            region -= set(c)
            dropped += 1
    region = sorted(region)
    parts.append({"name": f"{name}_skin", "parent": "body", "vertices": region})
    for p in parts:
        d.m["parts"].append(p)
    return {"faces": len(fids), "verts": len(used), "lifted": lifted, "loops": [len(lp) for lp in loops], "region": len(region), "kept_drawn": dropped, "max_offset_mm": round(1000 * max(off.values()), 1)}


def deflate_blouse(d):
    """The old coat becomes the blouse: EASE over the layer under it."""
    body = d.under("body") - d.parts["eyeball_l"] - d.parts["eyeball_r"]
    under_faces = d.part_faces("body", body) + d.part_faces("gloves") + d.part_faces("trousers")
    U = Surface(d.tris(under_faces))
    coat = sorted(d.under("coat"))
    fixed = d.under("collar") | d.parts.get("hem_collar", set())
    follow = d.under("sleeve_pocket_l") | d.under("sleeve_pocket_r")
    arm_skin = d.under("arm_l") | d.under("arm_r") | d.under("hands") | d.under("gloves")
    P = np.array([d.pos[v] for v in coat])
    dist, cp, _ = U.closest(P)
    # Which under-surface each vertex is nearest: an arm (sleeve) or the torso.
    skin_ids = sorted(body | d.under("gloves"))
    st = cKDTree(np.array([d.pos[v] for v in skin_ids]))
    _, k = st.query(P)
    is_sleeve = np.array([skin_ids[i] in arm_skin for i in k])
    # The belt cinches the blouse at the waist: EASE_WAIST below WAIST_TOP, back to EASE_TORSO over WAIST_FADE.
    cinch = np.clip((P[:, 1] - WAIST_TOP) / WAIST_FADE, 0, 1)
    target = np.where(is_sleeve, EASE_SLEEVE, EASE_WAIST + (EASE_TORSO - EASE_WAIST) * cinch)
    med_s = np.median(dist[is_sleeve]) if is_sleeve.any() else 0
    med_t = np.median(dist[~is_sleeve]) if (~is_sleeve).any() else 0
    med = np.where(is_sleeve, med_s, med_t)
    new = np.clip(target + KEEP_VARIATION * (dist - med), 0.7 * target, 1.5 * target)
    out = (P - cp) / np.maximum(dist[:, None], 1e-9)
    goal = cp + out * new[:, None]
    # Fade: the collar stays, and the closed cuffs stay for 3 cm, back to full 9 cm up the arm.
    f = np.ones(len(coat))
    y = P[:, 1]
    f *= np.clip((1.53 - y) / 0.05, 0, 1)
    for c in CUFF_CENTRES:
        r = np.linalg.norm(P - np.array(c), axis=1)
        f *= np.clip((r - 0.03) / 0.06, 0, 1)
    for i, v in enumerate(coat):
        if v in fixed or v in follow:
            f[i] = 0
    disp = (goal - P) * f[:, None]
    # Smooth the move over the coat mesh.
    idx = {v: i for i, v in enumerate(coat)}
    nb = adjacency({fid: c for fid, c in d.faces.items() if all(v in idx for v in c)})
    mov = np.array([not (v in fixed or v in follow) for v in coat])
    for _ in range(6):
        nd = disp.copy()
        for v, i in idx.items():
            if not mov[i] or v not in nb:
                continue
            nd[i] = 0.5 * disp[i] + 0.5 * np.mean([disp[idx[u]] for u in nb[v]], axis=0)
        disp = nd
    Q = P + disp
    # Never closer than 0.6 x target to the layer under it.
    d2, cp2, _ = U.closest(Q)
    low = d2 < 0.6 * target
    out2 = (Q - cp2) / np.maximum(d2[:, None], 1e-9)
    Q[low] = cp2[low] + out2[low] * (0.6 * target[low])[:, None]
    # Pockets follow the nearest sleeve vertex.
    base_ids = [i for i, v in enumerate(coat) if v not in follow and v not in fixed]
    bt = cKDTree(P[base_ids])
    for i, v in enumerate(coat):
        if v in follow:
            _, j = bt.query(P[i])
            Q[i] = P[i] + (Q[base_ids[j]] - P[base_ids[j]])
    for i, v in enumerate(coat):
        d.pos[v] = Q[i]
    for row in d.m["vertices"]:
        if row[0] in idx:
            q = Q[idx[row[0]]]
            row[1], row[2], row[3] = float(q[0]), float(q[1]), float(q[2])
    d3, _, _ = U.closest(Q)
    s = is_sleeve
    return {"before_mm": [round(1000 * np.median(dist[~s]), 1), round(1000 * np.median(dist[s]), 1)], "after_mm": [round(1000 * np.median(d3[~s]), 1), round(1000 * np.median(d3[s]), 1)], "after_p95_mm": [round(1000 * np.percentile(d3[~s], 95), 1), round(1000 * np.percentile(d3[s], 95), 1)]}


def covered(d, cloth_ids, garment_faces, nrm):
    """Ids of cloth_ids whose ray along the normal meets the garment within COVER_REACH."""
    S = Surface(d.tris(garment_faces))
    out = set()
    for v in cloth_ids:
        if v in nrm and S.ray(d.pos[v] + nrm[v] * 1e-4, nrm[v], COVER_REACH) is not None:
            out.add(v)
    return out


def erode(ids, nb):
    return {v for v in ids if all(u in ids for u in nb.get(v, ()))}


RENAME = {"coat": "blouse", "torso_cover_coat": "torso_cover_blouse", "arm_cover_l": "arm_cover_blouse_l", "arm_cover_r": "arm_cover_blouse_r", "trousers_under_coat": "trousers_under_blouse"}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("out")
    a = ap.parse_args()
    d = Doc(load(a.doc))
    bn = bones(d)
    summary = {"blouse": deflate_blouse(d)}
    lower = Surface(d.tris(d.part_faces("trousers") + d.part_faces("gloves")))
    ids = {"v": max(d.pos) + 1, "f": max(d.faces) + 1}
    for name, cfg in TOPS.items():
        summary[name] = build_tight(d, name, cfg, bn, lower, ids)
    # Rename the coat and its regions; drop the coat's cloth-under-kit regions (stage fit makes them again).
    for p in d.m["parts"]:
        if p["name"] in RENAME:
            p["name"] = RENAME[p["name"]]
        if p.get("parent") in RENAME:
            p["parent"] = RENAME[p["parent"]]
    drop = {"coat_under_armour", "coat_under_back", "coat_under_belt", "coat_under_pouch_dump"}
    d.m["parts"] = [p for p in d.m["parts"] if p["name"] not in drop]
    for s in d.m["slots"]:
        for o in s["options"]:
            if o.get("hides"):
                o["hides"] = [RENAME.get(h, h) for h in o["hides"] if h not in drop]
    # Trousers under each tight top.
    d2 = Doc(d.doc)
    tn = d2.normals(d2.part_faces("trousers"))
    tr = d2.under("trousers")
    tnb = adjacency({f: c for f, c in d2.faces.items() if all(v in tr for v in c)})
    for name in TOPS:
        top_faces = [f for f in d2.part_faces(name) if f not in set(d2.part_faces(f"hem_{name}"))]
        cov = erode(covered(d2, tr, top_faces, tn), tnb)
        d.m["parts"].append({"name": f"trousers_under_{name}", "parent": "trousers", "vertices": sorted(cov)})
        summary[name]["trousers_under"] = len(cov)
    # The top slot.
    top = next(s for s in d.m["slots"] if s["name"] == "top")
    old = top["options"][0]
    clip_sets = old.get("clip_sets", [])
    blouse = dict(old)
    blouse["name"] = "blouse"
    blouse["parts"] = ["blouse"]
    opts = [
        {"name": "tshirt", "parts": ["tshirt"], "clip_sets": clip_sets, "hides": ["tshirt_skin", "trousers_under_tshirt"]},
        {"name": "combat_shirt", "parts": ["combat_shirt"], "clip_sets": clip_sets, "hides": ["combat_shirt_skin", "trousers_under_combat_shirt"]},
        blouse,
    ]
    top["options"] = opts
    top["optional"] = True
    top["default"] = "combat_shirt"
    top.pop("active", None)
    colors = {"tshirt": TAN, "combat_shirt": TAN, "combat_shirt_sleeve_l": OCP, "combat_shirt_sleeve_r": OCP, "combat_shirt_collar": OCP}
    for p in d.m["parts"]:
        p.setdefault("relation", {"kind": "unique"})
        p.setdefault("color", colors.get(p["name"]))
        p.setdefault("material", None)
    save(d.doc, a.out)
    for k, v in summary.items():
        print(k, v)


if __name__ == "__main__":
    main()
