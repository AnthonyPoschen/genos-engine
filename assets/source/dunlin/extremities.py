"""Branch the glove from a single palm. Follow the instep with the tongue and laces."""

import numpy as np
from forms import blob, bridge, loft, pad, pipe, power, rings, solid


def glove(side, label):
    pts = []
    faces = []

    def vertex(x, y, z):
        pts.append((side * (x + 310), y, z + 85))
        return len(pts) - 1

    def cap(ids):
        center = len(pts)
        pts.append(np.mean(np.array(pts)[ids], axis=0))
        faces.extend([[ids[j - 1], ids[j], center] for j in range(len(ids))])

    outline = np.array(
        [[-6, 11], [6, 11], [10, 6], [10, -6], [6, -11], [-6, -11], [-10, -6], [-10, 6]]
    )
    border = {}
    web = set()
    last = None
    for digit, length in enumerate([79, 86, 80, 64]):
        offset = 33 - 22 * digit
        root = []
        for j, (x, z) in enumerate(outline):
            if last and j < 2:
                root.append(last[5 - j])
                web.add(root[-1])
            else:
                root.append(vertex(x, 847, z + offset))
        for a, b in zip(root, root[1:] + root[:1]):
            if (b, a) in border:
                del border[b, a]
            else:
                border[a, b] = True
        previous = last = root
        for bend, r in [
            (0.034, 0.67),
            (0.18, 0.9),
            (0.42, 0.93),
            (0.54, 0.95),
            (0.7, 0.84),
            (0.85, 0.8),
            (0.95, 0.67),
            (1, 0.32),
        ]:
            angle = bend * 1.32
            ring = [
                vertex(
                    11 * bend - 0.72 * length * bend * bend + x * r * np.cos(angle),
                    847 - length * (bend - 0.27 * bend**3) - x * r * np.sin(angle),
                    offset * (1 + 0.05 * bend) + z * r + 5 * bend,
                )
                for x, z in outline
            ]
            faces.extend(bridge(previous, ring))
            previous = ring
        cap(previous)
    links = dict(border.keys())
    previous = [0]
    while links[previous[-1]] != 0:
        previous.append(links[previous[-1]])
    count = len(previous)
    # Cut two adjacent palm strips for the thumb web.
    opening = []
    for k, (y, w, d) in enumerate(
        [(859, 20, 48), (880, 24, 50), (900, 25, 47), (922, 25, 39), (944, 27, 36)]
    ):
        ring = [
            vertex(w * np.sin(t) - 3, y, d * np.cos(t) - (y - 859) * 0.055)
            for t in (np.arange(count) - 0.5) * 2 * np.pi / count
        ]
        patch = []
        for j in range(count):
            quad = [previous[j - 1], previous[j], ring[j], ring[j - 1]]
            if k in (1, 2) and j in (count - 2, count - 1):
                patch.append(quad)
            else:
                a, b, c, d = quad
                faces.extend([[a, c, b], [a, d, c]])
        opening.extend(patch)
        previous = ring
    end = len(pts)
    cap(previous[::-1])
    boundary = {}
    for quad in opening:
        for a, b in zip(quad, quad[1:] + quad[:1]):
            if (b, a) in boundary:
                del boundary[b, a]
            else:
                boundary[a, b] = True
    links = dict(boundary.keys())
    ring = [next(iter(links))]
    while links[ring[-1]] != ring[0]:
        ring.append(links[ring[-1]])
    rim = np.array(pts)[ring]
    center = rim.mean(axis=0)
    t = np.arange(8) * np.pi / 4 - np.pi / 2
    for dx, dy, dz, r, b in [
        (-10, -4, 5, 14, 0.44),
        (-21, -16, 10, 13, 0.85),
        (-30, -34, 13, 12, 1.29),
        (-31, -48, 15, 11, 1.55),
        (-30, -56, 16, 9, 1.69),
        (-29, -60, 16, 5, 1.74),
    ]:
        new = []
        v = np.array([-side * np.sin(b), np.cos(b), 0])
        u = np.array([side * 0.48 * np.cos(b), 0.48 * np.sin(b), 0.88])
        for a in t:
            new.append(len(pts))
            pts.append(
                center + [side * dx, dy, dz] + r * (u * np.cos(a) + v * np.sin(a))
            )
        faces.extend(bridge(ring[::-1], new[::-1]))
        ring = new
    cap(ring[::-1])
    used, idx = np.unique(faces, return_inverse=True)
    vertices = np.array(pts)[used]
    triangles = idx.reshape(-1, 3)
    i = triangles.ravel()
    j = np.roll(triangles, 1, axis=1).ravel()
    blend = (vertices[:, 1] >= 847) & (vertices[:, 1] < 905) & ~np.isin(used, list(web))
    for _ in range(4):
        average = np.zeros_like(vertices)
        np.add.at(average, i, vertices[j])
        average /= np.bincount(i)[:, None]
        vertices[blend] += 0.39 * (average - vertices)[blend]
    vertices[:, 1] -= 18
    solid("glove_" + label, "leather", vertices, triangles)
    # The relaxed bare hand follows the same curl. Narrow the knuckles
    # around each finger's axis and let the wrist run under the sleeve.
    bare = vertices.copy()
    bare[:, 0] = side * (309 + (side * bare[:, 0] - 310) * 0.89)
    bare[:, 2] = 85 + (bare[:, 2] - 85) * 0.91
    bare[:, 1] = 915 + (bare[:, 1] - 915) * 0.97
    # Extend the open wrist to the upper arm on the same edge loop.
    # The glove's flat cap belongs only to the glove.
    rim = np.searchsorted(used, previous)
    bare[rim, 1] = 913
    lid = np.searchsorted(used, end)
    skin = np.delete(bare, lid, axis=0).tolist()
    joined = triangles[~(triangles == lid).any(axis=1)]
    joined = (joined - (joined > lid)).tolist()
    t = (np.arange(count) - 0.5) * 2 * np.pi / count
    for y, x, z, w, d in [
        (931, 310, 81, 26, 32),
        (981, 310, 70, 29, 37),
        (1055, 302, 49, 39, 49),
        (1125, 286, 26, 48, 53),
        (1172, 275, 8, 47, 49),
        (1205, 265, -2, 43, 46),
        (1249, 255, 0, 52, 56),
        (1300, 240, -3, 55, 60),
        (1358, 224, -7, 60, 63),
    ]:
        ring = np.arange(count) + len(skin)
        skin.extend(
            np.stack(
                [
                    side * (x + w * np.sin(t)),
                    np.full_like(t, y),
                    z + d * np.cos(t) + 1.2 * np.sin(3 * t + 0.01 * y),
                ],
                axis=1,
            )
        )
        joined.extend(bridge(rim[::-1], ring[::-1]))
        rim = ring
    joined.extend([[rim[i], rim[i - 1], len(skin)] for i in range(count)])
    skin.append([side * x, y, z])
    solid("hand_" + label, "skin", skin, joined)


def outsole(name, at):
    t = np.arange(24) * np.pi / 12
    x, z = power(np.sin(t), 0.79), power(np.cos(t), 0.79)
    profile = [(6, 58, 139), (10, 62, 143), (26, 63, 144), (31, 61, 142)]
    rows = [
        np.column_stack(at(x * w, np.full_like(x, y), 13 + z * d))
        for y, w, d in profile
    ]
    rings(name, "tread", rows)

    # Sample the lower rim at each block corner before applying the foot's splay.
    _, width, length = profile[0]
    rim_x, rim_z = width * x[12::-1], 13 + length * z[12::-1]

    def block(pattern, station, direction, edge=1):
        u, offset = np.array(pattern).T
        depth = station + direction * offset
        span = edge * u * (np.interp(depth, rim_z, rim_x) - 6)
        points = np.column_stack([span, depth])
        center = points.mean(axis=0)
        bevel = []
        for height, scale in [(0, 0.88), (1.2, 0.97), (7, 1)]:
            a, b = (center + (points - center) * scale).T
            bevel.append(np.column_stack(at(a, np.full_like(a, height), b)))
        rings(name, "tread", bevel)

    # Each corner is (fraction of half width, offset in mm along the sole).
    chevron = [(0, 13), (0.4, 7), (0.4, -5), (0, 0), (-0.4, -5), (-0.4, 7)]
    shoulder = [(0.52, 8), (1, 3), (1, -11), (0.74, -11), (0.52, -6)]
    # Reverse the chevrons at the heel and leave a gap under the arch.
    for station in [-106, -82, -58, -34, 10, 34, 58, 82, 106, 130]:
        direction = -1 if station < 0 else 1
        block(chevron, station, direction)
        for edge in (-1, 1):
            block(shoulder, station, direction, edge)


def boot(side, label):
    name = "boot_" + label

    def at(x, y, z, _angle=None):
        return (side * (168 + x + 0.16 * z), y, z - 18)

    def upper(material, profile):
        loft(
            name,
            material,
            [(y, 0, z, w, d) for y, z, w, d in profile],
            24,
            0.79,
            at,
        )

    outsole(name, at)
    upper(
        "welt",
        [(27, 13, 63, 143), (30, 13, 64, 144), (37, 13, 63, 144), (40, 13, 61, 140)],
    )
    upper(
        "suede",
        [
            (36, 14, 60, 142),
            (49, 14, 61, 141),
            (62, 12, 59, 137),
            (72, 6, 57, 128),
            (81, -13, 56, 104),
            (95, -26, 54, 82),
            (118, -38, 52, 65),
            (140, -44, 50, 59),
            (159, -45, 49, 59),
            (181, -46, 48, 60),
            (203, -44, 51, 60),
            (220, -42, 54, 63),
            (240, -39, 55, 63),
            (255, -38, 51, 60),
        ],
    )
    pipe(
        name, "welt", [at(x, 74, 77 - 0.004 * x * x) for x in range(-50, 51, 10)], 2, 6
    )
    rows = [
        (79, 81),
        (91, 61),
        (105, 43),
        (122, 28),
        (141, 20),
        (162, 18),
        (184, 19),
        (206, 21),
        (226, 24),
    ]
    for edge in [-1, 1]:
        pipe(name, "welt", [at(edge * 27, y, z - 6) for y, z in rows], 5)
        for i, (y, z) in enumerate(rows):
            blob(name, "buckle", at(edge * 22, y, z - 2), (4, 4, 4), 8, 4)
            if i:
                y0, z0 = rows[i - 1]
                pipe(
                    name,
                    "lace",
                    [
                        at(edge * 22, y, z + 1),
                        at(0, (y + y0) / 2, (z + z0) / 2 + 6 + edge * 1.7),
                        at(-edge * 22, y0, z0 + 1),
                    ],
                    2.1,
                    6,
                )
        pad(name, "welt", at(edge * 47, 163, -51), (12, 145, 29), side * 7, n=8)
        pipe(
            name,
            "welt",
            [
                at(edge * w, h, z)
                for w, h, z in [
                    (28, 68, 116),
                    (48, 65, 93),
                    (56, 65, 65),
                    (57, 71, 35),
                    (53, 86, 12),
                    (50, 104, -5),
                ]
            ],
            2,
            6,
            up=(1, 0, 0),
        )
    for height in [148, 174, 198]:
        loft(
            name,
            "suede",
            [
                (height - 7, 0, -45, 48, 55),
                (height, 0, -45, 52, 62),
                (height + 6, 0, -45, 48, 55),
            ],
            20,
            0.81,
            at,
        )
