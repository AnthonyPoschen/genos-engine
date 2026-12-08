"""Seat placed kit on its mount: each vertex of an item moves along the item's
outward axis so its back face lies on the mount surface at --gap (the back
--flat share of the depth, the rounded back rim, lies on the mount too), and
the rest of the item keeps its depth above that: a soft pouch pressed onto a
curved carrier follows it. Run it once on the item as placed. Writes a mesh_do step list.

pouches.py first seats each item on a plane fitted to its mount; this step
then takes up the mount's curvature (the cummerbund round the side, the back
plate across the back), at most --limit metres a column. The item's depth axis
is its smallest principal axis, signed outward by the table below. Judge with contact.py afterwards.
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import layer_gaps as L  # noqa: E402

ITEMS = {
    "pouch_front_l": ("armour", [0, 0, 1]),
    "pouch_front_c": ("armour", [0, 0, 1]),
    "pouch_front_r": ("armour", [0, 0, 1]),
    "pouch_admin": ("armour", [0, 0, 1]),
    "pouch_side_l": ("armour", [1, 0, 0]),
    "pouch_side_r": ("armour", [-1, 0, 0]),
    "pouch_dump": ("armour,belt,coat", [0, 0, -1]),
    "back": ("armour", [0, 0, -1]),
    "holster": ("trousers", [-1, 0, 0]),
}


def own_extras(parts, index, item):
    """Vertices of an item's webbing row and straps (children named molle_*, strap_*)."""
    out = set()
    for n, p in parts.items():
        if p.get("parent") == item and n.startswith(("molle_", "strap_")):
            out |= {index[v] for v in L.tree(parts, n)}
    return out


def refine(faces, pos, iv, u, back, depth, n, front, mt, surf, a, item):
    """select + select_subdivide for each back face of the item that spans a step."""
    k_of = {int(v): k for k, v in enumerate(iv)}
    back_f = [(fid, c) for fid, c in faces.items()
              if all(v in k_of for v in c) and all(u[k_of[v]] - back < a.flat * depth for v in c)]
    pick = []
    for fid, c in back_f:
        corner = np.array([surf[k_of[v]] for v in c])
        pts = pos[c]
        samples = [pts.mean(axis=0)] + [(pts[i] + pts[(i + 1) % len(c)]) / 2 for i in range(len(c))]
        o = np.array(samples) + n[None] * (front - np.array(samples) @ n + 0.003)[:, None]
        hit, _ = L.ray_hits(o, np.repeat(-n[None], len(o), 0), mt, 0.4)
        h = o @ n - hit
        if not np.isfinite(h).all():
            continue
        if np.max(np.abs(h - corner.mean())) > a.step:  # a step, not the carrier's curve
            pick.append(int(fid))
    print(f"{item}: {len(pick)} of {len(back_f)} back faces cross a step")
    if not pick:
        return []
    return [{"command": "select", "mode": "face", "by": "ids", "faces": pick}, {"command": "select_subdivide"}]


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON)")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--gap", type=float, default=0.003, help="back face over the mount, metres (default 0.003)")
    ap.add_argument("--flat", type=float, default=0.2, help="share of the depth, from the back, laid flat on the mount (default 0.2)")
    ap.add_argument("--limit", type=float, default=0.04, help="largest move of a column, metres (default 0.04)")
    ap.add_argument("--refine", action="store_true", help="instead: subdivide each back face that crosses a step in its mount (the mount under its middle or edge midpoints is more than --step off its corners' mean), so the seat can follow the step")
    ap.add_argument("--step", type=float, default=0.0025, help="mount height off a back face's corner mean that asks for a loop, metres (default 0.0025; under 2 mm the thigh's and the carrier's curve read as steps and the budget doubled)")
    a = ap.parse_args()
    ids, pos, index, faces, parts = L.load(a.document)
    cmds = []
    for item, (mounts, axis) in ITEMS.items():
        if item not in parts:
            continue
        _, ivs0 = L.part_faces(index, faces, parts, item)
        ivs0 = ivs0 - own_extras(parts, index, item)
        ip = pos[sorted(ivs0)]
        _, _, vt = np.linalg.svd(ip - ip.mean(axis=0))
        n = vt[2] if vt[2] @ np.asarray(axis, float) > 0 else -vt[2]
        mount_cs = []
        for mname in parts:  # every webbing row is a mount
            if mname.startswith("molle_"):
                mount_cs += L.part_faces(index, faces, parts, mname)[0]
        for mname in mounts.split(","):
            mount_cs += L.part_faces(index, faces, parts, mname)[0]
        mt = pos[L.tris(mount_cs)]
        _, ivs = L.part_faces(index, faces, parts, item)
        ivs = ivs - own_extras(parts, index, item)  # the webbing row and the straps stay put
        iv = np.array(sorted(ivs))
        u = pos[iv] @ n
        back, front = u.min(), u.max()
        depth = max(front - back, 1e-6)
        # the mount under each vertex, looking back along the axis from in front of the item
        origins = pos[iv] + n[None] * (front - u + 0.003)[:, None]  # just in front: a ray from further out meets the arm
        hit, _ = L.ray_hits(origins, np.repeat(-n[None], len(iv), 0), mt, 0.4)
        surf = origins @ n - hit  # mount surface coordinate along the axis
        ok = np.isfinite(surf)
        if not ok.any():
            print(f"{item}: no mount under it")
            continue
        surf = np.where(ok, surf, np.nanmedian(surf[ok]))
        if a.refine:
            cmds += refine(faces, pos, iv, u, back, depth, n, front, mt, surf, a, item)
            continue
        # each column's back face goes onto the mount at --gap. The back
        # --flat share of the depth (the rounded rim of the back) lies on the
        # mount too, so the back is flat on the carrier, not a cushion edge;
        # the rest of the item keeps its depth above that.
        target = np.clip(surf + a.gap, back - a.limit, back + a.limit)
        z = u - back
        zf = a.flat * depth
        z2 = np.where(z < zf, 0.0, (z - zf) / (1.0 - a.flat))
        move = target + z2 - u
        moved = 0
        for k, vid in enumerate(iv):
            if abs(move[k]) > 1e-6:
                cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[vid])]})
                cmds.append({"command": "select_move", "delta": [round(float(x), 7) for x in n * move[k]]})
                moved += 1
        print(f"{item}: {moved} vertices, back face shift {np.min(target - back) * 1000:.1f} to {np.max(target - back) * 1000:.1f} mm, {int((~ok).sum())} without a mount")
    json.dump(cmds, open(a.out, "w"))


if __name__ == "__main__":
    main()
