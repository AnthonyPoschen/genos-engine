# Can cascade probes replace point lamp maps?

14 December 2026 · [base 426e8148](https://github.com/AnthonyPoschen/genos-engine/commit/426e814882c24c11e6e90e0d99388e2bd8ef42f2) · RTX 4070 · Vulkan · 1920 × 1080 High

**Keep the prototype for further tests.** Cascade 0 can supply visibility for all the point lamps in these scenes if pixels also trace rays where the probes lack detail. The prototype removes the lamp map trace. It improves moving lamp times and reduces flicker on the green fabric. Stationary lamps cost more. Mesh scenes still have hard shadow edges. The default renderer stays unchanged.

## What the probes missed

![Room at lamp step 65. Filtered lamp maps on the left, blended probe visibility in the centre and the final prototype on the right.](img/visibility-floor-check.png)

At step 65 the blue cylinder casts a scalloped shadow when pixels interpolate a single visibility ray per probe. The red block loses its straight edge. These errors resemble the [distant lamp trials](HYBRID-distant-lamps.md). This time every point lamp followed the new path, at every distance.

![Green fabric at step 21. Filtered maps, blended probe visibility, then the final prototype.](img/visibility-fabric-check.png)

The middle image barely flickers because it lights the back of the curtain. Its mean brightness is 86.9, compared with 51.3 on the left and 48.0 on the right. Counting pulses alone rewards this error.

## How the final prototype works

1. Keep the existing cascade probes, target lists, sun, GI cone traces and bounce. Set the number of mapped point lamps to zero. Keep the indirect dispatch setup so it writes zero lamp map work.
2. Each eligible cascade-0 probe shoots a thin ray to each target lamp. Use the same analytic intersections and mesh distance fields as the lamp map tracer. A ray that comes close to a mesh may miss a blocker that covers part of the probe's footprint. Mark grazing hits and hits close to the probe as uncertain too.
3. Pass the result through the existing gathered visibility value. Clear and blocked probes write 1 and 0. Uncertain probes write 0.875 or 0.125. Round this value for the probe's bounce contribution. Use the unrounded blend for the direct lighting decision.
4. Evaluate lamp distance and angle at each pixel. A blend between 0.005 and 0.995, or a possible moving blocker, triggers a pixel ray. Use the result for both direct diffuse and direct specular lighting. A surface facing away from the lamp receives no direct light from it in this trial, even on two-sided materials.
5. Where the scene has no mesh fields, test four extra directions around the lamp from probes that still appear certain. For a pixel that needs refinement, test eight points on the lamp rim. For a split rim, estimate the open direction and bisect the boundary six times to approximate the visible fraction. Mesh scenes use a single centre ray for refinement.

This adds no history, reprojection or delay to direct lighting. The GI cones alone do not resolve a thin shadow. The design shares the probe layout and the visibility calculation for bounce. It still spends work on direct rays.

## How often does a pixel need a ray?

In diagnostic runs we checked all eligible front-facing pixel and lamp pairs against a ray from the same pixel. The [counters](VISIBILITY-counts.csv) cover 11 equally spaced positions from A to B in Sponza. A false light passes through a blocker in the ray test. A false shadow hides light that the ray accepts. These tests share the field, bias and lamp lists. They cannot detect errors common to both paths.

| Probe test | Pairs tested | Refined | False light | False shadow |
|---|---:|---:|---:|---:|
| Probe disagreement only | 34,670,643 | 7.8% | 185,723 | 37,043 |
| Narrow clearance check | 34,713,516 | 34.7% | 13,607 | 19,419 |
| Wider clearance check | 34,670,643 | 54.0% | 308 | 10,090 |

The wider check is the mesh rule used in the final prototype. It kept more detail at extra cost. Totals vary slightly with the probe lists. The counters used the idle map statistics slots in separate shaders. The timed builds used the ordinary counters.

## Why the lamp radius matters

![Room at step 97. Filtered maps on the left, an early version with a staircase in the centre and the final probe test on the right.](img/visibility-room-check.png)

After the lamp stops behind the wall, probes can agree about the lamp centre even when part of the lamp disc is visible. The early version cut off the soft edge across the floor. Testing four offsets at 1.65 times the lamp radius removed the staircase. At steps 93–101 the share of pixels differing by over eight luma codes from testing the rim at every eligible pixel went from 7.90% to zero. That control checks the selection rule. It uses the same approximate rim test.

The new shadow is softer. In the [straight-edge check](MOTION-lighting.md#what-the-pictures-show) its 10–90% width grew from 10.43 to 19.41 pixels at step 65, and from 18.64 to 24.75 at step 97. The largest horizontal one-pixel jump in the moving crop fell from 19 to 5 codes. In the [exterior lamp test](STEADY-lighting.md#the-floor-lit-the-wrong-side-of-the-wall), both versions left one pixel above 200 in the original corner crop.

## What changed in motion

![White fabric as the lamp crosses it. Filtered maps on the left and cascade probes with pixel rays on the right.](img/visibility-white-check.png)

The green curtain and the stone above it became steadier. A bright patch still cuts a sharp, angular outline across the white fabric. In Room, the shadow tracked the moving red block. Matching the block’s left edge across the two recordings required a one-frame offset. Its mean horizontal offset after alignment was zero across 56 steps.

| Sponza region | Reversals of at least 8 codes, filtered → cascade | At least 24 codes |
|---|---:|---:|
| Upper stone, pixels | 45 → 0 | 0 → 0 |
| Green curtain, pixels | 5,742 → 39 | 221 → 27 |
| Full frame, 6 × 6 blocks | 7,186 → 2,208 | 1,234 → 1,013 |

A reversal is a rise then fall or a fall then rise over three consecutive images. Both changes must reach the threshold. These counts include real shadow motion. They measure how often a viewer could see a pulse. They cannot tell us whether a shadow is physically correct. In Sponza, the final version differed from tracing a centre ray at every eligible pixel by over eight luma codes on 0.38% of pixels on average during movement. The two versions share the same mesh representation and face test.

## GPU time

The reference includes an experimental four-cell filter and a smooth depth comparison on mesh receivers, on top of the base revision. All arrows run from this filtered reference to the final prototype. Values are whole-frame GPU milliseconds on the same desktop. Each row pools three runs of 120 frames per version. The final column counts frames at or below 11.11 ms, the GPU budget for 90 frames per second. Presentation and CPU time are outside these measurements.

| Scene and action | Mean ms | 95th percentile ms | Within budget out of 360 |
|---|---:|---:|---:|
| Sponza, still at A | 6.45 → 7.22 | 6.90 → 7.62 | 360 → 360 |
| Sponza, A to B and back | 10.96 → 9.88 | 11.86 → 10.43 | 250 → 358 |
| Sponza, B to C and back | 11.48 → 10.51 | 12.43 → 11.04 | 53 → 346 |
| Sponza, parked at B | 6.74 → 7.87 | 7.19 → 8.28 | 360 → 360 |
| Room, still at A | 2.61 → 2.80 | 2.84 → 3.01 | 360 → 360 |
| Room, A to B and back | 3.57 → 3.16 | 3.91 → 3.74 | 360 → 360 |
| Room, B to C and back | 3.52 → 4.83 | 3.86 → 5.32 | 360 → 360 |
| Room, parked at B | 2.60 → 4.72 | 2.80 → 5.14 | 360 → 360 |
| Room, moving object | 3.08 → 2.80 | 3.41 → 3.00 | 360 → 360 |
| Room, moving camera | 2.56 → 2.70 | 2.98 → 3.10 | 360 → 360 |

In the Sponza crossing, tracing the lamp maps fell from 2.182 ms to under 0.001 ms. Work at the probes rose from 0.038 to 0.323 ms and the pixel resolve rose from 1.152 to 1.866 ms. The frame saved 1.08 ms overall. The sun took 0.132 ms on both paths to three decimals. Its existing field and selective rays stayed in use.

With a stationary lamp the reference can reuse its maps. In Room at B the wall casts a broad soft shadow. The pixel resolve now takes 2.376 ms instead of 0.311 ms. This accounts for nearly all the extra 2.12 ms. The prototype still allocates map storage. Every timed prototype snapshot reported zero map tiles requested or traced. Neither version reported dropped lamps, inserts or compacted records.

[GPU windows and pass times](VISIBILITY-windows.csv) give means in ms, nearest-rank frame p95 and counts for each launch and the pooled frames. Tile counts come from the statistics snapshot after each window. Blank pooled tile counts have no corresponding snapshot.

## Replay and trial key

Apply either the [filtered reference](VISIBILITY-filtered.patch) or the [cascade prototype](VISIBILITY-cascade.patch) separately to a clean copy of the base with `git apply`. Both patches are archived here solely for reproducing this experiment. We recompiled the affected shaders with `glslc`, validated them with `spirv-val` and compared the binaries byte for byte with the ones used for the runs. The lab loaded these shaders into an instrumented lighting debug build. The per-pass timestamps and diagnostic counters came from the lab.

- Start with the [FRAME scene setup](FRAME-cost.md#replay-and-checks). Use the atrium checkpoint in Sponza. Leave scene time running. Set fixed EV100 to −1 and turn off fog, bloom and reflections. Wait for the fine field records. Test the two versions in alternating order, starting with the prototype in the first and third pair. Capture images separately from timings.
- Sponza uses camera `(-13, 1.8, 0)`, yaw 1.570796, pitch 0. Move lamp 1 of three along x from −6 (A) to 4 (B) to 8 (C) at y = 6 and z = −0.4. Room uses camera `(0, 6, -10)`, yaw 3.141593, pitch −0.42. Move lamp 0 from `(0, 3, -5)` to `(0, 3, 6)` to `(4, 3, 6)`.
- For timings, loop each out-and-back path over 120 frames. Wait at least 64 frames before each window and an extra 100 after parking at B. For object and camera tests, return the lamp to A. Move object 0 from x = −2 to 2 and back in 120 frames. Reset it and move the camera from z = −6 to −16 and back in 120 frames.
- For images, return to A after the first crossing and wait 104 frames. Run a 72-frame path through A twice, 20%, 40%, 60%, 80% and B. Capture 102 consecutive presented frames with `capture.flicker`. Check the replay step against each frame number. Convert RGB to 8-bit luma with Pillow. Use steps 12–72 for 6 × 6 block means and 9–101 for individual pixels. The upper stone starts at (1420, 360) and spans 66 × 30 pixels. Green fabric starts at (1324, 492) and spans 96 × 216. Its mean uses steps 9–72. The ledges follow [STEADY](STEADY-lighting.md#repeat-the-picture-checks).
- The [image measurements](VISIBILITY-images.csv) include a single 120-frame crossing per trial for screening. Use the repeated windows above for timing comparisons. Image errors compare each trial with the filtered reference at matched steps. MAE is mean absolute luma error. The percentage columns count pixels with an error above the indicated threshold, averaged over the stated steps.

| Trial | What it tested |
|---|---|
| `quadramp` | Filtered reference |
| `voxel` | Existing unmapped lamp path for every lamp. It produced 37,331 strong full-frame reversals in Sponza. |
| `probe` | Interpolate thin probe rays. Scalloped shadows and light on the back of the curtain. |
| `mixed`, `full` | Refine disagreements and movers, or trace all eligible pixels to the centre. |
| `narrow`, `clear` | Two mesh clearance thresholds. The wider check missed fewer blockers. |
| `disc8`, `disc16` | Fixed disc samples. The soft edge had visible bands. |
| `ring`, `every` | Estimate the visible disc from the rim at selected pixels, or at every eligible pixel in Room. |
| `soft` | Estimate mesh softness from ray clearance. Some areas became too dark. |
| `wide` | Final trial. Use the wider mesh check and test probe offsets in scenes without mesh fields. |

## Decision

Keep the renderer unchanged. Probe agreement can miss a blocker. Refinement helps but the wide check still needs a ray for about half of the eligible Sponza pairs. The choice between hard and soft shadows currently depends on whether the scene has any mesh fields. That would produce a visible change if a mesh appeared in an otherwise analytic scene. We tested one GPU, one lamp in Room and three in Sponza. These runs do not establish the cost of many lamps or coverage across a 16 km world.

Next, measure whether stationary regions can reuse visibility while a moved light or blocker invalidates just the affected regions. Keep the same shadow shape during movement and after it stops. Check the stop and restart frames, the broad Room shadow and the bright patch on the white cloth before considering a change to the renderer.
