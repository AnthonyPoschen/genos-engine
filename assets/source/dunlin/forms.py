"""Closed lofts in millimeters. The rings run from the front toward +X."""

import numpy as np
from scipy.interpolate import PchipInterpolator

pieces = []


def solid(part, finish, vertices, triangles):
    points = np.array(vertices, dtype=float).reshape(-1, 3)
    faces = np.array(triangles, dtype=int).reshape(-1, 3)
    a, b, c = points[faces].transpose(1, 0, 2)
    cross = np.cross(b - a, c - a)
    if np.min(np.linalg.norm(cross, axis=1)) < 1e-5:
        raise ValueError(f"Collapsed triangle on {part}")
    if (a * cross).sum() < 0:
        faces = faces[:, ::-1]
    edges = np.stack([faces, np.roll(faces, -1, axis=1)], axis=2).reshape(-1, 2)
    if sorted(map(tuple, edges)) != sorted(map(tuple, edges[:, ::-1])):
        raise ValueError(f"Open or reversed edge on {part}")
    pieces.append((part, finish, points, faces))


def bridge(a, b, closed=True):
    if len(a) != len(b):
        # Pair two edges on the longer ring with one on the shorter.
        # This keeps the triangle shapes regular as a section narrows.
        if len(b) > len(a):
            return [f[::-1] for f in bridge(b, a, closed)]
        if not closed or len(a) != 2 * len(b):
            raise ValueError("Expected a 2:1 reduction between closed rings")
        faces = []
        for j, k in enumerate(b):
            l, m, r = a[2 * j - 2], a[2 * j - 1], a[2 * j]
            faces.extend([[l, m, b[j - 1]], [m, k, b[j - 1]], [m, r, k]])
        return faces
    indices = range(0 if closed else 1, len(a))
    return [[a[j - 1], a[j], b[j]] for j in indices] + [
        [a[j - 1], b[j], b[j - 1]] for j in indices
    ]


def rings(part, finish, rows, loop=False):
    solid(part, finish, *ring_surface(rows, loop))


def ring_surface(rows, loop=False, *, open_end=False):
    """Build a loft, optionally leaving its last ring for a skin join."""
    ids = []
    vertices = []
    for section in rows:
        ids.append(np.arange(len(section)) + len(vertices))
        vertices.extend(section)
    faces = []
    for j in range(0 if loop else 1, len(ids)):
        faces.extend(bridge(ids[j - 1], ids[j]))
    if not loop:
        ends = [ids[0][::-1]] if open_end else [ids[0][::-1], ids[-1]]
        for row in ends:
            center = len(vertices)
            vertices.append(np.mean(np.array(vertices)[row], axis=0))
            faces.extend([[row[i - 1], row[i], center] for i in range(len(row))])
    return np.asarray(vertices), np.asarray(faces)


def power(v, exponent):
    return np.sign(v) * abs(v) ** exponent


def loft(
    part,
    finish,
    profile,
    n=24,
    exponent=1,
    deform=None,
    step=None,
    lining=0,
    crown=False,
):
    y, x, z, w, d = np.array(profile, dtype=float).T
    if step:
        samples = np.linspace(y[0], y[-1], int(np.ceil((y[-1] - y[0]) / step)) + 1)
        x, z, w, d = PchipInterpolator(y, [x, z, w, d], axis=1)(samples)
        y = samples
    t = np.arange(n) * 2 * np.pi / n
    X = x[:, None] + w[:, None] * power(np.sin(t), exponent)
    Z = z[:, None] + d[:, None] * power(np.cos(t), exponent)
    Y = np.broadcast_to(y[:, None], X.shape).copy()
    if deform:
        X, Y, Z = deform(X, Y, Z, t)
    rows = np.stack([X, Y, Z], axis=2)
    if lining:
        # Turn back along an inner wall at the opening. A band has two
        # rims, a crown has a closed top over a hollow interior.
        inner = rows.copy()
        inner[:, :, 0] -= lining * power(np.sin(t), exponent)
        inner[:, :, 2] -= lining * power(np.cos(t), exponent)
        if crown:
            inner[:, :, 1] -= lining * np.linspace(0, 1, len(rows))[:, None]
            rows = np.concatenate([inner[::-1], rows])
        else:
            rows = np.concatenate([rows, inner[::-1]])
    rings(part, finish, rows, loop=bool(lining and not crown))


def pad(part, finish, center, size, rotate=0, bevel=0.15, curve=None, n=16):
    x, y, z = center
    w, h, d = np.array(size) * 0.5
    a = np.deg2rad(rotate)

    def shape(u, v, q, t):
        if curve:
            u, v, q = curve(u, v, q)
        return (
            x + u * np.cos(a) + q * np.sin(a),
            y + v,
            z + q * np.cos(a) - u * np.sin(a),
        )

    profile = [
        (h * i, 0, 0, w * r, d * r)
        for i, r in [(-1, 0.76), (bevel - 1, 1), (1 - bevel, 1), (1, 0.76)]
    ]
    loft(part, finish, profile, n, 0.47, shape)


def pipe(part, finish, path, radius, n=8, loop=False, up=(0, 0, 1)):
    points = np.asarray(path, dtype=float)
    tangent = np.roll(points, -1, axis=0) - np.roll(points, 1, axis=0)
    if not loop:
        tangent[0] = points[1] - points[0]
        tangent[-1] = points[-1] - points[-2]

    def unit(v):
        return v / np.linalg.norm(v, axis=1)[:, None]

    tangent = unit(tangent)
    right = unit(np.cross(tangent, up))
    vertical = np.cross(right, tangent)
    a = np.arange(n)[None, :, None] * 2 * np.pi / n
    rings(
        part,
        finish,
        points[:, None, :]
        + radius * (np.cos(a) * right[:, None, :] + np.sin(a) * vertical[:, None, :]),
        loop,
    )


def blob(part, finish, center, size, n=16, rows=10):
    t = np.linspace(-1.47, 1.47, rows)
    x, y, z = center
    w, h, d = size
    loft(
        part,
        finish,
        [(y + h * np.sin(a), x, z, w * np.cos(a), d * np.cos(a)) for a in t],
        n,
    )


def smooth(value):
    t = np.clip(value, 0, 1)
    return t * t * (3 - 2 * t)


def gauss(a, radius):
    return np.exp(-((a / radius) ** 2))


def surface_z(part, x, y, side, depth_axis=2):
    """First hit along depth. Swap that axis with Z for top or side mounts."""
    polygons = np.concatenate([p[f] for name, _, p, f in pieces if name == part])
    if depth_axis != 2:
        polygons[:, :, [depth_axis, 2]] = polygons[:, :, [2, depth_axis]]
    a, b, c = polygons.transpose(1, 0, 2)
    basis = np.stack([b - a, c - a], axis=2)[:, :2, :]
    valid = np.abs(np.linalg.det(basis)) > 1e-6
    inv = np.linalg.inv(basis[valid])
    xy = np.stack([x, y], axis=-1).reshape(-1, 2)
    uv = np.einsum("ijk,nik->nij", inv, xy[:, None, :] - a[valid, :2])
    weights = np.concatenate([1 - uv.sum(axis=2, keepdims=True), uv], axis=2)
    depths = np.einsum("nij,ij->ni", weights, polygons[valid, :, 2]) * side
    depths[weights.min(axis=2) < -1e-6] = -np.inf
    depth = depths.max(axis=1).reshape(x.shape)
    if not np.isfinite(depth).all():
        raise ValueError(f"Missed {part} at {xy[~np.isfinite(depth.ravel())][0]}")
    return depth * side


def panel(
    name,
    finish,
    under,
    side,
    center,
    size,
    shape=None,
    detail=(8, 6),
    depth_axis=2,
    inset=0,
):
    nx, ny = detail
    u, v = np.meshgrid(np.linspace(-1, 1, nx + 1), np.linspace(-1, 1, ny + 1))
    width, height, depth = size
    x = center[0] + u * width / 2 * (1 - 0.058 * v**6)
    y = center[1] + v * height / 2 * (1 - 0.055 * u**6)
    thickness = depth * (1 - 0.19 * u**6 - 0.14 * v**6)
    if shape:
        x, y, thickness = shape(x, y, u, v, thickness)
    z = surface_z(under, x, y, side, depth_axis) + 1.1 * side
    vertices = np.stack([x, y, z], axis=2)
    outside = vertices.copy()
    if inset:
        outside[:, :, 0] -= inset * u
        outside[:, :, 1] -= inset * v
        outside[:, :, 2] = (
            surface_z(under, outside[:, :, 0], outside[:, :, 1], side, depth_axis)
            + 1.1 * side
        )
    outside[:, :, 2] += side * thickness
    ids = np.arange(x.size).reshape(x.shape)
    inside = []
    for row in range(ny):
        inside.extend(bridge(ids[row], ids[row + 1], closed=False))
    perimeter = np.r_[ids[0, :-1], ids[:-1, -1], ids[-1, :0:-1], ids[:0:-1, 0]]
    triangles = inside + (np.array(inside)[:, ::-1] + x.size).tolist()
    triangles.extend(bridge(perimeter[::-1], perimeter[::-1] + x.size))
    points = np.concatenate([vertices, outside])
    if depth_axis != 2:
        points[:, :, [depth_axis, 2]] = points[:, :, [2, depth_axis]]
    solid(name, finish, points, triangles)
