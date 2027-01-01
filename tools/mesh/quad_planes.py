"""Measure and reduce quad twist while retaining the input planes."""

import numpy as np
from scipy.optimize import minimize


def corners(p, f):
    q = p[f]
    e = np.roll(q, -1, 1) - q
    n = np.cross(e, np.roll(e, -1, 1))
    length = np.linalg.norm(n, axis=-1, keepdims=True).clip(1e-10)
    return e, n / length, length


def twist(p, f):
    _, n, _ = corners(p, f)
    return np.degrees(np.arccos((n[:, :2] * n[:, 2:]).sum(2).clip(-1, 1))).max(1)


def flatten(p, f, strength=4, *, maxiter=500):
    # Squared differences of opposing corner normals penalize warped
    # quads without penalizing an intentional turn between two faces.
    # Keep acute triangles out of both possible triangulations.
    tri = f[:, [[0, 1, 2], [1, 2, 3], [2, 3, 0], [3, 0, 1]]].reshape(-1, 3)
    i, j, k = np.vstack([np.roll(tri, r, 1) for r in range(3)]).T

    def cost(params):
        delta = params.reshape(-1, 3)
        e, n, length = corners(p + delta, f)
        diff = n - n[:, [2, 3, 0, 1]]
        loss = 0.25 * strength * np.sum(diff**2) + 0.5 * np.sum(delta**2)
        g = strength * (diff - n * (diff * n).sum(2, keepdims=True)) / length
        ge = np.cross(np.roll(e, -1, 1), g) + np.roll(np.cross(g, e), 1, 1)
        dq = np.roll(ge, 1, 1) - ge
        grad = np.stack(
            [
                np.bincount(f.ravel(), col.ravel(), minlength=len(p))
                for col in dq.transpose(2, 0, 1)
            ],
            1,
        )
        xyz = p + delta
        u = xyz[j] - xyz[i]
        v = xyz[k] - xyz[i]
        lu = np.linalg.norm(u, axis=1).clip(1e-9)
        lv = np.linalg.norm(v, axis=1).clip(1e-9)
        u /= lu[:, None]
        v /= lv[:, None]
        cs = (u * v).sum(1)
        active = cs > 0.978
        c = cs[active, None]
        weight = 140000
        loss += 0.5 * weight * np.sum((c - 0.978) ** 2)
        gu = weight * (c - 0.978) * (v[active] - c * u[active]) / lu[active, None]
        gv = weight * (c - 0.978) * (u[active] - c * v[active]) / lv[active, None]
        np.add.at(grad, j[active], gu)
        np.add.at(grad, k[active], gv)
        np.add.at(grad, i[active], -gu - gv)
        return loss, (grad + delta).ravel()

    result = minimize(
        cost,
        np.zeros(p.size),
        jac=True,
        method="L-BFGS-B",
        options={"maxiter": maxiter, "ftol": 1e-6},
    )
    if not result.success:
        raise ValueError(result.message)
    return p + result.x.reshape(-1, 3)


def report(path, threshold):
    import json

    m = json.loads(path.read_text())["mesh"]
    vertices = {i: v for i, *v in m["vertices"]}
    ids, loops = zip(*m["faces"], strict=True)
    if any(len(row) != 4 for row in loops):
        raise ValueError("Expected an all-quad mesh")
    index = {key: i for i, key in enumerate(vertices)}
    f = np.array([[index[v] for v in loop] for loop in loops])
    p = np.array(list(vertices.values())) * 1000.0
    a = twist(p, f)
    worst = int(a.argmax())
    return {
        "quads": len(f),
        "p95": round(float(np.percentile(a, 95)), 2),
        "threshold": threshold,
        "above": int((a > threshold).sum()),
        "max_deg": round(float(a[worst]), 2),
        "face": ids[worst],
        "center_mm": p[f[worst]].mean(0).round(2).tolist(),
    }


if __name__ == "__main__":
    import argparse
    import json
    from pathlib import Path

    parser = argparse.ArgumentParser(
        description="Worst normal turn in degrees across either diagonal of each quad"
    )
    parser.add_argument(
        "meshes", type=Path, nargs="+", help="Genos all-quad JSON documents"
    )
    parser.add_argument(
        "--threshold",
        type=float,
        default=30,
        help="count turns above this angle in degrees (default 30)",
    )
    args = parser.parse_args()
    if not 0 <= args.threshold <= 180:
        parser.error("expected 0 to 180 degrees")
    print(json.dumps({str(path): report(path, args.threshold) for path in args.meshes}))
