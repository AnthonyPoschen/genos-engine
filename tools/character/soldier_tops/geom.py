"""Geometry helpers for the soldier tops stage (tools/character/soldier_tops/).

Reads a mesh document saved as JSON by mesh_do. Gives part vertex sets (with
children), faces per part, area-weighted vertex normals, the closest point
on a set of faces (by dense samples) and rays against a set of faces.
"""
import json

import numpy as np
from scipy.spatial import cKDTree


def load(path):
    with open(path) as f:
        return json.load(f)


def save(doc, path):
    with open(path, "w") as f:
        json.dump(doc, f)


class Doc:
    def __init__(self, doc):
        self.doc = doc
        m = doc["mesh"]
        self.m = m
        self.pos = {v[0]: np.array(v[1:4], dtype=float) for v in m["vertices"]}
        self.faces = {f[0]: f[1] for f in m["faces"]}
        self.parts = {p["name"]: set(p["vertices"]) for p in m["parts"]}
        self.parent = {p["name"]: p.get("parent") for p in m["parts"]}
        self.children = {}
        for p in m["parts"]:
            self.children.setdefault(p.get("parent"), []).append(p["name"])
        self.weights = {w[0]: w[1] for w in m["weights"]}

    def under(self, name):
        out = set(self.parts[name])
        for c in self.children.get(name, []):
            out |= self.under(c)
        return out

    def part_faces(self, name, vset=None):
        s = self.under(name) if vset is None else vset
        return [fid for fid, c in self.faces.items() if all(v in s for v in c)]

    def normals(self, fids=None):
        """Area-weighted vertex normals over the given faces (all faces by default)."""
        acc = {}
        for fid in (self.faces if fids is None else fids):
            c = self.faces[fid]
            p = [self.pos[v] for v in c]
            n = np.zeros(3)
            for k in range(1, len(c) - 1):
                n += np.cross(p[k] - p[0], p[k + 1] - p[0])
            for v in c:
                acc[v] = acc.get(v, 0) + n
        return {v: n / (np.linalg.norm(n) or 1.0) for v, n in acc.items()}

    def tris(self, fids):
        out = []
        for fid in fids:
            c = self.faces[fid]
            for k in range(1, len(c) - 1):
                out.append((self.pos[c[0]], self.pos[c[k]], self.pos[c[k + 1]]))
        return np.array(out).reshape(-1, 3, 3)


class Surface:
    """Closest point and rays on a triangle set."""

    def __init__(self, tri, step=0.004):
        self.tri = tri
        self.cent = tri.mean(axis=1)
        self.ctree = cKDTree(self.cent)
        # Dense samples for closest-point distance.
        pts, own = [], []
        for i, t in enumerate(tri):
            e = max(np.linalg.norm(t[1] - t[0]), np.linalg.norm(t[2] - t[0]), np.linalg.norm(t[2] - t[1]))
            k = max(1, int(np.ceil(e / step)))
            for a in range(k + 1):
                for b in range(k + 1 - a):
                    u, v = a / k, b / k
                    pts.append(t[0] + u * (t[1] - t[0]) + v * (t[2] - t[0]))
                    own.append(i)
        self.pts = np.array(pts)
        self.own = np.array(own)
        self.tree = cKDTree(self.pts)
        n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
        self.fn = n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12)
        self.span = float(np.max(np.linalg.norm(tri - self.cent[:, None, :], axis=2))) if len(tri) else 0.0

    def closest(self, p):
        d, k = self.tree.query(p)
        return d, self.pts[k], self.fn[self.own[k]]

    def ray(self, o, d, tmax):
        """Nearest hit t (> 0) of the ray o + t d within tmax, or None."""
        mid = o + d * tmax * 0.5
        cand = self.ctree.query_ball_point(mid, tmax * 0.5 + self.span)
        if not cand:
            return None
        t3 = self.tri[cand]
        a, b, c = t3[:, 0], t3[:, 1], t3[:, 2]
        e1, e2 = b - a, c - a
        h = np.cross(d, e2)
        det = np.einsum("ij,ij->i", e1, h)
        ok = np.abs(det) > 1e-14
        f = np.where(ok, 1.0 / np.where(ok, det, 1.0), 0.0)
        s = o - a
        u = f * np.einsum("ij,ij->i", s, h)
        q = np.cross(s, e1)
        v = f * (q @ d)
        t = f * np.einsum("ij,ij->i", e2, q)
        hit = ok & (u >= -1e-6) & (v >= -1e-6) & (u + v <= 1 + 1e-6) & (t > 1e-7) & (t < tmax)
        if not np.any(hit):
            return None
        return float(t[hit].min())
