# Change-aware CI

`scripts/ci-tools.sh affected` decides what a pull request needs. The `changes` job
in `lint.yml`, `gate-knockout.yml` and the three `window-*.yml` workflows runs
it, and every other job reads its outputs.

## How it decides

1. The changed files are `git diff <merge-base> <head>`, so a stacked base that
   moved on does not add files to this PR.
2. Each file maps to a workspace crate by directory. A target source file a
   crate builds from another crate's directory (a `[[test]] path`) maps to the
   crate that builds it too. A file a crate names in
   source (`include_str!`, a `CARGO_MANIFEST_DIR` join, a path literal) maps to
   that crate too, wherever the file lives.
3. The crates widen to their reverse dependency closure from `cargo metadata`,
   so a change to `genos-json` runs everything that depends on it.
4. Jobs run when a root crate is in that set: `gpu-integrity` and
   `gate-knockout` (genos-render, genos-stress), `noise-gate` (genos-stress),
   and the `window-macos`, `window-win32` and `window-x11` jobs (genos-window,
   genos-input). Clippy and `cargo test` run for the affected crates only.

## Art, docs and skills

CI checks out without Git LFS. Every job sees an LFS file only as its pointer
text, and a test that reads art skips on a pointer. Thus an art change cannot
change the result of a cargo test or a GPU gate. These paths are lint-only:

- a file under `assets/` that git marks `filter=lfs` (`git check-attr`), when
  no crate names it in source;
- `asset-registry.jsonl` (tests write their own registries);
- `docs/`, `skills/`, `*.md`, `tools/` scripts that are not a crate, and
  `genos-debug/`.

The `lint` job runs on every pull request. It runs `genos-assets check` on the
registry and the asset references, the term and doc lints, and the script
self-tests.

These asset paths still run tests:

- An LFS file that a crate names in source (a path literal, or a folder such as
  `assets/meshes`) runs that crate and its dependents. A test can check that
  the file exists.
- A non-LFS file under `assets/` (a `.recipe`, `.clips`, `.anim`,
  `.skeleton`, a build script) is real text in CI, and a test can read it. It
  maps to the crates that name it. If no crate names it, everything runs.
- A change to `.gitattributes` runs everything, because it decides what is LFS.

For an art and docs only pull request, `unit-tests` and `gpu-integrity` skip
at job level, `noise-gate` and `gate-knockout` run one echo step, and the
`window-*` jobs skip. Before this rule, any `assets/` path ran the full suite:
three unit-test shards, `gpu-integrity`, `noise-gate`, `gate-knockout` and the
four window jobs.

## Unit-test shards

`unit-tests` is a matrix of shards (`shard: [1, 2, 3]` in `lint.yml`). Each
shard runs `scripts/ci-unit-tests.sh` with `GE_SHARD=<index>/<total>`. The
script runs `cargo nextest run --partition hash:<index>/<total>` over one
filter, so every selected test runs in exactly one shard. A new test needs no
list: the hash puts it in a shard. To change the shard count, edit the matrix
list. Doctests run in shard 1 (nextest does not run doctests).

The filter is the only place that excludes a test: the lavapipe picture tests
in `genos-render`, `genos-stress`, `genos-debug` (except a whitelist), and
`lifecycle_quit`, which the `quit-gap` job runs. `noise_gate` runs in its own
`noise-gate` job. `restir-ref` runs in release. The cone gates run with
`LP_NUM_THREADS=1`. Each shard runs one test process at a time (the `ci`
profile in `.config/nextest.toml`), because a house pod has 16 GiB.

The house volume `/runner-work` is 80Gi, and the runner keeps 25Gi free.
A workspace `cargo test --no-run` with the default debuginfo measured 97G
on rustc 1.101 and does not fit. The `unit-tests` job sets
`CARGO_PROFILE_DEV_DEBUG=line-tables-only`,
`CARGO_PROFILE_TEST_DEBUG=line-tables-only`, and `CARGO_INCREMENTAL=0`.
That build measured 30G. The shard prints `df` and the `target` size at
the start and on exit. The apt step installs `sqlite3`, which the lint job
already installs: `flora_coverage` calls `sqlite3`, and a shard without it
fails with `No such file or directory`.

A `harness = false` test target must answer the libtest list protocol, as
`crates/bake/tests/materials_gate.rs` does: `--list` prints `<name>: test`,
`--list --ignored` prints nothing, and a name filter that does not match exits
0 without running. A target that ignores `--list` fails the shard at
"creating test list". A target that also prints its name under `--ignored` is
counted as ignored and does not run.

To run one shard locally:
`GE_SHARD=2/3 bash scripts/ci-unit-tests.sh` (add `GE_DRY_RUN=1` to print the
commands only). It needs `cargo-nextest`.

## What always runs everything

Any push (master, lighting-v3), a change to `.github/`, `.config/`, `scripts/ci-*`,
`tools/lighting/src/bin/vk-validation-gate.rs`, `Cargo.lock`, the root `Cargo.toml`,
`clippy.toml`, `deny.toml`, `Makefile`, the toolchain files, `.gitattributes`,
any path the script cannot place, an empty diff, and any error inside the
script. A
missing or empty output from the `changes` job also means "run it": every
condition tests `!= 'false'`.

`lint/` (the lossy-cast baseline and lint fixtures) widens clippy to the whole
workspace. The non-clippy lint steps, `lint.sh`'s self-tests and `cargo deny`
run on every pull request.

## Required checks

`lint` and `noise-gate` always run, so the required names always report. When
`noise-gate` does not apply it runs one echo step on a GitHub-hosted runner
instead of a house runner. `gate-knockout` does the same. The house
`gate-knockout` job sets the unit-test debuginfo variables, `CARGO_BUILD_JOBS=4`,
and `LP_NUM_THREADS=4`. `scripts/ci-gate-knockout.sh` removes `target/` at the
start and between the guards-on phase and the knockout phase, and prints
`du -sh /runner-work` and `memory.peak` at those boundaries. On a house
runner, `scripts/ci-gate-knockout-diag.sh` also writes
`/runner-state/diagnostics/gate-knockout-<run_id>-<attempt>.log`: memory
every 15s and at each cargo command, `du -s /runner-work` about once a
minute. The next run prints an unfinished file, then marks it done. The
directory is mode 0700 and the files are mode 0600. The last 5 files are
kept, each capped at 5MiB, and writing stops under 1GiB free. A logging
failure does not fail the job. `unit-tests`,
`gpu-integrity` and `quit-gap` skip at job level. The `window-*` jobs are not
required checks and skip at job level.

`ci-summary` always runs. It fails when a job failed or was cancelled, or was
skipped without the path logic saying "unaffected". Adding it as a required
check is a branch protection change for the owner to make.

## Triggers and concurrency

`lint.yml`, `gate-knockout.yml` and the `window-*.yml` workflows run on
`pull_request`, and on `push` only to master and lighting-v3. A push to a
topic branch with an open pull request runs them once (the `pull_request`
run), not twice. A push to a topic branch without a pull request runs none
of them. Open a pull request (a draft is enough) to get CI on a branch.

Each workflow cancels a superseded run for the same pull request. Pushes to
master are never cancelled.

The `window-*` workflows use the `changes` job, not `on.paths`. A `paths`
filter does not see past the first 300 changed files of a pull request, and a
skipped workflow does not tell why. The classifier sees every file and keeps
the fail-safe rules above.

## macOS runner capacity

The macOS arm64 hosted runners are sometimes short of capacity. GitHub then
cancels the `smoke` job of `window-macos` after about 15 minutes. The job has
no runner, no steps and no log, and the check run has the annotation "The job
was not acquired by Runner of type hosted" (issue #595). The test did not run.

`window-macos-rerun.yml` runs on `workflow_run`. It calls
`scripts/ci-tools.sh rerun-unacquired`, which starts the failed and cancelled jobs
again only when a job was not acquired and no job failed on a runner. It stops
after attempt 4. `workflow_run` uses the copy of the file on master.

A hang in a test is a different failure. Each `smoke` step has its own
`timeout-minutes`, and `cocoa_smoke` has a watchdog that prints the stage that
did not finish. Both fail the step and keep the log.

## Tests

Run `scripts/ci-tools.sh test` to check the classifier, the shard plan and
the rerun decision. The lint job runs this command too.

## Run locally

`scripts/ci-tools.sh` uses `rustc` and the local `genos-json` source so that a
broken workspace manifest cannot prevent the classifier from starting.

- `scripts/ci-tools.sh affected --base master --head HEAD` compares the branch
  with its merge base. Use `--files PATH` to supply one path per line, or
  `--files -` to read standard input. The default `--event` is `pull_request`.
  Use `--root DIR` to inspect a different checkout. The command prints
  `key=value` lines. It appends them to `--github-output PATH` and writes
  a Markdown table to `--summary PATH` when you specify those options.
- `scripts/ci-tools.sh libraries` lists the workspace library packages for
  the doctest filter in `scripts/ci-unit-tests.sh`.
- `scripts/ci-tools.sh rerun-unacquired --repo OWNER/NAME --run-id ID --attempt N --dry-run`
  checks attempt N with the GitHub CLI. Set `--max-attempts N` to change the
  default limit of three attempts. Omit `--dry-run` to start the rerun when
  the conditions above hold.
- `scripts/ci-quit-gap-needed.sh BASE HEAD` sends changed paths to
  `scripts/ci-tools.sh quit-gap` on standard input. The filter runs the job
  when changes reach a windowed binary or the dependency check fails.
- [Baseline growth](../LINT_RULES.md) documents the `baseline-growth` command.
