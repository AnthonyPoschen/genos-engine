#!/usr/bin/env python3
"""Mark the UV seams of the dressed soldier, before the engine unwrap.

Usage: seams.py DOC.json [--config config.json]

Writes DOC.json back with:
- the existing seams (the head and hand templates' seams) kept;
- a seam on every edge between two UV groups (config `uv_groups`: a part
  and its hidden-region children are one group; construction parts such as
  collars, pockets, hems and soles are their own group, so the cut lies on
  the garment's own seam line);
- in each island with more than one open boundary (a sleeve, a trouser leg,
  a torso with neck, waist and arm holes), cuts that join the boundaries by
  the cheapest path, where an edge that faces the front costs more than one
  on the inside of a limb, underneath or at the back. So the island opens
  to a disk along a hidden line.
Removes every UV: the engine unwrap makes them again.
Prints a short summary.
"""

from __future__ import annotations

import argparse
import heapq
import json
import sys
from collections import defaultdict
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from doc import Doc, load_config  # noqa: E402


def uv_group(doc: Doc, part: str | None, cfg: dict) -> str:
    if part is None:
        return cfg["orphan_group"]
    rules = cfg["uv_groups"]
    for name in doc.ancestors(part):
        if name in rules["merge_into"]:
            return rules["merge_into"][name]
    for name in doc.ancestors(part):
        if "_under_" in name or name in rules["hide_regions"]:
            continue
        return name
    return doc.root(part)


def vertex_normals(doc: Doc):
    n = np.zeros_like(doc.pos)
    for f in doc.faces:
        idx = [doc.vid[v] for v in f]
        p = doc.pos[idx]
        fn = np.zeros(3)
        for i in range(1, len(p) - 1):
            fn += np.cross(p[i] - p[0], p[i + 1] - p[0])
        n[idx] += fn
    ln = np.linalg.norm(n, axis=1, keepdims=True)
    return n / np.maximum(ln, 1e-12)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("doc")
    ap.add_argument("--config")
    ap.add_argument("--keep-complete", action="store_true",
                    help="when every face already has UVs, change nothing and exit with status 10")
    a = ap.parse_args()
    cfg = load_config(a.config)
    doc = Doc(a.doc)
    if a.keep_complete and {f for f, _, _, _ in doc.mesh["uvs"]} >= set(doc.face_ids):
        print(json.dumps({"kept_uvs": True}))
        sys.exit(10)
    owners = doc.owners()
    group = [uv_group(doc, p, cfg) for p in owners]
    seams = {tuple(sorted(e)) for e in doc.mesh["seams"]}
    kept = len(seams)

    edge_faces = defaultdict(list)
    for k, f in enumerate(doc.faces):
        for i in range(len(f)):
            e = tuple(sorted((f[i], f[(i + 1) % len(f)])))
            edge_faces[e].append(k)
    border = 0
    for e, fs in edge_faces.items():
        if len(fs) == 2 and group[fs[0]] != group[fs[1]] and e not in seams:
            seams.add(e)
            border += 1

    # Islands across non-seam edges.
    parent = list(range(len(doc.faces)))

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for e, fs in edge_faces.items():
        if len(fs) == 2 and e not in seams:
            ra, rb = find(fs[0]), find(fs[1])
            if ra != rb:
                parent[ra] = rb
    islands = defaultdict(list)
    for k in range(len(doc.faces)):
        islands[find(k)].append(k)

    vn = vertex_normals(doc)
    joined = 0
    opened = 0
    for faces in islands.values():
        fset = set(faces)
        # Boundary edges of the island: open edges and seams to another island.
        bedges = []
        interior = defaultdict(list)
        for k in faces:
            f = doc.faces[k]
            for i in range(len(f)):
                e = tuple(sorted((f[i], f[(i + 1) % len(f)])))
                fs = edge_faces[e]
                inside = [x for x in fs if x in fset]
                if len(fs) == 1 or (e in seams and len(inside) == 1):
                    bedges.append(e)
                elif e not in seams and len(inside) == 2:
                    interior[e[0]].append(e[1])
                    interior[e[1]].append(e[0])
        if not bedges:
            continue
        # Boundary loops: components of the boundary edge graph.
        badj = defaultdict(list)
        for x, y in bedges:
            badj[x].append(y)
            badj[y].append(x)
        loop_of = {}
        loops = 0
        for v in badj:
            if v in loop_of:
                continue
            stack = [v]
            loop_of[v] = loops
            while stack:
                u = stack.pop()
                for w in badj[u]:
                    if w not in loop_of:
                        loop_of[w] = loops
                        stack.append(w)
            loops += 1
        if loops < 2:
            continue
        opened += 1
        # Join the loops one by one from loop 0 by the cheapest hidden path.
        joined_loops = {0}
        source = {v for v, l in loop_of.items() if l == 0}
        while len(joined_loops) < loops:
            dist = {v: 0.0 for v in source}
            prev = {}
            heap = [(0.0, v) for v in source]
            heapq.heapify(heap)
            hit = None
            while heap:
                d, u = heapq.heappop(heap)
                if d > dist.get(u, 1e18):
                    continue
                lu = loop_of.get(u)
                if lu is not None and lu not in joined_loops:
                    hit = u
                    break
                for w in interior.get(u, []) + [x for x in badj.get(u, []) if loop_of.get(x) in joined_loops]:
                    pu, pw = doc.pos[doc.vid[u]], doc.pos[doc.vid[w]]
                    mid = 0.5 * (pu + pw)
                    nrm = vn[doc.vid[u]] + vn[doc.vid[w]]
                    nrm /= max(np.linalg.norm(nrm), 1e-12)
                    hidden = max(0.8 * max(0.0, -nrm[2]), max(0.0, -np.sign(mid[0]) * nrm[0]) if abs(mid[0]) > 0.04 else 0.0, max(0.0, -nrm[1]))
                    c = d + np.linalg.norm(pw - pu) * (1.0 + 6.0 * (1.0 - min(hidden, 1.0)))
                    if c < dist.get(w, 1e18):
                        dist[w] = c
                        prev[w] = u
                        heapq.heappush(heap, (c, w))
            if hit is None:
                break
            lid = loop_of[hit]
            u = hit
            while u in prev:
                p = prev[u]
                seams.add(tuple(sorted((u, p))))
                source.add(u)
                u = p
            joined_loops.add(lid)
            source |= {v for v, l in loop_of.items() if l == lid}
            joined += 1

    doc.mesh["seams"] = [list(e) for e in sorted(seams)]
    doc.mesh["uvs"] = []
    doc.path.write_text(json.dumps(doc.data))
    print(json.dumps({"seams_kept": kept, "group_border": border, "islands": len(islands), "opened": opened, "loop_joins": joined, "seams": len(seams)}))


if __name__ == "__main__":
    main()
