"""Measure the gap between two layers of a character document, and optionally
write a mesh_do step list that pushes the outer layer out where the gap is short.

For each vertex of the inner part, a ray goes out along its normal (the same
rule as `layer_check`). Where it meets the outer part within `--reach`, that
distance is the gap. Where the outer part is behind the vertex instead
(within reach, and nearer than any hit in front), the vertex is through the
outer layer: a negative gap. Prints the count of covered vertices, the
smallest gap, the 5th percentile and the count under `--min`.

With `--fix OUT`, writes moves for the outer vertices near each short inner
vertex: each moves along the inner normal by the shortfall plus `--margin`,
faded over `--radius`. Run the list with mesh_do, then measure again.
"""
import argparse
import json
import sys

import numpy as np
from scipy.spatial import cKDTree


def load(path):
    m = json.load(open(path))["mesh"]
    ids = np.array([v[0] for v in m["vertices"]])
    pos = np.array([v[1:] for v in m["vertices"]], dtype=float)
    index = {int(i): k for k, i in enumerate(ids)}
    faces = {f[0]: [index[v] for v in f[1]] for f in m["faces"]}
    parts = {p["name"]: p for p in m["parts"]}
    return ids, pos, index, faces, parts


def tree(parts, name):
    out = set(parts[name]["vertices"])
    for n, p in parts.items():
        if p.get("parent") == name:
            out |= tree(parts, n)
    return out


def part_faces(index, faces, parts, name):
    vs = {index[v] for v in tree(parts, name)}
    return [c for c in faces.values() if all(v in vs for v in c)], vs


def tris(cs):
    out = []
    for c in cs:
        for i in range(1, len(c) - 1):
            out.append((c[0], c[i], c[i + 1]))
    return np.array(out, dtype=int)


def vertex_normals(pos, cs, verts):
    n = np.zeros_like(pos)
    for c in cs:
        p = pos[c]
        fn = np.zeros(3)
        for i in range(len(c)):
            fn += np.cross(p[i], p[(i + 1) % len(c)])
        n[c] += fn
    sel = np.array(sorted(verts))
    nn = n[sel]
    ln = np.linalg.norm(nn, axis=1)
    ln[ln == 0] = 1
    return sel, nn / ln[:, None]


def ray_hits(o, d, tri_pts, reach):
    """Smallest positive and smallest negative hit distance of rays o + t d."""
    a, b, c = tri_pts[:, 0], tri_pts[:, 1], tri_pts[:, 2]
    e1, e2 = b - a, c - a
    fwd = np.full(len(o), np.inf)
    back = np.full(len(o), np.inf)
    centre = tri_pts.mean(axis=1)
    kd = cKDTree(centre)
    size = np.max(np.linalg.norm(tri_pts - centre[:, None, :], axis=2))
    cand = kd.query_ball_point(o, reach + size)
    for k, js in enumerate(cand):
        if not js:
            continue
        js = np.array(js)
        p = np.cross(d[k], e2[js])
        det = np.einsum("ij,ij->i", e1[js], p)
        ok = np.abs(det) > 1e-14
        inv = np.zeros_like(det)
        inv[ok] = 1.0 / det[ok]
        s = o[k] - a[js]
        u = np.einsum("ij,ij->i", s, p) * inv
        q = np.cross(s, e1[js])
        v = np.einsum("j,ij->i", d[k], q) * inv
        t = np.einsum("ij,ij->i", e2[js], q) * inv
        hit = ok & (u >= 0) & (v >= 0) & (u + v <= 1)
        tp = t[hit & (t > 1e-9) & (t <= reach)]
        tn = -t[hit & (t < -1e-9) & (t >= -reach)]
        if tp.size:
            fwd[k] = tp.min()
        if tn.size:
            back[k] = tn.min()
    return fwd, back


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("document", help="character document (JSON)")
    ap.add_argument("inner", help="inner part (with its child parts)")
    ap.add_argument("outer", help="outer part (with its child parts)")
    ap.add_argument("--reach", type=float, default=0.05, help="how far along the normal to look, metres (default 0.05, as layer_check)")
    ap.add_argument("--min", type=float, default=0.0, help="smallest allowed gap, metres (default 0)")
    ap.add_argument("--fix", metavar="OUT", help="write a step list that pushes the outer layer out where the gap is under --min")
    ap.add_argument("--margin", type=float, default=0.001, help="extra push past --min, metres (default 0.001)")
    ap.add_argument("--radius", type=float, default=0.02, help="falloff radius of a push, metres (default 0.02)")
    ap.add_argument("--worst", type=int, default=5, help="worst inner vertices to print (default 5)")
    a = ap.parse_args()

    ids, pos, index, faces, parts = load(a.document)
    in_cs, in_vs = part_faces(index, faces, parts, a.inner)
    out_cs, out_vs = part_faces(index, faces, parts, a.outer)
    if in_vs & out_vs:
        sys.exit("the parts share vertices; name two separate parts")
    sel, nrm = vertex_normals(pos, in_cs, in_vs)
    tri = tris(out_cs)
    fwd, back = ray_hits(pos[sel], nrm, pos[tri], a.reach)
    through = (back < fwd) & np.isfinite(back)
    # as layer_check: not through when the inner part's own surface lies between
    # the vertex and the outer layer behind it (the back of an eye behind a lens)
    cand = np.nonzero(through)[0]
    if cand.size:
        skip = 1e-4
        own, _ = ray_hits(pos[sel[cand]] - nrm[cand] * skip, -nrm[cand], pos[tris(in_cs)], a.reach)
        through[cand[own < back[cand] - 2 * skip]] = False
    covered = np.isfinite(fwd) | through
    gap = np.where(through, -back, fwd)
    g = gap[covered]
    short = covered & (gap < a.min)
    if g.size == 0:
        print(f"{a.inner} under {a.outer}: no covered vertex")
        return
    print(f"{a.inner} under {a.outer}: covered {int(covered.sum())}, through {int(through.sum())}, "
          f"min gap {g.min() * 1000:.1f} mm, p5 {np.percentile(g, 5) * 1000:.1f} mm, median {np.median(g) * 1000:.1f} mm, "
          f"under {a.min * 1000:.1f} mm: {int(short.sum())}")
    order = np.argsort(np.where(covered, gap, np.inf))[: a.worst]
    for k in order:
        if covered[k]:
            print(f"   {gap[k] * 1000:6.1f} mm at {np.round(pos[sel[k]], 3).tolist()}")
    if a.fix:
        out_idx = np.array(sorted(out_vs))
        kd = cKDTree(pos[out_idx])
        move = np.zeros((len(out_idx), 3))
        for k in np.nonzero(short)[0]:
            need = a.min + a.margin - gap[k]
            for j in kd.query_ball_point(pos[sel[k]], a.reach + a.radius):
                dist = np.linalg.norm(pos[out_idx[j]] - (pos[sel[k]] + nrm[k] * max(gap[k], 0)))
                if dist > a.radius:
                    continue
                w = 0.5 * (1 + np.cos(np.pi * dist / a.radius))
                cand = nrm[k] * need * w
                if np.dot(cand, cand) > np.dot(move[j], move[j]):
                    move[j] = cand
        cmds = []
        for j in np.nonzero(np.linalg.norm(move, axis=1) > 1e-5)[0]:
            cmds.append({"command": "select", "mode": "vertex", "by": "ids", "vertices": [int(ids[out_idx[j]])]})
            cmds.append({"command": "select_move", "delta": [round(float(x), 6) for x in move[j]]})
        json.dump(cmds, open(a.fix, "w"))
        print(f"fix: {len(cmds) // 2} outer vertices moved")


if __name__ == "__main__":
    main()
