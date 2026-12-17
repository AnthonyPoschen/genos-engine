"""Check clip sampling, region selection and CLI limits on a two-bone strip."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOL = Path(__file__).with_name("human_deform.py")


class ScreenTest(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.path = Path(work.name) / "strip.json"
        # Preserve sparse IDs. Only the second quad stretches at the middle key.
        vertices = [[10 * x + y + 1, x, y, 0] for x in range(3) for y in range(2)]
        mesh = {
            "vertices": vertices,
            "faces": [[12, [1, 11, 12, 2]], [48, [11, 21, 22, 12]]],
            "weights": [[i, [["slide" if x == 2 else "base", 1]]] for i, x, *_ in vertices],
            "bones": [
                {"name": "base", "parent": None, "position": [0, 0, 0], "tail": [1, 0, 0]},
                {"name": "slide", "parent": "base", "position": [1, 0, 0], "tail": [2, 0, 0]},
            ],
            "uvs": [],
            "objects": [],
            "seams": [],
            "parts": [],
            "slots": [],
            "references": [],
            "selection": {"mode": "face", "vertices": [], "edges": [], "faces": []},
        }
        keys = [
            {"time": t, "rotation": [0, 0, 0], "offset": [amount, 0, 0]}
            for t, amount in [(0, 0), (0.4, 1), (1, 0)]
        ]
        self.clip = {"name": "reach", "duration": 1, "tracks": [{"bone": "slide", "keys": keys}]}
        self.doc = {"format": "genos-mesh-document", "version": 1, "mesh": mesh}
        self.path.write_text(json.dumps(self.doc))
        self.clips = self.path.with_suffix(".clips")
        self.clips.write_text(json.dumps({"clips": [self.clip]}))

    def run_screen(self, *args, code=0):
        source = [] if "--rest" in args or "--all-clips" in args else ["--clip", "reach"]
        cmd = [sys.executable, str(TOOL), str(self.path), *source, *args]
        result = subprocess.run(cmd, capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, code, result.stderr or result.stdout)
        self.assertEqual(json.loads(self.path.read_text()), self.doc)
        if code == 2:
            self.assertNotIn("Traceback", result.stderr)
            return result.stderr
        return json.loads(result.stdout)

    def test_key_only_fault_is_reported_with_original_ids(self):
        result = self.run_screen("--clips", self.clips, "--limit", "stretch=1.8", code=1)
        self.assertEqual(result["samples"], 3)
        self.assertEqual(result["failures"], ["stretch"])
        worst = result["metrics"]["stretch"]
        self.assertAlmostEqual(worst["value"], 2)
        self.assertEqual(worst["face"], 48)
        self.assertEqual(worst["vertices"], [11, 21, 22, 12])
        self.assertEqual(worst["over_limit"], 1)
        self.assertAlmostEqual(worst["time"], 0.4)

    def test_grid_keeps_keys_and_bounds_select_whole_faces(self):
        self.doc["mesh"]["clips"] = [self.clip]
        self.path.write_text(json.dumps(self.doc))
        report = self.run_screen("--fps", "2", "--limit", "stretch=1.9", code=1)
        self.assertEqual(report["samples"], 4)
        self.assertAlmostEqual(report["metrics"]["stretch"]["time"], 0.4)
        rest = self.run_screen("--bounds", "0", "0", "0", "1", "1", "0", "--limit", "stretch=1.01")
        self.assertEqual(rest["vertices"], 4)
        self.assertAlmostEqual(rest["metrics"]["stretch"]["value"], 1)
        middle = self.run_screen("--time", "0", "--time", "0.2")
        self.assertEqual(middle["samples"], 2)
        self.assertAlmostEqual(middle["metrics"]["stretch"]["value"], 1.5)

    def test_region_peaks_keep_separate_times_and_count_each_original_face_once(self):
        # The first quad grows even more at a different time. The global
        # stretch peak alone would hide the second quad's earlier problem.
        self.clip["tracks"].append(
            {
                "bone": "base",
                "keys": [
                    {"time": t, "rotation": [0, 0, 0], "offset": [amount, 0, 0]}
                    for t, amount in [(0, 0), (0.4, 0), (1, 3)]
                ],
            }
        )
        mesh = self.doc["mesh"]
        mesh["bones"].append({"name": "anchor", "parent": None, "position": [0, 0, 0], "tail": [0, 1, 0]})
        mesh["weights"][:2] = [[i, [["anchor", 1]]] for i in (1, 2)]
        mesh["weights"][2:4] = [[i, [["base", 0.9], ["anchor", 0.1]]] for i in (11, 12)]
        mesh["clips"] = [self.clip]
        self.path.write_text(json.dumps(self.doc))
        report = self.run_screen("--group-by", "bone", "--limit", "stretch=1.5", code=1)
        groups = report["groups"]
        self.assertEqual(set(groups), {"anchor", "slide"})
        self.assertEqual(groups["anchor"]["metrics"]["stretch"]["time"], 1)
        second = groups["slide"]["metrics"]["stretch"]
        self.assertEqual(second["face"], 48)
        self.assertAlmostEqual(second["time"], 0.4)
        self.assertAlmostEqual(second["value"], 2)
        self.assertEqual(second["faces_over_limit"], 1)
        self.assertEqual(second["new_faces"], 1)
        # Only one quad belongs wholly to the named part. Keep the seam.
        mesh["parts"] = [
            {"name": "pad", "parent": None, "vertices": [1, 2, 11, 12], "relation": {"kind": "unique"}}
        ]
        self.path.write_text(json.dumps(self.doc))
        bind = self.run_screen("--rest", "--group-by", "part", "--limit", "aspect=0.9", code=1)
        self.assertEqual(sum(row["faces"] for row in bind["groups"].values()), 2)
        self.assertEqual(bind["groups"]["pad"]["metrics"]["aspect"]["new_faces"], 0)

    def test_heatmap_captures_the_peak_key_with_original_ids_and_limits(self):
        directory = self.path.parent / "output"
        report = self.run_screen(
            "--clips",
            self.clips,
            "--heatmap",
            "--out",
            directory,
            "--view",
            "0",
            "0",
            "--limit",
            "stretch=1.8",
            code=1,
        )
        image = report["heatmap"]
        self.assertEqual(list(directory.glob("*.png")), [Path(image["path"])])
        self.assertAlmostEqual(image["time"], 0.4)
        panel = image["counts"]["posed"]["stretch"]
        self.assertEqual(panel["face"], 48)
        self.assertEqual(panel["faces_above"], 1)
        self.assertEqual(report["metrics"]["stretch"]["faces_over_limit"], 1)

    def test_clip_map_includes_a_pinch_away_from_the_peak_stretch(self):
        self.clip["tracks"][0]["keys"].insert(
            2, {"time": 0.7, "rotation": [0, 0, 0], "offset": [-0.75, 0, 0]}
        )
        self.doc["mesh"]["clips"] = [self.clip]
        self.path.write_text(json.dumps(self.doc))
        report = self.run_screen("--heatmap", "--out", self.path.parent / "maps")
        counts = report["heatmap"]["counts"]
        self.assertAlmostEqual(report["heatmap"]["time"], 0.4)
        self.assertEqual(counts["posed"]["compression"]["faces_above"], 0)
        self.assertEqual(counts["clip"]["compression"]["faces_above"], 1)
        self.assertEqual(counts["clip"]["compression"]["face"], 48)

    def test_external_batch_keeps_separate_peaks_and_reports_every_clip_after_failure(self):
        self.doc["mesh"]["clips"] = [self.clip]
        self.path.write_text(json.dumps(self.doc))
        clips = [
            dict(self.clip, name="../reach"),
            {"name": "..@reach", "duration": 0.5, "tracks": []},
        ]
        self.clips.write_text(json.dumps({"clips": clips}))
        directory = self.path.parent / "output"
        result = self.run_screen(
            "--all-clips",
            "--clips",
            self.clips,
            "--limit",
            "stretch=1.8",
            "--heatmap",
            "--out",
            directory,
            code=1,
        )
        self.assertEqual(result["failures"], ["../reach"])
        reach, still = result["clips"]
        self.assertEqual((reach["clip"], reach["samples"]), ("../reach", 3))
        self.assertEqual(reach["failures"], ["stretch"])
        self.assertEqual((still["clip"], still["samples"], still["failures"]), ("..@reach", 2, []))
        self.assertAlmostEqual(reach["heatmap"]["time"], 0.4)
        self.assertEqual(still["heatmap"]["time"], 0)
        self.assertEqual(reach["heatmap"]["counts"]["clip"]["stretch"]["faces_above"], 1)
        self.assertEqual(still["heatmap"]["counts"]["clip"]["stretch"]["faces_above"], 0)
        maps = [Path(report["heatmap"]["path"]).resolve() for report in (reach, still)]
        self.assertCountEqual(maps, directory.resolve().glob("*/deformation.png"))
        self.assertNotEqual(maps[0].read_bytes(), maps[1].read_bytes())

    def test_inline_batch_applies_times_to_each_clip(self):
        self.doc["mesh"]["clips"] = [self.clip, {"name": "still", "duration": 0.5, "tracks": []}]
        self.path.write_text(json.dumps(self.doc))
        result = self.run_screen("--all-clips", "--time", "0.4")
        self.assertEqual(result["failures"], [])
        peaks = {r["clip"]: r["metrics"]["stretch"]["value"] for r in result["clips"]}
        self.assertEqual(peaks, {"reach": 2, "still": 1})
        directory = self.path.parent / "output"
        error = self.run_screen("--all-clips", "--time", "1", "--heatmap", "--out", directory, code=2)
        self.assertIn("still", error)
        self.assertFalse(directory.exists())

    def test_batch_rejects_empty_and_ambiguous_clip_sets(self):
        self.assertIn("No clips", self.run_screen("--all-clips", code=2))
        self.clips.write_text(json.dumps({"clips": [self.clip, self.clip]}))
        error = self.run_screen("--all-clips", "--clips", self.clips, code=2)
        self.assertIn("reach", error)
        self.run_screen("--all-clips", "--rest", code=2)
        self.run_screen("--all-clips", "--clip", "reach", code=2)

    def test_bad_inputs_do_not_silently_pass(self):
        for args in (
            ("--limit", "unknown=1"),
            ("--time", "2"),
            ("--fps", "0"),
            ("--bone", "missing"),
            ("--peak", "stretch"),
            ("--heatmap", "--peak", "bad"),
        ):
            self.run_screen("--clips", self.clips, *args, code=2)

    def test_missing_measurements_do_not_pass_a_requested_gate(self):
        self.doc["mesh"]["faces"] = [[9, [1, 11, 2]]]
        self.path.write_text(json.dumps(self.doc))
        result = self.run_screen("--clips", self.clips, "--limit", "twist_deg=15", code=1)
        self.assertEqual(result["metrics"]["twist_deg"]["measured"], 0)
        self.assertEqual(result["failures"], ["twist_deg"])

    def test_sparse_sampling_copy_keeps_bone_correctives(self):
        mesh = self.doc["mesh"]
        mesh["clips"] = [self.clip]
        for key in self.clip["tracks"][0]["keys"]:
            key["offset"] = [0, 0, 0]
            key["rotation"] = [0, 0, 45]
        mesh["weights"] = [[i, [["base", 1]]] for i, *_ in mesh["vertices"]]
        mesh["correctives"] = [
            {
                "name": "pull",
                "bone": "slide",
                "axis": [0, 0, 1],
                "trigger_deg": 45,
                "falloff_deg": 45,
                "deltas": [[1, -2, 0, 0], [21, 1, 0, 0], [22, 1, 0, 0]],
            }
        ]
        self.path.write_text(json.dumps(self.doc))
        result = self.run_screen("--time", "0", "--bounds", "1", "0", "0", "2", "1", "0")
        self.assertEqual(result["vertices"], 4)
        self.assertAlmostEqual(result["metrics"]["stretch"]["value"], 2)

    def test_rest_needs_no_animation_and_rejects_clip_options(self):
        result = self.run_screen("--rest", "--limit", "stretch=1.01")
        self.assertIsNone(result["clip"])
        self.assertEqual(result["samples"], 1)
        self.assertIsNone(result["metrics"]["stretch"]["time"])
        self.assertAlmostEqual(result["metrics"]["stretch"]["value"], 1)
        for option in ("--time", "--clips", "--fps", "--clip"):
            self.run_screen("--rest", option, "1", code=2)
