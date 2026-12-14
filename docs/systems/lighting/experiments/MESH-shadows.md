# Mesh soft shadows and dense rooms

14 December 2026 · RTX 4070 · driver 620.85.02 · Vulkan · 1920 × 1080 High

**The main Sponza crossing went from 10.74 to 8.87 ms with the same hard shadow, or 10.00 ms with three soft-shadow rays.** The dense room improved most, from 6.31 to 4.07 ms on the farther sweep. These are shader trials against [cached cascade visibility](CACHE-visibility.md) and [shared blocker tests](SOFT-moving.md). Master and the renderer defaults are unchanged.

## Settled Sponza timings

The camera stayed fixed while lamp 1 moved across the atrium. A, B and C are lamp positions at x = −6, 4 and 8 metres respectively. Each cell is the mean and p95 GPU frame in milliseconds. Columns add one change at a time through the specialized hard shadow. The last two start from that specialization and change only the number of rays on an unresolved mesh shadow.

| Lamp | Old hard shadow | Face cache | Specialized hard shadow | Three rays | Four rays |
|---|---:|---:|---:|---:|---:|
| At A | 7.63 / 9.25 | 7.54 / 8.61 | 7.21 / 8.25 | 6.95 / 7.77 | 7.10 / 8.18 |
| A–B–A | 10.74 / 12.48 | 9.22 / 10.05 | 8.87 / 9.90 | 10.00 / 10.86 | 10.26 / 11.23 |
| B–C–B | 10.46 / 11.60 | 9.35 / 10.81 | 8.87 / 10.07 | 9.97 / 10.88 | 10.33 / 11.01 |
| Back at B | 7.25 / 7.87 | 7.40 / 8.44 | 7.11 / 7.99 | 7.12 / 8.10 | 7.15 / 8.08 |

On the crossing the specialized hard shadow saved 17.4% of the frame. Keeping three rays saved 6.9% there and 4.7% on the far sweep. The face pass fell from 1.80 to 0.50 ms. The pixel resolve rose from 1.66 to 2.32 ms. The three-ray version stayed within the 11.11 ms budget on 233 of 240 crossing frames, compared with 173 previously.

Use the [settled windows](MESH-steady.csv) for Sponza. The [initial screen for the control and three-ray version](MESH-windows.csv) gave 10.05 → 9.16 ms on the crossing, but included startup changes. The settled check below uses two moving windows per path in one launch per version. The first stop at A has one stationary window. Desktop GPU activity varied between windows. Small timing differences, especially at rest, need more runs. These figures measure GPU work on one card. They do not establish editor FPS or performance on older cards.

## Mesh soft shadows

The earlier [cascade experiment](VISIBILITY-cascade-shadows.md) resolves a mesh shadow with a centre ray where the probes still leave visibility undecided. We replaced that ray with a fixed spiral of samples across the lamp disc. The radii cover equal areas. The shader saves the number of open rays in the existing visibility byte. It uses the same pattern every frame. No frame supplies a missing sample for the next.

![Floor detail at the hold. From left to right, one, three, four and sixteen rays.](img/mesh-floor.png)

The 16-ray version cost 19.88 ms in a single settled crossing. It is a comparison for the disc sampling only. All four versions still share probe early exits, distance field accuracy and bias. The table uses the [95 settled frames](MESH-quality.csv). The mean error is in 8-bit luma levels. The last two columns count consecutive changes of direction by at least 24 levels in both steps.

| Rays | Mean absolute error vs 16 | Pixels over 8 | Pixels over 24 | Green fabric | Floor |
|---|---:|---:|---:|---:|---:|
| 1, control | 0.487 | 1.453% | 0.536% | 504 | 2,784 |
| 3 | 0.218 | 0.702% | 0.131% | 290 | 2,895 |
| 4 | 0.195 | 0.642% | 0.116% | 312 | 2,966 |
| 16 | 0 | 0 | 0 | 267 | 3,085 |

Three rays reduced the severe errors relative to 16 by about 76%. Four rays reduced them a little more. Both still show separate steps in the narrow bright stripe on the floor. Neither reproduces the smooth edge of 16 samples. On the green fabric, large reversals fell but smaller ones became more frequent. On the upper stone there were no reversals over either threshold. The white cloth still flashed as the lamp passed, with 80,105 large reversals in the control and 79,115 even at 16 rays. These counts include real changes when the lamp reverses. Use them to choose where to inspect the pictures.

![Fabric during the moving lamp pass at one, three, four and sixteen rays.](img/mesh-fabric.png)

For the closest match to the original, keep one ray. The [long replay](MESH-comparisons.csv) had no pixels over eight levels of difference for any of the three hard-shadow optimizations against the control. The shorter startup replay changed 0.125% of pixels by over eight levels for the face cache and 1.175% with specialization. Treat those as unresolved startup differences. They make an image parity claim during streaming premature.

## What the GPU can skip

In Sponza, moving a lamp caused a second expense beyond finding its direct shadow. When lighting a voxel face the shader repeatedly traced the same short paths to nearby world probes. A moved lamp changes the radiance at a probe. It leaves the path from a fixed face to a fixed probe unchanged in a static scene.

The first version, `fullview`, saves a yes or no for each of eight near and eight far corners per face. Six face masks plus one frame stamp cost 28 bytes per voxel, 9.37 MiB here, out of the unused lamp map storage. Each mask has separate validity and visibility bits. The shader reads the current radiance and recomputes the weights. A moving lamp still gets fresh direct visibility every frame. There is no image history, blending across frames or alternating update.

**Reusing a value just because the field revision matched was unsafe.** That version gave 88,023 wrong answers on 122,496,794 hits. Checking the view still left 71,368 errors. Adding a delay left 71,400. The retained trial requires consecutive full updates, an unchanged eye and a stamp newer than the view or field reset. It bypasses reuse with movers, extra fields, analytic geometry or insufficient space. We have not isolated every cause of the earlier misses.

The [GPU checks](MESH-checks.csv) compared all 410,111,704 reused answers with fresh traces and found zero differences. Inverting the saved bit produced 71,576,702 errors in 71,576,702 hits. The specialized version passed another 487,909,942 hits, including a camera trip while a lamp moved. These counts cover eligible paths. The cache disengages during camera translation.

The second version, `thin`, specializes the ray code for the **one thin distance field and zero analytic solids** observed in Sponza. It retains the floor and roof tests. Any runtime version would have to select a different pipeline before those conditions changed. Hardcoding them outside this test could make a blocker disappear.

A separate trial, `gather`, stored another 7.91 MiB of visibility for the half-resolution gather. It keyed each result on a view and field stamp, depth and packed normal. A fresh trace agreed on 1,172,595,243 hits. The gather pass fell to 0.49 ms on one crossing, but the three-ray version took 9.88 ms overall. Prioritize the smaller face cache. The extra cache needs a stronger account of changes in probe placement, projection and field layout before wider testing.

## Why we repeated the pictures

![The same view at startup, after the first crossing and after another hold. The lower row magnifies the green fabric and pillar.](img/mesh-held.png)

The first comparison appeared to show a new dark line on the pillar. We had given the two launches different amounts of time to settle. Repeating the test with the **same control shader on both sides** changed 9.19% of pixels by more than eight luma levels. The lamp path alone could not explain it.

To repeat the control, apply [VISIBILITY-cascade](VISIBILITY-cascade.patch) alone to the clean base for the uncached version, `wide`. Park at A, wait 145 frames after the fine field appears, then start the A–B–A loop. After 194 frames park at A again, wait 104 frames and take a picture. Hold still for another 260 frames and take a second picture. At pixel (506, 130), luma rose from 43 to 146. The probe count reported on the first cascade changed from 12,883 to 15,461. The recorded lights and camera were identical. The same shift occurred with the old cache enabled. Texture detail also increased visibly. This is consistent with [material streaming](../../../../crates/render/src/material_stream.rs). We did not trace individual uploads, so the exact cause of the brightness change remains open.

For a check after motion, run B–C–B for 194 frames, hold B for 294, run A–B–A for 194 and hold A for 104. Hold another 250, move the camera 0.25 m in x for ten frames, return and wait 145. The [held views](MESH-held.csv) compare each stage to the second picture. The fine field can be ready while the image is still changing. Probe counts can also change between visually identical frames. Check the images themselves.

## Dense scenes with analytic solids

The [previous trial](SOFT-moving.md) found every potential blocker in a 32 m cube around a point lamp. If the list filled up, every shaded point went back to walking the spatial grid for each ray. In a room full of posts, many of those blockers are behind the lamp.

Split that cube into four parts in the horizontal plane. Each part extends across both dividing planes by the lamp radius plus one centimetre. A segment from a receiver inside a part to any point on the lamp disc stays inside this overlapping box. Only the solids touching that box can block the segment. Each shaded point picks one list, then uses the existing blocker tests, eight rim rays and six steps to find a boundary.

The four lamps together reserve 512 words at the end of the unused lamp map buffer. With at most 31 packed solids the shader can use the whole scene directly. From 32 through 2,048, each list can hold 31 indices. A full list with another candidate, a distant receiver, an oversized lamp, a missing slot or a larger scene sends the query back to the grid. This experiment measures analytic geometry separately from the Sponza mesh.

| Packed solids | Lamp action | One list per lamp | Four lists per lamp |
|---|---|---:|---:|
| 32 | B–C–B | 4.55 / 5.88 | 3.51 / 3.83 |
| 50 | A–B–A | 4.36 / 5.40 | 3.83 / 4.51 |
| 50 | B–C–B | 5.62 / 6.25 | 4.09 / 4.65 |
| 74 | At A | 3.70 / 4.27 | 3.26 / 3.66 |
| 74 | A–B–A | 4.46 / 5.31 | 4.07 / 4.61 |
| 74 | B–C–B | 6.31 / 7.47 | 4.07 / 4.68 |
| 74 | Back at B | 5.25 / 6.50 | 3.62 / 4.28 |

Each cell gives the mean and p95 GPU frame in milliseconds over two 120-frame windows, reversing launch order. At 74 solids on B–C–B the resolve pass fell from 2.64 to 0.75 ms. Both runs improved. At 32 and 50 solids with a parked light the extra lists gave little benefit. Above 64 solids the prior cache already disables pixel reuse. That explains why making the fallback faster still matters at rest.

![The 74-solid crossing at two positions. One list on the left and four on the right.](img/mesh-dense.png)

We checked 500,674,477 queries against a fresh grid walk across the three scenes. No packed code or decoded visibility changed. The 74-solid scene exercised the grid fallback 16,534,682 times. Its A–B–A movie had a mean absolute luma difference of 0.0055 on the 0–255 scale. No pixel differed by more than eight levels in the 95 compared frames. The long foreground shadow and the thin stripes behind the side posts held their shape.

## Reproduction

Use the [VISIBILITY instrumentation and camera paths](VISIBILITY-cascade-shadows.md#replay-and-trial-key) and [CACHE replay](CACHE-visibility.md#replay) at `426e8148`. Use the atrium checkpoint and the High preset on a private Weston display. Leave scene time running. Set fixed exposure to EV100 −1 and turn off fog, bloom and reflections. Wait for the fine field and at least 145 frames. Sponza reported 350,966 light voxels, one thin distance field and zero analytic solids. Keep the same trace shader within each scene. The 16-sample reference uses the same 0.10 m lamp radius, bias and probe decisions as the other mesh versions.

Apply these incremental patches with `git apply` in disposable checkouts. Use `glslc` and `spirv-val` for each override. Rebuild `cone_lamp`, `cone_map_list`, `cone_resolve` and `cone_fill` throughout, adding `cone_light` for the face cache and `cone_shade` for the specialized and gather trials. Other passes keep the control binaries. Rebuilding from the archived patches reproduced the measured overrides byte for byte.

1. Start from [CACHE-visibility](CACHE-visibility.patch) plus [CACHE-grid](CACHE-grid.patch) for `grid`. For the reference add [MESH-reference](MESH-reference.patch) here. For the four-ray screen change the sample count and decoder divisor from 16 to 4.
2. From `grid` add [MESH-full](MESH-full.patch) for `fullview`. Add [MESH-thin](MESH-thin.patch) for `thin` **only in this Sponza setup**. Alternatively, add [MESH-gather](MESH-gather.patch) to `fullview` for `gather`. Do not combine these branches.
3. Apply [MESH-disc](MESH-disc.patch) to those three hard-shadow variants for `full3`, `thin3` or `gather3`. For `thin4` change the sample count and decoder divisor from 3 to 4.
4. For dense scenes start from [SOFT](SOFT-moving.md#reproduction) through `more` with the limit of 31. Update the corresponding comment from “Four 17-word lists” to “Four 32-word lists” so the patch context matches. Apply [MESH-sides](MESH-sides.patch) for `sides`. Use the same Room camera, lamps and threshold scene as SOFT.

To reproduce `posts` and `busy`, append four walls per index to separate copies of Room. Use zero-based indices from 0 to 9 for `posts` and 0 to 15 for `busy`. The first pair has x = ±5, z = −6 + 1.4i, width and depth 0.42, height 1 + 0.5(i mod 4). The second pair has x = −8 + 1.15i, z = −8 and 12, width and depth 0.35, height 1.6. Register each copy like `debug/scenes/room.scene`.

### Timing and image checks

The initial screen measures A at rest, A–B–A, B–C–B and B at rest. Each loop lasts 120 frames. Allow 64 frames before each 120-frame window and another 100 after parking at B. Read the GPU timestamps with captures and audits disabled. The [individual windows](MESH-windows.csv) include launch labels, minimum sampled GPU clock and the largest sampled activity from another process. The pooled rows use all frames and nearest-rank p95. Every measured window passed the stage sum check. Its statistics snapshot showed zero dropped lamps, insertions, compacted records and lamp map tiles.

For the [settled timings](MESH-steady.csv), wait another 740 frames with the lamp at A. Read two three-frame bursts from the presented image with 110 frames between bursts. Compare the third frames. Require mean absolute luma difference below 0.01 and fewer than 0.001% of pixels changing by more than eight levels. Record the specular pixel and probe counts as diagnostics. All five versions passed with identical luma in both held pictures and 70,916 specular pixels. Wait 64 more frames before starting the same timing protocol, measuring A once, then crossing, far and B twice in a single launch per version. Do not mix the initial windows or [sample-count screen](MESH-screen.csv) into this table.

Keep the same lead-in on both sides of each direct image comparison. For the short replay, run only the first moving window. For the long replay run all four windows then loop A–B–A for another 194 frames. After either lead-in, park at A for 104 frames and follow the 96-frame stop sequence from CACHE. Use 102 consecutive presented frames and align steps 7 through 101 from the replay log. The 16-ray reference for the [settled errors](MESH-quality.csv) uses 890 frames before the first crossing to allow the same material detail to load. It uses the short path after that wait. The first long 16-ray capture stalled after 85 frames. We excluded it and reran the complete capture. The [comparisons](MESH-comparisons.csv) give per-step mean absolute luma difference, percentages over 8 and 24, and the worst 16 × 16 block. The [reversal counts](MESH-turns.csv) use the upper stone and green fabric regions from VISIBILITY, white cloth at (786, 48) sized 420 × 412 and floor at (560, 716) sized 800 × 350. Count a reversal when both consecutive changes have opposite signs and reach the threshold. The whole-frame count uses 6 × 6 block means.

### GPU checks

Read [counter snapshots](MESH-checks.csv) through `cone_stats`. The two sets of five columns are the map counters repurposed only for diagnostics. They count from launch, including warm-up. Compare every hit against a fresh trace.

- Apply [MESH-audit](MESH-audit.patch) to `fullview`, [MESH-thin-audit](MESH-thin-audit.patch) to `thin` or [MESH-gather-audit](MESH-gather-audit.patch) to `gather`. The first three asked columns give tests, hits and mismatches. The face checks also count saved clear paths and report the field count, analytic count, reset stamp, field revision and frame stamp in the listed columns. Add [MESH-negative](MESH-negative.patch) after MESH-audit to invert the saved bit. Early rejected face checks use the third listed column for the thin flag.
- Loop each lamp path, park between them, stop at C, return to B, move lamp 2 to (−4, 4, 1), then move the camera to (−10, 2.4, 1.8), yaw 1.34, pitch −0.1 and back in 96 frames. Repeat the crossing for the face check. In the specialized check keep lamp 1 moving through the camera path.
- Apply [MESH-sides-audit](MESH-sides-audit.patch) to `sides`. Run A–B–A and B–C–B for 128 frames each, with the same stops. The asked columns are queries, code errors, decoded errors, increases on error and peak scaled error. The listed columns count grid walks, zero, one and multiple candidates, then peak packed count.

## Decision

Keep the four blocker lists as the first candidate for dense analytic rooms. Keep the guarded face cache separate so it can be tested without specializing the scene. Three rays are the best next mesh trial for the moving lamp. Check a second mesh scene, camera motion, a rebuilt field and a moving mesh blocker before enabling it. Test a narrow floor shadow and the white fabric separately. Adding more disc samples alone left the flashes visible.

The experiments borrow idle lamp map storage. A combined implementation needs explicit ownership, invalidation on field, projection or setting changes, and a general fallback when an assumption fails. These runs do not measure that combined implementation, a moving sun or a 16 km world.
