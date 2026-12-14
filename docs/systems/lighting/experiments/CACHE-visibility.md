# Reusing point lamp visibility

14 December 2026 · RTX 4070 · driver 620.85.02 · Vulkan · 1920 × 1080 High

The [previous experiment](VISIBILITY-cascade-shadows.md) replaced lamp maps with probe rays and selective pixel rays. In Room, a lamp behind the wall cast a broad soft shadow. Tracing the rim at the same pixels every frame was expensive. We tested whether reusing the same visibility result could recover the cost without changing the shape of the shadow.

## GPU time

**With the lamp parked behind the Room wall, caching recovered 92% of the time lost to the new shadow calculation. In Sponza at B it recovered 99%.** Recovery is the time saved by caching divided by the original gap between the uncached trial and the filtered maps. Sponza’s 0.02 ms residual is smaller than the variation between runs.

Each row runs from **filtered maps → uncached cascades → cached cascades**. These are whole-frame GPU times. The last column counts frames inside the 90 FPS GPU budget of 11.11 ms. [Individual launches and pass times](CACHE-windows.csv) include all three windows, the pooled means, medians, nearest-rank p95 and the available GPU activity samples. All three builds ran again after the driver upgrade.

| Scene and action | Mean ms | 95th percentile ms | Within budget out of 360 |
|---|---:|---:|---:|
| Sponza, still at A | 6.75 → 7.57 → 6.67 | 7.73 → 8.42 → 7.69 | 360 → 360 → 360 |
| Sponza, A–B–A | 11.85 → 10.36 → 9.79 | 13.73 → 11.50 → 11.02 | 97 → 302 → 346 |
| Sponza, B–C–B | 12.31 → 11.23 → 10.45 | 13.99 → 12.59 → 11.54 | 11 → 165 → 311 |
| Sponza, parked at B | 7.19 → 8.50 → 7.21 | 8.07 → 9.72 → 8.18 | 360 → 360 → 360 |
| Room, still at A | 2.73 → 3.00 → 2.83 | 3.22 → 3.53 → 3.35 | 360 → 360 → 360 |
| Room, A–B–A | 3.72 → 3.24 → 3.32 | 4.29 → 4.10 → 4.16 | 360 → 360 → 360 |
| Room, B–C–B | 3.74 → 5.08 → 5.35 | 4.31 → 5.84 → 6.39 | 360 → 360 → 360 |
| Room, parked at B | 2.65 → 5.07 → 2.85 | 3.13 → 5.84 → 3.38 | 360 → 360 → 360 |
| Room, block moving at B | 3.24 → 5.03 → 3.35 | 3.77 → 5.92 → 3.98 | 360 → 360 → 360 |
| Room, block moving at A | 3.19 → 2.96 → 3.03 | 3.70 → 3.56 → 3.52 | 360 → 360 → 360 |
| Room, camera moving | 2.77 → 2.86 → 2.90 | 3.44 → 3.56 → 3.63 | 360 → 360 → 360 |

The pixel resolve accounts for most of the savings. At Room B it fell from 2.55 to 0.43 ms. In Sponza at B it fell from 2.19 to 1.16 ms. The cache also kept other lamps usable while one moved. Room has a single lamp. Its broad moving shadow still needs all the expensive rim work. The B–C–B loop rose by 0.27 ms against the uncached version. The camera test cost 0.04 ms more on average.

## Which part paid for itself?

The [screening runs](CACHE-trials.csv) used one 120-frame window per action. The first version (`exact`) stored a full world position and normal per pixel. The second (`twin`) used the fixed camera and depth instead and added probe reuse. Both invalidated every light when a solid moved. The measured version (`region`) tests the bounds of moving solids.

To isolate each kind of reuse, we repeated the stationary poses without the intermediate moving loops. In `probeonly` we disabled pixel storage by clearing the eligible mask after recording probe availability. In `pixel` we disabled probe lookup by setting its lane mask to zero.

| Reuse at B | Room mean ms | Sponza mean ms |
|---|---:|---:|
| World probes only | 4.95 | 7.83 |
| Pixel rays only | 2.74 | 7.19 |

The pixel cache alone got close to the full result in these single runs. A high probe hit rate by itself did little for the expensive floor shadow. Small timing differences between these runs and the full series are inconclusive.

## What we stored

- **Probes.** Find the previous cascade-0 probe by its world cell, level and face. Require the same position and normal. Match each lamp by scene index within the previous target list. Copy its visibility only while the lamp and the blockers along that path remain valid. Recompute the target list and bounce lighting.
- **Pixels.** The probe blend still decides which pixels need a ray this frame. At those pixels, reuse an exact ray outcome only when the camera, projection, viewport, depth and packed normal still match. A camera change disables pixel reuse. No searches in the previous image, interpolation between frames or accumulation of colour.
- **Encoding.** Each pixel stores the original depth and normal and one word for four lamp slots. One byte can represent a centre ray, a count of visible rim samples or any boundary after six bisections. We decode the same visibility function on a hit and a miss. We still calculate the lamp angle, distance, colour, material response and specular contribution each frame.
- **Invalidation.** A moved light loses its slot for that frame. Clear that slot before the first reuse after the lamp stops. Changes to the field, lamp radius, count or a skipped frame invalidate all slots. For moving analytic blockers, take the enclosing box of the old and new bounds. Expand it by twice the lamp radius, the receiver lift and 1 cm. Discard a cached segment that could cross it. Test even hidden pixel slots to avoid leaving a shadow after the blocker moves away.

This arrangement uses the two existing probe tables. The pixel data and header occupy 23.73 MiB of the unused lamp map allocation at 1080p. The experiment keeps the full allocation. It caches the first four scene light indices. In Sponza the sun takes index zero, leaving room for the three point lamps. Other point lamps still trace. The shader bypasses caching with over 64 analytic blockers, when map storage is disabled or when the cache exceeds its fixed capacity of about 3.87 million pixels. There is no per-frame CPU readback in the cache algorithm.

## What the checks caught

A separate instrumented build traced every reused shadow again. The [diagnostics](CACHE-checks.csv) compare point lamp visibility before applying the material or GI. The last two columns count differences through the preceding frame. The audit uses the ten unused lamp map tile counters. Read the five requested counters for pixel tests, hits, wrong hits, hits on light 1 and prior errors. The traced counters give the equivalent probe data. In the grid audit the fourth traced counter gives the number of grid changes. The earlier columns describe one snapshot each.

- At Room B, 630,771 of 630,771 eligible pixel rays reused visibility. With the block moving at B, 535,012 of 683,026 still hit. While the camera moved, pixel hits fell to zero. World probes could still match.
- In the Sponza crossing, 969,650 of 1,450,229 pixel rays reused a result. None came from the moving lamp. This is why the cache can help even when one light is moving.
- No reused value differed from a fresh trace in the recorded Room and Sponza audits. Disabling both movement checks caused 86,074 wrong pixel hits and 2,486 wrong probe hits in one Room crossing snapshot. This control establishes that the check can catch stale shadows. It cannot detect an error shared by both tracers or a missed decision to refine a pixel.

## Motion and image quality

![Four steps of the Room light crossing, stopping and restarting. Each pair shows uncached visibility on the left and cached visibility on the right.](img/cache-stop.png)

The long foreground shadow followed the lamp on both sides. We saw no new jump in softness when the lamp stopped or restarted. In the Room lamp replay, an average of 0.0025% of pixels differed by more than eight luma levels. In the camera test it was 0.0096%, with no pixel over 24. In Sponza it was 0.159%, compared with 0.231% for a repeat with the cache off.

![Three steps around the largest image difference with the moving block and the lamp at B. Each row shows the uncached render, an uncached repeat and the cache.](img/cache-block.png)

The moving block produced the largest uncertainty. The shadow moved with it, but the red face and green bounce on the floor can differ between runs. At B, 0.096% of pixels differed by more than eight levels on average, versus 0.055% in a repeat without caching. The worst frame reached 0.83% versus 0.38%. The exact visibility audit did not find a stale ray. It does not rule out visible variation elsewhere in the pipeline.

[Reversal counts](CACHE-reversals.csv) use the [previous luma test](VISIBILITY-cascade-shadows.md#what-changed-in-motion). The upper stone stayed at zero reversals of eight levels. Strong green curtain reversals went from 374 to 371, with 374 in the repeat. Smaller reversals rose from 604 to 646, with 526 in the repeat. The white fabric still has a hard bright patch. These paths include a return trip, so counts do not compare directly to the earlier one-way capture.

## Replay

Use a clean copy of [426e8148](https://github.com/AnthonyPoschen/genos-engine/commit/426e814882c24c11e6e90e0d99388e2bd8ef42f2) and one patch per build. The [filtered maps](VISIBILITY-filtered.patch), [uncached cascades](VISIBILITY-cascade.patch) and [cached cascades](CACHE-visibility.patch) are independent. For the diagnostic build apply [the audit](CACHE-audit.patch) on top of the cache. Apply [the deliberately broken control](CACHE-negative.patch) on top of that to verify the check. Use `git apply` in a disposable tree. We compiled the four overrides for each cache build with `glslc`, ran `spirv-val` and compared the results byte for byte with the shaders in the runs.

Use the [VISIBILITY setup](VISIBILITY-cascade-shadows.md#replay-and-trial-key), including the instrumentation, lamp positions, unpaused scenes and fixed exposure. Add a second Room object test with the lamp at B before returning it to A. Each of the three launches per build and scene supplies 120 frames per action after warm-up. Rotate the launch order from uncached, cached, filtered to cached, filtered, uncached and then filtered, uncached, cached. The series ran on an active desktop and kept all windows. Timing excludes capture and the diagnostic counters.

For images use 96 frames through A, A, midpoint, B, B, B, midpoint, A, A. Capture 102 consecutive RGB frames separately. Align the lamp captures by replay step and compare steps 7–101. For the red block use the same path pattern with x = −2 and 2, once with the lamp at (0, 3, 4) and once at B. For the Room camera use z = −10 and −14 with the lamp at B. Align by the red block bounds over frames 7–94. The cached recordings needed shifts of zero, −1 and −2 frames respectively. The bounds matched exactly after alignment. The comparison uses a fixed offset throughout each recording.

## Limits and next decision

The main table and pictures use the same `region` shaders. A review found an extra condition for large worlds. The [analytic blocker grid](../../../../crates/render/src/occ_grid.rs) moves in steps with the camera. A blocker near its boundary can appear or disappear even when the probe, lamp and geometry stay fixed.

In a separate trial, apply [the grid check](CACHE-grid.patch) on top of the cache. It invalidates the stored values on a change to the analytic grid origin, cell size or dimensions. For diagnostics add [the grid audit](CACHE-gridcheck.patch) on top of that pair. The camera loop recorded 11 additional grid changes and no stale hits. The guarded run at B measured 2.73 ms in Room and 7.12 ms in Sponza. We exercised the invalidation path without testing a blocker exactly on the grid boundary.

Keep this as an experiment. The evidence favours reusing the costly pixel rays under a fixed view. For a moving player, first test a camera crossing a grid boundary with a distant blocker and several independently moving lamps. Profile the single moving soft shadow separately. This trial does not solve that cost. It also leaves the sun unchanged and does not establish behaviour at 4K, in a 16 km world or with many active lamps.
