"""Check Dunlin's sparse facial poses and interpolated frames in Blender."""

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
    if len(faces) != 4096:
        targets.extend(xyz(mesh(k)) for k in ["smile", "jaw", "combined"])
        # Test the center gap separately from the global edge ratios.
        lip = (
            (abs(rest[:, 0]) < 0.1)
            & (abs(rest[:, 1] - 1614) < 1.5)
            & (rest[:, 2] > 135)
        )
        assert lip.sum() == 2
        # Walk opposite edges through regular vertices, starting on the upper lip.
        adjacency = [set() for _ in rest]
        for cycle in faces:
            for a, b in zip(cycle, np.roll(cycle, -1), strict=True):
                adjacency[a].add(b)
        start = max(np.flatnonzero(lip), key=lambda i: rest[i, 1])
        loop = [start, max(adjacency[start], key=lambda i: rest[i, 0])]
        while loop[-1] != start:
            prev, cur = loop[-2:]
            assert len(loop) <= 44 and len(adjacency[cur]) == 4
            neighbors = faces[(faces == cur).any(1) & (faces == prev).any(1)]
            (nxt,) = adjacency[cur].difference(neighbors.ravel())
            loop.append(nxt)
        assert len(set(loop)) == 44 and lip[loop[:-1]].sum() == 2
        for corner in [
            min(loop, key=lambda i: rest[i, 0]),
            max(loop, key=lambda i: rest[i, 0]),
        ]:
            assert targets[5][corner, 1] - rest[corner, 1] > 3
        for j in [0, 6, 7]:
            gap = np.ptp(targets[j][lip, 1])
            print("lip gap", j, gap)
            assert gap > 4 if j else gap < 2
    if len(faces) == 8080:
        targets.extend(xyz(mesh(k)) for k in ["raise", "frown"])
        x, y, z = rest.T
        brow = (abs(abs(x) - 26) < 8) & (abs(y - 1704) < 6) & (z > 115)
        assert brow.sum() > 10
        for j in (8, 9):
            travel = (targets[j] - rest)[brow, 1].mean()
            print("brow travel mm", j, travel)
            assert travel > 3 if j == 8 else travel < -1.8
    if len(faces) > 4096:
        # Both ears must share their roots with facial skin.
        ear = next(part for part in m["parts"] if part["name"] == "ear")
        skin = next(part for part in m["parts"] if part["name"] == "face")
        cut = faces[np.isin(faces, np.array(ear["vertices"]) - 1).any(1)]
        root = np.intersect1d(cut, np.array(skin["vertices"]) - 1)
        assert len(root) == 56 and (rest[root, 0] > 0).sum() == 28
        print("ear quads with joins", len(cut), "shared root vertices", len(root))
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
        for frame in range(17 + 8 * (len(targets) - 5)):
            i = min(frame // 4, 3)
            t = frame / 4 - i
            start, end = targets[i : i + 2]
            if frame > 16:
                start = rest
                end = targets[5 + (frame - 17) // 8]
                t = ((frame - 17) % 8 + 1) / 8
            data.vertices.foreach_set(
                "co", ((1 - t) * start + t * end).astype("f").ravel()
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
            if frame in (0, 16, 40):
                for sign in [-1, 1]:
                    seen = sum(
                        int(eye[tree.ray_cast((sign * x, y, 200), (0, 0, -1))[2]])
                        for x in np.arange(18.0, 45.0, 0.1)
                        for y in np.arange(1676.0, 1690.0, 0.05)
                    )
                    print("eye", level, frame, sign, seen, flush=True)
                    assert seen == 0 if frame else seen > 10000


verify(Path(sys.argv[sys.argv.index("--") + 1]))
