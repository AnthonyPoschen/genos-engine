# Change-aware CI

`scripts/ci-affected.py` decides what a pull request needs. The `changes` job
in `lint.yml` and `gate-knockout.yml` runs it, and every other job reads its
outputs.

## How it decides

1. The changed files are `git diff <merge-base> <head>`, so a stacked base that
   moved on does not add files to this PR.
2. Each file maps to a workspace crate by directory. A file a crate names in
   source (`include_str!`, a `CARGO_MANIFEST_DIR` join, a path literal) maps to
   that crate too, wherever the file lives.
3. The crates widen to their reverse dependency closure from `cargo metadata`,
   so a change to `genos-json` runs everything that depends on it.
4. Jobs run when a root crate is in that set: `gpu-integrity` and
   `gate-knockout` (genos-render, genos-stress), `noise-gate` (genos-stress).
   Clippy and `cargo test` run for the affected crates only.

## What always runs everything

Any push (master, lighting-v3), a change to `.github/`, `scripts/ci-*`,
`scripts/vk-validation-gate.py`, `Cargo.lock`, the root `Cargo.toml`,
`clippy.toml`, `deny.toml`, `Makefile`, the toolchain files, `assets/`, any path
the script cannot place, an empty diff, and any error inside the script. A
missing or empty output from the `changes` job also means "run it": every
condition tests `!= 'false'`.

`lint/` (the lossy-cast baseline and lint fixtures) widens clippy to the whole
workspace. The non-clippy lint steps, `lint.sh`'s self-tests and `cargo deny`
run on every pull request.

## Required checks

`lint` and `noise-gate` always run, so the required names always report. When
`noise-gate` does not apply it runs one echo step on a GitHub-hosted runner
instead of a house runner. `gate-knockout` does the same. `unit-tests`,
`gpu-integrity` and `quit-gap` skip at job level.

`ci-summary` always runs. It fails when a job failed or was cancelled, or was
skipped without the path logic saying "unaffected". Adding it as a required
check is a branch protection change for the owner to make.

## Concurrency

Both workflows cancel a superseded run for the same pull request. Pushes to
master and lighting-v3 are never cancelled.

## Tests

`scripts/tests/test_ci_affected.py` runs in `lint.sh`. It covers a mesh-only
change, a shader change, a CI-file change, a shared-crate change, doc and
lint-config changes, unknown paths, pushes, classifier errors and the
merge-base diff.
