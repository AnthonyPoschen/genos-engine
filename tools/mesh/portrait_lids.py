"""Fit the resting lid margins on the B19 eye cage."""

import numpy as np
from portrait_surface import smooth


def fit_lids(p, names, amount):
    """Slide orbital skin along the globes, in eye-relative millimetres."""
    if not 0 <= amount <= 1:
        raise ValueError("lid fit must be between zero and one")
    if not amount:
        return
    for side, sign in (("eye_l", 1), ("eye_r", -1)):
        globe = p[names == side]
        if not len(globe):
            raise ValueError(f"missing B19 globe {side}")
        centre = globe.mean(axis=0)
        ids = np.flatnonzero((names == "face") & (p[:, 0] * sign > 0))
        local = p[ids] - centre
        x, y, z = local.T
        radius = np.linalg.norm(local, axis=1)
        # Fade above the crease, across the cheek and behind the socket.
        w = amount * smooth((21 - radius) / 7) * smooth((z + 1) / 7)
        w *= smooth((14 - abs(y)) / 8)
        # Lift the lower roll, easing into the corners. Rotation preserves
        # each return's clearance as it slides forward over the cornea.
        angle = w * (0.081 * smooth((3 - y) / 7) - 0.003 * x * sign)
        c, s = np.cos(angle), np.sin(angle)
        p[ids, 1] += (c - 1) * y + s * z
        p[ids, 2] += (c - 1) * z - s * y
        # The template leaves about 1 mm between its returns and the globe.
        # Seat the inner rows while preserving thickness through the margin.
        inset = 0.81 * w * smooth((17 - radius) / 3)
        p[ids] -= (p[ids] - centre) * (inset / radius)[:, None]
