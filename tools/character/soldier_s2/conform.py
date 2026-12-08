"""Seat placed kit on its mount: each vertex of an item moves along the item's
outward axis so its back face lies on the mount surface at --gap, and the move
fades to nothing at the item's front face (a pouch pressed onto a curved
carrier gets a curved back; its front stays flat). Writes a mesh_do step list.

pouches.py first seats each item on a plane fitted to its mount; this step
then takes up the mount's curvature (the cummerbund round the side, the back
plate across the back), at most --limit metres a column. The item's depth axis
is its smallest principal axis, signed outward by the table below. Measure with layer_gaps.py --seat afterwards.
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
    "pouch_side_l": ("armour,coat,belt", [1, 0, 0]),
    "pouch_side_r": ("armour,coat,belt", [-1, 0, 0]),
    "pouch_dump": ("armour,belt,coat", [0, 0, -1]),
    "back": ("armour", [0, 0, -1]),
    "holster": ("trousers", [-1, 0, 0]),
}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON)")
    ap.add_argument("out", help="step list to write (JSON)")
    ap.add_argument("--gap", type=float, default=0.003, help="back face over the mount, metres (default 0.003)")
    ap.add_argument("--limit", type=float, default=0.04, help="largest move of a column, metres (default 0.04)")
    a = ap.parse_args()
    ids, pos, index, faces, parts = L.load(a.document)
    cmds = []
    for item, (mounts, axis) in ITEMS.items():
        if item not in parts:
            continue
        _, ivs0 = L.part_faces(index, faces, parts, item)
        ip = pos[sorted(ivs0)]
        _, _, vt = np.linalg.svd(ip - ip.mean(axis=0))
        n = vt[2] if vt[2] @ np.asarray(axis, float) > 0 else -vt[2]
        mount_cs = []
        for mname in mounts.split(","):
            mount_cs += L.part_faces(index, faces, parts, mname)[0]
        mt = pos[L.tris(mount_cs)]
        _, ivs = L.part_faces(index, faces, parts, item)
        iv = np.array(sorted(ivs))
        u = pos[iv] @ n
        back, front = u.min(), u.max()
        depth = max(front - back, 1e-6)
        # the mount under each vertex, looking back along the axis from in front of the item
        origins = pos[iv] + n[None] * (front - u + 0.05)[:, None]
        hit, _ = L.ray_hits(origins, np.repeat(-n[None], len(iv), 0), mt, 0.4)
        surf = origins @ n - hit  # mount surface coordinate along the axis
        ok = np.isfinite(surf)
        if not ok.any():
            print(f"{item}: no mount under it")
            continue
        surf = np.where(ok, surf, np.nanmedian(surf[ok]))
        shift = np.clip((surf + a.gap) - back, -a.limit, a.limit)  # where the back face should go, per column
        f = (u - back) / depth
        move = shift * (1.0 - f)
        moved = 0
        for k, vid in enumerate(iv):
            if abs(move[k]) > 1e-6:
                cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[vid])]})
                cmds.append({"command": "select_move", "delta": [round(float(x), 7) for x in n * move[k]]})
                moved += 1
        print(f"{item}: {moved} vertices, back face shift {np.min(shift) * 1000:.1f} to {np.max(shift) * 1000:.1f} mm, {int((~ok).sum())} without a mount")
    json.dump(cmds, open(a.out, "w"))


if __name__ == "__main__":
    main()
