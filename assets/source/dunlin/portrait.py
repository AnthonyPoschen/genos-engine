"""Profile stations and paired landmarks measured on portrait.png."""

import numpy as np
from forms import blob, loft, pad, pipe
from forms import gauss as g
from scipy.interpolate import PchipInterpolator


def features(x, y, z, t):
    # Carry the same rings from the collar up to the crown. The sternomastoid
    # travels from the front of the throat towards the back of the jaw.
    neck = g(y - 1538, 66)
    tendon = g(abs(x) - 44 - 0.17 * (y - 1540), 11) * g(z - 33 + 0.48 * (y - 1540), 34)
    x += np.sign(x) * neck * (3.5 * tendon + g(z + 29, 20))
    z += neck * (
        3.5 * tendon
        + 4 * g(x, 14) * g(y - 1520, 19) * (z > 0)
        - 2.7 * g(x, 12) * (z < 0)
    )
    a = np.abs(x)
    front = np.maximum(0, np.cos(t))
    rim = g(a - 31, 17) * g(y - 1684, 11)
    contour = PchipInterpolator(
        [
            1559,
            1564,
            1571,
            1580,
            1593,
            1599,
            1605,
            1610,
            1616,
            1625,
            1634,
            1640,
            1650,
            1665,
            1680,
            1690,
            1701,
            1715,
            1742,
            1760,
            1783,
            1798,
        ],
        [0, 4, 8, 10, 7, 9, 13, 12, 15, 10, 8, 6, 3, 0, 0, -1, 2, 3, 1, 0, 0, 0],
    )(y.clip(1559, 1798))
    nose = PchipInterpolator(
        [1559, 1631, 1634, 1639, 1646, 1653, 1664, 1678, 1693, 1702, 1720, 1798],
        [0, 0, 5, 21, 28, 26, 19, 12, 6, 4, 0, 0],
    )(y.clip(1559, 1798))
    width = 10 + 3 * g(y - 1645, 13)
    dz = contour * g(a, 30) + nose * g(a, width)
    dz += 14 * g(a - 13, 6.5) * g(y - 1643, 7) - 5 * g(a - 10, 4) * g(y - 1641, 2.5)
    dz += 2 * g(a - 4, 2.5) * g(y - 1627, 7)
    dz -= 2 * g(y - 1612 + 0.006 * a * a, 2.1) * g(a, 23)
    dz -= 4 * g(a - 25, 4.5) * g(y - 1610, 5)
    dz += 6 * g(a - 40, 19) * g(y - 1661, 17) - 4 * g(a - 50, 15) * g(y - 1620, 22)
    dz += 7 * g(a - 32, 22) * g(y - 1698 - 0.05 * a, 6)
    z += dz * front * np.clip((y - 1559) / 3, 0, 1)
    # Tuck the sides of the chin in under the jaw.
    z -= 23 * g(y - 1567, 19) * g(a - 43, 18) * front**2
    u = a - 31
    v = y - 1684 - 0.04 * u
    lid = (u / 15.1) ** 2 + (v / 4.7) ** 2
    z -= 5 * rim * front
    z += 3.2 * g(lid - 1.31, 0.83) * g(u, 18) * front
    opening = 1 / (1 + np.exp(np.clip((lid - 1) * 5, -50, 50)))
    z += (109 - z) * opening * front**2
    return x, y, z


def head():
    profile = [
        (1440, 0, -6, 80, 86),
        (1490, 0, 0, 71, 77),
        (1521, 0, 6, 61, 67),
        (1545, 0, 8, 56, 63),
        (1551, 0, 10, 56, 65),
        (1555, 0, 17, 56, 72),
        (1561, 0, 32, 56, 87),
        (1565, 0, 36, 56, 91),
        (1572, 0, 36, 58, 92),
        (1586, 0, 33, 61, 93),
        (1605, 0, 26, 67, 98),
        (1630, 0, 23, 70, 100),
        (1650, 0, 21, 72, 101),
        (1684, 0, 19, 74, 103),
        (1704, 0, 20, 76, 105),
        (1738, 0, 19, 76, 101),
        (1765, 0, 18, 69, 88),
        (1784, 0, 17, 51, 63),
        (1794, 0, 17, 31, 36),
        (1799, 0, 17, 10, 12),
    ]
    loft("face", "portrait", profile, 112, 0.87, features, step=1.95)
    for side in [-1, 1]:
        label = "l" if side > 0 else "r"
        blob("eye_" + label, "eye", (side * 31, 1684, 101), (13, 12.5, 12.7), 32, 20)

        def pinna(x, y, z, t, side=side):
            # Raised antihelix around a recessed concha, a soft lobe below.
            v, u = (y - 1659) / 31, (z - 9) / 17
            r = np.hypot(u, v)
            outer = np.maximum(0, np.sin(t))
            x += outer * (2.4 * g(r - 0.53, 0.17) - 5 * g(r, 0.35) - u * 3)
            return side * x, y, z - 4 * v

        a = np.linspace(-1.46, 1.46, 23)
        loft(
            "ear_" + label,
            "ear",
            [(1659 + 31 * np.sin(t), 73, 9, 10 * np.cos(t), 17 * np.cos(t)) for t in a],
            32,
            deform=pinna,
        )
        pipe(
            "ear_" + label,
            "ear",
            [
                (side * x, y, z)
                for x, y, z in [
                    (80, 1667, 20),
                    (81, 1680, 21),
                    (82, 1686, 12),
                    (83, 1687, 1),
                    (84, 1681, -7),
                    (84, 1669, -9),
                    (83, 1653, -5),
                    (81, 1640, 4),
                ]
            ],
            3.1,
            up=(1, 0, 0),
        )


def helmet():
    def rim(x, y, z, t):
        return (
            x,
            y
            + np.clip((np.cos(t) - 0.05) * 1.5, 0, 1) ** 1.5
            * 68
            * np.clip((1800 - y) / 150, 0, 1),
            z,
        )

    loft(
        "cover",
        "desert",
        [
            (1641, 0, 17, 108, 117),
            (1644, 0, 17, 116, 121),
            (1653, 0, 17, 118, 123),
            (1668, 0, 17, 113, 122),
            (1710, 0, 16, 105, 123),
            (1744, 0, 15, 101, 117),
            (1779, 0, 12, 91, 102),
            (1802, 0, 9, 70, 77),
            (1813, 0, 7, 46, 51),
            (1818, 0, 7, 15, 16),
        ],
        48,
        0.9,
        rim,
        step=9,
        lining=4,
        crown=True,
    )
    t = np.linspace(0, 2 * np.pi, 64, endpoint=False)
    pipe(
        "binding",
        "sand",
        np.stack(
            [
                118 * np.sign(np.sin(t)) * np.abs(np.sin(t)) ** 0.9,
                1648 + 68 * np.clip((np.cos(t) - 0.05) * 1.5, 0, 1) ** 1.5,
                17 + 124 * np.sign(np.cos(t)) * np.abs(np.cos(t)) ** 0.9,
            ],
            axis=1,
        ),
        4.5,
        loop=True,
        up=(0, 1, 0),
    )

    def slope(x, y, z, t):
        return x, y + 28 * np.cos(t), z - 6 * np.maximum(np.cos(t), 0) ** 2

    loft(
        "goggle_band",
        "web",
        [
            (1706, 0, 15, 114, 132),
            (1709, 0, 15, 115, 133),
            (1735, 0, 15, 113, 133),
            (1738, 0, 15, 112, 132),
        ],
        48,
        0.87,
        slope,
        lining=2,
    )
    pad(
        "goggles",
        "rubber",
        (0, 1764, 143),
        (38, 48, 16),
        bevel=0.48,
        curve=lambda x, y, z: (x, y, z - 0.36 * y),
    )
    for s in [-1, 1]:
        for depth, finish, scale in [
            (0, "rubber", 1),
            (7, "rim", 0.91),
            (10, "glass", 0.81),
        ]:

            def wrap(x, y, z, s=s):
                u = x + s * 39
                return (
                    u,
                    y + (11 - 0.3 * y) * g(u, 14) - 0.001 * u**2,
                    z - 0.0050 * u**2 - 0.22 * y,
                )

            pad(
                "goggles",
                finish,
                (0, 1759, 144 + depth),
                (79 * scale, 67 * scale, 15),
                bevel=0.43,
                curve=wrap,
                n=32,
            )
        pad("clasp", "buckle", (s * 89, 1744, 106), (23, 33, 12), s * 55)
        pad("marker", "tape", (s * 36, 1695, -111), (18, 10, 4), -s * 19)
        path = [
            (s * x, y, z)
            for x, y, z in [
                (94, 1677, 51),
                (79, 1652, 53),
                (74, 1614, 56),
                (72, 1603, 60),
                (60, 1583, 89),
                (39, 1568, 117),
                (18, 1558, 129),
            ]
        ]
        pipe("chin_strap", "web", path, 7, 10, up=(1, 0, 0))
        pipe(
            "nape",
            "web",
            [
                (s * 74, 1618, 56),
                (s * 78, 1618, 21),
                (s * 73, 1620, -19),
                (s * 62, 1631, -49),
                (s * 43, 1659, -80),
            ],
            6,
            up=(0, 1, 0),
        )
        pad("slider", "buckle", (s * 74, 1619, 58), (22, 18, 10), s * 78)
    pad(
        "chin_cup",
        "web",
        (0, 1560, 138),
        (79, 19, 13),
        curve=lambda x, y, z: (x, y + 0.006 * x * x, z - 0.010 * x * x + 0.63 * y),
    )
