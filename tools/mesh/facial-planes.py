"""Build three low-poly head studies with shared face order. Distances in mm."""

import argparse
import json
from pathlib import Path

import character_planes
import numpy as np
from portrait_surface import relax_angles
from quad_planes import flatten

# Height, half width, side rise, rear depth, nine front plane stations.
ROWS = [
    (-195, 62, 0, -52, [62, 61, 59, 55, 49, 41, 30, 17, 6]),
    (-157, 59, 1, -44, [72, 71, 69, 65, 60, 52, 40, 27, 12]),
    (-130, 57, 8, -40, [85, 84, 81, 76, 69, 58, 46, 32, 16]),
    (-122, 58, 14, -39, [113, 111, 104, 92, 80, 67, 53, 36, 20]),
    (-116, 60, 19, -38, [131, 129, 121, 108, 91, 76, 60, 40, 21]),
    (-108, 62, 21, -37, [140, 139, 134, 119, 101, 82, 64, 44, 23]),
    (-97, 63, 18, -38, [139, 138, 134, 124, 109, 90, 70, 47, 24]),
    (-88, 64, 15, -39, [135, 134, 131, 124, 113, 94, 74, 49, 26]),
    (-79, 65, 11, -40, [138, 137, 134, 126, 115, 98, 79, 51, 27]),
    (-71, 66, 8, -41, [142, 141, 136, 128, 118, 101, 82, 54, 28]),
    (-62, 67, 5, -43, [141, 140, 135, 129, 120, 104, 86, 57, 29]),
    (-54, 68, 3, -45, [139, 137, 133, 129, 121, 107, 90, 59, 30]),
    (-46, 69, 1, -48, [140, 136, 130, 125, 121, 110, 93, 62, 31]),
    (-39, 70, 0, -50, [149, 143, 132, 124, 120, 112, 95, 64, 32]),
    (-32, 71, 0, -53, [154, 148, 135, 124, 121, 114, 98, 67, 33]),
    (-22, 72, 0, -56, [148, 139, 128, 123, 121, 116, 104, 72, 34]),
    (-14, 73, 0, -59, [141, 132, 121, 117, 117, 113, 104, 73, 34]),
    (-6, 74, 0, -61, [135, 126, 117, 112, 111, 109, 98, 71, 33]),
    (2, 75, 0, -63, [131, 124, 117, 110, 109, 105, 94, 68, 32]),
    (10, 76, 0, -64, [133, 131, 130, 127, 124, 118, 99, 70, 32]),
    (19, 77, 0, -65, [135, 135, 135, 133, 129, 122, 105, 74, 32]),
    (34, 77, 0, -65, [132, 132, 131, 129, 125, 118, 104, 75, 31]),
    (53, 75, 0, -62, [123, 123, 122, 120, 116, 109, 95, 69, 30]),
    (72, 69, 0, -53, [114, 113, 112, 109, 104, 97, 84, 62, 29]),
    (88, 57, 0, -40, [101, 100, 98, 95, 90, 84, 73, 54, 28]),
    (100, 38, 0, -19, [79, 78, 77, 75, 71, 66, 56, 44, 29]),
]


def loft(character=False):
    half = []
    for i, (y, width, rise, back, z) in enumerate(ROWS):
        x = np.array([0, 9, 18, 28, 38, 48, 58, 67, 73]) * width / 73
        if i in (12, 13, 14, 15, 16, 17, 18):
            x[:4] = [0, 8, 19, 28]
        t = np.linspace(0, np.pi / 2, 9)[1:]
        rear = np.c_[
            width * np.cos(t),
            y + rise * np.cos(t) ** 2,
            z[-1] + (back - z[-1]) * np.sin(t),
        ]
        half.append(np.vstack([np.c_[x, y + rise * (x / width) ** 1.7, z], rear]))
    half = np.array(half)
    # Taper the neck, keep the angle of the jaw ahead of the throat.
    half[:4, :, 0] *= np.array([0.94, 0.81, 0.76, 0.88])[:, None]
    half[16, :7, 1] += [0, 2, -1, -3, -3, -2, 1]
    half[19, :7, 1] += [2, 0, 1, 3, 5, 5, 2]
    half[20, :7, 1] += [1, 0, 2, 5, 6, 6, 4]
    half[19, :7, 2] += [0, 0, 1, 3, 4, 4, 6]
    half[20, :7, 2] += [0, 0, 1, 2, 2, 1, 2]
    half[15:17, 3:7, 2] += [1, 1.5, 1, 0]
    half[6:16, 4, 0] = [31, 33, 34, 35, 34, 32, 30, 29, 30, 33]
    half[6:16, 4, 2] += [6, 3, 2, 1, 2, 3, 4, 4, 3, 2]
    half[7:16, 6:13, 0] += np.outer(
        [1, 2, 3, 4, 4, 3, 2, 1, 0], [0, 0.5, 1, 1, 1, 0.7, 0.3]
    )
    half[11:19, 8:11, 0] -= [2, 1, 0]
    if character:
        character_planes.planes(half)
    return np.concatenate([half, half[:, -2:0:-1] * [-1, 1, 1]], 1)


def grid_faces(g):
    return np.stack([g[:-1, :-1], g[:-1, 1:], g[1:, 1:], g[1:, :-1]], 2).reshape(-1, 4)


def border(g):
    return np.r_[g[0, :-1], g[:-1, -1], g[-1, :0:-1], g[:0:-1, 0]]


def build(profile, donor, character=False):
    points = loft(character).reshape(-1, 3).tolist()
    labels = ["face"] * len(points)
    grid = np.arange(len(points)).reshape(-1, 32)
    tiles = grid_faces(np.c_[grid, grid[:, 0]]).reshape(-1, 32, 4)
    kept = np.ones(tiles.shape[:2], bool)
    faces = []

    def add(pts, label="face"):
        start = len(points)
        points.extend(pts.tolist())
        labels.extend([label] * len(pts))
        return np.arange(start, len(points))

    def emit(q, side=1):
        faces.extend((q if side > 0 else q[:, ::-1]).tolist())

    def patch(lo, hi, a, b, side=1):
        cols = side * np.arange(a, b + 1)
        kept[lo:hi, np.minimum(cols[:-1], cols[1:])] = False
        return border(grid[lo : hi + 1, cols])

    def band(r, pts, side=1, label="face"):
        s = add(pts, label)
        emit(np.c_[r, np.roll(r, -1), np.roll(s, -1), s], side)
        return s

    def cap(r, w, h, side=1, label="face", bulge=0):
        g = np.zeros((h + 1, w + 1), int)
        g[0, :-1], g[:-1, -1], g[-1, :0:-1], g[:0:-1, 0] = np.split(
            r, [w, w + h, 2 * w + h]
        )
        xyz = np.array(points)[g]
        q = xyz[1:-1, 1:-1]
        q[:] = np.array(points)[r].mean(0)
        for _ in range(70):
            q[:] = (
                xyz[2:, 1:-1] + xyz[:-2, 1:-1] + xyz[1:-1, :-2] + xyz[1:-1, 2:]
            ) * 0.25
        if bulge:
            q[:, :, 1] += bulge * np.outer(
                np.sin(np.arange(1, h) * np.pi / h), np.sin(np.arange(1, w) * np.pi / w)
            )
        g[1:-1, 1:-1] = add(q.reshape(-1, 3), label).reshape(h - 1, w - 1)
        emit(grid_faces(g), side)

    cap(np.roll(grid[-1], 4), 8, 8, bulge=11)
    cap(np.roll(grid[0], 4), 8, 8, -1)
    for side in [1, -1]:
        flip = np.array([side, 1, 1])
        if character:
            character_planes.orbit(side, patch, band, cap, add, emit)
        else:
            r = patch(16, 19, 1, 6, side)
            angle = (np.arange(16) - 6.5) * np.pi / 8
            u, v = np.cos(angle), np.sin(angle)
            for w, h, z, curve in [
                (21, 11, 121, 6),
                (17, 8.5, 120, 7),
                (14, 5.8, 120, 8),
                (12, 4.8, 117, 8),
            ]:
                y = -1 + 0.8 * u + h * v * (1 - 0.25 * u * u)
                layer = np.c_[31.5 + w * u, y, z - curve * u * u - 2 * u + 1.7 * v]
                r = band(r, layer * flip, side)
            cap(r, 6, 2, side, "lens")
            # Bow the five interior vertices of the fixed eye patch.
            for j in range(5):
                points[-5 + j][2] += 2 - 0.25 * (j - 2) ** 2
        r = patch(12, 14, 0, 2, side)
        angle = (np.arange(8) - 3) * np.pi / 4
        u, v = np.cos(angle), np.sin(angle)
        for w, h, z in [(7, 3.6, 140), (4.5, 1.9, 139), (3.8, 1.8, 136)]:
            layer = np.c_[10 + w * u, -41 + h * v, z - 4 * u + 5.6 * v]
            r = band(r, layer * flip, side)
        cap(r, 2, 2, side)
        r = patch(11, 18, 8, 11, side) if character else patch(12, 18, 8, 10, side)
        # Keep evenly spaced spokes from the B10 fit, including the four bowl corners.
        shell, interior = donor
        root = np.array(points)[r] * flip
        phase = min(
            range(len(r)), key=lambda k: np.sum((np.roll(root, k, 0) - shell[0]) ** 2)
        )
        r = np.roll(r, phase)
        layers = (
            [4, 9, 13, 16, 19, 21, 24, 27, 31, 35, 39]
            if character
            else [5, 12, 17, 20, 22, 25, 30, 39]
        )
        for layer in shell[layers]:
            r = band(r, layer * flip, side, "ear")
        size = len(r) // 4
        g = np.empty((size + 1, size + 1), int)
        g[0, :-1], g[:-1, -1], g[-1, :0:-1], g[:0:-1, 0] = np.split(r, 4)
        g[1:-1, 1:-1] = add(interior.reshape(-1, 3) * flip, "ear").reshape(
            size - 1, size - 1
        )
        emit(grid_faces(g), side)
    if character:
        character_planes.muzzle(patch, band, cap)
    else:
        r = patch(6, 12, -4, 4)
        a = (np.arange(28) - 11) * np.pi / 14
        u, v = np.cos(a), np.sin(a)
        for w, h, z, curve in [
            (30, 19, 136, 14),
            (26, 10, 140, 14),
            (24, 4, 142, 16),
            (22, 1.1, 140, 14),
        ]:
            pts = np.c_[
                w * u,
                -70
                + h * v
                - 0.8 * u * u
                + 0.85 * np.maximum(v, 0) * np.exp(-(((abs(u) - 0.27) / 0.21) ** 2)),
                z - curve * u * u,
            ]
            if h == 4:
                pts[:, 2] += np.where(v < 0, 0.2, 1) * v**2
                pts[:, 1] += np.maximum(v, 0) * 1.2
            r = band(r, pts)
        cap(np.roll(r, 2), 12, 2)
    q = np.vstack([tiles[kept], faces])
    # The two nasal patches meet on three midline vertices.
    # Replace the shared line with a narrow two-column bridge.
    center = grid[12:15, 0]
    right = np.array(points)[center]
    right[:, 0] = [2.4, 2.1, 3.5]
    right[:, 1] = [-45, -39, -32]
    right[:, 2] = [139, 147, 152]
    left = right * [-1, 1, 1]
    p0 = np.array(points)
    for i, pt in zip(center, right, strict=True):
        points[i] = pt.tolist()
    other = add(left)
    on_left = p0[q, 0].mean(1) < 0
    for i, k in zip(center, other, strict=True):
        q[on_left[:, None] & (q == i)] = k
    mid = add(np.array([[0, -44, 141], [0, -39, 148], [0, -33, 154]]))
    edge = set(zip(q.ravel(), np.roll(q, 1, 1).ravel(), strict=True))
    (bottom,) = [
        k
        for a, k in edge
        if a == other[0]
        and (k, center[0]) in edge
        and k not in center
        and k not in other
    ]
    (top,) = [
        k
        for a, k in edge
        if a == center[-1]
        and (k, other[-1]) in edge
        and k not in center
        and k not in other
    ]
    q = np.vstack(
        [
            q,
            grid_faces(np.c_[other, mid, center]),
            [other[0], bottom, center[0], mid[0]],
            [center[-1], top, other[-1], mid[-1]],
        ]
    )
    ids, index = np.unique(q.ravel(), return_inverse=True)
    f = index.reshape(-1, 4)
    p = np.array(points)[ids]
    names = np.array(labels)[ids]
    a, b = f.ravel(), np.roll(f, -1, 1).ravel()
    # Blend root and corner transitions without moving the vermilion.
    w = np.zeros(len(p))
    w[a[(names[a] == "face") & (names[b] == "ear")]] = 0.43
    w[(names == "ear")] = 0.025 if character else 0.12
    for _ in range(4):
        for v in p.T:
            v += w * (np.bincount(a, v[b]) / np.bincount(a) - v)
    x, y, z = p.copy().T
    w = np.zeros(len(p))
    # Feather across the zygomatic transition without dragging the lip rim.
    fade = np.clip
    cheek = (
        fade((abs(x) - 20) / 21, 0, 1)
        * fade((-y - 6) / 27, 0, 1)
        * fade((y + 118) / 30, 0, 1)
    )
    temple = fade((abs(x) - 43) / 19, 0, 1) * fade((31 - abs(y)) / 21, 0, 1)
    chin = (
        fade((-y - 82) / 16, 0, 1)
        * fade((y + 118) / 20, 0, 1)
        * fade((z - 98) / 27, 0, 1)
    )
    w = (names == "face") * np.maximum.reduce(
        [cheek * 0.74, temple * 0.42, chin * 0.37]
    )
    for _ in range(9):
        for v in p.T:
            v += w * (np.bincount(a, v[b]) / np.bincount(a) - v)
    x, y, z = p.copy().T
    if character:
        # Blend the orbit into the brow and soften the outer muzzle.
        w = np.zeros(len(p))
        # Relax the outer two rings only. Each eye has five lid rings.
        mouth = np.flatnonzero(names == "mouth")
        lids = np.flatnonzero(names == "lid").reshape(2, 5, 20)
        w[mouth[: 2 * 36]] = 0.4
        w[lids[:, :2]] = 0.4
        w[(names == "face") & (abs(x) > 19) & (z > 38) & (y < 32) & (y > -110)] = 0.55
        for _ in range(4):
            for v in p.T:
                v += w * (np.bincount(a, v[b]) / np.bincount(a) - v)
        character_planes.shape(p, profile)
    else:
        if profile == "broad":
            t = np.exp(-(((y + 91) / 42) ** 2))
            p[:, 0] += x * t * 0.15
            p[:, 2] += np.exp(-(((y + 100) / 29) ** 2)) * np.clip(z / 120, 0, 1) * 7
        if profile == "long":
            p[:, 1] *= 1.09
            p[:, 0] *= 0.94 - 0.11 * np.exp(-(((y + 100) / 37) ** 2))
            p[:, 2] -= 4 * np.exp(-(((y - 16) / 14) ** 2)) * np.clip(z / 120, 0, 1)
    relax_angles(p, f, np.ones(len(p), bool))
    p = flatten(p, f, 9, maxiter=1600 if character else 500)
    return p, f, names


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out", type=Path, default=Path("genos-debug/planes"), help="output directory"
    )
    parser.add_argument(
        "--character", action="store_true", help="build the B18 character variants"
    )
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    base = Path(__file__).resolve().parents[2] / "assets/built/dunlin-b16/head.json"
    mesh = json.loads((base.parents[1] / "dunlin-b10/second.json").read_text())["mesh"]
    points = np.array(mesh["vertices"])[:, 1:] * 1000 - [0, 1684, 0]
    ear = np.array(next(v["vertices"] for v in mesh["parts"] if "ear" in v["name"])) - 1
    pts = points[ear[points[ear, 0] > 0]]
    donor = (
        pts[:4480].reshape(40, 112, 3)[:, ::7],
        pts[4480:].reshape(27, 27, 3)[6::7, 6::7],
    )
    if args.character:
        spokes = np.rint(np.arange(20) * 112 / 20).astype(int)
        interior = np.rint(np.arange(1, 5) * 28 / 5).astype(int) - 1
        donor = (
            pts[:4480].reshape(40, 112, 3)[:, spokes],
            pts[4480:].reshape(27, 27, 3)[np.ix_(interior, interior)],
        )
    for j, name in enumerate(["head", "broad", "long"]):
        p, f, names = build(name, donor, args.character)
        doc = json.loads(base.read_text())
        m = doc["mesh"]
        m["vertices"] = [
            [i, *v]
            for i, v in enumerate(((p + [0, 1684, 0]) / 1000).round(9).tolist(), 1)
        ]
        m["faces"] = [[i, row] for i, row in enumerate((f + 1).tolist(), 1)]
        m["parts"] = [
            dict(
                m["parts"][0],
                name=n,
                vertices=(np.flatnonzero(names == n) + 1).tolist(),
            )
            for n in dict.fromkeys(names)
        ]
        m["next_face"] = len(f) + 1
        m["next_vertex"] = len(p) + 1
        doc["key"] = f"bb18ac01ab22100{j}" if args.character else f"bb17ac01ab22100{j}"
        target = args.out / (name + ".json")
        if (
            target.is_symlink()
            or (target.exists() and target.stat().st_nlink > 1)
            or target.resolve() == base.resolve()
        ):
            parser.error("refusing to replace source or link")
        target.write_text(json.dumps(doc, separators=(",", ":"), allow_nan=False))
        print(name, len(p), len(f))


if __name__ == "__main__":
    main()
