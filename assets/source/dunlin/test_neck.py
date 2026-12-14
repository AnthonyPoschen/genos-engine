"""Check the connection and the unlit neck before adding grain or shadows."""

import unittest

import numpy as np
from finishes import shade
from forms import pieces
from portrait import head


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
            rgb, *_ = shade("face", "portrait", pixels, np.random.default_rng(1))
            self.assertGreater(rgb.mean(axis=1).std(), 5.0)


if __name__ == "__main__":
    unittest.main()
