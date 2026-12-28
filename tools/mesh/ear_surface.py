"""Fit paired ear patches to registered multi-view point and normal samples."""

import json

import numpy as np
from scipy.ndimage import gaussian_filter, map_coordinates
from scipy.spatial import cKDTree


def smooth(x):
    t = np.clip(x, 0, 1)
    return t * t * (3 - 2 * t)


def normals(p, f):
    a, b, c, d = p[f].transpose(1, 0, 2)
    n = np.zeros_like(p)
    np.add.at(n, f, np.cross(c - a, d - b)[:, None, :])
    return n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-8)


def diffuse(p, update):
    # Blur offsets in physical space so opposing sides of a thin fold move together.
    q = (p - [48, -45, -30]).T
    shape = (65, 96, 72)
    if (q < 0).any() or (q.T >= np.array(shape) - 1).any():
        raise ValueError("ear outside the adult portrait fitting volume")
    vox = np.rint(q).astype(int)

    def sample(weights):
        grid = np.zeros(shape)
        np.add.at(grid, tuple(vox), weights)
        return map_coordinates(gaussian_filter(grid, 1.7, truncate=3), q, order=1)

    return (
        np.stack([sample(v) for v in update.T], axis=1)
        / sample(np.ones(len(p)))[:, None]
    )


def fit_surface(coords, faces, ears, widths, height, path, relax_angles):
    cfg = json.loads(path.read_text())
    steps, weight, root = cfg["steps"], cfg["weight"], cfg["root_mm"]
    if not isinstance(cfg["preserve_outline"], bool):
        raise TypeError("preserve_outline must be boolean")
    if (
        not isinstance(steps, int)
        or not 1 <= steps <= 50
        or not 0 < weight <= 1
        or not 0 <= root <= 10
    ):
        raise ValueError("expected 1–50 steps, weight in (0,1] and root_mm in [0,10]")
    with np.load(path.parent / cfg["samples"], allow_pickle=False) as archive:
        views = cfg["views"]
        if (
            not isinstance(views, list)
            or len(set(views)) < 2
            or len(set(views)) != len(views)
        ):
            raise ValueError("need at least two distinct input views")
        samples = []
        for key in views:
            rows = archive[key]
            if (
                rows.ndim != 2
                or rows.shape[1] != 6
                or len(rows) < 3
                or not np.isfinite(rows).all()
                or not np.allclose(np.linalg.norm(rows[:, 3:], axis=1), 1, atol=0.002)
            ):
                raise ValueError(
                    f"{key}: expected finite XYZ samples with unit normals"
                )
            samples.append(rows)
    data = np.vstack(samples)
    # Use the same precision as the unfitted native document.
    coords[:] = (coords / 1000).round(9) * 1000
    coords[:, 1] -= height
    # A unit normal difference carries the same cost as a 2 mm displacement.
    scale = np.array([1, 1, 1, 2, 2, 2])
    tree = cKDTree(data * scale)
    patches = []
    for side in [1, -1]:
        ids = ears[coords[ears, 0] * side > 0]
        ring = np.minimum(np.arange(len(ids)) // widths[side] + 1, 41)
        mask = np.isin(faces, ids).any(axis=1)
        cut = np.setdiff1d(faces[mask], ids)
        ix = np.r_[ids, cut]
        flip = [side, 1, 1]
        p = coords[ix] * flip
        base = p.copy()
        lookup = np.full(len(coords), -1)
        lookup[ix] = np.arange(len(ix))
        f = lookup[faces[mask]]
        patches.append((ix, f, len(ids)))
        if side < 0:
            f = f[:, ::-1]
        a = f.ravel()
        b = np.roll(f, 1, axis=1).ravel()
        deg = np.bincount(a)

        def avg(v, a=a, b=b, deg=deg):
            return np.stack([np.bincount(a, r[b]) / deg for r in v.T], axis=1)

        ring = np.r_[ring, np.zeros(len(cut))]
        x, y, z = p.T
        free = smooth((ring - 3) / 11)
        strength = free * weight
        # Avoid forcing the cheek bridge to match a different skull.
        bridge = 1 - 0.97 * smooth((z - 12) / 8)
        strength *= bridge
        if cfg["preserve_outline"]:
            strength *= (
                smooth((z + 14) / 9)
                * smooth((17 - z) / 10)
                * smooth((y + 27) / 11)
                * smooth((21 - y) / 11)
            )
        else:
            strength *= smooth((y + 28) / 12)
        free = free * bridge
        for j in range(steps):
            n = normals(p, f)
            dist, idx = tree.query(np.c_[p, n] * scale)
            target = data[idx]
            dot = (n * target[:, 3:]).sum(1)
            diff = target[:, :3] - p
            norm = (diff * n).sum(1, keepdims=True) * n
            update = (0.72 * norm + 0.28 * diff) * (
                smooth((dot - 0.08) / 0.7) * smooth((7 - dist) / 4) * strength
            )[:, None]
            if (
                j == 0
                and np.count_nonzero((dist < 7) & (dot > 0.08) & (strength > 0))
                < len(ids) // 10
            ):
                raise ValueError("scan does not cover the ear")
            update = diffuse(p, update)
            p += 0.46 * update * free[:, None]
            p += 0.11 * (avg(p) - p) * free[:, None]
        x, y, z = base.T
        w = smooth((8 - z) / 12) * smooth(ring / 8) * (1 - smooth((ring - 5) / 10))
        p[:, 2] -= root * w * 0.30
        # Inner relief and lower cushion have separate masks so the return stays free.
        for u, v, rz, ry, delta in cfg.get("relief", []):
            if min(rz, ry) <= 0:
                raise ValueError("positive relief radii required")
            p[:, 0] += (
                delta
                * np.exp(-(((z - u) / rz) ** 2) - ((y - v) / ry) ** 2)
                * smooth((ring - 20) / 8)
            )
        if "cushion" in cfg:
            u, v, rz, ry, delta = cfg["cushion"]
            if min(rz, ry) <= 0:
                raise ValueError("positive cushion radii required")
            p[:, 0] += (
                delta
                * np.exp(-(((z - u) / rz) ** 2) - ((y - v) / ry) ** 2)
                * (2 * smooth((ring - 17) / 10) - 1)
                * smooth((ring - 6) / 10)
            )
        for _ in range(10):
            p += (
                0.52
                * (avg(p) - p)
                * (smooth((ring - 1) / 6) * smooth((z - 10) / 8))[:, None]
            )

        coords[ids] = p[: len(ids)] * flip
    x, y, z = coords.T
    pad = (
        np.exp(-(((z + 11) / 19) ** 2) - ((y - 2) / 32) ** 2)
        * smooth((26 - z) / 18)
        * smooth((53 - abs(y)) / 14)
    )
    x += (
        np.sign(x)
        * root
        * pad
        * smooth((abs(x) - 46) / 13)
        * (1 - smooth((abs(x) - 62) / 21))
    )
    # Relax after moving the adjacent scalp. Keep every scalp vertex fixed here.
    for ix, local_faces, count in patches:
        p = coords[ix]
        relax_angles(p, local_faces, np.arange(len(ix)) < count)
        coords[ix[:count]] = p[:count]
    coords[:, 1] += height
