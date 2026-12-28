"""Apply the B16 edge layout to a directory of B15-compatible native poses."""

import argparse
import json
from pathlib import Path

import numpy as np
from portrait_surface import relax_angles
from scipy.spatial import cKDTree

POSES = [
    "head",
    "blink25",
    "blink50",
    "blink75",
    "blink",
    "smile",
    "jaw",
    "combined",
    "raise",
    "frown",
]


def edges(q):
    return {
        (a, b): i
        for i, row in enumerate(q)
        for a, b in zip(row, np.roll(row, -1), strict=True)
    }


def symmetry(q):
    # Walk matching half edges on the skin. Coordinates can be asymmetric.
    link = edges(q)
    mirror = {1107: 1107, 1155: 1155}
    stack = [(1107, 1155)]
    seen = set()
    while stack:
        a, b = stack.pop()
        i = link[a, b]
        if i in seen:
            continue
        seen.add(i)
        row = q[i].tolist()
        other = q[link[mirror[b], mirror[a]], ::-1].tolist()
        row = np.roll(row, -row.index(a))
        other = np.roll(other, -other.index(mirror[a]))
        for v, w in zip(row, other, strict=True):
            if (
                310 <= v < 1500
                or 2101 <= v < 2473
                or 2691 <= v < 3127
                or 3345 <= v < 4046
            ) and v not in mirror:
                mirror[v] = w
        stack.extend(
            (v, w)
            for w, v in zip(row, np.roll(row, -1), strict=True)
            if v in mirror and w in mirror
        )
    return mirror


def inset(q, loop, source):
    """Duplicate an oriented closed cut twice. Middle edges form a regular loop."""
    link = edges(q)
    border = set(zip(loop, np.roll(loop, -1), strict=True))
    stack = [link[e] for e in border]
    inside = set()
    while stack:
        i = stack.pop()
        if i in inside:
            continue
        inside.add(i)
        for a, b in zip(q[i], np.roll(q[i], -1), strict=True):
            if (a, b) not in border:
                stack.append(link[b, a])
    if any(link[b, a] in inside for a, b in border):
        raise ValueError("invalid cut")
    start = len(source)
    source.extend(loop)
    source.extend(loop)
    middle = np.arange(start, start + len(loop))
    inner = middle + len(loop)
    remap = np.arange(start)
    remap[loop] = inner
    q[list(inside)] = remap[q[list(inside)]]
    for a, b in [(loop, middle), (middle, inner)]:
        q = np.vstack([q, np.c_[a, np.roll(a, -1), np.roll(b, -1), b]])
    return q, middle


def layout(q, count):
    """Connectivity only. All indices in the B15 adapter are zero based."""
    if count != 7884 or q.shape != (7878, 4):
        raise ValueError("expected the B15 base cage")
    q = q.copy()
    mirror = symmetry(q)
    source = list(range(count))
    for side in [lambda x: x, mirror.__getitem__]:
        # Collapse the four inset socket corners to simplify the brow fan.
        for a, b in [(1158, 1109), (1159, 1117), (1306, 1347), (1307, 1355)]:
            a, b = side(a), side(b)
            q = q[~((q == a).any(1) & (q == b).any(1))]
            q[q == a] = b
        # Split a six-way junction along opposite spokes at the nasal wing.
        v = side(887)
        new = len(source)
        source.append(v)
        mask = (q == v).any(1) & np.isin(q, [side(927), side(2694)]).any(1)
        if mask.sum() != 3:
            raise ValueError("unexpected nasal patch")
        q[mask] = np.where(q[mask] == v, new, q[mask])
        quad = [side(886), v, side(3941), new]
        if (quad[0], v) in edges(q):
            quad.reverse()
        q = np.vstack([q, quad])
    bands = {}
    for name, path in {
        "brow": [
            *range(1107, 1118),
            1160,
            1196,
            1230,
            1268,
            1308,
            *range(1355, 1344, -1),
        ],
        "muzzle": [
            *range(520, 527),
            *range(3897, 3963, 5),
            3961,
            *range(1035, 1030, -1),
        ],
    }.items():
        loop = path + [mirror[i] for i in path[-2:0:-1]]
        q, bands[name] = inset(q, loop, source)
    keep, idx = np.unique(q.ravel(), return_inverse=True)
    f = idx.reshape(-1, 4)
    if len(edges(f)) != 4 * len(f) or len(f) > 10000:
        raise ValueError("invalid topology")
    return (
        f,
        np.array(source)[keep],
        {n: np.searchsorted(keep, r) for n, r in bands.items()},
    )


def fit(rest, src, f, donor):
    xyz = rest[src].copy()
    x, y, z = xyz.T
    mask = ((abs(x) < 65) & (z > 78) & (y > -120) & (y < 46) & (src < 2101)) | (
        (src >= 3896) & (src < 4046)
    )
    mask |= (
        ((src >= 2101) & (src < 2157))
        | ((src >= 2755) & (src < 2811))
        | ((src >= 3409) & (src < 3497))
    )
    nose = (abs(x) < 22) & (y < -30) & (y > -49) & (z > 120)
    mask[nose] = False
    mask[(src == 887) | (src == 921)] = True
    # The two added nasal vertices follow the fixed nostril rim.
    mask[len(rest) - 8 : len(rest) - 6] = False
    a, b = f.ravel(), np.roll(f, -1, 1).ravel()
    degree = np.bincount(a)
    for _ in range(16):
        for c in xyz.T:
            c[mask] += 0.54 * (np.bincount(a, c[b]) / degree - c)[mask]
    # Arch the crossing above the nasal wings. Fade before the eyelids.
    bridge = np.exp(-((x / 21) ** 2) - ((y + 21) / 17) ** 2)
    brow = np.exp(-((x / 18) ** 2) - ((y - 21) / 16) ** 2)
    y[mask] += (
        6.6 * bridge * np.clip((-y - 13) / 7, 0, 1)
        - 2.8 * brow * np.clip((y - 10) / 10, 0, 1)
    )[mask]
    x[mask] += (
        np.sign(x)
        * np.clip((-y - 25) / 24, 0, 1)
        * 1.5
        * np.exp(-(((abs(x) - 29) / 14) ** 2) - ((y + 59) / 20) ** 2)
    )[mask]
    # Fit the relaxed cage to the donor's local surface.
    near = cKDTree(rest).query(xyz[mask], 8)[1]
    pts = rest[near]
    w = 1 / (1 + np.linalg.norm(pts - xyz[mask, None], axis=2) ** 2)
    local = np.concatenate(
        [pts[:, :, :2] - xyz[mask, None, :2], np.ones((*w.shape, 1))], axis=2
    )
    mat = local.transpose(0, 2, 1) * w[:, None, :]
    plane = np.linalg.solve(mat @ local + np.diag([0.06, 0.06, 0]), mat @ pts[:, :, 2:])
    xyz[mask, 2] = plane[:, 2, 0]
    # Retain ridges where averaging depth across a fold flattens the nose.
    # Intersect nearby front-facing donor triangles along the depth axis.
    area = mask & (y < -15) & (y > -108) & (abs(x) < 55)
    triangles = rest[donor[:, [[0, 1, 2], [2, 3, 0]]].reshape(-1, 3)]
    triangles = triangles[triangles[:, :, 2].mean(1) > 72]
    centers = triangles[:, :, :2].mean(1)
    ids = cKDTree(centers).query(xyz[area, :2], 32)[1]
    a0, a1, a2 = triangles[ids].transpose(2, 0, 1, 3)

    def det(u, v):
        return u[..., 0] * v[..., 1] - v[..., 0] * u[..., 1]

    u = a1 - a0
    v = a2 - a0
    dv = xyz[area, None] - a0
    scale = det(u, v)
    r = det(dv, v) / np.maximum(scale, 1e-9)
    s = det(u, dv) / np.maximum(scale, 1e-9)
    depth = a0[:, :, 2] + r * u[:, :, 2] + s * v[:, :, 2]
    valid = (
        (scale > 1e-9)
        & (r >= 0)
        & (s >= 0)
        & (r + s <= 1)
        & (abs(depth - xyz[area, None, 2]) < 9)
    )
    hit = np.where(valid, depth, -np.inf).max(1)
    xyz[area, 2] += 0.82 * np.where(np.isfinite(hit), hit - xyz[area, 2], 0)
    # Limit local depth spikes from projecting a sparse brow overhang.
    brow = mask & (xyz[:, 1] > 9) & (xyz[:, 1] < 31)
    for _ in range(3):
        depth = xyz[:, 2]
        depth[brow] += 0.50 * (np.bincount(a, depth[b]) / degree - depth)[brow]
    relax_angles(xyz, f, mask)
    return xyz, mask


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("poses", type=Path, help="B15 pose directory")
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/dunlin-b16"),
        help="output directory for ten B16 targets",
    )
    parser.add_argument(
        "--profile",
        type=Path,
        help="optional JSON list of mirrored center, radius and shift vectors in mm",
    )
    parser.add_argument(
        "--rest-only", action="store_true", help="read and write head.json only"
    )
    args = parser.parse_args()
    reference = (
        Path(__file__).resolve().parents[2] / "assets/built/dunlin-b15/head.json"
    )
    expected = json.loads(reference.read_text())["mesh"]
    args.out.mkdir(exist_ok=True, parents=True)
    for j, name in enumerate(POSES[:1] if args.rest_only else POSES):
        doc = json.loads(
            (args.poses / ((name if j < 8 else "head") + ".json")).read_text()
        )
        m = doc["mesh"]
        q = np.array([row for _, row in m["faces"]]) - 1
        p = np.array(m["vertices"])[:, 1:] * 1000 - [0, 1684, 0]
        if j == 0:
            if m["faces"] != expected["faces"] or m["parts"] != expected["parts"]:
                parser.error("source must retain B15 connectivity and part indices")
            original = q
            rest = p
            f, src, bands = layout(q, len(p))
            base, mask = fit(rest, src, f, q)
            topology = edges(f)
            for label, ring in bands.items():
                if not np.all(np.bincount(f.ravel())[ring] == 4) or any(
                    (a, b) not in topology
                    for a, b in zip(ring, np.roll(ring, 1), strict=True)
                ):
                    raise ValueError("broken template loop")
                print(label, len(ring), "regular vertices")
            if args.profile:
                # Apply the same rest offsets across all expressions.
                centerline = base.copy()
                centerline[:, 0] = abs(centerline[:, 0])
                for item in json.loads(args.profile.read_text()):
                    center, radius, shift = np.array(
                        [item[k] for k in ("center", "radius", "shift")], float
                    )
                    if radius.shape != (3,) or min(radius) <= 0:
                        raise ValueError("expected positive radii")
                    falloff = (
                        np.maximum(
                            0, 1 - np.sum(((centerline - center) / radius) ** 2, axis=1)
                        )
                        ** 2
                    )
                    offset = falloff[:, None] * shift
                    offset[:, 0] *= np.clip(base[:, 0] / 20, -1, 1)
                    base += offset
                relax_angles(base, f, mask)
            print(len(f), "quads", len(src), "vertices")
        if (
            not np.array_equal(q, original)
            or p.shape != rest.shape
            or m["parts"] != expected["parts"]
        ):
            raise ValueError("changed pose topology")
        delta = (p - rest)[src]
        a, b = f.ravel(), np.roll(f, -1, 1).ravel()
        for v in delta.T:
            v[mask] += 0.66 * (np.bincount(a, v[b]) / np.bincount(a) - v)[mask]
        xyz = base + delta
        if j >= 8:
            x, y, z = xyz.copy().T
            t = (
                np.exp(-(((abs(x) - 26) / 24) ** 2) - ((y - 20) / 13) ** 2)
                * np.clip((z - 95) / 22, 0, 1)
                * np.clip((y - 6) / 8, 0, 1)
            )
            xyz[:, 1] += t * (5 if j == 8 else -3)
            xyz[:, 2] += t * (1 if j == 8 else 2)
        if j:
            relax_angles(xyz, f, mask)
        for part in m["parts"]:
            part["vertices"] = (
                np.flatnonzero(np.isin(src + 1, part["vertices"])) + 1
            ).tolist()
        m["vertices"] = [
            [i, *v]
            for i, v in enumerate(((xyz + [0, 1684, 0]) / 1000).round(9).tolist(), 1)
        ]
        m["faces"] = [[i, v] for i, v in enumerate((f + 1).tolist(), 1)]
        m["next_face"] = len(f) + 1
        m["next_vertex"] = len(xyz) + 1
        doc["key"] = f"bb16ac01ab2210{int(bool(args.profile))}{j}"
        target = args.out / (name + ".json")
        if (
            target.is_symlink()
            or target.resolve().parent == args.poses.resolve()
            or (target.exists() and target.stat().st_nlink > 1)
        ):
            parser.error("would overwrite input or link")
        target.write_text(json.dumps(doc, separators=(",", ":"), allow_nan=False))


if __name__ == "__main__":
    main()
