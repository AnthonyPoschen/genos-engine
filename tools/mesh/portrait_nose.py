"""Rebuild the two B11 alar patches with oblique openings and rounded returns."""

import numpy as np
from portrait_surface import relax_angles

# First vertex ID and side in B11. Each patch has 15 loops of 44 and a 10 × 10 floor.
_PATCHES = ((45559, 1), (52257, -1))


def _patch(base):
    # Coordinates in mm, mirrored into the positive half of the face.
    old = base[:660].reshape(15, 44, 3)
    centre = old[4].mean(0) + [-1.9, -0.15, 3.1]
    t = (np.arange(44) - 16) * np.pi / 22
    x, y = np.cos(t)[:, None], np.sin(t)[:, None]
    axis = np.array([0.56, -0.36, -0.75])
    cross = np.array([0.8, 0.32, 0.45])
    inward = np.array([-0.08, 0.88, -0.47])

    def section(a, b, d):
        return (
            centre
            + x * a * axis
            + (y - 0.1 * x * x) * (1 + 0.08 * x) * b * cross
            + d * inward
        )

    rings = []
    outer = section(6.3, 4.25, -0.42)
    for j in range(6):
        u = j / 6
        rings.append(
            (1 - u) * old[0]
            + u * outer
            + np.sin(np.pi * u) * (1.15 + 1.05 * x) * [0.2, -0.4, 0.9]
        )
    rings.append(outer)
    for a, b, d in [
        (5.65, 3.57, -0.35),
        (5.15, 3.0, 0.24),
        (4.95, 2.95, 1.15),
        (5.1, 3, 2.2),
        (5, 2.98, 3.3),
        (4.85, 2.92, 4.4),
        (4.6, 2.8, 5.5),
        (4.25, 2.55, 6.55),
        (3.8, 2.3, 7.53),
        (3.3, 2, 8.2),
    ]:
        rings.append(section(a, b, d))
    # Harmonic fill on the original square floor, recessed behind the last loop.
    p = np.empty((12, 12, 3))
    p[0, :-1], p[:-1, -1], p[-1, :0:-1], p[:0:-1, 0] = np.split(rings[-1], 4)
    q = p[1:-1, 1:-1]
    q[:] = rings[-1].mean(0)
    for _ in range(160):
        q[:] = 0.25 * (p[:-2, 1:-1] + p[2:, 1:-1] + p[1:-1, 2:] + p[1:-1, :-2])
    return np.array(rings), q.reshape(-1, 3) + 0.32 * inward


def build(doc):
    m = doc["mesh"]
    skin = next(p for p in m["parts"] if p["name"] == "face")["vertices"]
    if m["next_vertex"] != len(m["vertices"]) + 1 or any(
        row[0] != i for i, row in enumerate(m["vertices"], 1)
    ):
        raise ValueError("expected dense native vertex IDs")
    bridges = {}
    for start, side in _PATCHES:
        low = start + 88
        bridge = [
            f
            for _, f in m["faces"]
            if min(f) >= low and max(f) < low + 88 and min(f) < low + 44 <= max(f)
        ]
        if len(bridge) != 44:
            raise ValueError("expected unmodified B11 nostril loops")
        bridges[start] = bridge
    metrics = {}
    for start, side in _PATCHES:
        # Insert two exterior rings between the third and fourth existing loops.
        rows = m["vertices"][start - 1 : start + 759]
        scale = np.array([side, 1, 1]) * 1000
        base = np.array(rows)[:, 1:] * scale
        rings, cap = _patch(base)
        kept = np.concatenate([rings[:3], rings[5:]]).reshape(-1, 3)
        for v, point in zip(rows, np.vstack([kept, cap]) / scale):
            v[1:] = point.tolist()
        low = start + 88
        new = m["next_vertex"]
        for ring in rings[3:5]:
            for point in ring / scale:
                i = m["next_vertex"]
                skin.append(i)
                m["vertices"].append([i, *point.tolist()])
                m["next_vertex"] += 1
        for f in bridges[start]:
            for a, b in [(new, new + 44), (new + 44, low + 44)]:
                m["faces"].append(
                    [
                        m["next_face"],
                        [(a if i < low + 44 else b) + (i - low) % 44 for i in f],
                    ]
                )
                m["next_face"] += 1
            f[:] = [i if i < low + 44 else new + i - low - 44 for i in f]
        metrics[str(side)] = (rings[8].mean(0) * [side, 1, 1]).round(3).tolist()
    _blend(m)
    return {"opening_centres_mm": metrics, "added_quads": 176}


def _blend(m):
    # Relax the outer transition while holding the recess. Then correct
    # narrow triangle angles on both diagonals, including the floor.
    rows = m["vertices"]
    P = np.array(rows)[:, 1:] * 1000
    F = np.array([f for _, f in m["faces"]]) - 1
    x, y, z = P.T
    distance = (
        ((abs(x) - 11) / 12) ** 2 + ((y - 1643) / 12) ** 2 + ((z - 136) / 18) ** 2
    )
    w = np.clip(1.4 - distance, 0, 0.62)
    wing = (
        np.maximum(
            0,
            1
            - ((abs(x) - 15) / 9) ** 2
            - ((y - 1646) / 12) ** 2
            - ((z - 135) / 17) ** 2,
        )
        ** 2
    )
    for start, _ in _PATCHES:
        w[start - 1 + 6 * 44 : start - 1 + 760] = 0
        wing[start - 1 + 6 * 44 : start - 1 + 760] = 0
    ids = np.flatnonzero(w > 0)
    P[ids] += wing[ids, None] * np.column_stack(
        [2.2 * np.sign(x[ids]), np.full(len(ids), -0.35), np.full(len(ids), 5.0)]
    )
    i, j = F.ravel(), np.roll(F, -1, 1).ravel()
    keep = w[i] > 0
    i, j = i[keep], j[keep]
    n = np.bincount(i)[ids, None]
    for _ in range(14):
        average = np.column_stack([np.bincount(i, P[j, d])[ids] for d in range(3)]) / n
        P[ids] += w[ids, None] * (average - P[ids])
    for start, _ in _PATCHES:
        w[start - 1 : start + 759] = 1
    movable = w > 0
    relax_angles(P, F[movable[F].any(axis=1)], movable)
    ids = np.flatnonzero(movable)
    for i in ids:
        rows[i][1:] = (P[i] / 1000).tolist()
