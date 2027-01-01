"""Fit a registered, unrigged Dunlin-compatible native portrait to a multi-view scan."""

import argparse
import json
import re
from pathlib import Path

import numpy as np
from portrait_surface import correspond, load_samples, normals, relax_angles, smooth
from scipy.sparse import diags
from scipy.spatial import cKDTree


def match_profile(points, faces, ids, profile):
    """Apply a smooth centreline correction from registered profile heights in mm."""
    if len(profile) < 3:
        raise ValueError("expected at least three profile sections")
    heights, target = np.asarray(sorted((float(y), z) for y, z in profile.items())).T
    first, second = faces.ravel(), np.roll(faces, 1, axis=1).ravel()
    y, z = points[:, 1:].T
    front = []
    for h in heights:
        hit = (y[first] <= h) & (y[second] > h)
        i, j = first[hit], second[hit]
        if not len(i):
            raise ValueError("profile outside the head")
        front.append(np.max(z[i] + (h - y[i]) * (z[j] - z[i]) / (y[j] - y[i])))
    x, y, z = points[ids].T
    kernel = np.exp(-0.5 * ((y[:, None] - heights) / 3.6) ** 2)
    residual = kernel @ (target - front) / np.maximum(kernel.sum(1), 1)
    points[ids, 2] += (
        residual * np.exp(-((x / 14) ** 2)) * np.clip((z - 118) / 10, 0, 1)
    )


def fit(doc, cfg, samples, amount, profile):
    steps = cfg["steps"]
    if not isinstance(steps, int) or not 1 <= steps <= 50 or not 0 < amount <= 1:
        raise ValueError("use 1–50 steps and 0 < amount <= 1")
    if doc["format"] != "genos-mesh-document" or doc["version"] != 1:
        raise ValueError("expected version 1 mesh document")
    m = doc["mesh"]
    for obj, allowed in [
        (doc, {"format", "version", "mesh", "key"}),
        (m, {"vertices", "faces", "parts", "next_face", "next_vertex", "selection"}),
    ]:
        for key, value in obj.items():
            if key not in allowed and value:
                raise ValueError(f"unsupported data: {key}")
    if any(i != j for j, (i, *_) in enumerate(m["vertices"], 1)):
        raise ValueError("expected consecutive one-based vertices")
    points = np.array(m["vertices"], dtype=float)[:, 1:] * 1000
    faces = np.array([q for _, q in m["faces"]]) - 1
    (region,) = [p for p in m["parts"] if p["name"] == "face"]
    skin = np.array(region["vertices"]) - 1
    if (
        points.shape[1] != 3
        or faces.shape[1] != 4
        or min(skin.min(), faces.min()) < 0
        or max(skin.max(), faces.max()) >= len(points)
        or len(np.unique(skin)) != len(skin)
    ):
        raise ValueError("invalid quad portrait")
    if any(
        np.intersect1d(skin + 1, p["vertices"]).size
        for p in m["parts"]
        if p is not region
    ):
        raise ValueError("face overlaps another part")
    x, y, z = points[skin].T
    x = abs(x)
    radius = np.hypot((x - 31.5) / 16, (y - 1684) / 10)
    weight = (
        smooth(
            (np.sqrt((x - 31.5) ** 2 + (y - 1684) ** 2 + (z - 98.05) ** 2) - 14) / 11
        )
        * smooth((76 - x) / 24)
        * smooth((y - 1560) / 22)
        * smooth((1750 - y) / 32)
        * smooth((z - 55) / 39)
        * smooth((radius - 1.14) / 1.05)
    )
    ids = skin[weight > 0]
    w = weight[weight > 0, None]
    start = points[ids].copy()
    if len(ids) < 100:
        raise ValueError("face outside registration")
    tree = cKDTree(start)
    dist = tree.sparse_distance_matrix(tree, 8, output_type="coo_matrix").tocsr()

    scale = np.array([1, 1, 1, 2.8, 2.8, 2.8])
    target = cKDTree(samples * scale)
    x, y, z = start.T
    mouth = smooth((33 - abs(x)) / 11) * np.exp(-(((y - 1614) / 13) ** 2))
    lift, curve = cfg["lip_arc"]
    points[ids, 1] += mouth * (lift - curve * x * x)
    for step in range(steps):
        if step in (0, 6):
            kernel = dist.copy()
            kernel.data = smooth((8 - kernel.data) / 3) * np.exp(
                -0.5 * (kernel.data / (3.1 if step == 0 else 1.75)) ** 2
            )
            kernel = diags(1 / np.asarray(kernel.sum(1)).ravel()) @ kernel
        p = points[ids]
        n = normals(points, faces)[ids]
        d, dot, diff, normal = correspond(target, samples, scale, p, n, workers=4)
        if step == 0 and np.mean((d < 18) & (dot > 0.02)) < 0.6:
            raise ValueError("poor scan overlap")
        update = (0.76 * normal + 0.24 * diff) * (
            smooth((dot - 0.02) / 0.75) * smooth((18 - d) / 9)
        )[:, None]
        # Avoid matching surfaces hidden behind the lips and nostril rims.
        confidence = smooth((n[:, 2] + 0.3) / 0.65)
        local = kernel @ (confidence[:, None] * update)
        points[ids] += 0.42 * local / np.maximum(0.35, kernel @ confidence)[:, None] * w
    delta = points[ids] - start
    x, y, z = start.T
    cheek = (
        smooth((y - 1652) / 16) * smooth((1708 - y) / 20) * smooth((abs(x) - 10) / 10)
    )
    seam = (
        smooth((abs(x) - 15) / 6)
        * smooth((36 - abs(x)) / 10)
        * smooth((1629 - y) / 11)
        * smooth((y - 1590) / 15)
    )
    # Blend displacement on the socket border.
    wide = dist.copy()
    wide.data = smooth((8 - wide.data) / 4) * np.exp(-0.5 * (wide.data / 4.5) ** 2)
    wide = diags(1 / np.asarray(wide.sum(1)).ravel()) @ wide
    for _ in range(4):
        delta += ((wide @ delta) - delta) * (0.41 * cheek + 0.27 * seam)[:, None]
    delta *= smooth((np.hypot((abs(x) - 31.5) / 16, (y - 1684) / 10) - 1.14) / 0.55)[
        :, None
    ]
    delta *= smooth(
        (np.sqrt((abs(x) - 31.5) ** 2 + (y - 1684) ** 2 + (z - 98.05) ** 2) - 14) / 6
    )[:, None]
    # Let the rim and return move together. Dampen local compression.
    inner = smooth((23 - abs(x)) / 5) * smooth((1655 - y) / 7) * smooth((y - 1629) / 9)
    for _ in range(2):
        delta += 0.7 * (wide @ delta - delta) * inner[:, None]
    # Modify broad feature planes using ellipsoids to preserve internal closures
    for u, v, rx, ry, dx, dy, dz in cfg.get("corrections", []):
        if min(rx, ry) <= 0:
            raise ValueError("positive correction radii required")
        region = np.exp(-(((abs(x) - u) / rx) ** 2) - ((y - v) / ry) ** 2) * w[:, 0]
        delta += region[:, None] * np.stack(
            [np.sign(x) * dx, np.full_like(x, dy), np.full_like(x, dz)], axis=1
        )
    # Pin the margins, taper the fit across the tip and cheek.
    anchor = smooth((np.hypot((abs(x) - 11) / 8, (y - 1644) / 7) - 0.55) / 1.35)
    delta *= 0.24 + 0.76 * anchor[:, None]
    forward, up = cfg["alar_support"]
    delta[:, 2] += forward * np.exp(-(((abs(x) - 13) / 5) ** 2) - ((y - 1645) / 6) ** 2)
    delta[:, 1] += up * np.exp(-(((abs(x) - 10) / 4) ** 2) - ((y - 1645) / 3) ** 2)
    points[ids] = start + amount * delta
    # only fix active vertices
    movable = np.zeros(len(points), bool)
    movable[ids] = True
    subset = faces[movable[faces].any(1)]
    a = subset.ravel()
    b = np.roll(subset, 1, axis=1).ravel()
    deg = np.maximum(1, np.bincount(a, minlength=len(points)))[:, None]
    # Even the spacing on the nostril return and narrow edges.
    factor = (0.065 + 0.27 * inner + 0.13 * cheek) * smooth(
        (np.hypot((abs(x) - 31.5) / 16, (y - 1684) / 10) - 1.14) / 0.55
    )
    for _ in range(6):
        avg = (
            np.array([np.bincount(a, v[b], minlength=len(points)) for v in points.T]).T
            / deg
        )
        points[ids] += (avg[ids] - points[ids]) * factor[:, None]
    relax_angles(points, subset, movable)
    if profile is not None:
        match_profile(points, faces, ids, profile)
    m["vertices"] = [
        [i, *v] for i, v in enumerate((points / 1000).round(9).tolist(), 1)
    ]
    return doc


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "document", type=Path, help="version 1 static quad JSON in metres, +Z forward"
    )
    parser.add_argument("fit", type=Path, help="JSON registration and scan settings")
    parser.add_argument(
        "--amount",
        type=float,
        default=1,
        help="fraction of fitted displacement before mesh relaxation (default 1)",
    )
    parser.add_argument(
        "--key", required=True, help="new lowercase 16-digit hexadecimal document key"
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/face"),
        help="directory for head.json (genos-debug/face)",
    )
    parser.add_argument(
        "--profile",
        type=Path,
        help="optional subject side profile JSON mapping Y to front Z in mm",
    )
    args = parser.parse_args()
    try:
        doc = json.loads(args.document.read_text())
        cfg = json.loads(args.fit.read_text())
        source = args.fit.parent / cfg["samples"]
        output = args.out / "head.json"
        if any(
            output.resolve() == path.resolve()
            or (output.exists() and output.samefile(path))
            for path in [args.document, args.fit, source, args.profile]
            if path is not None
        ):
            parser.error("output would replace an input")
        if not re.fullmatch("[0-9a-f]{16}", args.key) or args.key == doc["key"]:
            parser.error("expected a fresh document key")
        samples = load_samples(source, cfg["views"])
        with np.errstate(all="raise", under="ignore"):
            result = fit(
                doc,
                cfg,
                samples,
                args.amount,
                json.loads(args.profile.read_text()) if args.profile else None,
            )
        result["key"] = args.key
        data = json.dumps(result, separators=(",", ":"), allow_nan=False)
        args.out.mkdir(exist_ok=True, parents=True)
        output.write_text(data)
    except (
        OSError,
        ValueError,
        KeyError,
        TypeError,
        IndexError,
        FloatingPointError,
    ) as exc:
        parser.error(str(exc))
