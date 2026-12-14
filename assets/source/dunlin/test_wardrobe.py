"""Exercise the real native document and every valid static option selection."""

import itertools
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

from wardrobe import worn_parts


class WardrobeTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        scratch = tempfile.TemporaryDirectory()
        cls.addClassCleanup(scratch.cleanup)
        subprocess.run(
            [
                "python3",
                Path(__file__).with_name("build.py"),
                "--clay",
                "--out",
                scratch.name,
            ],
            check=True,
            capture_output=True,
        )
        cls.tool = [
            "target/release/examples/mesh_do",
            Path(scratch.name) / "dunlin_clay.gmesh",
            "-",
            "--no-save",
            "--full",
        ]
        cls.slots = json.loads(
            subprocess.check_output(cls.tool, input='{"command":"slots"}', text=True)
        )

    def test_mount_changes_in_native_store(self):
        # Set choices by name. An unrecognised choice passed directly to
        # worn can return an empty result without rejecting the name.
        commands = []
        for name, value in [
            ("helmet", "cap"),
            ("helmet", "none"),
            ("helmet", "covered"),
            ("armour", "none"),
            ("belt", "none"),
            ("gloves", "none"),
            ("boots", "none"),
            ("top", "rolled"),
            ("bottom", "none"),
            ("armour", "woodland"),
            ("belt", "webbing"),
        ]:
            commands.extend(
                [
                    {"command": "set_active", "slot": name, "option": value},
                    {"command": "worn"},
                ]
            )
        output = subprocess.check_output(
            self.tool, input=json.dumps(commands), text=True
        )
        replies = json.loads(output.splitlines()[0])["replies"]
        states = [r["regions"] for r in replies[1::2]]
        for state in states[:2]:
            self.assertGreater(state["dust_goggles"], 0)
        self.assertNotIn("dust_goggles", states[2])
        for region in ("left_pouch", "right_pouch", "water_pack"):
            self.assertGreater(states[3][region], 0)
            self.assertNotIn(region, states[9])
        self.assertGreater(states[4]["utility"], 0)
        self.assertNotIn("utility", states[10])
        for region in ("forearms", "hands", "legs", "socks", "shorts"):
            self.assertNotIn(region, states[8])

    def test_outfit_visibility(self):
        names = [s["name"] for s in self.slots]
        options = [
            [o["name"] for o in s["options"]] + (["none"] if s["optional"] else [])
            for s in self.slots
        ]
        for values in itertools.product(*options):
            wear = dict(zip(names, values, strict=True))
            shown, _ = worn_parts(self.slots, wear)

            def on(name, wear=wear):
                return wear[name] != "none"

            self.assertIn("face", shown)
            for part, visible in {
                "nape": wear["helmet"] == "covered",
                "bill": wear["helmet"] == "cap",
                "goggles": wear["helmet"] == "covered" and wear["eyewear"] == "raised",
                "shades": wear["eyewear"] == "shades",
                "hose": on("armour") and on("back"),
                "snap_l": on("armour") and on("pouch_l"),
                "snap_r": on("armour") and on("pouch_r"),
                "belt_snap": on("belt") and on("belt_bag"),
                "tee": not on("top"),
                "short_sleeves": wear["top"] == "rolled",
                "forearms": wear["top"] != "blouse",
                "breast_pockets": on("top") and not on("armour"),
            }.items():
                self.assertEqual(part in shown, visible, (part, wear))
            for a, b in [
                ("hand_l", "glove_l"),
                ("hand_r", "glove_r"),
                ("shorts", "trousers"),
                ("sock_l", "boot_l"),
                ("sock_r", "boot_r"),
                ("tee", "coat"),
            ]:
                self.assertNotEqual(a in shown, b in shown, (a, b, wear))


if __name__ == "__main__":
    unittest.main()
