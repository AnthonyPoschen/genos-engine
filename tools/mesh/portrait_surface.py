"""Geometry shared by native portrait builders. Only scan matching requires SciPy."""

import numpy as np


def smooth(t):
    t = np.clip(t, 0, 1)
    return t * t * (3 - 2 * t)


def normals(p, f):
    a, b, c, d = p[f].transpose(1, 0, 2)
    n = np.zeros_like(p)
    np.add.at(n, f, np.cross(c - a, d - b)[:, None, :])
    return n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-8)


def relax_angles(p, faces, movable):
    # Keep the root fixed during triangle-angle correction.
    tri = faces[:, [[0, 1, 2], [2, 3, 0], [1, 2, 3], [3, 0, 1]]].reshape(-1, 3)
    i, j, k = np.vstack([np.roll(tri, r, axis=1) for r in range(3)]).T

    def unit(v):
        length = np.linalg.norm(v, axis=1)[:, None]
        return v / length, length

    full = i, j, k
    for iteration in range(160):
        if iteration % 12 == 0:
            i, j, k = full
        a, la = unit(p[j] - p[i])
        b, lb = unit(p[k] - p[i])
        cs = np.sum(a * b, axis=1)[:, None]
        sel = cs[:, 0] > 0.981
        if not sel.any():
            if iteration % 12 == 0:
                break
            i, j, k = full
            continue
        if iteration % 12 == 0:
            i, j, k = i[sel], j[sel], k[sel]
            cs = cs[sel]
            a = a[sel]
            b = b[sel]
            la = la[sel]
            lb = lb[sel]
            sel = slice(None)
        ga = ((b - cs * a) / la)[sel]
        gb = ((a - cs * b) / lb)[sel]
        diff = (
            (cs[sel] - 0.980)
            / np.maximum(1e-9, ((ga + gb) ** 2 + ga**2 + gb**2).sum(1)[:, None])
            * 0.27
        )
        for ii, delta in [(i, ga + gb), (j, -ga), (k, -gb)]:
            ids = ii[sel]
            np.add.at(p, ids, delta * diff * movable[ids][:, None])


def load_samples(path, views):
    with np.load(path, allow_pickle=False) as archive:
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

    return np.vstack(samples)


def correspond(tree, samples, scale, points, n, workers=1):
    distance, index = tree.query(np.c_[points, n] * scale, workers=workers)
    target = samples[index]
    dot = (n * target[:, 3:]).sum(1)
    diff = target[:, :3] - points
    normal = (diff * n).sum(1, keepdims=True) * n
    return distance, dot, diff, normal
