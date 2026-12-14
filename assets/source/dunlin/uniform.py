"""Loose desert uniform, padded vest, belt and webbing in the standing pose."""

import itertools

import numpy as np
from forms import blob, bridge, loft, pad, panel, pipe, power, solid, surface_z
from forms import gauss as g
from scipy.interpolate import PchipInterpolator


def crease(x, y, z, t, side, folds):
    amplitude = 2.4 * np.cos(7 * t + 0.019 * y) + 1.5 * np.sin(
        11 * t - 0.031 * y + side
    )
    for height, angle, depth, slope in folds:
        distance = y - height - slope * np.sin(t - angle) - 6 * np.cos(3 * t + side)
        width = 10 + abs(depth) * 0.4
        ridge = g(distance, width) - 0.72 * g(distance + width * 1.24, width * 0.7)
        amplitude += depth * ridge * (0.6 + 0.4 * np.cos(t - angle))
    # Ease the folds over the knee and where cloth bunches at the cuff.
    amplitude *= (
        1 - 0.27 * g(y - 490, 48) - 0.53 * g(y - 994, 34) - 0.63 * g(y - 1150, 52)
    )
    return x + amplitude * np.sin(t), y, z + amplitude * np.cos(t)


def trousers(shorts=False):
    folds = [
        (257, 1, 10, 14),
        (287, -1, 18, 22),
        (317, 2, 16, 16),
        (349, 0, 10, -27),
        (426, 3, 15, 25),
        (468, 2, 13, -21),
        (505, 4, 12, 16),
        (542, 0, 8, -36),
        (610, 1, 6, 28),
        (727, 0, 12, 39),
        (805, 3, 8, -36),
        (836, 1, 7, 27),
    ]
    profile = [
        (235, 167, -30, 55, 59),
        (253, 165, -30, 68, 70),
        (284, 164, -28, 78, 86),
        (321, 160, -26, 83, 84),
        (370, 153, -20, 77, 79),
        (410, 146, -16, 75, 84),
        (463, 140, -8, 80, 88),
        (506, 134, 1, 81, 81),
        (550, 130, 2, 88, 90),
        (620, 122, -1, 96, 99),
        (702, 115, -10, 108, 107),
        (746, 109, -12, 105, 115),
        (787, 105, -15, 105, 117),
    ]
    y, x, z, w, d = np.array(profile).T
    stations = np.linspace(602, 787, 18) if shorts else np.linspace(235, 787, 62)
    x, z, w, d = PchipInterpolator(y, [x, z, w, d], axis=1)(stations)[:, :, None]
    z -= 22 * np.clip((785 - stations[:, None]) / 335, 0, 1)
    t = np.arange(-5, 23) * np.pi / 14
    vertices = []
    faces = []
    waist = []
    for side in [1, -1]:
        X = x + w * np.sin(t)
        Z = z + d * np.cos(t)
        Y = np.broadcast_to(stations[:, None], X.shape)
        u, _, q = crease(X, Y, Z, t, side, folds)
        mix = np.clip((785 - Y) / 75, 0, 1)
        coords = np.stack([side * (X + mix * (u - X)), Y, Z + mix * (q - Z)], axis=2)
        coords[-5:-1, :, 0] += (
            side * np.array([[4], [8], [12], [14]]) * np.maximum(-np.sin(t), 0) ** 6
        )
        coords[-1, [0, 24, 25, 26, 27], 0] = 0
        ids = np.arange(coords.size // 3).reshape(Y.shape) + len(vertices)
        vertices.extend(coords.reshape(-1, 3))
        if side == 1:
            crotch = ids[-1, [0, 27, 26, 25, 24]]
            waist.extend(ids[-1, :24])
        else:
            ids[-1, [0, 27, 26, 25, 24]] = crotch
            waist.extend(ids[-1, 24:0:-1])
            ids = ids[:, ::-1]
        for a, b in itertools.pairwise(ids):
            faces.extend(bridge(a, b))
        center = len(vertices)
        vertices.append(coords[0].mean(axis=0))
        faces.extend([[ids[0, i], ids[0, i - 1], center] for i in range(28)])
    a = np.arange(48) * np.pi / 24
    for height, width, depth in [
        (806, 213, 121),
        (846, 216, 137),
        (898, 207, 144),
        (960, 192, 124),
    ]:
        row = np.arange(48) + len(vertices)
        width_at_leg = width * power(np.sin(a), 0.78)
        z = depth * power(np.cos(a), 0.78) - 14
        blend = max(0, 1 - (height - 787) / 65)
        old = np.array(vertices)[waist]
        vertices.extend(
            np.stack(
                [
                    width_at_leg * (1 - blend) + old[:, 0] * blend,
                    np.full_like(a, height),
                    z * (1 - blend) + old[:, 2] * blend,
                ],
                axis=1,
            )
        )
        faces.extend(bridge(waist, row))
        waist = row
    center = len(vertices)
    vertices.append([0, 960, -14])
    faces.extend([[waist[i - 1], waist[i], center] for i in range(48)])
    used, indices = np.unique(faces, return_inverse=True)
    points = np.array(vertices)[used]
    if shorts:
        points[:, [0, 2]] *= 0.96
        solid("shorts", "pt", points, indices)
    else:
        solid("trousers", "desert", points, indices)


def leg(side, label):
    pad(
        "cargo_" + label,
        "desert",
        (side * 209, 702, -8),
        (156, 203, 48),
        side * 83,
        0.18,
        lambda u, v, q: (u, v + 5 * np.sin(u / 39), q - v * 0.09 - u * u * 0.003),
    )
    pad(
        "cargo_flap",
        "desert",
        (side * 219, 789, -2),
        (161, 53, 40),
        side * 83,
        0.21,
        lambda u, v, q: (u, v + 5 * np.sin(u / 40), q - u * u * 0.003),
    )
    for offset in (-44, 44):
        pad(
            "gusset",
            "sand",
            (side * 230, 690, offset),
            (13, 164, 11),
            side * 85,
            curve=lambda u, v, q: (u, v, q - v * 0.09),
        )


def sleeve(side, label):
    profile = [
        (947, 308, 79, 32, 36),
        (951, 308, 79, 36, 41),
        (970, 309, 75, 42, 47),
        (994, 311, 69, 50, 58),
        (1036, 308, 55, 56, 64),
        (1076, 298, 43, 60, 63),
        (1131, 284, 24, 58, 68),
        (1189, 270, 2, 57, 67),
        (1244, 258, -2, 64, 69),
        (1257, 250, -4, 68, 73),
        (1268, 248, -5, 67, 70),
        (1285, 244, -5, 61, 65),
    ]
    folds = [
        (991, 2, 9, 17),
        (1012, 1, 12, 24),
        (1049, 0, 10, -16),
        (1091, 1, 9, 22),
        (1152, 0, 12, -24),
        (1187, 0, 10, 20),
        (1220, -1, 7, -19),
    ]

    def drape(x, y, z, t):
        x, y, z = crease(x, y, z, t, side, folds)
        # The inside of the elbow needs room to close. Keep the long
        # fabric folds on the sides and back, away from the flexion line.
        z -= np.logaddexp(0, (z - 56) / 5) * 4.55 * np.exp(-(((y - 1165) / 72) ** 4))
        return (
            side * x,
            y - 15 * np.clip((1280 - y) / 300, 0, 1),
            z,
        )

    loft("sleeve_" + label, "desert", profile, 24, 0.98, drape, step=9)
    loft(
        "cuff_" + label,
        "desert",
        [
            (907, 310 * side, 82, 38, 46),
            (911, 310 * side, 82, 42, 50),
            (949, 309 * side, 76, 45, 51),
            (954, 309 * side, 76, 42, 47),
        ],
        20,
        lining=3,
    )
    blob("button", "buckle", (side * 336, 929, 117), (6, 6, 4), 10, 6)
    if side < 0:
        panel(
            "flag",
            "flag",
            "coat",
            -1,
            (10, 1388),
            (74, 48, 5),
            detail=(10, 6),
            depth_axis=0,
        )


def vest_shell():
    # Leave armholes in the upper rows. Drape the front and back over
    # the clothed chest, then close the lining along each cut edge.
    profile = np.array(
        [
            (1052, -3, 185, 136),
            (1059, -3, 207, 151),
            (1110, -4, 207, 149),
            (1190, -5, 196, 146),
            (1280, -6, 192, 149),
            (1350, -6, 175, 151),
            (1430, -6, 158, 130),
            (1493, -5, 155, 100),
            (1507, -5, 113, 96),
        ]
    )
    h = np.r_[1052, 1059, np.linspace(1072, 1493, 21), 1507]
    cz, w, d = PchipInterpolator(profile[:, 0], profile[:, 1:])(h).T[:, :, None]
    t = np.arange(40) * np.pi / 20
    sx, sz = power(np.sin(t), 0.77), power(np.cos(t), 0.77)
    x, z = w * sx, cz + d * sz
    y = h[:, None] - 23 * np.sin(t) ** 2
    top = h[:, None] >= 1280
    for side in [-1, 1]:
        select = top & (side * sz > 0.35) & ((abs(x) < 160) | (y > 1310))
        limit = surface_z("coat", x[select], y[select], side)
        z[select] = side * np.maximum(side * z[select], side * limit + 13)
    outer = np.stack([x, y, z], axis=2)
    inner = np.stack([x - 6 * sx, y, z - 6 * sz], axis=2)
    ids = np.arange(x.size).reshape(x.shape)
    faces = []
    for a, b, open_sides in zip(ids[:-1], ids[1:], top[:-1, 0], strict=True):
        if open_sides:
            for arc in [np.arange(-8, 9), np.arange(12, 29)]:
                faces.extend(bridge(a[arc], b[arc], closed=False))
        else:
            faces.extend(bridge(a, b))
    edges = {(a, b) for f in faces for a, b in zip(f, f[1:] + f[:1], strict=True)}
    faces += (np.array(faces)[:, ::-1] + x.size).tolist()
    for a, b in sorted(edges):
        if (b, a) not in edges:
            faces.extend([[b, a, a + x.size], [a + x.size, b + x.size, b]])
    used, indices = np.unique(faces, return_inverse=True)
    solid("vest", "woodland", np.vstack([outer, inner]).reshape(-1, 3)[used], indices)


def vest():
    pad(
        "placket",
        "sand",
        (0, 955, 137),
        (25, 98, 8),
        curve=lambda x, y, z: (x, y, z - 0.23 * y),
    )
    loft(
        "belt",
        "web",
        [
            (964, 0, -5, 197, 141),
            (968, 0, -5, 203, 147),
            (1015, 0, -5, 202, 146),
            (1020, 0, -5, 197, 141),
        ],
        48,
        0.78,
        lining=4,
    )
    pad("buckle", "buckle", (0, 991, 145), (74, 52, 16))
    pad("buckle", "web", (0, 991, 154), (58, 37, 7))
    pad("buckle", "buckle", (6, 991, 159), (6, 40, 6))
    for a in [-62, -35, 35, 120, 155, 205, 240]:
        t = np.deg2rad(a)
        pad(
            "keepers",
            "olive",
            (203 * power(np.sin(t), 0.78), 991, 146 * power(np.cos(t), 0.78) - 5),
            (22, 61, 14),
            a,
        )

    vest_shell()
    loft(
        "collar",
        "woodland",
        [
            (1487, 0, 4, 99, 95),
            (1498, 0, 3, 105, 103),
            (1554, 0, 5, 95, 97),
            (1565, 0, 5, 90, 95),
        ],
        36,
        0.9,
        lambda x, y, z, t: (x, y - 62 * np.maximum(np.cos(t), 0) ** 4, z),
        lining=6,
    )
    for side in [-1, 1]:
        # The shoulder pads follow the actual top of the blouse.
        panel(
            "shoulder",
            "olive",
            "coat",
            1,
            (side * 116, -7),
            (75, 128, 20),
            lambda x, z, u, v, d, side=side: (
                x + side * 7 * v * v,
                z,
                d * (1 - 0.32 * v**4) * (1 - 0.18 * u**4),
            ),
            detail=(10, 18),
            depth_axis=1,
            inset=8,
        )
        for front in [-1, 1]:
            panel(
                "straps",
                "web",
                "vest",
                front,
                (side * 124, 1390),
                (36, 157, 7),
                lambda x, y, u, v, d, s=side: (x - 7 * v * s, y, d),
                detail=(3, 10),
            )
        pad("side_band", "olive", (side * 193, 1147, -6), (112, 137, 24), side * 90)
    for front in [-1, 1]:
        for i in range(5):
            height = 1128 + i * 56
            panel(
                "tape",
                "web",
                "vest",
                front,
                (0, height),
                (222, 25, 5),
                lambda x, y, u, v, d: (x, y, d + 0.9 * np.sin(6 * np.pi * u) ** 2),
                detail=(24, 2),
            )
            for x in range(-90, 100, 36):
                z = surface_z("vest", np.array(x), np.array(height), front)
                pad("loops", "olive", (x, height, z + front * 6), (3, 24, 2), n=8)


def equipment():
    for side in [-1, 1]:
        label = "l" if side > 0 else "r"
        x = side * 114
        h = 1142 + side * 6

        def rumple(x, y, u, v, d, s=side):
            return (
                x + 3 * v * s,
                y + 4 * np.sin(3 * u),
                d + 3 * np.sin(3 * u + 4 * v) - 7 * u**4,
            )

        panel(
            "pocket_" + label,
            "olive",
            "vest",
            1,
            (x, h),
            (122, 174, 93),
            rumple,
            (10, 9),
        )

        def flap(x, y, u, v, d):
            return x, y + 8 * u * u, d + 1.5 * np.cos(u * 4 + v)

        panel(
            "flap_" + label,
            "olive",
            "pocket_" + label,
            1,
            (x, h + 36),
            (106, 77, 9),
            flap,
            (10, 5),
        )
        panel(
            "tab_" + label,
            "web",
            "pocket_" + label,
            1,
            (x, h - 35),
            (23, 60, 5),
            detail=(3, 4),
        )
        z = surface_z("flap_" + label, np.array(x), np.array(h + 15), 1)
        blob("snap_" + label, "buckle", (x, h + 15, z), (7, 7, 4), 12, 6)
        panel(
            "pack_strap",
            "olive",
            "vest",
            -1,
            (side * 85, 1370),
            (26, 190, 7),
            lambda x, y, u, v, d, s=side: (x + s * 27 * v, y, d),
            detail=(3, 8),
        )
    pad("belt_pocket", "olive", (214, 984, 90), (60, 99, 53), 62, 0.26)
    pad("belt_flap", "web", (239, 1003, 104), (57, 62, 13), 62, 0.26)
    blob("belt_snap", "buckle", (245, 989, 107), (7, 7, 5), 10, 6)
    panel(
        "pack",
        "olive",
        "vest",
        -1,
        (0, 1274),
        (160, 345, 72),
        lambda x, y, u, v, d: (
            x + 3 * np.sin(6 * v),
            y,
            d + 6 * np.sin(3 * u + 5 * v) - 22 * u**4,
        ),
        (10, 18),
    )
    panel(
        "pack_lid",
        "web",
        "pack",
        -1,
        (0, 1390),
        (139, 75, 12),
        lambda x, y, u, v, d: (x, y + 12 * u * u, d),
        (10, 4),
    )
    pipe(
        "hose",
        "rubber",
        [
            (0, 1428, -182),
            (7, 1461, -166),
            (34, 1500, -139),
            (70, 1535, -102),
            (96, 1551, -49),
            (105, 1552, 12),
            (105, 1533, 61),
            (98, 1492, 101),
            (90, 1448, 124),
            (78, 1416, 128),
            (64, 1390, 142),
        ],
        8,
        10,
        up=(1, 0, 0),
    )
    pad("hose_clip", "buckle", (68, 1401, 140), (31, 31, 17), 12)
