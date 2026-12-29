"""Compare B18 Blender shape keys with generated cages and test intermediate poses."""

import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from character_planes import expression, seam


def read_positions(mesh):
    xyz = np.array([v.co[:] for v in mesh.vertices]) * 1000
    return xyz[:, [0, 2, 1]] * [1, 1, -1] + [0, 1670, 0]


def check(doc, obj):
    rest = np.array(doc["vertices"])[:, 1:] * 1000
    faces = np.array([f for _, f in doc["faces"]]) - 1
    assert np.array_equal(faces, [p.vertices[:] for p in obj.data.polygons])
    assert np.bincount(faces.ravel()).max() <= 5
    a, b = faces.ravel(), np.roll(faces, 1, 1).ravel()
    lengths = np.linalg.norm(rest[a] - rest[b], axis=1)
    keys = obj.data.shape_keys.key_blocks
    assert keys["Smile"].value == keys["Frown"].value == 0
    corners, mid = seam(doc)
    mod = obj.modifiers[0]
    mod.show_viewport = True
    for pose in ("Smile", "Frown"):
        delta = expression(doc, pose == "Smile")
        for t in np.linspace(0, 1, 5):
            keys[pose].value = t
            for level in (0, 1):
                mod.levels = level
                surface = obj.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
                p = read_positions(surface)
                q = [poly.vertices[:] for poly in surface.polygons]
                assert len(q) == 1986 * 4**level
                tree = BVHTree.FromPolygons(p, q)
                hits = [
                    (i, j)
                    for i, j in tree.overlap(tree)
                    if i < j and not set(q[i]) & set(q[j])
                ]
                assert not hits, (obj.name, pose, t, level, hits[:4])
                if level == 0:
                    assert np.max(abs(p - rest - t * delta)) < 0.001
                    ratio = np.linalg.norm(p[a] - p[b], axis=1) / lengths
                    assert ratio.min() > 0.60 and ratio.max() < 1.45
                    lift = p[corners, 1] - p[mid, 1].mean()
                    print(
                        obj.name,
                        pose,
                        t,
                        round(ratio.min(), 3),
                        round(ratio.max(), 3),
                        lift.round(2),
                    )
                    if t == 1:
                        assert np.all(abs(lift - (5 if pose == "Smile" else -6)) < 0.2)
        keys[pose].value = 0


directory = Path(sys.argv[sys.argv.index("--") + 1])
reference = None
for name in ("head", "long", "broad"):
    doc = json.loads((directory / f"{name}.json").read_text())["mesh"]
    if reference is None:
        reference = doc["faces"]
    assert doc["faces"] == reference
    check(doc, bpy.data.objects[name])
