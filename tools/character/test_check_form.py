"""Exercise the form gate on temporary native meshes with the real document tool."""

import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOL = Path("target/release/examples/mesh_do")
CHECK = Path(__file__).with_name("check_form.py")


class FormGate(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "figure.gmesh"
        self.sphere = {"kind": "uv_sphere", "radius": 0.2, "segments": 32, "rings": 16}
        self.edit(
            [{"command": "add_primitive", "part": "body", "primitive": self.sphere}]
        )

    def edit(self, commands):
        subprocess.run(
            [TOOL, self.path, json.dumps(commands)],
            check=True,
            stdout=subprocess.DEVNULL,
        )

    def gate(self, *options):
        return subprocess.run(
            [sys.executable, CHECK, self.path, "--surface", "body", *options],
            text=True,
            capture_output=True,
            check=False,
        )

    def test_disconnected_child_fails_even_when_the_query_succeeds(self):
        self.edit(
            [
                {"command": "select_duplicate"},
                {"command": "select_separate", "name": "shell", "parent": "body"},
                {"command": "select_shrink_fatten", "distance": 0.01},
            ]
        )
        result = self.gate()
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("islands 2", result.stdout)
        self.assertEqual(self.gate("--separate", "shell").returncode, 0)

    def test_five_millimeter_gap_exceeds_a_two_millimeter_limit(self):
        self.edit(
            [
                {
                    "command": "add_primitive",
                    "part": "outer",
                    "primitive": {**self.sphere, "radius": 0.205},
                }
            ]
        )
        options = ("--contact", "outer:body", "--max-gap-mm")
        self.assertEqual(self.gate(*options, "6").returncode, 0)
        self.assertEqual(self.gate(*options, "2").returncode, 1)

    def test_zero_samples_do_not_establish_contact(self):
        self.edit(
            [
                {
                    "command": "add_primitive",
                    "part": "outer",
                    "primitive": self.sphere,
                    "at": [2, 0, 0],
                }
            ]
        )
        result = self.gate("--contact", "outer:body", "--max-gap-mm", "2")
        self.assertEqual(result.returncode, 1, result)
        self.assertIn("judged 0", result.stdout)

    def test_no_references_is_not_a_matched_pair(self):
        self.assertEqual(self.gate().returncode, 0)
        self.assertEqual(self.gate("--references").returncode, 1)


if __name__ == "__main__":
    unittest.main()
