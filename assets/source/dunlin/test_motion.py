"""Check Dunlin's actual installed skin after native clip sampling."""

import itertools
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

import numpy as np
import trimesh

CHARACTER = Path("assets/characters/dunlin/dunlin.gmesh")


def native(**request):
    return json.loads(
        subprocess.check_output(
            [
                "target/release/examples/mesh_do",
                CHARACTER,
                json.dumps(request),
                "--no-save",
                "--full",
            ],
            text=True,
        )
    )


def pad_distance(points, a, b):
    """Smallest signed vertex-to-triangle distance in both directions, in mm."""

    def gap(source, target):
        samples = points[np.unique(source)]
        triangles = points[target]
        normals, _ = trimesh.triangles.normals(triangles)
        query = np.repeat(samples, len(target), axis=0)
        nearest = trimesh.triangles.closest_point(
            np.tile(triangles, (len(samples), 1, 1)), query
        )
        delta = (query - nearest).reshape(len(samples), len(target), 3)
        distance = np.linalg.norm(delta, axis=2)
        i = np.arange(len(samples))
        k = distance.argmin(1)
        # Near contact, take the deepest sample as well as the closest.
        # This local sign cannot diagnose a pad buried inside the palm.
        signed = np.sign((normals[k] * delta[i, k]).sum(1)) * distance[i, k]
        return min(
            signed[distance[i, k].argmin()],
            signed[distance[i, k] < 3].min(initial=np.inf),
        )

    return min(gap(a, b), gap(b, a))


def web_profile(points, faces):
    """Read the outline and the cross section at the knuckles, in mm."""
    hand = trimesh.Trimesh(points, faces, process=False)

    # In the bind pose fingers point down and the back faces out.
    def section(z):
        return trimesh.intersections.mesh_plane(hand, [0, 0, 1], [0, 0, z])

    def peak(z, y):
        seg = section(z)
        a, b = seg[(seg[:, 0, 1] > y) != (seg[:, 1, 1] > y)].transpose(1, 0, 2)
        x = a[:, 0] + (b[:, 0] - a[:, 0]) * (y - a[:, 1]) / (b[:, 1] - a[:, 1])
        return np.max(abs(x))

    # Fixed landmarks, independent of the finger loops and skin weights.
    heads = [(117, 830), (95, 828), (73, 831), (52, 836)]
    for (z1, y1), (z2, y2) in itertools.pairwise(heads):
        z, y = (z1 + z2) / 2, (y1 + y2) / 2
        end = max(section(t)[:, :, 1].min() for t in np.arange(z - 3, z + 3, 0.25))
        rise = (peak(z1, y1) + peak(z2, y2)) / 2 - peak(z, y)
        yield y - end, rise


class MotionTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as folder:
            dest = Path(folder) / "dunlin.json"
            native(command="save", path=str(dest))
            mesh = json.loads(dest.read_text())["mesh"]
        cls.parts = {p["name"]: np.array(p["vertices"], int) for p in mesh["parts"]}
        cls.faces = np.array([f for i, f in mesh["faces"]])
        cls.weights = dict(mesh["weights"])
        cls.rest = np.array([[0, 0, 0]] + [v[1:] for v in mesh["vertices"]]) * 1000
        cls.clips = mesh["clips"]

    def frame(self, clip, time):
        frame = native(command="sample_clip", name=clip, time=time)
        posed = np.zeros_like(self.rest)
        posed[[v["id"] for v in frame["vertices"]]] = (
            np.array([v["position"] for v in frame["vertices"]]) * 1000
        )
        return posed

    def surface(self, ids):
        return self.faces[np.isin(self.faces, ids).all(1)]

    def test_skull_and_layers(self):
        self.assertEqual(set(self.weights), set(range(1, len(self.rest))))
        self.assertTrue(
            all(
                1 <= len(w) <= 4 and abs(sum(x for _, x in w) - 1) < 1e-6
                for w in self.weights.values()
            )
        )
        for name in ("ear_l", "ear_r", "eye_l", "eye_r", "cover", "shades"):
            self.assertTrue(
                all(self.weights[i] == [["head", 1]] for i in self.parts[name]), name
            )
        for clip in self.clips:
            for track in clip["tracks"]:
                keys = track["keys"]
                for field in ("rotation", "offset"):
                    np.testing.assert_allclose(
                        keys[0].get(field, 0),
                        keys[-1].get(field, 0),
                        atol=1e-5,
                        err_msg=clip["name"],
                    )

    def test_finger_roots(self):
        for name in ("hand_l", "hand_r", "glove_l", "glove_r"):
            faces = self.surface(self.parts[name])
            for gap, (reach, relief) in enumerate(web_profile(self.rest, faces)):
                with self.subTest(part=name, web=gap):
                    self.assertTrue(9 < reach < 16, reach)
                    self.assertTrue(2.5 < relief < 5, relief)

    def test_webs_and_pads(self):
        opened = self.frame("precision", 1.16)
        closed = self.frame("precision", 2)
        self.check_turns(self.parts["sleeve_r"], [opened, closed])
        for name in ("hand_r", "glove_r"):
            with self.subTest(part=name):
                ids = self.parts[name]

                def tip(bone, ids=ids):
                    return self.surface(
                        [i for i in ids if [bone, 1] in self.weights[i]]
                    )

                index = tip("index_3_r")
                thumb = tip("thumb_3_r")
                self.assertGreater(pad_distance(opened, index, thumb), 24)
                self.assertLess(abs(pad_distance(closed, index, thumb)), 0.95)

                # Compare the widths in each tip's own frame. A thumb
                # reskinned from an index finger should fail this.
                def breadth(faces):
                    box = trimesh.points.PointCloud(
                        self.rest[np.unique(faces)]
                    ).bounding_box_oriented
                    return np.sort(box.primitive.extents)[1]

                self.assertGreater(breadth(thumb), 1.19 * breadth(index))
                self.check_turns(self.through_wrist(name), [self.rest, opened, closed])

    def through_wrist(self, name):
        # The forearms slot holds both arms. Include only the matching
        # side so an unwelded wrist fails the connected component check.
        if name.startswith("glove"):
            return self.parts[name]
        arms = self.parts["forearms"]
        same_side = (self.rest[arms, 0] > 0) == name.endswith("_l")
        return np.union1d(self.parts[name], arms[same_side])

    def check_turns(self, ids, frames):
        used, local = np.unique(self.surface(ids), return_inverse=True)
        for frame in frames:
            skin = trimesh.Trimesh(frame[used], local.reshape(-1, 3), process=False)
            self.assertEqual(skin.body_count, 1)
            self.assertLess(np.rad2deg(skin.face_adjacency_angles).max(), 100)

    def test_count_extends_one_finger_at_a_time(self):
        digits = ["index", "middle", "ring", "pinky"]
        frames = [self.frame("count", t) for t in (1.2, 1.75, 2.25, 2.8, 3.56)]
        self.check_turns(self.parts["sleeve_l"], frames)
        for name in ("hand_l", "glove_l"):
            ids = self.parts[name]
            self.check_turns(self.through_wrist(name), frames)
            # Four fingers remain up while the thumb fans out for five.
            spans = []
            for frame in frames[-2:]:
                tips = [
                    frame[[i for i in ids if [d + "_3_l", 1] in self.weights[i]]].mean(
                        0
                    )
                    for d in ("thumb", "index")
                ]
                spans.append(np.linalg.norm(tips[0] - tips[1]))
            self.assertGreater(spans[1] - spans[0], 25)
            for k, frame in enumerate(frames):
                extended = []
                for digit in digits:
                    tip = [i for i in ids if [digit + "_3_l", 1] in self.weights[i]]
                    base = [i for i in ids if [digit + "_1_l", 1] in self.weights[i]]
                    if frame[tip, 1].max() - frame[base, 1].mean() > 34:
                        extended.append(digit)
                self.assertEqual(extended, digits[: k + 1], (name, k))

    def test_walk_supports_weight_and_rolls_off_the_ball(self):
        for side, offset in (("l", 0), ("r", 0.5)):
            ids = self.parts["boot_" + side]
            # A fixed point on the ball should stay put in world space
            # from foot-flat to heel rise when the root advances.
            ball = ids[(self.rest[ids, 1] < 0.1) & (self.rest[ids, 2] > 100)]
            anchors = []
            for p in (0.13, 0.26, 0.37, 0.49, 0.56, 0.76):
                frame = self.frame("walk_f", ((p + offset) % 1) * 1.08)
                floor = frame[ids, 1].min()
                if p < 0.6:
                    self.assertLess(abs(floor), 1.25, (side, p))
                    anchors.append(frame[ball, 2].mean() + 1280 * p)
                else:
                    self.assertGreater(floor, 35)
            self.assertLess(np.ptp(anchors), 1.25)


if __name__ == "__main__":
    unittest.main()
