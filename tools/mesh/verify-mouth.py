"""Blender regression for the B12 jaw sweep, called by test-build-face.sh."""

import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree


def verify(path, opened):
    m = json.loads(path.read_text())["mesh"]
    mesh = bpy.data.meshes.new("head")
    mesh.from_pydata(
        [v[1:] for v in m["vertices"]], [], [[i - 1 for i in q] for _, q in m["faces"]]
    )
    mesh.update()
    obj = bpy.data.objects.new("test", mesh)
    bpy.context.collection.objects.link(obj)
    mod = obj.modifiers.new("smooth", "SUBSURF")
    for lev in (0, 1):
        mod.levels = lev
        data = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
        p = np.empty(len(data.vertices) * 3, "f")
        data.vertices.foreach_get("co", p)
        p = p.reshape(-1, 3) * 1000
        f = np.empty(len(data.polygons) * 4, "i")
        data.polygons.foreach_get("vertices", f)
        f = f.reshape(-1, 4)
        f = f[(p[:, 2] > 65)[f].any(1)]
        tree = BVHTree.FromPolygons(p, f)
        pairs = [
            (i, j) for i, j in tree.overlap(tree) if i < j and not set(f[i]) & set(f[j])
        ]
        if opened:
            hit = tree.ray_cast((0, 1610, 180), (0, 0, -1))[0]
            assert hit is not None and 88 < hit.z < 122, (path, lev, hit)
        print(path, lev, len(pairs), flush=True)
        assert not pairs
    bpy.data.objects.remove(obj, do_unlink=True)
    bpy.data.meshes.remove(mesh)
    return m, np.array(m["vertices"])[:, 1:] * 1000


for arg in sys.argv[sys.argv.index("--") + 1 :]:
    root = Path(arg)
    for n in range(1, 5):
        for j in (0, 0.5, 1):
            m, q = verify(root / f"{n}-{j}/head.json", j == 1)
            if j == 0:
                f = np.array([q for _, q in m["faces"]]) - 1
                a, b = f.ravel(), np.roll(f, 1, 1).ravel()
                neutral = q.copy()
                groups = {
                    part["name"]: np.array(part["vertices"]) - 1 for part in m["parts"]
                }
                rest = np.linalg.norm(q[a] - q[b], axis=1)
                assert not ((a == 10963) & (b == 10964)).any()
            for name in ("teeth_upper", "eye_l", "eye_r", "ear_mass"):
                ids = groups[name]
                assert np.array_equal(neutral[ids], q[ids])
            if j:
                for name in ("teeth_lower", "tongue"):
                    ids = groups[name]
                    assert (neutral[ids, 1] - q[ids, 1]).mean() > 3 * j
            gap = q[10964, 1] - q[10963, 1]
            r = np.linalg.norm(q[a] - q[b], axis=1) / rest
            print(n, j, gap, r.min(), r.max(), flush=True)
            assert abs(gap - (0.96 + 9.5 * j)) < 1 and r.max() < 1.65 and r.min() > 0.49
