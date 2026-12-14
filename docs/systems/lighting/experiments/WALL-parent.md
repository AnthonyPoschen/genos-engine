# The remaining glow at the wall and floor

15 December 2026 · RTX 4070 · Vulkan · 1920 × 1080 High · shader experiment

[WALL](WALL-visibility.md) tested whether each sample along a cone was visible. Even a full segment test there left a glow across the wall. Light could still cross the wall when a probe read another probe, and again when a pixel read a probe.

![Original Room camera. The previous test leaves a bright patch near the floor. The added checks keep the corridor lit and the near wall dark.](img/wall-solid.png)

The [renderer integration](WALL-renderer.md) supersedes the temporary buffer layout. The steps below reproduce the original experiment.

## Separate the paths

Room has an open end. To take away the path around it, extend the two walls beyond the floor. Keep the lamp below the tops of both walls. The camera sees part of the lit corridor over the wall, so measure the near side separately. With the lamp behind the wall the direct view there is black. Moving the lamp inside is a positive control for preserving bounce.

- **Parent lookup.** The fast path in `cone_weights.comp` gave the parent a weight of one. A shared cell can span both sides of a wall. Trace one segment between the two probe positions, lifted along the face normal. Skip a blocked parent. With WALL reuse this took the peak in the near-side rectangle from 78 to zero at the reported pose. The parent test alone left a peak of 236. The full WALL test alone still gave 78.
- **Pixel gather.** A blocked probe retained 0.001 of its weight to keep a mesh distance field's surface layer from producing dark streaks. At the floor seam, moving the lamp exposed a thin bright line. Reducing the gap at either end of the visibility ray had no effect. Keep track of which probes an analytic surface blocked as the probe list is compacted. Gather direct lamp candidates as before, then zero those weights for bounce. Keep the mesh fallback.
- **Cascade merge.** The same small fallback applied when reading neighbouring parents. The merge divides by the weight available for each direction. Five close camera positions still had pixels at 1 or 2 out of 255 beyond the initial rectangle. Exclude the blocked probes here as well. No change to the number of bounces, probe update rate or lighting history.

## What to measure

[Still results](WALL-parent-images.csv) use 848 × 688 images. Coordinates are half-open. The original check covers x 270–601 and y 290–425. The wider check covers every column from row 280 to the bottom. The two wall means use x 360–420, y 292–326 and x 480–566, y 278–302. Luma uses Pillow L. Channel peaks use the maximum RGB byte. The black checks apply only to the extended walls with the lamp outside.

[Moving lamp](WALL-parent-motion.csv) uses consecutive 1920 × 1080 frames, x 640–1340 and y 465–660. The parent check alone left nonzero pixels in 87 of 96 frames, peaking at 62. The gather change removed that signal.

With all three checks, the wider region had a maximum RGB byte of zero in all 14 lamp captures (13 positions and a return) and all 31 camera captures. The motion rectangle stayed black for all 96 frames. Zero here means black in the captured 8-bit image at fixed exposure. It cannot establish zero HDR radiance.

In unmodified Room the two wall means went from 38.68 and 17.57 to 3.05 and 1.05. The open end still admits light. With the lamp inside, the means in the bounce view went from 216.82 and 227.83 to 216.79 and 227.83. Across that entire image the mean absolute luma change was 0.033, with a peak of 7.

## GPU time in unmodified Room

[Run data](WALL-parent-times.csv) use the WALL timing path, with 120 frames at rest and 240 moving. These are mean GPU frame times across every timing window for each version.

| Version | Runs | At rest (ms) | Moving lamp (ms) |
|---|---:|---:|---:|
| Stock | 2 | 2.295 | 2.932 |
| Previous reuse | 7 | 2.539 | 3.129 |
| Reuse with all three checks | 4 | 2.601 | 3.241 |

The extra checks averaged 0.062 ms more at rest and 0.111 ms more in motion than reuse alone. Variation between runs exceeded these differences. Other processes were using the GPU during parts of the run. The CSV includes the highest observed SM utilization percentage of another process in each window, with zero when none was observed. No windows were discarded. The weights pass took about 0.041 ms with the checks and 0.040 ms before.

This is evidence for analytic walls in Room at one preset. Check thin and rotated walls, moving partitions, doorways and mesh occluders before generalising. The fixed buffer layout still needs replacing before integration. The renderer defaults are unchanged.

## Replay

Use the [WALL lab and poses](WALL-visibility.md#replay) at `fe0944ad`. For `solid`, take the insert and trace modules from `travel`. In a separate clean shader tree run `git apply docs/systems/lighting/experiments/WALL-solid.patch`. Compile `cone_weights.comp`, `cone_shade.comp` and `cone_fill.comp` with `glslc` and validate with `spirv-val`. Use these three modules alongside the two from `travel`. The [fixed-layout restrictions](WALL-visibility.md#before-enabling-this-in-the-renderer) still apply.

To isolate stages, `link` adds only the parent hunk in `cone_weights.comp` to the travel binaries. `linkonly` and `linkfull` use the same parent change with stock and full trace respectively. `guard` adds the new shade and fill modules to `link`. The diagnostic `hardboth` uses travel plus `wt *= passed;` in place of the minimum weight in `cone_weights` for the weights, shade and fill modules, without the parent test.

1. For `boundwall`, replace the first two calls to `wall` in Room with `wall(-2.0, 5.0, 16.0, 0.4, 3.2);` and `wall(6.0, -2.5, 0.4, 15.0, 3.2);`. Keep all other geometry. At P, wait 160 frames each at lamp positions A, C and A. Capture full, direct and bounce at the first stop, then bounce at the next two.
2. At P, hold each lamp position for 130 frames. Capture full and direct. Use A, (7,1.5,1), (7,1.5,−4), (6.5,1,4), (5,1,5.5), (4,1,6), (3,2,6), (2,1.5,6), (1,1.5,6), (0,1,5.5), (−1,1.86,6), (−3,1.86,6), (−5,1.86,6), A. Then interpolate P to Q in 30 steps including both endpoints, waiting 80 frames before each capture.
3. For continuous motion at P, hold A for 160 frames. Set a 90-frame path through A, (7,1.5,−4), A, (5,1,5.5), (−5,1,5.5), (5,1,5.5), A. Use the lighting lab's `flicker` command with 96 frames, full mode and UI off. Compare raw RGB frames before video compression.
