# Blocking indirect light through Room's walls

15 December 2026 · RTX 4070 · driver 620.85.02 · Vulkan · 1920 × 1080 High

The reported wall was black in the direct view and bright in bounce. The [previous full segment test](RANGE-world-layer.md#the-light-behind-the-wall) blocked most of the leaked light but cost about 1 ms. **Reusing the result of a geometry test brought that cost down to 0.14 ms** at the reported camera position. This is a shader experiment. The renderer defaults are unchanged.

![Columns show the current renderer, full segment check and proposed reuse. Rows show the original view, the close view and bounce with the lamp inside the room.](img/wall-poses.png)

The [follow-up on visibility between probes](WALL-parent.md) isolates the remaining glow at the floor and wall.

## What the GPU did

When a cone samples a group of neighbouring voxels, some faces in the group can be behind a wall. Keep their contribution to coverage. Reject the light of a hidden face. The reference traces from the lifted probe position to each lifted positive-area face that sends light at every coarse level. Checking shapes at just the two ends left the right wall at 77.6 in 8-bit luma. The full check gave 17.6. A wall can cross the middle of the segment.

1. **Filter the list of solids.** The [first shader](WALL-mask.patch) builds 256 half-metre intervals on each horizontal axis around the eye. Four bit masks give the solids that extend into the segment's bounding rectangle. The outer intervals are open ended. Test only the surviving boxes and cylinders, with separate floor and roof checks. Over 128 solids or below 4,096 pixels the test uses the full scene walk. In one Room run this alone cost 0.29 ms extra at rest.
2. **Remember whether a segment was blocked.** The [second shader](WALL-travel.patch) includes the filter. It records up to 63 decisions per cone in two words. The last bit marks a valid record. Count faces in geometry order, even if they are dark, so a change in brightness cannot shift the bits. Reuse only after matching the prior probe, frame, field revision, start, normal, world or screen role, start level and clip volumes. A moving object disables reuse. New or excess paths get a fresh check. The table stores no lighting values.

### GPU frame time

| View | Current (ms) | Full (ms) | Reuse (ms) | Extra vs current (ms) |
|---|---:|---:|---:|---:|
| Room, lamp behind wall | 2.352 | 3.328 | 2.491 | 0.138 |
| Room, moving lamp | 2.978 | 4.095 | 3.114 | 0.136 |
| Room, moving camera | 2.421 | 3.211 | 2.466 | 0.045 |
| Room, moving solid | 2.982 | 3.888 | 3.315 | 0.333 |
| 74 solids, lamp behind wall | 2.567 | 4.428 | 2.980 | 0.413 |
| 74 solids, moving lamp | 3.393 | 6.037 | 3.828 | 0.435 |

[GPU windows](WALL-times.csv) include frame mean, median and nearest-rank p95, plus trace and lighting means. Deltas use the unrounded window values. With the editor closed, we ran the three main variants twice in opposite orders. Each launch used 120 stationary and 240 moving frames. Camera and solid motion each have a single window per version. Desktop activity and different frame schedules limit the precision of small differences. For Room's moving lamp the trace alone went from 0.387 ms to 1.443 ms with the full check and 0.565 ms with reuse. No timing snapshot showed a dropped insertion or compacted probe.

## Checks on the result

At the reported pose, [the two wall rectangles](WALL-poses.csv) averaged 113.97 and 121.68 before the change. The full check gave 17.62 and 38.77, and reuse gave 17.57 and 38.68. With the lamp moved inside, the same rectangles in the bounce view stayed bright at 227.83 and 216.82. The largest difference from the full check in the ten Room stills was one luma level. A full segment check can itself over-darken a sample whose endpoint is buried in a solid. The reference measures agreement with that test. It cannot establish physical accuracy.

- [Continuous movement](WALL-glide.csv) differed from the full check by at most two 8-bit luma levels across 86 aligned frames at 1920 × 1080. Mean absolute error was 0.0078.
- [Movement with holds](WALL-stops.csv) had a mean error of 0.066 and a peak of 70. A second run of the full check against itself reached 0.047 mean and the same peak. Both diverged most just after a stop. These runs do not demonstrate identical frames or isolate the cause of the settling differences.
- [Camera approach](WALL-camera.csv) sampled 31 poses after 14 frames at each. At step 26 a dim floor patch appeared in the full check. Repeating that check against itself gave a peak error of 60 in the same place. With [100 frames at each pose](WALL-settled.csv), reuse differed from the full check by at most one luma level across all poses. The extra wait tests whether the difference persists.

![Camera step 26 with a short wait. Current, full, and reused checks. The centre floor patch disappears when the same full check is repeated.](img/wall-transient.png)

### Testing whether a saved decision is still correct

Apply the [audit patch](WALL-audit.patch) after the reuse patch. It tests each eligible segment against a fresh scene walk and returns the reference result. This deliberately expensive comparison runs separately from timing. On the 276 snapshots labelled `travelaudit` in [the audit log](WALL-audit.csv), all 85,548,700 tests agreed. Of these, 64,039,946 used saved decisions. They include lighting changes, camera motion, a moving block, stopping and resetting it. These are sampled counts, including repeated paths. They do not count unique paths or every frame.

An early version cleared only the valid bit when a path could no longer be reused. A stale low word could then block an open path. The `memoaudit` Room run caught 638,798 extra blocks. Clear both words before filling an invalid record. The `clearaudit` run checks the correction with a fixed eye. The final version checks the clip volumes and probe start so it can also reuse results while the camera moves.

The diagnostic counts appear in `cone_stats` as insert drops for cascades 0–4. Uninstrumented snapshots must first report no drops. For the reuse audit the columns `agree0`, `agree1`, `missed_blocker`, `extra_blocker` and `other` mean fresh agreements, reused agreements, false opens, false blocks and unused. In the earlier `maskaudit` rows the two agreement columns count open and blocked queries. Discard an audit if the unaudited scene has real drops.

## Replay

Use the [lighting lab](VISIBILITY-cascade-shadows.md#replay-and-trial-key) at `c4f71365` with the [Room pose and display settings](RANGE-world-layer.md#reproduction). Stock has no overrides. Apply [full](RANGE-block.patch) to stock for `block`, [filter](WALL-mask.patch) to stock for `mask`, or [reuse](WALL-travel.patch) to stock for `travel`. Use `git apply`, one clean shader directory per variant. Recompile `cone_trace.comp` for full, both `cone_insert.comp` and `cone_trace.comp` for the others. We rebuilt the archived filter, reuse and audit shaders with `glslc`, validated with `spirv-val` and verified byte equality against the test binaries.

- For `columnwall` start from Room. Add 16 rows of two posts centred on x = ±5 m, z = −6 + 1.4i m. They measure 0.42 m square and 1 + 0.5(i mod 4) m high. Add two more at x = −8 + 1.15i m and z = −8 and 12 m, 0.35 m square and 1.6 m high. Use i = 0 through 15.
- Put lamp 0 at A = (7, 1.86375, 6), B = (−1, 1.86375, 6) or C = (0, 2.5, 3). Time A after 140 frames, then a 120-frame loop B–A–B at y = 1.86 m after one warm-up loop. Allow another 64 frames before recording each timing window. For the stills put the lamp at A and C at each pose, with at least 96 frames before each capture.
- Use the reported eye P, the close eye Q = (2.4, 1.6, −2), yaw π, pitch −0.02, and R = (−10, 7, −14), same angles as P. The camera timing uses 240 frames of a 1,400-frame path made of P–Q–P–R–P repeated three times, starting after 64 frames. Time object 0 at P for 120 frames as it moves from (−2, 0, 0) to (2, 0, 0) and back. For the camera images interpolate position, yaw and pitch linearly between P and Q in 30 steps and capture at 960 × 540, including both ends.
- For the motion images at P hold A for 152 frames. Use A–A–B–B–A–A–C–C–A–A or A–B–A–C–A–B–A–C–A–B over 90 frames without looping. Create the output directory under the lab's shots directory before recording. Capture 96 frames in full mode, verify 96 RGB files and align steps 10–95 using the replay step numbers. A successful command alone can leave the frame directory empty.
- To repeat the audit, use `cone_stats` with two frames between requests. Collect 12 snapshots at A, 36 during an A–B–A–C–A loop, then 16 at Q and 16 at (7.5, 2.2, 9), yaw −0.8, pitch −0.24. Repeat in both scenes. In Room also collect 48 on a 240-frame P–Q–P–R–P path and eight after. Add a moving A–C–A lamp and the object loop, collect 32 samples, stop the object at (1, 0, 0) for 12 and reset it for 16.

## Before enabling this in the renderer

The reuse experiment borrows spare space in the two alternating gather buffers at 1920 × 1080 High, shade scale 2, theta 2, five cascades. The indices and checks are specific to that configuration. A different shade scale can overwrite those words. Do not ship this layout. Give the visibility bits an explicit memory budget, verify invalidation on changes to field, settings, scene, allocation and geometry, and test resizing. Check other GPUs, larger scenes, rotated solids and streamed geometry. This experiment addresses analytic solids. It leaves thin mesh visibility and the Sponza curtain open.
