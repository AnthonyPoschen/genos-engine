"""Check a skinned tube with known separation, plus the native clip path."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from human_bend import measure_bend

TOOL = Path(__file__).with_name("human_bend.py")
CHAIN = ["upper_arm_l", "forearm_l", "hand_l"]


def tube(gap_mm):
    # A 20 mm square tube folds into two parallel limbs with a gap down the middle.
    heads = [[0, 0.05, 0], [0, 0, 0], [0, -0.05, 0]]
    bones = [{"name": n, "position": p} for n, p in zip(CHAIN, heads)]
    bent = [{"name": n, "position": p} for n, p in zip(CHAIN, [[0, 0.03, 0.04], heads[1], [0, -0.03, 0.04]])]
    rest, posed, faces = [], [], []
    previous = []
    for height in (35, 25, 15, 5, 2, -2, -5, -15, -25, -35):
        row = []
        for x, z in ((-10, -10), (10, -10), (10, 10), (-10, 10)):
            vertex = 3 * len(rest) + 1
            row.append(vertex)
            rest.append([vertex, x / 1000, height / 1000, z / 1000])
            y = (gap_mm / 2 if z > 0 else 20) * (1 if height > 0 else -1)
            posed.append(
                {"id": vertex, "position": [x / 1000, y / 1000, (abs(height) - (2 if z < 0 else 0)) / 1000]}
            )
        if previous:
            for i in range(4):
                faces.append([len(faces) + 1, [previous[i - 1], previous[i], row[i], row[i - 1]]])
        previous = row
    mesh = {"vertices": rest, "faces": faces, "bones": bones}
    sample = {"clip": "hold", "time": 0.0, "vertices": posed[::-1], "bones": bent}
    return mesh, sample


def check(mesh, sample, **kwargs):
    return measure_bend(mesh, sample, "forearm_l", radius_mm=10, half_band_mm=21, **kwargs)


class BendTest(unittest.TestCase):
    def test_contact_requires_close_surfaces_that_do_not_cross(self):
        for gap in (-1.5, 1.5, 5.0):
            with self.subTest(gap=gap):
                result = check(*tube(gap))
                self.assertAlmostEqual(result["min_gap_mm"], gap)
                expected = 29.5 if gap == 1.5 else 0
                self.assertEqual(result["runs_mm"], [expected] * 3)
        self.assertEqual(check(*tube(1.5), clearance_mm=1)["center_run_mm"], 0)

    def test_a_rigid_skin_keeps_volume_and_edge_lengths_on_a_custom_chain(self):
        mesh, sample = tube(2)
        for i, name in enumerate(["shoulder", "elbow", "wrist"]):
            mesh["bones"][i]["name"] = sample["bones"][i]["name"] = name
        sample["vertices"] = [{"id": v, "position": [0.3 + z, y - 0.4, -x]} for v, x, y, z in mesh["vertices"]]
        result = measure_bend(
            mesh, sample, "elbow", radius_mm=10, half_band_mm=21, proximal="shoulder", distal="wrist"
        )
        self.assertAlmostEqual(result["volume_ratio"], 1)
        self.assertAlmostEqual(result["stretch"], 1)
        self.assertAlmostEqual(result["compression"], 1)
        self.assertAlmostEqual(result["max_fold_deg"], 90)
        self.assertIsNone(result["min_gap_mm"])
        self.assertEqual(result["center_run_mm"], 0)

    def test_open_skin_invalidates_the_volume(self):
        mesh, sample = tube(2)
        mesh["faces"].pop(9)
        with self.assertRaisesRegex(ValueError, "Open joint band"):
            check(mesh, sample)

    def test_a_straight_pose_has_no_bend_plane(self):
        mesh, sample = tube(2)
        sample["bones"] = mesh["bones"]
        with self.assertRaisesRegex(ValueError, "bend plane"):
            check(mesh, sample)

    def test_cli_samples_external_clip_and_leaves_the_document_alone(self):
        mesh, _ = tube(2)
        for parent, bone in zip([None, *CHAIN[:-1]], mesh["bones"]):
            bone["parent"] = parent
        mesh.update(
            weights=[[v, [[CHAIN[0] if y > 0 else CHAIN[1], 1]]] for v, _, y, _ in mesh["vertices"]],
            uvs=[],
            objects=[],
            seams=[],
            parts=[],
            slots=[],
            references=[],
            selection={"mode": "face", "vertices": [], "edges": [], "faces": []},
        )
        doc = {"format": "genos-mesh-document", "version": 1, "mesh": mesh}
        keys = [{"time": 0, "rotation": [0, 0, 0]}, {"time": 1, "rotation": [-90, 0, 0]}]
        clip = {"name": "fold", "duration": 1, "tracks": [{"bone": CHAIN[1], "keys": keys}]}
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "tube.json"
            clips = Path(tmp) / "tube.clips"
            path.write_text(json.dumps(doc))
            clips.write_text(json.dumps({"clips": [clip]}))
            cmd = [
                sys.executable,
                str(TOOL),
                str(path),
                "--clips",
                str(clips),
                "--clip",
                "fold",
                "--bone",
                "forearm_l",
                "--radius-mm",
                "10",
                "--half-band-mm",
                "21",
                "--time",
                "0.5",
                "--time",
                "1",
                "--min-run-mm",
                "50",
            ]
            result = subprocess.run(cmd, capture_output=True, text=True, check=False)
            self.assertEqual(result.returncode, 1, result.stderr)
            first, last = json.loads(result.stdout)
            self.assertAlmostEqual(first["angle_deg"], 45)
            self.assertAlmostEqual(last["angle_deg"], 90)
            self.assertTrue(last["failures"])
            self.assertEqual(json.loads(path.read_text()), doc)


if __name__ == "__main__":
    unittest.main()
