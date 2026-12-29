"""Map two-vertex ribbon sections onto a vertical colour ramp in a square atlas."""

import numpy as np


def ribbon_uv(edges, centres, start=0.85, end=0.98):
    """Return UVs for strips shaped (strips, stations, sides, xyz)."""
    edges = np.asarray(edges)
    centres = np.asarray(centres)
    if edges.ndim != 4 or edges.shape[2:] != (2, 3) or edges.shape[1] < 2:
        raise ValueError("expected two 3D edges per station and at least two stations")
    if centres.shape != (len(edges),) or not 0 <= start < end <= 1:
        raise ValueError("expected one palette position per ribbon and a valid range")
    centreline = edges.mean(2)
    distances = np.linalg.norm(np.diff(centreline, axis=1), axis=2)
    widths = np.linalg.norm(edges[:, :, 1] - edges[:, :, 0], axis=2)
    if np.any(distances <= 0) or np.any(widths <= 0):
        raise ValueError("zero-width or zero-length ribbon segment")
    t = np.c_[np.zeros(len(edges)), distances.cumsum(1)]
    scale = (end - start) / t[:, -1:]
    uv = np.empty(edges.shape[:-1] + (2,))
    uv[..., 0] = centres[:, None, None] + (widths * 0.5 * scale)[:, :, None] * [1, -1]
    uv[..., 1] = (start + scale * t)[:, :, None]
    if not np.all(np.isfinite(uv)) or uv.min() < 0 or uv.max() > 1:
        raise ValueError("ribbon exceeds atlas")
    return uv
