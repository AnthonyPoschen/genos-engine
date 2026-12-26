#!/usr/bin/env python3
"""Every job in lint.yml must be a need of ci-summary, and ci-summary must check its result.

gate-knockout lived in its own workflow, so ci-summary could not need it, and
#630-#633 merged while it was red on master. This check fails when a job in
lint.yml is missing from ci-summary's `needs`, or is needed but its result is
never read by the summary step.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
WORKFLOW = ROOT / ".github/workflows/lint.yml"


def jobs(text):
    body = text[text.index("\njobs:\n") + len("\njobs:\n"):]
    found = {}
    current = None
    for line in body.splitlines():
        m = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if m:
            current = m.group(1)
            found[current] = []
        elif current is not None:
            found[current].append(line)
    return {k: "\n".join(v) for k, v in found.items()}


def check(text):
    found = jobs(text)
    errors = []
    if "ci-summary" not in found:
        return ["lint.yml has no ci-summary job"]
    summary = found["ci-summary"]
    m = re.search(r"^\s*needs:\s*\[([^\]]*)\]", summary, re.M)
    needs = {n.strip() for n in m.group(1).split(",") if n.strip()} if m else set()
    for job in found:
        if job == "ci-summary":
            continue
        if job not in needs:
            errors.append(f"job {job} is not in ci-summary's needs: add it and check needs.{job}.result")
        elif f"needs.{job}.result" not in summary:
            errors.append(f"ci-summary needs {job} but never reads needs.{job}.result")
    for need in needs - set(found):
        errors.append(f"ci-summary needs {need}, which is not a job in lint.yml")
    return errors


def self_test():
    text = WORKFLOW.read_text()
    assert not check(text), check(text)
    dropped = text.replace(", gate-knockout]", "]", 1)
    assert any("gate-knockout is not in" in e for e in check(dropped)), "dropping a need must fail"
    added = text.replace("\n  ci-summary:\n", "\n  new-gate:\n    runs-on: ubuntu-latest\n\n  ci-summary:\n", 1)
    assert any("new-gate is not in" in e for e in check(added)), "a new job left out must fail"
    print("lint-ci-summary self-test: ok")


def main():
    if "--self-test" in sys.argv:
        self_test()
        return 0
    errors = check(WORKFLOW.read_text())
    for e in errors:
        print(f"lint-ci-summary: {e}", file=sys.stderr)
    if not errors:
        print("lint-ci-summary: ci-summary needs and checks every job in lint.yml")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
