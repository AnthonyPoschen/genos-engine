"""Audit local edge flow in the Dunlin coordinate frame, excluding ears and eyes."""

import argparse
import json
from pathlib import Path

import numpy as np


def angle(a, b):
    a = a / np.linalg.norm(a, axis=-1, keepdims=True)
    b = b / np.linalg.norm(b, axis=-1, keepdims=True)
    return np.degrees(np.arccos(np.sum(a * b, axis=-1).clip(-1, 1)))


def audit(m):
    p = np.array(m["vertices"])[:, 1:] * 1000 - [0, 1684, 0]
    f = np.array([v for _, v in m["faces"]]) - 1
    skin = np.zeros(len(p), bool)
    skin[
        np.array(
            next(part["vertices"] for part in m["parts"] if part["name"] == "face")
        )
        - 1
    ] = True
    a, b = f.ravel(), np.roll(f, -1, 1).ravel()
    link = a * len(p) + b
    if not np.array_equal(np.sort(link), np.sort(b * len(p) + a)) or len(
        np.unique(link)
    ) != len(link):
        raise ValueError("expected closed oriented quad mesh")
    adj = link.argsort()[np.searchsorted(np.sort(link), b * len(p) + a)]
    normals = np.cross(p[f[:, 2]] - p[f[:, 0]], p[f[:, 3]] - p[f[:, 1]])
    turn = angle(normals[adj // 4], normals[np.arange(len(a)) // 4])
    # Rotate by two corners in the one-ring to continue a regular edge path.
    following = adj.reshape(-1, 4)
    rot = np.roll(following, 1, 1).ravel()
    other = rot[rot]
    u = p[a] - p[b]
    v = p[b[other]] - p[a]
    bend = angle(u, v)
    length = np.linalg.norm(u, axis=1)
    ratio = length / length[other]
    degree = np.bincount(a)
    x, y, z = p.T
    skin &= (abs(x) < 57) & (z > 87) & (y > -110) & (y < 38)
    out = {}
    for name, region in {
        "face": skin,
        "brow": skin & (y >= 10) & (y < 34),
        "cheek": skin & (abs(x) > 21) & (y < -12) & (y > -62),
    }.items():
        use = region[a] & (degree[a] == 4) & (b < b[other])
        out[name] = {
            "vertices": int(region.sum()),
            "poles": int((region & (degree != 4)).sum()),
            "six_plus": int((region & (degree >= 6)).sum()),
            "paths": int(use.sum()),
            "bend_p95": round(float(np.percentile(bend[use], 95)), 2),
            "spacing_ratio_p95": round(
                float(np.percentile(np.maximum(ratio, 1 / ratio)[use], 95)), 3
            ),
            "face_turn_p95": round(
                float(np.percentile(turn[region[a] & region[b]], 95)), 2
            ),
        }
    return out


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "head", type=Path, nargs="+", help="one or more native JSON poses"
    )
    print(
        json.dumps(
            {
                str(path): audit(json.loads(path.read_text())["mesh"])
                for path in parser.parse_args().head
            },
            allow_nan=False,
        )
    )
