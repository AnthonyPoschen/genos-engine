"""Loose desert uniform, padded vest, belt and webbing in the standing pose."""

import itertools

import numpy as np
from forms import blob, bridge, loft, pad, panel, pipe, power, solid, surface_z
from forms import gauss as g


def crease(x, y, z, t, side, folds):
    amplitude = 2.4 * np.cos(7 * t + 0.019 * y) + 1.5 * np.sin(
        11 * t - 0.031 * y + side
    )
    for height, angle, depth, slope in folds:
        distance = y - height - slope * np.sin(t - angle) - 6 * np.cos(3 * t + side)
        width = 10 + abs(depth) * 0.4
        ridge = g(distance, width) - 0.72 * g(distance + width * 1.24, width * 0.7)
        amplitude += depth * ridge * (0.6 + 0.4 * np.cos(t - angle))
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
    from scipy.interpolate import PchipInterpolator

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
        (951, 308, 79, 36, 41),
        (970, 309, 75, 42, 47),
        (994, 311, 69, 50, 58),
        (1036, 308, 55, 56, 64),
        (1076, 298, 43, 60, 63),
        (1131, 284, 24, 58, 68),
        (1189, 270, 2, 57, 67),
        (1244, 258, -2, 64, 69),
        (1330, 235, -6, 73, 85),
        (1385, 218, -8, 80, 92),
        (1430, 206, -8, 78, 81),
        (1473, 186, -9, 57, 62),
        (1491, 170, -6, 27, 31),
    ]
    folds = [
        (991, 2, 9, 17),
        (1012, 1, 12, 24),
        (1049, 0, 10, -16),
        (1091, 1, 9, 22),
        (1152, 0, 12, -24),
        (1187, 0, 10, 20),
        (1220, -1, 7, -19),
        (1332, 1, 6, 38),
        (1399, 3, 5, -24),
    ]

    def drape(x, y, z, t):
        x, y, z = crease(x, y, z, t, side, folds)
        return (
            side * (x - 13 * g(y - 1420, 100)),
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
        pad(
            "flag",
            "flag",
            (-282, 1388, 15),
            (74, 48, 7),
            -68,
            0.15,
            lambda u, v, q: (u, v + 0.06 * u, q - u * u * 0.005 - 0.32 * v),
        )


def vest():
    def ripples(x, y, z, t):
        return (
            x + 4 * np.sin(12 * t),
            y + 5 * np.sin(5 * t),
            z + 5 * np.cos(10 * t + 0.01 * y),
        )

    loft(
        "coat",
        "desert",
        [
            (903, 0, -10, 201, 146),
            (908, 0, -10, 210, 150),
            (941, 0, -10, 210, 146),
            (1014, 0, -4, 184, 126),
            (1200, 0, -7, 168, 117),
            (1280, 0, -8, 174, 120),
            (1350, 0, -5, 182, 123),
            (1410, 0, -6, 176, 109),
            (1454, 0, -7, 166, 84),
            (1477, 0, -6, 149, 70),
            (1487, 0, -5, 91, 61),
        ],
        36,
        0.84,
        ripples,
    )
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
            (970, 0, -5, 197, 141),
            (974, 0, -5, 203, 147),
            (1021, 0, -5, 202, 146),
            (1026, 0, -5, 197, 141),
        ],
        48,
        0.78,
        lining=4,
    )
    pad("buckle", "buckle", (0, 997, 145), (74, 52, 16))
    pad("buckle", "web", (0, 997, 154), (58, 37, 7))
    pad("buckle", "buckle", (6, 997, 159), (6, 40, 6))
    for a in [-62, -35, 35, 120, 155, 205, 240]:
        t = np.deg2rad(a)
        pad(
            "keepers",
            "olive",
            (203 * power(np.sin(t), 0.78), 997, 146 * power(np.cos(t), 0.78) - 5),
            (22, 61, 14),
            a,
        )

    def cut(x, y, z, t):
        return (
            x * (1 - 0.16 * np.clip((y - 1260) / 160, 0, 1)),
            y - 23 * np.sin(t) ** 2,
            z,
        )

    loft(
        "vest",
        "woodland",
        [
            (1045, 0, -3, 185, 136),
            (1052, 0, -3, 207, 151),
            (1110, 0, -4, 207, 149),
            (1190, 0, -5, 196, 146),
            (1280, 0, -6, 192, 149),
            (1350, 0, -6, 195, 151),
            (1430, 0, -6, 193, 126),
            (1493, 0, -5, 183, 97),
            (1507, 0, -5, 118, 90),
        ],
        40,
        0.77,
        cut,
        step=22,
        lining=6,
    )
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
        loft(
            "shoulder",
            "olive",
            [
                (1421, side * 120, -6, 26, 97),
                (1448, side * 120, -6, 36, 106),
                (1474, side * 118, -6, 38, 95),
                (1499, side * 117, -6, 37, 67),
                (1510, side * 115, -6, 31, 40),
                (1514, side * 114, -6, 21, 22),
            ],
            24,
            0.76,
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
    pad("belt_pocket", "olive", (214, 990, 90), (60, 99, 53), 62, 0.26)
    pad("belt_flap", "web", (239, 1009, 104), (57, 62, 13), 62, 0.26)
    blob("belt_snap", "buckle", (245, 995, 107), (7, 7, 5), 10, 6)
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
            (62, 1517, -91),
            (82, 1533, -42),
            (89, 1535, 12),
            (92, 1523, 55),
            (94, 1488, 92),
            (90, 1448, 113),
            (78, 1416, 128),
            (64, 1390, 142),
        ],
        8,
        10,
        up=(1, 0, 0),
    )
    pad("hose_clip", "buckle", (68, 1401, 140), (31, 31, 17), 12)
