"""Shared reads of a saved Genos mesh document (JSON form) for the soldier
texture pass: faces, parts, the part that owns each face, its root part,
and the atlas each face goes to (config.json)."""

from __future__ import annotations

import json
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent


def load_config(path: str | None = None) -> dict:
    """The config; a config with `extends` (a file beside it) is that file
    with these keys replaced."""
    p = Path(path or HERE / "config.json")
    cfg = json.loads(p.read_text())
    if "extends" in cfg:
        base = load_config(str(p.parent / cfg.pop("extends")))
        base.update(cfg)
        cfg = base
    return cfg


class Doc:
    def __init__(self, path: str):
        self.path = Path(path)
        self.data = json.loads(self.path.read_text())
        m = self.data["mesh"]
        self.mesh = m
        self.vid = {}
        pos = []
        for i, (vid, x, y, z) in enumerate(m["vertices"]):
            self.vid[vid] = i
            pos.append((x, y, z))
        self.pos = np.array(pos, dtype=np.float64)
        self.face_ids = [f[0] for f in m["faces"]]
        self.faces = [f[1] for f in m["faces"]]
        self.parts = {p["name"]: p for p in m["parts"]}
        self.part_verts = {p["name"]: set(p["vertices"]) for p in m["parts"]}
        self._owner = None

    def parent(self, name):
        return self.parts[name].get("parent")

    def depth(self, name):
        d = 0
        while self.parent(name):
            name = self.parent(name)
            d += 1
        return d

    def root(self, name):
        while self.parent(name):
            name = self.parent(name)
        return name

    def ancestors(self, name):
        out = [name]
        while self.parent(name):
            name = self.parent(name)
            out.append(name)
        return out

    def owners(self):
        """The deepest part holding every corner of each face (or None)."""
        if self._owner is None:
            order = sorted(self.parts, key=lambda n: -self.depth(n))
            # Index: vertex -> parts holding it, to test only candidate parts.
            holds = {}
            for n in order:
                for v in self.part_verts[n]:
                    holds.setdefault(v, []).append(n)
            rank = {n: i for i, n in enumerate(order)}
            out = []
            for f in self.faces:
                cand = set(holds.get(f[0], []))
                for v in f[1:]:
                    cand &= set(holds.get(v, []))
                    if not cand:
                        break
                out.append(min(cand, key=rank.get) if cand else None)
            self._owner = out
        return self._owner

    def face_points(self, k):
        return self.pos[[self.vid[v] for v in self.faces[k]]]

    def face_area(self, k):
        p = self.face_points(k)
        a = 0.0
        for i in range(1, len(p) - 1):
            a += 0.5 * np.linalg.norm(np.cross(p[i] - p[0], p[i + 1] - p[0]))
        return a


def atlas_of(doc: Doc, cfg: dict):
    """Per face: (atlas name, density weight). Faces of no part follow the
    nearest face that has one (config `orphan_atlas`)."""
    owners = doc.owners()
    roots = cfg["atlas_roots"]
    weights = cfg["density_weights"]
    out = []
    for k, part in enumerate(owners):
        if part is None:
            out.append((cfg["orphan_atlas"], 1.0))
            continue
        chain = doc.ancestors(part)
        atlas = next((roots[n] for n in chain if n in roots), cfg["orphan_atlas"])
        w = next((weights[n] for n in chain if n in weights), 1.0)
        if any("_under_" in n for n in chain):
            w = min(w, cfg["hidden_weight"])
        out.append((atlas, w))
    return out
