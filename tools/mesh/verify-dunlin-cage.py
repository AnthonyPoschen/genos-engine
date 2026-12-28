"""Check Dunlin's five sparse blink poses and interpolated frames in Blender."""

import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree


def verify(directory):
    def mesh(name):
        return json.loads((directory / (name + ".json")).read_text())["mesh"]

    m = mesh("head")
    faces = np.array([f for _, f in m["faces"]]) - 1

    def xyz(doc):
        assert doc["faces"] == m["faces"]
        return np.array(doc["vertices"])[:, 1:] * 1000

    rest = xyz(m)
    targets = [rest] + [
        xyz(mesh(k)) for k in ["blink25", "blink50", "blink75", "blink"]
    ]
    data = bpy.data.meshes.new("Dunlin")
    data.from_pydata(rest.tolist(), [], faces.tolist())
    data.update()
    o = bpy.data.objects.new("B13", data)
    bpy.context.collection.objects.link(o)
    eyes = o.vertex_groups.new(name="globes")
    eyes.add(
        [
            v - 1
            for part in m["parts"]
            if part["name"].startswith("eye_")
            for v in part["vertices"]
        ],
        1.0,
        "REPLACE",
    )
    sub = o.modifiers.new("Review", "SUBSURF")
    for level in (0, 1):
        sub.levels = level
        for frame in range(17):
            i = min(frame // 4, 3)
            t = frame / 4 - i
            data.vertices.foreach_set(
                "co", ((1 - t) * targets[i] + t * targets[i + 1]).astype("f").ravel()
            )
            data.update()
            surface = o.evaluated_get(bpy.context.evaluated_depsgraph_get()).data
            p = np.array([v.co[:] for v in surface.vertices])
            if frame == 0:
                q = np.array([poly.vertices[:] for poly in surface.polygons])
                eye = np.array([bool(v.groups) for v in surface.vertices])[q[:, 0]]
                a, b = q.ravel(), np.roll(q, -1, 1).ravel()
                lengths = np.linalg.norm(p[a] - p[b], axis=1)
            ratio = np.linalg.norm(p[a] - p[b], axis=1) / lengths
            tree = BVHTree.FromPolygons(p, q)
            hits = [
                (l, r)
                for l, r in tree.overlap(tree)
                if l < r and not set(q[l]) & set(q[r])
            ]
            print(
                level,
                frame,
                len(hits),
                round(float(ratio.min()), 4),
                round(float(ratio.max()), 4),
                flush=True,
            )
            assert not hits
            assert ratio.min() > 0.45 and ratio.max() < 1.55
            if frame in (0, 16):
                for sign in [-1, 1]:
                    seen = sum(
                        int(eye[tree.ray_cast((sign * x, y, 200), (0, 0, -1))[2]])
                        for x in np.arange(18.0, 45.0, 0.1)
                        for y in np.arange(1676.0, 1690.0, 0.05)
                    )
                    print("eye", level, frame, sign, seen, flush=True)
                    assert seen == 0 if frame else seen > 10000


verify(Path(sys.argv[sys.argv.index("--") + 1]))
