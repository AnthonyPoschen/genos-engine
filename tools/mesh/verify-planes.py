"""Blender checks of the three B17 cages and their subdivision previews."""

import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree

directory = Path(sys.argv[sys.argv.index("--") + 1])
reference = None
for name in ("head", "long", "broad"):
    doc = json.loads((directory / f"{name}.json").read_text())["mesh"]
    if reference is None:
        reference = doc["faces"]
    assert doc["faces"] == reference
    faces = np.array([f for _, f in reference]) - 1
    assert np.bincount(faces.ravel()).max() <= 5
    m = bpy.data.meshes.new(name)
    m.from_pydata([v[1:] for v in doc["vertices"]], [], faces.tolist())
    o = bpy.data.objects.new(name, m)
    bpy.context.scene.collection.objects.link(o)
    mod = o.modifiers.new("preview", "SUBSURF")
    for level in (0, 1):
        mod.levels = level
        surface = o.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
        p = [v.co[:] for v in surface.vertices]
        q = [poly.vertices[:] for poly in surface.polygons]
        assert len(q) == 1456 * 4**level
        tree = BVHTree.FromPolygons(p, q)
        hits = [
            (i, j) for i, j in tree.overlap(tree) if i < j and not set(q[i]) & set(q[j])
        ]
        print(name, level, len(hits), flush=True)
        assert not hits
