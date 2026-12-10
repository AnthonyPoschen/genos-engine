#!/usr/bin/env python3
"""Decide which CI work a change needs.

The changed files come from `git diff <merge-base>..<head>`. Each file maps
to workspace crates, the maps are widened to the reverse dependency closure
(a change to a shared crate affects every crate that depends on it), and the
closure picks the jobs to run.

Fail safe. Anything this script does not recognise, any workflow, CI script,
Cargo.lock, manifest-root or toolchain change, any push, and any error while
computing the answer runs EVERYTHING.

Art under assets/ is Git LFS. CI checks out without LFS, so a job only ever
sees the pointer text, never the bytes. An LFS file that no crate names in
source is lint-only: the always-run lint job checks it with `genos-assets
check`. A non-LFS file under assets/ (a recipe, a clip set, a skeleton) is
text that a test can read, so it maps like any other path: to the crates that
name it, else everything. A skip is only reported when
every changed path was positively mapped to "unaffected".

Output (stdout as `key=value`, or `$GITHUB_OUTPUT` with --github-output):
  full            true when everything must run
  reason          the first path or rule that forced `full`
  affected_crates "all", "none", or space-separated package names
  clippy_packages "all", "none", or space-separated package names
  unit_tests      true/false
  gpu_integrity   true/false
  noise_gate      true/false
  gate_knockout   true/false
  window          true/false (the window-* workflows: genos-window, genos-input)
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

# A job runs when its root crates are in the affected set. The affected set
# is the reverse closure, so "affected and a root" means "a changed crate is
# somewhere in the root's dependency closure (or is the root)".
JOB_ROOTS = {
    "gpu_integrity": {"genos-render", "genos-stress"},
    "noise_gate": {"genos-stress"},
    "gate_knockout": {"genos-render", "genos-stress"},
    "window": {"genos-window", "genos-input"},
}

# Anything here changes how every job builds or what a gate means.
FULL_EXACT = {
    "Cargo.toml", "Cargo.lock", "clippy.toml", "deny.toml", "Makefile",
    "rust-toolchain", "rust-toolchain.toml", "scripts/vk-validation-gate.py",
    ".gitattributes",  # it decides which assets are LFS
}
FULL_PREFIXES = (".github/", ".cargo/", ".config/", "scripts/ci-")
ASSETS = "assets/"
# The asset registry is read by `genos-assets check` in lint; tests write
# their own registries.
ASSET_LINT_FILES = {"asset-registry.jsonl"}

# Prose and editor config. No crate or job reads these unless a crate names the
# file in source (that is checked first, see `references`).
INERT_PREFIXES = ("docs/", ".cursor/", "skills/", ".claude-plugin/", "genos-debug/")
INERT_SUFFIXES = (".md",)
INERT_FILES = {"LICENSE", ".gitignore", ".mcp.json"}

# Checked by the always-run lint job's own self-tests and scans, not by cargo.
LINT_ONLY_PREFIXES = (
    "scripts/tests/", "scripts/hooks/", "scripts/verdict/", "scripts/lighting/",
    "tools/",
)
LINT_ONLY_FILES = {
    "scripts/lint.sh", "scripts/check-terms.py", "scripts/max-file-size.sh",
    "scripts/install-git-hooks.sh", "scripts/fetch-sponza.py",
}
LINT_ONLY_GLOBS = ("scripts/lint-",)
# The lossy-cast baseline and clippy fixtures change what clippy accepts.
CLIPPY_FULL_PREFIXES = ("lint/",)

REPO_PATH = re.compile(
    r"\b((?:crates|debug|examples|editor|assets|scripts|docs|lint|tools)/[A-Za-z0-9_./-]+)"
)
INCLUDE = re.compile(r"""include(?:_str|_bytes)?!\(\s*"([^"]+)"\s*\)""")
SKIP_LINE = "LINT_RULES"  # lint reason strings name docs/LINT_RULES.md in prose


class Graph:
    def __init__(self, root: str, packages: list[dict]):
        self.root = root
        self.dirs: dict[str, str] = {}
        self.deps: dict[str, set[str]] = {}
        for pkg in packages:
            directory = os.path.relpath(os.path.dirname(pkg["manifest_path"]), root)
            self.dirs[pkg["name"]] = "." if directory == "." else directory
        by_dir = {d: n for n, d in self.dirs.items()}
        # A target whose source file lives outside its package's directory
        # (a [[test]] path = "../debug/tests/x.rs"). Changing that file
        # affects the package that builds it, not only the directory owner.
        self.foreign: dict[str, set[str]] = {}
        for pkg in packages:
            directory = self.dirs[pkg["name"]]
            for target in pkg.get("targets", []):
                source = os.path.relpath(os.path.normpath(target["src_path"]), root)
                if directory == "." or not source.startswith(directory + "/"):
                    self.foreign.setdefault(source, set()).add(pkg["name"])
        for pkg in packages:
            targets = set()
            for dep in pkg.get("dependencies", []):
                path = dep.get("path")
                if path:
                    name = by_dir.get(os.path.relpath(path, root))
                    if name:
                        targets.add(name)
            self.deps[pkg["name"]] = targets

    def owner(self, path: str) -> str | None:
        """The member crate whose directory holds `path`; longest prefix wins."""
        best, best_len = None, -1
        for name, directory in self.dirs.items():
            if directory != "." and (path == directory or path.startswith(directory + "/")):
                if len(directory) > best_len:
                    best, best_len = name, len(directory)
        return best

    def dependents(self, seeds: set[str]) -> set[str]:
        """`seeds` plus every crate that (transitively) depends on one."""
        reverse: dict[str, set[str]] = {n: set() for n in self.dirs}
        for name, targets in self.deps.items():
            for target in targets:
                reverse[target].add(name)
        seen, todo = set(), list(seeds)
        while todo:
            name = todo.pop()
            if name in seen:
                continue
            seen.add(name)
            todo.extend(reverse.get(name, ()))
        return seen


def cargo_metadata(root: Path) -> dict:
    run = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps", "--offline"],
        cwd=root, text=True, capture_output=True, check=True,
    )
    return json.loads(run.stdout)


def references(graph: Graph, root: Path) -> dict[str, set[str]]:
    """Files that a crate reads but that live outside its own directory, or
    that its source names by path (include_str!, CARGO_MANIFEST_DIR joins).
    Map each existing referenced path to the crates that name it. A change to
    such a file affects the crate even though no Cargo.toml says so.
    """
    refs: dict[str, set[str]] = {}
    for name, directory in graph.dirs.items():
        if directory == ".":
            continue
        base = root / directory
        for source in base.rglob("*.rs"):
            if "target" in source.parts:
                continue
            try:
                text = source.read_text(errors="replace")
            except OSError:
                continue
            for line in text.splitlines():
                if SKIP_LINE in line:
                    continue
                for match in INCLUDE.finditer(line):
                    resolved = os.path.normpath(source.parent / match.group(1))
                    if os.path.exists(resolved):
                        refs.setdefault(os.path.relpath(resolved, root), set()).add(name)
                for match in REPO_PATH.finditer(line):
                    candidate = match.group(1).rstrip("./-")
                    if (root / candidate).exists():
                        refs.setdefault(candidate, set()).add(name)
    return refs


def referenced_by(path: str, refs: dict[str, set[str]]) -> set[str]:
    out: set[str] = set()
    for target, crates in refs.items():
        if path == target or path.startswith(target.rstrip("/") + "/"):
            out |= crates
    return out


def lfs_paths(paths: list[str], root: Path) -> set[str]:
    """The paths whose `filter` attribute is `lfs`, as git itself decides."""
    if not paths:
        return set()
    run = subprocess.run(
        ["git", "check-attr", "-z", "--stdin", "filter"],
        cwd=root, input="\0".join(paths) + "\0", text=True, capture_output=True, check=True,
    )
    fields = run.stdout.split("\0")
    return {fields[i] for i in range(0, len(fields) - 2, 3) if fields[i + 2] == "lfs"}


def classify(
    changed: list[str], graph: Graph, refs: dict[str, set[str]], event: str = "pull_request",
    lfs: set[str] | frozenset[str] = frozenset(),
) -> dict:
    everything = sorted(graph.dirs)

    def full(reason: str) -> dict:
        return {
            "full": True, "reason": reason, "affected": everything, "clippy_all": True,
            "jobs": {job: True for job in JOB_ROOTS}, "unit_tests": True,
        }

    if event != "pull_request":
        return full(f"event {event}: every push runs the full suite")
    paths = [p.strip() for p in changed if p.strip()]
    if not paths:
        return full("no changed files found")

    seeds: set[str] = set()
    clippy_all = False
    for path in paths:
        if path in FULL_EXACT or path.startswith(FULL_PREFIXES):
            return full(f"{path}: workflow, CI script, lockfile or toolchain change")
        named = referenced_by(path, refs) | graph.foreign.get(path, set())
        owner = graph.owner(path)
        seeds |= named
        if path.startswith(CLIPPY_FULL_PREFIXES):
            clippy_all = True
        if named:
            if owner:
                seeds.add(owner)
        elif path in INERT_FILES or path.endswith(INERT_SUFFIXES) or path.startswith(INERT_PREFIXES):
            pass
        elif (path.startswith(ASSETS) and path in lfs) or path in ASSET_LINT_FILES:
            pass
        elif path.startswith(CLIPPY_FULL_PREFIXES):
            pass
        elif owner:
            seeds.add(owner)
        elif path in LINT_ONLY_FILES or path.startswith(LINT_ONLY_PREFIXES + LINT_ONLY_GLOBS):
            pass
        else:
            return full(f"{path}: not mapped to a crate; unknown paths run everything")

    affected = graph.dependents(seeds)
    return {
        "full": False, "reason": "", "affected": sorted(affected), "clippy_all": clippy_all,
        "jobs": {job: bool(affected & roots) for job, roots in JOB_ROOTS.items()},
        "unit_tests": bool(affected),
    }


def render(result: dict) -> dict[str, str]:
    everything = result["full"]
    names = result["affected"]
    crates = "all" if everything else (" ".join(names) if names else "none")
    clippy = "all" if everything or result["clippy_all"] else crates
    out = {
        "full": str(everything).lower(),
        "reason": result["reason"],
        "affected_crates": crates,
        "clippy_packages": clippy,
        "unit_tests": str(result["unit_tests"]).lower(),
    }
    for job, needed in result["jobs"].items():
        out[job] = str(needed).lower()
    return out


def fail_safe() -> dict[str, str]:
    return render({
        "full": True, "reason": "classifier error: running everything", "affected": [],
        "clippy_all": True, "jobs": {job: True for job in JOB_ROOTS}, "unit_tests": True,
    })


def changed_files(base: str, head: str, root: Path) -> list[str]:
    merge_base = subprocess.run(
        ["git", "merge-base", base, head], cwd=root, text=True, capture_output=True, check=True,
    ).stdout.strip()
    diff = subprocess.run(
        ["git", "diff", "--name-only", "--no-renames", merge_base, head],
        cwd=root, text=True, capture_output=True, check=True,
    )
    return diff.stdout.splitlines()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--base")
    parser.add_argument("--head")
    parser.add_argument("--event", default="pull_request")
    parser.add_argument("--files", help="read changed paths from this file instead of git (- for stdin)")
    parser.add_argument("--root", default=str(Path(__file__).resolve().parents[1]))
    parser.add_argument("--github-output")
    parser.add_argument("--summary")
    args = parser.parse_args()
    root = Path(args.root)
    try:
        if args.files:
            lines = (sys.stdin.read() if args.files == "-" else Path(args.files).read_text()).splitlines()
        elif args.event == "pull_request":
            if not (args.base and args.head):
                raise ValueError("--base and --head are required for a pull request")
            lines = changed_files(args.base, args.head, root)
        else:
            lines = []
        meta = cargo_metadata(root)
        graph = Graph(meta["workspace_root"], meta["packages"])
        paths = [p.strip() for p in lines if p.strip()]
        lfs = lfs_paths([p for p in paths if p.startswith(ASSETS)], root) if paths else set()
        result = classify(lines, graph, references(graph, root), args.event, lfs)
        out = render(result)
    except Exception as err:  # noqa: BLE001 - any failure must widen, never skip
        print(f"ci-affected: {err}; running everything", file=sys.stderr)
        out, lines, result = fail_safe(), [], None
    for key, value in out.items():
        print(f"{key}={value}")
    if args.github_output:
        with open(args.github_output, "a") as handle:
            for key, value in out.items():
                handle.write(f"{key}={value}\n")
    if args.summary:
        with open(args.summary, "a") as handle:
            handle.write("### ci-affected\n\n| output | value |\n|---|---|\n")
            for key, value in out.items():
                handle.write(f"| {key} | {value or '-'} |\n")
            handle.write(f"\n{len(lines)} changed file(s) against the merge base.\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
