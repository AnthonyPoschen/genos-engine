"""Swap the body's ears for the head template's new ears.

The body's head is the template placed at x * 1.06, y + 1.535, z + 0.0599. The
old ear sat in the head grid's 6-vertex ear hole; after the subdivision that
hole is a 12-vertex ring. This tool finds the faces inside that ring on the
body (old ear) and in the new template (new ear), writes the new ears as a
document with their ring vertices moved onto the body's ring, and writes a
mesh_do step list: delete the old ear faces, import the new ears, weld the two
rings. `ear_swap.py --parts DOC OUT` then writes the part step: the new
vertices into the body and head parts, the ears named ear_l and ear_r.
"""
import argparse
import json
import sys

import numpy as np
from scipy.spatial import cKDTree



class Doc:
    """A mesh document with named root parts, written as JSON."""

    def __init__(self, key):
        self.key, self.pts, self.faces, self.parts = key, [], [], []

    def add(self, part, points, faces):
        base = len(self.pts)
        self.pts.extend([list(map(float, p)) for p in points])
        self.faces.extend([[base + v for v in f] for f in faces])
        used = sorted({base + v for f in faces for v in f})
        self.parts.append({"name": part, "parent": None, "vertices": [v + 1 for v in used],
                           "relation": {"kind": "unique"}, "color": None, "material": None})

    def write(self, path):
        mesh = {"vertices": [[i + 1] + p for i, p in enumerate(self.pts)],
                "faces": [[i + 1, [v + 1 for v in f]] for i, f in enumerate(self.faces)],
                "uvs": [], "objects": [], "bones": [], "weights": [], "correctives": [], "seams": [],
                "parts": self.parts, "part_seams": [], "selection": {"mode": "face", "vertices": [], "edges": [], "faces": []},
                "saved_selections": [], "slots": [], "references": [], "multires": None, "mask": [],
                "groups": {"list": [], "active": [], "live_mirror": None}, "checkpoints": [], "current_checkpoint": None,
                "regions": [], "feature_lines": [], "subject": None, "texture": None, "clips": [],
                "next_vertex": len(self.pts) + 1, "next_face": len(self.faces) + 1}
        json.dump({"format": "genos-mesh-document", "version": 1, "key": self.key, "skeleton": None, "anim": None,
                   "clip_sets": [], "actions": [], "sockets": [], "mesh": mesh}, open(path, "w"))

SCALE = np.array([1.06, 1.0, 1.0])
OFFSET = np.array([0.0, 1.535, 0.0599])


# The head grid's ear hole: its cage vertex ids are the same in every build of
# the template (the grid is made first): g[6][5], g[6][6], g[7][6], g[8][6],
# g[8][5], g[7][5].
HOLE_IDS = [52, 53, 61, 69, 68, 60]


def load(path):
    m = json.load(open(path))["mesh"]
    pos = {v[0]: np.array(v[1:], float) for v in m["vertices"]}
    faces = {f[0]: f[1] for f in m["faces"]}
    nb = {}
    for cs in faces.values():
        for k in range(len(cs)):
            a, b = cs[k], cs[(k + 1) % len(cs)]
            nb.setdefault(a, set()).add(b)
            nb.setdefault(b, set()).add(a)
    return m, pos, faces, nb


def ring_loop(cage_ring, nb):
    """The subdivided hole: each cage vertex, then the edge point it shares with the next."""
    loop = []
    for k, v in enumerate(cage_ring):
        w = cage_ring[(k + 1) % len(cage_ring)]
        common = nb[v] & nb[w]
        if len(common) != 1:
            sys.exit(f"no single edge point between {v} and {w}: {sorted(common)}")
        loop += [v, next(iter(common))]
    return loop


def inside_faces(loop, pos, faces):
    """The faces inside the ring: flood from the ring's inner side, never across it."""
    ring_edges = {tuple(sorted((loop[k], loop[(k + 1) % len(loop)]))) for k in range(len(loop))}
    centre = np.mean([pos[v] for v in loop], axis=0)
    by_edge = {}
    for f, cs in faces.items():
        for k in range(len(cs)):
            by_edge.setdefault(tuple(sorted((cs[k], cs[(k + 1) % len(cs)]))), []).append(f)
    seeds = []
    for e in ring_edges:
        mid = 0.5 * (pos[e[0]] + pos[e[1]])
        for f in by_edge.get(e, []):
            c = np.mean([pos[v] for v in faces[f]], axis=0)
            if np.linalg.norm((c - centre)[1:]) < np.linalg.norm((mid - centre)[1:]):
                seeds.append(f)
    seen, todo = set(seeds), list(seeds)
    while todo:
        f = todo.pop()
        cs = faces[f]
        for k in range(len(cs)):
            e = tuple(sorted((cs[k], cs[(k + 1) % len(cs)])))
            if e in ring_edges:
                continue
            for g in by_edge[e]:
                if g not in seen:
                    seen.add(g)
                    todo.append(g)
    return sorted(seen)


def mirror_ids(ids, pos):
    pts = np.array(list(pos.values()))
    keys = list(pos.keys())
    kd = cKDTree(pts)
    out = []
    for v in ids:
        p = pos[v] * np.array([-1.0, 1.0, 1.0])
        d, k = kd.query(p)
        if d > 1e-6:
            sys.exit(f"no mirror of {v}")
        out.append(keys[k])
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("body", help="body document (JSON)")
    ap.add_argument("old", help="the head template the body was built on (JSON)")
    ap.add_argument("template", help="new head template document (JSON), as add_template builds it")
    ap.add_argument("eardoc", help="ear document to write (JSON)")
    ap.add_argument("out", help="step list to write (JSON)")
    a = ap.parse_args()
    bm, bpos, bfaces, bnb = load(a.body)
    om, opos, ofaces, onb = load(a.old)
    tm, tpos, tfaces, tnb = load(a.template)
    bids = list(bpos.keys())
    bkd = cKDTree(np.array([bpos[v] for v in bids]))
    doc = Doc("7d41c0e2a95b3f18")
    deleted, welds = [], []
    for side in ("l", "r"):
        cage_o = HOLE_IDS if side == "l" else mirror_ids(HOLE_IDS, opos)
        cage_t = HOLE_IDS if side == "l" else mirror_ids(HOLE_IDS, tpos)
        oloop = ring_loop(cage_o, onb)
        tloop = ring_loop(cage_t, tnb)
        # the old template's ring, found on the body by the placement
        bloop = []
        for v in oloop:
            d, k = bkd.query(opos[v] * SCALE + OFFSET)
            if d > 0.006:
                sys.exit(f"side {side}: ring vertex {v} is {d * 1000:.1f} mm from the body")
            bloop.append(bids[k])
        if len(set(bloop)) != len(bloop):
            sys.exit(f"side {side}: the ring maps onto the body twice")
        old = inside_faces(bloop, bpos, bfaces)
        new = inside_faces(tloop, tpos, tfaces)
        ring_map = dict(zip(tloop, bloop))
        used = sorted({v for f in new for v in tfaces[f]})
        index = {v: k for k, v in enumerate(used)}
        pts = [bpos[ring_map[v]] if v in ring_map else tpos[v] * SCALE + OFFSET for v in used]
        doc.add(f"ear_new_{side}", pts, [[index[v] for v in tfaces[f]] for f in new])
        deleted += old
        welds += [bpos[v] for v in bloop]
        print(f"side {side}: old ear {len(old)} faces, new ear {len(new)} faces, ring {len(bloop)} vertices")
    doc.write(a.eardoc)
    cmds = [{"command": "select", "mode": "face", "by": "ids", "faces": sorted(deleted)}, {"command": "select_delete"},
            {"command": "import_document", "path": a.eardoc, "part": "ears_new"}]
    for p in welds:
        cmds.append({"command": "select", "mode": "vertex", "by": "sphere", "center": [round(float(x), 7) for x in p], "radius": 0.0002})
        cmds.append({"command": "select_weld", "distance": 0.0003})
    json.dump(cmds, open(a.out, "w"))


def parts_step(document, out):
    """After the swap: put the new ear vertices in the body and head parts and
    name the ears ear_l and ear_r under the head."""
    m = json.load(open(document))["mesh"]
    parts = {p["name"]: p for p in m["parts"]}
    cmds = []
    for side in ("l", "r"):
        vs = sorted(parts[f"ear_new_{side}"]["vertices"])
        cmds += [
            {"command": "part_add_verts", "name": "body", "vertices": vs},
            {"command": "part_add_verts", "name": "head", "vertices": vs},
            {"command": "rename_part", "name": f"ear_new_{side}", "to": f"ear_{side}"},
            {"command": "set_part_parent", "name": f"ear_{side}", "parent": "head"},
        ]
    cmds.append({"command": "remove_part", "name": "ears_new"})
    json.dump(cmds, open(out, "w"))


if __name__ == "__main__":
    if len(sys.argv) == 4 and sys.argv[1] == "--parts":
        parts_step(sys.argv[2], sys.argv[3])
    else:
        main()
