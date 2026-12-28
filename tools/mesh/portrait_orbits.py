"""Sculpt the orbital surround on the registered Dunlin eye cage."""

import numpy as np
from portrait_surface import smooth


def build(doc):
    """Rebalance brow and lower lid volumes outside the globe and wet margin."""
    mesh = doc["mesh"]
    parts = {p["name"]: p["vertices"] for p in mesh["parts"]}
    rows = {v[0]: v for v in mesh["vertices"]}
    ids = parts["face"]
    for side, sign in [("eye_l", 1), ("eye_r", -1)]:
        globe = parts[side]
        centre = [sign * 31.5, 1684.0, 98.05]
        if (
            not globe
            or not set(ids).isdisjoint(globe)
            or not np.allclose(
                np.mean([rows[i][1:4] for i in globe], axis=0) * 1000,
                centre,
                atol=0.1,
                rtol=0,
            )
        ):
            raise ValueError(f"{side} requires a separate globe in Dunlin registration")
    points = np.array([rows[i][1:4] for i in ids]) * 1000
    x, y, z = points.T
    u = np.abs(x) - 31.5
    v = y - 1684

    def bell(h):
        return np.exp(-h * h)

    side = smooth((28 - abs(u)) / 12) * smooth((z - 99) / 7)
    # Anchor the moving edges and the posterior socket.
    radius = np.sqrt(u * u + v * v + (z - 98.05) ** 2)
    w = side * smooth((radius - 13.8) / 3.5) * smooth((abs(v) - 3) / 3)
    # Tilt the lid roll outwards. Recess the shelf left by the closed-eye fit.
    lower = -v - 5.8 + 0.018 * u * u + 0.08 * u
    # Moving the upper crease into the mobile lid increases blink strain.
    upper = v - 9 + 0.018 * u * u - 0.06 * u
    pad = bell(u / 14)
    delta = (
        (
            1.4 * bell(lower / 1.4) * pad
            - 1.15 * bell((lower - 2.4) / 1.8) * pad
            - 3.95 * bell((v + 11.9 - 0.14 * u) / 4.8) * bell((u - 5) / 16)
            - 1.1 * bell(upper / 1.35) * pad * smooth((v - 7.4) / 2.5)
            + 1.5 * bell((upper - 2) / 2.8) * pad * smooth((v - 7.4) / 2.5)
        )
        * w
        * smooth((24 - abs(v)) / 4)
    )
    active = np.flatnonzero(delta)
    if not len(active) or not np.isfinite(delta).all():
        raise ValueError("missing or nonfinite orbital skin")
    for j in active:
        rows[ids[j]][3] += float(delta[j]) / 1000
    return {"changed": len(active), "max_mm": float(np.max(abs(delta)))}
