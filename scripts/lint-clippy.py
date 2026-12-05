#!/usr/bin/env python3
"""Workspace clippy, plus a ceiling on lossy `as` casts.

`cast_possible_truncation`, `cast_possible_wrap`, and `cast_sign_loss` are
warnings. `--force-warn` still reports the lines that files already
`expect`, so this script can see them. A file may not have more unique lines
of those lints than `lint/lossy-cast-baseline.txt`. Every other warning or
error fails the run.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

CASTS = {
    "clippy::cast_possible_truncation",
    "clippy::cast_sign_loss",
    "clippy::cast_possible_wrap",
}


def root() -> Path:
    return Path(__file__).resolve().parents[1]


def load_baseline(path: Path) -> dict[str, int]:
    counts: dict[str, int] = {}
    for raw in path.read_text().splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        file_name, count = line.rsplit(" ", 1)
        counts[file_name] = int(count)
    return counts


def sites_from_messages(stream: str) -> tuple[dict[str, int], list[str]]:
    """Return unique lossy-cast lines per file, and any other diagnostic."""
    per_file: dict[str, set[int]] = defaultdict(set)
    problems: list[str] = []
    for raw in stream.splitlines():
        if not raw.startswith("{"):
            continue
        try:
            event = json.loads(raw)
        except json.JSONDecodeError:
            problems.append(f"bad json: {raw[:160]}")
            continue
        if event.get("reason") != "compiler-message":
            continue
        message = event.get("message") or {}
        level = message.get("level")
        if level not in {"warning", "error"}:
            continue
        code = (message.get("code") or {}).get("code")
        if code in CASTS and level == "warning":
            spans = message.get("spans") or []
            primary = next((span for span in spans if span.get("is_primary")), None)
            if primary is None:
                continue
            file_name = primary.get("file_name") or ""
            workspace = str(root()) + "/"
            if file_name.startswith(workspace):
                file_name = file_name[len(workspace) :]
            per_file[file_name].add(int(primary["line_start"]))
            continue
        rendered = (message.get("rendered") or message.get("message") or "").strip()
        problems.append(rendered.splitlines()[0] if rendered else f"{level}: {code}")
    return {name: len(lines) for name, lines in per_file.items()}, problems


def scope_from_env() -> list[str] | None:
    """Package names to lint, or None for the whole workspace.

    GE_CLIPPY_PACKAGES comes from scripts/ci-affected.py. Unset, empty and
    "all" mean the whole workspace, so a missing or failed classifier widens.
    """
    raw = os.environ.get("GE_CLIPPY_PACKAGES", "").split()
    if not raw or raw == ["all"]:
        return None
    return [] if raw == ["none"] else raw


def package_dirs(workspace: Path, names: list[str]) -> list[str]:
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"],
        cwd=workspace, text=True, capture_output=True, check=True,
    ).stdout)
    found = {
        pkg["name"]: os.path.relpath(os.path.dirname(pkg["manifest_path"]), meta["workspace_root"])
        for pkg in meta["packages"]
    }
    missing = [name for name in names if name not in found]
    if missing:
        raise SystemExit(f"GE_CLIPPY_PACKAGES names unknown packages: {missing}")
    return [found[name] for name in names]


def in_scope(file_name: str, dirs: list[str] | None) -> bool:
    return dirs is None or any(file_name.startswith(d + "/") for d in dirs)


def main() -> int:
    workspace = root()
    scope = scope_from_env()
    if scope == []:
        print("lossy casts: no crate affected by this change; clippy skipped")
        return 0
    dirs = None if scope is None else package_dirs(workspace, scope)
    baseline_path = workspace / "lint" / "lossy-cast-baseline.txt"
    if not baseline_path.is_file():
        print(f"missing {baseline_path}", file=sys.stderr)
        return 1
    baseline = {k: v for k, v in load_baseline(baseline_path).items() if in_scope(k, dirs)}
    command = [
        "cargo",
        "clippy",
        *(["--workspace"] if scope is None else [arg for name in scope for arg in ("-p", name)]),
        *([] if scope is None else ["--no-deps"]),
        "--all-targets",
        "--message-format=json",
        "--offline",
        "--",
        "-D",
        "warnings",
        "--force-warn",
        "clippy::cast_possible_truncation",
        "--force-warn",
        "clippy::cast_possible_wrap",
        "--force-warn",
        "clippy::cast_sign_loss",
    ]
    run = subprocess.run(command, cwd=workspace, text=True, capture_output=True)
    sys.stderr.write(run.stderr)
    found, problems = sites_from_messages(run.stdout)
    found = {k: v for k, v in found.items() if in_scope(k, dirs)}
    if run.returncode != 0 and not problems:
        problems.append(f"cargo clippy exited {run.returncode}")
    over: list[str] = []
    under: list[str] = []
    for name in sorted(set(baseline) | set(found)):
        have = found.get(name, 0)
        allowed = baseline.get(name, 0)
        if have > allowed:
            over.append(f"{name}: {have} lossy casts, baseline {allowed}")
        elif have < allowed:
            under.append(f"{name}: {have} lossy casts, baseline {allowed}")
    total = sum(found.values())
    print(f"lossy casts: {total} unique lines (warn), baseline {sum(baseline.values())}")
    if problems or over or under:
        for line in problems:
            print(line, file=sys.stderr)
        for line in over:
            print(f"new lossy cast: {line}", file=sys.stderr)
        for line in under:
            print(f"baseline is high: {line}", file=sys.stderr)
        print("docs/LINT_RULES.md lists the burndown. Lower the baseline only when the casts are gone.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
