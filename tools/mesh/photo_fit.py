"""Measure traced portrait contours against a head in eye-relative millimetres."""

import numpy as np


def cuts(p, f, rows, axis):
    if axis == 0:
        f = f[(p[f, 2] > 33).all(1)]  # omit ears and nape
    a, b = p[f.ravel()], p[np.roll(f, -1, axis=1).ravel()]
    a, b = a[a[:, 1] < b[:, 1]], b[a[:, 1] < b[:, 1]]
    result = []
    for h in rows:
        k = (a[:, 1] <= h) & (b[:, 1] > h)
        t = (h - a[k, 1]) / (b[k, 1] - a[k, 1])
        v = a[k, axis] * (1 - t) + b[k, axis] * t
        result.append(v.max() if axis == 2 else np.ptp(v) / 2)
    return np.array(result)


def target(folder):
    # Fixed registration. 63 mm between pupils. Profile anchored at the eye.
    y, z = np.loadtxt(folder / "profile_side.csv", delimiter=",", skiprows=1).T
    v, u = np.loadtxt(
        folder / "outline_front.csv", delimiter=",", comments="#", skiprows=8
    ).T
    rows = np.arange(-116, 36, dtype=float)
    return (
        rows,
        np.interp(710 - 3.86 * rows, y, z) / 3.86 - 576 / 3.86,
        -v * 497 * 63 / 240,
        u * 63,
    )


def metrics(p, f, folder):
    y, z, h, w = target(folder)
    delta = np.abs(cuts(p, f, y, 2) - z)
    widths = np.abs(cuts(p, f, h, 0) - w)
    return {
        **{
            name: round(float(delta[(y >= lo) & (y < hi)].mean()), 2)
            for name, lo, hi in [
                ("brow", 0, 36),
                ("nose", -52, 0),
                ("lips", -88, -52),
                ("chin", -116, -88),
                ("profile", -116, 36),
            ]
        },
        "front": round(float(widths.mean()), 2),
    }


def fit(p, f, folder):
    """Reshape B19 head vertices in place using the Tilghman registration."""
    y, z, h, w = target(folder)
    x, v, d = p.copy().T
    u = abs(x)

    def mask(t):
        return np.clip(t, 0, 1)

    def bell(x, c, r):
        return np.exp(-(((x - c) / r) ** 2))

    front = mask((d - 74) / 32)
    # Lower the nose tip, lengthen the philtrum and lower the mouth corners.
    p[:, 1] -= np.interp(
        v, [-160, -120, -100, -70, -43, -31, -8, 0], [0, 6, 6, 7, 7, 8, 0, 0]
    ) * mask((d - 20) / 70)
    p[:, 1] -= 1.5 * bell(v, -70, 14) * front * mask((u / 25) ** 2)
    p[:, 0] *= 1 + 0.12 * bell(v, -70, 25) * front * mask((54 - u) / 27)
    p[:, 0] *= 1 + 0.11 * bell(v, -37, 15) * bell(u, 0, 23) * front
    ear = (
        mask((u - 61) / 15)
        * mask((62 - d) / 27)
        * mask((v + 92) / 38)
        * mask((46 - v) / 32)
    )
    p[:, 1] += ear * (8 + 0.17 * (u - 78))
    p[:, 0] += np.sign(x) * ear * (v + 24) * 0.17
    p[:, 2] -= ear * (15 + 0.14 * (v + 24))
    p[:, 0] += np.sign(x) * mask((u - 63) / 20) * 6
    # Higher temples and less height at the crown.
    p[:, 1] -= mask((v - 30) / 81) ** 2 * 8
    p[:, 0] *= 1 + 0.082 * bell(v, 48, 39)
    p[:, 2] += bell(v, 17, 9) * bell(u, 29, 18) * front * 4
    p[:, 2] += 2.8 * bell(v, -12, 6) * bell(u, 32, 12) * front
    p[:, 2] -= 0.7 * bell(v, -20, 5) * bell(u, 30, 13) * front
    p[:, 2] -= 2.2 * bell(u, 20 + (-v - 45) * 0.52, 4) * bell(v, -54, 21) * front
    p[:, 2] += 2 * bell(u, 35, 15) * bell(v, -40, 24) * front
    p[:, 2] += 1.3 * bell(u, 5, 3) * bell(v, -54, 10) * front
    # Project the orbital mass with the forehead. Both eyes translate together.
    p[:, 2] += 7 * bell(v, 2, 40) * mask((d - 40) / 38)
    p[:, 2] += 12 * bell(v, 60, 38) * mask((d - 47) / 38)
    p[:, 1] += 4 * bell(v, -67, 9) * bell(u, 22, 10) * front * 0.38
    for _ in range(2):
        x, v, d = p.copy().T
        widths = cuts(p, f, h, 0)
        delta = np.interp(
            v, np.r_[-200, -150, h[::-1], -18], np.r_[0, -5, (w - widths)[::-1], 0]
        )
        p[:, 0] += (
            np.sign(x)
            * delta
            * mask((abs(x) - 22) / 32)
            * 0.8
            * mask((88 - abs(x)) / 19)
        )
        err = z - cuts(p, f, y, 2)
        # Spread each correction vertically so pixel stair steps are suppressed.
        kernel = np.exp(-((np.arange(-10, 11) / 5) ** 2))
        smooth = np.convolve(
            np.pad(err, 10, mode="edge"), kernel / kernel.sum(), mode="valid"
        )
        depth = np.interp(v, y, smooth)
        spread = np.interp(
            v, [-118, -88, -53, -33, -5, 18, 40], [58, 46, 28, 19, 15, 40, 53]
        )
        p[:, 2] += (
            depth
            * np.exp(-((x / spread) ** 2))
            * mask((d - 72) / 48)
            * mask((v + 142) / 25)
            * mask((75 - v) / 40)
            * 0.82
        )
    # Blend the jaw into the side of the head while keeping the lips anchored.
    x, v, d = p.copy().T
    a, b = f.ravel(), np.roll(f, 1, axis=1).ravel()
    weight = (
        mask((abs(x) - 30) / 21)
        * mask((-v - 30) / 32)
        * mask((v + 150) / 32)
        * mask((d - 15) / 25)
        * 0.58
    )
    for _ in range(16):
        for col in p.T:
            col += weight * (np.bincount(a, col[b]) / np.bincount(a) - col)
    x, v, d = p.copy().T
    u = abs(x)
    # Increase cranium height and support the rear jaw.
    p[:, 1] += mask((v - 26) / 78) * 12
    p[:, 2] -= bell(v, -68, 34) * bell(u, 58, 23) * mask((56 - d) / 37) * 7
    p[:, 2] += 3.1 * bell(v, -43, 23) * bell(u, 46, 19) * front
    p[:, 2] += 0.65 * bell(v, -9, 5) * bell(u, 31, 13) * mask((d - 110) / 5)
    p[:, 2] -= 0.65 * bell(v, -17, 5) * bell(u, 33, 15) * front
    p[:, 2] -= 2.1 * bell(v, 4, 8) * bell(u, 14, 4) * mask((d - 115) / 12)
    p[:, 2] += 1.5 * bell(v, 10, 9) * bell(u, 15, 10) * front
    p[:, 1] += 0.8 * bell(v, 1, 12) * bell(x, 32, 20) * front
    # Downturn the outer seam and close the gap with a continuous field.
    p[:, 0] *= 1 + 0.105 * bell(v, -78, 26) * front * mask((54 - u) / 27)
    seam = -77.15 - 0.8 * mask((u / 23) ** 2)
    p[:, 1] += (
        -0.71 * (v - seam) * bell(v, seam, 5.6) * mask((30 - u) / 11)
        - 2.3 * bell(u, 27, 9) * bell(v, -79, 11)
    ) * front
    p[:, 2] += 0.83 * bell(v, -81, 4) * bell(u, 0, 19) * front
    p[:, 2] -= 1.8 * bell(v, -91, 4.5) * bell(u, 0, 21) * front
    p[:, 2] -= 1.9 * bell(v, -79, 3.8) * bell(u, 0, 17) * front
    p[:, 2] += 1.6 * bell(v, -72, 3.2) * bell(u, 0, 17) * front
    p[:, 2] -= 1.7 * bell(v, -67, 3.2) * bell(u, 0, 17) * front
    p[:, 2] -= 3.5 * bell(v, -80, 16) * bell(u, 35, 16) * front
    p[:, 2] += 3.6 * bell(v, -106, 18) * bell(u, 26, 15) * front
    p[:, 1] += 1.1 * bell(v, -76, 15) * bell(x, 9, 11) * front
    p[:, 2] += bell(v, -56, 8) * bell(u, 5, 2) * front * 0.8
    # Relax only the neck and lateral jaw; preserve the ear root and chin.
    x, v, d = p.copy().T
    w = mask((-v - 56) / 25) * mask((v + 158) / 32) * mask((91 - d) / 61) * 0.63
    for _ in range(10):
        for col in p.T:
            col += w * (np.bincount(a, col[b]) / np.bincount(a) - col)
    p[:, 2] += 1.3 * bell(v, -43, 20) * bell(u, 48, 10) * front
    p[:, 1] += 0.8 * bell(v, 14, 9) * bell(x, 29, 15) * mask((d - 110) / 10)
    return p
