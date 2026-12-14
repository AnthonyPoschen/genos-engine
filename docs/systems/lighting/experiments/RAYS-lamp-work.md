# Sharing the rays that find a lamp shadow

14 December 2026 · RTX 4070 · Vulkan · 1920 × 1080 · High · starting from `79ca4720`

The moving lamp got cheaper with the same 21 initial rays per cell, 1,024 tile budget and probe schedule. Direct lighting and shadows still update every frame. No new history or time slicing. The crossing now averages over 90 GPU FPS. The far loop and the slowest frames still miss that target.

| Sponza path | GPU mean ms before → after | GPU p95 ms before → after | GPU FPS before → after | Frames in budget before → after |
|---|---:|---:|---:|---:|
| Parked at B | 6.51 → 6.48 | 7.09 → 7.06 | 153.6 → 154.2 | 398 → 429 |
| Crossing A–B–A | 11.76 → 10.92 | 13.07 → 11.79 | 85.0 → 91.6 | 97 → 296 |
| Far B–C–B | 12.71 → 11.57 | 13.64 → 12.51 | 78.7 → 86.4 | 1 → 125 |

Each comparison pools four 120-frame windows per build, including three alternating pairs. In [RAYS.csv](RAYS.csv) use `repeat-sponza` plus `base-sponza-fast4` through `fast6` against `ready-sponza` plus `ready-sponza-fast2` through `fast4`. P95 here is the 456th of 480 sorted frame times. FPS is 1,000 divided by the mean GPU time. Budgets are 1,000/144 ms parked and 1,000/90 ms moving. The four updated crossing means ranged from 10.87 to 10.94 ms. The far loop still needs 0.46 ms on average and 1.40 ms at p95. Only 62% of crossing frames finished in 11.11 ms. No sampled drop counter was positive. Editor throughput and other GPUs remain unmeasured.

| GPU component | Crossing ms before → after | Far ms before → after |
|---|---:|---:|
| Lighting | 10.62 → 9.77 | 11.57 → 10.43 |
| Lamp map trace | 3.08 → 2.29 | 3.53 → 2.38 |
| Voxel lighting with aprons | 1.90 → 1.86 | 1.88 → 1.87 |
| Five cascade traces | 1.66 → 1.66 | 1.92 → 1.92 |

With only the shadow change, three windows averaged 11.10 ms crossing and 11.80 ms far. The mesh change saved a further 0.18 and 0.23 ms in this comparison. Most of the gain is in lamp map tracing.

In Room, two control windows and one updated window measured 3.43 → 3.26 ms crossing, 3.07 → 2.88 ms with a moving solid, 2.37 → 2.36 ms on the camera dolly and 2.43 → 2.45 ms parked. The small parked and camera differences need more samples before drawing conclusions.

## What took the time

An 8 × 8 tile has 64 cells. Just a few cells can contain the outline of a column. Each such cell used to trace eight extra rays around its silhouette, then halve the two arcs crossing the outline. Threads covering flat surfaces waited. Lowering the initial 21 rays had already hurt shadows in [FRAME](FRAME-cost.md#replay-and-checks). The first question was how much time those later steps cost.

In a diagnostic build a second dispatch ran just before the ordinary lamp trace on the same tile list. It wrote cell words, left the tile versions and refinement flags alone, then let the full shader overwrite the words after a barrier. These are independent 120-frame means in ms on the crossing. Each row ran in a separate process. Cache state, scheduling and compilation differ, so subtracting rows gives only a rough estimate. No diagnostic dispatch was present in the frame timings above.

| Work done by diagnostic shader | Diagnostic | Full trace after it |
|---|---:|---:|
| Initial distances and bounds | 1.22 | 3.22 |
| Also sort, fit planes and classify surfaces | 1.70 | 3.12 |
| Also find the closest opposing pair and halve the interval | 2.08 | 2.89 |
| Also locate and fit the silhouette | 2.83 | 2.82 |
| Full algorithm with only mesh intersections | 2.63 | 2.83 |
| Full algorithm with only analytic intersections | 0.09 | 3.06 |
| Five initial rays | 1.21 | 3.28 |

Two changes survived.

* `44684a22` fills the sample positions once per tile alongside the 9 × 9 corner depths. Each cell that needs an outline reserves one of at most 64 slots. The whole workgroup traces the rings. The owning thread reads its depths in angular order. The two arc searches then run independently and the owner combines their bounds. All 64 threads reach each barrier. The list order cannot change which rays a cell takes. The cost is about 6 KiB more shared memory per group and four barriers.
* `320898c2` removes a second buffer lookup on a march through an empty brick cell. Its table word already indicated that the brick was absent. Store the original coarse distance there, including byte values 0 and 255. Values from 256 up encode a fine brick's absolute word offset plus 256. This also removes one packed byte per cell rounded up to whole words per field. The mesh file, instance stride, distance precision, albedo and emission are unchanged.

## Image checks

![Room controls on the left and update on the right](img/rays-room.jpg)

![Sponza controls on the left and update on the right](img/rays-sponza.jpg)

The left side is the starting build. Rows show replay steps 38, 65 and the frame with the most differences after stopping (85 in Room and 86 in Sponza). The bright patch behind the red block in Room and the distant streaks in Sponza are present on both sides.

Replay the [MOTION path](MOTION-lighting.md#measurement) separately from the timed runs. Match the lamp step in each readback. Grade uncompressed 1920 × 1080 display luma before resizing. During steps 13–72 the largest difference was one code in Room and two in Sponza. After stopping, the 150 ms refinement fade uses elapsed time. Over steps 73–101 the highest number of pixels more than eight codes apart was 670 in Room and 773 in Sponza. Repeating the starting build against itself gave 1,125 and 959. Some local changes during the fade can still be large, up to 172 codes in Sponza. These two runs cannot establish that every stop is identical.

![Straight shadow crop and twofold inset, original above and update below](img/rays-edge.png)

The [straight-edge measurement](MOTION-lighting.md#what-the-pictures-show) gave the same 10% crossing deviation in both builds, 0.538 pixels while moving (left) and 0.549 parked (right). The parked 10–90% width remained 18.65 pixels and the worst one-pixel horizontal jump remained seven codes.

**Isolating the shadow change.** An instrumented build wrote the original two 32-bit cell words and compared both to the new trace before overwriting them on the same dispatch list. The mesh format stayed fixed in this test. A one-bit fault in the comparison caught 960,640 of 960,640 sampled Room cells. At 5, 9, 13, 17 and 21 moving rays, 12 snapshots per path, both paths per scene, the shader change produced zero mismatches across 4,766,144 Room cells and 7,279,168 Sponza cells. These are samples of traced cells, including repeats. The combined change is covered by the replay and packing tests.

[Check the active ray count](../debug-standard.md#cone-traced-cascades-probes) after setting it. An earlier sweep with a pinned High preset was still rendering at 21. The corrected sweep recorded the requested and active values after three frames.

## The remaining Room corner

![Crops with different sources muted, listed in reading order below](img/rays-corner.png)

Use the [MOTION camera and lamp](MOTION-lighting.md#remaining-room-corner), `cone_cascades.view=light`, fixed EV100 −1, bloom, fog and reflections off. After 150 frames read the third of three captures. Count luma above 200 in [645, 715) × [145, 225). This is a lighting view, so compare within this table. Each diagnostic suppresses the emitted bounce and sunlight of selected faces in `cone_light.comp`. Coverage stays in place.

| Crop in reading order | Mean | Peak | Pixels above 200 |
|---|---:|---:|---:|
| Control | 145.05 | 238 | 950 |
| Mute exterior floor | 49.98 | 127 | 0 |
| Mute outward walls | 126.50 | 235 | 833 |
| Mute exterior floor through 0.5 m voxels | 81.17 | 133 | 0 |
| Mute exterior floor above 0.5 m voxels | 125.40 | 237 | 899 |
| Mute the narrow strip described below | 97.11 | 207 | 1 |
| Mute floor at x > 6.205 m | 71.31 | 205 | 1 |
| Mute floor at x > 6.7 m or z > 5.7 m | 131.84 | 235 | 885 |
| Mute floor under the walls | 143.74 | 237 | 924 |

The floor test uses upward faces with normal.y > 0.5 and seat.y < 0.25 m, beyond x = 5.79 m or z = 4.79 m. The strip is 6.205 < x ≤ 6.7 m and z ≤ 5.7 m at levels 2 through 5. The last row restricts the floor test to x ≤ 6.205 and z ≤ 5.205 m. Extending horizon rejection, raising the horizon threshold and limiting voxel size each left over 950 bright pixels.

The updated build without any mutes measured 145.00 mean, 238 peak and 949 pixels above 200. To distinguish the cause, first mute the strip at individual voxel sizes. Then leave it lit and suppress only its contribution to `sent` in the coarse trilinear read in `cone_trace.comp`. Preserve all coverage and weights. The read test uses the same upward face and seat coordinates as the light pass. The probe position is `cone_horizon_at`. The sample point is `at` in `cone_coarse`.

![Testing the voxel size, then which reads carried light across the wall](img/rays-crossing.png)

| Crop in reading order | Pixels above 200 |
|---|---:|
| Updated build | 949 |
| Mute emission below 0.5 m | 922 |
| Mute emission at 0.5 m only | 1 |
| Suppress all reads of that 0.5 m strip | 1 |
| Suppress reads from probes at x ≤ 6.0 m | 1 |
| Suppress reads at sample points x > 6.0 m | 14 |
| Suppress reads from probes at x < 5.8 m | 1 |
| Suppress reads at sample points x > 6.2 m | 479 |
| Suppress reads whose probe-to-seat segment crosses the wall rectangle | 1 |

The last check intersects the segment with x = 6 m and requires z in [−2, 5] and y in [0, 2.6] m, the midplane of this Room wall. With only reads at x ≤ 6 m suppressed, 793 pixels still exceeded 200. The bright core depends on probes inside the room reading exterior floor light through the wall at the first 0.5 m level. Some sample points are already beyond the wall. Clipping only contributions that reach back across the wall from an interior sample point would miss them.

These scene-specific mutes also dim legitimate surfaces. None ships. Next test a local visibility check for suspect coarse reads. Check the lit side, hallway bounce, motion and GPU cost together. [The previous check on every segment](MOTION-lighting.md#remaining-room-corner) cost too much and lost useful bounce.

## Trials and reproduction

The [individual windows](RAYS.csv) use the [FRAME scene paths](FRAME-cost.md) and [MOTION warmup and settings](MOTION-lighting.md#measurement). For each revision use a release build of `genos-lighting` with a private Weston display using `--backend=headless --renderer=gl` and the NVIDIA ICD. Use `--scene sponza --checkpoint atrium --headless --size 1920x1080 --menu hidden --preset high --gpu-times 1` and the same flags with `--scene room` and no checkpoint. Fix EV100 at −1 and disable reflections, fog and bloom. Wait for the fine field. Move the lamp on A–B–A and B–C–B loops of 120 frames each. Wait at least 64 frames per state and 100 more after parking. Take 120 completed GPU timestamps per window. Use the frame time from `GPU_MS` for the whole frame. The temporary timestamp splits used for the CSV break out the lamp trace from tile requests and listing. Component columns overlap. The p95 in each CSV row uses the exclusive sample quantile. No profiler overrides, extra dispatches or raw readbacks ship.

* `base` and `repeat` are the control. `ship` changes the shadow shader alone. `inline` adds the trial mesh layout. `ready` is the final pair. Suffixes beginning with `fast` omit the separate image replay. One preliminary `inline-sponza` capture timed out with 35 frames and was excluded.
* `places` shares ray positions. `mask` uses a bit mask for surface membership. `shared`, `order` and `both` try shared depths, sorted samples or both. Moving depths alone into shared memory increased crossing time to 12.03 ms.
* `ring` and `ringplaces` distribute the perimeter rays. `twinplaces` and `twinmask` also split the two arc searches. `lean` combines two local loops but gave no reliable advantage. `flatten` specializes the single-mesh case. `defer` reads the old separate coarse byte early. Neither matched the final layout.

Run `cargo test --release -p genos-render --lib mesh_field::tests` for packing. The original layout failed the new coarse byte and level albedo checks. Check the presented image with the existing `cone_moving_shadow`, `cone_stability` and `gate_presented` tests. On this machine the NVIDIA queue could not present to the pixman display. Switching the private Weston display to GL let all 18 active cases across these suites, specular, shader definitions and loops run and pass. All 210 renderer library tests passed. The Vulkan validation gate passed on lavapipe with the existing device-limit allowance. Its legacy `gpu_frame` process exited 101. The separate RTX 4070 run failed the same 8 of 19 legacy cases by name as both archived [MOTION](MOTION-lighting.md#verification) builds.
