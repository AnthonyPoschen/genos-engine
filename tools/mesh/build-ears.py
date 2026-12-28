"""Reconstruct a connected ear pair on an unrigged native portrait."""

import argparse
import itertools
import json
import re
from pathlib import Path

import numpy as np


def curve(points, closed=False):
    p = np.array(points, float)
    p = np.vstack((p[-1], p, p[0], p[1])) if closed else np.vstack((p[0], p, p[-1]))
    a, b, c, d = [p[i : i + len(p) - 3, None, :] for i in range(4)]
    t = np.arange(12)[None, :, None] / 12
    v = b + 0.5 * t * (
        c - a + t * (2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a))
    )
    return np.vstack((v.reshape(-1, p.shape[1]), p[-2]))


def smooth(t):
    t = np.clip(t, 0, 1)
    return t * t * (3 - 2 * t)


def profile(points, n):
    q = curve(points, True)
    lengths = np.r_[0, np.cumsum(np.linalg.norm(np.diff(q, axis=0), axis=1))]
    return np.array(
        [np.interp(np.arange(n) * lengths[-1] / n, lengths, v) for v in q.T]
    ).T


def connect(r, s):
    return np.stack((r, np.roll(r, -1), np.roll(s, -1), s), axis=1)


def cap(r):
    n = len(r) // 4
    ids = np.empty((n + 1, n + 1), int)
    ids[0, :-1], ids[:-1, -1], ids[-1, :0:-1], ids[:0:-1, 0] = np.split(r, 4)
    ids[1:-1, 1:-1] = np.arange(r.max() + 1, r.max() + 1 + (n - 1) ** 2).reshape(
        n - 1, n - 1
    )
    return np.stack(
        (ids[:-1, :-1], ids[:-1, 1:], ids[1:, 1:], ids[1:, :-1]), 2
    ).reshape(-1, 4)


def relief(z, y, design):
    bulge = np.zeros_like(z)
    for control in design["ridges"].values():
        if len(control) < 2:
            raise ValueError("short ridge")
        for u, v, width, height in curve(control):
            if width <= 0:
                raise ValueError("nonpositive ridge width")
            bulge = np.maximum(
                bulge, height * np.exp(-((z - u) ** 2 + (y - v) ** 2) / width**2)
            )
    for u, v, w, h, depth in design["depressions"].values():
        if min(w, h) <= 0:
            raise ValueError("nonpositive depression width")
        bulge -= depth * np.exp(-(((z - u) / w) ** 2) - ((y - v) / h) ** 2)
    return bulge


def ear(root, design, opt):
    n = len(root)
    height, origin = design["origin_mm"]
    offset = np.array([0, height, 0])
    root = root - offset
    outline = profile(design["outline"], n)
    # Match a clockwise outline to the cut without twisting the posterior return.
    k = min(
        range(n), key=lambda j: np.sum((np.roll(outline, j, 0) - root[:, 2:0:-1]) ** 2)
    )
    outline = np.roll(outline, k, 0)
    z, y = outline.T
    anchor = np.array([origin, -3.0])
    front = smooth((z - 8) / 10) * smooth((y + 26) / 14)
    low = smooth((-y - 14) / 16)
    # Interpolate roll width along the outline before constructing the flange.
    width = np.ones(n)
    if "rim" in design:
        samples = np.asarray(design["rim"], float)
        if (
            samples.ndim != 2
            or samples.shape[1] != 3
            or len(samples) < 2
            or not np.isfinite(samples).all()
            or np.any(samples[:, 2] <= 0)
        ):
            raise ValueError("expected [Z,Y,width multiplier] rim controls")
        dist = np.sum((outline[:, None] - samples[None, :, :2]) ** 2, axis=2)
        weights = np.exp(-(dist - dist.min(axis=1, keepdims=True)) / 64)
        width = weights @ samples[:, 2] / weights.sum(axis=1)
    plane = 81 - 0.285 * (z - origin) + 0.032 * y + 3.3 * low
    base = root[:, 2:0:-1]
    foot = 0.54 * outline + [3, -3.5]
    foot_x = 72.0 + 0.055 * y
    rings = [root]

    def add(x, zy):
        rings.append(np.c_[x, zy[:, 1], zy[:, 0]])

    for t in np.linspace(0, 1, 7)[1:]:
        add(
            root[:, 0] * (1 - t) + foot_x * t - 1.6 * np.sin(np.pi * t),
            base * (1 - t) + foot * t,
        )
    shell = anchor + (outline - anchor) * 0.903
    back = np.maximum(plane - 5.8, foot_x + 2.7)
    for t in np.linspace(0, 1, 11)[1:]:
        add(foot_x + (back - foot_x) * t**0.75, foot + (shell - foot) * t**1.55)
    roll = (1 - front) * (1 - low) * (0.84 + 0.16 * smooth((y + 4) / 16))
    for scale, depth in [
        (0.97, -3.3),
        (1, -1.6),
        (1.004, 0.1),
        (0.986, 1.65),
        (0.948, 3.15),
        (0.89, 4.65),
        (0.827, 4.45),
        (0.759, 2.65),
        (0.789, 1.1),
        (0.813, -0.6),
    ]:
        t = (len(rings) - 16) / 10
        amount = roll * np.clip(t * 4, 0, 1)
        scale = 1 + (scale - 1) * width
        depth = depth * np.sqrt(width)
        rad = scale * amount + (0.903 + 0.112 * np.sin(t * np.pi) - 0.09 * t * t) * (
            1 - amount
        )
        add(
            (plane + depth) * amount
            + (back * (1 - t) + plane * t + 2.5 * np.sin(t * np.pi)) * (1 - amount),
            anchor + (outline - anchor) * rad[:, None],
        )
    boundary = len(rings) - 1
    for rad in np.linspace(0.777, 0.39, 14):
        add(plane, anchor + (outline - anchor) * rad)
    indices = np.arange(len(rings) * n).reshape(-1, n)
    faces = np.vstack(
        [connect(a, b) for a, b in itertools.pairwise(indices)] + [cap(indices[-1])]
    )
    p = np.vstack(rings + [np.tile([80, -3, origin], ((n // 4 - 1) ** 2, 1))])
    # Smooth the interior parameter grid before sculpting relief into it.
    a = faces.ravel()
    b = np.roll(faces, 1, axis=1).ravel()
    degree = np.bincount(a)
    weight = np.clip((np.arange(len(p)) / n - boundary - 1) / 9, 0, 1)
    for _ in range(195):
        for j in [1, 2]:
            v = p[:, j]
            v += 0.76 * weight * (np.bincount(a, v[b]) / degree - v)
    y, z = p[:, 1], p[:, 2]
    t = np.arange(len(p)) // n
    w = smooth((t - boundary + 3) / 5)
    bulge = relief(z, y, design)
    pad = 6.2 * np.exp(-(((y + 26) / 7) ** 2) - ((z - 15) / 9) ** 2)
    p[:, 0] += w * (81 - 0.325 * (z - origin) + 0.046 * y + bulge + pad - p[:, 0])
    if "cushion" in design:
        u, v, rz, ry, thickness = design["cushion"]
        if min(rz, ry, thickness) <= 0:
            raise ValueError("expected positive lobe radii and thickness")
        pad_mask = np.exp(-(((z - u) / rz) ** 2) - ((y - v) / ry) ** 2)
        p[:, 0] += (
            pad_mask * thickness * smooth((t - 9) / 8) * (2 * smooth((t - 16) / 10) - 1)
        )
    # Flatten the anterior transition into the cheek.
    blend = smooth((outline[:, 0] - 4) / 11) * smooth((outline[:, 1] + 43) / 14)
    free_lobe = design.get("free_lobe", 0)
    if not 0 <= free_lobe <= 1:
        raise ValueError("free_lobe must be a fraction")
    blend *= 1 - free_lobe * smooth((-outline[:, 1] - 15) / 14)
    for layer in range(1, 27):
        step = layer / 27
        dst = layer * n + np.arange(n)
        target = root * (1 - step) + p[27 * n : 28 * n] * step
        target[:, 0] += np.sin(np.pi * step) * 1.20
        p[dst] += blend[:, None] * (target - p[dst])
    # Shape and transform only the free cartilage, keeping the cut fixed.
    influence = smooth(t / 15)
    # Shift the whole shell locally without changing the attachment loop.
    for u, v, rz, ry, delta in design.get("projection_fields", []):
        if min(rz, ry) <= 0:
            raise ValueError("expected positive projection radii")
        p[:, 0] += (
            influence * delta * np.exp(-(((z - u) / rz) ** 2) - ((y - v) / ry) ** 2)
        )
    p[:, 0] += influence * (opt.projection - opt.lobe * smooth((-y - 15) / 14))
    dz = (z - origin) * (opt.width - 1) + y * np.tan(np.radians(opt.tilt))
    p[:, 2] += influence * dz
    p[:, 1] += influence * y * (opt.height - 1)
    for it in range(30):
        for j in range(3):
            v = p[:, j]
            v += np.where(t == 0, 0, np.where(t < 17, 0.79, 0.083)) * (
                np.bincount(a, v[b]) / degree - v
            )
    # Local relaxation spreads abrupt changes of normal across adjacent rows.
    for u, v, radius, steps in design.get("soften", []):
        if radius <= 0 or not isinstance(steps, int) or not 0 <= steps <= 100:
            raise ValueError("expected positive radius and 0 to 100 smoothing steps")
        mask = (
            0.78
            * smooth((t - 14) / 5)
            * np.exp(-((p[:, 2] - u) ** 2 + (p[:, 1] - v) ** 2) / radius**2)
        )
        for _ in range(steps):
            for col in p.T:
                col += mask * (np.bincount(a, col[b]) / degree - col)
    relax_angles(p, faces, np.arange(len(p)) >= n)
    return p + offset, faces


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


def build(doc, design, opt):
    if doc["format"] != "genos-mesh-document" or doc["version"] != 1:
        raise ValueError("expected native document version 1")
    outline = np.asarray(design["outline"], dtype=float)
    if outline.ndim != 2 or outline.shape[1] != 2 or len(outline) < 4:
        raise ValueError("expected at least four outline pairs")
    z, y = outline.T
    if np.sum(z * np.roll(y, -1) - y * np.roll(z, -1)) >= 0:
        raise ValueError("expected clockwise outline in Z,Y")
    m = doc["mesh"]
    for obj, allowed in [
        (doc, {"format", "version", "mesh", "key"}),
        (m, {"vertices", "faces", "parts", "next_face", "next_vertex", "selection"}),
    ]:
        for name, value in obj.items():
            if name not in allowed and value:
                raise ValueError(f"unsupported data: {name}")
    if any(v for k, v in m["selection"].items() if k != "mode"):
        raise ValueError("clear the selection first")
    for field in ["vertices", "faces"]:
        if any(i != j for j, (i, *_) in enumerate(m[field], 1)):
            raise ValueError("expected consecutive one-based IDs")
    (region,) = [p for p in m["parts"] if p["name"] == opt.part]
    members = set(region["vertices"])
    if (
        not members
        or len(members) != len(region["vertices"])
        or any(
            members.intersection(p["vertices"]) for p in m["parts"] if p is not region
        )
    ):
        raise ValueError("expected an exclusive ear part")
    pts = np.array(m["vertices"], dtype=float)[:, 1:] * 1000
    f = np.array([q for i, q in m["faces"]]) - 1
    old = np.array(region["vertices"]) - 1
    if (
        pts.shape[1] != 3
        or f.shape[1] != 4
        or min(f.min(), old.min()) < 0
        or max(f.max(), old.max()) >= len(pts)
        or (pts[old, 0] == 0).any()
    ):
        raise ValueError("invalid quad mesh or ear IDs")
    mask = np.isin(f, old).any(1)
    cut = f[mask]
    pairs = set(zip(cut.ravel(), np.roll(cut, -1, axis=1).ravel()))
    boundary = {i: j for i, j in pairs if (j, i) not in pairs}
    outside = f[~mask]
    reverse = set(zip(np.roll(outside, -1, axis=1).ravel(), outside.ravel()))
    if (
        len(pairs) != cut.size
        or len(boundary) != sum((j, i) not in pairs for i, j in pairs)
        or not set(boundary.items()) <= reverse
        or set(boundary) != set(boundary.values())
    ):
        raise ValueError("expected disjoint, wound cuts joined to the head")
    faces = [outside]
    members = []
    widths = {}
    for side in [1, -1]:
        if not boundary:
            raise ValueError("missing cut around the ear")
        start = max(boundary, key=lambda i: side * pts[i, 0])
        ring = [start]
        while True:
            nxt = boundary.pop(ring[-1])
            if nxt == start:
                break
            ring.append(nxt)
        if len(ring) < 32 or len(ring) % 4 or (pts[ring, 0] * side <= 0).any():
            raise ValueError("each cut needs at least 32 points in groups of four")
        if side < 0:
            ring.reverse()
        n = len(ring)
        widths[side] = n
        flip = np.array([side, 1, 1])
        pos, quads = ear(pts[ring] * flip, design, opt)
        slots = old[pts[old, 0] * side > 0]
        if not 0 < len(slots) <= len(pos) - n:
            raise ValueError("ear region missing or too dense to retain IDs")
        extra = np.arange(len(pts), len(pts) + len(pos) - n - len(slots))
        idx = np.r_[ring, slots, extra]
        pts[slots] = pos[n : n + len(slots)] * flip
        pts = np.vstack((pts, pos[n + len(slots) :] * flip))
        faces.append(idx[quads if side > 0 else quads[:, ::-1]])
        members.extend(idx[n:].tolist())
    if boundary:
        raise ValueError("more than two cuts")
    faces = np.vstack(faces) + 1
    # Feather across the attachment. Keep the exposed cartilage pinned.
    a = faces.ravel() - 1
    b = np.roll(faces, -1, axis=1).ravel() - 1
    rings = np.zeros(len(pts), bool)
    rings[members] = True
    src = np.unique(a[rings[b] & ~rings[a]])
    reach = np.zeros(len(pts))
    reach[src] = 1
    for value in [0.93, 0.76, 0.5, 0.25, 0.09]:
        near = reach[b] > 0
        reach[a[near]] = np.maximum(reach[a[near]], value)
    degree = np.bincount(a)
    for _ in range(22):
        diff = np.bincount(a, pts[b, 0]) / degree - pts[:, 0]
        pts[:, 0] += reach * diff * 0.68
    if opt.fit:
        from ear_surface import fit_surface

        fit_surface(
            pts,
            faces - 1,
            np.array(members),
            widths,
            design["origin_mm"][0],
            opt.fit,
            relax_angles,
        )
    region["vertices"] = [i + 1 for i in members]
    m["faces"] = [[i, q] for i, q in enumerate(faces.tolist(), 1)]
    m["vertices"] = [[i, *q] for i, q in enumerate((pts / 1000).round(9).tolist(), 1)]
    m["next_face"] = len(faces) + 1
    m["next_vertex"] = len(pts) + 1
    doc["key"] = opt.key
    return doc


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "document", type=Path, help="unrigged native quad JSON in metres"
    )
    parser.add_argument(
        "design", type=Path, help="Dunlin-compatible millimetre outline and relief JSON"
    )
    parser.add_argument(
        "--fit",
        type=Path,
        help="optional multi-view fitting JSON with registered scan samples (requires SciPy)",
    )
    parser.add_argument(
        "--part", default="ear_mass", help="exclusive paired region (ear_mass)"
    )
    parser.add_argument(
        "--key", required=True, help="new 16-digit hexadecimal document key"
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path("genos-debug/ears"),
        help="directory for head.json (genos-debug/ears)",
    )
    for flag, default, help_text in [
        ("width", 1, "front-back scale"),
        ("height", 1, "vertical scale"),
        ("tilt", 0, "forward shear in degrees"),
        ("projection", 0, "outward offset in mm"),
        ("lobe", 0, "lower attachment inset in mm"),
    ]:
        parser.add_argument(
            "--" + flag,
            type=float,
            default=default,
            help=f"{help_text} (default {default})",
        )
    args = parser.parse_args()
    target = args.out / "head.json"
    if any(
        target.resolve() == path.resolve()
        or (target.exists() and target.samefile(path))
        for path in [args.document, args.design, args.fit]
        if path is not None
    ):
        parser.error("output would replace an input")
    try:
        source = json.loads(args.document.read_text())
        if not re.fullmatch("[0-9a-f]{16}", args.key) or args.key == source["key"]:
            parser.error("supply a fresh lowercase hexadecimal key")
        if min(args.width, args.height) <= 0 or abs(args.tilt) >= 90:
            parser.error("expected positive scales and tilt between -90 and 90")
        with np.errstate(all="raise", under="ignore"):
            result = build(source, json.loads(args.design.read_text()), args)
        data = json.dumps(result, separators=(",", ":"), allow_nan=False)
    except (
        ImportError,
        OSError,
        ValueError,
        KeyError,
        IndexError,
        TypeError,
        FloatingPointError,
    ) as exc:
        parser.error(f"invalid portrait or design: {exc}")
    args.out.mkdir(exist_ok=True, parents=True)
    target.write_text(data)
