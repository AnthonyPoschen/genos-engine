"""Bake one padded atlas for the native mesh and the portable preview."""

import numpy as np
from finishes import shade
from hands import landmarks
from PIL import Image
from scipy.ndimage import distance_transform_edt, gaussian_filter
from scipy.spatial import cKDTree


def patches(triangles):
    shared = {}
    neighbors = [[] for _ in triangles]
    for i, (a, b, c) in enumerate(triangles):
        for edge in [(a, b), (b, c), (c, a)]:
            other = shared.get(edge[::-1])
            if other is not None:
                neighbors[i].append(other)
                neighbors[other].append(i)
            shared[edge] = i
    unseen = set(range(len(triangles)))
    for seed in range(len(triangles)):
        if seed not in unseen:
            continue
        unseen.remove(seed)
        group = [seed]
        for current in group:
            for neighbor in neighbors[current]:
                if neighbor in unseen:
                    unseen.remove(neighbor)
                    group.append(neighbor)
        yield group


def overlap(plane):
    low, high = plane.min(axis=1), plane.max(axis=1)
    for start in range(0, len(plane), 128):
        rows = slice(start, start + 128)
        pairs = (low[rows, None, 0] < high[:, 0]) & (high[rows, None, 0] > low[:, 0])
        pairs &= (low[rows, None, 1] < high[:, 1]) & (high[rows, None, 1] > low[:, 1])
        a, b = np.nonzero(np.triu(pairs, k=start + 1))
        if not len(a):
            continue
        left, right = plane[start + a], plane[b]
        sides = np.concatenate(
            [left - np.roll(left, 1, axis=1), right - np.roll(right, 1, axis=1)], axis=1
        )
        axes = sides[:, :, ::-1] * [-1, 1]
        u = left @ axes.transpose(0, 2, 1)
        v = right @ axes.transpose(0, 2, 1)
        widths = np.minimum(u.max(axis=1), v.max(axis=1)) - np.maximum(
            u.min(axis=1), v.min(axis=1)
        )
        if np.any(np.all(widths > 1e-9, axis=1)):
            return True
    return False


def layers(triangles, axis):
    plane = np.delete(triangles, axis, axis=2)
    if not overlap(plane):
        yield np.arange(len(plane))
        return
    order = np.argsort(triangles[:, :, axis].mean(axis=1), kind="stable")
    for half in np.array_split(order, 2):
        for layer in layers(triangles[half], axis):
            yield half[layer]


PORTRAIT_WEIGHT = 2.66


def charts(pieces):
    groups = []
    start = 0
    for part, finish, points, triangles in pieces:
        a, b, c = points[triangles].transpose(1, 0, 2)
        normal = np.cross(b - a, c - a)
        axis = abs(normal).argmax(axis=1)
        view = (axis + 1) * np.sign(normal[np.arange(len(axis)), axis])
        weight = PORTRAIT_WEIGHT if finish in ("eye", "portrait", "ear") else 1
        if part in ("hand_l", "hand_r", "glove_l", "glove_r"):
            weight = 2.25
        if part in (
            "tee",
            "shorts",
            "sock_l",
            "sock_r",
            "leg_l",
            "leg_r",
        ):
            weight = 0.78
        for side in np.unique(view):
            selected = np.flatnonzero(view == side)
            u, v = (int(abs(side)) % 3, (int(abs(side)) + 1) % 3)
            for patch in patches(triangles[selected]):
                patch_ids = selected[patch]
                for layer in layers(points[triangles[patch_ids]], int(abs(side)) - 1):
                    ids = patch_ids[layer]
                    plane = points[triangles[ids]][:, :, [u, v]] * [np.sign(side), -1]
                    plane = (plane - plane.min(axis=(0, 1))) * weight
                    groups.append(
                        (plane.max(axis=(0, 1)), plane, ids + start, part, finish)
                    )
        start += len(triangles)
    return sorted(groups, key=lambda item: -item[0][1])


def pack(groups, size):
    def arrange(scale):
        layout = []
        x = y = h = 0
        for dimensions, *_ in groups:
            w, d = np.ceil(dimensions * scale).astype(int) + 10
            if x + w > size:
                y += h
                x = h = 0
            if y + d > size or w > size:
                return None
            layout.append((x, y, w, d))
            x += w
            h = max(h, d)
        return layout

    lo, hi = 0, 4
    for _ in range(16):
        mid = (lo + hi) / 2
        if arrange(mid):
            lo = mid
        else:
            hi = mid
    print(
        f"{len(groups)} charts, {lo:.2f} px/mm cloth, {lo * PORTRAIT_WEIGHT:.2f} px/mm portrait"
    )
    return lo, arrange(lo)


def layer_ambient(points, faces, parts, solids):
    # Independently removable pieces must not leave silhouettes baked into
    # the wearer. Sample a local neighbourhood only within one garment.
    families = {}
    # Gather triangles by their original solids. Vertex counts no longer
    # give offsets because the face and ears share the attachment loops.
    owner_of = {part["name"]: part["parent"] or part["name"] for part in parts}
    start = 0
    for name, _, _, triangles in solids:
        owner = owner_of[name]
        if name in ("shorts", "breast_pockets", "shirt_collar"):
            owner = name
        end = start + len(triangles)
        families.setdefault(owner, []).append(faces[start:end])
        start = end
    colour = np.ones(len(points))
    for surfaces in families.values():
        ids, local = np.unique(np.concatenate(surfaces), return_inverse=True)
        colour[ids] = ambient(points[ids], local.reshape(-1, 3))
    return colour


def ambient(points, faces):
    a, b, c = points[faces].transpose(1, 0, 2)
    cross = np.cross(b - a, c - a)
    twice_area = np.linalg.norm(cross, axis=1)
    normal = np.zeros_like(points)
    for k in range(3):
        np.add.at(normal, faces[:, k], cross)
    normal /= np.maximum(1e-8, np.linalg.norm(normal, axis=1, keepdims=True))
    rng = np.random.default_rng(37)
    samples = max(1400, int(twice_area.sum() * 0.022))
    f = rng.choice(len(faces), samples, p=twice_area / twice_area.sum())
    sample = np.einsum("ik,ikj->ij", rng.dirichlet([1, 1, 1], len(f)), points[faces[f]])
    tree = cKDTree(sample)
    values = []
    for i in range(0, len(points), 1024):
        p = points[i : i + 1024]
        n = normal[i : i + 1024]
        dist, idx = tree.query(p + n * 8, 80)
        delta = sample[idx] - p[:, None, :]
        facing = (delta * n[:, None, :]).sum(axis=2)
        cover = np.clip(
            (facing - 0.8) / np.maximum(2, np.linalg.norm(delta, axis=2)), 0, 1
        )
        values.extend(
            np.clip(1 - 2.5 * np.mean(cover * np.exp(-dist / 29), axis=1), 0.32, 1)
        )
    return np.array(values)


def raster(uv):
    low = np.floor(uv.min(axis=1)).astype(int)
    width, height = (np.ceil(uv.max(axis=1)).astype(int) + 1 - low).T
    counts = width * height
    face = np.repeat(np.arange(len(uv)), counts)
    k = np.arange(len(face)) - np.repeat(np.cumsum(counts) - counts, counts)
    x, y = low[face].T
    x += k % width[face]
    y += k // width[face]
    a, b, c = uv.transpose(1, 0, 2)
    matrix = np.linalg.inv(np.stack([b - a, c - a], axis=2))
    ab = np.einsum("ijk,ik->ij", matrix[face], np.stack([x, y], axis=1) + 0.5 - a[face])
    weights = np.column_stack((1 - ab.sum(axis=1), ab))
    keep = weights.min(axis=1) >= -1e-8
    return x[keep], y[keep], face[keep], weights[keep]


def bake(pieces, doc, folder, size, hands):
    mesh = doc["mesh"]
    points = np.array(mesh["vertices"])[:, 1:] * 1000
    faces = np.array([f for _, f in mesh["faces"]]) - 1
    digits = landmarks(mesh, hands)
    ao = layer_ambient(points, faces, mesh["parts"], pieces)
    groups = charts(pieces)
    scale, rects = pack(groups, size)
    uv = np.empty((*faces.shape, 2))
    colour = np.zeros((size, size, 3), np.uint8)
    orm = np.full_like(colour, (255, 220, 0))
    normal = np.full_like(colour, (128, 128, 255))
    rng = np.random.default_rng(191)
    for (_, plane, ids, part, finish), (left, top, w, h) in zip(groups, rects):
        chart = plane * scale + 5
        uv[ids] = (chart + [left, top]) / size
        use = faces[ids]
        x, y, i, bary = raster(chart)
        pixels = (y * w + x)[bary.min(axis=1) > 1e-7]
        if len(np.unique(pixels)) != len(pixels):
            raise ValueError(f"Overlapping texel interiors on {part}")
        if not len(i):
            x, y = np.array([w // 2]), np.array([h // 2])
            i, bary = np.array([0]), np.full((1, 3), 1 / 3)
        corners = use[i]
        p = np.einsum("ij,ijk->ik", bary, points[corners])
        occlusion = (ao[corners] * bary).sum(axis=1)
        coords = None
        if part in hands:
            coords = np.einsum("ij,ijk->ik", bary, digits[corners])
        rgb, rough, metal, height = shade(part, finish, p, rng, coords)
        patch = np.zeros((h, w, 3), np.uint8)
        patch[y, x] = np.clip(rgb, 0, 255)
        packed = np.zeros_like(patch)
        packed[y, x, 0] = 255 * occlusion
        packed[y, x, 1] = rough
        packed[y, x, 2] = metal
        empty = np.ones((h, w), bool)
        empty[y, x] = False
        r, c = distance_transform_edt(
            empty, return_distances=False, return_indices=True
        )
        relief = np.zeros((h, w))
        relief[y, x] = height
        dy, dx = np.gradient(gaussian_filter(relief[r, c], 0.58))
        ny, nx = dy * scale, -dx * scale
        slope = np.stack([nx, ny, np.ones_like(ny)], axis=2)
        slope /= np.linalg.norm(slope, axis=2, keepdims=True)
        region = np.s_[top : top + h, left : left + w]
        normal[region] = np.clip((1 + slope) * 127.5, 0, 255)
        colour[region] = patch[r, c]
        orm[region] = packed[r, c]
    for name, data in [("albedo", colour), ("normal", normal), ("orm", orm)]:
        Image.fromarray(data).save(folder / f"dunlin_{name}.png", compress_level=3)
    for (fid, vs), mapped in zip(mesh["faces"], uv.tolist()):
        mesh["uvs"].extend([[fid, vertex, u, v] for vertex, (u, v) in zip(vs, mapped)])
    return uv
