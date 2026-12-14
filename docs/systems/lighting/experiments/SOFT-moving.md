# Sharing blocker tests across a moving soft shadow

14 December 2026 · RTX 4070 · driver 620.85.02 · Vulkan · 1920 × 1080 High

**The moving lamp behind the Room wall took 3.25 ms per GPU frame, down from 5.32 ms with [cached visibility](CACHE-visibility.md).** The shadow kept all eight rim samples and all six steps that locate the edge. The saving came from finding which solids could block the light once per shaded point. This is a shader experiment. The renderer on master is unchanged.

![Three moments during the Room sweep. Each row shows the previous grid walk on the left and the shared list on the right.](img/soft-steps.png)

## Where the time went

A moved lamp invalidates its own cached visibility. In the old path, every ray that refines a shadow then walks the same spatial grid independently. In a first screening run we skipped those walks and tested all ten Room solids directly. The frame fell from 5.35 to 3.99 ms. Rejecting distant solids once per shaded point took that to 3.22 ms. The repeated runs below measure the latter version.

The table compares filtered lamp maps from [VISIBILITY](VISIBILITY-cascade-shadows.md), the cache with its camera grid check, and that same cache with shared blocker tests. Each cell gives the mean and 95th percentile of the whole GPU frame in milliseconds. Each Room result pools three 120-frame windows from separate launches. [Full GPU data](SOFT-windows.csv) includes individual windows, timing by pass, map tile counts, GPU clocks and samples of activity from other processes.

| Room | Filtered maps | Cache | Cache + shared tests |
|---|---:|---:|---:|
| Still at A | 2.86 / 3.40 | 2.91 / 3.46 | 2.76 / 3.35 |
| Lamp crosses the wall, A–B–A | 3.80 / 4.54 | 3.36 / 4.17 | 3.10 / 3.67 |
| Lamp moves behind the wall, B–C–B | 3.73 / 4.46 | 5.32 / 6.17 | 3.25 / 3.82 |
| Parked at B | 2.75 / 3.30 | 2.87 / 3.38 | 2.92 / 3.47 |
| Red block moving at B | 3.14 / 3.58 | 3.46 / 4.10 | 3.06 / 3.69 |
| Red block moving at A | 3.15 / 3.71 | 3.02 / 3.59 | 2.90 / 3.43 |
| Camera moving at A | 2.71 / 3.31 | 2.97 / 3.68 | 2.79 / 3.39 |

Behind the wall, pixel resolve went from 2.615 to 0.615 ms. That accounts for 2.00 of the 2.07 ms saved. All three launches agreed on the size of the win. Their frame means were 5.30, 5.30 and 5.36 ms with the cache, then 3.20, 3.28 and 3.27 ms with the shared tests. The new mean was 39% below the cache and 13% below the filtered maps. Parking at B cost 0.05 ms more than the cache, within the spread of the runs.

**Sponza showed no consistent benefit.** Mesh field scenes use the existing centre ray. They still pay for any effect of the added code on the compiled shader. The crossing rose from 9.86 to 10.11 ms, while B–C–B fell from 10.72 to 10.59 ms. The crossing met the 90 FPS GPU budget in 231 of 240 frames before and 224 after. Each scene ran twice per version on an active desktop. Keep the old shader for mesh scenes in a future integration and measure it separately.

## Which rays can share the search?

For an analytic scene, expand each solid’s axis-aligned bounds by the lamp radius plus 1 cm. Intersect the segment from the lifted surface point to the centre of the lamp with those bounds. A sampled ray runs toward a point on or inside the disc and ends short of the centre distance. Its offset from the centre segment stays within the radius. The mask may keep extra shapes, including when a direction is nearly parallel to a face.

For each sample, test the floor and roof as before. Use the same box, turned box or cylinder intersection and the same bias and end distance on the remaining solids. Stop at any hit. Fall back to the grid if the segment or padded lamp can leave the active volume. No pixel borrows a neighbouring pixel’s result. The probe rays, visibility encoding, cache rules, sun and bounce are unchanged. There is no additional frame history.

## How far it scales

The first version (`beam`) accepts at most 16 solids in the entire scene. The second (`near`) keeps this path for small scenes. For 17 to 2,048 packed solids, it builds a list for each of the first four lamps every frame in the existing map list dispatch. It keeps solids that meet a cube extending 16 m from the lamp on each axis. Four lists occupy 272 bytes in the unused cache header. A lamp outside these slots, a receiver or aperture outside the cube, a missing scratch allocation or a list overflow sends the query back to the grid. The third version (`more`) raises both the direct and local limits to 31, using 512 bytes. The all-ones word stays reserved for fallback.

The extra tests used the same lamp and camera near the origin. The table gives mean / p95 GPU milliseconds for B–C–B. Each version had two 120-frame windows, except the last test which had one window per version.

| Scene | Packed solids | Grid | Limit 16 | Limit 31 |
|---|---:|---:|---:|---:|
| Sparse | 60 | 5.25 / 6.21 | 3.47 / 4.06 | — |
| Remote | 108 | 5.29 / 6.25 | 3.49 / 4.12 | — |
| Crowded | 18 | 5.34 / 6.24 | 5.30 / 6.23 | 3.48 / 4.18 |
| Crossing the list limit | 32 | 5.38 / 6.39 | — | 4.35 / 5.62 |

At 108 solids the cache stops reusing results because it can track only 64. Even with that limit the shared search reduced the parked frame from 5.07 to 3.08 ms. [Remote frames](SOFT-remote.csv) differed by over eight luma levels at 0.0024% of pixels on average. The distant walls were almost 16 km apart. This tests the effect of extra packed solids on a local view. The camera never travelled across that distance.

In the crowded scene, all 114,367,092 queries with the 16-entry list used the fallback. With the longer list, all 114,674,912 used the direct path. In the last scene the lamp moved far enough for 22 extra walls to enter and leave the local cube. This forced the 31-entry list to overflow mid-sweep. The audit counted 47,639,576 fallback queries out of 117,396,615. All results matched. The [matched sweep](SOFT-threshold.csv) showed no difference above 24 luma levels. The relatively high p95 is a reason to avoid relying on a single list for a dense area.

## What changed on screen?

In the behind-wall sweep, stops and reversals, the foreground shadow kept the same outline and softness. Across 95 matched frames **zero pixels differed by more than eight luma levels** between the cache and the shared tests. Smaller differences remained. The mean absolute error was 0.012 on a scale of 0 to 255. A second run of the cache alone gave 0.014. During the crossing, the share above eight averaged 0.00035%, concentrated in one frame by the left wall. See the [per-frame measurements](SOFT-differences.csv).

[Frame-to-frame reversals](SOFT-reversals.csv) count opposite changes in consecutive frames where both steps reach the threshold. In the foreground floor crop behind the wall, reversals of 24 levels or more went from seven to six. The control repeat had seven. Motion still produces small fluctuations in both versions.

![Frames 70 to 72 around the largest moving block difference. Each row shows the grid, a second grid run and shared tests.](img/soft-peak.png)

The red block and green bounce below it varied between launches. On average 0.054% of pixels differed by over eight levels, compared with 0.088% in the control repeat. The worst frame reached 0.790% versus 0.708% in the repeat. The frames do not establish identical final images. The shadow decisions can be checked separately.

## Checking the actual visibility

A separate diagnostic shader reran the original grid calculation at the same point for every fresh analytic pixel query. It compared the encoded result and decoded visibility. It also counted uses of the fallback and masks with zero, one or several candidates. These [cumulative counters](SOFT-checks.csv) exclude cache hits. Their snapshots report the preceding completed work. Never add snapshots from the same run.

Across all seven positive runs, 1,135,931,100 queries used shared tests and 162,006,668 used the fallback. All matched the reference.

The Room sequence compared 215,489,712 queries, with zero mismatches. A second run compared 404,863,579 more while turning the block, moving it with the lamp, passing the lamp close to the floor and moving the camera with the lamp. Again there were zero mismatches. As a negative control, clearing the first set bit from each mask changed 67,407,536 of 108,954,137 results. The comparison can detect missed blockers. It cannot detect a shared error in the shadow model. Direct intersections may also disagree with the grid at grazing cell boundaries because the walker steps 1 mm into the next cell.

## Reproduction

Use the [CACHE setup](CACHE-visibility.md#replay) on `426e8148`, including the instrumented lighting debug binary, fixed EV100 of −1, unpaused scene and disabled fog, bloom and reflections. Use `git apply` in a disposable checkout. These patches are incremental.

1. Apply [CACHE-visibility](CACHE-visibility.patch) followed by [CACHE-grid](CACHE-grid.patch) for `grid`. Use the [filtered control](VISIBILITY-filtered.patch) on a separate clean base for `quadramp`.
2. Add [SOFT-beam](SOFT-beam.patch) for `beam`. To repeat the screening test with all solids, replace the loop that constructs `bits` with `return (1u << scene.occ_count) - 1u;` after the volume check.
3. From `beam` add [SOFT-near](SOFT-near.patch) for `near`. Change `VIS_LIMIT` from `16u` to `31u` in `cone_common.glsl` for `more`.
4. For diagnostics only, apply [SOFT-audit](SOFT-audit.patch) to `beam` or [SOFT-near-audit](SOFT-near-audit.patch) to `near` or `more`. Add [SOFT-negative](SOFT-negative.patch) after SOFT-audit to force misses. Read the two five-word map counters through `cone_stats`. The first reports queries, code errors, decoded errors, increases in code on error and maximum absolute decoded error scaled by 65535. The second reports grid walks, zero, one and multiple candidates, then peak packed count. We rebuilt `cone_lamp`, `cone_map_list`, `cone_resolve` and `cone_fill` with `glslc`, ran `spirv-val` and matched the measured binaries byte for byte for all eight versions including diagnostics and the negative control.

In Room, rotate the launch order from grid, beam, quadramp to beam, quadramp, grid and then quadramp, grid, beam. Use the [same paths](VISIBILITY-cascade-shadows.md#replay-and-trial-key) for each action. Move the red block at B before moving it at A. For Sponza reverse the order of grid and beam for the second pair. Each launch supplies one 120-frame window per action after warm-up. The p95 uses nearest rank. No captures or diagnostic counters run during those windows.

For the lamp movies follow the [CACHE stop sequence](CACHE-visibility.md#replay) once between A and B, then in a separate launch between B and C. Use matched steps 7–101. Compare luma at individual pixels. The floor crop spans x = 460–1539 and y = 812–1059. For the red block at B, compare steps 7–94 against beam frames one index earlier and repeat frames at the same index. Both runs matched the block’s left and right bounds within the red mask exactly.

For the main counter check, run each lamp loop for at least 128 frames, park between loops, stop at C and return to B. Move the block for 121 frames, stop at x = −2, jump to 2, reset and run the camera loop. In the second check turn the block to 0.67 rad at (0.2, 0, −1.8), move the lamp B–C–B, then turn the block to 1.35 rad and move it from x = −2 to 2 and back at z = −1.7. Reset it, loop the lamp between (1, 0.22, −1) and (0, 0.06, 4), then move the camera from z = −10 to −13 and back during B–C–B. Allow a full 120-frame cycle per action. The negative control uses shorter windows and checks for detection only.

To reproduce the larger scenes, copy `examples/stress/scenes/room.rhai` and append walls of width 0.6, depth 0.5 and height 1.8. Register each copy like `debug/scenes/room.scene` in a scratch checkout. Use zero-based indices.

- Sparse and remote add 48 and 96 walls respectively at x = 28 + 2 × (i mod 12), z = −4 + 2 × floor(i / 12). Both add walls at x = ±7998 and z = 0.
- Crowded adds eight walls at x = 10, z = 1.5 × i.
- Threshold adds 22 walls at x = 18, z = i − 8. Use the same B–C–B movie as Room for this scene and remote.

## Decision

Keep the shader changes on the experiment branch. The next test should bound the search by the cells crossed by the light rays in dense scenes. Measure how often the list fills, check near-parallel rays at cell boundaries, and compare the tail of the frame times with several moving lamps. Use the mesh build as a separate control. This trial does not establish performance for mesh soft shadows, sun shadows, 4K or older GPUs.
