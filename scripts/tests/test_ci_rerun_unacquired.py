#!/usr/bin/env python3
"""Unit tests for the decision in scripts/ci-rerun-unacquired.py.

The job records copy the fields GitHub returned for window-macos runs
48799650272 (smoke not acquired) and 48612357038 attempt 2 (smoke ran).
"""

from __future__ import annotations

import importlib.util
import sys
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
spec = importlib.util.spec_from_file_location(
    "ci_rerun_unacquired", ROOT / "scripts" / "ci-rerun-unacquired.py"
)
rerun = importlib.util.module_from_spec(spec)
sys.modules["ci_rerun_unacquired"] = rerun
spec.loader.exec_module(rerun)

CHANGES = {"name": "changes", "conclusion": "success", "runner_name": "GitHub Actions 1", "steps": [{}] * 5}
STRANDED = {"name": "smoke", "conclusion": "cancelled", "runner_name": "", "steps": []}
RAN_OK = {"name": "smoke", "conclusion": "success", "runner_name": "GitHub Actions 2", "steps": [{}] * 6}
RAN_FAILED = {"name": "smoke", "conclusion": "failure", "runner_name": "GitHub Actions 2", "steps": [{}] * 6}
TIMED_OUT = {"name": "smoke", "conclusion": "timed_out", "runner_name": "GitHub Actions 2", "steps": [{}] * 4}


class Decide(unittest.TestCase):
    def test_a_job_with_no_runner_runs_again(self) -> None:
        self.assertEqual(rerun.decide([CHANGES, STRANDED], 1, 4), "rerun: not acquired: smoke")

    def test_the_last_attempt_stays_red(self) -> None:
        self.assertEqual(
            rerun.decide([CHANGES, STRANDED], 4, 4), "skip: attempt 4 reached --max-attempts 4"
        )

    def test_a_test_failure_does_not_run_again(self) -> None:
        self.assertEqual(
            rerun.decide([CHANGES, RAN_FAILED], 1, 4), "skip: every job got a runner"
        )

    def test_a_timeout_on_a_runner_does_not_run_again(self) -> None:
        self.assertEqual(
            rerun.decide([STRANDED, TIMED_OUT], 1, 4), "skip: a job failed on a runner: smoke"
        )

    def test_a_green_attempt_does_not_run_again(self) -> None:
        self.assertEqual(rerun.decide([CHANGES, RAN_OK], 2, 4), "skip: every job got a runner")


if __name__ == "__main__":
    unittest.main()
