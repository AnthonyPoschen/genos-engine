"""RTX 4070 verdict: one fixture for PASS, FAIL, and UNSURE."""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import rtx4070  # noqa: E402

BANDS = (
    "fill knockout: early-to-late mean abs 1.000 codes, error vs path reference "
    "early 0.2000 late 0.1454 bands top 0.35 mid 0.16 bottom 0.18 left 0.27 right 0.19\n"
)
ENERGY = "fill energy: frame 400 sRGB luma all 127.74 mid 107.35\n"
PASSES_HEADER = (
    "frame,candidates_ms,temporal_ms,spatial_ms,prepare_ms,shade_visibility_ms,"
    "cache_hit_shading_ms,cache_round_ms,sh_prep_ms,cache_rays_ms,compose_ms,"
    "filter_ms,direct_ms,compact_ms,lighting_span_ms\n"
)


def gpu_line(lighting: str, fps: str = "105", size: str = "2560x1440") -> str:
    return (
        f"GPU_MS frames=30 size={size} present=mailbox setup=0.300 gbuffer=1.200 "
        f"aa(Fxaa)=0.400 overlay=0.010 copy=0.080 nonlight=1.990 lighting={lighting} "
        f"frame=10.200 hdr=0.100 | fps={fps}\n"
    )


def passes_csv(*samples: str) -> str:
    rows = [PASSES_HEADER]
    for index, sample in enumerate(samples, start=3):
        rows.append(f"{index},0,0,0,0,1,1,1,0,1,1,1,1,0,{sample}\n")
    return "".join(rows)


def write_run(root: Path, *, bands: str = BANDS, energy: str = ENERGY, csv: str | None = None, logs: str = "") -> None:
    root.mkdir(parents=True, exist_ok=True)
    (root / "fill-knockout.log").write_text(bands, encoding="utf-8")
    (root / "energy.log").write_text(energy, encoding="utf-8")
    if csv is not None:
        (root / "passes.csv").write_text(csv, encoding="utf-8")
    if logs:
        (root / "fps.log").write_text(logs, encoding="utf-8")


def clear_env() -> None:
    for name in list(os.environ):
        if name.startswith("GENOS_VERDICT_"):
            os.environ.pop(name)


class Verdict4070Tests(unittest.TestCase):
    def run_case(self, results: Path, reference: Path) -> subprocess.CompletedProcess[str]:
        clear_env()
        out = results.parent / "out"
        return subprocess.run(
            [
                sys.executable,
                str(Path(rtx4070.__file__).resolve()),
                str(results),
                "--reference",
                str(reference),
                "--out",
                str(out),
            ],
            check=False,
            text=True,
            capture_output=True,
        )

    def test_pass_when_every_metric_is_inside_tolerance(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            results = root / "results"
            write_run(reference, csv=passes_csv("8.2000"))
            write_run(
                results,
                energy="fill energy: frame 400 sRGB luma all 128.50 mid 107.35\n",
                csv=passes_csv("8.4000"),
                logs=gpu_line("8.410", fps="104"),
            )
            done = self.run_case(results, reference)
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            self.assertIn("mid_luma", done.stdout)
            self.assertIn("overall_luma", done.stdout)
            self.assertIn("long_run_energy", done.stdout)
            self.assertIn("lighting_ms", done.stdout)
            self.assertTrue(done.stdout.strip().splitlines()[-1].startswith("PASS "))
            saved = (root / "out" / "verdict.txt").read_text(encoding="utf-8")
            self.assertEqual(saved, done.stdout)

    def test_fail_when_long_run_energy_is_the_washed_out_hall(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            results = root / "results"
            write_run(reference, csv=passes_csv("8.2000"))
            write_run(
                results,
                energy="fill energy: frame 400 sRGB luma all 174.91 mid 174.73\n",
                csv=passes_csv("8.2000"),
            )
            done = self.run_case(results, reference)
            self.assertEqual(done.returncode, 1, done.stdout + done.stderr)
            self.assertIn("long_run_energy", done.stdout)
            self.assertTrue(done.stdout.strip().splitlines()[-1].startswith("FAIL "))

    def test_unsure_when_the_lighting_noise_band_crosses_the_fail_line(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            results = root / "results"
            write_run(reference, logs=gpu_line("10.000"))
            # Median 10, two-sample band [8, 12]. Reference pass is 0.50 and fail is 1.00.
            write_run(results, logs=gpu_line("8.000") + gpu_line("12.000"))
            done = self.run_case(results, reference)
            self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
            self.assertIn("lighting_ms", done.stdout)
            self.assertTrue(done.stdout.strip().splitlines()[-1].startswith("UNSURE "))

    def test_unsure_when_a_metric_file_is_missing(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            results = root / "results"
            write_run(reference, csv=passes_csv("8.2000"))
            write_run(results, csv=passes_csv("8.2000"))
            (results / "energy.log").unlink()
            done = self.run_case(results, reference)
            self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
            self.assertIn("long_run_energy", done.stdout)
            self.assertIn("missing", done.stdout)
            self.assertTrue(done.stdout.strip().splitlines()[-1].startswith("UNSURE "))

    def test_default_pin_is_commit_52875490_and_lighting_is_unsure(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            results = root / "results"
            write_run(results, csv=passes_csv("8.2100"), logs=gpu_line("8.210"))
            clear_env()
            done = subprocess.run(
                [
                    sys.executable,
                    str(Path(rtx4070.__file__).resolve()),
                    str(results),
                    "--out",
                    str(root / "out"),
                ],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
            self.assertIn(rtx4070.PINNED_SHA, done.stdout)
            self.assertIn("lighting_ms", done.stdout)
            self.assertIn("missing", done.stdout)
            pin = rtx4070.parse_tree(rtx4070.repo_root() / "scripts" / "verdict" / "refs" / "52875490")
            self.assertAlmostEqual(pin.mid_luma.median() or 0.0, 0.16)
            self.assertAlmostEqual(pin.overall_luma.median() or 0.0, 0.23)
            self.assertAlmostEqual(pin.long_run_energy.median() or 0.0, 127.74)
            self.assertIsNone(pin.lighting_ms.median())

    def test_picture_size_disagrees_when_the_csv_matches(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            results = root / "results"
            write_run(
                reference,
                csv=passes_csv("8.2000"),
                logs=gpu_line("8.200", size="2560x1440"),
            )
            write_run(
                results,
                csv=passes_csv("8.2000"),
                logs=gpu_line("8.200", size="320x180"),
            )
            done = self.run_case(results, reference)
            self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
            self.assertIn("picture size differs", done.stdout)
            self.assertTrue(done.stdout.strip().splitlines()[-1].startswith("UNSURE "))

    def test_profile_passes_wins_and_a_far_gpu_ms_line_is_unsure(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            results = root / "results"
            write_run(reference, csv=passes_csv("8.0000"))
            write_run(results, csv=passes_csv("8.0000"), logs=gpu_line("12.000"))
            done = self.run_case(results, reference)
            self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
            self.assertIn("disagree", done.stdout)

    def test_lighting_ms_total_is_not_the_span(self) -> None:
        text = (
            "LIGHTING_MS frames=30 compact=1.000 place=1.000 trace=1.000 light=1.000 "
            "gather=1.000 filter=1.000 cache=1.000 compose=1.000 atrous=1.000 total=9.000 "
            "async_rounds=0 async_ms=0.000 async_compact=0.000 async_trace=0.000 "
            "async_light=0.000 async_cache=0.000 cache_rays=1.000 light_px=1.000 "
            "light_hit=1.000 prefill=0.000\n"
        )
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "fps.log").write_text(text, encoding="utf-8")
            capture = rtx4070.parse_tree(root)
            self.assertIsNone(capture.lighting_ms.median())
            self.assertEqual(capture.fps.values, [])

    def test_shell_wrapper_matches_the_python_exit(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            results = root / "results"
            write_run(reference, csv=passes_csv("8.2000"))
            write_run(results, csv=passes_csv("8.2000"))
            script = rtx4070.repo_root() / "scripts" / "verdict-4070.sh"
            clear_env()
            done = subprocess.run(
                [str(script), str(results), "--reference", str(reference), "--out", str(root / "out")],
                check=False,
                text=True,
                capture_output=True,
            )
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
            self.assertTrue(done.stdout.strip().splitlines()[-1].startswith("PASS "))

    def test_flag_wins_over_the_reference_mirror(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            reference = root / "reference"
            other = root / "other"
            results = root / "results"
            write_run(reference, csv=passes_csv("8.2000"))
            write_run(other, energy="fill energy: frame 400 sRGB luma all 174.91 mid 174.73\n", csv=passes_csv("8.2000"))
            write_run(results, csv=passes_csv("8.2000"))
            clear_env()
            os.environ["GENOS_VERDICT_4070_REFERENCE"] = str(other)
            try:
                done = subprocess.run(
                    [
                        sys.executable,
                        str(Path(rtx4070.__file__).resolve()),
                        str(results),
                        "--reference",
                        str(reference),
                        "--out",
                        str(root / "out"),
                    ],
                    check=False,
                    text=True,
                    capture_output=True,
                )
            finally:
                os.environ.pop("GENOS_VERDICT_4070_REFERENCE", None)
            self.assertEqual(done.returncode, 0, done.stdout + done.stderr)


if __name__ == "__main__":
    unittest.main()
