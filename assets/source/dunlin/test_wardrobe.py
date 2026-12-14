"""Exercise the real native document and every valid static option selection."""

import itertools
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

import numpy as np
import trimesh
from PIL import Image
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

    def test_lobes_share_skin_with_the_cheeks(self):
        # Read the native IDs. Merging coincident positions here would
        # hide a split in the normals where the two projections meet.
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / Path(self.tool[1]).with_suffix(".json").name
            command = {"command": "save", "path": str(path)}
            subprocess.check_output(self.tool, input=json.dumps(command), text=True)
            mesh = json.loads(path.read_text())["mesh"]
        parts = {p["name"]: set(p["vertices"]) for p in mesh["parts"]}
        ids = parts["face"] | parts["ear_l"] | parts["ear_r"]
        points = {i: xyz for i, *xyz in mesh["vertices"] if i in ids}
        faces = [face for _, face in mesh["faces"] if face[0] in ids]
        used, local = np.unique(faces, return_inverse=True)
        surface = trimesh.Trimesh(
            np.array([points[i] for i in used]) * 1000,
            local.reshape(-1, 3),
            process=False,
        )
        self.assertEqual(surface.body_count, 1)
        self.assertTrue(surface.is_volume)
        self.assertEqual(surface.euler_number, 2)
        edges = surface.face_adjacency_edges
        _, y, z = surface.vertices[edges].mean(axis=1).T
        turn = np.degrees(surface.face_adjacency_angles)
        for part in ("ear_l", "ear_r"):
            with self.subTest(part=part):
                join = list(parts[part] & parts["face"])
                seam = np.isin(used[edges], join).all(axis=1)
                lobe = seam & (y < 1646) & (z > 21)
                self.assertGreaterEqual(lobe.sum(), 4)
                self.assertLess(turn[lobe].max(), 15)
                self.assertLess(turn[seam].max(), 65)

    def test_unarmoured_shoulder_outline(self):
        # In this orthographic view each pixel spans one millimetre.
        # Start beyond the ears and follow the top edge to the deltoid.
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "shoulders.png"
            for yaw, top in itertools.product([0, 180], ["none", "blouse", "rolled"]):
                command = {
                    "command": "render_view",
                    "size": 640,
                    "center": [0, 1.45, 0],
                    "extent": 0.32,
                    "yaw": yaw,
                    "pitch": 0,
                    "worn": True,
                    "hide_slots": ["helmet", "eyewear", "armour"],
                    "png": str(path),
                }
                instructions = [
                    {"command": "set_active", "slot": "top", "option": top},
                    command,
                ]
                subprocess.run(
                    self.tool,
                    input=json.dumps(instructions),
                    text=True,
                    check=True,
                    capture_output=True,
                )
                with Image.open(path) as image:
                    pixels = np.asarray(image)
                mask = (pixels != pixels[0, 0]).any(axis=2)
                for side in (-1, 1):
                    with self.subTest(yaw=yaw, top=top, side=side):
                        columns = mask[:, 320 + side * np.arange(95, 211)]
                        self.assertTrue(columns.any(axis=0).all())
                        line = columns.argmax(axis=0)
                        self.assertIn(line[-1] - line[0], range(25, 56))
                        self.assertLessEqual(max(np.maximum.accumulate(line) - line), 2)

    def test_pads_follow_each_top(self):
        # A pad fitted only to the blouse hovered when the top was off.
        commands = [
            {
                "command": "contact_check",
                "parts": ["shoulder"],
                "under": ["tee" if option == "none" else "coat"],
                "wear": {"top": option},
            }
            for option in ["blouse", "none", "rolled"]
        ]
        output = subprocess.check_output(
            self.tool, input=json.dumps(commands), text=True
        )
        replies = json.loads(output.splitlines()[0])["replies"]
        for command, reply in zip(commands, replies, strict=True):
            with self.subTest(top=command["wear"]["top"]):
                (pad,) = reply["parts"]
                self.assertGreater(pad["judged"], 0)
                self.assertEqual(pad["inside"], 0)
                self.assertLessEqual(pad["max_gap"], 0.002)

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
