#!/usr/bin/env python3
"""The garment openings of the dressed soldier (cuffs, collar, hems, boot and
glove tops): close each one on the layer under it, rebuild the cover hides,
and check that no opening shows a hidden face.

Usage (from the repository root, on a document saved as JSON by mesh_do):
  python3 -I tools/character/soldier_s3b/openings.py close DOC.json
  python3 -I tools/character/soldier_s3b/openings.py cover DOC.json [--skeleton S]
  python3 -I tools/character/soldier_s3b/openings.py check DOC.json [--out FILE.json]

close  tapers the last loops of each opening in OPENINGS onto the layer under
       it (GAP_IN to the lining, GAP_IN + THICK to the shell, blended over
       BLEND along the limb), blends those vertices' weights toward the layer
       under them, and adds an inner hem band (a lip THICK inside the edge and
       a lining up to BAND long, faced inward; part hem_<opening>). An opening
       in BAND_ONLY gets only the band. A closed opening is not tapered again
       (its band takes its edge's weights again). It edits DOC.json.
cover  rebuilds the cover regions (bind.py COVER, one garment and one slot
       each), keeps skin and cloth drawn inside each limb opening for DEPTH x
       its diameter along the limb, then un-hides every hidden face a sight
       line from around an opening meets first (each slot off in turn, and PAIRS). It
       edits DOC.json: the region parts and the options' hides.
check  casts the sight lines from around every opening (VIEW_*) for the
       default outfit, each slot off and the pairs in PAIRS, and counts the
       lines whose first face is a hidden one. Exit 1 when any line does.
"""
import argparse
import json
import os
import sys

import numpy as np
from scipy.spatial import cKDTree

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from bind import COVER, OLD_COVER, S2_SLOT, cover_regions, elbow_crease, parts_of, swap, twins  # noqa: E402

# name -> (garment, rest centre of its edge loop, layers under it, close it).
# Inner layers close first: the cuff closes on the closed glove top, the boot
# top on the closed trouser hem.
OPENINGS = {
    "glove_top_l": ("gloves", (0.529, 1.045, 0.105), ["body"], True),
    "glove_top_r": ("gloves", (-0.529, 1.045, 0.105), ["body"], True),
    "cuff_l": ("coat", (0.541, 1.034, 0.107), ["gloves", "body"], True),
    "cuff_r": ("coat", (-0.541, 1.034, 0.107), ["gloves", "body"], True),
    "collar": ("coat", (0.0, 1.53, 0.036), ["body"], True),
    "trouser_hem_l": ("trousers", (0.1, 0.134, 0.0), ["body"], True),
    "trouser_hem_r": ("trousers", (-0.1, 0.134, 0.0), ["body"], True),
    "boot_top_l": ("boots", (0.099, 0.205, 0.0), ["trousers", "body"], True),
    "boot_top_r": ("boots", (-0.099, 0.205, 0.0), ["trousers", "body"], True),
    "coat_hem": ("coat", (0.0, 0.985, 0.02), ["trousers", "body"], False),
    "waist": ("trousers", (0.0, 1.1, 0.036), ["body"], False),
}
GAP_IN = 0.003  # lining to the layer under it (OCP cuff tab tightened: 2-3 mm)
THICK = 0.003  # shell to lining
BLEND = 0.06  # the taper fades out this far up the limb
BAND_ONLY = {"collar"}  # the stand collar keeps its shape (a taper onto the neck, which is not round and widens into the shoulders, put skin through it); it gets the hem band only
BAND = 0.02  # inner hem band length
DEPTH = 1.5  # skin kept drawn inside a limb opening, in opening diameters
LIMB = 0.16  # an opening narrower than this is a limb opening
VIEW_DIST = (0.08, 0.2, 0.4)
VIEW_TILT = (0.0, 25.0, 50.0, 70.0)
VIEW_TURN = 12
LOCAL = 0.45  # faces within this of an opening's centre block or show
SEAM_REACH = 0.15  # a region takes the ring of a neighbour region its own garment is over within this
PAIRS = [("top", "bottom"), ("top", "gloves"), ("bottom", "boots"), ("top", "armour")]


class Doc:
    def __init__(self, path):
        self.path = path
        self.d = json.load(open(path))
        self.m = self.d["mesh"]
        self.refresh()

    def refresh(self):
        self.parts, self.under = parts_of(self.m)
        self.pos = {v[0]: np.array(v[1:4], float) for v in self.m["vertices"]}
        self.faces = {f: c for f, c in self.m["faces"]}
        self.cache = {}

    def part_faces(self, name):
        if name not in self.cache:
            u = self.under(name) if name in self.parts else set()
            self.cache[name] = {f for f, c in self.faces.items() if all(v in u for v in c)}
        return self.cache[name]

    def save(self):
        self.m["vertices"] = [[v, *map(float, p)] for v, p in sorted(self.pos.items())]
        json.dump(self.d, open(self.path, "w"))

    def slot_option(self, slot):
        return next(o for o in slot["options"] if o["name"] == (slot.get("active") or slot.get("default")))

    def hidden(self, off):
        """(faces hidden by worn options, faces of slots off) for slots `off` off."""
        hid, gone = set(), set()
        for slot in self.m["slots"]:
            opt = self.slot_option(slot)
            if slot["name"] in off:
                for p in opt.get("parts") or []:
                    gone |= self.part_faces(p)
                continue
            for r in opt.get("hides") or []:
                hid |= self.part_faces(r)
        return hid - gone, gone

    def boundary_loop(self, garment, centre):
        u = self.under(garment)
        edges = set()
        for c in self.faces.values():
            if all(v in u for v in c):
                for k in range(len(c)):
                    edges.add((c[k], c[(k + 1) % len(c)]))
        nxt = {a: b for a, b in edges if (b, a) not in edges}
        seen, best = set(), None
        for a in list(nxt):
            if a in seen:
                continue
            loop, b = [a], nxt[a]
            seen.add(a)
            while b != a and b in nxt and b not in seen:
                loop.append(b)
                seen.add(b)
                b = nxt[b]
            d = np.linalg.norm(np.mean([self.pos[v] for v in loop], 0) - np.asarray(centre))
            if best is None or d < best[0]:
                best = (d, loop)
        if best is None or best[0] > 0.05:
            sys.exit(f"no edge loop of {garment} near {centre}")
        return best[1]

    def rim(self, name, nb):
        """The edge loop of opening `name` (its vertices) and its hem band part's vertices (empty before close)."""
        garment, centre = OPENINGS[name][:2]
        band = self.under(f"hem_{name}") if f"hem_{name}" in self.parts else set()
        if not band:
            return self.boundary_loop(garment, centre), band
        u = self.under(garment)
        return sorted({w for v in band for w in nb.get(v, ()) if w in u and w not in band}), band

    def neighbours(self):
        nb = {}
        for c in self.faces.values():
            for k, v in enumerate(c):
                nb.setdefault(v, set()).update((c[k - 1], c[(k + 1) % len(c)]))
        return nb


def frame(doc, garment, loop, nb, band=frozenset()):
    """Centre, axis into the garment, diameter of an edge loop."""
    p = np.array([doc.pos[v] for v in loop])
    c = p.mean(0)
    n = np.linalg.svd(p - c)[2][2]
    u = doc.under(garment) - set(band)
    ring, seen = set(loop), set(loop)
    for _ in range(3):
        ring = {w for v in ring for w in nb.get(v, ()) if w in u and w not in seen}
        seen |= ring
    inner = np.mean([doc.pos[v] for v in ring], 0)
    if (inner - c) @ n < 0:
        n = -n
    return c, n, 2 * np.linalg.norm(p - c, axis=1).mean()


def triangles(doc, fids):
    tri, owner = [], []
    for f in fids:
        c = doc.faces[f]
        for k in range(1, len(c) - 1):
            tri.append([doc.pos[c[0]], doc.pos[c[k]], doc.pos[c[k + 1]]])
            owner.append(f)
    return np.array(tri, float).reshape(-1, 3, 3), np.array(owner)


def ray_hits(orig, dirs, tri, chunk=96):
    """Every hit of each ray: (ray index, distance, triangle index), sorted by ray then distance."""
    e1, e2 = tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0]
    out_r, out_t, out_i = [], [], []
    for s in range(0, len(orig), chunk):
        o, d = orig[s:s + chunk, None, :], dirs[s:s + chunk, None, :]
        h = np.cross(d, e2[None])
        a = np.einsum("rtk,tk->rt", h, e1)
        ok = np.abs(a) > 1e-14
        f = np.where(ok, 1.0 / np.where(ok, a, 1.0), 0.0)
        sv = o - tri[None, :, 0]
        uu = f * np.einsum("rtk,rtk->rt", sv, h)
        q = np.cross(sv, e1[None])
        vv = f * np.einsum("rtk,rk->rt", q, d[:, 0])
        t = f * np.einsum("tk,rtk->rt", e2, q)
        hit = ok & (uu >= 0) & (vv >= 0) & (uu + vv <= 1) & (t > 1e-6)
        r, i = np.nonzero(hit)
        out_r.append(r + s)
        out_t.append(t[r, i])
        out_i.append(i)
    r, t, i = np.concatenate(out_r), np.concatenate(out_t), np.concatenate(out_i)
    order = np.lexsort((t, r))
    return r[order], t[order], i[order]


def first_along(doc, origins, dirs, fids, reach):
    """Distance to the first of faces `fids` along each ray (inf when none within reach)."""
    tri, _ = triangles(doc, fids)
    out = np.full(len(origins), np.inf)
    if len(tri) == 0:
        return out
    r, t, _ = ray_hits(np.asarray(origins), np.asarray(dirs), tri)
    keep = t < reach
    r, t = r[keep], t[keep]
    first = np.unique(r, return_index=True)
    out[first[0]] = t[first[1]]
    return out


def close(args):
    doc = Doc(args.doc)
    nb = doc.neighbours()
    m = doc.m
    weights = {v: dict(w) for v, w in m["weights"]}
    cover_names = set(COVER) | set(OLD_COVER) | set(S2_SLOT)
    new_v, new_f = m["next_vertex"], m["next_face"]
    uv = {}
    for f, v, a, b in m["uvs"]:
        uv[(f, v)] = (a, b)
    face_of_edge = {}
    for f, c in doc.faces.items():
        for k in range(len(c)):
            face_of_edge[(c[k], c[(k + 1) % len(c)])] = f
    report = []
    touched = set()  # vertices whose weights close set
    for name, (garment, centre, inner, closes) in OPENINGS.items():
        if not closes:
            continue
        loop, band = doc.rim(name, nb)
        c, axis, dia0 = frame(doc, garment, loop, nb, band)
        u = doc.under(garment) - band
        inner_f = set().union(*(doc.part_faces(p) for p in inner)) - doc.part_faces(garment)
        near = {f for f in inner_f if np.linalg.norm(doc.pos[doc.faces[f][0]] - c) < 0.3}
        # The taper: garment vertices within BLEND of the edge, along the axis.
        # Only this limb's tube: within 1.2 radii (plus 2 cm) of the axis.
        blend = BLEND
        gap_in = GAP_IN
        ids = [v for v in u if -0.04 <= (doc.pos[v] - c) @ axis <= blend and np.linalg.norm((doc.pos[v] - c) - ((doc.pos[v] - c) @ axis) * axis) < 0.6 * dia0 + 0.02]
        radial = []
        for v in ids:
            r = doc.pos[v] - c
            r = r - (r @ axis) * axis
            radial.append(r / (np.linalg.norm(r) + 1e-12))
        radial = np.array(radial)
        gap = first_along(doc, [doc.pos[v] for v in ids], -radial, near, dia0)
        inner_v = sorted(set().union(*(doc.under(p) for p in inner)) - u)
        tree = cKDTree([doc.pos[v] for v in inner_v])
        moved = 0
        s_all = np.array([(doc.pos[v] - c) @ axis for v in ids])
        x_all = np.clip((s_all - 0.01) / (blend - 0.01), 0, 1)
        w_all = 1 - x_all * x_all * (3 - 2 * x_all)
        # The full shrink where a ray meets the layer under; a vertex whose ray
        # misses takes its nearest neighbours' (a vertex left out stood out as a tab).
        full = np.where(np.isfinite(gap), np.maximum(0.0, gap - gap_in - THICK), np.nan)
        hit = np.isfinite(full)
        if hit.any() and not hit.all():
            pts = np.array([doc.pos[v] for v in ids])
            k = min(4, int(hit.sum()))
            _, nn = cKDTree(pts[hit]).query(pts[~hit], k=k)
            full[~hit] = full[hit][np.asarray(nn).reshape(len(pts[~hit]), -1)].mean(1)
        # Two smoothing passes along the garment, so the taper has no lumps.
        at = {v: k for k, v in enumerate(ids)}
        for _ in range(2):
            full = np.array([np.mean([full[at[w_]] for w_ in nb[v] if w_ in at] + [full[at[v]]]) for v in ids])
        # Cloth past the edge (the cuff tab) moves with the nearest edge vertex.
        beyond = s_all < -0.002
        edge_at = np.array([at[v] for v in loop if v in at])
        if beyond.any() and len(edge_at):
            _, nn = cKDTree(np.array([doc.pos[ids[k]] for k in edge_at])).query(np.array([doc.pos[ids[k]] for k in np.nonzero(beyond)[0]]))
            full[beyond] = full[edge_at[np.atleast_1d(nn)]]
            gap = np.where(beyond, np.inf, gap)
        if name in BAND_ONLY:
            w_all = np.zeros_like(w_all)
        for v, r, g, w, sh in zip(ids, radial, gap, w_all, full):
            if w <= 0:
                continue
            if np.isfinite(g):
                sh = min(sh, max(0.0, g - gap_in - THICK))
            shrink = sh * w
            if shrink > 1e-5 and not band:
                doc.pos[v] = doc.pos[v] - r * shrink
                moved += 1
            # The cuff rides the layer under it: weights blend toward that layer's.
            # A glove keeps its own (bind.py gives each finger's cloth its finger;
            # the nearest skin at the wrist can be the thumb).
            if garment == "gloves":
                continue
            near_w = weights[inner_v[tree.query(doc.pos[v])[1]]]
            mix = {b: (1 - w) * x_ + 0 for b, x_ in weights[v].items()}
            for b, x_ in near_w.items():
                mix[b] = mix.get(b, 0) + w * x_
            top = sorted(mix.items(), key=lambda kv: -kv[1])[:4]
            tot = sum(x_ for _, x_ in top)
            weights[v] = {b: x_ / tot for b, x_ in top}
            touched.add(v)
        if band:
            # Closed before (a bind again): each band vertex takes the weights of the nearest edge vertex.
            edge_ids = list(loop)
            etree = cKDTree([doc.pos[v] for v in edge_ids])
            for v in band:
                weights[v] = dict(weights[edge_ids[etree.query(doc.pos[v])[1]]])
            report.append(f"{name}: closed before; {moved} vertices tapered again, band weights copied")
            continue
        # The inner hem band: a lip and a lining, faced into the opening.
        n = len(loop)
        lip, end = {}, {}
        pts = []
        for a in loop:
            r = doc.pos[a] - c
            r = r - (r @ axis) * axis
            r /= np.linalg.norm(r) + 1e-12
            pts.append((doc.pos[a] - r * THICK + axis * 0.001, doc.pos[a] - r * THICK + axis * BAND, r))
        # Keep the lining GAP_IN off the layer under it: where that layer
        # widens inside the opening (the neck into the shoulders), the band
        # is shortened until it fits inside the edge.
        near_tri, _ = triangles(doc, near)
        for k, a in enumerate(loop):
            lp, ep, r = pts[k]
            edge_r = (doc.pos[a] - c) - ((doc.pos[a] - c) @ axis) * axis
            room = np.linalg.norm(edge_r) - THICK
            fitted = []
            for want in (0.001, BAND):
                s = want
                while True:
                    o = c + axis * ((doc.pos[a] - c) @ axis + s)
                    rr, tt, _ = ray_hits(o[None], r[None], near_tri) if len(near_tri) else (np.array([]), np.array([]), None)
                    inner_r = tt[tt < room + 0.01].max() if np.any(tt < room + 0.01) else 0.0
                    if inner_r + gap_in <= room or s <= 0.0015:
                        fitted.append(o + r * max(room, inner_r + gap_in) if s <= 0.0015 else o + r * room)
                        break
                    s *= 0.6
            lp, ep = fitted
            for store, p in ((lip, lp), (end, ep)):
                store[a] = new_v
                doc.pos[new_v] = p
                weights[new_v] = dict(weights[a])
                touched.add(new_v)
                new_v += 1
        src = {lip[a]: a for a in loop} | {end[a]: a for a in loop}
        for k in range(n):
            a, b = loop[k], loop[(k + 1) % n]
            f0 = face_of_edge.get((a, b))
            ua, ub = uv.get((f0, a)), uv.get((f0, b))
            for quad, dv in (([b, a, lip[a], lip[b]], 0.002), ([lip[b], lip[a], end[a], end[b]], 0.006)):
                m["faces"].append([new_f, quad])
                if ua and ub:
                    for vtx in quad:
                        base = ub if src.get(vtx, vtx) == b else ua
                        off = 0.0 if vtx in (a, b) else (0.002 if vtx in (lip[a], lip[b]) else 0.006)
                        m["uvs"].append([new_f, vtx, base[0], base[1] + off])
                new_f += 1
        for p in m["parts"]:
            if p["name"] in cover_names:
                continue
            have = set(p["vertices"])
            add = [nv for nv, a in src.items() if a in have]
            if add:
                p["vertices"] = sorted(have | set(add))
        m["parts"].append({"name": f"hem_{name}", "parent": garment, "vertices": sorted(src), "relation": {"kind": "unique"}, "color": None, "material": None})
        for corr in m["correctives"]:
            deltas = {e[0]: e[1:] for e in corr["deltas"]}
            extra = [[nv, *deltas[a]] for nv, a in src.items() if a in deltas]
            corr["deltas"].extend(extra)
        loop_p = np.array([doc.pos[v] for v in loop])
        dia1 = 2 * np.linalg.norm(loop_p - loop_p.mean(0), axis=1).mean()
        report.append(f"{name}: {moved} vertices tapered, edge diameter {dia0 * 1000:.0f} -> {dia1 * 1000:.0f} mm, band {2 * n} vertices")
    # The x-mirror (bind.py rules): the nearest-layer blend picked each side's
    # neighbour on its own, so the right twin takes the left's weights, sides swapped.
    m["vertices"] = [[v, *map(float, p)] for v, p in sorted(doc.pos.items())]
    for p in m["parts"]:
        if p["name"].startswith("hem_"):
            doc.parts[p["name"]] = set(p["vertices"])
    garments = sorted({o[0] for o in OPENINGS.values()})
    kit = sorted(set().union(*(set(doc.parts[g]) | {v for p in m["parts"] if p.get("parent") == g for v in p["vertices"]} for g in garments)))
    pairs, _ = twins(m, doc.pos, kit)
    for v, t in pairs:
        if t != v and (v in touched or t in touched):
            weights[t] = {swap(b): x_ for b, x_ in weights[v].items()}
    m["weights"] = [[v, sorted(w.items(), key=lambda kv: -kv[1])] for v, w in sorted(weights.items())]
    m["next_vertex"], m["next_face"] = new_v, new_f
    doc.save()
    print("\n".join(report))


def sight_lines(c, axis, loop_p):
    """Rays from points around an opening toward points across it."""
    helper = np.array([1.0, 0, 0]) if abs(axis[0]) < 0.9 else np.array([0, 1.0, 0])
    e1 = np.cross(axis, helper)
    e1 /= np.linalg.norm(e1)
    e2 = np.cross(axis, e1)
    eyes = []
    for d in VIEW_DIST:
        for tilt in VIEW_TILT:
            turns = 1 if tilt == 0 else VIEW_TURN
            for k in range(turns):
                phi = 2 * np.pi * k / turns
                t = np.radians(tilt)
                out = -axis * np.cos(t) + np.sin(t) * (np.cos(phi) * e1 + np.sin(phi) * e2)
                eyes.append(c + d * out)
    targets = [c]
    for s in (0.35, 0.7, 0.95):
        for p in loop_p[:: max(1, len(loop_p) // 16)]:
            targets.append(c + s * (p - c))
    o, d, eye = [], [], []
    for k, e in enumerate(eyes):
        for t in targets:
            v = t - e
            o.append(e)
            d.append(v / np.linalg.norm(v))
            eye.append(k)
    return np.array(eyes), np.array(o), np.array(d), np.array(eye)


# An eye is outside the figure when at least ESCAPE of these rays leave
# ESCAPE_REACH without meeting a drawn face (an eye inside the coat sees nothing).
ESCAPE_DIRS = np.array([d for d in ((1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1))] + [(x, y, z) for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)], float)
ESCAPE_DIRS /= np.linalg.norm(ESCAPE_DIRS, axis=1)[:, None]
ESCAPE = 4
ESCAPE_REACH = 1.0


def opening_hits(doc, nb):
    """Per opening: its garment, every hit of its sight lines as faces, and the escape-ray hits of its eyes."""
    out = {}
    for name, (garment, centre, _, _) in OPENINGS.items():
        loop, band = doc.rim(name, nb)
        c, axis, _ = frame(doc, garment, loop, nb, band)
        eyes, o, d, eye = sight_lines(c, axis, np.array([doc.pos[v] for v in loop]))
        fids = [f for f, cs in doc.faces.items() if np.linalg.norm(doc.pos[cs[0]] - c) < LOCAL]
        tri, owner = triangles(doc, fids)
        r, t, i = ray_hits(o, d, tri)
        far = [f for f, cs in doc.faces.items() if np.linalg.norm(doc.pos[cs[0]] - c) < ESCAPE_REACH + LOCAL]
        tri2, owner2 = triangles(doc, far)
        eo = np.repeat(eyes, len(ESCAPE_DIRS), axis=0)
        ed = np.tile(ESCAPE_DIRS, (len(eyes), 1))
        er, et, ei = ray_hits(eo, ed, tri2, chunk=24)
        keep = et < ESCAPE_REACH
        out[name] = (garment, r, owner[i], eye, er[keep] // len(ESCAPE_DIRS), er[keep], owner2[ei[keep]], len(eyes))
    return out


def seen_hidden(doc, hits, off):
    """Per opening whose garment is worn: the hidden faces its lines (from eyes outside the figure) meet first, and the line count."""
    hid, gone = doc.hidden(off)
    garment_slot = {p: s["name"] for s in doc.m["slots"] for p in (doc.slot_option(s).get("parts") or [])}
    out = {}
    for name, (garment, r, face, eye, e_eye, e_ray, e_face, n_eyes) in hits.items():
        if garment_slot.get(garment) in off:
            continue
        drawn = np.array([f not in gone and f not in hid for f in e_face], bool)
        blocked = np.unique(e_ray[drawn])
        blocked_per_eye = np.bincount(blocked // len(ESCAPE_DIRS), minlength=n_eyes)
        outside = (len(ESCAPE_DIRS) - blocked_per_eye) >= ESCAPE
        alive = np.array([f not in gone for f in face], bool)
        rr, ff = r[alive], face[alive]
        first = np.unique(rr, return_index=True)[1]
        firsts, rays = ff[first], rr[first]
        ok_eye = outside[eye[rays]]
        bad = [f for f, ok in zip(firsts, ok_eye) if ok and f in hid]
        out[name] = (set(bad), len(bad))
    return out


def outfit_slots(doc):
    """The slots a person can turn off: every slot but the one that wears the body."""
    return [s["name"] for s in doc.m["slots"] if "body" not in (doc.slot_option(s).get("parts") or [])]


def cover(args):
    doc = Doc(args.doc)
    m = doc.m
    nb = doc.neighbours()
    # 1. Cover regions, one garment and slot each (bind.py COVER).
    regions = cover_regions(m, doc.parts, doc.under, doc.pos)
    skel = {b["name"]: np.array(b["position"]) for b in json.load(open(args.skeleton))["bones"]}
    for side in "lr":
        crease = elbow_crease(skel, side, doc.pos, regions[f"arm_cover_{side}"])
        regions[f"arm_cover_{side}"] = sorted(set(regions[f"arm_cover_{side}"]) - crease)
    regions = {n: set(ids) for n, ids in regions.items() if ids}
    # The S2 regions are edited in place.
    for r in S2_SLOT:
        if r in doc.parts:
            regions[r] = set(doc.parts[r])
    region_slot = {n: COVER[n][2][0] for n in regions if n in COVER} | {r: s for r, s in S2_SLOT.items() if r in regions}
    garment_slot = {p: s["name"] for s in m["slots"] for p in (doc.slot_option(s).get("parts") or [])}
    # 1b. Seams: a face with corners in two regions of the same host is hidden
    # by neither (the waist between the coat's and the trousers' cover showed
    # skin through the armour). A region takes the ring of the other region
    # beside it when its own garment is over that ring within SEAM_REACH.
    normal = {}
    for c in doc.faces.values():
        p = [doc.pos[v] for v in c]
        n = sum(np.cross(p[k] - p[0], p[k + 1] - p[0]) for k in range(1, len(c) - 1))
        for v in c:
            normal[v] = normal.get(v, 0) + n
    seams = 0
    body_ids = doc.under("body")
    for a in [n for n in regions if n in COVER]:
        garment = COVER[a][1][0]
        ring = set()
        for b in regions:
            same_host = b in COVER and COVER[b][0] == COVER[a][0]
            both_skin = (regions[a] | regions[b]) <= body_ids
            if b == a or not (same_host or both_skin):
                continue
            ring |= {v for v in regions[b] - regions[a] if any(w in regions[a] for w in nb.get(v, ()))}
        ring = sorted(ring)
        if not ring:
            continue
        dirs = np.array([normal[v] / (np.linalg.norm(normal[v]) + 1e-30) for v in ring])
        reach = first_along(doc, [doc.pos[v] for v in ring], dirs, doc.part_faces(garment), SEAM_REACH)
        add = {v for v, t in zip(ring, reach) if np.isfinite(t)}
        regions[a] |= add
        seams += len(add)
    # 2. Depth: inside a limb opening, the slot's regions stay drawn for DEPTH x its diameter.
    kept = {}
    for name, (garment, centre, _, _) in OPENINGS.items():
        loop, band = doc.rim(name, nb)
        c, axis, dia = frame(doc, garment, loop, nb, band)
        if dia >= LIMB:
            continue
        slot = garment_slot[garment]
        count = 0
        for rname, ids in regions.items():
            if region_slot.get(rname) != slot:
                continue
            drop = set()
            for v in ids:
                q = doc.pos[v] - c
                s = q @ axis
                rad = np.linalg.norm(q - s * axis)
                if -0.01 <= s <= DEPTH * dia and rad < dia:
                    drop.add(v)
            ids -= drop
            count += len(drop)
        kept[name] = (round(dia * 1000), count)
    # 3. Sight lines: un-hide every hidden face a line meets first.
    write_regions(doc, regions)
    hits = opening_hits(doc, nb)
    slots = outfit_slots(doc)
    shown = 0
    body = doc.under("body")
    skin = {n for n, ids in regions.items() if ids <= body or n in S2_SLOT}
    for rounds in range(4 if args.sight != "none" else 0):
        changed = 0
        for off in [()] + [(s,) for s in slots] + PAIRS:
            # Only the regions this outfit hides: a slot that is off hides nothing,
            # so its regions keep their faces for the outfits that wear it.
            worn = {r for s in m["slots"] if s["name"] not in off for r in (doc.slot_option(s).get("hides") or [])}
            for name, (bad, _) in seen_hidden(doc, hits, set(off)).items():
                for f in bad:
                    corners = set(doc.faces[f])
                    for rname, ids in regions.items():
                        if rname not in worn or (args.sight == "skin" and rname not in skin):
                            continue
                        if corners <= ids:
                            ids -= corners
                            changed += 1
            if changed:
                write_regions(doc, regions)
        shown += changed
        if not changed:
            break
    doc.save()
    print("depth kept (opening: diameter mm, vertices): " + ", ".join(f"{k} {v[0]} {v[1]}" for k, v in kept.items()))
    print(f"seams: {seams} vertices joined a neighbour region; sight lines un-hid {shown} region faces")
    print("regions: " + ", ".join(f"{n} {len(v)}" for n, v in sorted(regions.items())))


def write_regions(doc, regions):
    m = doc.m
    names = set(COVER) | set(OLD_COVER)
    by_name = {p["name"]: p for p in m["parts"]}
    m["parts"] = [p for p in m["parts"] if p["name"] not in names or p["name"] in regions]
    for n, ids in regions.items():
        if n in by_name and n in {p["name"] for p in m["parts"]}:
            by_name[n]["vertices"] = sorted(ids)
        else:
            host = COVER[n][0][0]
            parent = host if host in ("trousers", "coat", "belt", "armour") else "body"
            m["parts"].append({"name": n, "parent": parent, "vertices": sorted(ids), "relation": {"kind": "unique"}, "color": None, "material": None})
    hides = {}
    for n in regions:
        if n in COVER:
            for s in COVER[n][2]:
                hides.setdefault(s, []).append(n)
    for slot in m["slots"]:
        opt = doc.slot_option(slot)
        keep = [h for h in (opt.get("hides") or []) if h not in names]
        new = keep + sorted(hides.get(slot["name"], []))
        if new or opt.get("hides"):
            opt["hides"] = new
    doc.refresh()


def check(args):
    doc = Doc(args.doc)
    nb = doc.neighbours()
    hits = opening_hits(doc, nb)
    slots = outfit_slots(doc)
    configs = [()] + [(s,) for s in slots] + PAIRS
    total, rows = 0, {}
    for off in configs:
        for name, (bad, lines) in seen_hidden(doc, hits, set(off)).items():
            if lines:
                rows.setdefault(name, []).append(("+".join(off) or "default", lines, len(bad)))
                total += lines
    lines_per = {n: len(np.unique(h[1])) for n, h in hits.items()}
    for name in OPENINGS:
        worst = rows.get(name, [])
        tag = "FAIL" if worst else "PASS"
        detail = "; ".join(f"{o} off: {k} lines, {b} faces" for o, k, b in worst[:4])
        print(f"{tag} {name}: {lines_per[name]} lines hit something{(' - ' + detail) if detail else ''}")
    if args.out:
        json.dump({n: [list(x) for x in v] for n, v in rows.items()}, open(args.out, "w"), indent=1)
    print(f"{'FAIL' if total else 'PASS'}: {total} sight lines meet a hidden face first ({len(configs)} outfits)")
    sys.exit(1 if total else 0)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    a = sub.add_parser("close")
    a.add_argument("doc")
    a = sub.add_parser("cover")
    a.add_argument("doc")
    a.add_argument("--skeleton", default="assets/rigs/humanoid.skeleton")
    a.add_argument("--sight", choices=["all", "skin", "none"], default="all", help="which regions the sight lines un-hide (default all)")
    a = sub.add_parser("check")
    a.add_argument("doc")
    a.add_argument("--out")
    args = ap.parse_args()
    {"close": close, "cover": cover, "check": check}[args.cmd](args)


if __name__ == "__main__":
    main()
