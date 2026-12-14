"""Check head and neck geometry and unlit skin before adding grain or shadows."""

import unittest

import numpy as np
import trimesh
from finishes import complexion
from forms import pieces
from portrait import head


def profile(surface, offset, heights, axis=0, side=1):
    """Intersect the real triangles at fixed X (or Z for the jaw corner)."""
    normal = np.eye(3)[axis]
    cut = trimesh.intersections.mesh_plane(surface, normal, offset * normal).reshape(
        -1, 3
    )
    cut = cut[cut[:, 2 - axis] * side > 0]
    cut = cut[cut[:, 1].argsort()]
    return np.interp(heights, cut[:, 1], cut[:, 2 - axis])


class PortraitTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        start = len(pieces)
        try:
            head()
            cls.surfaces = {}
            for part, _, points, triangles in pieces[start:]:
                mesh = trimesh.Trimesh(points, triangles, process=False)
                cls.surfaces.setdefault(part, []).append(mesh)
            (cls.face,) = cls.surfaces["face"]
        finally:
            del pieces[start:]

    def test_jaw_climbs_away_from_chin_and_keeps_its_corner(self):
        y = np.arange(1520, 1610, 2)

        def turn_at(x):
            return y[np.argmax(np.diff(profile(self.face, x, y)))]

        for side in (-1, 1):
            self.assertIn(turn_at(side * 46) - turn_at(0), range(10, 26))
            width = side * profile(self.face, 50, [1570, 1594, 1614], axis=2, side=side)
            self.assertGreater(width[1] - width[0], 8)
            self.assertLess(width[2] - width[1], 5)

    def test_no_chin_crease_at_the_nape(self):
        # Angle between consecutive two-millimetre profile chords.
        for side, limit in [(-1, 5), (1, 24)]:
            z = profile(self.face, 0, np.arange(1530, 1610, 2), side=side)
            angles = np.degrees(np.arctan(np.diff(z) / 2))
            self.assertLess(abs(np.diff(angles)).max(), limit)

    def test_nose_tip_and_lower_lid_transition(self):
        z = profile(self.face, 0, np.arange(1625, 1666, 2))
        self.assertLess(abs(np.diff(z)).max(), 5)
        for x in (-23, 23):
            lid = profile(self.face, x, np.arange(1670, 1684))
            self.assertLess(abs(np.diff(lid)).max(), 1.5)

    def test_ears_have_no_separate_helix(self):
        for ear in ("ear_l", "ear_r"):
            self.assertEqual(len(self.surfaces[ear]), 1)
            self.assertEqual(self.surfaces[ear][0].body_count, 1)

    def test_cheek_stays_level_in_front_of_the_ear(self):
        # A welded edge passed while the strip beyond it rose by 5 mm.
        # Follow the cheek inwards to the tragus at several heights.
        heights = np.arange(1646, 1671, 3)
        for side, part in [(-1, "ear_r"), (1, "ear_l")]:
            with self.subTest(part=part):
                (ear,) = self.surfaces[part]
                skin = trimesh.util.concatenate([self.face, ear])
                sections = [
                    profile(skin, z, heights, axis=2, side=side) for z in range(22, 34)
                ]
                self.assertLess(np.ptp(sections, axis=0).max(), 0.65)
                # Keep the small fold just inside the opening.
                flap = side * profile(skin, 16, [1655], axis=2, side=side)
                bowl = side * profile(skin, 12, [1655], axis=2, side=side)
                self.assertGreater(flap[0] - bowl[0], 3.0)

    def test_ear_colour_matches_nearby_skin_and_keeps_fold_detail(self):
        def patch(mesh, finish, side, bottom, top, back, front):
            # Sample outward-facing triangles in profile, in model millimetres.
            x, y, z = mesh.triangles_center.T
            visible = (side * x > 59) & (side * mesh.face_normals[:, 0] > 0)
            region = (bottom < y) & (y < top) & (back < z) & (z < front)
            points = mesh.triangles_center[visible & region]
            self.assertGreater(len(points), 10)
            return complexion(points, finish)[0]

        for side, part in [(-1, "ear_r"), (1, "ear_l")]:
            with self.subTest(part=part):
                (ear,) = self.surfaces[part]
                skin = patch(self.face, "portrait", side, 1619, 1628, 6, 23)
                lobe = patch(ear, "ear", side, 1630, 1643, 6, 23)
                bowl = patch(ear, "ear", side, 1650, 1670, 2, 14)
                # Dunlin's raw projection shifted the lobe by 8–13 RGB levels.
                gap = abs(lobe.mean(axis=0) - skin.mean(axis=0)).max()
                self.assertLess(gap, 7)
                self.assertGreater(lobe.mean(axis=1).std(), 3)
                self.assertGreater(lobe.mean() - bowl.mean(), 5)


class NeckTest(unittest.TestCase):
    def test_same_surface_reaches_the_collar_and_crown(self):
        start = len(pieces)
        try:
            head()
            (face,) = [v for part, _, v, _ in pieces[start:] if part == "face"]
            self.assertLess(face[:, 1].min(), 1490)
            self.assertGreater(face[:, 1].max(), 1790)
            rear = face[face[:, 2] < -42]
            for y in range(1490, 1670, 5):
                self.assertTrue(np.any(abs(rear[:, 1] - y) < 2), y)
        finally:
            del pieces[start:]

    def test_nape_has_detail_in_both_skin_and_hair(self):
        # Sample small patches behind the head, where the old projection
        # faded to either brown or black with just a little added grain.
        for centre, depth in [(1540, -55), (1660, -80)]:
            u, v = np.mgrid[-14:14:0.5, -8:8:0.5].reshape(2, -1)
            pixels = np.stack([u, centre + v, depth + u * u / 135], axis=1)
            rgb, _ = complexion(pixels, "portrait")
            self.assertGreater(rgb.mean(axis=1).std(), 5.0)


if __name__ == "__main__":
    unittest.main()
