"""B15 local cage refinement and reduced B10 ear transfer."""

import numpy as np
from portrait_flow import project
from portrait_surface import relax_angles


def template(m):
    p = np.array(m["vertices"])[:, 1:] * 1000 - [0, 1684, 0]
    ids = (
        np.array(next(part["vertices"] for part in m["parts"] if "ear" in part["name"]))
        - 1
    )
    slots = ids[p[ids, 0] > 0]
    if len(slots) != 5209:
        raise ValueError("expected 40 B10 bands and a 28x28 cap")
    # Retain alternate spokes, including the four boundary corners of the cap.
    rings = p[slots[:4480]].reshape(40, 112, 3)[:, ::2]
    grid = p[slots[4480:]].reshape(27, 27, 3)[1::2, 1::2]
    return rings, grid


def attach_ears(xyz, q, names, source):
    mask = names == "ear_mass"
    old = q[mask[q].any(1)]
    faces = q[~mask[q].any(1)].tolist()
    points = xyz.tolist()
    labels = names.tolist()

    def add(p, label="ear"):
        i = len(points)
        points.extend(p.tolist())
        labels.extend([label] * len(p))
        return np.arange(i, len(points))

    # Match the phase of the mirrored donor to each wound cut.
    shell, cap = template(source)
    for sign in [1, -1]:
        flip = np.array([sign, 1, 1])
        cut = old[xyz[old[:, 0], 0] * sign > 0]
        edges = set(zip(cut.ravel(), np.roll(cut, -1, 1).ravel(), strict=True))
        boundary = {i: j for i, j in edges if (j, i) not in edges}
        ring = [min(boundary)]
        for _ in range(27):
            ring.append(boundary[ring[-1]])
        if len(boundary) != 28 or boundary[ring[-1]] != ring[0]:
            raise ValueError("expected a 28-edge attachment")
        if sign < 0:
            ring.reverse()
        root = xyz[ring] * flip
        k = min(
            range(28), key=lambda j: np.sum((np.roll(root, j, 0) - shell[0, ::2]) ** 2)
        )
        r = np.roll(ring, k)
        start = len(faces)
        s = add(shell[3] * flip)
        # Two root edges meet four shell edges in each eight-sided patch.
        for j in range(0, 28, 2):
            border = np.r_[
                r[np.arange(j, j + 3) % 28], s[np.arange(j * 2 + 4, j * 2 - 1, -1) % 56]
            ]
            center = add(np.array(points)[border].mean(0, keepdims=True))[0]
            for a in range(0, 8, 2):
                faces.append([border[a - 1], border[a], border[a + 1], center])
        # Retain the roll and bowl. Halve the posterior rows to prevent
        # intersections near the lobe after reducing the spoke count.
        for layer in shell[[5, 7, 9, 11, 13, 15, *range(16, 40)]]:
            r, s = s, add(layer * flip)
            faces.extend(np.c_[r, np.roll(r, -1), np.roll(s, -1), s].tolist())
        grid = np.empty((15, 15), int)
        grid[0, :-1], grid[:-1, -1], grid[-1, :0:-1], grid[:0:-1, 0] = np.split(s, 4)
        grid[1:-1, 1:-1] = add(cap.reshape(-1, 3) * flip).reshape(13, 13)
        faces.extend(
            np.stack([grid[:-1, :-1], grid[:-1, 1:], grid[1:, 1:], grid[1:, :-1]], 2)
            .reshape(-1, 4)
            .tolist()
        )
        if sign < 0:
            faces[start:] = [f[::-1] for f in faces[start:]]
    ids, index = np.unique(np.array(faces).ravel(), return_inverse=True)
    p = np.array(points)[ids]
    names = np.array(labels)[ids]
    f = index.reshape(-1, 4)
    a, b = f.ravel(), np.roll(f, -1, 1).ravel()
    ears = np.flatnonzero(names == "ear").reshape(2, -1)
    w = np.zeros(len(p))
    w[ears[:, :70]] = 0.76
    w[ears[:, 70:182]] = 0.32
    w[a[(names[a] == "face") & (names[b] == "ear")]] = 0.45
    w[ears[:, 182:350]] = 0.16
    for _ in range(10):
        for v in p.T:
            v += w * (np.bincount(a, v[b]) / np.bincount(a) - v)
    relax_angles(p, f, (names == "ear") | (w > 0))
    return p, f, names


def cheeks(p, f, names, ids, high):
    # Route six columns from the lower orbit to the jaw. Turn two
    # medial strips under the lip instead of ending them at the nose.
    remove = np.zeros(len(f), bool)
    faces = []
    points = p.tolist()
    rows = [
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
        1324,
    ]
    for side in [1, -1]:
        grid = np.array(
            [
                [
                    i + j if side > 0 else i + (48 if i >= 988 else 52) - j
                    for j in range(4, 11)
                ]
                for i in rows
            ]
        )
        zone = np.isin(ids, grid[:, 2:]) | np.isin(ids, grid[10:])
        remove |= zone[f].all(1)
        # Four bottom edges and the lower two edges of the lip border.
        base = np.r_[
            grid[2:0:-1, 2],
            grid[0, 2:],
            grid[1:, -1],
            grid[-1, -2::-1],
            grid[-2:9:-1, 0],
            grid[10, 1],
            grid[10:2:-1, 2],
        ]
        edge = np.searchsorted(ids, base)
        assert len(edge) == 44 and np.array_equal(ids[edge], base)
        patch = np.zeros((17, 7, 3))
        patch[0, :-1], patch[:-1, -1], patch[-1, :0:-1], patch[:0:-1, 0] = np.split(
            p[edge], [6, 22, 28]
        )
        # Smooth the nasolabial turn and the two new poles at the chin.
        for _ in range(75):
            patch[1:-1, 1:-1] = 0.25 * (
                patch[2:, 1:-1] + patch[:-2, 1:-1] + patch[1:-1, 2:] + patch[1:-1, :-2]
            )
        inner = patch[1:-1, 1:-1].reshape(-1, 3)
        inner[:, 2] += 0.78 * (project(*inner[:, :2].T, high)[:, 2] - inner[:, 2])
        index = np.empty((17, 7), int)
        index[0, :-1], index[:-1, -1], index[-1, :0:-1], index[:0:-1, 0] = np.split(
            edge, [6, 22, 28]
        )
        index[1:-1, 1:-1] = np.arange(len(points), len(points) + 75).reshape(15, 5)
        points.extend(inner.tolist())
        tiles = np.stack(
            [index[:-1, :-1], index[:-1, 1:], index[1:, 1:], index[1:, :-1]], 2
        ).reshape(-1, 4)
        faces.extend(tiles if side > 0 else tiles[:, ::-1])
    q = np.vstack([f[~remove], faces])
    keep, idx = np.unique(q.ravel(), return_inverse=True)
    labels = np.r_[names, np.full(len(points) - len(p), "face")]
    coords = np.array(points)[keep]
    q = idx.reshape(-1, 4)
    a, b = q.ravel(), np.roll(q, -1, 1).ravel()
    w = np.zeros(len(coords))
    w[q[-192:]] = 0.42
    x, y, z = coords.T
    w[(y > -19) | ((abs(x) < 21) & (y > -47))] = 0
    for _ in range(6):
        for v in coords.T:
            v += w * (np.bincount(a, v[b]) / np.bincount(a) - v)
    x, y, z = coords.T
    reach = (
        np.clip((z - 76) / 18, 0, 1)
        * np.clip((-y - 8) / 15, 0, 1)
        * np.clip((y + 122) / 14, 0, 1)
    )
    reach *= np.clip((abs(x) - 18) / 9, 0, 1)
    loft = np.r_[ids, np.full(len(points) - len(ids), 9999)][keep] < 2380
    reach = np.where(loft & (labels[keep] == "face"), reach, 0)
    strength = np.maximum(np.where(w > 0, 0.88, 0), reach)
    strength[(y < -85) & (abs(x) < 29) & loft & (z > 105)] = 0.8
    mask = strength > 0
    coords[mask, 2] += strength[mask] * np.clip(
        project(*coords[mask, :2].T, high)[:, 2] - coords[mask, 2], -8, 8
    )
    return coords, q, labels[keep], keep
