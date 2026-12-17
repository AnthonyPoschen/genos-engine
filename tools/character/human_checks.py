"""Reusable measurements for native character documents and sample_clip poses.

Bind, surface and hair functions use document vertex IDs. Pose functions use
zero-based rows into arrays in the same vertex order. Distances stay in model
units. Supply positions in a common head frame with +Y up and +Z forward.
"""

import numpy as np


def check_skin(mesh, bones, *, max_influences=4, tolerance=1e-5):
    """Verify the bind and all exported influences. Return unweighted bones."""
    joints = {b["name"]: b for b in bones}
    if set(joints) != {b["name"] for b in mesh["bones"]}:
        raise ValueError("Mesh and skeleton bone names differ")
    for bone in mesh["bones"]:
        if any(joints[bone["name"]][k] != bone[k] for k in ("position", "tail", "parent")):
            raise ValueError(f"Bind mismatch at {bone['name']}")
    weights = dict(mesh["weights"])
    vertices = {v[0] for v in mesh["vertices"]}
    if len(weights) != len(mesh["weights"]) or vertices != weights.keys():
        raise ValueError("Expected one influence list for each mesh vertex")
    used = set()
    for vertex, row in weights.items():
        names = {name for name, _ in row}
        if not (
            0 < len(row) <= max_influences
            and len(row) == len(names)
            and names <= joints.keys()
            and all(w > 0 for _, w in row)
            and abs(sum(w for _, w in row) - 1) < tolerance
        ):
            raise ValueError(f"Invalid influences on vertex {vertex} {row}")
        used.update(names)
    return joints.keys() - used


def check_masks(groups, clips, assignments, *, disjoint=False):
    """Verify clip-to-group assignments, optionally rejecting shared tracks."""
    tracks = {c["name"]: {t["bone"] for t in c["tracks"]} for c in clips}
    seen = set()
    for clip, group in assignments.items():
        mask = set(groups[group])
        if tracks[clip] != mask:
            raise ValueError(f"{clip} differs from {group} on {sorted(tracks[clip] ^ mask)}")
        if disjoint and seen & mask:
            raise ValueError(f"{clip} overlaps prior masks on {sorted(seen & mask)}")
        seen.update(mask)


def check_closed(faces):
    """Check native face loops for open or multiply used edges."""
    from collections import Counter

    edges = Counter()
    for _, loop in faces:
        edges.update((min(i, j), max(i, j)) for i, j in zip(loop, loop[1:] + loop[:1]))
    for edge, count in edges.items():
        if count != 2:
            raise ValueError(f"Edge {edge} belongs to {count} faces")


def hair_height(vertices, skin, hair):
    """Measure the crown difference for separate skin and hair vertex IDs."""
    if not set(skin).isdisjoint(hair):
        raise ValueError("Hair shares vertices with the skin")
    height = {i: y for i, _, y, _ in vertices}
    return max(height[i] for i in hair) - max(height[i] for i in skin)


def margin_gap(points, rim):
    """Pair upper and lower samples on a loop starting at a shared corner."""
    if len(rim) < 4 or len(rim) % 2:
        raise ValueError("Expected two shared corners and two equally sampled margins")
    y = points[rim, 1]
    return y[1 : len(y) // 2] - y[: len(y) // 2 : -1]


def mouth_motion(rest, sealed, opened, rounded, lips):
    """Return signed centre gaps at seal and opening, then the decrease in width."""
    mid = len(lips) // 4 - 1
    return (
        margin_gap(sealed, lips)[mid],
        margin_gap(opened, lips)[mid],
        np.ptp(rest[lips, 0]) - np.ptp(rounded[lips, 0]),
    )


def jaw_travel(rest, opened, parts):
    """Mean downward travel and largest displacement for each arch or tongue."""
    delta = opened - rest
    return {
        name: (-delta[ids, 1].mean(), np.linalg.norm(delta[ids], axis=1).max()) for name, ids in parts.items()
    }


def eye_exposure(points, faces, globe, skin, *, pitch, slope):
    """Count visible globe samples from the front or a horizontal oblique view.

    Use triangles or quads. One ray hits each grid cell centre over the globe.
    Exclude accessories from skin. A near-zero margin gap can still leave a
    visible globe through an uneven lid.
    """
    if pitch <= 0 or not len(globe) or not len(skin):
        raise ValueError("Supply a positive sample spacing, a globe and skin")
    x, y, z = points.T
    uv = np.column_stack([x + slope * z, y])
    uv = (uv - uv[globe].min(0)) / pitch
    width, height = np.ceil(uv[globe].max(0)).astype(int)
    # Clip each projected triangle to the globe window. Skip edge-on faces.
    triangles = faces[:, [[0, i, i + 1] for i in range(1, faces.shape[1] - 1)]].reshape(-1, 3)
    triangles = triangles[z[triangles].max(1) >= z[globe].min()]
    xy = uv[triangles]
    lo = np.maximum(np.floor(xy.min(1)).astype(int), 0)
    hi = np.minimum(np.ceil(xy.max(1)).astype(int), [width, height])
    a, b, c = xy.transpose(1, 0, 2)
    matrix = np.stack([b - a, c - a], axis=2)
    keep = (hi > lo).all(1) & (abs(np.linalg.det(matrix)) > 1e-12)
    tris = triangles[keep]
    on_globe = np.isin(tris, globe).all(1)
    on_skin = np.isin(tris, skin).all(1)
    sizes = hi[keep] - lo[keep]
    count = sizes.prod(1)
    face = np.repeat(np.arange(len(tris)), count)
    index = np.arange(len(face)) - np.repeat(count.cumsum() - count, count)
    row = sizes[face, 0]
    pixel = lo[keep][face] + np.column_stack([index % row, index // row])
    bc = np.einsum("ijk,ik->ij", np.linalg.inv(matrix[keep])[face], pixel + 0.5 - a[keep][face])
    bary = np.column_stack([1 - bc.sum(1), bc])
    hit = bary.min(1) >= -1e-7
    rays = pixel[hit] @ [1, width]
    depth = (z[tris[face[hit]]] * bary[hit]).sum(1)

    def frontmost(mask):
        layer = np.full(width * height, -np.inf)
        selected = mask[face[hit]]
        np.maximum.at(layer, rays[selected], depth[selected])
        return layer

    eye = frontmost(on_globe)
    if not np.isfinite(eye).any():
        raise ValueError("No samples hit the globe")
    return np.count_nonzero(eye > frontmost(on_skin))


def bone_angle(sample, proximal, distal):
    """Unsigned angle between two bone directions in a mesh or native pose, in degrees."""
    bones = {b["name"]: b for b in sample["bones"]}
    vectors = np.array([np.subtract(bones[k]["tail"], bones[k]["position"]) for k in (proximal, distal)])
    lengths = np.linalg.norm(vectors, axis=1)
    if not np.isfinite(lengths).all() or min(lengths) < 1e-9:
        raise ValueError("Invalid bone length")
    a, b = vectors / lengths[:, None]
    return np.degrees(np.arccos(np.clip(a @ b, -1, 1)))


def finger_bend(sample, proximal, distal):
    """Unsigned angle between proximal and distal phalanges in a native sample, in degrees."""
    return bone_angle(sample, proximal, distal)


def toe_bend(mesh, sample, foot, toes):
    """Absolute change in the included angle, independent of foot pitch and bind offset."""
    return abs(bone_angle(sample, foot, toes) - bone_angle(mesh, foot, toes))


def edge_ratios(rest, posed, a, b):
    """Return posed length over bind length for each pair of vertex rows."""
    lengths = np.linalg.norm(rest[a] - rest[b], axis=1)
    bent = np.linalg.norm(posed[a] - posed[b], axis=1)
    if not np.isfinite([lengths, bent]).all() or min(lengths.min(), bent.min()) <= 0:
        raise ValueError("Collapsed or invalid edge")
    return bent / lengths


def max_fold_deg(points, faces):
    """Largest turn between adjacent consistently wound faces of a triangle or quad patch."""
    p = np.asarray(points[faces], dtype=float)
    p -= p[:, :1].copy()
    normals = np.cross(p, np.roll(p, -1, axis=1)).sum(1)
    lengths = np.linalg.norm(normals, axis=1)
    if not np.isfinite(lengths).all() or (lengths <= 0).any():
        raise ValueError("Invalid face in patch")
    normals /= lengths[:, None]
    edges = np.stack([faces.ravel(), np.roll(faces, -1, axis=1).ravel()], axis=1)
    _, ids, counts = np.unique(np.sort(edges, axis=1), axis=0, return_inverse=True, return_counts=True)
    if (counts > 2).any() or not (counts == 2).any():
        raise ValueError("Expected a manifold patch with shared edges")
    order = np.argsort(ids.ravel())
    pairs = order[np.repeat(counts == 2, counts)].reshape(-1, 2) // faces.shape[1]
    a, b = normals[pairs].transpose(1, 0, 2)
    return np.degrees(np.arccos(np.clip((a * b).sum(1).min(), -1, 1)))


def ground_clearances(points, regions, ground_y=0):
    """Lowest signed height of each vertex region over a level support plane."""
    return np.array([points[region, 1].min() - ground_y for region in regions])


def limb_profile(points, faces, pivot, proximal, view, heights):
    """Measure both outlines at distances up a projected limb from the joint.

    Select the limb's faces in bind space, then supply their posed vertices,
    posed joint and upstream pivot, a vector toward the camera and offsets
    in model units. Each row contains the minimum and maximum signed widths.
    """
    up = np.subtract(proximal, pivot)
    across = np.cross(up, view)
    up = np.cross(view, across)
    axes = np.array([across, up], dtype=float)
    lengths = np.linalg.norm(axes, axis=1)
    if not np.isfinite(lengths).all() or min(lengths) < 1e-9:
        raise ValueError("Choose a view with a visible limb axis")
    xy = (points - pivot) @ (axes / lengths[:, None]).T
    x, y = xy[faces.ravel()].T
    dx, dy = xy[np.roll(faces, -1, axis=1).ravel()].T - [x, y]
    result = []
    for h in heights:
        hit = ((y <= h) & (y + dy > h)) | ((y > h) & (y + dy <= h))
        if not hit.any():
            raise ValueError(f"No limb outline at height {h}")
        outline = x[hit] + (h - y[hit]) * dx[hit] / dy[hit]
        result.append((outline.min(), outline.max()))
    return np.array(result)
