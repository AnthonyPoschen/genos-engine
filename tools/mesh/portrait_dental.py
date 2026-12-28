"""Simple closed front crowns and tongue for the B12 pocket, in millimetres."""

import numpy as np

_PARTS = ("teeth_upper", "teeth_lower", "tongue")


def _shell(mesh, part, surface, n):
    # Project a cube grid to avoid poles on the visible tips.
    keys = {}

    def vertex(key):
        key = tuple(key)
        if key not in keys:
            i = mesh["next_vertex"]
            mesh["next_vertex"] += 1
            keys[key] = i
            point = surface(*(2 * np.array(key) / n - 1))
            mesh["vertices"].append([i, *(np.array(point) / 1000).tolist()])
            part["vertices"].append(i)
        return keys[key]

    for k in range(3):
        for side in (0, n):
            for i in range(n):
                for j in range(n):
                    quad = [
                        vertex(np.roll([side, i + u, j + v], k))
                        for u, v in ((0, 0), (1, 0), (1, 1), (0, 1))
                    ]
                    mesh["faces"].append(
                        [mesh["next_face"], quad if side else quad[::-1]]
                    )
                    mesh["next_face"] += 1


def _crown(centre, width, upper):
    def point(u, v, w):
        # Round the corners, taper the incisal edge and curve the arch.
        d = (u**4 + v**4 + w**4) ** (1 / 4)
        u, v, w = u / d, v / d, w / d
        root = v if upper else -v
        x = centre + width * u * (0.48 - 0.024 * root**2)
        z = (116.8 if upper else 115.4) - 0.038 * x * x + w * (1.57 + 0.28 * root)
        y = 1614 + (2.05 if upper else -2.65) + 2.19 * v
        return x, y, z

    return point


def _tongue(u, v, w):
    d = np.sqrt(u * u + v * v + w * w)
    u, v, w = u / d, v / d, w / d
    x = 10 * u * (1 - 0.14 * w)
    return (
        x,
        1612 + 3.55 * v - 0.75 * w - 0.45 * np.exp(-((x / 2) ** 2)),
        104.7 + 6.6 * w,
    )


def build(doc):
    """Add a simplified dental study to a fresh B12 static head."""
    m = doc["mesh"]
    if any(part["name"] in _PARTS for part in m["parts"]):
        raise ValueError("already has dental parts")
    for name in _PARTS:
        part = {
            "name": name,
            "parent": None,
            "relation": {"kind": "unique"},
            "color": None,
            "material": None,
            "vertices": [],
        }
        m["parts"].append(part)
        if name == "tongue":
            _shell(m, part, _tongue, 8)
        else:
            upper = name == "teeth_upper"
            widths = (6.3, 4.6, 3.4) if upper else (4.8, 4.7, 4.1)
            for sign in (-1, 1):
                start = 0
                for width in widths:
                    _shell(
                        m, part, _crown(sign * (start + 0.5 * width), width, upper), 4
                    )
                    start += width
    return {"crowns": 12, "tongue_quads": 384}


def open_jaw(doc, amount):
    """Move the lower crowns and tongue after portrait_mouth.open_jaw."""
    if not 0 <= amount <= 1:
        raise ValueError("expected jaw opening in [0,1]")
    if not amount:
        return
    m = doc["mesh"]
    rows = {r[0]: r for r in m["vertices"]}
    for part in m["parts"]:
        if part["name"] not in ("teeth_lower", "tongue"):
            continue
        angle = np.deg2rad(6) * amount * (0.7 if part["name"] == "tongue" else 1)
        c, s = np.cos(angle), np.sin(angle)
        for i in part["vertices"]:
            r = rows[i]
            y, z = r[2] - 1.644, r[3] - 0.045
            r[2:] = [1.644 + c * y - s * z, 0.045 + s * y + c * z]
