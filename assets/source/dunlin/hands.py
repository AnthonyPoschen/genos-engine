"""Continuous palm, four unequal knuckles and an opposed thumb, in mm."""

import numpy as np
from forms import bridge, solid
from scipy.interpolate import PchipInterpolator

# Longitudinal stations bracket the two moving creases and the nail.
STATIONS = np.array(
    [
        0,
        0.075,
        0.16,
        0.26,
        0.35,
        0.40,
        0.45,
        0.50,
        0.555,
        0.61,
        0.66,
        0.70,
        0.74,
        0.78,
        0.82,
        0.865,
        0.91,
        0.95,
        0.98,
        0.995,
    ]
)
# The palm arches under the ring and little fingers.
FINGERS = {
    "index": (309, 830, 117, 79, 1.00, 0.89, 2.6),
    "middle": (312, 828, 95, 86, 1.04, 1.00, 1),
    "ring": (310, 831, 73, 80, 0.96, 1.14, -1.3),
    "pinky": (304, 836, 52, 64, 0.83, 1.24, -4.3),
}
THUMB = np.array(
    [
        0,
        0.12,
        0.22,
        0.30,
        0.37,
        0.45,
        0.53,
        0.61,
        0.66,
        0.72,
        0.78,
        0.84,
        0.90,
        0.95,
        0.98,
        0.995,
    ]
)
ANGLE = np.arange(16) * np.pi / 8


def finger(name, leather):
    x, y, z, length, size, curl, splay = FINGERS[name]
    t = STATIONS
    bend = curl * np.interp(
        t,
        [0, 0.32, 0.40, 0.49, 0.61, 0.70, 0.78, 1],
        [0.025, 0.19, 0.44, 0.72, 0.78, 0.965, 1.12, 1.15],
    )
    # Integrate the changing tangent. Never shorten the middle phalanx
    # to produce curl, since it also has to straighten convincingly.
    angle = (bend[:-1] + bend[1:]) * 0.5
    arc = np.diff(t) * (length + leather * 0.7)
    center = np.column_stack(
        [
            x - np.r_[0, np.cumsum(arc * np.sin(angle))],
            y - np.r_[0, np.cumsum(arc * np.cos(angle))],
            z + splay * t,
        ]
    )
    depth = np.array(
        [
            12.5,
            11.7,
            10.4,
            9.7,
            9.6,
            9.9,
            9.6,
            8.8,
            8.4,
            8.1,
            8.1,
            8.3,
            8,
            7.6,
            7.6,
            7.65,
            7.2,
            6,
            4,
            2,
        ]
    )
    width = np.array(
        [
            11,
            6.9,
            8.75,
            9.3,
            9.4,
            9.8,
            9.5,
            8.8,
            8.4,
            8,
            8.1,
            8.4,
            8.2,
            7.9,
            7.8,
            7.8,
            7.45,
            6.2,
            4.1,
            2,
        ]
    )
    thick = leather * np.minimum(1, t * 20) * np.minimum(1, (1 - t) * 16)
    dorsal = np.sin(ANGLE)
    side = np.cos(ANGLE)
    # Flatten only the nail bed. Leave the opposing side full at the pad.
    d = (
        size * depth[:, None]
        + (1.45 - 1.12 * np.exp(-(((t[:, None] - 0.86) / 0.11) ** 2))) * thick[:, None]
    ) * dorsal
    d -= (
        np.maximum(0, dorsal - 0.68)
        * np.exp(-(((t[:, None] - 0.866) / 0.091) ** 4))
        * 3.7
    )
    w = (
        size * width[:, None]
        + np.minimum(0.91, np.maximum(0, 7 * (t[:, None] - 0.09))) * thick[:, None]
    ) * side
    return center[:, None, :] + np.stack(
        [d * np.cos(bend[:, None]), -d * np.sin(bend[:, None]), w], axis=2
    )


def thumb(leather):
    # From the thenar pad to the joint at the base of the visible thumb,
    # then a broad distal pad. The nail faces away from the index.
    curve = PchipInterpolator(
        [0, 0.30, 0.61, 0.82, 1],
        [
            [291, 875, 119],
            [271, 851, 136],
            [258, 826, 141],
            [255, 809, 140],
            [255, 796 - 0.24 * leather, 137],
        ],
        axis=0,
    )
    t = THUMB
    tangent = curve(t, 1)
    tangent /= np.linalg.norm(tangent, axis=1)[:, None]
    v = np.column_stack([-tangent[:, 1], tangent[:, 0], np.zeros(len(t))])
    v /= np.linalg.norm(v, axis=1)[:, None]
    u = np.cross(tangent, v)
    wide = np.array(
        [
            21,
            19.6,
            16.8,
            14.4,
            13,
            12,
            11.6,
            12.1,
            11.8,
            11.4,
            11.6,
            11.6,
            11.1,
            9,
            6,
            3,
        ]
    )
    deep = np.array(
        [
            17,
            16.7,
            15.6,
            14.7,
            13.4,
            12,
            11.3,
            11.6,
            11.1,
            10.8,
            10.8,
            10.6,
            9.7,
            8,
            5,
            2.4,
        ]
    )
    extra = leather * np.minimum(1, (1 - t) * 20) * 1.35
    angle = ANGLE[None, :] + t[:, None] * 0.58
    across = (wide + extra)[:, None] * np.sin(angle)
    pad = (deep + extra)[:, None] * np.cos(angle)
    pad -= (
        np.maximum(0, np.cos(angle) - 0.72)
        * np.exp(-(((t[:, None] - 0.85) / 0.103) ** 4))
        * 4
    )
    return (
        curve(t)[:, None, :]
        + across[:, :, None] * v[:, None, :]
        + pad[:, :, None] * u[:, None, :]
    )


def outline(quads):
    edges = {}
    for row in quads:
        for i, j in zip(row, np.roll(row, -1)):
            if (j, i) in edges:
                del edges[j, i]
            else:
                edges[i, j] = True
    links = dict(edges.keys())
    ring = [next(iter(links))]
    for _ in range(len(links) - 1):
        ring.append(links[ring[-1]])
    return np.array(ring)


def surface(side, label, leather):
    points = []
    faces = []
    digits = {}

    def row(p):
        start = len(points)
        points.extend(p)
        return np.arange(start, len(points))

    def cap(ring):
        tip = row([np.mean(np.asarray(points)[ring], axis=0)])
        faces.extend([[a, b, tip[0]] for a, b in zip(np.roll(ring, 1), ring)])
        return tip

    def join(name, root, slices):
        rows = [root]
        for section in slices:
            ring = row(section)
            faces.extend(bridge(rows[-1], ring))
            rows.append(ring)
        digits[name] = rows + [cap(rows[-1])]

    bases = []
    for name in FINGERS:
        sections = finger(name, leather)
        if bases:
            root = np.empty(16, dtype=int)
            root[-2:] = bases[-1][10:8:-1]
            root[:3] = bases[-1][8:5:-1]
            root[3:14] = row(sections[0, 3:14])
            for i in range(-2, 3):
                k = root[i]
                points[k] = 0.5 * (points[k] + sections[0, i])
                points[k][1] += 3 - 6 * (1 - abs(i) / 2)
        else:
            root = row(sections[0])
        bases.append(root)
        join(name, root, sections[1:])
    rim = outline(bases)
    t = np.arange(len(rim)) * 2 * np.pi / len(rim)
    # Build the metacarpal fan from the knuckles to a tapered wrist.
    # Remove a broad window spanning the radial side and the palm.
    hole = []
    profile = [
        (844, 15, 44),
        (852, 16, 45),
        (866, 18, 46),
        (881, 20, 45),
        (894, 21, 42),
        (901, 21.5, 39),
        (907, 22, 36),
        (913, 23, 34),
    ]
    if leather:
        profile.extend(
            [(919, 26, 36), (924, 26.5, 36), (925.5, 25.8, 35.2), (926, 24.5, 34)]
        )
    for k, (h, w, d) in enumerate(profile):
        z = 84 + (d + leather * 2) * np.cos(t)
        depth = (w + leather * 2) * np.sin(t)
        back = np.clip(depth / 10, 0, 1)
        tendons = sum(
            np.exp(-(((z - 84 - (v[2] - 84) * (912 - h) / 82) / 4.2) ** 2))
            for v in FINGERS.values()
        )
        depth += back * (3.2 * tendons - 1) * np.exp(-(((h - 855) / 38) ** 2))
        palm = np.clip(-depth / 10, 0, 1)
        depth -= (
            palm
            * (
                9 * np.exp(-(((z - 109) / 19) ** 2))
                + 3 * np.exp(-(((z - 55) / 15) ** 2))
                - 3 * np.exp(-(((z - 80) / 17) ** 2))
            )
            * np.exp(-(((h - 877) / 28) ** 2))
        )
        x = 307 + depth - 3.5 * np.cos(t) ** 2
        y = h + np.clip((842 - h + 14) / 12, 0, 1) * np.maximum(0, (76 - z) * 0.19)
        ring = row(np.column_stack([x, y, z]))
        for i in range(len(t)):
            quad = [rim[i], rim[i - 1], ring[i - 1], ring[i]]
            if 2 <= k <= 4 and (i == 0 or i >= len(t) - 4):
                hole.append(quad)
            else:
                a, b, c, d = quad
                faces.extend([[a, b, c], [a, c, d]])
        rim = ring
    edge = outline(hole)
    sections = thumb(leather)

    # Match orientation to the palm before extending the thumb. A fixed
    # starting corner twists the web even when the rings have equal sizes.
    def distance(ids):
        return np.linalg.norm(np.asarray(points)[ids] - sections[1])

    edge = min([np.roll(edge, i) for i in range(len(edge))], key=distance)
    join("thumb", edge, sections[1:])
    if not leather:
        # Preserve the olecranon through a deep bend. Span the inside
        # crease with several small rings rather than one long chord.
        profile = np.asarray(
            [
                (913, 307, 84, 23, 34),
                (931, 310, 81, 26, 32),
                (981, 310, 70, 29, 37),
                (1055, 302, 49, 39, 49),
                (1097, 294, 35, 46, 54),
                (1125, 286, 23, 47, 51),
                (1153, 280, 3, 43, 46),
                (1179, 272, 1, 44, 46),
                (1205, 265, -2, 43, 46),
                (1249, 255, 0, 52, 56),
                (1300, 240, -3, 55, 60),
                (1358, 224, -7, 60, 63),
                (1366, 221, -7, 58, 60),
                (1372, 219, -7, 53, 55),
            ]
        )
        sections = PchipInterpolator(profile[:, 0], profile, axis=0)
        for h, x, z, w, d in sections(
            np.r_[np.arange(924, 1358, 11), 1358, 1366, 1372]
        ):
            ring = row(
                np.column_stack(
                    [
                        x + w * np.sin(t),
                        np.full_like(t, h),
                        z + d * np.cos(t) + 1.2 * np.sin(3 * t + 0.01 * h),
                    ]
                )
            )
            faces.extend(bridge(rim[::-1], ring[::-1]))
            rim = ring
    cap(rim[::-1])
    used, indices = np.unique(faces, return_inverse=True)
    p = np.array(points)[used]
    tris = indices.reshape(-1, 3)
    loops = {
        name: [np.searchsorted(used, ids) for ids in rows]
        for name, rows in digits.items()
    }
    # Smooth across the web and thumb root while retaining knuckle relief.
    blend = np.where((p[:, 1] > 838) & (p[:, 1] < 904), 0.25, 0.0)
    for name, rows in loops.items():
        for i, ids in enumerate(rows[:4]):
            rates = (
                [0.68, 0.55, 0.3, 0.12] if name == "thumb" else [0.45, 0.36, 0.2, 0.08]
            )
            blend[ids] = rates[i]
    i = tris.ravel()
    j = np.roll(tris, -1, axis=1).ravel()
    for _ in range(4):
        acc = np.zeros_like(p)
        np.add.at(acc, i, p[j])
        p += blend[:, None] * (acc / np.bincount(i)[:, None] - p)
    p[:, 0] *= side
    part = ("glove_" if leather else "hand_") + label
    solid(part, "leather" if leather else "skin", p, tris)
    return part, loops


def glove(side, label):
    return dict(surface(side, label, leather) for leather in (True, False))


def landmarks(mesh, hands):
    """Map each texel back to a finger station and a side of the pad."""
    data = np.zeros((len(mesh["vertices"]), 4))
    parts = {part["name"]: part["vertices"] for part in mesh["parts"]}
    for name, loops in hands.items():
        vertices = np.array(parts[name]) - 1
        for digit, rows in loops.items():
            is_thumb = digit == "thumb"
            stations = THUMB if is_thumb else STATIONS
            for t, row in zip(stations[1:], rows[1:-1], strict=True):
                angle = ANGLE + t * 0.58 if is_thumb else ANGLE
                dorsal = np.cos(angle) if is_thumb else np.sin(angle)
                across = np.sin(angle) if is_thumb else np.cos(angle)
                data[vertices[row]] = np.column_stack(
                    [np.full(16, t), dorsal, across, np.full(16, is_thumb)]
                )
            data[vertices[rows[-1]]] = [1, 0, 0, is_thumb]
    return data
