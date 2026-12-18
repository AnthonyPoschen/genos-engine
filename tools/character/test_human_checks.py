"""Character regressions using unit cubes and an independent rig."""

import unittest

import human_checks as hc
import numpy as np


class CharacterTests(unittest.TestCase):
    def test_crossing_counts_original_quads_in_either_order_and_excludes_touch(self):
        p = np.array(
            [
                [-2, -2, 0],
                [2, -2, 0],
                [2, 2, 0],
                [-2, 2, 0],
                [-1, 0, -1],
                [1, 0, -1],
                [1, 0, 1],
                [-1, 0, 1],
            ],
            dtype=float,
        )
        base, moving = np.arange(8).reshape(2, 1, 4)
        both = np.vstack([base, moving])
        for left, right, expected in [(both, base, [[1, 0]]), (base, both, [[0, 1]])]:
            np.testing.assert_array_equal(hc.crossing_quads(p, left, right), expected)
        p[4:, 2] += 1
        self.assertEqual(len(hc.crossing_quads(p, base, moving)), 0)
        p[4:, 2] += 1
        self.assertEqual(len(hc.crossing_quads(p, base, moving)), 0)

    def test_foreground_lid_and_oblique_exposure(self):
        # A lid the same width as the globe hides it from straight ahead.
        # Shifting the ray by half its width reveals one column of samples.
        p = np.array([[x, y, z] for z in (0, 1) for x, y in ((0, 0), (2, 0), (2, 2), (0, 2))])
        q = np.arange(8).reshape(2, 4)
        for slope, expected in ((0, 0), (1, 2), (-1, 2)):
            self.assertEqual(hc.eye_exposure(p, q, q[0], q[1], pitch=1, slope=slope), expected)
        self.assertEqual(hc.eye_exposure(p, q, q[1], q[0], pitch=1, slope=0), 4)

    def test_signed_gaps_and_dental_travel(self):
        rest = np.array([[-2, 0, 1], [0, 1, 2], [2, 0, 1], [0, 0, 2]])
        seal, opened, rounded = [rest.copy() for _ in range(3)]
        seal[3, 1] += 2
        opened[3, 1] -= 3
        rounded[:, 0] //= 2
        self.assertEqual(hc.mouth_motion(rest, seal, opened, rounded, np.arange(4)), (-1, 4, 2))
        travel = hc.jaw_travel(rest, opened, {"fixed": [1], "moving": [3]})
        self.assertEqual(travel, {"fixed": (0, 0), "moving": (3, 3)})

    def test_masks_cannot_accidentally_drive_the_same_bone(self):
        clips = [{"name": k, "tracks": [{"bone": "jaw"}]} for k in ("aa", "oo")]
        with self.assertRaisesRegex(ValueError, "jaw"):
            hc.check_masks({"speech": ["jaw"]}, clips, {"aa": "speech", "oo": "speech"}, disjoint=True)

    def test_influences_must_exist_for_each_vertex(self):
        bones = [{"name": "joint", "position": [0, 0, 0], "tail": [0, 1, 0], "parent": None}]
        mesh = {"bones": bones, "vertices": [[7, 0, 0, 0]], "weights": [[7, [["joint", 1]]]]}
        self.assertEqual(hc.check_skin(mesh, bones), set())
        mesh["weights"][0][1][0][0] = "unknown"
        with self.assertRaisesRegex(ValueError, "vertex 7"):
            hc.check_skin(mesh, bones)

    def test_removable_shell_and_crown(self):
        faces = list(enumerate([[0, 2, 1], [2, 0, 3], [0, 1, 3], [1, 2, 3]]))
        hc.check_closed(faces)
        with self.assertRaisesRegex(ValueError, "Edge"):
            hc.check_closed(faces[:-1])
        vertices = [[1, 0, 7, 3], [2, 0, 9, 3]]
        self.assertEqual(hc.hair_height(vertices, [1], [2]), 2)
        with self.assertRaisesRegex(ValueError, "shares"):
            hc.hair_height(vertices, [1], [1, 2])

    def test_local_turn_and_edge_ratios(self):
        rest = np.array([[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0]])
        q = np.array([[0, 1, 2], [1, 3, 2]])
        self.assertAlmostEqual(hc.max_fold_deg(rest, q), 0, places=5)
        folded = rest.copy()
        folded[3] = [0, 0, 0]
        self.assertAlmostEqual(hc.max_fold_deg(folded, q), 180, places=5)
        np.testing.assert_allclose(hc.edge_ratios(rest, rest * 2, [0, 1], [1, 3]), [2, 2])
        with self.assertRaisesRegex(ValueError, "Collapsed"):
            hc.edge_ratios(rest, folded, [0], [3])

    def test_finger_angle_and_contact(self):
        bones = [
            {"name": k, "position": [0, 0, 0], "tail": v} for k, v in (("a", [0, 1, 0]), ("b", [0, 1, 1]))
        ]
        self.assertAlmostEqual(hc.finger_bend({"bones": bones}, "a", "b"), 45)
        p = np.array([[0, 1, 0], [0, 0, 0], [0, 3, 0]])
        np.testing.assert_allclose(hc.ground_clearances(p, [[0, 1], [2]], 1), [-1, 2])

    def test_outline_interpolates_between_rings_in_camera_space(self):
        points = np.array([[-1, 0, 0], [1, 0, 0], [3, 2, 0], [-1, 2, 0]])
        faces = np.array([[0, 1, 2, 3]])
        args = (points, faces, [0, 0, 0], [0, 2, 0])
        np.testing.assert_allclose(hc.limb_profile(*args, [0, 0, 1], [0.5, 1.5]), [[-1, 1.5], [-1, 2.5]])
        np.testing.assert_allclose(hc.limb_profile(*args, [0, 0, -1], [1]), [[-2, 1]])
        with self.assertRaisesRegex(ValueError, "limb axis"):
            hc.limb_profile(*args, [0, 1, 0], [1])
        with self.assertRaisesRegex(ValueError, "No limb"):
            hc.limb_profile(*args, [0, 0, 1], [3])

    def test_toe_bend_excludes_bind_angle_and_ankle_pitch(self):
        def foot(a, b):
            return {
                "bones": [
                    {"name": "foot", "position": [0, 0, 0], "tail": a},
                    {"name": "toe", "position": a, "tail": np.add(a, b)},
                ]
            }

        bind = foot([1, 0, 0], [1, 1, 0])
        swing = foot([0, 0, -1], [0, 1, -1])
        push = foot([0, 0, -1], [0, 1, 0])
        self.assertAlmostEqual(hc.toe_bend(bind, swing, "foot", "toe"), 0)
        self.assertAlmostEqual(hc.toe_bend(bind, push, "foot", "toe"), 45)
