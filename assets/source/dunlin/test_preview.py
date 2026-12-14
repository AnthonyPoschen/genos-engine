"""Check the skin at a split UV seam after the default outfit is selected."""

import json
import struct
import tempfile
import unittest
from pathlib import Path

import numpy as np
from PIL import Image
from preview import export_glb
from scipy.spatial.transform import Rotation
from wardrobe import option, slot


def sample(folder, rigged):
    for layer in ("albedo", "orm", "normal"):
        Image.new("RGB", (16, 16)).save(folder / f"dunlin_{layer}.png")
    mesh = {
        "vertices": [
            [1, 9, 9, 9],
            [2, 2, 1, 0],
            [3, 3, 1, 0],
            [4, 3, 2, 0],
            [5, 2, 2, 0],
        ],
        "faces": [[1, [1, 2, 3]], [2, [2, 3, 4]], [3, [2, 4, 5]]],
        "slots": [slot("test", 0, option("worn", "front"), option("spare", "back"))],
        "parts": [
            {"name": "front", "vertices": [2, 3, 4, 5]},
            {"name": "back", "vertices": [1]},
        ],
    }
    if rigged:
        mesh["bones"] = [
            {"name": "base", "parent": None, "position": [2, 1, 0], "dqs_blend": 0},
            {"name": "hinge", "parent": "base", "position": [3, 1, 0], "dqs_blend": 0},
        ]
        mesh["weights"] = [
            [1, [["base", 1]]],
            [2, [["base", 1]]],
            [3, [["hinge", 1]]],
            [4, [["base", 0.25], ["hinge", 0.75]]],
            [5, [["base", 1]]],
        ]
        tracks = [
            {
                "bone": bone,
                "keys": [
                    {"time": 0, "rotation": [0, 0, 0]},
                    {"time": 1, "rotation": turn, "offset": offset},
                ],
            }
            for bone, turn, offset in [
                ("base", [0, 0, 90], [0, 1, 0]),
                ("hinge", [90, 0, 90], [1, 0, 0]),
            ]
        ]
        mesh["clips"] = [{"name": "fold", "duration": 2, "tracks": tracks}]
    uv = np.array(
        [
            [[0, 0], [1, 0], [0, 1]],
            [[1, 0], [2, 0], [1, 1]],
            [[1, 1], [0, 2], [0, 1]],
        ]
    )
    export_glb({"mesh": mesh}, folder, uv / 2)
    return (folder / "dunlin.glb").read_bytes()


def decode(glb):
    size = struct.unpack_from("<I", glb, 12)[0]
    tree = json.loads(glb[20 : 20 + size])

    def read(index):
        accessor = tree["accessors"][index]
        view = tree["bufferViews"][accessor["bufferView"]]
        start = 28 + size + view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
        dtype = {5121: "u1", 5123: "<u2", 5125: "<u4", 5126: "<f4"}
        width = {"SCALAR": 1, "VEC4": 4, "VEC3": 3, "MAT4": 16}[accessor["type"]]
        data = np.frombuffer(
            glb, dtype[accessor["componentType"]], accessor["count"] * width, start
        )
        return data.reshape(-1, width)

    return tree, read


class PreviewTest(unittest.TestCase):
    def test_portable_pose(self):
        with tempfile.TemporaryDirectory() as folder:
            tree, read = decode(sample(Path(folder), rigged=True))
        node = next(node for node in tree["nodes"] if "mesh" in node)
        primitive = tree["meshes"][node["mesh"]]["primitives"][0]
        self.assertEqual(read(primitive["indices"]).size, 6)
        skin = tree["skins"][node["skin"]]
        (clip,) = tree["animations"]
        self.assertEqual(clip["name"], "fold")
        for channel in clip["channels"]:
            sampler = clip["samplers"][channel["sampler"]]
            self.assertEqual(read(sampler["input"])[-1, 0], 2)
            target = channel["target"]
            tree["nodes"][target["node"]][target["path"]] = read(sampler["output"])[-1]

        transforms = {}
        for index in skin["joints"]:
            joint = tree["nodes"][index]
            matrix = np.eye(4)
            matrix[:3, :3] = Rotation.from_quat(joint["rotation"]).as_matrix()
            matrix[:3, 3] = joint["translation"]
            transforms[index] = matrix
        for index in skin["joints"]:
            for child in tree["nodes"][index].get("children", []):
                transforms[child] = transforms[index] @ transforms[child]
        inverse = read(skin["inverseBindMatrices"]).reshape(-1, 4, 4).transpose(0, 2, 1)
        skinning = np.array([transforms[i] for i in skin["joints"]]) @ inverse
        attrs = primitive["attributes"]
        seam = (read(attrs["POSITION"]) == [3, 2, 0]).all(axis=1)
        weights = read(attrs["WEIGHTS_0"])[seam]
        joints = read(attrs["JOINTS_0"])[seam]
        posed = skinning[joints] @ [3, 2, 0, 1]
        blended = np.sum(posed * weights[:, :, None], axis=1)
        np.testing.assert_allclose(blended, [[1.75, 3.75, 0.75, 1]] * 2, atol=1e-6)

    def test_unrigged_preview(self):
        with tempfile.TemporaryDirectory() as folder:
            tree, read = decode(sample(Path(folder), rigged=False))
        self.assertNotIn("skins", tree)
        self.assertNotIn("animations", tree)
        self.assertEqual(read(tree["meshes"][0]["primitives"][0]["indices"]).size, 6)


if __name__ == "__main__":
    unittest.main()
