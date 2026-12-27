# Lighting harness and oracle

Stage A of [compute-rethink.md](compute-rethink.md). It gives every later
lighting stage one fixed set of scenes and numbers to compare against master.

## Run it

```sh
make lighting-oracle                 # quick profile, out in genos-debug/oracle
make lighting-oracle PROFILE=full    # every frame traced, adds sun x1
scripts/lighting/oracle_run.sh quick /tmp/oracle   # same, explicit
make lighting-oracle PROFILE=lamps   # many-lamp spin and switch only
```

The runner starts a headless Weston on lavapipe (the same setup as the
`noise-gate` CI job), so it needs no GPU. It writes `metrics.json` (compact
JSON, one object per scenario) plus the pictures it scored.

## Scenarios

| Name | What moves | Frames |
| --- | --- | --- |
| `sun-x100`, `sun-x10`, `sun-x1` | Sun, one full day from 05:00 (`sun-x1` in full only) | 73, 721, 7201 |
| `spin` | The box nearest the hall spinning at 2 rad/s, lamps on, at night | 240 |
| `switch` | Dark room at midnight (lamps off for 10 s first), every lamp turns on in one frame | 8 dark + 120 |
| `turn` | Camera turns 90 degrees in one second, then holds | 90 |
| `slant`, `slant-day` | The box nearest the hall turned 0.6 rad (34 degrees) and held, seen close, lamps on at 22:00 (`slant`) or sky at 12:00 (`slant-day`). Traced 30, 120 and 300 frames after the turn (ADR 0039 stage 2: slanted surfaces). The scored middle half has more ground-plane pixels than turned faces; that count is not the share of the error | 120 |
| `lamps-spin` | `lamps` profile: `spin` with 32 lamps in the hall section, a quarter of them moving | 240 |
| `lamps-switch` | `lamps` profile: half of the 32 lamps lit for 10 s, then the other half turns on in one frame, a quarter moving | 8 + 120 |

The main scene has 5 point lamps. Production pixels shade the ReSTIR reservoir
at that count and at every other count (`restir_di` on). `LAMP_PICK_EXACT_LIT`
(8) is the noise-gate few-lamp row, not a product fallback, so `spin` and
`switch` grade the reservoir. The `lamps` profile raises the count. Its script
logs `LAMP_COVER`, the number of lamps whose reach holds the subject. That
number is an upper bound on `point_lit`. The script fails if it is 8 or less.

The `sun_speed` knob tops out at x64, so the script freezes the sun and steps
`time_of_day` itself, one step per frame. Camera paths and the fixed 1/60 s
step make every run the same. Boxes and lamps are held still unless a scenario
moves them.

The cache fades slowly after lamps go off (about 70% of the lit picture is
still there 60 frames later on lavapipe), which is why `switch` holds the
dark for 600 frames. The oracle pass measures `switch` on one switch event:
the trace pauses time, so it adds no settling.

## Two passes

* **temporal**: each scenario runs without stopping and saves every frame
  (every fourth for `sun-x1`). This feeds the grid metric and the
  unchanged-work counter.
* **oracle**: for each reference frame, rewind HIST = 30 frames, run them
  moving, pause, save the live picture and the depth view, then path-trace the
  same moment. The trace never gives the live cache extra settling time. The
  quick profile traces every 12th frame (every 60th for `sun-x10`, every 480th for `sun-x1`), the full
  profile traces every frame.

## Metrics

* `ref_err_near`: the near-camera-weighted error against the reference,
  `sum(w |live - ref|) / sum(w ref)` in linear luminance, with
  `w = 1 / max(distance, 0.5 m)` from the depth view. Mean and worst frame.
  Luma undoes the legacy shoulder. A channel at or above the asymptote is
  held at the last code of `dither.glsl`'s noise (under one code, so code
  198 and above) before that inverse. A pixel leaves the sum only when both
  pictures are in that band. `over_ceiling_frac` is the share of live pixels
  in the band.
* `ref_err`: the same without the weight.
* `grid_worst`, `grid_longest_run`: the PR #94 checkerboard metric
  (`cargo run -q -p genos-lighting-tools --bin grid_metric --`, copied unchanged).
* `grid_excess_worst`, `grid_excess_frame`, `grid_excess_longest_run`: for each
  frame step that has a reference at both ends, the live grid score minus the
  reference's grid score for the same step, clamped at 0. Real shadow motion
  scores about the same in both and cancels, so what's left is the checkerboard
  the live cache adds. Needs per-frame references:
  `ORACLE_REF_EVERY_FRAME="sun-x100" ORACLE_ONLY="sun-x100" scripts/lighting/oracle_run.sh quick OUT`
  (sun-x100 is 73 traces, about 40 min on lavapipe).

**Gate note (31 Oct 2026, pending Anthony):** at 160x90 and x100 sun the
reference path tracer itself scores `grid_worst` 0.45, because one shadow edge
crossing an 8x8 tile decides the score (PR #98 diagnosis). The ADR 0022 F1 gate
(sun-x100 `grid_worst` < 0.567, target <= 0.15) is proposed to move to
`grid_excess_worst`, recalibrated from base. Until Anthony decides, the gate
number is unchanged and `grid_worst` stays reported.
* `unchanged`: recomputed-but-unchanged work. `px_share` is the share of 8x8
  tiles whose picture did not change while being recomputed; `refreshes` is
  the mean `cache_entries_refreshed` per frame and `refreshes_unchanged` the
  part that fell on unchanged tiles. This is a screen-space proxy, not a
  per-texel count.
* `switch` only: `frames_to_ref`, the first frame after the switch within
  1.1x of the settled error.
* `blotch_mean`, `blotch_worst`: the gi-check still-frame blotch
  (`gi_check/metrics.rs` `blotch`) on each traced frame: the error band blurred
  s px minus blurred 6 s px, relative to the reference blurred s px plus 5% of
  its mean. s is 4 px per 320 px of width (2 px at 160x90). It compares only
  arm against arm at one size; the gi-check room numbers are 320x180 of a
  640x360 run. With `GENOS_LIGHTING_TOGGLES=cells_only` it scores the 25 cm
  cells alone (ADR 0039's cache-only blotch gate).
* `energy_mean`, `energy_min`: the live picture's summed linear luminance over
  the reference's, per traced frame (1.0 is no light lost or gained). Direct
  light is in both, so it moves less than a bounce-only ratio. This is a
  separate report from ADR 0039's cell-energy gate. That gate, and the lamp
  timeline, are `examples/stress/tests/cache_energy.rs`: cell energy is the
  summed 25 cm irradiance over the CPU bounce irradiance, and the bounce
  picture over the bounce reference, at least 0.9. Linger is that bounce on
  the 120th draw after the lamps go out, at most 0.05 of the lit bounce. Lag
  is the same ratio on the 300th draw after the lamps come on, at least 0.9.
  The picture and the cell dump are that draw. The test sets
  `surface_cache.sh_cells` and checks it after `apply_env`. A trace above
  0.02 noise is blocked. A trace stopped by the 600 s or 4096 spp cap is a
  pass when the noise is already at or under 0.02.
* `slant*` only: `slant_mid_err_mean`, `slant_mid_err_worst`. For each traced
  frame, crop the middle half, average 2×2 blocks, and take
  `sum(|live - ref|) / (sum(ref) + 1e-6)` on that same shoulder luma of
  `f*-live.png` and `f*-reference.png`. The mean of those frames, rounded to
  4 decimals, is the gate. `proxy_abs_mean` in
  `cargo run -q -p genos-lighting-tools --bin slant_mid_split --` is the mean absolute luma.
  `compare_linear` grades the path tracer's float radiance and is a separate
  grade. Most pixels in that half are the ground plane around the box. That
  figure is a pixel count. The split script recomputes the gate and attributes
  its numerator. With the saved depth PNG, a wall is `other`. The pose
  projection is the fallback when depth is missing, and a downward miss there
  is class `floor`.
* `lighting_ms_p50_lavapipe`: lavapipe timing, only useful run against run on
  the same machine.

`cargo run -q -p genos-lighting-tools --bin oracle_metrics -- --self-test` runs in `scripts/lint.sh`.

## Specular scenarios (stage S0)

`SPEC=1 make lighting-oracle` also runs `examples/stress/scripts/lighting_oracle_spec.rhai`:
`gloss-sweep`, `gloss-edge`, `gloss-offscreen`, `gloss-switch` and `gloss-band`, as set out in
`specular-v3-design.md`. `cargo run -q -p genos-lighting-tools --bin oracle_metrics --` scores them with `spec_err_near` (near error over
pixels whose reference light is at least 20% specular, per roughness row on `gloss-sweep`),
`spec_pop`, `frames_to_ref` on `gloss-switch`, and `spec_ms`. The engine hooks it uses:
`object(#{index, roughness, metallic})` (0 to 1; unknown `object` fields are an error), which
only the reference tracer reads, since the live renderer has no per-solid material yet;
`reference(#{aov: "specular"})`, which also writes `<prefix>-reference-spec.png`, the GGX lobe
at the primary hit of the overridden solids, without fog (such traces skip the reference cache
and gpuref); and the `spec_ms` gi_metrics column, which reads 0 until the live specular pass
(ADR 0024) exists. Without a spec image the specular metrics report `spec_mask: missing`.
