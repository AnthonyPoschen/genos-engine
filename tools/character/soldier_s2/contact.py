"""The contact gate: does each mounted item sit on its mount?

For each row of ITEMS, the item's mounting face is the set of its vertices
whose normal looks at the mount (a ray along the normal meets the mount within
--reach before it meets the item itself) and lies within 40 degrees of their
mean normal (a side that sees the mount round a curve is not the back).
A vertex in that cone with no mount under it overhangs the mount: its gap
counts as --reach, so an item hanging past the helmet rim fails. A strap row
(`strap_*`) takes every face that looks at the mount (a strap wraps its
webbing, so its faces look several ways) and a floor of 0.2 mm. On a thick item (deeper than 15 mm)
only the back of the item counts: the facing vertices within 35 % of the
item's depth of its back along its depth axis. A lid's inner face that looks
past the item's side at the mount is not part of the mounting face.

For each mounting-face vertex the gap is the distance to the nearest point of
the mount, negative when the vertex is behind the mount surface. The row
reports the share of the mounting face within --contact of the mount, the
largest gap and the smallest. A row passes when the share is at least
--share, the largest gap at most --max and the smallest gap at least --floor.

Rows with a rule judge only part of an item's mounting face (the temple
arm's last 3 cm over and behind the ear; the chin strap below the helmet
shell, not its ends inside it nor where it tents over an eyewear arm). A `wrap` row (the chin strap's buckles and cup;
the nose pads, less the nose piece's edge along the lens) takes every face that looks at the mount, as a strap row. A hanging
strap (`hanging`, the holster's drop and leg strap) is judged where it is
attached: on the belt, at the holster's top and round the thigh; the span
between may hang clear of the coat hem, as a real strap does.

Exit code 1 when a row fails. `--json OUT` writes the numbers. `--fix OUT`
writes a step list that moves each stray mounting-face vertex onto the mount
at --seat (run it with mesh_do, then judge again).
"""
import argparse
import json
import os
import sys

import numpy as np
from scipy.spatial import cKDTree

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import layer_gaps as L  # noqa: E402
from helmet import rim_height  # noqa: E402

# item, mounts (comma list), optional vertex rule
ITEMS = [
    ("pouch_front_l", "armour", None),
    ("pouch_front_c", "armour", None),
    ("pouch_front_r", "armour", None),
    ("pouch_admin", "armour", None),
    ("pouch_side_l", "armour", None),
    ("pouch_side_r", "armour", None),
    ("pouch_dump", "armour,belt,coat", None),
    ("back", "armour", None),
    ("holster", "trousers", None),
    # a hanging strap: attached at both ends (on the belt; at the holster's top) and
    # the leg strap round the thigh, each within 2 mm; the span over the coat hem may hang
    ("strap_holster", "belt,coat,trousers,holster", "hanging"),
    ("side_panel_l", "armour", None),
    ("side_panel_r", "armour", None),
    # the carrier's own shell at the sides (the cummerbund) wraps the ribs:
    # its inner face 8 to 12 mm over the coat (SPEC "Layer order": minimum 8, target 10 to 12)
    ("armour", "coat", "own_sides", (0.008, 0.012)),
    ("nvg_shroud", "helmet_shell", None),
    ("rail_l", "helmet_shell", None),
    ("rail_r", "helmet_shell", None),
    ("counterweight", "helmet_shell", None),
    # the glasses rest on the nose pads; the lens stands off the face
    ("nose_pads", "body", "pads"),
    ("temple_l", "body,hair", "ear_l"),
    ("temple_r", "body,hair", "ear_r"),
    # the four-point chin strap on the skin or hair, below the shell (its ends
    # run up inside the shell); the buckles and the chin cup on the skin
    ("chin_strap", "body,hair", "below_shell"),
    ("chin_buckle", "body", "wrap"),
    ("chin_cup", "body", "wrap"),
]


def closest_dist(points, tri_pts, reach, where=None):
    """Distance from each point to the nearest triangle (inf past reach), and the
    sign: negative when the point is behind the triangle's face. With `where`
    (an array like points), the nearest point on the triangles goes into it."""
    a, b, c = tri_pts[:, 0], tri_pts[:, 1], tri_pts[:, 2]
    tn = np.cross(b - a, c - a)
    tn /= np.maximum(np.linalg.norm(tn, axis=1), 1e-18)[:, None]
    centre = tri_pts.mean(axis=1)
    size = np.max(np.linalg.norm(tri_pts - centre[:, None, :], axis=2))
    kd = cKDTree(centre)
    out = np.full(len(points), np.inf)
    for k, js in enumerate(kd.query_ball_point(points, reach + size)):
        if not js:
            continue
        js = np.array(js)
        q = _closest_on_tris(points[k], a[js], b[js], c[js])
        d = np.linalg.norm(q - points[k], axis=1)
        j = int(np.argmin(d))
        if d[j] <= reach:
            s = np.sign((points[k] - q[j]) @ tn[js[j]])
            out[k] = d[j] * (s if s != 0 else 1.0)
            if where is not None:
                where[k] = q[j]
    return out


def _closest_on_tris(p, a, b, c):
    """Closest point to p on each triangle (Ericson, Real-Time Collision Detection 5.1.5)."""
    ab, ac, ap = b - a, c - a, p - a
    d1, d2 = np.einsum("ij,ij->i", ab, ap), np.einsum("ij,ij->i", ac, ap)
    bp = p - b
    d3, d4 = np.einsum("ij,ij->i", ab, bp), np.einsum("ij,ij->i", ac, bp)
    cp = p - c
    d5, d6 = np.einsum("ij,ij->i", ab, cp), np.einsum("ij,ij->i", ac, cp)
    va = d3 * d6 - d5 * d4
    vb = d5 * d2 - d1 * d6
    vc = d1 * d4 - d3 * d2
    denom = np.where(np.abs(va + vb + vc) > 1e-30, va + vb + vc, 1e-30)
    v = vb / denom
    w = vc / denom
    out = a + ab * v[:, None] + ac * w[:, None]
    # edges and corners
    with np.errstate(divide="ignore", invalid="ignore"):
        m = (vc <= 0) & (d1 >= 0) & (d3 <= 0)
        t = np.where(m, d1 / (d1 - d3), 0)
        out = np.where(m[:, None], a + ab * t[:, None], out)
        m2 = (vb <= 0) & (d2 >= 0) & (d6 <= 0)
        t = np.where(m2, d2 / (d2 - d6), 0)
        out = np.where(m2[:, None], a + ac * t[:, None], out)
        m3 = (va <= 0) & ((d4 - d3) >= 0) & ((d5 - d6) >= 0)
        t = np.where(m3, (d4 - d3) / ((d4 - d3) + (d5 - d6)), 0)
        out = np.where(m3[:, None], b + (c - b) * t[:, None], out)
    out = np.where(((d1 <= 0) & (d2 <= 0))[:, None], a, out)
    out = np.where(((d3 >= 0) & (d4 <= d3))[:, None], b, out)
    out = np.where(((d6 >= 0) & (d5 <= d6))[:, None], c, out)
    return out


def parent_of(parts, item):
    return parts[item].get("parent") or item


def select_rule(rule, pos, sel, own=None):
    p = pos[sel]
    if rule == "own_sides":
        # the part's own vertices (not its children) on the sides of the torso
        return np.isin(sel, own) & (np.abs(p[:, 0]) > 0.15) & (p[:, 1] > 1.06)
    if rule in ("hanging", "below_shell", "wrap", "pads"):
        return np.ones(len(sel), bool)  # hanging and below_shell are narrowed in judge(), which knows the parts
    if rule in ("ear_l", "ear_r"):
        # the arm's last 3 cm: it lies over the ear root and behind the ear
        z0 = p[:, 2].min()
        return p[:, 2] < z0 + 0.030
    raise SystemExit(f"unknown rule {rule}")


def judge(doc, item, mounts, rule, a):
    ids, pos, index, faces, parts = doc
    if item not in parts:
        return {"item": item, "missing": True}
    mount_cs = []
    mounts = mounts + "," + ",".join(n for n in parts if n.startswith("molle_"))  # every webbing row is a mount
    for m in mounts.split(","):
        if m in parts:
            mount_cs += L.part_faces(index, faces, parts, m)[0]
    out_cs, out_vs = L.part_faces(index, faces, parts, item)
    if not item.startswith("strap_"):
        # an item's straps are rows of their own
        sv = set()
        for nme, p in parts.items():
            if nme.startswith(("strap_", "molle_")) and p.get("parent") == item:
                sv |= {index[v] for v in L.tree(parts, nme)}
        out_cs = [c for c in out_cs if not all(v in sv for v in c)]
        out_vs = out_vs - sv
    mount_cs = [c for c in mount_cs if not all(v in out_vs for v in c)]  # a strap is a child of its item
    mt = pos[L.tris(mount_cs)]
    sel, n = L.vertex_normals(pos, out_cs, out_vs)
    if True:
        hit, tn = L.facing_hits(pos[sel], n, mt, a.reach)
        own, _ = L.ray_hits(pos[sel] + n * 1e-4, n, pos[L.tris(out_cs)], a.reach)
        face = np.isfinite(hit) & ~(own + 1e-4 < hit)
        # winding of solidified kit is not reliable: try the other side too
        hit2, _ = L.facing_hits(pos[sel], -n, mt, a.reach)
        own2, _ = L.ray_hits(pos[sel] - n * 1e-4, -n, pos[L.tris(out_cs)], a.reach)
        face2 = np.isfinite(hit2) & ~(own2 + 1e-4 < hit2)
        if face2.sum() > face.sum():
            face, n, hit = face2, -n, hit2
        # the mounting face looks one way: the facing vertices within 40 degrees
        # of their mean normal (an edge that sees the mount round a curve is a side)
        # A back vertex with no mount under it (a shroud past the helmet rim)
        # is in the set too: it overhangs, and its gap counts as --reach.
        strap = item.startswith("strap_")
        if rule:
            own = None
            if rule == "own_sides":
                kids = set()
                for nme, pp in parts.items():
                    if pp.get("parent") == item:
                        kids |= {index[v] for v in L.tree(parts, nme)}
                own = np.array(sorted({index[v] for v in parts[item]["vertices"]} - kids))
            face &= select_rule(rule, pos, sel, own)
            if rule == "hanging":
                # the ends (within 6 mm of the belt or the holster) and the leg
                # strap (3 cm and more under the holster's top)
                own_item = {index[v] for v in set(parts[parent_of(parts, item)]["vertices"]) - set(parts[item]["vertices"])}
                hv = pos[sorted(own_item)]  # the holster without its straps
                cs = L.part_faces(index, faces, parts, "belt")[0] + [c for c in faces.values() if all(v in own_item for v in c)]
                near = np.abs(closest_dist(pos[sel], pos[L.tris(cs)], 0.006)) < 0.006
                low = pos[sel][:, 1] < hv[:, 1].max() - 0.03  # the leg strap
                face &= near | low
                # a face that looks across a gap at a mount 10 mm or more away
                # (the leg strap's outer face at the crotch, at the other thigh) is not its back
                face &= np.where(np.isfinite(hit), hit, np.inf) < 0.010
                # the strap's run inside the holster (where it is sewn in) is hidden
                hcs = [c for c in faces.values() if all(v in own_item for v in c)]
                face &= ~(closest_dist(pos[sel], pos[L.tris(hcs)], 0.006) < 0)
            if rule == "pads" and "eyewear_lens" in parts:
                # the pads, not the nose piece's edge along the lens
                lt = pos[L.tris(L.part_faces(index, faces, parts, "eyewear_lens")[0])]
                face &= ~(np.abs(closest_dist(pos[sel], lt, 0.004)) < 0.004)
            if rule == "below_shell":
                # the strap's ends run up inside the shell from 10 mm under the rim
                p = pos[sel]
                rim = np.array([rim_height(np.array([v[0], 0.0, v[2] - 0.060])) for v in p])
                face &= p[:, 1] < rim - 0.010
                # where it crosses an eyewear arm the strap lies on the arm and
                # tents over it: within 6 mm of the arm it is not judged on the skin
                arms = [m for m in ("temple_l", "temple_r") if m in parts]
                if arms:
                    at = pos[L.tris(sum((L.part_faces(index, faces, parts, m)[0] for m in arms), []))]
                    face &= ~(np.abs(closest_dist(p, at, 0.006)) < 0.006)
        elif strap:
            pass  # a strap wraps its webbing: every face that looks at the mount
        elif face.any():
            mn = n[face].sum(axis=0)
            mn /= np.linalg.norm(mn)
            hit_own = (own + 1e-4 < np.where(np.isfinite(hit), hit, np.inf)) & np.isfinite(own)
            face = (n @ mn > np.cos(np.radians(40))) & ~hit_own
        ip = pos[sel]
        _, _, vt = np.linalg.svd(ip - ip.mean(axis=0))
        ax = vt[2]
        if face.any() and (n[face].mean(axis=0) @ ax) < 0:
            ax = -ax  # ax points from the item toward the mount
        u = ip @ ax
        depth = u.max() - u.min()
        if depth > 0.015 and not rule and not strap:
            face &= u >= u.max() - 0.35 * depth
    if not face.any():
        return {"item": item, "mount": mounts, "facing": 0, "pass": False}
    near_q = np.array(pos[sel[face]], float)
    g = closest_dist(pos[sel[face]], mt, a.reach, near_q)
    # the way to the mount: toward the nearest point on it (at a rim curl the
    # normal looked past the mount and a fix moved the vertex away from it)
    to_m = near_q - pos[sel[face]]
    ln = np.linalg.norm(to_m, axis=1)
    to_m = np.where((ln > 1e-6)[:, None] & (g > 0)[:, None], to_m / np.maximum(ln, 1e-9)[:, None], n[face])
    g = np.where(np.isfinite(g), g, a.reach)
    if a.fix is not None and a.window is None:
        # move each mounting-face vertex outside [--fix_lo, --contact] along its
        # normal to --seat over the mount (normal points at the mount)
        bad = np.isfinite(g) & ((g < a.fix_lo) | (g > a.contact)) & (g < a.reach)
        for k in np.nonzero(bad)[0]:
            delta = to_m[k] * (g[k] - a.seat)
            a.fix.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[sel[face][k]])]})
            a.fix.append({"command": "select_move", "delta": [round(float(x), 7) for x in delta]})
    elif a.fix is not None:
        # a layer with its own clearance (the cummerbund): the inner face into
        # the middle of the window, and the same move faded over --falloff to
        # the item's other vertices (its outer face), so the shell keeps its thickness
        lo, hi = a.window
        mid = 0.5 * (lo + hi)
        bad = np.isfinite(g) & ((g < lo) | (g > hi)) & (g < a.reach)
        moves = {}
        allv = np.array(sorted(out_vs))
        from scipy.spatial import cKDTree as _T
        kd = _T(pos[allv])
        for k in np.nonzero(bad)[0]:
            vk = sel[face][k]
            delta = to_m[k] * (g[k] - mid)
            for j in kd.query_ball_point(pos[vk], a.falloff):
                w = 0.5 * (1 + np.cos(np.pi * np.linalg.norm(pos[allv[j]] - pos[vk]) / a.falloff))
                cand = delta * w
                old = moves.get(int(allv[j]))
                if old is None or np.dot(cand, cand) > np.dot(old, old):
                    moves[int(allv[j])] = cand
        for vi, d in moves.items():
            a.fix.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[vi])]})
            a.fix.append({"command": "select_move", "delta": [round(float(x), 7) for x in d]})
    floor = min(a.floor, 0.0002) if item.startswith("strap_") else a.floor  # a strap lies tight on what it wraps
    lo, hi = (floor, a.contact) if a.window is None else a.window
    share = float(np.mean((g <= hi) & (g >= lo - 1e-9)))
    row = {"item": item, "mount": mounts, "facing": int(face.sum()), "share": round(share, 3),
           "min_mm": round(float(g.min()) * 1000, 2), "median_mm": round(float(np.median(g)) * 1000, 2),
           "max_mm": round(float(g.max()) * 1000, 2)}
    lo_, hi_ = (floor, a.contact) if a.window is None else a.window
    off = list(np.argsort(-np.maximum(g - hi_, lo_ - g))[:max(3, a.worst)]) + [int(np.argmin(g))]
    row["worst"] = [[round(float(x), 3) for x in pos[sel[face]][k]] + [round(float(g[k]) * 1000, 1)] for k in off]
    if a.window is None:
        row["pass"] = bool(share >= a.share and g.max() <= a.max and g.min() >= floor)
    else:  # a layer with its own clearance: the window, 1 mm under it and 2 mm over it at worst
        row["pass"] = bool(share >= a.share and g.max() <= hi + 0.002 and g.min() >= lo - 0.001)
    return row


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON)")
    ap.add_argument("--only", help="judge only these items (comma list)")
    ap.add_argument("--contact", type=float, default=0.002, help="a vertex is in contact within this gap, metres (default 0.002)")
    ap.add_argument("--share", type=float, default=0.90, help="smallest share of the mounting face in contact (default 0.90)")
    ap.add_argument("--max", type=float, default=0.004, help="largest allowed gap, metres (default 0.004)")
    ap.add_argument("--floor", type=float, default=0.0005, help="smallest allowed gap, metres; under it the item cuts its mount (default 0.0005)")
    ap.add_argument("--reach", type=float, default=0.06, help="how far a mounting face looks for its mount, metres (default 0.06)")
    ap.add_argument("--worst", type=int, nargs="?", const=3, default=0, help="under each failing row, print its N (default 3) vertices furthest outside the band (x, y, z, gap mm)")
    ap.add_argument("--json", metavar="OUT", help="write the rows as JSON")
    ap.add_argument("--fix", metavar="OUT", dest="fix_out", help="write a mesh_do step list that moves each mounting-face vertex outside [--fix-lo, --contact] to --seat over its mount, along its normal")
    ap.add_argument("--fix-lo", type=float, default=0.001, dest="fix_lo", help="lower edge of the band --fix leaves alone, metres (default 0.001)")
    ap.add_argument("--seat", type=float, default=0.0015, help="gap --fix moves a vertex to, metres (default 0.0015)")
    ap.add_argument("--falloff", type=float, default=0.015, help="for a windowed row (the cummerbund), --fix carries each move to the item's vertices within this radius, metres (default 0.015)")
    a = ap.parse_args()
    a.fix = [] if a.fix_out else None
    doc = L.load(a.document)
    only = set(a.only.split(",")) if a.only else None
    rows = []
    for row in ITEMS:
        item, mounts, rule = row[:3]
        a.window = row[3] if len(row) > 3 else None
        if only and item not in only:
            continue
        r = judge(doc, item, mounts, rule, a)
        rows.append(r)
        if r.get("missing"):
            print(f"{item:15s} missing")
            continue
        if not r.get("facing"):
            print(f"{item:15s} FAIL  no face looks at {mounts}")
            continue
        print(f"{item:15s} {'ok  ' if r['pass'] else 'FAIL'}  in contact {r['share'] * 100:5.1f} %  gap min {r['min_mm']:6.1f}  "
              f"median {r['median_mm']:5.1f}  max {r['max_mm']:5.1f} mm  ({r['facing']} vertices)")
        if a.worst and not r["pass"]:
            print("    worst (x, y, z, gap mm):", r["worst"])
    if a.json:
        json.dump(rows, open(a.json, "w"), indent=1)
    if a.fix_out:
        json.dump(a.fix, open(a.fix_out, "w"))
        print(f"fix: {len(a.fix) // 2} vertices moved")
    judged = [r for r in rows if not r.get("missing")]
    bad = [r for r in judged if not r["pass"]]
    print(f"contact: {len(judged) - len(bad)} of {len(judged)} items pass")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
