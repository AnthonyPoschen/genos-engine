"""Mesh geometry helpers for the rig scripts: load a mesh document's skin,
triangulate it, test points inside, measure distance to the surface, slice it.

Import it from another script in tools/character/. It reads a document saved
as JSON (`mesh_do DOC.gmesh '{"command":"save","path":"DOC.json"}'`).
"""
import json

import numpy as np


class Skin:
    def __init__(self, path, part=None, skip=("eyeball_l", "eyeball_r")):
        doc = json.load(open(path))
        mesh = doc["mesh"]
        self.doc = doc
        self.pos = {v[0]: np.array(v[1:4]) for v in mesh["vertices"]}
        self.parts = {p["name"]: set(p["vertices"]) for p in mesh["parts"]}
        drop = set()
        for s in skip:
            drop |= self.parts.get(s, set())
        # part=None: every vertex. The head is its own part, beside "body".
        every = set(self.pos) if part is None else self.parts[part]
        keep = every - drop
        tris = []
        self.faces = []
        for _, corners in mesh["faces"]:
            if not all(c in keep for c in corners):
                continue
            self.faces.append(corners)
            for k in range(1, len(corners) - 1):
                tris.append((corners[0], corners[k], corners[k + 1]))
        self.tri_ids = np.array(tris)
        ids = sorted(self.pos)
        self.index = {i: n for n, i in enumerate(ids)}
        self.ids = ids
        self.verts = np.array([self.pos[i] for i in ids])
        self.tri = self.verts[np.vectorize(self.index.get)(self.tri_ids)]

    def part_points(self, name):
        return np.array([self.pos[i] for i in sorted(self.parts[name])])

    def _hits(self, p, d):
        a, b, c = self.tri[:, 0], self.tri[:, 1], self.tri[:, 2]
        e1, e2 = b - a, c - a
        h = np.cross(d, e2)
        det = np.einsum("ij,ij->i", e1, h)
        ok = np.abs(det) > 1e-14
        f = np.where(ok, 1.0 / np.where(ok, det, 1.0), 0.0)
        s = p - a
        u = f * np.einsum("ij,ij->i", s, h)
        q = np.cross(s, e1)
        v = f * (q @ d)
        t = f * np.einsum("ij,ij->i", e2, q)
        hit = ok & (u >= 0) & (v >= 0) & (u + v <= 1) & (t > 1e-9)
        return t[hit]

    def inside(self, p):
        """Ray parity along a slightly tilted +X ray (avoids edge hits)."""
        d = np.array([1.0, 0.0123, 0.0071])
        return bool(len(self._hits(np.asarray(p, float), d / np.linalg.norm(d))) % 2)

    def distance(self, p):
        """Distance from p to the nearest triangle, and that nearest point."""
        p = np.asarray(p, float)
        best = closest_on_triangles(p, self.tri[:, 0], self.tri[:, 1], self.tri[:, 2])
        d = np.linalg.norm(best - p, axis=1)
        k = int(np.argmin(d))
        return float(d[k]), best[k]

    def ray(self, p, d):
        """Distance along d from p to the first surface hit (inf if none)."""
        d = np.asarray(d, float)
        t = self._hits(np.asarray(p, float), d / np.linalg.norm(d))
        return float(t.min()) if len(t) else float("inf")

    def chord(self, p, d):
        """The surface on both sides of p along d: (back distance, front distance)."""
        d = np.asarray(d, float)
        return self.ray(p, -d), self.ray(p, d)

    def slice_plane(self, origin, normal):
        """Segments where a plane cuts the triangles, as an (n, 2, 3) array."""
        n = np.asarray(normal, float)
        n = n / np.linalg.norm(n)
        s = (self.tri - np.asarray(origin, float)) @ n
        out = []
        for t, sd in zip(self.tri, s):
            if sd.min() >= 0 or sd.max() < 0:
                continue
            pts = []
            for i in range(3):
                j = (i + 1) % 3
                if (sd[i] < 0) != (sd[j] < 0):
                    w = sd[i] / (sd[i] - sd[j])
                    pts.append(t[i] + w * (t[j] - t[i]))
            if len(pts) == 2:
                out.append(pts)
        return np.array(out)


def closest_on_triangles(p, a, b, c):
    """Closest point on each triangle (rows of a, b, c) to p (Ericson 5.1.5)."""
    ab, ac, ap = b - a, c - a, p - a
    d1 = np.einsum("ij,ij->i", ab, ap)
    d2 = np.einsum("ij,ij->i", ac, ap)
    bp = p - b
    d3 = np.einsum("ij,ij->i", ab, bp)
    d4 = np.einsum("ij,ij->i", ac, bp)
    cp = p - c
    d5 = np.einsum("ij,ij->i", ab, cp)
    d6 = np.einsum("ij,ij->i", ac, cp)
    va = d3 * d6 - d5 * d4
    vb = d5 * d2 - d1 * d6
    vc = d1 * d4 - d3 * d2
    denom = va + vb + vc
    denom = np.where(np.abs(denom) < 1e-30, 1e-30, denom)
    out = a + ab * (vb / denom)[:, None] + ac * (vc / denom)[:, None]
    with np.errstate(divide="ignore", invalid="ignore"):
        m = (va <= 0) & (d4 - d3 >= 0) & (d5 - d6 >= 0)
        t = (d4 - d3) / ((d4 - d3) + (d5 - d6))
        out[m] = (b + (c - b) * t[:, None])[m]
        m = (vb <= 0) & (d2 >= 0) & (d6 <= 0)
        t = d2 / (d2 - d6)
        out[m] = (a + ac * t[:, None])[m]
        m = (vc <= 0) & (d1 >= 0) & (d3 <= 0)
        t = d1 / (d1 - d3)
        out[m] = (a + ab * t[:, None])[m]
        m = (d6 >= 0) & (d5 <= d6)
        out[m] = c[m]
        m = (d3 >= 0) & (d4 <= d3)
        out[m] = b[m]
        m = (d1 <= 0) & (d2 <= 0)
        out[m] = a[m]
    return out
