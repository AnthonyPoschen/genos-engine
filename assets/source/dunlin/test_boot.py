"""Keep tread inside both lower sole rims, including the heel and toe."""

import unittest

import numpy as np
from extremities import boot
from forms import pieces
from scipy.spatial import ConvexHull


def tread_geometry(side, label):
    first = len(pieces)
    try:
        boot(side, label)
        return [points for _, finish, points, _ in pieces[first:] if finish == "tread"]
    finally:
        del pieces[first:]


class BootTest(unittest.TestCase):
    def test_ground_blocks_fit_the_sole(self):
        for side, label in [(-1, "r"), (1, "l")]:
            with self.subTest(boot=label):
                sole, *blocks = sorted(
                    tread_geometry(side, label),
                    key=lambda p: p[:, 1].max(),
                    reverse=True,
                )
                self.assertTrue(blocks, "sole has no tread blocks")
                floor = sole[:, 1].min()
                rim = sole[sole[:, 1] == floor][:, [0, 2]]
                # This outsole has a convex lower rim. Its edge normals give
                # signed distances even on the angled heel and toe facets.
                edges = ConvexHull(rim).equations
                points = np.concatenate(blocks)
                outside = points[:, [0, 2]] @ edges[:, :2].T + edges[:, 2]
                self.assertLessEqual(outside.max(), -2.0, "tread leaves its 2 mm inset")
                for block in blocks:
                    self.assertGreater(block[:, 1].max(), floor, "floating tread")
                    self.assertAlmostEqual(block[:, 1].min(), 0.0)
                ground = points[points[:, 1] == 0, 2]
                self.assertLess(ground.min() - rim[:, 1].min(), 20, "bare heel")
                self.assertLess(rim[:, 1].max() - ground.max(), 20, "bare toe")


if __name__ == "__main__":
    unittest.main()
