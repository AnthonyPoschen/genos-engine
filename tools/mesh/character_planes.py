"""B18 facial regions. Coordinates in millimetres relative to eye height."""

import numpy as np


def planes(h):
    # Direct the contour of the lower socket toward the cheek apex.
    h[15, :7, 1] += [0, 4, 1, -4, -6, -3, 3]
    h[15, :7, 2] += [1, 0, -2, 1, 3, 4, 4]
    h[20, :7, 1] += [-1, -4, -3, 1, 3, 2, -2]
    h[20, :7, 2] += [0, 0, 2, 3, 3, 2, 0]
    # Route the side of the muzzle from the nose wing to the corner
    # of the jaw. Leave a flat chin underneath the lip roll.
    h[4:13, 5, 0] = [40, 42, 44, 45, 45, 44, 41, 38, 35]
    h[4:13, 5, 2] = [84, 92, 98, 102, 106, 110, 114, 116, 118]
    h[4, :5, 2] = [134, 134, 130, 120, 104]
    h[12, :5, 0] = [0, 8, 18, 24, 30]
    h[12, :5, 2] = [140, 138, 134, 130, 124]
    h[13:15, 3:6, 0] = [[24, 33, 42], [26, 35, 45]]
    h[13:15, 3:6, 2] = [[128, 124, 117], [127, 125, 120]]


def orbit(side, patch, band, cap, add, emit):
    r = patch(15, 20, 1, 6, side)
    a = (np.arange(20) - 7.5) * np.pi / 10
    u, v = np.cos(a), np.sin(a)
    flip = np.array([side, 1, 1])
    for w, h, z, bend in [
        (22, 15, 123, 9),
        (18, 10, 120, 8),
        (15, 7.2, 119, 8),
        (13.6, 6.3, 119, 7),
        (11.9, 4.85, 117.9, 7),
    ]:
        y = 1.3 * u + h * v * (1 - 0.36 * u * u)
        depth = z - bend * u * u - u + v
        r = band(r, np.c_[31.5 + w * u, y, depth] * flip, side, "lid")
    for w, h, z in [(18, 17, 108), (17, 18, 88)]:
        r = band(r, np.c_[31.5 + w * u, h * v, np.full(20, z)] * flip, side, "socket")
    cap(r, 5, 5, side, "socket")
    # Project a welded cube onto the globe, preserving face winding.
    keys = {}
    faces = []
    for axis in range(3):
        for sign in (-1, 1):
            g = np.empty((4, 4), int)
            for j, y in enumerate(range(-3, 4, 2)):
                for i, x in enumerate(range(-3, 4, 2)):
                    key = tuple(np.roll([x, y, 3 * sign], axis))
                    g[j, i] = keys.setdefault(key, len(keys))
            for j in range(3):
                for i in range(3):
                    q = [g[j, i], g[j, i + 1], g[j + 1, i + 1], g[j + 1, i]]
                    faces.append(q[::sign])
    p = np.array(list(keys))
    p = p / np.linalg.norm(p, axis=1)[:, None] * 13.55 + [31.5, 0, 101.8]
    ids = add(p * flip, "eye")
    emit(ids[np.array(faces)], side)


def muzzle(patch, band, cap):
    r = patch(4, 12, -5, 5)
    a = (np.arange(36) - 14) * np.pi / 18
    u, v = np.cos(a), np.sin(a)
    # Outer chin, labiomental groove, lip border, two vermilion
    # planes and a recessed seam.
    for w, lower, upper, z, curve in [
        (38, 34, 21, 140, 25),
        (33, 21, 17, 139, 18),
        (29, 12, 11, 141, 15),
        (26, 7, 7, 144, 14),
        (24, 4, 3, 146, 16),
        (23, 1.2, 1.2, 142, 14),
    ]:
        cupid = np.exp(-(((abs(u) - 0.32) / 0.19) ** 2))
        y = -70 + np.where(v > 0, upper, lower) * v - 1.8 * u * u
        y += np.where(v > 0, 1.6 * cupid, 0) if w in (26, 29) else 0
        d = z - curve * u * u
        if w == 38:
            d -= np.maximum(v, 0)
            y += 7 * u * u * v
        if w in (29, 33):
            d -= 2 * np.maximum(-v, 0) ** 4
        if w in (24, 26):
            d -= np.maximum(-v, 0) * 0.65
        y += np.exp(-((u / 0.22) ** 2)) * np.where(v > 0, -1.45, -0.8) if w <= 26 else 0

        r = band(r, np.c_[w * u, y, d], label="mouth")
    cap(np.roll(r, 3), 16, 2, label="mouth")


def shape(p, profile):
    x, y, z = p.copy().T
    front = np.clip((z - 55) / 55, 0, 1)
    jaw = np.exp(-(((y + 95) / 44) ** 2))
    mouth = np.exp(-(((y + 70) / 19) ** 2)) * front
    brow = np.exp(-(((y - 16) / 10) ** 2)) * front
    nose = np.exp(-(((y + 31) / 16) ** 2) - (x / 18) ** 2) * front
    p[:, 2] += np.exp(-(((y + 34) / 14) ** 2) - (x / 19) ** 2) * front * 3
    p[:, 2] -= np.exp(-(((y + 51) / 7) ** 2) - (x / 16) ** 2) * front * 2
    p[:, 2] += np.exp(-(((y + 102) / 13) ** 2) - (x / 26) ** 2) * front * 3
    if profile == "broad":
        p[:, 0] *= 1 + 0.20 * jaw + 0.07 * mouth
        p[:, 2] += 10 * jaw * front - 6 * nose + 4 * brow
        p[:, 1] += (abs(x) / 30 - 1) * 5 * brow - 6 * mouth * np.clip(
            (x / 28) ** 2, 0, 1
        )
    if profile == "long":
        p[:, 0] *= 0.96 - 0.17 * jaw
        p[:, 2] += 10 * nose - 4 * brow - 5 * jaw * front
        p[:, 1] += 7 * mouth * np.clip((x / 28) ** 2, 0, 1) - 4 * brow * (
            abs(x) / 32 - 1
        )
        p[:, 1] *= 1.09


def seam(doc):
    """Return the two corner indices and central pair on the innermost ring."""
    ids = (
        np.array(
            next(part["vertices"] for part in doc["parts"] if part["name"] == "mouth")
        )
        - 1
    )
    ring = ids[5 * 36 : 6 * 36]
    return ring[[14, 32]], ring[[5, 23]]


def expression(doc, smile):
    """Fit each closed-mouth target to the character's own resting lip line."""
    p = np.array(doc["vertices"])[:, 1:] * 1000 - [0, 1684, 0]
    x, y, z = p.T
    corners, centre = seam(doc)
    half_width = np.abs(x[corners]).mean()
    mid = y[centre].mean()
    target = 5 if smile else -6
    # Move the ends progressively without a cusp on the midline.
    u = x / half_width
    weight = (
        np.minimum(u**2, 1)
        * np.exp(-(np.maximum(abs(u) - 1, 0) ** 2))
        * np.exp(-(((y - mid) / 24) ** 2))
        * np.clip((z - 77) / 40, 0, 1)
    )
    amplitude = (target - y[corners].mean() + mid) / weight[corners].mean()
    brow = np.exp(-(((abs(x) - 18) / 19) ** 2) - ((y - 21) / 10) ** 2) * np.clip(
        (z - 107) / 18, 0, 1
    )
    sign = 1 if smile else -1
    return np.c_[
        sign * weight * u * 2.3,
        amplitude * weight + sign * 2.5 * brow,
        -sign * weight * 1.7,
    ]
