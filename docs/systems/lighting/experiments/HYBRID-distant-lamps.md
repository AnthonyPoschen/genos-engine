# Distant lamps through cone-traced cascades

12 December 2026 · `lighting/hybrid-lamps` · RTX 4070 · 1920 × 1080 High

**Keep the lamp maps.** Both prototypes were rejected. Their measured builds remain in Git at `bc02aff1` and `11a64c87`. Both trials removed most of the tile tracing cost for the far moving lamp. Neither preserved shadow shape or the brightness of the receiving surfaces. The failure persists once the lamp stops. A camera-distance rule alone cannot decide which shadows people will notice.

## Question

Can a small, distant lamp stop requesting lamp map tiles while its light and shadow remain convincing? A successful change must save whole GPU frame time during motion, keep nearby shadows stable, preserve the brightness and occlusion of distant light, and avoid a visible change as the lamp crosses the transition. Check the parked cost too. A stationary lamp can reuse its existing tiles.

The [earlier emitter trials](../cone-traced-cascades-plan.md#13-cones-from-the-voxel-layer-24-nov-2026) lost the edges of small lamps' shadows. [Lamp steering and lamp maps](../cone-traced-cascades-plan.md#20-toward-10-ms-the-gather-lamp-steering-and-kept-cones-26-nov-2026) recovered detail. This experiment keeps the current cone-traced cascades and tests whether only the visually important lamps need that detail. GI v1 stays removed.

## Three builds

- **Reference** (`02ec25d1`). The existing probes request tiles for the lamps that reach them. Pixels read lamp maps for visibility. Each probe also reads its own share for bounce.
- **Probe rays** (`bc02aff1`). A distant lamp takes the existing fallback for an unmapped lamp. One ray from each eligible cascade-0 probe estimates visibility. A pixel still evaluates the lamp at its own distance and normal. During transition both paths run. The probe interpolates its map share and its ray result. The pixel interpolates its map share and the gathered probe visibility. This changes the shadow filter and can move work into the probe pass.
- **Cone emitters** (`11a64c87`). A distant lamp contributes through the existing cone march with no extra shadow ray. For each probe, assign the lamp to the angular bin containing its centre and the interval containing its distance. When a step reaches or passes that centre, add the lamp colour times the lamp unit, inverse squared distance clamped at the lamp radius, reciprocal bin solid angle, unoccluded fraction and transition weight. Use the complementary weight for the direct lamp at both the pixel and the probe feeding the next bounce. Fully transferred lamps leave the direct target list. This is an analytical point emitter. No sphere voxelisation or extra radiance history is involved.

For the archived build at `20e24132`, the `CONE_EMITTER_TRIAL` constant in `cone_march.glsl` selects the emitter trial. Setting it to false selects probe rays. The measured builds used the commits above. These are isolated shader prototypes with no new public setting. The ordinary light view requires direct lamps and bounce enabled for either trial. Direct-only and bounce-only diagnostic views do not exercise the split.

### Selection rule

For a point lamp, compute distance from eye to lamp divided by the square root of its brightest linear colour channel. The trial weight is smoothstep from 4 to 6 on that value. A stronger lamp therefore keeps its map farther away. The Room lamp (peak 4.768) starts transferring at 8.73 m and finishes at 13.10 m. Sponza lamp 1 (peak 6) transfers from 9.80 to 14.70 m. The sun stays on its own path. These thresholds deliberately put the transition inside both test scenes.

This estimates importance at the eye. It cannot tell whether a lamp illuminates a large visible wall, whether that wall is shadowed by a thin object, or how much other light reaches it. The emitter prototype scans up to the first 32 scene light slots per traced cone and stores candidate bits. Further slots keep their ordinary treatment. It bypasses cone reuse on camera translation because the split depends on eye position. The test cannot establish performance with thousands of lamps or a streamed world. Nor does it establish physical accuracy. Coarse probe interpolation, the cone axis differing from the actual lamp direction, a step straddling an occluder and missing specular detail can all change the image.

## Replay

Build each revision in the same isolated worktree with the Sponza LFS files present. Build `cargo build -p genos-lighting` and use a private headless Weston display with the NVIDIA Vulkan driver. Run these commands separately on a free local port.

```sh
target/debug/genos-lighting --headless --menu hidden --scene room --size 1920x1080 --preset high --gpu-times 1 --mcp-port 19583 --out genos-debug/hybrid/room
target/debug/genos-lighting --headless --menu hidden --scene sponza --checkpoint atrium --size 1920x1080 --preset high --gpu-times 1 --mcp-port 19583 --out genos-debug/hybrid/sponza
```

Wait for the actual scene and cone field to load before sampling. Use the debug command catalogue over HTTP. Unpause scene time. Fix exposure at EV100 −1 and disable bloom, fog and reflections. Keep the sun, sky and other lights in the scene. Verify `lighting.get_settings` after a draw. Both runs use five cascades, 12 pixel probe spacing, 2 × 2 gather and 21 moving rays.

| Scene | Eye, yaw, pitch in radians | Lamp | Start A | End B | Far C |
|---|---|---|---|---|---|
| Room | (0, 6, −10), 3.141593, −0.42 | 0 | (0, 3, −5) | (0, 3, 6) | (4, 3, 6) |
| Sponza | (−13, 1.8, 0), 1.570796, 0 | 1 | (−6, 6, −0.4) | (4, 6, −0.4) | (8, 6, −0.4) |

1. Park at A for two seconds and at least 120 frames. Measure still at A, loop A → B → A over 120 frames, loop B → C → B over 120 frames, then park at B for at least 100 frames. Discard at least 64 frames before each sample. Read 240 consecutive `GPU_MS frame` values per case. Record the mean and 95th percentile. Check `lighting.cone_stats` after the sample for tiles traced, dropped inserts, dropped compactions and lamp drops. Counters are snapshots.
2. Return to A for at least 104 frames. Record a separate unlooped path over 72 steps with seven points. Use A twice, followed by 20%, 40%, 60%, 80% and 100% along A → B. Hold B afterwards. Use `capture.flicker` with `frames=102`, `mode=full`, `frames_dir=movie` and `ui=false` for consecutive pictures. Keep the debug host awake during long readbacks. Compare by lamp position and path step, never by wall time.
3. Review the near shadow, the transition, occlusion, and the stopped image separately. In Sponza the path crosses two faces of the same thin surface at x ≈ −0.46 and −0.44 m between steps 45 and 46. A large change also occurs in the reference. Compare against the reference at the same step to distinguish this from a new pop. In Room the red block and the right-hand end of the long white wall are easy to inspect.

### Measurement details

The lab executables read the GPU timestamp queries at the completed frame's fence. Five extra boundaries split lamp requests, tile listing, tile tracing and probe visibility, plus voxel light and border work. The stage sums were checked against each frame's lighting span. Standard builds give the aggregate timing and the `cone_stats` snapshot. No screenshot, statistics readback or per-frame synchronisation was added to timing samples. The separate capture harness wrote the offered RGB8 pixels and path step in place of debug PNG encoding. These temporary instruments are absent from the three commits.

For each of 98 consecutive matched frames (path steps 4–101), compare full-resolution 8-bit luma from the two RGB captures. Report the mean absolute difference, the share over eight levels, and the worst frame. Check high-error regions by eye. The threshold selects frames for inspection. A small average does not clear a local leak. Captures can slow the render loop, so the times in this record come exclusively from the separate GPU runs.

## Measurements

Each entry is mean GPU frame time in ms. Reference and repeat are separate launches of the same executable. The two prototypes each ran once per scene. The [timing table](HYBRID-distant-lamps.csv) also records p95, stage means and end-of-sample counters. No sampled snapshot reported dropped probes or lamps.

| Scene and build | Still A | Sweep A–B | Far B–C | Parked B | Camera |
|---|---:|---:|---:|---:|---:|
| Room · Lamp maps | 2.93 | 4.69 | 4.57 | 2.92 | 2.93 |
| Room · Probe rays | 3.00 | 4.46 | 3.68 | 3.23 | 3.18 |
| Room · Cone emitters | 2.90 | 4.33 | 3.18 | 3.00 | 3.17 |
| Room · Lamp maps repeat | 3.15 | 5.05 | 4.74 | 2.98 | — |
| Sponza · Lamp maps | 8.09 | 23.36 | 23.93 | 9.87 | — |
| Sponza · Probe rays | 9.00 | 22.49 | 19.14 | 11.14 | — |
| Sponza · Cone emitters | 8.00 | 21.82 | 17.90 | 9.52 | — |
| Sponza · Lamp maps repeat | 8.32 | 23.78 | 23.94 | 9.66 | — |

The camera trial keeps Room lamp 0 at (0, 3, 0). Slide the eye from (0, 6, −6) to (0, 6, −16) and back every 120 frames without changing the angles. The small differences in total time need a longer repeat before drawing conclusions. The emitter build retraces on translation.

In Sponza's B–C loop the original tile trace alone took 6.16 ms. The probe trial took it to zero but raised combined lamp requests and probe visibility from 0.10 to 1.63 ms. With the lamp parked, the original tile trace was already below 0.01 ms. The emitter trial saved the tile work while raising cone tracing from 5.15 to 5.24 ms on this small light list. The A–B sweep was less favourable. Its p95 was 25.69 ms with lamp maps, 26.75 ms with probe rays and 25.80 ms with emitters. Neither trial made the slow frames consistently cheaper.

### Matched images

A–B is the captured motion. The last nine frames hold the lamp at B, where the far representation is fully active. The separate B–C timing loop has no corresponding video. Error is measured against the first lamp map run. Values in the three share columns are percentages of pixels differing by more than eight levels. The moving mean weights steps 13–72 equally. The final nine cover steps 93–101.

The [per-frame image measurements](HYBRID-distant-lamps-images.csv) use the RGB to L conversion in Pillow (0.299 R + 0.587 G + 0.114 B, rounded to an integer). Signed differences are trial minus reference, so negative means darker. The percentages count pixels with absolute differences strictly above 8 or 32 levels. The repeat columns compare a second run of the original renderer with the first.

| Scene and build | Moving mean absolute luma error | Moving mean share | Peak share | Peak step | Final nine mean share |
|---|---:|---:|---:|---:|---:|
| Room · Probe rays | 2.166 | 5.016% | 41.526% | 71 | 35.974% |
| Room · Cone emitters | 8.899 | 19.744% | 45.905% | 67 | 41.152% |
| Room · Lamp maps repeat | 0.000 | 0.000% | 0.001% | 31 | 0.000% |
| Sponza · Probe rays | 4.118 | 10.274% | 41.010% | 47 | 14.129% |
| Sponza · Cone emitters | 10.653 | 37.762% | 89.751% | 45 | 38.291% |
| Sponza · Lamp maps repeat | 0.000 | 0.000% | 0.000% | 13 | 0.000% |

- **Room, step 65.** The map shows a long straight shadow under the red block and a rounded one under the blue cylinder. The probe version breaks their outlines into lobes. The cone version replaces both with large dark and bright patches. At step 97 the strip of floor in front of the wall is still wrong. At the near starting position both trials match closely.
- **Sponza, steps 44–47.** The emitter build darkens the foreground before the reference as the lamp approaches the thin surface. After the crossing, compare the white fabric and the strip of sunlit floor. At step 97 the probe version adds bands across the floor. The emitter version loses light on the white surface. All three point lamps use the same selection rule, so the two stationary lamps can also change the picture.
- **Controls.** An older run in a different checkout differed from the new Sponza reference even with matching settings. It was excluded. Use a fresh reference in the same checkout with the same assets, camera and preset. During the emitter capture the headless host paused after path step 48 until a status request woke it. The log shows consecutive steps and present indices. The largest discrepancy precedes the pause. Treat these images as position comparisons, not real-time playback or proof of temporal stability.

Local evidence from the experiment worktree lives under `genos-debug/hybrid/`. Open `index.html` for the image divider, `room.mp4` and `sponza.mp4` for the three-way replays and `photos/` for the full-size stills. Those outputs are ignored by Git. This record and the timing CSV retain the verdict and numbers independently of the local captures.

## Regression check

The cone emitter build failed `leaving_the_world_layer_does_not_switch_off_a_wall_at_once` twice. Moving the Room camera from y = 22.99 m to 23.01 m changed 69 presented pixels by more than one level. The test requires fewer than 60. Both the reference and probe rays passed when replayed on the same GPU. The test isolates a regression at the world layer boundary. It does not identify whether the cause is the deposited light, the change to cone reuse, or their interaction.

Reproduce on each of the three revisions with the same display and driver used above.

```sh
cargo test -p genos-render --test cone_stability leaving_the_world_layer_does_not_switch_off_a_wall_at_once -- --exact --nocapture
```

On the emitter revision, `cargo build --workspace`, all 204 renderer library tests, the two active moving shadow tests and the other four cone stability tests passed. Six measurement cases were ignored by default. No guard or threshold was changed.

## Decision

Keep the direct shadow map for a lamp that can cast a strong visible shadow, including a distant one. The Room lamp at B projects a large shadow onto the visible floor despite a small weight at the eye. The cost of tracing a moving light does warrant investigation. A follow-up should measure individual tiles at the receiving surfaces and test whether fully lit or fully shaded regions can skip expensive refinement. Keep detailed rays around uncertain edges. Check the stopped cost, edge shape, wall leakage and transition on the same paths before considering a change to any preset.
