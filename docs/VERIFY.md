# Scripted verdicts

Agents were re-judging the same GPU pictures and frame times in prose (about 33
hand-judged verify runs on 14 Oct). A verdict script makes that judgement once.
The agent reads one line. The pictures, diffs, and numbers stay on disk.

These checks are on **probation**. Review a verdict against its evidence
directory before trusting it. A miss, a false pass, or a false fail becomes a
test in `scripts/verdict/tests/cli.rs` before the threshold changes.
A check graduates only after a run of correct verdicts.

## Contract

Run `cargo run --quiet -p genos-verdict -- --help` for the command list.
The live checks use Git, `sha256sum`, `timeout` and `curl`. The PR watcher
uses `gh` or a local `--prs-file PATH`. Use `--repo DIR` to select another
checkout and `--cache-dir DIR` to change the cache location.
The live noise and A/B commands accept the same GPU probe options as
`precheck`. Use `--binary PATH` for noise or `--binary-name NAME` for A/B.
The test `cargo test -p genos-verdict` drives a local lighting stand-in
through 3 cold starts and 8 pairs of captures. It checks the 600-frame
settle cap for the floor and the 180-frame cap for each comparison.
The old test expected 180 for both, although the floor used 600.

Every script prints one line and nothing else on stdout:

```text
PASS|FAIL|UNSURE|ERROR <short reason> [label=<sha> ...] evidence=<dir>
```

| Exit | Meaning |
|---|---|
| 0 | PASS |
| 1 | FAIL |
| 2 | UNSURE. Read the evidence. Ask a person only if that still does not decide. |
| 3 | ERROR. The check itself broke. Not a product fail. |

Evidence (screenshots, diff images, CSV, logs) goes to
`./genos-debug/verdict/<kind>/<sha>/`, or to `--out`. Both are resolved to an
absolute path from the caller’s cwd before anything runs. Capture paths passed
to the app are absolute too. A relative path would be joined onto the app’s
shots directory and the picture would land somewhere else. The line is also
`verdict.txt` in that directory. Stdout does not dump the evidence.

A branch name is resolved only after `git fetch origin`. `master` means
`origin/master`, not a stale local branch. `HEAD` stays the checkout. A commit
sha stays that commit. A local branch passed as `refs/heads/<name>` is
`ERROR` when it is behind its upstream. The verdict line and `sha.txt` include
the resolved sha (`base=<sha> head=<sha>` when both are resolved). `--dry-run`
does not fetch. (The former `gi-v2` integration branch was merged into `master`
in PR #54; use `master` as the default `--base`.)

Intent comes from the command line. `GENOS_VERDICT_OUT`, `GENOS_VERDICT_DISPLAY`,
`GENOS_VERDICT_SHA`, `GENOS_VERDICT_CACHE_DIR`, `GENOS_VERDICT_BASE`, and
`GENOS_VERDICT_HEAD` are mirrors: each is read only when its flag was omitted.
A flag wins when both are set.

`--dry-run` checks the arguments, writes `args.txt`, and exits 0 with
`PASS dry-run`. It does not launch a window.

A window is never placed on the session compositor. A script that draws
requires `--display` (a Wayland display name). It sets the child
`WAYLAND_DISPLAY` to that name and drops the inherited session display.
A flag is added only when `binary --help` lists it. That covers `--display`,
`--headless`, `--scene`, `--checkpoint`, `--mcp-port`, `--out`, `--size`, and
`--menu`. gi-v2 lists `--mcp-port`, `--scene`, `--checkpoint`, `--out`,
`--size`, `--menu`, and `--headless`. It does not list `--display`, so the
display stays in the child `WAYLAND_DISPLAY` and the caller places the window.
When help lists `GENOS_SCENE`, `GENOS_CHECKPOINT`, or `GENOS_MENU` and not the
flag, that variable is set instead. A binary that rejects `--mcp-port` gets
`GENOS_MCP_PORT`, which is the override `listen_port` reads. `--ui` is not
passed: help says that flag keeps overlays in the picture. The capture command
sends `"ui": false`. The binary opens with `--proof` or `--headless` when help
lists that flag (the proof window floats and does not take focus). Quit is MCP
`quit`, then SIGTERM and a wait. The scripts do not send SIGKILL.

`./genos-debug/` is gitignored. Nothing is written under `$HOME`.

## Precheck

`genos-verdict precheck` runs before anything uses the GPU.

```sh
cargo run --quiet -p genos-verdict -- precheck --base master --key noise-floor --display wayland-1
```

1. `git merge-tree --write-tree` against `--base`. A conflict is `FAIL`.
2. GPU and lock probe. Another `genos-stress` process, a live pid in
   `./genos-debug/verdict/gpu.lock`, or a GPU busier than `--gpu-busy-percent`
   (default 50) is `UNSURE busy`. An unreadable sensor is recorded and is not
   itself busy.
3. Verdict cache, keyed on the commit sha plus the hash of `--key` and
   `--input` files. A hit reprints that verdict and skips the rerun. The
   judging scripts write the cache. Precheck only reads it, and only after
   the merge and the busy probe are clear.

`--process-file` and `--gpu-util-file` are fixtures for the probe. The live
probe reads `/proc` and, when present, `gpu_busy_percent` or `nvidia-smi`.

## Noise floor

`genos-verdict noise-floor` repeats one unchanged commit `--repeats` times.
It writes `repeats.csv`, `numbers.csv`, and `spread.json` (min, max, mean, and
the spread of frame time, plus picture spread when captures exist).

A cold start that does not settle within `--settle-frames` (default 600) is
`UNSURE`. One sample is `UNSURE`. Two settled repeats are `PASS` and the spread
is the noise floor later scripts compare against.

```sh
cargo run --quiet -p genos-verdict -- noise-floor \
  --base master --repeats 3 --scene lighting-stress --checkpoint hall \
  --display wayland-1
```

A live run calls precheck first. It launches `genos-lighting`. The Wayland
display is `WAYLAND_DISPLAY`. `--display`, `--mcp-port`, `--scene`,
`--checkpoint`, and `--menu` are passed only when that binary's help lists
them; otherwise the documented env mirror is set (`GENOS_MCP_PORT` when the
port flag is absent). It posts `wait_settled`, `timing`, and `capture` with
`"ui": false`, then MCP `quit` or SIGTERM. `--fixture DIR` scores a saved
`repeats.csv` and does not open a window.

Picture error is mean absolute channel error, blurred relative luminance, and
the in-tree FLIP (the same departures as `genos-lighting-ref`, not NVIDIA's
`flip` tool).

## A/B verdict

`genos-verdict ab-verdict BASE HEAD` builds both commits when `--live`
is set. A live run calls precheck first, so a merge conflict, a busy GPU, or
a cache hit never starts a build. When `--noise-floor` is omitted it then
runs `noise-floor` on the BASE binary (3 repeats of stress/hall unless
`--scene`, `--checkpoint`, and `--repeats` say otherwise) and uses that
spread. HEAD is built after that floor exists. Each catalog view is compared
with it. Frame time uses `head - base`. A delta at or under the spread
passes. A delta under twice the spread (`noise_multiple` in
`crates/lighting-ref/lighting-ref.conf`) is `UNSURE`. Past that is `FAIL`.
Picture mean absolute error, FLIP, and blurred relative luminance use the
same rule against their spreads. `PASS` means no view is slower beyond the
noise and the pictures match.

Stdout is the overall line. `scenes.csv` is one verdict per scene.
`views.csv` is one verdict per checkpoint. A measured floor is
`noise-floor/spread.json` in the evidence directory. `--fixture` scores a
saved `views.csv` and `spread.json` and does not build.

```sh
cargo run --quiet -p genos-verdict -- ab-verdict master HEAD --display wayland-1 --live
```

## Checkpoint catalog

`genos-verdict checkpoint-catalog` scores blur and FLIP for each catalog
checkpoint. The fail lines and `human_band` come from
`crates/lighting-ref/lighting-ref.conf`. A value inside the band is `UNSURE`.
One repeat is `UNSURE` (one sample is not a pass). The repeat spread is
`checkpoints.csv`.

Reference images are not written. A golden taken during churn would turn the
next run into noise. The rows are the repeats of this run, not a file under
`./genos-debug/reference/`.

```sh
cargo run --quiet -p genos-verdict -- checkpoint-catalog --fixture run/ --repeats 3
```

## Fixed pose

`genos-verdict pose-diff` compares two captures of one checkpoint. The
capture command is `{"ui": false}`: the debug menu, the menu tab, the
frame-rate plate, and tool overlays stay out of the picture. A diff image and
`numbers.csv` (mean absolute error, FLIP, blurred relative luminance) are the
evidence. The blur and FLIP fail lines decide. The band is `UNSURE`. The first
capture, with no previous picture, is `UNSURE`. The previous picture is not a
locked golden.

```sh
cargo run --quiet -p genos-verdict -- pose-diff --scene lighting-stress --checkpoint hall \
  --display wayland-1 --before previous.png --after pose.png
```

## PR watch

`genos-verdict pr-watch` prints the open PRs whose head sha changed since
the last run. The first run records a baseline and passes, so a watcher does
not wake on history. Later, `PASS no new heads` means stay asleep. `UNSURE new
heads count=N` means wake, and `new-heads.txt` lists `number sha url`. State
is `./genos-debug/verdict/pr-watch/state.json` unless `--state` is set.

```sh
cargo run --quiet -p genos-verdict -- pr-watch
```

## RTX 4070 benchmark

`scripts/verdict-4070.sh` scores a results directory from the bench and
capture tools. It prints a metric table and one verdict line. Exit 0 is
PASS, 1 is FAIL, and 2 is UNSURE. This script prints the table as well as
the line, because the four numbers are the evidence. The same text is
`verdict.txt` under `./genos-debug/verdict/4070/`, or under `--out`.

```sh
scripts/verdict-4070.sh ./genos-debug/4070
scripts/verdict-4070.sh ./genos-debug/4070 --reference 52875490 --out ./genos-debug/verdict/4070
```

`GENOS_VERDICT_4070_REFERENCE` mirrors `--reference`. `GENOS_VERDICT_OUT`
mirrors `--out`. The flag wins when both are set.

### Pinned reference

The default id is `52875490`, commit
`528754908f83b9dd016687d2493b723155028529`
(https://github.com/AnthonyPoschen/genos-engine/pull/302, 18 Nov 2026,
"lighting: restore the uniform floor and rank the texel compose reads").
The files live in `scripts/verdict/refs/52875490/`.

| Metric | Pinned value | Where it was recorded |
|---|---|---|
| mid luma | 0.16 | PR 302 fill-knockout table, lavapipe hall 320×180 High, frame 40, middle third |
| overall luma | 0.23 | Mean of that table's top 0.35, mid 0.16, and bottom 0.18 |
| long-run energy | 127.74 | Not run on `52875490` (PR 302 left the 1280×720 frame 400). `66de65274fee9f18e8a7f46ab2959cd376fecaed` measured the uniform floor that commit restored: frame 400 whole-frame sRGB luma 127.74. The mid third on that line, 107.35, is not mid luma |
| lighting ms | absent | No RTX 4070 `--profile-passes` or `GPU_MS` capture is stored for this commit |

A candidate compared with this pin is UNSURE on lighting ms until
`--reference` points at a directory that has a lighting sample.

### What the directory contains

The script reads every text file under the directory.

- `--profile-passes` CSV. Header from `examples/stress/src/main.rs`:
  `frame,candidates_ms,temporal_ms,spatial_ms,prepare_ms,shade_visibility_ms,cache_hit_shading_ms,cache_round_ms,sh_prep_ms,cache_rays_ms,compose_ms,filter_ms,direct_ms,compact_ms,lighting_span_ms`.
  Lighting ms is the median of `lighting_span_ms`. That column is the
  `lighting` field of `GPU_MS`. The first two draws are not rows.
- `GPU_MS` lines, when the CSV is absent. `lighting=` is the sample.
  `fps=` is recorded and is not a metric. `LIGHTING_MS total` is not the
  sample: that total leaves pass 9 out.
- Fill-knockout luma print:
  `bands top T mid M bottom B left L right R`.
  Mid luma is `M`. Overall luma is `(T + M + B) / 3`, the three vertical
  thirds. The weights are linear Rec.709 (`pixel_luminance`).
- Long-run energy print:
  `fill energy: frame N sRGB luma all A mid M`.
  The metric is `A` from the highest `N`. `M` on that line is the frame-400
  middle third in sRGB codes and is not mid luma.
- Other `fps=` lines (`BENCH`, a script log) mark the file as a timing log.
  They do not fill lighting ms.

When the CSV and a `GPU_MS` line both exist, the CSV is the sample. If the
two medians differ by more than the pass tolerance, lighting ms is UNSURE.

### Tolerances

| Metric | PASS | FAIL | UNSURE |
|---|---|---|---|
| mid luma | within 0.01 | beyond 0.03 | between, or the noise band crosses either line |
| overall luma | within 0.01 | beyond 0.03 | same |
| long-run energy | within 2 sRGB codes | beyond 8 sRGB codes | same. 8 codes is the half-width of the fill-knockout window 120..136 around 128 |
| lighting ms | within 5% of the reference | beyond 10% | same. 10% is twice 5%, `noise_multiple` in `crates/lighting-ref/lighting-ref.conf` |

One sample has no noise band. Two samples use half the gap. More samples
use half of p90 minus p10. A missing candidate sample or a missing reference
sample is UNSURE. Different `GPU_MS` picture sizes are UNSURE for lighting ms,
including when a `--profile-passes` CSV is the sample.

FAIL wins over UNSURE when one metric is outside and another is missing.
The fast test is `cargo test -p genos-verdict --test cli rtx4070`. A threshold
change adds a fixture there first.

The owner's machine produces the directory. Lavapipe times are not this
verdict.

```sh
cargo run --release -p genos-stress -- --proof --size 2560x1440 --preset high \
  --frames 90 --still-boxes --freeze-sun --dynamic 0 --gpu-times 30 \
  --profile-passes ./genos-debug/4070/passes.csv
```

Redirect stderr into `./genos-debug/4070/fps.log` so the `GPU_MS` lines are
in the directory. Copy the fill-knockout and `fill energy` lines from the
`cargo test --release -p genos-stress --test fill_knockout -- --nocapture`
log into that same directory. Those commands stay on the RTX 4070.

### Networking

- Replicated state: none. The verdict reads files the operator already wrote.
- Authority: the machine that ran the capture.
- Prediction / rollback: none.
- Determinism: the same files and the same pin produce the same table.
- Headless server: a server that does not shade does not produce the capture. The script itself does not open a device.

### Failure modes

| Failure | Probe |
|---|---|
| A metric file was not copied into the directory | That row says `missing` and the line is UNSURE |
| The pin has no lighting sample | `lighting_ms` says reference missing |
| `--profile-passes` and `GPU_MS` disagree | The row reason is `profile-passes and GPU_MS disagree` |
| The noise band crosses the pass or fail line | The row reason is `noise band crosses the tolerance` |
| The picture sizes in `GPU_MS` differ | The row reason is `picture size differs` |
| The long run washed out (the old 175-code hall) | `long_run_energy` is FAIL |
