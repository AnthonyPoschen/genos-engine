"""Profile stations and paired landmarks measured on portrait.png."""

import numpy as np
from forms import blob, loft, pad, pipe, power, rings
from forms import gauss as g
from scipy.interpolate import CubicSpline, PchipInterpolator
from scipy.ndimage import gaussian_filter


def features(x, y, z, t):
    # Sweep the jaw upwards from the chin to the angle under the ear.
    # Keep the nape and the eye, nose and lip landmarks in place.
    station = y
    rise = np.sin(t) ** 2 * (23 + 14 * np.cos(t))
    y = station + rise * g(station - 1558, 46)
    # The cheek turns into the jaw at the front. Behind it, interpolate
    # in *world height* so the angle of the jaw never rings the nape.
    h, w, back, center = np.array(
        [
            (1440, 83, -87, -12),
            (1454, 83, -87, -12),
            (1490, 74, -79, -10),
            (1520, 62, -70, -5),
            (1548, 57, -64, 0),
            (1572, 59, -62, 6),
            (1597, 64, -66, 15),
            (1617, 68, -73, 21),
            (1630, 70, -77, 23),
            (1650, 72, -80, 21),
        ]
    ).T
    w, back, cz = CubicSpline(h, [w, back, center], axis=1)(y.clip(1440, 1650))
    rear = np.clip((0.81 - np.cos(t)) / 0.87, 0, 1)
    mix = rear**2 * (3 - 2 * rear) * np.clip((1650 - y) / 27, 0, 1)
    x += mix * (w * power(np.sin(t), 0.87) - x)
    z += mix * (cz + (cz - back) * power(np.cos(t), 0.87) - z)
    # Sternomastoids run from just behind each ear to either side of
    # the sternal notch. The throat itself sits behind the chin.
    neck = g(y - 1532, 76)
    tendon = g(abs(x) - 38 - 0.37 * (y - 1532), 12) * g(z - 42 + 0.62 * (y - 1532), 29)
    # The sternomastoid crosses the mandible at an angle. Keep a hollow
    # under the ear between it and the back corner of the jaw.
    mastoid = g(z - 6 + 0.65 * (y - 1582), 16) * g(y - 1582, 45)
    angle = g(z - 38, 19) * g(y - 1593, 12)
    x += np.sin(t) * (neck * (3 * tendon + g(z + 29, 20)) + 2.8 * mastoid + 2.2 * angle)
    z += neck * (
        4.5 * tendon
        + 5 * g(x, 12) * g(y - 1523, 16) * (z > 0)
        - 3 * g(x, 16) * g(y - 1490, 17) * (z > 0)
        - 2.7 * g(x, 12) * (z < 0)
    )
    a = np.abs(x)
    front = np.maximum(0, np.cos(t))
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
    # Round the tip into the bridge. The alae stand either side of the
    # columella, with two small recesses on their lower surfaces.
    nose = CubicSpline(
        [1627, 1632, 1635, 1638, 1642, 1647, 1654, 1665, 1678, 1693, 1702, 1720],
        [0, 2, 7, 15, 23, 26, 24, 17, 10, 5, 2, 0],
        bc_type="clamped",
    )(y.clip(1627, 1720))
    bulb = g(y - 1646, 13)
    width = 10 + 3.4 * bulb
    dz = contour * g(a, 30) + nose * np.exp(-((a / width) ** (2 + 0.35 * bulb)))
    dz += 10 * g(a - 15, 5.9) * g(y - 1642, 7.7) - 3.4 * g(a - 10.5, 4.2) * g(
        y - 1639, 3.3
    )
    dz -= 1.8 * g(a - 21, 3) * g(y - 1640, 7)
    dz += 2 * g(a - 4, 2.5) * g(y - 1627, 7)
    dz -= 2 * g(y - 1612 + 0.006 * a * a, 2.1) * g(a, 23)
    dz -= 4 * g(a - 25, 4.5) * g(y - 1610, 5)
    dz += 6 * g(a - 40, 19) * g(y - 1661, 17) - 4 * g(a - 50, 15) * g(y - 1620, 22)
    dz += 7 * g(a - 32, 22) * g(y - 1698 - 0.05 * a, 6)
    z += dz * front * np.clip((y - 1559) / 3, 0, 1)
    # Tuck the sides of the chin in under the jaw.
    z -= 5 * g(station - 1572, 28) * g(a - 43, 23) * front**2
    # Follow the curvature of the cornea where the lids meet the eye.
    # Keep the upper lid low over the iris and taper towards the canthi.
    u = a - 31
    v = y - 1684 - 0.065 * u
    lid = (abs(u) / 14.9) ** 1.65 + (v / np.where(v > 0, 4.4, 5.0)) ** 2
    globe = 115 - 0.028 * u * u - 0.043 * v * v
    z -= 2.4 * g(u, 19) * g(y - 1684, 13) * front
    z -= 1.25 * g(v - 7 + 0.014 * u**2, 2.6) * g(u, 13) * front
    wrap = np.exp(-((u / 17) ** 4) - (v / 10.5) ** 4) * np.clip(front * 2, 0, 1)
    rim = 2.75 / (1 + np.exp(np.clip((0.95 - lid) * 4.8, -50, 50)))
    z += (globe - 0.8 + rim - z) * wrap
    return soften_jaw(x, y, z, t)


def soften_jaw(x, y, z, t):
    # Soften the changing planes around the chin and cheek. Sample by
    # arc length since a few tightly spaced rows turn under the chin.
    points = np.stack([x, y, z], axis=2)
    edge = np.linalg.norm(np.diff(points, axis=0), axis=2)
    arc = np.vstack([np.zeros_like(t), np.cumsum(edge, axis=0)])
    grid = np.arange(0, arc.max() + 2, 2)
    uniform = np.stack(
        [
            PchipInterpolator(dist, line, extrapolate=False)(np.minimum(grid, dist[-1]))
            for dist, line in zip(arc.T, points.transpose(1, 0, 2), strict=True)
        ],
        axis=1,
    )
    smooth = gaussian_filter(
        uniform, (4.3, 1.4, 0), mode=("nearest", "wrap", "nearest")
    )
    rounded = np.stack(
        [
            PchipInterpolator(grid, line)(dist)
            for dist, line in zip(arc.T, smooth.transpose(1, 0, 2), strict=True)
        ],
        axis=1,
    )
    blend = g(y - 1579, 51) * np.clip((z + 5) / 55, 0, 1)
    blend *= 1 - g(x, 29) * g(y - 1616, 21)
    blend *= np.clip((1642 - y) / 24, 0, 1)
    x, y, z = (points + (rounded - points) * blend[:, :, None]).transpose(2, 0, 1)
    # The lower border of the mandible climbs towards a corner below
    # the ear. Keep the relief on the jaw, clear of the lips and nape.
    border = 1596 - 0.43 * (z - 35) + 0.0012 * (z - 35) ** 2
    relief = (3.1 * g(y - border, 13) - 1.6 * g(y - border + 13, 12)) * g(z - 57, 46)
    x += np.sin(t) * relief
    return x, y, z


def head():
    profile = [
        (1440, 0, -13, 83, 83),
        (1450, 0, -12, 83, 84),
        (1475, 0, -8, 83, 86),
        (1500, 0, -5, 72, 76),
        (1522, 0, -2, 62, 68),
        (1535, 0, 1, 58, 66),
        (1546, 0, 4, 56, 67),
        (1552, 0, 10, 56, 71),
        (1558, 0, 21, 57, 81),
        (1563, 0, 31, 57, 88),
        (1569, 0, 35, 58, 92),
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
    # Retain the head stations outside the features. Add more samples
    # through the alae and lid margins, with a meridian on the nose tip.
    h, *section = np.array(profile).T
    rows = np.linspace(1440, 1799, 162)
    rows = np.r_[
        rows[rows < 1631],
        np.linspace(1632, 1654, 15),
        rows[(rows > 1655) & (rows < 1675)],
        np.linspace(1676, 1693, 13),
        rows[(rows > 1694) & (rows < 1783)],
    ]
    # Follow the arc over the crown as the section narrows.
    pole = np.array(
        [1783, 1785, 1787, 1789, 1791, 1793, 1794.6, 1796, 1797, 1797.8, 1798.5, 1799]
    )
    rows = np.r_[rows, pole]
    profile = np.column_stack([rows, PchipInterpolator(h, section, axis=1)(rows).T])
    angles = np.arange(-56, 56) * np.pi / 56
    t = np.sort(np.r_[angles, (np.arange(-16, 16) + 0.5) * np.pi / 56])
    # Avoid long edges as the superellipse crosses the axes.
    t = np.arctan2(power(np.sin(t), 1 / 0.87), power(np.cos(t), 1 / 0.87))
    X = profile[:, 3, None] * power(np.sin(t), 0.87)
    Z = profile[:, 2, None] + profile[:, 4, None] * power(np.cos(t), 0.87)
    Y = np.broadcast_to(rows[:, None], X.shape)
    shape = np.stack(features(X, Y, Z, t), axis=2)
    crown = [
        row[:: 4 if h >= 1794 else 2 if h >= 1783 else 1]
        for h, row in zip(rows, shape, strict=True)
    ]
    rings("face", "portrait", crown)
    for side, label in [(-1, "r"), (1, "l")]:
        blob("eye_" + label, "eye", (side * 31, 1684, 102), (16, 12, 13), 24, 28)
        ear(side, label)


def ear(side, label):
    """Turn a single pinna over its helix into the back of the ear."""
    t = np.arange(48) * np.pi / 24
    r = np.linspace(0.10, 1, 19)[:, None]

    def shape(r):
        u, v = np.cos(t) * r, np.sin(t) * r
        # A broad top, a narrower lobe and a root swept into the cheek.
        z = 6 + (19.2 + 2.5 * v) * u - 5.8 * v + 3 * v * v
        y = 1659 + 30.7 * v + 1.9 * u * v
        z -= 3.2 * g(y - 1651, 4.7) * np.maximum(u, 0) ** 3
        return u, v, y, z

    u, v, y, z = shape(r)
    base = 80.3 - 7 * u + 1.8 * v
    # Helix opens into the concha. The two crura diverge at the top.
    rim = g(r - 0.85, 0.123) * np.clip(1.36 - 1.22 * u + 1.47 * v, 0, 1)
    ridge = g(u + 0.47 - 0.73 * (v - 0.05) ** 2, 0.17) * g(v - 0.07, 0.62)
    fork = g(v - 0.31 - 0.24 * u, 0.1) * g(u + 0.08, 0.36)
    concha = g(u - 0.05, 0.39) * g(v + 0.09, 0.36)
    tragus = g(u - 0.63, 0.21) * g(v + 0.08, 0.18)
    lobe = g(v + 0.73, 0.24) * g(u - 0.1, 0.58)
    x = (
        base
        + 4.6 * rim
        + 3.4 * ridge
        + 2.4 * fork
        - 3.2 * concha
        + 5.8 * tragus
        + 4.2 * lobe
    )
    x -= 2.8 * r**12 + 2.8 * g(v + 1, 0.19)
    front = np.stack([side * x, y, z], axis=2)
    u, v, y, z = shape(
        np.array([0.98, 0.91, 0.79, 0.67, 0.56, 0.45, 0.35, 0.27, 0.20, 0.15])[:, None]
    )
    x = (
        79.8
        - 2.8 * g(v + 1, 0.19)
        - 7 * u
        + 1.8 * v
        - np.array([4.3, 6, 8, 10, 12, 13.5, 14.7, 15.4, 15.8, 16])[:, None]
    )
    back = np.stack([side * x, y, z], axis=2)
    shell = np.concatenate([front, back])
    shell[1:-1] = gaussian_filter(
        shell, (0.72, 0.52, 0), mode=("nearest", "wrap", "nearest")
    )[1:-1]
    shell = list(shell)
    for i in [0, 1, -1, -2]:
        shell[i] = shell[i][::2]
    rings("ear_" + label, "ear", shell)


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
