"""Check the transition above the last measured profile section on Dunlin."""

import numpy as np
from portrait_surface import smooth
from scipy.interpolate import LinearNDInterpolator


def measure(doc):
    points = np.asarray(doc["mesh"]["vertices"])[:, 1:] * 1000
    x, y, z = points.T
    patch = points[(z > 85) & (abs(x) < 30) & (y > 1700) & (y < 1756)]
    height = np.arange(1715, 1745)
    surface = LinearNDInterpolator(patch[:, :2], patch[:, 2])
    depth = surface(np.array([-12, 0, 12])[None, :], height[:, None])
    if not np.isfinite(depth).all():
        raise ValueError("forehead outside the registered patch")
    recess = depth[:, [0, 2]].mean(axis=1) - depth[:, 1]
    return {
        "recess_mm": float(recess.max()),
        "height_mm": int(height[recess.argmax()]),
        "rise_mm": float(np.diff(depth[:, 1]).max()),
    }


def restore(doc, original):
    """Blend to the subject's whole upper forehead before profile support ends."""
    m = doc["mesh"]
    if m["faces"] != original["mesh"]["faces"]:
        raise ValueError("forehead source requires identical topology")
    ref = np.asarray(original["mesh"]["vertices"])
    p = np.asarray(m["vertices"])
    if p.shape != ref.shape or not np.array_equal(p[:, 0], ref[:, 0]):
        raise ValueError("forehead source requires matching vertex IDs")
    x, y, z = ref[:, 1:].T * 1000
    side = smooth((abs(x) - 15) / 42)
    weight = smooth((y - 1703 + 14 * side) / (20 + 10 * side)) * smooth((z - 54) / 32)
    region = next(p for p in m["parts"] if p["name"] == "face")
    weight[~np.isin(ref[:, 0], region["vertices"])] = 0
    for i in np.flatnonzero(weight):
        m["vertices"][i][1:] = (
            (p[i, 1:] + weight[i] * (ref[i, 1:] - p[i, 1:])).round(9).tolist()
        )
    return measure(doc)
