"""Compare the saved portrait with a native round trip and check the ribbon UVs."""

import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils.bvhtree import BVHTree

sys.path.insert(0, str(Path(__file__).resolve().parent))
from groom_uv import ribbon_uv

args = sys.argv[sys.argv.index("--") + 1 :]
file = Path(args[0])
character = file.stem
generated = args[1] == "--generated"
version = (
    None
    if generated
    else {"Evan": "dunlin-b19", "William": "dunlin-b20", "Portrait": "fresh-portrait"}[
        character
    ]
)
m = json.loads(file.read_text())["mesh"]
if generated:
    assert (
        Path(m["texture"]).resolve()
        == Path(bpy.data.filepath).with_name("colour.png").resolve()
    )
else:
    assert m["texture"] == f"assets/source/{version}/colour.png"
for tex in ("colour.png", "normal.png", "roughness.png"):
    image = bpy.data.images[tex]
    assert image.packed_file and list(image.size) == [3072, 3072]
    source = Path(m["texture"]).with_name(tex)
    if not generated and character == "Portrait" and tex != "colour.png":
        source = Path("assets/source/dunlin-b19") / tex
    assert bytes(image.packed_file.data) == source.read_bytes()
p = np.array(m["vertices"])[:, 1:]
# Native IDs survive part deletion. Only Blender uses dense indices here.
index = {v[0]: i for i, v in enumerate(m["vertices"])}
faces = np.array([[index[v] for v in q] for _, q in m["faces"]])
uv = np.empty((len(faces), 4, 2))
lookup = {(face, vertex): (u, v) for face, vertex, u, v in m["uvs"]}
for i, (face_id, q) in enumerate(m["faces"]):
    uv[i] = [lookup[face_id, v] for v in q]
labels = np.full(len(p), "", dtype="<U10")
for part in m["parts"]:
    labels[[index[v] for v in part["vertices"]]] = part["name"]
expected_parts = {"Head", "Brows", "Scalp"}
if generated:
    expected_parts = {"Head"} | {
        name for name in ("Scalp", "Brows") if name in bpy.data.objects
    }
elif character == "Evan":
    expected_parts.add("Beard")
assert set(labels) == expected_parts
assert (labels[faces] == labels[faces[:, 0:1]]).all()
for label in sorted(set(labels)):
    me = bpy.data.objects[character if label == "Head" else label].data
    src = np.array([v.co[:] for v in me.vertices])[:, [0, 2, 1]] * [1, 1, -1]
    ids = np.flatnonzero(labels == label)
    assert np.allclose(src, p[ids], atol=1e-7, rtol=0)
    rows = labels[faces[:, 0]] == label
    q = np.array([poly.vertices[:] for poly in me.polygons])
    assert np.array_equal(ids[q], faces[rows])
    tex = np.array([loop.uv[:] for loop in me.uv_layers.active.data]).reshape(-1, 4, 2)
    assert np.allclose(tex * [1, -1] + [0, 1], uv[rows], atol=2e-7, rtol=0)
    if label == "Head":
        directed = set(zip(q.ravel(), np.roll(q, 1, 1).ravel(), strict=True))
        assert len(directed) == q.size and all((j, i) in directed for i, j in directed)
        tree = BVHTree.FromPolygons(src, q)
        assert not any(
            i < j and not set(q[i]) & set(q[j]) for i, j in tree.overlap(tree)
        )
        print("Closed head and eyes", len(q), "quads")
        if generated and len(args) == 3:
            from photo_fit import cuts

            heights, expected_depth = np.loadtxt(args[2], delimiter=",", skiprows=1).T
            coords = src * 1000 - [0, 1684, 0]
            depth = cuts(coords, q, heights, 2) - cuts(coords, q, [0], 2)[0]
            print(
                "Profile samples",
                len(depth),
                "mean absolute error in mm",
                float(np.abs(depth - expected_depth).mean()),
            )
            for region, lo, hi in (("nose", -40, 0), ("mouth", -75, -40)):
                selected = (heights >= lo) & (heights < hi)
                if selected.any():
                    print(
                        region,
                        "mean absolute error in mm",
                        float(np.abs(depth - expected_depth)[selected].mean()),
                    )
            head = bpy.data.objects[character]
            groups = np.array(
                [
                    head.vertex_groups[max(v.groups, key=lambda g: g.weight).group].name
                    for v in me.vertices
                ]
            )
            for eye, sign in (("eye_l", 1), ("eye_r", -1)):
                if eye not in groups:
                    continue
                visible = 0
                for x in np.arange(155, 476):
                    for y in range(-80, 81):
                        hit = tree.ray_cast(
                            (float(sign * x) / 10000, y / 10000 + 1.684, 0.18),
                            (0, 0, -1),
                        )[2]
                        if hit is not None and groups[q[hit, 0]] == eye:
                            visible += 1
                print(eye, "visible area in square mm", visible / 100)
        if not generated and character != "Evan":
            from photo_fit import fit, metrics

            def score(vertices, faces=q):
                return metrics(
                    vertices * 1000 - [0, 1684, 0], faces, Path("assets/source/head")
                )

            reference = json.loads(Path(args[1]).read_text())["mesh"]
            baseline_ids = next(
                part["vertices"]
                for part in reference["parts"]
                if part["name"] == "Head"
            )
            baseline = np.array(reference["vertices"])[:, 1:][
                np.array(baseline_ids) - 1
            ]
            assert np.array_equal(
                np.array([face for _, face in reference["faces"][: len(q)]]) - 1, q
            )
            before, after = score(baseline), score(src)
            fitted = fit(baseline * 1000 - [0, 1684, 0], q, Path("assets/source/head"))
            error = np.abs(fitted - (src * 1000 - [0, 1684, 0])).max()
            print("Maximum refit difference in mm", error)
            assert error < 0.01
            print("B19", before, character, after)
            for key, limit in (("profile", 1.1), ("front", 1), ("lips", 2.3)):
                assert before[key] > limit and after[key] < limit

    else:
        # Three quads per independent strip, with one eight-edge boundary.
        sections = src.reshape(-1, 4, 2, 3)
        template = np.array([[0, 2, 3, 1], [2, 4, 5, 3], [4, 6, 7, 5]])
        expected = template + 8 * np.arange(len(sections))[:, None, None]
        assert np.array_equal(q, expected.reshape(-1, 4))
        centres = uv[rows][::3, :, 0].mean(1)
        if not generated and character == "Portrait":
            # The groom was warped with B19 UVs intact. Check the source ramp.
            donor = bpy.data.libraries
            with donor.load(
                str(Path("assets/source/dunlin-b19/Evan.blend").resolve())
            ) as (_, loaded):
                loaded.objects = [label]
            donor_mesh = loaded.objects[0].data
            sections = np.array([v.co[:] for v in donor_mesh.vertices]).reshape(
                sections.shape
            )
        predicted = ribbon_uv(sections, centres).reshape(-1, 2)[q]
        assert np.allclose(predicted, uv[rows], atol=2e-6, rtol=0)
        print(label, len(sections), "ribbons")
