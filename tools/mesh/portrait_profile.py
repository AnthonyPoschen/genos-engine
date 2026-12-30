"""Fit a B19-family front construction to an eye-relative side trace."""

import numpy as np
from photo_fit import cuts
from portrait_surface import smooth


def fit_profile(p, f, names, path, strength, seal, seam_height, registration):
    """Adjust sagittal depth while preserving frontal widths and the eye sockets."""
    heights, target = np.loadtxt(path, skiprows=1, delimiter=",").T
    if not (
        np.isfinite(target).all()
        and np.all(np.diff(heights) > 0)
        and heights[0] < 0 < heights[-1]
        and np.any((heights >= 6) & (heights <= 18))
    ):
        raise ValueError(
            "Expected increasing eye-relative heights spanning zero with a bridge sample at 6–18 mm"
        )
    face = names == "face"
    central = f[face[f].all(1)]
    x, y, z = p.copy().T
    # Collapse the narrow opening smoothly, keeping interior lip rows separate.
    h = y + seam_height
    facing = np.clip((z - 98) / 30, 0, 1)
    p[:, 1] -= seal * h * np.exp(-((h / 6.2) ** 2) - ((x / 24) ** 2) ** 2) * facing
    y = p[:, 1].copy()

    def gaussian(t, r):
        return np.exp(-((t / r) ** 2))

    # Estimate a robust baseline from the upper bridge rather than forcing
    # both silhouettes through a single noisy scanline.
    profile = cuts(p, central, heights, 2)
    anchor = np.median((profile - target)[(heights >= 6) & (heights <= 18)])
    # Smooth each residual along the profile before spreading it laterally.
    # Preserve the lip rolls and the nostril turn at the base of the nose.
    width = np.interp(heights, [-100, -78, -60, -38, -27, 0, 30], [6, 3, 2, 2, 4, 5, 5])
    kernel = gaussian(heights[None, :] - heights[:, None], width[:, None])
    kernel /= kernel.sum(1, keepdims=True)
    span = np.interp(
        y,
        [-100, -80, -68, -50, -40, -30, -20, 0, 20],
        [36, 31, 25, 24, 20, 16, 14, 12, 18],
    )
    weight = gaussian(x, span) * np.clip((z - 99) / 28, 0, 1) * face
    weight *= np.clip((y - heights[0] + 26) / 26, 0, 1) * np.clip(
        (heights[-1] + 15 - y) / 15, 0, 1
    )
    # Move each vertex along depth only. Avoid pulling the alae across
    # the sockets where a frontal and a side trace describe different tissue.
    # Align the nasal root and tip with the frontal measurement of nose height.
    # The two source poses may differ in pitch. Keep both mouth corners fixed.
    shift = np.interp(
        heights,
        [-49, -31, -14, 0, 15],
        [0, 0.31 * registration, 0.48 * registration, registration, 0],
    )
    aligned = np.interp(heights + shift, heights, target)
    residual = kernel @ (aligned + anchor - profile)
    p[:, 2] += strength * weight * np.interp(y, heights, residual)
    # Relax only the depth across the upper nasal dorsum, retaining frontal widths.
    i = central.ravel()
    j = np.roll(central, 1, axis=1).ravel()
    degree = np.maximum(1, np.bincount(i, minlength=len(p)))
    fade = gaussian(x, 17) * gaussian(y + 16, 15) * facing * face
    for _ in range(12):
        avg = np.bincount(i, p[j, 2], minlength=len(p)) / degree
        p[:, 2] += 0.55 * strength * fade * (avg - p[:, 2])
    # Build a continuous bridge cross section from a smoothed trace and
    # bilateral socket depth. Dense horizontal rings must not act as creases.
    root = kernel @ aligned + anchor
    centre = np.interp(y, heights, root)
    rx = np.interp(y, [-32, -25, -12, 0, 11], [19, 18, 15, 12, 14])
    border = np.interp(y, [-32, -22, -7, 0, 14], [132, 124, 116, 117, 124])
    surface = border + (centre - border) * gaussian(x, rx)
    w = (
        smooth((y + 32) / 12)
        * smooth((10 - y) / 10)
        * smooth((18 - abs(x)) / 7)
        * smooth((z - 110) / 12)
        * face
    )
    p[:, 2] += strength * w * (surface - p[:, 2])
    # Form a saddle at the nasal root. Taper the septum into the alar base.
    p[:, 2] -= strength * 1.8 * gaussian(y, 6) * gaussian(x, 11) * facing * face
    # Tilt the contact into the mouth. Avoid a horizontal shelf of exposed
    # lower-lip polygons. Keep the corners and interior in the same flow.
    crease = p[:, 1] + seam_height
    lift = gaussian(crease, 6) * gaussian(x, 22) * facing * face
    p[:, 1] += (
        seal
        * lift
        * (
            0.12 * (146 - p[:, 2])
            + 0.65 * gaussian(abs(x) - 7, 4)
            - 0.2 * gaussian(x, 4)
        )
    )

    # Round the exposed lower roll without dragging the recessed mouth wall.
    p[:, 2] += (
        seal
        * 1.6
        * gaussian(crease + 5, 3.6)
        * gaussian(x, 20)
        * smooth((z - 132) / 10)
    )
