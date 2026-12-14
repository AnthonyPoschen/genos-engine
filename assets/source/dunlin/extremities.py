"""Follow the instep with the tongue and laces."""

import numpy as np
from forms import blob, loft, pad, pipe, power, rings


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
