"""Shoulder girdle in the standing pose, in mm. +Z is forward."""

import numpy as np
from forms import bridge, power, rings, solid
from forms import gauss as g
from scipy.interpolate import PchipInterpolator

# Sections through both deltoids, the acromion, trapezius and neck.
# The final two columns lower the front towards the sternal notch and
# raise the back towards C7. Both shirts follow the same landmarks.
SHOULDERS = [
    # height, half breadth, half depth, centre Z, front drop, rear rise
    (1310, 295, 115, -6, 0, 0),
    (1350, 283, 119, -6, 0, 0),
    (1390, 265, 115, -7, 1, 0),
    (1420, 250, 105, -8, 6, 0),
    (1440, 235, 96, -9, 11, 1),
    (1457, 211, 88, -10, 17, 2),
    (1467, 181, 83, -10, 21, 3),
    (1476, 142, 80, -9, 26, 4),
    (1490, 104, 78, -8, 33, 6),
    (1505, 78, 76, -7, 41, 8),
    (1524, 61, 72, -6, 50, 10),
]
HEIGHTS, *DIMS = np.array(SHOULDERS).T
SECTION = PchipInterpolator(HEIGHTS, np.array(DIMS).T)
ANGLE = np.arange(80) * np.pi / 40


def shoulder_row(height, ease):
    width, depth, center, drop, rise = SECTION(height)
    s, c = np.sin(ANGLE), np.cos(ANGLE)
    # Flatten across the clavicles and round the outer shoulder.
    x = (width + ease) * power(s, 0.83)
    f, b = np.maximum(c, 0), np.maximum(-c, 0)
    y = height + ease * 0.72 - drop * f**2 + rise * b**2
    z = center + (depth + ease) * power(c, 0.84)
    # Fold where the upper arm meets the chest, then a lighter crease
    # following the front of the shoulder. Leave the neck opening clear.
    arm = abs(x) - 162 - 0.19 * (y - 1370)
    z -= np.sign(c) * (19 * g(arm, 20) + 6 * g(arm - 28, 12)) * g(y - 1350, 77)
    z += 4 * f * g(y - 1439 - 0.18 * abs(x), 12) * g(abs(x) - 85, 69)
    z += 3 * f * g(y - 1360, 52) * g(abs(x) - 93, 54)
    z += 9 * g(height - 1524, 49)
    return np.stack([x, y, z], axis=1)


def shirt(blouse):
    """Join the sleeves to the chest along two short underarm seams."""
    ease = 14 if blouse else 6
    vertices, faces = [], []

    def add(row, previous=None):
        ids = np.arange(len(row)) + len(vertices)
        vertices.extend(row)
        if previous is not None:
            faces.extend(bridge(previous, ids))
        return ids

    def cap(row):
        center = len(vertices)
        vertices.append(np.mean(np.asarray(vertices)[row], axis=0))
        faces.extend([[row[i - 1], row[i], center] for i in range(len(row))])

    # The lower torso and sleeve tubes end at the same underarm height.
    trunk = None
    t = np.arange(44) * np.pi / 22
    waist = [
        (905, 202, 148, -10),
        (916, 209, 154, -10),
        (952, 197, 135, -7),
        (1014, 184, 126, -4),
        (1104, 170, 118, -2),
        (1174, 166, 115, -4),
        (1280, 170, 119, -6),
        (1310, 172, 121, -6),
    ]
    profile = np.array(waist)
    contour = PchipInterpolator(profile[:, 0], profile[:, 1:])
    for h in np.r_[905, 916, np.linspace(932, 1310, 18)]:
        w, d, cz = contour(h)
        wr = 2.3 * np.sin(8 * t + h * 0.011) + 1.6 * np.cos(12 * t - h * 0.026)
        wr *= np.clip((1310 - h) / 50, 0, 1)
        if blouse:
            w += 11 * g(h - 953, 34)
            d += 6 * g(h - 950, 21)
            cz -= 3 * g(h - 953, 24)
        x = (w + wr) * power(np.sin(t), 0.85)
        z = cz + (d + wr) * power(np.cos(t), 0.85)
        y = h + 3 * np.sin(t * 3) * np.clip((1310 - h) / 50, 0, 1)
        trunk = add(np.stack([x, y, z], axis=1), trunk)
        if h == 905:
            cap(trunk[::-1])

    upper = []
    for side, mid in [(1, 11), (-1, 33)]:
        sleeve = None
        t = np.arange(22) * np.pi / 11 - side * np.pi / 2
        for h, cx, w, d in [
            (1264, 249, 56, 62),
            (1273, 247, 58, 64),
            (1290, 242, 59, 66),
            (1310, 235, 59, 68),
        ]:
            folds = np.sin(4 * t + h * 0.03) * 2 * np.clip((1310 - h) / 30, 0, 1)
            x = (
                side * cx
                + (w + ease + folds) * np.sin(t)
                + side * (ease + 6) * np.maximum(0, -side * np.sin(t)) ** 4
            )
            z = -6 + (d + ease + folds) * np.cos(t)
            y = h + folds
            row = add(np.stack([x, y, z], axis=1))
            if sleeve is None:
                cap(row[::-1])
            else:
                if h == 1310:
                    row[[1, 0, -1]] = trunk[mid - 1 : mid + 2]
                faces.extend(bridge(sleeve, row))
            sleeve = row
        upper.extend(trunk[mid - 11 : mid - 1])
        upper.extend(sleeve[1:-1])
        upper.extend(trunk[mid + 1 : mid + 11])

    # Preserve the underarm hollow as the three loops open into one.
    old = np.asarray(vertices)[upper]
    for h in [
        1316,
        1327,
        1339,
        1353,
        1368,
        1383,
        1398,
        1413,
        1426,
        1438,
        1449,
        1458,
        1466,
        1473,
        1480,
        1487,
        1495,
        1503,
        1511,
        1518,
        1524,
    ]:
        row = shoulder_row(h, ease)
        blend = max(0, 1 - (h - 1310) / 110) ** 2
        row[:, [0, 2]] += blend * (old[:, [0, 2]] - row[:, [0, 2]])
        wr = np.sin(11 * ANGLE + h * 0.045) + np.cos(18 * ANGLE - h * 0.028)
        wr *= (1.8 if blouse else 1.1) * np.clip((1520 - h) / 35, 0, 1)
        row[:, 0] += wr * np.sin(ANGLE)
        row[:, 2] += wr * np.cos(ANGLE)
        upper = add(row, upper)
    # Roll over just inside the binding. Halve the vertex count as the
    # circumference falls, so the hidden cap has no fan of thin triangles.
    inside = row.copy()
    inside[:, [0, 2]] *= 0.935
    inside[:, 1] += 0.6
    upper = add(inside, upper)
    for i in range(2):
        inside = inside[::2].copy()
        inside[:, [0, 2]] *= 0.7
        inside[:, 1] = 1500 + (inside[:, 1] - 1500) * 0.7
        upper = add(inside, upper)
    cap(upper)
    used, indices = np.unique(faces, return_inverse=True)
    points = np.asarray(vertices)[used]
    # Open the underarm seam gently into the chest and inner sleeve.
    i, j = indices.ravel(), np.roll(indices, 1, axis=1).ravel()
    x, y, z = points.T
    weight = (g(abs(x) - 173, 40) * g(y - 1313, 34) * g(z + 6, 85))[:, None]
    for _ in range(10):
        avg = np.zeros_like(points)
        np.add.at(avg, i, points[j])
        points += 0.58 * weight * (avg / np.bincount(i)[:, None] - points)
    solid("coat" if blouse else "tee", "desert" if blouse else "knit", points, indices)

    outer = [shoulder_row(h, ease + 2.5) for h in [1505, 1514, 1524]]
    outer[0][:, [0, 2]] *= 0.985
    fold = outer[-1].copy()
    fold[:, [0, 2]] *= 0.80
    fold[:, 1] -= 4
    inner = [fold, shoulder_row(1505, ease - 2)]
    rings(
        "shirt_collar" if blouse else "tee_collar",
        "desert" if blouse else "rib",
        outer + inner,
        loop=True,
    )
