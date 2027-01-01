"""Cut the B11 seam and turn both lips into one closed oral cavity."""

import numpy as np

_HALF = 18
_WIDTH = 28
_HEIGHT = 2 * _HALF + 1 - _WIDTH
_RINGS = 18


def _border():
    # Walk the grid counterclockwise from its lower left corner.
    w, h = _WIDTH, _HEIGHT
    loop = [(i, 0) for i in range(w)] + [(w, j) for j in range(h)]
    loop += [(i, h) for i in range(w, 0, -1)] + [(0, j) for j in range(h, 0, -1)]
    shift = h // 2
    return loop[-shift:] + loop[:-shift]


def _strip(mesh):
    # Opposing half-edges let us cross the old lip seam without relying
    # on contiguous face numbers after nose or orbit edits.
    edge = {}
    for idx, quad in mesh["faces"]:
        for i in range(4):
            a, b, c, d = quad[i:] + quad[:i]
            edge[a, b] = (idx, d, c)

    def walk(a, b):
        faces, left, right = [], [a], [b]
        for _ in range(_HALF):
            try:
                idx, a, b = edge[a, b]
            except KeyError as exc:
                raise ValueError("expected intact B11 lip seam") from exc
            faces.append(idx)
            left.append(a)
            right.append(b)
        return faces, left, right

    f, lo, hi = walk(10964, 10965)
    g, top, bottom = walk(10965, 10964)
    return set(f + g), lo[:0:-1] + bottom, hi[:0:-1] + top


def build(doc):
    """Mutate a static head once. Return diagnostic values in millimetres."""
    m = doc["mesh"]
    cut, lo, hi = _strip(m)
    loop = lo + hi[::-1]
    vertices = {v[0]: v for v in m["vertices"]}
    face_part = next(p for p in m["parts"] if p["name"] == "face")
    if (
        len(set(loop)) != len(loop)
        or len(cut) != 2 * _HALF
        or not set(loop) <= set(face_part["vertices"])
    ):
        raise ValueError("expected B11 mouth strip")
    low, high = np.array([[vertices[i][1:] for i in row] for row in (lo, hi)]) * 1000
    centre = (low + high) / 2
    if np.any(np.diff(centre[:, 0]) <= 0) or abs(centre[_HALF, 1] - 1614) > 5:
        raise ValueError("unexpected B11 seam position")
    # Retain the measured arch and soften the step at each corner.
    t = np.linspace(-1, 1, len(lo))
    weight = np.clip((1 - abs(t)) * 4, 0, 1)[:, None]
    half_gap = 0.31 + 0.17 * (1 - t * t)
    centre[:, 2] = np.minimum(high[:, 2], low[:, 2]) - 0.35
    centre[:, 1] = np.minimum(centre[:, 1], high[:, 1] - half_gap)
    delta = np.column_stack((np.zeros_like(t), half_gap, np.zeros_like(t)))
    low += weight * (centre - delta - low)
    high += weight * (centre + delta - high)
    start = np.vstack((low, high[::-1]))
    for i, pt in zip(loop, start):
        vertices[i][1:] = (pt / 1000).tolist()
    m["faces"] = [r for r in m["faces"] if r[0] not in cut]

    def vertex(point):
        i = m["next_vertex"]
        m["next_vertex"] += 1
        m["vertices"].append([i, *(point / 1000).tolist()])
        face_part["vertices"].append(i)
        return i

    def quad(*ids):
        m["faces"].append([m["next_face"], list(ids)])
        m["next_face"] += 1

    def rear(i, j):
        u = 2 * i / _WIDTH - 1
        v = 2 * j / _HEIGHT - 1
        return np.array(
            [
                20 * u * (1 - 0.19 * v * v),
                1614 + 9 * v * (1 - 0.24 * u * u),
                92 + 4 * (u * u + v * v),
            ]
        )

    border = _border()
    end = np.array([rear(*ij) for ij in border])
    for k in range(1, _RINGS + 1):
        s = k / _RINGS
        # Hold the aperture for the wet lip, then expand the vault.
        blend = s * s * (3 - 2 * s)
        points = start + (end - start) * [blend, blend, s * (0.63 + 0.37 * s)]
        ring = [vertex(pt) for pt in points]
        for j in range(len(loop)):
            quad(loop[j - 1], loop[j], ring[j], ring[j - 1])
        loop = ring
    grid = dict(zip(border, loop))
    for i in range(1, _WIDTH):
        for j in range(1, _HEIGHT):
            grid[i, j] = vertex(rear(i, j))
    for i in range(_WIDTH):
        for j in range(_HEIGHT):
            quad(grid[i, j], grid[i + 1, j], grid[i + 1, j + 1], grid[i, j + 1])
    return {
        "mouth_width_mm": float(np.ptp(centre[:, 0])),
        "mouth_depth_mm": float(centre[_HALF, 2] - 92),
        "lip_gap_mm": float(high[_HALF, 1] - low[_HALF, 1]),
        "mouth_quads": _RINGS * len(loop) + _WIDTH * _HEIGHT,
    }


def open_jaw(doc, amount):
    """Pose a fresh copy of the built rest head. A full pose rotates six degrees."""
    if not 0 <= amount <= 1:
        raise ValueError("expected jaw opening in [0,1]")
    if not amount:
        return
    m = doc["mesh"]
    # Recover the aperture from its first return quad.
    by_id = dict(m["faces"])
    n = 4 * _HALF + 2
    first = next(
        (
            i - _HALF
            for i, q in m["faces"]
            if q[1] == 10964 and by_id.get(i + n // 2, [None, None])[1] == 10965
        ),
        None,
    )
    if first is None:
        raise ValueError("build the oral cavity first")
    v = m["vertices"]
    index = {r[0]: i for i, r in enumerate(v)}
    p = np.array([r[1:] for r in v]) * 1000
    x, y, z = p.T
    w = np.clip((1620 - y) / 16, 0, 1)
    initial = w.copy()
    fixed = np.zeros(len(v), bool)
    for k in range(_RINGS + 1):
        for i, (_, j) in enumerate(_border()):
            a = index[by_id[first + max(0, k - 1) * n + i][1 if k == 0 else 2]]
            side = np.sin(
                (np.pi / 2) * min(i, n - 1 - i, abs(i - n // 2 + 0.5) - 0.5) / _HALF
            )
            value = 0.5 + (0.5 if i < n // 2 else -0.5) * side
            w[a] = value + (1 - j / _HEIGHT - value) * k / _RINGS
            fixed[a] = True
    for i in range(_WIDTH):
        for j in range(_HEIGHT):
            for a, h in zip(
                by_id[first + n * _RINGS + i * _HEIGHT + j], (j, j, j + 1, j + 1)
            ):
                w[index[a]] = 1 - h / _HEIGHT
                fixed[index[a]] = True
    # Diffuse jaw influence through the cheeks, never across the lip gap.
    q = np.array([[index[i] for i in row] for _, row in m["faces"]])
    mask = (abs(x) < 46) & (abs(y - 1614) < 16) & (z > 88) & ~fixed
    a, b = q.ravel(), np.roll(q, 1, axis=1).ravel()
    a, b = a[mask[a]], b[mask[a]]
    strength = 1 / np.linalg.norm(p[a] - p[b], axis=1) ** 2
    count = np.bincount(a, strength, minlength=len(v))
    for _ in range(90):
        w[mask] = np.bincount(a, strength * w[b], minlength=len(v))[mask] / count[mask]
    # Feather the diffusion boundary into the unmodified cheek.
    t = np.clip((46 - abs(x)) / 14, 0, 1)
    t = t * t * (3 - 2 * t)
    w[mask] = (w * t + initial * (1 - t))[mask]
    w *= np.clip((y - 1515) / 48, 0, 1) * np.clip((z - 24) / 60, 0, 1)
    # Detached teeth and tongue have their own motion.
    for part in m["parts"]:
        if part["name"] in ("teeth_upper", "teeth_lower", "tongue"):
            w[[index[a] for a in part["vertices"]]] = 0
    angle = w * amount * np.deg2rad(6)
    c, s = np.cos(angle), np.sin(angle)
    y, z = y - 1644, z - 45
    p[:, 1] = 1644 + c * y - s * z
    p[:, 2] = 45 + s * y + c * z
    for i in np.flatnonzero(angle):
        v[i][1:] = (p[i] / 1000).tolist()
