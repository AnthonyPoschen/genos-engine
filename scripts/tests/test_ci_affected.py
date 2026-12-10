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


# Targets built from a file outside the package's own directory.
FOREIGN_TARGETS = {
    "genos-math": ["crates/window/tests/shared_math.rs"],
}


def graph() -> "ci.Graph":
    packages = []
    for name, (directory, deps) in CRATES.items():
        targets = [{"src_path": f"{WS}/{directory}/src/lib.rs"}]
        targets += [{"src_path": f"{WS}/{directory}/../../{t}"} for t in FOREIGN_TARGETS.get(name, [])]
        packages.append({
            "name": name,
            "manifest_path": f"{WS}/{directory}/Cargo.toml",
            "dependencies": [{"name": d, "path": f"{WS}/{CRATES[d][0]}"} for d in deps],
            "targets": targets,
        })
    return ci.Graph(WS, packages)


REFS = {
    "examples/stress/scenes/room.rhai": {"genos-lighting"},
    "docs/systems/lighting/ref.png": {"genos-stress"},
    "assets/test/meshes": {"genos-meshkernel"},
}


def run(*paths: str, event: str = "pull_request", lfs: frozenset[str] = frozenset()) -> dict:
    return ci.render(ci.classify(list(paths), graph(), REFS, event, set(lfs)))


HEAVY = ("unit_tests", "gpu_integrity", "noise_gate", "gate_knockout", "window")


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

    def test_a_test_file_another_crate_builds_affects_that_crate(self):
        out = run("crates/window/tests/shared_math.rs")
        crates = out["affected_crates"].split()
        self.assertIn("genos-math", crates)
        self.assertIn("genos-window", crates)

    def test_lint_config_widens_clippy_only(self):
        out = run("lint/lossy-cast-baseline.txt")
        self.assertEqual(out["clippy_packages"], "all")
        self.assertEqual(out["affected_crates"], "none")
        self.assertEqual(out["noise_gate"], "false")

    def test_lint_scripts_run_no_crate(self):
        out = run("scripts/lint-semgrep.py", "scripts/tests/test_ci_affected.py")
        self.assertEqual(out["full"], "false")
        self.assertEqual(out["affected_crates"], "none")


class Art(unittest.TestCase):
    """CI checks out without LFS, so an LFS file is a pointer to every job."""

    def test_an_art_and_docs_diff_needs_lint_only(self):
        art = frozenset({"assets/meshes/soldier/soldier.gmesh", "assets/meshes/soldier/albedo.png"})
        out = run(*sorted(art), "asset-registry.jsonl", "docs/systems/soldier.md",
                  "skills/humanoid/SKILL.md", "tools/character/fit.py", "genos-debug/soldier/x.png",
                  "assets/source/soldier/credits.md", lfs=art)
        self.assertEqual(out["full"], "false")
        self.assertEqual(out["affected_crates"], "none")
        self.assertEqual(out["clippy_packages"], "none")
        for job in HEAVY:
            self.assertEqual(out[job], "false", job)

    def test_an_lfs_file_a_crate_names_still_runs_that_crate(self):
        mesh = "assets/test/meshes/test_rifle.json"
        out = run(mesh, lfs=frozenset({mesh}))
        self.assertIn("genos-meshkernel", out["affected_crates"].split())
        self.assertEqual(out["unit_tests"], "true")

    def test_a_text_asset_outside_lfs_runs_everything(self):
        # A recipe or clip set is real text in CI; a test can read it.
        out = run("assets/materials/new.recipe", lfs=frozenset({"assets/meshes/a.gmesh"}))
        self.assertEqual(out["full"], "true")

    def test_lfs_outside_assets_is_not_art(self):
        out = run("mystery/big.bin", lfs=frozenset({"mystery/big.bin"}))
        self.assertEqual(out["full"], "true")


class Window(unittest.TestCase):
    def test_window_or_input_runs_the_window_workflows(self):
        self.assertEqual(run("crates/window/src/lib.rs")["window"], "true")

    def test_a_render_change_skips_the_window_workflows(self):
        self.assertEqual(run("crates/render/src/lib.rs")["window"], "false")


class FailSafe(unittest.TestCase):
    def assert_everything(self, out: dict):
        self.assertEqual(out["full"], "true")
        self.assertEqual(out["affected_crates"], "all")
        self.assertEqual(out["clippy_packages"], "all")
        for job in HEAVY:
            self.assertEqual(out[job], "true", job)

    def test_ci_files_run_everything(self):
        for path in (
            ".github/workflows/lint.yml", ".github/workflows/gate-knockout.yml",
            "scripts/ci-apt.sh", "scripts/ci-affected.py", "scripts/ci-gpu-integrity.sh",
            "scripts/vk-validation-gate.py", ".config/nextest.toml",
        ):
            with self.subTest(path=path):
                self.assert_everything(run(path))

    def test_lockfile_manifest_toolchain_assets_run_everything(self):
        for path in ("Cargo.lock", "Cargo.toml", "clippy.toml", "deny.toml", "Makefile",
                     "rust-toolchain.toml", ".gitattributes"):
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
    def plan(self, affected: str | None, shard: str | None = None) -> list[str]:
        env = {**os.environ, "GE_DRY_RUN": "1"}
        env.pop("GE_AFFECTED_CRATES", None)
        env.pop("GE_SHARD", None)
        if affected is not None:
            env["GE_AFFECTED_CRATES"] = affected
        if shard is not None:
            env["GE_SHARD"] = shard
        out = subprocess.run(
            ["bash", str(ROOT / "scripts" / "ci-unit-tests.sh")],
            env=env, text=True, capture_output=True, check=True,
        ).stdout
        return [line[2:] for line in out.splitlines() if line.startswith("+ ")]

    def test_all_runs_the_workspace_restir_cone_and_doctests(self):
        for affected in (None, "all"):
            lines = self.plan(affected)
            self.assertEqual(len(lines), 4, lines)
            self.assertIn("--partition hash:1/1", lines[0])
            self.assertIn("--workspace -E", lines[0])
            self.assertIn("--cargo-profile release -p genos-restir-ref", lines[1])
            self.assertIn("binary(=cone_stability)", lines[2])
            self.assertIn("cargo test --locked --doc --workspace --exclude genos-render", lines[3])

    def test_every_shard_runs_the_same_suite_with_its_own_partition(self):
        for index in (1, 2, 3):
            lines = self.plan("all", f"{index}/3")
            nextest = [line for line in lines if line.startswith("cargo nextest")]
            self.assertEqual(len(nextest), 3, lines)
            for line in nextest:
                self.assertIn(f"--partition hash:{index}/3", line)
            doctests = [line for line in lines if "--doc" in line]
            self.assertEqual(len(doctests), 1 if index == 1 else 0, lines)

    def test_a_bad_shard_is_refused(self):
        for shard in ("4/3", "0/3", "1", "a/b"):
            with self.subTest(shard=shard):
                env = {**os.environ, "GE_DRY_RUN": "1", "GE_SHARD": shard}
                proc = subprocess.run(
                    ["bash", str(ROOT / "scripts" / "ci-unit-tests.sh")],
                    env=env, text=True, capture_output=True,
                )
                self.assertEqual(proc.returncode, 2, proc.stdout)

    def test_mesh_only_runs_no_gpu_test(self):
        lines = self.plan("genos-meshkernel genos-scene-program")
        self.assertEqual(len(lines), 2, lines)
        self.assertIn("-p genos-meshkernel -p genos-scene-program -E", lines[0])
        self.assertIn("cargo test --locked --doc -p genos-meshkernel -p genos-scene-program", lines[1])
        self.assertNotIn("-p genos-render", "\n".join(lines))

    def test_render_runs_its_goldens_and_not_stress_tests(self):
        joined = "\n".join(self.plan("genos-render"))
        self.assertIn("binary(=cone_stability)", joined)
        self.assertIn("binary(=instance_stride)", joined)
        self.assertNotIn("--doc", joined)

    def test_noise_gate_and_the_debug_fog_copies_are_not_run_here(self):
        # noise-gate is its own required job; genos-fog-ref builds the fog tests.
        joined = "\n".join(self.plan("all"))
        self.assertNotIn("noise_gate", joined)
        self.assertNotIn("fog_", joined)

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
    def test_git_decides_which_assets_are_lfs(self):
        lfs = ci.lfs_paths(
            ["assets/meshes/x/body.gmesh", "assets/meshes/x/albedo.png", "assets/materials/x.recipe",
             "assets/test/anims/x.clips"], ROOT,
        )
        self.assertEqual(lfs, {"assets/meshes/x/body.gmesh", "assets/meshes/x/albedo.png"})

    def test_an_unnamed_lfs_mesh_is_lint_only_end_to_end(self):
        proc = subprocess.run(
            [sys.executable, str(ROOT / "scripts" / "ci-affected.py"), "--files", "-"],
            input="assets/ci-affected-probe/body.gmesh\nskills/humanoid/SKILL.md\n",
            text=True, capture_output=True, check=True,
        )
        out = dict(line.split("=", 1) for line in proc.stdout.splitlines())
        self.assertEqual(out["full"], "false", out)
        self.assertEqual(out["affected_crates"], "none")
        self.assertEqual(out["noise_gate"], "false")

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
