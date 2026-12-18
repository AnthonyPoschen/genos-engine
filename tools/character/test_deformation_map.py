"""Exercise visibility and per-face counts on overlapping surfaces."""

import tempfile
import unittest
from pathlib import Path

import numpy as np
from deformation import DeformationScan
from deformation_map import save_map
from PIL import Image


class MapTest(unittest.TestCase):
    def test_hidden_stretch_counts_once_and_becomes_visible_from_the_back(self):
        # The rear quad expands to match the front one. A separate triangle
        # checks that unsupported fields do not hide neighboring values.
        vertices = [
            [1, 0, 0, 1],
            [2, 1, 0, 1],
            [3, 1, 1, 1],
            [4, 0, 1, 1],
            [5, 0, 0, 0],
            [6, 0.4, 0, 0],
            [7, 0.4, 1, 0],
            [8, 0, 1, 0],
            [9, 1.1, 0, 1],
            [10, 1.2, 0, 1],
            [11, 1.1, 0.1, 1],
        ]
        scan = DeformationScan(
            {"vertices": vertices, "faces": [[141, [1, 2, 3, 4]], [12, [5, 6, 7, 8]], [328, [9, 10, 11]]]}
        )
        pose = scan.rest.copy()
        pose[[5, 6], 0] = 1
        with tempfile.TemporaryDirectory() as work:
            for yaw in (0, 180):
                path = Path(work) / f"{yaw}.png"
                info = save_map(
                    scan, pose, path, clip="slide", time=0.5, metric="stretch", view=[yaw, 0], limits={}
                )
                stretch = info["counts"]["posed"]["stretch"]
                self.assertEqual(stretch["faces_above"], 1)
                self.assertEqual(stretch["face"], 12)
                self.assertEqual(stretch["visible"], yaw == 180)
                with Image.open(path) as picture:
                    pixels = np.asarray(picture)
                # The hot yellow patch occupies much of a panel when visible.
                red, green, blue = pixels.transpose(2, 0, 1)
                yellow = np.count_nonzero((red > 230) & (green > 215) & (blue < 200))
                if yaw == 180:
                    self.assertGreater(yellow, 50000)
                else:
                    self.assertLess(yellow, 5000)
