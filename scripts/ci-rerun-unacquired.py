#!/usr/bin/env python3
"""Run a workflow run again when a job never got a hosted runner.

GitHub cancels a job that no hosted runner takes in about 15 minutes. The job
has no runner name, no steps and no log, and the check run has the annotation
"The job was not acquired by Runner of type hosted even after multiple
attempts". The macOS arm64 runners do this when they are short of capacity
(issue #595). The test did not run, so the result is not about the code.

This script reads the jobs of one run attempt. When at least one job was not
acquired and no job failed on a runner, it asks GitHub to run the failed and
cancelled jobs again ("Re-run failed jobs"). A real failure is never run
again. After --max-attempts attempts the run stays red.

Prints one line: `rerun`, `skip: <reason>`, or `dry-run: rerun`. Needs `gh`
with a token that has `actions: write` (GH_TOKEN in a workflow).
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys


def gh_api(path: str, method: str = "GET") -> object:
    out = subprocess.run(
        ["gh", "api", "--method", method, path],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return json.loads(out) if out.strip() else None


def not_acquired(job: dict) -> bool:
    return (
        job.get("conclusion") == "cancelled"
        and not job.get("runner_name")
        and not job.get("steps")
    )


def decide(jobs: list[dict], attempt: int, max_attempts: int) -> str:
    if attempt >= max_attempts:
        return f"skip: attempt {attempt} reached --max-attempts {max_attempts}"
    stranded = [job["name"] for job in jobs if not_acquired(job)]
    if not stranded:
        return "skip: every job got a runner"
    ran_and_failed = [
        job["name"]
        for job in jobs
        if job.get("conclusion") in ("failure", "timed_out") and not not_acquired(job)
    ]
    if ran_and_failed:
        return "skip: a job failed on a runner: " + ", ".join(ran_and_failed)
    return "rerun: not acquired: " + ", ".join(stranded)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--repo", required=True, help="owner/name")
    parser.add_argument("--run-id", required=True, type=int, help="workflow run id")
    parser.add_argument(
        "--attempt", required=True, type=int, help="the run attempt that completed"
    )
    parser.add_argument(
        "--max-attempts",
        type=int,
        default=3,
        help="do not start an attempt after this one (default 3)",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="print the decision and do not start a new attempt",
    )
    args = parser.parse_args()

    base = f"repos/{args.repo}/actions/runs/{args.run_id}"
    jobs = gh_api(f"{base}/attempts/{args.attempt}/jobs?per_page=100")["jobs"]
    decision = decide(jobs, args.attempt, args.max_attempts)
    if not decision.startswith("rerun"):
        print(decision)
        return 0
    if args.dry_run:
        print("dry-run: " + decision)
        return 0
    gh_api(f"{base}/rerun-failed-jobs", method="POST")
    print(decision)
    return 0


if __name__ == "__main__":
    sys.exit(main())
