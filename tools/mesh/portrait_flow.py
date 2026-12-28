"""Route the B14 orbital and oral bands on the B1 loft. Units are mm."""

import numpy as np
from scipy.spatial import cKDTree


def project(x, y, high):
    skin = high[high[:, 2] > 84]
    _d, i = cKDTree(skin[:, :2]).query(np.c_[x, y], 12)
    return np.c_[x, y, np.mean(skin[i, 2], axis=1)]


def shape(p, high):
    for s in [-1, 1]:
        ids = []
        xy = []
        for row, x, y in zip(
            [
                520,
                572,
                624,
                676,
                728,
                780,
                832,
                884,
                936,
                988,
                1036,
                1084,
                1132,
                1180,
                1228,
                1276,
            ],
            [25, 29, 32, 34, 35, 35, 34, 33, 32, 31, 30, 30, 31, 32, 33, 34],
            [
                -101,
                -96,
                -90,
                -84,
                -79,
                -74,
                -69,
                -64,
                -58,
                -52,
                -46,
                -42,
                -38,
                -33,
                -27,
                -21,
            ],
        ):
            base = row + (48 if row >= 988 else 52) if s < 0 else row
            ids.append(base + s * 6)
            xy.append((s * x, y))
            if row == 520:
                for j in range(1, 6):
                    ids.append(base + s * j)
                    xy.append((s * 4.3 * j, -110 + 0.24 * j * j))
            if row >= 1036:
                ids.append(base + s * 5)
                xy.append((s * (x - 5.5), y))
            if row <= 988:
                ids.append(base + s * 7)
                xy.append((s * (x * 0.5 + 22), 0.55 * y + 0.45 * p[base + s * 7, 1]))
        p[ids] = project(*np.array(xy).T, high)


def orbit(p, r, s, high):
    a = (np.arange(28) - 11) * np.pi / 14
    scale = np.ones(28)
    scale[[0, 8, 14, 22]] = 0.84
    x = s * (33 + 23 * scale * np.cos(a))
    y = 2 + 17 * scale * np.sin(a) + 1.4 * np.cos(a)
    p[r] = project(x, y, high)


def lips(r, add, bridge, faces, high):
    t = (np.arange(44) + 1) % 44
    u = np.cos((t - 18) * np.pi / 22)
    v = np.sin((t - 18) * np.pi / 22)
    a = np.interp(t, [0, 14, 22, 36, 44], [-1, 1, 1, -1, -1])
    b = np.interp(t, [0, 14, 22, 36, 44], [-1, -1, 1, 1, -1])
    rings = []
    for w, h, depth, curve, blend in [
        (30, 21, 137, 16, 0.30),
        (27, 13, 139, 15, 0.22),
        (25, 7, 142, 16, 0.14),
        (23, 3.8, 143, 17, 0.08),
        (22, 0.60, 139, 15, 0.04),
        (20, 3.5, 131, 12, 0.2),
        (18, 7, 120, 6, 0.60),
        (17, 8, 110, 0, 1),
    ]:
        xx = u + (a - u) * blend
        yy = v + (b - v) * blend
        pts = np.c_[
            w * xx,
            -70 + h * yy + (1 - blend) * (-2.2 * u * u - 0.19 * np.cos(3 * np.pi * u)),
            depth - curve * xx * xx,
        ]
        if h >= 13:
            pts[:, 1] += np.minimum(yy, 0) ** 2 * (5 if h == 21 else 2) * -1
            pts[:, 2] = project(*pts[:, :2].T, high)[:, 2]
        r = bridge(r, add(pts))
        rings.append(r)
    grid = np.zeros((9, 15), int)
    grid[0, :-1], grid[:-1, -1], grid[-1, :0:-1], grid[:0:-1, 0] = np.split(
        np.roll(r, 1), [14, 22, 36]
    )
    grid[1:-1, 1:-1] = add(
        np.array(
            [[17 * i / 7, -70 + 2 * j, 110] for j in range(-3, 4) for i in range(-6, 7)]
        )
    ).reshape(7, 13)
    faces.extend(
        np.stack([grid[:-1, :-1], grid[:-1, 1:], grid[1:, 1:], grid[1:, :-1]], 2)
        .reshape(-1, 4)
        .tolist()
    )
    return np.array(rings)


def deform(p, rings, pose):
    x, y, z = p.copy().T
    if pose in ("jaw", "combined"):
        weight = (
            np.clip((-63 - y) / 16, 0, 1)
            * np.clip((z - 20) / 60, 0, 1)
            * np.clip((y + 165) / 60, 0, 1)
        )
        v = np.sin((np.arange(44) - 17) * np.pi / 22)
        for ring, k in zip(rings, [1, 1.15, 1.25, 1.35, 1.45, 1.35, 1.15, 1]):
            weight[ring] = np.clip(0.5 - 0.5 * k * v * abs(v) ** 0.65, 0, 1)
        angle = 0.047 * weight
        p[:, 1] = -40 + (y + 40) * np.cos(angle) - (z - 45) * np.sin(angle)
        p[:, 2] = 45 + (y + 40) * np.sin(angle) + (z - 45) * np.cos(angle)
    if pose in ("smile", "combined"):
        lift = np.exp(
            -(((abs(x) - 24) / 15) ** 2) - ((y + 69) / 17) ** 2 - ((z - 123) / 30) ** 2
        )
        p += (
            lift[:, None]
            * np.c_[2.5 * np.sign(x), np.full_like(x, 3.5), np.full_like(x, -1)]
        )
