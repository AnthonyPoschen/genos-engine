"""Analytic surface maps. No game model or skeleton is required."""

import unittest

import numpy as np
from deformation import DeformationScan, chord_deviation

SQUARE = np.array([[0.0, 0, 0], [1.0, 0, 0], [1.0, 1, 0], [0.0, 1, 0]])
IDS = [11, 29, 33, 80]


def scan(points=SQUARE, loop=IDS):
    return DeformationScan(
        {
            "vertices": [[i, *p] for i, p in zip(IDS, points, strict=True)],
            "faces": [[150, loop]],
            "weights": [[i, [["thigh", 1.0]]] for i in IDS],
        }
    )


def pose(points):
    return {
        "vertices": list(
            reversed([{"id": i, "position": p.tolist()} for i, p in zip(IDS, points, strict=True)])
        )
    }


class DeformationTests(unittest.TestCase):
    def test_crease_spanning_several_faces_ignores_rigid_motion(self):
        profile = np.array([[0, 0, 0], [1, 1, 0], [2, 3, 4], [4, 0, 0]])
        self.assertAlmostEqual(chord_deviation(profile), 5)
        self.assertAlmostEqual(chord_deviation(profile[::-1, [2, 0, 1]] + 27), 5)
        self.assertAlmostEqual(chord_deviation([[0, 0, 0], [4, 0, 0], [3, 0, 0]]), 1)
        for invalid in (profile[:2], profile[:, :2], profile * 0, profile * np.nan):
            with self.assertRaises(ValueError):
                chord_deviation(invalid)

    def test_rigid_transform_and_shuffled_ids(self):
        m = scan().measure(pose(SQUARE[:, [1, 2, 0]] + 2))
        for key in ("stretch", "compression", "area_loss", "area_gain", "crowding", "aspect"):
            self.assertAlmostEqual(m[key]["value"], 1)
        for key in ("corner_deg", "twist_deg", "fold_deg", "shear_deg"):
            self.assertAlmostEqual(m[key]["value"], 0)
        self.assertEqual(m["stretch"]["bone"], "thigh")
        self.assertEqual(m["stretch"]["vertices"], IDS)

    def test_diagonal_squeeze_even_with_unchanged_area(self):
        # Rotate a (4, 1/4) scale by 45 degrees. No quad edge is shortened.
        change = np.array([[2.125, 1.875, 0], [1.875, 2.125, 0], [0, 0, 1]])
        m = scan().measure(pose(SQUARE @ change))
        self.assertAlmostEqual(m["area_loss"]["value"], 1)
        self.assertAlmostEqual(m["stretch"]["value"], 4)
        self.assertAlmostEqual(m["compression"]["value"], 4)
        self.assertAlmostEqual(m["aspect"]["value"], 16)
        self.assertGreater(m["shear_deg"]["value"], 80)
        self.assertGreater(m["corner_deg"]["value"], 80)

    def test_area_loss_reaches_incident_vertex_rings(self):
        m = scan().measure(pose(SQUARE * 0.5))
        self.assertAlmostEqual(m["area_loss"]["value"], 4)
        self.assertAlmostEqual(m["crowding"]["value"], 4)
        self.assertAlmostEqual(m["area_gain"]["value"], 0.25)
        self.assertEqual(m["area_loss"]["face"], 150)

    def test_both_diagonal_bend_and_relative_twist(self):
        warped = SQUARE.copy()
        warped[2, 2] = 1
        m = scan().measure(pose(warped))
        self.assertAlmostEqual(m["fold_deg"]["value"], 60)
        self.assertGreater(m["twist_deg"]["value"], 40)
        self.assertAlmostEqual(scan(warped).measure(pose(warped))["twist_deg"]["value"], 0)

    def test_triangle_has_no_quad_or_adjacency_measures(self):
        m = scan(loop=IDS[:3]).measure(pose(SQUARE))
        for key in ("aspect", "fold_deg", "corner_deg", "twist_deg"):
            self.assertIsNone(m[key]["value"])

    def test_fail_closed_on_missing_and_collapsed_samples(self):
        with self.assertRaisesRegex(ValueError, "Missing posed vertex"):
            scan().measure({"vertices": []})
        with self.assertRaisesRegex(ValueError, "face 150"):
            scan().measure(pose(SQUARE * 0))

    def test_internal_bend_ignores_external_hinge_and_counts_unique_faces(self):
        points = np.vstack([SQUARE, [[1, 0, 1], [1, 1, 1]]])
        mesh = {
            "vertices": [[i, *p] for i, p in enumerate(points)],
            "faces": [[19, [0, 1, 2, 3]], [51, [1, 4, 5, 2]]],
        }
        m = DeformationScan(mesh).measure(
            {"vertices": [{"id": i, "position": p} for i, p in enumerate(points)]},
            {"fold_deg": 45, "bend_deg": 45, "aspect": 0.9},
        )
        self.assertAlmostEqual(m["bend_deg"]["value"], 0)
        self.assertEqual(m["bend_deg"]["faces_over_limit"], 0)
        self.assertEqual(m["fold_deg"]["faces_over_limit"], 2)
        self.assertEqual(m["aspect"]["faces_over_limit"], 2)

    def test_invalid_topology_does_not_silently_change_selection(self):
        mesh = {"vertices": [[i, *p] for i, p in zip(IDS, SQUARE, strict=True)]}
        with self.assertRaisesRegex(ValueError, "Duplicate face ID 7"):
            DeformationScan(dict(mesh, faces=[[7, IDS], [7, IDS[:3]]]))
        with self.assertRaisesRegex(ValueError, "Missing bind vertex on face 8"):
            DeformationScan(dict(mesh, faces=[[7, IDS], [8, [11, 29, 111]]]))
