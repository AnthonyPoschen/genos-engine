"""Exercise frame timing, overlay pairing and texture readiness without a GPU."""
import argparse
from pathlib import Path
import tempfile
import unittest

from PIL import Image

from clip_video import record


class Viewer:
    def __init__(self):
        self.state = dict(doc="sample", revision=1, renderer="gpu", slots=[])
        self.times = []
        self.loaded = False
        self.probes = 0

    def call(self, name, **args):
        if name == "editor.viewer":
            if "time" in args:
                self.times.append(args["time"])
                self.state.update(time=args["time"] % 1, clip=args["clip"], playing=args["play"])
            self.state["show_bones"] = args["bones"]
            return self.state.copy()
        if name == "render.get_material_stats":
            self.probes += 1
            self.loaded = self.probes > 1
            return dict(textures=2, stream=[
                "texture_stream texture=0 wanted=1 resident=0 shown=0",
                f"texture_stream texture=1 wanted=0 resident=0 shown={0 if self.loaded else 4}",
                "texture_stream_part texture=0 object=5 wanted=1",
            ])
        if name == "screenshot":
            colour = (int(self.state["time"] * 100), 255 * self.state["show_bones"], 255 * self.loaded)
            image = Image.new("RGB", (256, 160), colour)
            image.paste("red", (0, 0, 256, 32))
            return image
        raise AssertionError(name)


class CaptureTest(unittest.TestCase):
    def test_overlay_shares_the_clean_sample_across_a_loop(self):
        args = argparse.Namespace(clip="walk", params={}, view={}, mesh="sample", frames=3,
                                  fps=4, start=0.75, debug=True)
        viewer = Viewer()
        with tempfile.TemporaryDirectory() as tmp:
            report = record(viewer, args, Path(tmp))
            self.assertEqual(viewer.times, [0.75, 1, 1.25])
            self.assertEqual([s["clip_time"] for s in report["samples"]], [0.75, 0, 0.25])
            for i, phase in enumerate([75, 0, 25]):
                for mode, green in [("clean", 0), ("debug", 255)]:
                    with Image.open(Path(tmp) / f"{mode}-{i:04}.png") as frame:
                        self.assertEqual(frame.size, (256, 96))
                        self.assertEqual(frame.getpixel((0, 0)), (phase, green, 255))


if __name__ == "__main__":
    unittest.main()
