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
    "ifak": (0.140, 0.160, 0.060, 11, "ocp_cordura", True),
    "radio_pouch": (0.085, 0.170, 0.055, 11, "coyote_cordura", True),
    "admin_pouch": (0.200, 0.085, 0.028, 9, "ocp_cordura", False),
    "dump_pouch": (0.160, 0.100, 0.030, 9, "ocp_cordura", False),
    "hydration_carrier": (0.240, 0.340, 0.050, 13, "ocp_cordura", False),
    "drop_holster": (0.055, 0.210, 0.110, 11, "coyote_cordura", False),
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
    # no parts inside: one type document is imported once a slot, and the
    # import names its root part for the slot (two imports of one child name clash)
    doc = docgen.Doc(kind)
    doc.add(None, p, f)
    count = len(f)
    if flap:
        # the lid: a strip over the top and down the front, 3 mm proud
        k = 8
        pts = []
        for i in range(k + 1):
            x = -w / 2 * 0.96 + w * 0.96 * i / k
            for y, z in ((h / 2 + 0.003, 0.0), (h / 2 + 0.003, dz + 0.003), (h / 2 - h * 0.35, dz + 0.003)):
                pts.append([x, y, z])
        quads = []
        for i in range(k):
            for j in range(2):
                a0 = 3 * i + j
                quads.append([a0, a0 + 1, a0 + 4, a0 + 3])
        doc.add(None, pts, quads)
        count += len(quads)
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

    def front_socket(xc, yc, kind, back=False):
        w, h = KINDS[kind][0], KINDS[kind][1]
        sgn = -1.0 if back else 1.0
        zs = [surface_z(armour_t, xc + dx * w / 2, yc + dy * h / 2, sgn * 0.6, -sgn)
              for dx in np.linspace(-1, 1, 9) for dy in np.linspace(-1, 1, 9)]
        zs = [z for z in zs if np.isfinite(z)]
        z = (max(zs) if not back else min(zs)) + sgn * a.gap
        return [xc, yc, z]

    def side_socket(yc, zc, kind, side):
        w, h = KINDS[kind][0], KINDS[kind][1]
        xs = [surface_x(armour_t, yc + dy * h / 2, zc + dz * w / 2, side) for dz in np.linspace(-1, 1, 9) for dy in np.linspace(-1, 1, 9)]
        xs = [x for x in xs if np.isfinite(x)]
        x = (max(xs) if side > 0 else min(xs)) + side * a.gap
        return [x, yc, zc]

    # (slot / socket, kind, socket position, rotation about y in degrees)
    place = []
    for name, xc in (("pouch_front_l", 0.080), ("pouch_front_c", 0.0), ("pouch_front_r", -0.080)):
        place.append((name, "rifle_mag_pouch", front_socket(xc, 1.150, "rifle_mag_pouch"), 0))
    place.append(("pouch_admin", "admin_pouch", front_socket(0.0, 1.270, "admin_pouch"), 0))
    place.append(("pouch_side_l", "ifak", side_socket(1.130, 0.035, "ifak", 1), 90))
    place.append(("pouch_side_r", "radio_pouch", side_socket(1.115, 0.035, "radio_pouch", -1), -90))
    place.append(("pouch_dump", "dump_pouch", front_socket(0.090, 1.070, "dump_pouch", back=True), 180))
    place.append(("back", "hydration_carrier", front_socket(0.0, 1.295, "hydration_carrier", back=True), 180))
    # holster: outside of the right thigh, under the belt (SPEC: 0.08 m) and the coat hem
    hy, hz = 0.790, 0.030  # top at 0.895, under the coat hem
    hx = min(surface_x(thigh_t, hy + dy * 0.105, hz + dz * 0.055, -1) for dz in (-1, 0, 1) for dy in (-1, 0, 1)) - a.gap - 0.002
    place.append(("holster", "drop_holster", [hx, hy, hz], -90))

    cmds = []
    for name, kind, at, deg in place:
        at = [round(float(v), 5) for v in at]
        cmds.append({"command": "set_socket", "name": name, "position": at})
        cmds.append({"command": "import_document", "path": os.path.join(a.kitdir, kind + ".json"), "part": name, "at": at})
        cmds.append({"command": "set_part_material", "name": name, "material": KINDS[kind][4]})
        if deg:
            cmds.append({"command": "select", "mode": "face", "by": "part", "name": name})
            cmds.append({"command": "select_rotate", "axis": [0, 1, 0], "degrees": deg, "pivot": at})
    json.dump(cmds, open(a.out, "w"))
    total = sum(counts[k] for k in ("ifak", "radio_pouch", "admin_pouch", "dump_pouch")) + 3 * counts["rifle_mag_pouch"]
    print("faces:", counts, "pouch set", total)


if __name__ == "__main__":
    main()
