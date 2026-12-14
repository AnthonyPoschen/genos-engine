# How far the world layer can carry bounce

14 December 2026 · RTX 4070 · driver 620.85.02 · Vulkan · 1920 × 1080 High

The stock world layer fades out even when the viewer can still see a whole room. **Extending its reach kept the room lit after an 80 m camera pullback.** Two layouts did that at similar cost. Neither fixed the light leaking through the wall. These are shader experiments on `cbc8563b`. The editor defaults are unchanged.

The [renderer integration](RANGE-renderer.md) moves the two outer blends farther out and tests the editor camera poses. The following results describe the earlier experiments.

## Where the light goes

The world layer samples unseen surface faces. Stock uses 1 m cells near the camera, then 2 m cells. It tests cell centres out to 24 m. The weight of the world layer at a surface fades between 19 and 23 m, measured along the largest axis from the previous eye. Direct lighting and the sun have separate paths.

- [Wide](RANGE-wide.patch) keeps 2 m cells out to 128 m. The weight fades from 88 to 120 m.
- [Four levels](RANGE-tiers.patch) uses the same outer fade. It blends from 1 to 2 m cells at 6–10 m, 2 to 4 m at 18–22 m and 4 to 8 m at 40–44 m. Overlap covers the shift from a face to its cell centre. To agree on which faces update together, the passes group them in 16 m blocks instead of 4 m blocks. This can make a late update more visible. Both versions retain the usual one-in-eight world layer schedule between full refreshes.

![Bounce after pulling back 50 m. Stock on the left is black. The centre uses Wide and the right uses four levels.](img/range-room.png)

Move the lamp to (0, 2.5, 3) inside Room to test useful bounce independently of the leak. At 32 m of pullback stock had zero bounce in the capture. At 80 m both extended versions measured 0.00156 in the capture's whole-image luminance metric. The lit area shrinks as the camera backs away. Even at equal mean luminance the images differ. At 50 m the four-level version loses some colour beside the blocks, and 5,768 pixels differ from Wide by over eight luma levels. [Pullback data](RANGE-reach.csv) gives the sum of absolute 8-bit luma errors against Wide and the pixel count at 848 × 688. Both layouts approximate the light.

## Cost across a 96 m courtyard

![Identical crops. From top to bottom, current reach, Wide, and four levels. Compare the shaded sides of the far pillars.](img/range-yard.png)

| World layer | Stationary GPU ms | Moving GPU ms | Moving face pass ms | Moving trace ms | Moving cascade 0 probes |
|---|---:|---:|---:|---:|---:|
| Current | 4.12 | 7.83 | 0.106 | 1.979 | 19,393 |
| Wide | 4.23 | 8.12 | 0.133 | 2.044 | 23,600 |
| Four levels | 4.18 | 8.20 | 0.146 | 2.036 | 21,361 |

[GPU windows](RANGE-windows.csv) list per-launch means, nearest-rank p95 and a counter snapshot after each window. We timed stock, four levels, Wide, then the reverse. Each launch yielded 120 stationary and 240 moving frames. The moving lamp followed a 120-frame loop. Other desktop GPU work varied. Four levels took 8.37 and 8.02 ms moving, so the 0.08 ms difference from Wide is inconclusive. Four levels saved about half the **extra** probes in the moving snapshot. Neither run measures the cost of streaming a 16 km map.

### Probe keys can run out of range

The same 80,973 cascade 0 inserts failed in every courtyard snapshot. `cone_insert_probe` counts both an invalid key and a failed hash lookup. An [instrumented insert](RANGE-classify.patch) charged invalid keys to the otherwise empty cascade 4 drop counter for this test. All 80,973 moved there. There were no compact drops. These counts include repeated requests for the same cell.

A probe key stores a signed offset from −128 to 127 cells on each axis. A pixel can still request the finer level while blending between levels. [Fit](RANGE-fit.patch) finishes the blend before that finer cell goes out of range. It reserves three cells for rounding and neighbours and accounts for the half-octave blend. In the two courtyard snapshots with Fit alone, and again with Fit plus four levels, no inserts failed.

![Top to bottom, stock, Fit alone, then Fit with the extended four levels. Fit alone leaves the black sides.](img/range-fit.png)

Fit alone changed very little in the still image. The black faces cleared when the world layer reached them. The combined run measured 4.25 ms stationary and 8.07 ms moving. A single run cannot establish a win. Before adopting a layout, move the eye continuously through each blend in a larger scene and test steep camera angles, narrow fields of view, indoor boundaries, a moving blocker and a field rebuild.

## The light behind the wall

![Room at the reported pose. Left to right, direct only, normal rendering, then a full visibility test for each lit coarse sample.](img/range-wall.png)

In the editor's direct view the near wall was black. The light appeared in bounce. The replay used the same lamp position (7, 1.86375, 6) with fixed exposure. A small 296 × 167, 32-sample, four-bounce path reference also left the near side dark. It was a visual check only. The GPU numbers below come from the real-time renderer.

| Coarse sample check | Right wall luma | Left wall luma | Trace ms | Frame ms |
|---|---:|---:|---:|---:|
| Current | 113.9 | 121.6 | 0.28 | 2.33 |
| [Check both ends at every coarse level](RANGE-walls.patch) | 78.4 | 78.8 | 0.73 | 2.85 |
| [Check the segment for every lit coarse sample](RANGE-block.patch) | 17.6 | 38.8 | 1.23 | 3.34 |

These are 48-frame single windows. Mean 8-bit luma comes from the full capture in rectangles (480, 278)–(566, 302) and (360, 292)–(420, 326), excluding the final row and column. An entire segment test also rejects samples when either endpoint sits inside geometry. The reduction establishes sensitivity to visibility. It does not establish correct energy or solve all leaks. Keep this expensive check as a diagnostic. Next test whether a coarse sample near a depth discontinuity can reuse a visibility check while light intensity changes. Compare a lit control on both sides of the wall to catch over-darkening.

## Reproduction

Use the [lighting lab](VISIBILITY-cascade-shadows.md#replay-and-trial-key) on the unmodified renderer at `cbc8563b`. Apply each patch separately with `git apply` in a clean checkout, except for Fit plus four levels, which applies both. Compile world and light for the range changes, insert for the counter split, insert, shade, fill, resolve and light for Fit, and trace for the wall tests. We recompiled the archived patches with `glslc`, ran `spirv-val` and compared the binaries byte for byte with the runs. Use a clean shader override directory for each trial. Old overrides in one reused directory changed the shadow pipeline, so we discarded those measurements.

Use the High preset at 1920 × 1080. Set fixed EV100 −1, disable bloom, fog and reflections and hide the menu. Use `capture` in full, direct and bounce modes. Read `cone_stats` after each timing window.

- Room starts at (−6.27545, 5.6629, −10.02791), yaw 2.4 and pitch −0.33528 radians. Back up along the view direction by 0, 5, 9, 14, 22, 32, 50 and 80 m, then return. Hold at least 44 frames before each still and another 64 before timing.
- For the courtyard, copy Room's three coloured solids. Use a 96 m square floor centred at the origin and 144 walls of size 2 × 1 m in plan, height 3 m. Both horizontal centre coordinates run from −44 to 44 m in 8 m steps. Place point lamps at (0, 4, −10), (0, 4, 26) and (±32, 4, 26), with RGB powers (18, 15, 12), (12, 15, 18) and (18, 12, 8) for both outer lamps. Use (0, 10, −30), yaw π, pitch −0.23. Hold for 240 frames. After the stationary window move the first lamp's x from −12 to 12 and back, wait one loop and then time. Stills use 1152 × 648.

The closest published comparison is [Q-Games' cascaded voxel cone tracing](https://www.gamedeveloper.com/programming/graphics-deep-dive-cascaded-voxel-cone-tracing-in-i-the-tomorrow-children-i-). [Ubisoft's probe volumes](https://advances.realtimerendering.com/s2025/content/Advances%202025%20-%20Raytracing%20the%20world%20of%20Assassin%27s%20Creed%20Shadows.pdf#page=44) illustrate bounded updates across scales. [Visibility-aware interpolation in DDGI](https://jcgt.org/published/0008/02/01/) addresses the separate problem of sharing light across a wall. In Genos the comparable pieces are the world layer, probes placed by visible pixels and sight checks.
