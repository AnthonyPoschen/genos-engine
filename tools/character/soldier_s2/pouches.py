"""Soldier v2 S2: the pouch, hydration carrier and holster low cages, each its
own document, and the step list that places them on the dressed document.

Each document is a rounded box (a superellipsoid of n x n quads a face) with
its origin at the middle of its back face and its depth along +z; a pouch with
a lid gets a flap. Placement: the sockets of SPEC "Sockets" are measured on the
armour (the back face sits --gap over the armour where the box covers it),
written with set_socket (document frame; S3b binds bones), then each document
is imported at its socket and turned to face out.
"""
import argparse
import json
import os
import sys

import numpy as np

sys.path.insert(0, os.path.dirname(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
import docgen  # noqa: E402
import layer_gaps as L  # noqa: E402

# name: (width x, height y, depth z, n, material, flap)
KINDS = {
    "rifle_mag_pouch": (0.080, 0.125, 0.048, 10, "ocp_cordura", True),
    "ifak": (0.120, 0.130, 0.050, 9, "ocp_cordura", True),
    "radio_pouch": (0.075, 0.150, 0.050, 9, "coyote_cordura", True),
    "admin_pouch": (0.200, 0.085, 0.028, 8, "ocp_cordura", False),
    "dump_pouch": (0.160, 0.080, 0.030, 8, "ocp_cordura", False),
    "hydration_carrier": (0.220, 0.260, 0.050, 12, "ocp_cordura", False),
    "drop_holster": (0.110, 0.210, 0.055, 8, "coyote_cordura", False),
}


def rounded_box(size, n, power=8.0):
    d, faces = docgen.quad_sphere(n)
    cube = d / np.max(np.abs(d), axis=1)[:, None]
    norm = np.sum(np.abs(cube) ** power, axis=1) ** (1.0 / power)
    p = cube / norm[:, None] * (np.asarray(size) / 2.0)
    return p, faces


def pouch_doc(kind, path):
    w, h, dz, n, material, flap = KINDS[kind]
    p, f = rounded_box([w, h, dz], n)
    p[:, 2] += dz / 2.0  # back face on z = 0
    if kind == "hydration_carrier":
        # a filled bladder: the front domes, full at the middle, thin at the rim
        u = np.clip(2 * np.abs(p[:, 0]) / w, 0, 1)
        v = np.clip(2 * np.abs(p[:, 1]) / h, 0, 1)
        dome = (1 - u ** 2.5) * (1 - v ** 3)
        front = p[:, 2] > 0.35 * dz
        p[front, 2] = 0.35 * dz + (p[front, 2] - 0.35 * dz) * (0.35 + 0.95 * dome[front])
    # no parts inside: one type document is imported once a slot, and the
    # import names its root part for the slot (two imports of one child name clash)
    doc = docgen.Doc(kind)
    doc.add(None, p, f)
    count = len(f)
    if flap:
        # the lid: a 5 mm slab over the top and one down the front, sunk 0.5 mm into the pouch (a lid lies on it; a gap read as a floating plate)
        t = 0.005
        for centre, size in (([0.0, h / 2 + t / 2 - 0.0005, dz / 2], [w * 0.97, t, dz * 0.97]),
                             ([0.0, h / 2 - h * 0.17, dz + t / 2 - 0.0005], [w * 0.97, h * 0.36, t])):
            bp, bf = rounded_box(size, 3, power=6.0)
            doc.add(None, bp + np.asarray(centre), bf)
            count += len(bf)
    doc.write(path)
    return count


def surface_z(tri_pts, x, y, origin_z=0.6, direction=-1.0):
    o = np.array([[x, y, origin_z]])
    d = np.array([[0.0, 0.0, direction]])
    fwd, _ = L.ray_hits(o, d, tri_pts, 1.2)
    return origin_z + direction * fwd[0]


def surface_x(tri_pts, y, z, side):
    o = np.array([[side * 0.6, y, z]])
    d = np.array([[-side, 0.0, 0.0]])
    fwd, _ = L.ray_hits(o, d, tri_pts, 1.2)
    return side * (0.6 - fwd[0])


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="dressed document (JSON) with the armour")
    ap.add_argument("kitdir", help="folder for the pouch documents (JSON)")
    ap.add_argument("out", help="placement step list to write (JSON)")
    ap.add_argument("--gap", type=float, default=0.002, help="back face over the armour, metres (default 0.002)")
    a = ap.parse_args()

    ids, pos, index, faces, parts = L.load(a.document)
    armour_t = pos[L.tris(L.part_faces(index, faces, parts, "armour")[0])]
    thigh_t = pos[L.tris(L.part_faces(index, faces, parts, "trousers")[0])]
    counts = {}
    for kind in KINDS:
        counts[kind] = pouch_doc(kind, os.path.join(a.kitdir, kind + ".json"))

    belt_t = pos[L.tris(L.part_faces(index, faces, parts, "belt")[0] + L.part_faces(index, faces, parts, "coat")[0]
                        + L.part_faces(index, faces, parts, "armour")[0])]

    def seat_on(mt, centre, n, u, kind):
        """Fit a plane to the mount under the item's footprint; the item's back
        lies on that plane, `gap` off the highest mount point under it."""
        w, h = KINDS[kind][0], KINDS[kind][1]
        n, u = np.asarray(n, float), np.asarray(u, float)
        v = np.cross(n, u)
        origins = np.array([centre + u * sx * w / 2 + v * sy * h / 2 + n * 0.4
                            for sx in np.linspace(-1, 1, 9) for sy in np.linspace(-1, 1, 9)])
        hit, _ = L.ray_hits(origins, np.repeat(-n[None], len(origins), 0), mt, 0.8)
        ok = np.isfinite(hit)
        ok &= np.abs(hit - np.median(hit[ok])) < 0.06  # a ray through a gap in the mount hits the far side
        pts = origins[ok] - n[None] * hit[ok][:, None]
        cen = pts.mean(axis=0)
        _, _, vt = np.linalg.svd(pts - cen)
        m = vt[2] if vt[2] @ n > 0 else -vt[2]
        if m @ n < np.cos(np.radians(30)):
            m = n  # a mount that turns more than 30 degrees under the item: keep the axis
        off = float(np.max((pts - cen) @ m)) + a.gap
        sock = cen + m * off
        ax = np.cross(n, m)
        deg = float(np.degrees(np.arcsin(min(np.linalg.norm(ax), 1.0))))
        ax = ax / np.linalg.norm(ax) if deg > 0.05 else None
        return sock, ax, deg

    # (slot / socket, kind, mount, centre, outward axis, width axis, turn about y in
    # degrees). Each pouch sits whole on one mount (the plate pocket, a side panel,
    # the belt), tilted to it: a flat-backed pouch over the plate pocket's edge, or
    # square to a sloping plate, stood 2 to 6 cm off it.
    hy, hz = 0.784, 0.030  # holster: top at 0.895, under the coat hem (SPEC: 0.08 m under the belt)
    spec = []
    for name, xc in (("pouch_front_l", 0.080), ("pouch_front_c", 0.0), ("pouch_front_r", -0.080)):
        spec.append((name, "rifle_mag_pouch", armour_t, [xc, 1.195, 0.2], [0, 0, 1], [1, 0, 0], 0))
    spec.append(("pouch_admin", "admin_pouch", armour_t, [0.0, 1.310, 0.2], [0, 0, 1], [1, 0, 0], 0))
    spec.append(("pouch_side_l", "ifak", armour_t, [0.2, 1.150, 0.020], [1, 0, 0], [0, 0, -1], 90))
    spec.append(("pouch_side_r", "radio_pouch", armour_t, [-0.2, 1.150, 0.020], [-1, 0, 0], [0, 0, 1], -90))
    spec.append(("pouch_dump", "dump_pouch", belt_t, [0.090, 1.024, -0.1], [0, 0, -1], [-1, 0, 0], 180))  # inside the belt's height: across its lower edge the edge cut the pouch
    spec.append(("back", "hydration_carrier", armour_t, [0.0, 1.250, -0.1], [0, 0, -1], [-1, 0, 0], 180))
    spec.append(("holster", "drop_holster", thigh_t, [-0.15, hy, hz], [-1, 0, 0], [0, 0, 1], -90))

    cmds = []
    for name, kind, mt, centre, n, u, deg in spec:
        sock, ax, tilt = seat_on(mt, np.asarray(centre, float), n, u, kind)
        at = [round(float(x), 5) for x in sock]
        cmds.append({"command": "set_socket", "name": name, "position": at})
        cmds.append({"command": "import_document", "path": os.path.join(a.kitdir, kind + ".json"), "part": name, "at": at})
        cmds.append({"command": "set_part_material", "name": name, "material": KINDS[kind][4]})
        if deg:
            cmds.append({"command": "select", "mode": "face", "by": "part", "name": name})
            cmds.append({"command": "select_rotate", "axis": [0, 1, 0], "degrees": deg, "pivot": at})
        if ax is not None:
            cmds.append({"command": "select", "mode": "face", "by": "part", "name": name})
            cmds.append({"command": "select_rotate", "axis": [round(float(x), 6) for x in ax], "degrees": round(tilt, 3), "pivot": at})
        print(f"{name}: socket {at}, tilt {tilt:.1f} deg")
    json.dump(cmds, open(a.out, "w"))
    total = sum(counts[k] for k in ("ifak", "radio_pouch", "admin_pouch", "dump_pouch")) + 3 * counts["rifle_mag_pouch"]
    print("faces:", counts, "pouch set", total)


if __name__ == "__main__":
    main()
