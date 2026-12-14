"""Guard the difference between two UV islands crossing and a shared edge."""

import unittest

import numpy as np
import trimesh
from atlas import layers
from PIL import Image
from preview import check_atlas


class AtlasTest(unittest.TestCase):
    def test_only_shared_edge_is_allowed(self):
        # The diagonal hits eight pixel centres exactly.
        uv = np.array([[0, 0], [1, 0], [1, 1], [0, 1]], dtype=float)
        surface = trimesh.Trimesh(
            vertices=np.column_stack([uv, np.zeros(len(uv))]),
            faces=[[0, 1, 2], [0, 2, 3]],
            visual=trimesh.visual.TextureVisuals(
                uv=uv,
                material=trimesh.visual.material.PBRMaterial(
                    baseColorTexture=Image.new("RGB", (8, 8))
                ),
            ),
            process=False,
        )
        check_atlas(surface)
        surface.visual.uv[3] = uv[1]
        with self.assertRaisesRegex(ValueError, "28 repeats"):
            check_atlas(surface)

    def test_split_two_legs_projected_to_one_side(self):
        leg = np.array([[0, 0, 0], [0, 0, 1], [0, 1, 0]], dtype=float)
        groups = list(layers(np.array([leg, leg + [1, 0, 0]]), 0))
        self.assertEqual([[0], [1]], [g.tolist() for g in groups])


if __name__ == "__main__":
    unittest.main()
