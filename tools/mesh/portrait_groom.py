"""Scalp and eyebrow masks and detachable ribbons in eye-relative millimetres."""

import numpy as np
from groom_uv import ribbon_uv


def sat(t):
    return np.clip(t, 0, 1)


def screen(x, y, cfg):
    """Return root coverage at x = 100 atan2(X, Z - 22) and pupil-relative y."""
    u = abs(x)
    line = cfg.get("hairline_mm", 83)
    edge = np.interp(
        u,
        [0, 14, 28, 40, 50, 60, 71, 88, 101, 121, 138, 162, 192, 225, 272, 315],
        cfg.get("hairline_curve", [83, 85, 91, 84, 72, 54, 38])
        + [20, 11, 5, 1, 9, 7, -16, -51, -58],
    )
    edge += (line - 83) * sat((88 - u) / 48)
    edge += np.sin(x * 0.26) + 1.6 * np.sin(x * 0.094) + 3 * np.tanh(x / 23)
    scalp = sat((y - edge + 8) / 17)
    part = cfg.get("part_x_mm", 23)
    if part is not None:
        scalp *= 1 - 0.64 * np.exp(-(((x - part * 29 / 23) / 10) ** 2)) * sat(
            (y - line + 5) / 17
        )
    sideburn = sat((u - 123) / 9) * sat((146 - u) / 9)
    low = cfg.get("sideburn_mm", -11)
    scalp += sideburn * (sat((y - low) / 8) - scalp)
    arch = (
        cfg.get("brow_height_mm", 13)
        + cfg.get("brow_arch_mm", 3) * np.exp(-(((u - 35) / 15) ** 2))
        - sat((u - 39) / 20) * 6
        + 1.4 * np.sin(x * 0.046)
    )
    brow = (
        sat(1.34 - abs(y - arch) / (4.55 - 0.051 * np.minimum(u, 65)))
        * sat((u - 10) / 7)
        * sat((59 - u) / 13)
    )
    return scalp if cfg.get("scalp_count", 8700) else scalp * 0, sat(
        brow * cfg.get("brow_density", 1)
    )


def _unit(v):
    return v / np.linalg.norm(v, axis=1, keepdims=True).clip(1.0e-9)


def grow(p, f, names, normals, cfg):
    """Yield (layer name, vertices, quads, per-corner UVs) in the input frame."""
    face = f[(names[f] == "face").all(1)]
    tri = face[:, [[0, 1, 2], [2, 3, 0]]].reshape(-1, 3)
    verts = p[tri]
    area = np.linalg.norm(
        np.cross(verts[:, 1] - verts[:, 0], verts[:, 2] - verts[:, 0]), axis=1
    )
    if not area.sum() > 0:
        raise ValueError("groom requires nonempty face quads")
    scalp = cfg.get("scalp_count", 8700)
    brows = cfg.get("brow_density", 1)
    for kind, primary, fine in [
        ("Scalp", scalp, round(scalp * 32000 / 8700)),
        ("Brows", round(295 * brows), round(900 * brows)),
    ]:
        for thin, count in enumerate((primary, fine)):
            if not count:
                continue
            rng = np.random.default_rng(59 + thin + 2 * (kind == "Brows"))
            pick = rng.choice(len(area), size=200000, p=area / area.sum())
            w = rng.dirichlet([1.0, 1.0, 1.0], size=len(pick))
            pt = (verts[pick] * w[:, :, None]).sum(1)
            x, y, z = pt.T
            a = np.arctan2(x, z - 22) * 100
            s, b = screen(a, y, cfg)
            part = cfg.get("part_x_mm", 23)
            if kind == "Scalp":
                if part is not None:
                    gap = x - part * (1 + 0.1 * (z - 60) / 23)
                    s *= 1 - 0.8 * np.exp(-((gap / 5) ** 2)) * sat(
                        (y - cfg.get("hairline_mm", 83) + 13) / 18
                    )
                strength = s * ((y > 0) | (z < 56)) * (y > -136)
            else:
                strength = b * (z > 32) * (np.abs(a) < 148) * (y < 30)
            valid = np.flatnonzero(strength > rng.random(len(y)))
            if not len(valid):
                raise ValueError(f"No roots found for {kind}")
            ids = rng.choice(valid, count)
            n = _unit((normals[tri[pick[ids]]] * w[ids, :, None]).sum(1))
            layer = kind + (" fine" if thin else "")
            yield layer, *_ribbons(pt[ids], n, abs(a[ids]), kind, thin, cfg, rng)


def _ribbons(pt, n, u, kind, fine, cfg, rng):
    count = len(pt)
    x, y, z = pt.T
    sg = np.sign(x)
    r = rng.random(count)
    j = rng.normal(size=(count, 3))
    scale = cfg.get("hair_length", 1) if kind == "Scalp" else 1
    if scale <= 0:
        raise ValueError("hair_length must be positive")
    if kind == "Scalp":
        top = sat((y - 34) / 47) * sat((z + 48) / 75)
        part = cfg.get("part_x_mm", 23)
        sweep = (
            0 if part is None else np.tanh((x - part * (1 + 0.1 * (z - 60) / 23)) / 7)
        )
        direction = np.stack(
            [sweep * top * 1.48 - 0.17 * sg, -1 + 1.16 * top, -0.60 - top * 0.79], 1
        )
        length = (
            (12 + top * 19)
            * (0.66 + 0.34 * sat((y + 46) / 30))
            * (r * 0.48 + 0.7)
            * scale
        )
        rise = (5 + top * 7) * (0.64 + r * 0.62) * scale
        width = (1.6 + top * 2.7) * (0.6 + r * 0.65)
    else:
        direction = np.stack([sg, 0.5 - sat((u - 22) / 30), -0.2 * np.ones(count)], 1)
        length = 4 + r * 3
        rise = 0.65 + r * 0.6
        width = 0.65 + r * 0.24
    direction += j * (cfg.get("hair_scatter", 0.085) if kind == "Scalp" else 0.17)
    along = _unit(direction - (direction * n).sum(1)[:, None] * n)
    across = _unit(np.cross(n, along))
    if fine:
        width *= 0.078
        rise += r * 1.2 * scale
    else:
        width *= 0.55
    width *= np.sqrt(min(scale, 1))
    base = pt - n * (0.28 if fine else 0.45) * min(1, scale)
    rings = []
    value = 0.25 + 0.65 * rng.beta(2, 3, count)
    for i, frac in enumerate([0, 0.29, 0.71, 1]):
        arc = np.sin(frac * 2.4) * rise
        path = (
            base
            + along * (length * frac)[:, None]
            + n * (arc - (length * frac) ** 2 / 180)[:, None]
            + across * (np.sin(frac * 3.14) * length * j[:, 0] * 0.047)[:, None]
        )
        w0 = width * [0.37, 0.55, 0.36, 0.019][i]
        for sign in [-1, 1]:
            rings.append(path + across * (w0 * sign)[:, None])

    points = np.stack(rings, 1).reshape(-1, 3)
    quads = (
        np.arange(count)[:, None, None] * 8
        + np.array([[0, 2, 3, 1], [2, 4, 5, 3], [4, 6, 7, 5]])
    ).reshape(-1, 4)
    # Millimetre-long strips amplify roundoff. Use the same precision and
    # origin as the packed Blender geometry when measuring the UV ramp.
    stored = (points / 1000 + [0, 1.684, 0]).astype("f").astype(float)
    tex = ribbon_uv(stored.reshape(count, 4, 2, 3), value)
    return points, quads, tex.reshape(-1, 2)[quads]
