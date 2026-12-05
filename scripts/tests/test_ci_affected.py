#!/usr/bin/env python3
"""Unit tests for scripts/ci-affected.py and scripts/ci-unit-tests.sh.

The graph is synthetic so the tests do not move when a real manifest does:
mesh crates sit above the scene program, render and stress form the GPU core.
One extra test reads the real workspace to prove the script runs end to end.
"""

from __future__ import annotations

import importlib.util
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location("ci_affected", ROOT / "scripts" / "ci-affected.py")
ci = importlib.util.module_from_spec(spec)
sys.modules["ci_affected"] = ci
spec.loader.exec_module(ci)

WS = "/ws"
# name: (dir, [path deps])
CRATES = {
    "genos-json": ("crates/json", []),
    "genos-math": ("crates/math", []),
    "genos-meshcheck": ("crates/meshcheck", ["genos-json"]),
    "genos-meshkernel": ("crates/meshkernel", ["genos-json", "genos-meshcheck"]),
    "genos-window": ("crates/window", []),
    "genos-render": ("crates/render", ["genos-math", "genos-window", "genos-json"]),
    "genos-stress": ("examples/stress", ["genos-render"]),
    "genos-scene-program": ("crates/scene-program", ["genos-meshkernel", "genos-render"]),
    "genos-lighting": ("debug/lighting", ["genos-scene-program"]),
    "genos-ui": ("crates/ui", ["genos-render"]),
}


def graph() -> "ci.Graph":
    packages = []
    for name, (directory, deps) in CRATES.items():
        packages.append({
            "name": name,
            "manifest_path": f"{WS}/{directory}/Cargo.toml",
            "dependencies": [{"name": d, "path": f"{WS}/{CRATES[d][0]}"} for d in deps],
        })
    return ci.Graph(WS, packages)


REFS = {
    "examples/stress/scenes/room.rhai": {"genos-lighting"},
    "docs/systems/lighting/ref.png": {"genos-stress"},
}


def run(*paths: str, event: str = "pull_request") -> dict:
    return ci.render(ci.classify(list(paths), graph(), REFS, event))


class Mapping(unittest.TestCase):
    def test_mesh_only_change_skips_lighting_and_gpu_jobs(self):
        out = run("crates/meshkernel/src/lib.rs", "crates/meshcheck/src/a.rs")
        self.assertEqual(out["full"], "false")
        self.assertEqual(
            out["affected_crates"],
            "genos-lighting genos-meshcheck genos-meshkernel genos-scene-program",
        )
        self.assertEqual(out["unit_tests"], "true")
        for job in ("gpu_integrity", "noise_gate", "gate_knockout"):
            self.assertEqual(out[job], "false", job)
        self.assertNotIn("genos-render", out["clippy_packages"].split())
        self.assertNotIn("genos-stress", out["clippy_packages"].split())

    def test_shader_change_runs_gpu_jobs(self):
        out = run("crates/render/shaders/compose.comp")
        for job in ("gpu_integrity", "noise_gate", "gate_knockout", "unit_tests"):
            self.assertEqual(out[job], "true", job)
        self.assertIn("genos-stress", out["affected_crates"].split())
        self.assertNotIn("genos-meshkernel", out["affected_crates"].split())

    def test_shared_leaf_change_runs_dependents(self):
        out = run("crates/json/src/lib.rs")
        self.assertEqual(out["full"], "false")
        self.assertEqual(out["noise_gate"], "true")
        self.assertIn("genos-meshkernel", out["affected_crates"].split())
        self.assertNotIn("genos-window", out["affected_crates"].split())

    def test_window_change_reaches_stress_through_render(self):
        out = run("crates/window/src/lib.rs")
        self.assertEqual(out["gpu_integrity"], "true")

    def test_docs_only_change_runs_no_crate_and_no_heavy_job(self):
        out = run("docs/plans/x.md", "README.md")
        self.assertEqual(out["full"], "false")
        self.assertEqual(out["affected_crates"], "none")
        self.assertEqual(out["clippy_packages"], "none")
        self.assertEqual(out["unit_tests"], "false")
        self.assertEqual(out["noise_gate"], "false")

    def test_a_doc_file_a_crate_reads_still_counts(self):
        out = run("docs/systems/lighting/ref.png")
        self.assertEqual(out["gpu_integrity"], "true")
        self.assertIn("genos-stress", out["affected_crates"].split())

    def test_a_shared_scene_file_affects_its_reader_outside_the_dir(self):
        out = run("examples/stress/scenes/room.rhai")
        self.assertIn("genos-lighting", out["affected_crates"].split())
        self.assertIn("genos-stress", out["affected_crates"].split())

    def test_lint_config_widens_clippy_only(self):
        out = run("lint/lossy-cast-baseline.txt")
        self.assertEqual(out["clippy_packages"], "all")
        self.assertEqual(out["affected_crates"], "none")
        self.assertEqual(out["noise_gate"], "false")

    def test_lint_scripts_run_no_crate(self):
        out = run("scripts/lint-semgrep.py", "scripts/tests/test_ci_affected.py")
        self.assertEqual(out["full"], "false")
        self.assertEqual(out["affected_crates"], "none")


class FailSafe(unittest.TestCase):
    def assert_everything(self, out: dict):
        self.assertEqual(out["full"], "true")
        self.assertEqual(out["affected_crates"], "all")
        self.assertEqual(out["clippy_packages"], "all")
        for job in ("unit_tests", "gpu_integrity", "noise_gate", "gate_knockout"):
            self.assertEqual(out[job], "true", job)

    def test_ci_files_run_everything(self):
        for path in (
            ".github/workflows/lint.yml", ".github/workflows/gate-knockout.yml",
            "scripts/ci-apt.sh", "scripts/ci-affected.py", "scripts/ci-gpu-integrity.sh",
            "scripts/vk-validation-gate.py",
        ):
            with self.subTest(path=path):
                self.assert_everything(run(path))

    def test_lockfile_manifest_toolchain_assets_run_everything(self):
        for path in ("Cargo.lock", "Cargo.toml", "clippy.toml", "deny.toml", "Makefile",
                     "rust-toolchain.toml", "assets/built/sponza/sponza.bin"):
            with self.subTest(path=path):
                self.assert_everything(run(path))

    def test_unknown_path_runs_everything(self):
        self.assert_everything(run("crates/meshkernel/src/lib.rs", "mystery/file.bin"))

    def test_one_full_path_beats_many_cheap_ones(self):
        self.assert_everything(run("docs/a.md", "crates/meshcheck/src/a.rs", "Cargo.lock"))

    def test_pushes_run_everything(self):
        for event in ("push", "workflow_dispatch", "merge_group"):
            with self.subTest(event=event):
                self.assert_everything(run("docs/a.md", event=event))

    def test_empty_diff_runs_everything(self):
        self.assert_everything(run())

    def test_classifier_error_runs_everything(self):
        with tempfile.TemporaryDirectory() as empty:
            proc = subprocess.run(
                [sys.executable, str(ROOT / "scripts" / "ci-affected.py"), "--root", empty, "--files", "-"],
                input="docs/a.md\n", text=True, capture_output=True,
            )
        out = dict(line.split("=", 1) for line in proc.stdout.splitlines())
        self.assertEqual(proc.returncode, 0)
        self.assert_everything(out)

    def test_a_manifest_owner_is_never_missing(self):
        # A file in a crate dir that nothing names still affects that crate.
        out = run("crates/meshcheck/tests/data.bin")
        self.assertIn("genos-meshcheck", out["affected_crates"].split())


class UnitTestPlan(unittest.TestCase):
    def plan(self, affected: str | None) -> list[str]:
        env = {**os.environ, "GE_DRY_RUN": "1"}
        env.pop("GE_AFFECTED_CRATES", None)
        if affected is not None:
            env["GE_AFFECTED_CRATES"] = affected
        out = subprocess.run(
            ["bash", str(ROOT / "scripts" / "ci-unit-tests.sh")],
            env=env, text=True, capture_output=True, check=True,
        ).stdout
        return [line[2:] for line in out.splitlines() if line.startswith("+ ")]

    def test_all_runs_the_original_five_commands(self):
        for affected in (None, "all"):
            lines = self.plan(affected)
            self.assertEqual(len(lines), 5, lines)
            self.assertIn("--workspace --exclude genos-render --exclude genos-stress --exclude genos-debug --exclude genos-restir-ref", lines[0])
            self.assertIn("-p genos-render --test cone_stability --test cone_specular", lines[4])

    def test_mesh_only_runs_no_gpu_test(self):
        lines = self.plan("genos-meshkernel genos-scene-program")
        self.assertEqual(len(lines), 1, lines)
        self.assertIn("-p genos-meshkernel -p genos-scene-program", lines[0])
        self.assertNotIn("render", lines[0])

    def test_render_runs_its_goldens_and_not_stress_tests(self):
        joined = "\n".join(self.plan("genos-render"))
        self.assertIn("--test cone_stability", joined)
        self.assertIn("--test instance_stride", joined)
        self.assertNotIn("noise_gate", joined)

    def test_nothing_affected_runs_nothing(self):
        self.assertEqual(self.plan("none"), [])


class MergeBase(unittest.TestCase):
    def test_changed_files_are_the_branch_only_not_what_base_gained(self):
        def git(*args: str) -> str:
            return subprocess.run(
                ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *args],
                cwd=repo, check=True, capture_output=True, text=True,
            ).stdout.strip()

        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp)
            git("init", "-q", "-b", "main")
            (repo / "a.txt").write_text("a")
            git("add", ".")
            git("commit", "-qm", "root")
            git("checkout", "-qb", "pr")
            (repo / "mine.txt").write_text("m")
            git("add", ".")
            git("commit", "-qm", "pr")
            git("checkout", "-q", "main")
            (repo / "theirs.txt").write_text("t")
            git("add", ".")
            git("commit", "-qm", "base moved")
            files = ci.changed_files("main", "pr", repo)
        self.assertEqual(files, ["mine.txt"])


class RealWorkspace(unittest.TestCase):
    def test_runs_against_this_checkout(self):
        proc = subprocess.run(
            [sys.executable, str(ROOT / "scripts" / "ci-affected.py"), "--files", "-"],
            input="docs/a.md\n", text=True, capture_output=True, check=True,
        )
        out = dict(line.split("=", 1) for line in proc.stdout.splitlines())
        self.assertEqual(out["full"], "false")
        self.assertEqual(out["affected_crates"], "none")


if __name__ == "__main__":
    unittest.main()
