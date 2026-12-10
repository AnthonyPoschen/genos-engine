"""Small helpers that write genos mesh documents (JSON) from Python geometry:
quad spheres, boxes and strips, for the soldier v2 hard kit cages."""
import hashlib
import json

import numpy as np


def quad_sphere(n):
    """A cube with n x n quads a side, pushed onto the unit sphere. Returns
    (directions [V, 3], faces [[i, j, k, l]]), faces wound outward."""
    index = {}
    pts = []
    faces = []

    def vid(p):
        key = tuple(np.round(p, 9))
        if key not in index:
            index[key] = len(pts)
            pts.append(p)
        return index[key]

    axes = [(0, 1, 2), (1, 2, 0), (2, 0, 1)]
    for a, b, c in axes:
        for sign in (1.0, -1.0):
            grid = [[None] * (n + 1) for _ in range(n + 1)]
            for i in range(n + 1):
                for j in range(n + 1):
                    p = np.zeros(3)
                    p[a] = sign
                    p[b] = -1 + 2 * i / n
                    p[c] = -1 + 2 * j / n
                    grid[i][j] = vid(p)
            for i in range(n):
                for j in range(n):
                    q = [grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]]
                    faces.append(q if sign > 0 else q[::-1])
    d = np.array(pts)
    d /= np.linalg.norm(d, axis=1)[:, None]
    return d, faces


def box(center, size, n):
    """A closed box of n x n quads a side, axis aligned. Returns (points, faces)."""
    d, faces = quad_sphere(n)
    # undo the sphere: back onto the cube
    cube = d / np.max(np.abs(d), axis=1)[:, None]
    return np.asarray(center) + cube * (np.asarray(size) / 2.0), faces


class Doc:
    """Collects parts and writes a mesh document."""

    def __init__(self, name):
        self.name = name
        self.pts = []
        self.faces = []
        self.parts = []

    def add(self, part, points, faces, parent=None, material=None, color=None):
        base = len(self.pts)
        self.pts.extend([list(map(float, p)) for p in points])
        used = sorted({base + v for f in faces for v in f})
        self.faces.extend([[base + v for v in f] for f in faces])
        if part is None:
            return
        self.parts.append({"name": part, "parent": parent, "vertices": [v + 1 for v in used],
                           "relation": {"kind": "unique"}, "color": color, "material": material})

    def write(self, path):
        key = hashlib.sha256(("soldier-v2-" + self.name).encode()).hexdigest()[:16]
        mesh = {
            "vertices": [[i + 1] + p for i, p in enumerate(self.pts)],
            "faces": [[i + 1, [v + 1 for v in f]] for i, f in enumerate(self.faces)],
            "uvs": [], "objects": [], "bones": [], "weights": [], "correctives": [], "seams": [],
            "parts": self.parts, "part_seams": [],
            "selection": {"mode": "face", "vertices": [], "edges": [], "faces": []},
            "saved_selections": [], "slots": [], "references": [], "multires": None, "mask": [],
            "groups": {"list": [], "active": [], "live_mirror": None}, "checkpoints": [],
            "current_checkpoint": None, "regions": [], "feature_lines": [], "subject": None,
            "texture": None, "clips": [], "next_vertex": len(self.pts) + 1, "next_face": len(self.faces) + 1,
        }
        doc = {"format": "genos-mesh-document", "version": 1, "key": key, "skeleton": None, "anim": None,
               "clip_sets": [], "actions": [], "sockets": [], "mesh": mesh}
        json.dump(doc, open(path, "w"))
