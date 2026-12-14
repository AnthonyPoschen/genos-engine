"""Surfaces revealed by removing the uniform and alternative clothing."""

import numpy as np
from forms import blob, loft, pad, panel, pipe, power


def base_shirt():
    def drape(x, y, z, t):
        wrinkles = 2.2 * np.sin(8 * t + y * 0.011) + 1.6 * np.cos(12 * t - y * 0.026)
        return x + wrinkles * np.sin(t), y + 3 * np.sin(t * 3), z + wrinkles * np.cos(t)

    loft(
        "tee",
        "knit",
        [
            (907, 0, -10, 205, 154),
            (915, 0, -10, 210, 156),
            (955, 0, -7, 197, 132),
            (1014, 0, -4, 184, 126),
            (1104, 0, -2, 170, 118),
            (1174, 0, -4, 166, 115),
            (1280, 0, -6, 177, 119),
            (1360, 0, -3, 185, 123),
            (1412, 0, -6, 180, 105),
            (1459, 0, -10, 158, 83),
            (1480, 0, -8, 134, 74),
            (1494, 0, -4, 80, 65),
        ],
        36,
        0.85,
        drape,
        step=18,
    )
    loft(
        "tee_collar",
        "rib",
        [
            (1475, 0, 0, 90, 85),
            (1489, 0, 0, 89, 83),
            (1502, 0, 0, 78, 81),
            (1505, 0, 0, 75, 78),
        ],
        32,
        0.95,
        lambda x, y, z, t: (x, y - 27 * np.maximum(0, np.cos(t)) ** 3, z),
    )
    for side in (-1, 1):
        loft(
            "tee_sleeve",
            "knit",
            [
                (1267, side * 248, 0, 61, 66),
                (1276, side * 246, 0, 63, 69),
                (1330, side * 229, -7, 72, 79),
                (1385, side * 211, -7, 76, 87),
                (1431, side * 193, -6, 73, 80),
                (1468, side * 177, -6, 55, 59),
                (1481, side * 162, -6, 27, 29),
            ],
            24,
            0.95,
            lambda x, y, z, t: (
                x,
                y + 4 * np.sin(4 * t),
                z + 3 * np.cos(0.04 * y + 5 * t),
            ),
            step=15,
        )


def limbs(side, label):
    loft(
        "leg_" + label,
        "skin",
        [
            (202, side * 161, -59, 33, 38),
            (253, side * 157, -55, 37, 41),
            (333, side * 151, -51, 49, 60),
            (402, side * 144, -43, 56, 69),
            (456, side * 136, -31, 53, 60),
            (503, side * 132, -21, 52, 55),
            (541, side * 128, -12, 57, 60),
            (566, side * 125, -12, 56, 58),
            (615, side * 121, -13, 65, 73),
            (712, side * 111, -14, 84, 93),
        ],
        24,
        0.97,
        lambda x, y, z, t: (
            x,
            y,
            z + 8 * np.maximum(0, np.cos(t)) ** 4 * np.exp(-(((y - 541) / 27) ** 2)),
        ),
        step=15,
    )
    loft(
        "sock_" + label,
        "rib",
        [
            (0, 0, 9, 42, 115),
            (7, 0, 9, 49, 126),
            (25, 0, 9, 51, 129),
            (44, 0, 8, 50, 123),
            (62, 0, -11, 47, 92),
            (86, 0, -35, 44, 65),
            (126, 0, -43, 40, 48),
            (188, 0, -44, 38, 45),
            (204, 0, -44, 41, 48),
            (213, 0, -43, 39, 46),
            (222, 0, -43, 42, 49),
            (233, 0, -43, 40, 46),
            (251, 0, -42, 42, 47),
            (264, 0, -42, 41, 46),
        ],
        24,
        0.89,
        lambda x, y, z, t: (side * (168 + x + 0.16 * z), y, z - 18),
    )


def blouse_details():
    # Overlapping front closure, shaped pockets and pointed collar falls.
    panel("placket", "desert", "coat", 1, (0, 1198), (32, 494, 5), detail=(4, 28))
    for s in [-1, 1]:
        panel(
            "breast_pockets",
            "desert",
            "coat",
            1,
            (s * 86, 1315),
            (112, 137, 11),
            detail=(8, 9),
        )
        panel(
            "breast_pockets",
            "desert",
            "coat",
            1,
            (s * 86, 1360),
            (117, 48, 17),
            lambda x, y, u, v, d: (x, y + 7 * u * u, d),
            detail=(9, 4),
        )
        panel(
            "shirt_collar",
            "desert",
            "coat",
            1,
            (s * 61, 1421),
            (62, 84, 13),
            lambda x, y, u, v, d, s=s: (x - 19 * s * v, y + 22 * s * u, d),
            detail=(8, 7),
        )
        loft(
            "short_sleeves",
            "desert",
            [
                (1224, s * 259, 0, 59, 63),
                (1230, s * 258, 0, 68, 73),
                (1262, s * 249, 0, 66, 74),
                (1270, s * 247, 0, 72, 75),
                (1286, s * 243, 0, 68, 75),
                (1330, s * 235, -6, 73, 85),
                (1385, s * 218, -8, 80, 92),
                (1430, s * 206, -8, 78, 81),
                (1473, s * 186, -9, 57, 62),
                (1491, s * 170, -6, 27, 31),
            ],
            24,
            0.98,
            lambda x, y, z, t, s=s: (
                x - 12 * s * np.exp(-(((y - 1420) / 110) ** 2)),
                y + 4 * np.sin(3 * t),
                z + 3 * np.sin(8 * t + 0.027 * y),
            ),
            step=11,
        )


def patrol_cap():
    def lean(x, y, z, t):
        ease = np.sin(np.pi * np.clip((y - 1730) / 68, 0, 1))
        return (
            x + 1.8 * ease * np.sin(9 * t + 0.09 * y),
            y + 6 * np.cos(t),
            z + 1.9 * ease * np.cos(7 * t + 0.07 * y),
        )

    loft(
        "crown",
        "desert",
        [
            (1703, 0, 18, 81, 109),
            (1718, 0, 18, 83, 112),
            (1733, 0, 18, 87, 114),
            (1783, 0, 17, 86, 106),
            (1796, 0, 16, 81, 101),
            (1802, 0, 16, 70, 86),
            (1806, 0, 16, 30, 41),
        ],
        40,
        0.86,
        lean,
        step=10,
        lining=2,
        crown=True,
    )
    loft(
        "cap_band",
        "desert",
        [
            (1702, 0, 18, 81, 109),
            (1705, 0, 18, 85, 112),
            (1730, 0, 18, 88, 116),
            (1733, 0, 18, 86, 114),
        ],
        40,
        0.86,
        lean,
        lining=2,
    )
    # Broad curved visor shaded on its underside.
    pad(
        "bill",
        "desert",
        (0, 1719, 148),
        (170, 6, 103),
        bevel=0.48,
        n=48,
        curve=lambda x, y, z: (
            x * (1 - 0.24 * (z / 55) ** 2),
            y - 0.17 * z - 0.0022 * x * x,
            z - 0.0025 * x * x,
        ),
    )
    t = np.arange(48) * np.pi / 24
    for h, w, d in [(1706, 85, 112), (1730, 88, 116), (1796, 81, 101)]:
        pipe(
            "cap_seams",
            "sand",
            np.stack(
                [
                    w * power(np.sin(t), 0.86),
                    h + 6 * np.cos(t),
                    16 + d * power(np.cos(t), 0.86),
                ],
                axis=1,
            ),
            1.25,
            6,
            True,
            (0, 1, 0),
        )
    for s in [-1, 1]:
        for z in (-26, 16):
            blob("cap_seams", "olive", (s * 85, 1762, z), (2, 4, 4), 10, 6)


def sunglasses():
    pad("shades", "rubber", (0, 1693, 136), (24, 6, 7))
    for s in [-1, 1]:

        def curve(x, y, z, s=s):
            taper = 0.89 + 0.11 * np.cos(y * 0.075)
            u = s * 38 + x * taper
            return (
                u,
                y - 0.0017 * u * u + 3 * np.maximum(0, -y / 20) ** 2,
                z - 0.0076 * u * u,
            )

        for material, w, h, offset in [("rubber", 68, 41, 0), ("lens", 62, 34, 3)]:
            pad(
                "shades",
                material,
                (0, 1692, 137 + offset),
                (w, h, 6),
                bevel=0.48,
                curve=curve,
                n=24,
            )
        pipe(
            "shades",
            "rubber",
            [
                (s * 69, 1688, 105),
                (s * 74, 1688, 87),
                (s * 78, 1684, 24),
                (s * 79, 1684, 4),
                (s * 78, 1674, -10),
            ],
            4,
            8,
            up=(0, 1, 0),
        )
