"""Build a sparse Dunlin study from the B1 loft and B12 landmark loops."""

import argparse
import json
from pathlib import Path

import numpy as np
from portrait_surface import relax_angles
from scipy.spatial import cKDTree


def build(doc, source, blink, anatomical=False, pose="head"):
    m = doc["mesh"]
    p = np.array(m["vertices"])[:, 1:] * 1000 - [0, 1684, 0]
    f = np.array([q for _, q in m["faces"]]) - 1
    high = np.array(source["mesh"]["vertices"])[:, 1:] * 1000 - [0, 1684, 0]
    x, y, z = p.T
    ids = np.flatnonzero((z > 85) & (y > -115) & (y < 35) & (abs(x) < 64))
    target = high[(high[:, 2] > 80) & (abs(high[:, 1] + 35) < 85)]
    _, i = cKDTree(target * [2, 2, 1]).query(p[ids] * [2, 2, 1], 8)
    p[ids] += 0.84 * (target[i].mean(1) - p[ids])
    vertices = p.tolist()
    parts = ["face"] * 2380 + ["ear_mass"] * (len(p) - 2380)
    faces = []
    cut = set()

    def add(points, part="face"):
        start = len(vertices)
        vertices.extend(points.tolist())
        parts.extend([part] * len(points))
        return np.arange(start, len(vertices))

    # The B1 loft has four fewer vertices on rows that cross the ear cutouts.
    def patch(rows, cols, inset=False):
        grid = np.array(
            [
                [
                    r + k if k >= 0 else r + k + (48 if 988 <= r <= 1420 else 52)
                    for k in cols
                ]
                for r in rows
            ]
        )
        cut.update(grid[1:-1, 1:-1].ravel())
        ring = np.r_[grid[0, :-1], grid[:-1, -1], grid[-1, :0:-1], grid[:0:-1, 0]]

        if inset:
            corners = grid[[1, 1, -2, -2], [1, -2, -2, 1]]
            cut.difference_update(corners)
            ring[[0, 8, 14, 22]] = corners
        return ring

    def bridge(r, s, reverse=False):
        quads = np.c_[r, np.roll(r, -1), np.roll(s, -1), s]
        faces.extend((quads[:, ::-1] if reverse else quads).tolist())
        return s

    def cap(r, reverse=False, project=None):
        n = len(r) // 4
        grid = np.zeros((n + 1, n + 1), int)
        grid[0, :-1], grid[:-1, -1], grid[-1, :0:-1], grid[:0:-1, 0] = np.split(r, 4)
        xyz = np.array(vertices)[grid]
        q = xyz[1:-1, 1:-1]
        q[:] = np.array(vertices)[r].mean(0)
        for _ in range(90):
            q[:] = 0.25 * (
                xyz[:-2, 1:-1] + xyz[2:, 1:-1] + xyz[1:-1, :-2] + xyz[1:-1, 2:]
            )
        inner = q.reshape(-1, 3)
        grid[1:-1, 1:-1] = add(project(inner) if project else inner).reshape(
            n - 1, n - 1
        )
        quad = np.stack(
            [grid[:-1, :-1], grid[:-1, 1:], grid[1:, 1:], grid[1:, :-1]], 2
        ).reshape(-1, 4)
        faces.extend((quad[:, ::-1] if reverse else quad).tolist())

    def unit(v):
        return v / np.linalg.norm(v, axis=-1, keepdims=True)

    def globe(center, name):
        cache = {}
        for k in range(3):
            for side in [-3, 3]:
                for u in range(-3, 3):
                    for v in range(-3, 3):
                        loop = []
                        for du, dv in [(0, 0), (1, 0), (1, 1), (0, 1)]:
                            key = tuple(np.roll([side, u + du, v + dv], k))
                            if key not in cache:
                                cache[key] = add(
                                    center + 12.2 * unit(np.array([key])), name
                                )[0]
                            loop.append(cache[key])
                        faces.append(loop if side > 0 else loop[::-1])

    if anatomical:
        import portrait_flow as flow

        for row in (156, 1728):
            strip = np.arange(row, row + 52)
            cut.update(strip)
            bridge(strip - 52, strip + 52)
        flow.shape(p, high)
        vertices = p.tolist()
    for sign, start, eye in [(1, 45559, "eye_l"), (-1, 52257, "eye_r")]:
        rev = sign < 0
        r = patch(
            [1324, 1372, 1420, 1468, 1520, 1572, 1624],
            sign * np.arange(2, 11),
            anatomical,
        )
        if anatomical:
            flow.orbit(p, r, sign, high)
            for idx in r:
                vertices[idx] = p[idx].tolist()
        center = np.array([sign * 31.5, 0, 98.05])
        # Fourteen vertices on each lid. The two short corner edges span the opening.
        angle = (np.arange(28) - 10.5) * np.pi / 14
        h = np.sin(angle)
        t = np.cos(angle)
        u = t * (1 + 0.12 * h * h)
        edge = -1 + 0.65 * u
        v = edge + h * (4.5 - 0.6 * u) * (1 - 0.23 * u * u)
        seam = edge - 1.85 * (1 - u * u)
        yy = (1 - blink) * v + blink * (seam + np.sign(h) * (0.095 + 0.24 * t**8))
        xx = 11.55 * sign * u
        q = np.c_[xx, yy, np.sqrt(12.95**2 - xx * xx - yy * yy)]
        rim = q + np.c_[sign * 0.95 * t, h * (0.82 - 0.53 * blink), 1.7 + 0.28 * h]
        rim[:, 1] -= blink * (1.4 - 0.52 * t**6)
        outer = p[r] - center
        for k in [0.32, 0.61, 0.83, 1]:
            pos = outer * (1 - k) + rim * k
            if anatomical and k == 0.61:
                pos[:, 1] -= 0.16 * blink * np.maximum(h, 0) * np.maximum(t, 0)
            pos[:, 2] += np.sin(np.pi * k) * (
                1.9 - 3.1 * np.maximum(h, 0) * np.exp(-(((k - 0.61) / 0.18) ** 2))
            )
            r = bridge(r, add(center + pos), rev)
        # Support the wet margin. Without this loop the subdivided blink leaks.
        r = bridge(r, add(center + 0.52 * q + 0.48 * rim), rev)
        r = bridge(r, add(center + q), rev)
        # Share the upper lid travel across the two interior bands.
        for rest, travel in [(0.30, 0.010), (0.64, -0.007), (1.0, 0.0)]:
            k = rest + blink * travel * np.maximum(h[:, None], 0) ** 2
            direction = np.c_[sign * t, h, np.full_like(h, 0.1)]
            pos = (13.8 + 0.6 * k) * unit(unit(q) * (1 - k) + direction * k)
            r = bridge(r, add(center + pos), rev)
        for k in [2.0, 2.49]:
            pos = (
                14.5
                * np.c_[sign * t * np.sin(k), h * np.sin(k), np.full_like(h, np.cos(k))]
            )
            r = bridge(r, add(center + pos), rev)
        cap(r, rev, lambda v, center=center: center + 14.5 * unit(v - center))
        globe(center, eye)
        r = patch([1036, 1084, 1132, 1180], sign * np.arange(1, 5))
        # Sample B12's rim, throat and floor at twelve stations.
        for i, pt in enumerate(
            [
                [2.9, -46, 138],
                [8, -47, 136],
                [13, -47, 133],
                [18, -46, 130],
                [20, -42, 130],
                [20, -38, 133],
                [19, -33, 136],
                [14, -33, 143],
                [9, -33, 149],
                [3, -33, 152],
                [2.5, -38, 150],
                [2.8, -42, 145],
            ]
        ):
            vertices[r[i]] = (np.array(pt) * [sign, 1, 1]).tolist()
        for j in [3, 5, 7, 10, 14]:
            target = high[start - 1 + 44 * j : start - 1 + 44 * (j + 1)]
            ring = target[np.round(np.arange(12) * 44 / 12 + 4).astype(int) % 44]
            r = bridge(r, add(ring), rev)
        cap(r, rev)
    if anatomical:
        r = patch(
            [520, 572, 624, 676, 728, 780, 832, 884, 936, 988, 1036], range(-6, 7)
        )
        mouth = flow.lips(r, add, bridge, faces, high)
    else:
        r = patch([676, 728, 780, 832, 884, 936, 988], range(-6, 7))
        # Match the tooth arch with a wider grid across than through the lips.
        t = np.arange(36)
        u = np.cos((t - 15) * np.pi / 18)
        v = np.sin((t - 15) * np.pi / 18)
        a = np.interp(t, [0, 12, 18, 30, 36], [-1, 1, 1, -1, -1])
        b = np.interp(t, [0, 12, 18, 30, 36], [-1, -1, 1, 1, -1])
        for w, h, depth, curve, blend in [
            (27, 11, 139, 14, 0.45),
            (25, 6, 142, 16, 0.22),
            (23, 3.3, 143, 17, 0.12),
            (22, 0.72, 139, 15, 0.05),
            (20, 3.5, 131, 12, 0.2),
            (18, 7, 114, 5, 0.48),
            (17, 8, 100, 0, 1),
        ]:
            xx = u + (a - u) * blend
            yy = v + (b - v) * blend
            pts = np.c_[
                w * xx,
                -70
                + h * yy
                + (1 - blend) * (-2.1 * u * u - 0.65 * np.cos(3 * np.pi * u)),
                depth - curve * xx * xx,
            ]
            if depth > 100:
                pts[:, 1] += 2.1 * u**4
            r = bridge(r, add(pts))
        grid = np.zeros((7, 13), int)
        grid[0, :-1], grid[:-1, -1], grid[-1, :0:-1], grid[:0:-1, 0] = np.split(
            r, [12, 18, 30]
        )
        grid[1:-1, 1:-1] = add(
            np.array(
                [
                    [17 * i / 6, -70 + 8 * j / 3, 100]
                    for j in range(-2, 3)
                    for i in range(-5, 6)
                ]
            )
        ).reshape(5, 11)
        faces.extend(
            np.stack([grid[:-1, :-1], grid[:-1, 1:], grid[1:, 1:], grid[1:, :-1]], 2)
            .reshape(-1, 4)
            .tolist()
        )
    kept = f[~np.isin(f, list(cut)).any(1)]
    q = np.vstack([kept, faces])
    ids, q = np.unique(q.ravel(), return_inverse=True)
    q = q.reshape(-1, 4)
    xyz = np.array(vertices)[ids]
    names = np.array(parts)[ids]
    relax_angles(xyz, q, names == "face")
    if anatomical:
        flow.deform(xyz, np.searchsorted(ids, mouth), pose)
    m["vertices"] = [
        [i, *v]
        for i, v in enumerate(((xyz + [0, 1684, 0]) / 1000).round(9).tolist(), 1)
    ]
    m["faces"] = [[i, row] for i, row in enumerate((q + 1).tolist(), 1)]
    m["parts"] = [
        {
            "name": n,
            "vertices": (np.flatnonzero(names == n) + 1).tolist(),
            "parent": None,
            "relation": {"kind": "unique"},
            "color": None,
            "material": None,
        }
        for n in dict.fromkeys(names)
    ]
    m["next_face"] = len(q) + 1
    m["next_vertex"] = len(ids) + 1
    if len(q) != (4092 if anatomical else 4096) or len(ids) != len(q) + 6:
        raise ValueError(f"unexpected B1 patch boundaries {len(q)} {len(ids)}")
    return doc


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/dunlin-cage"),
        help="directory for rest and four blink targets (genos-debug/dunlin-cage)",
    )
    parser.add_argument(
        "--anatomical",
        action="store_true",
        help="build B14 with extra expression poses instead of B13",
    )
    args = parser.parse_args()
    assets = Path(__file__).resolve().parents[2] / "assets/built"
    base = assets / "dunlin-b1/head.json"
    source = assets / "dunlin-b12/head.json"
    args.out.mkdir(parents=True, exist_ok=True)
    print(base, base.stat().st_mtime, source, source.stat().st_mtime)
    high = json.loads(source.read_text())
    poses = ["head", "blink25", "blink50", "blink75", "blink"]
    if args.anatomical:
        poses.extend(["smile", "jaw", "combined"])
    for j, name in enumerate(poses):
        doc = build(
            json.loads(base.read_text()),
            high,
            j / 4 if j <= 4 else float(name == "combined"),
            args.anatomical,
            name,
        )
        doc["key"] = f"bb{14 if args.anatomical else 13}ac01ab22100{j}"
        target = args.out / (name + ".json")
        if (
            target.is_symlink()
            or (target.exists() and target.stat().st_nlink > 1)
            or target.resolve() in [base.resolve(), source.resolve()]
        ):
            parser.error("refusing to replace a linked file or source document")
        target.write_text(json.dumps(doc, separators=(",", ":"), allow_nan=False))
        print(target, len(doc["mesh"]["faces"]), "quads")


if __name__ == "__main__":
    main()
