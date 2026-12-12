# Cutting the cost of a moving lamp without reducing its samples

12 December 2026 · `lighting/frame-cost` · based on `02ec25d1`

Keep every shadow ray and GI update. Three changes made Sponza cheaper during motion. None adds history or changes a preset. The largest gains came from how the shaders read memory. The small Room scene benefited less. Parked timings were mixed.

## What changed

1. **Coarse bricks** (`29cf0692`). The sparse field stored its padded 10 × 10 × 10 bricks in a 32 × 32 atlas rounded up to complete slabs. A single slab held 1,024 bricks and cost about 102 MiB. The shader actually reads a linear storage buffer. Put each padded brick in one contiguous range, preserving the voxel order inside it and the one-voxel border. The CPU atlas stacks bricks along z with one brick in x and y. An empty field retains one placeholder brick. The GPU can now calculate the offset from the slot and local coordinates alone.
2. **Mesh distance field** (`6b835717`). Branch on whether a brick is present before computing the eight-sample trilinear distance and gradient. Previously both that result and the coarse distance were calculated before selecting one. The distance formula, hit threshold and march stay the same.
3. **Shadow edge fit** (`3c8b2ca8`). Keep the same 21 initial samples on High. When a cell contains two surfaces, search only pairs on opposite sides. Visit set bits from low to high to preserve the order of tied distances. At 21 rays this tests at most 110 pairs instead of 441. The mask needs one bit per ray. Revisit it if the maximum rises above 32. The refinement rays and line validation are unchanged.

## GPU evidence

RTX 4070, 1920 × 1080 High, Vulkan on a private headless Weston display. These are whole GPU frame times in milliseconds, excluding capture and CPU work. [Individual windows and stage timings](FRAME-cost.csv) include the failed ideas. The first table uses the original 120-frame window per case. There are two Sponza controls. The range shows their means. Each candidate has one window per case in this comparison.

| Scene and motion | Original mean | Combined mean | Original p95 | Combined p95 |
|---|---:|---:|---:|---:|
| Sponza, across the atrium | 21.83–22.32 | 17.45 | 23.62–24.11 | 19.18 |
| Sponza, distant | 22.38–22.94 | 18.26 | 24.35–25.18 | 21.02 |
| Sponza, parked at end | 9.20–9.26 | 9.26 | 10.01–10.15 | 10.24 |
| Room, across the room | 4.88 | 4.64 | 5.92 | 5.59 |
| Room, distant | 4.96 | 4.62 | 6.05 | 5.46 |
| Room, parked at end | 2.85 | 3.15 | 3.61 | 3.96 |

Sponza's distant lamp took 6.52 ms in tile tracing, 4.47 ms tracing cones and 4.86 ms lighting voxels including their borders in the first control. Combined these stages took 4.79, 2.64 and 4.24 ms respectively. The stages are subsets of frame time. The parked Room result warrants a quiet repeat. The candidate was 0.30 ms slower in this parked sample.

| CSV trial | Isolated change | Sponza cross / far mean, ms | Decision |
|---|---|---:|---|
| base | Unmodified lighting | 21.83 / 22.38 | First control |
| faces | Loop over set bits of the active voxel face mask | 22.29 / 22.74 | Removed. No saving in voxel time. |
| adaptive | Stop at four corners and centre if their depth range is below the separation threshold | 22.00 / 22.47 | Removed. Floor detail changed without a clear speedup. |
| upper | Alternate the probes in cascades 2–4 by world cell when the usual trace period is one | 21.13 / 22.10 | Removed. Stale illumination at the crossing. |
| pack | Contiguous coarse bricks | 20.56 / 20.01 | Keep. Cone time dropped by about 1.8 ms. |
| lazy | Read fine mesh distances only for populated bricks | 19.85 / 19.63 | Keep. Tile tracing fell to 4.73 ms in the distant loop. |
| pairs | Search only opposing shadow samples | 22.21 / 21.73 | Keep for lower shadow work. Total difference in isolation is small and mixed. |
| plain | Contiguous bricks and conditional reads | 19.05 / 19.67 | Control for the pair search |
| together | All three retained changes | 17.45 / 18.26 | Branch candidate |

**Limits.** Desktop GPU load varied. The later 240-frame run A recorded 24.96 → 19.70 ms across the atrium and 32.67 → 20.74 ms at distance. It overlapped development work and severe host memory pressure. The repeat was stopped partway through B. Those windows are labelled a and b and excluded from the headline calculation. During a live capture the last log line could be incomplete. In three windows the stage records were matched back to the completed logs, checking the entire sequence against the matching GPU frame times. The initial still measurement can include the end of field loading. Prefer the parked measurement for settled costs. No conclusion about older GPUs, editor FPS or moving geometry follows from these timings.

### Where the parked Room time went

A second look at the same 120 parked frames separates the cone timestamps from the remainder of the lighting interval. Each column gives a mean in GPU milliseconds. Trace is included in the cone interval. Display work is included in the interval after cones.

| Trial | Whole frame | First to last cone timestamp | Trace | After cones to end of lighting |
|---|---:|---:|---:|---:|
| base | 2.852 | 1.788 | 0.486 | 0.635 |
| pack | 3.010 | 1.796 | 0.502 | 0.784 |
| plain | 3.145 | 1.886 | 0.578 | 0.828 |
| together | 3.152 | 1.905 | 0.593 | 0.816 |

Of the 0.300 ms increase, 0.181 ms came after the last cone timestamp and 0.117 ms fell inside the cone interval. The median cone interval went from 1.724 to 1.768 ms. The timestamps locate the change but cannot distinguish a shader regression from competing GPU work. The [repeat in both orders](BRICK-lookup.md#gpu-measurements) measured 3.09 → 3.05 ms for these two builds. The mean slowdown did not repeat.

## What the images showed

We captured a separate pass from start to end and held the lamp there. Compare steps 13–72 by lamp position. The far loop was timed separately. For the combined changes in both scenes, the moving mean absolute luma difference was below 0.001 on an 8-bit scale. In each moving frame, the percentage of pixels differing by more than eight levels rounded to 0.0000%. Check small regions as well. After stopping, new stationary shadow tiles can fade in over 150 ms of wall time. At step 85 the Sponza difference above eight levels reached 0.095% of the frame. The two controls also differed after stopping, up to 0.049%. In Room, the peak after stopping was 0.178% at step 84. The left wall differed in brightness. The patchy floor near the back wall and jagged edge near the camera were visible in both builds. Comparing by step alone cannot isolate the cause of every post-stop difference.

The [image table](FRAME-images.csv) compares each variant with its own scene’s first control. Each row gives mean absolute error in 8-bit luma, percentage above eight levels and worst mean absolute error in an aligned 16 × 16 block. Use Pillow RGB to L for luma. Whole-frame measures cover every pixel. The block scan excludes the last eight rows. Frames were matched using the recorded path step and consecutive present indices. Compare the long shadow under the red cube in Room at 65 and the arch and floor of Sponza at 47. At 85 the peak Sponza difference is concentrated by the base of the blue curtain and the edge of light on the floor. At 97 it has largely disappeared.

Two rejected shortcuts illustrate why the average is insufficient.

- At step 19 adaptive sampling changed a small patch on the floor near the planter. The worst 16 × 16 region differed by 44.6 luma levels on average. Similar corner depths do not prove an interior free of fine geometry.
- At step 47 the alternating upper cascades left the arch and floor bright for another frame. 23.98% of pixels differed by more than eight levels. Direct lighting and shadows still ran every frame. The smaller mean saving does not warrant the delay.

In this renderer one lamp edit refreshes every world probe and bypasses kept cones for four frames. Voxels receive the previous probe values, including bounce from other surfaces. A distance check against the current lamp misses both its former influence and that indirect path. The existing steady world schedule already rotates one eighth of the blocks. We left it intact. [Majercik et al., section 6](https://jcgt.org/published/0010/02/01/paper-lowres.pdf) classify probes by proximity to geometry. Here the world layer already starts on surfaces. That criterion alone cannot tell whether a lamp edit reaches them.

## Field size and world extent

`lighting.cone_stats.field` reports the bytes prepared for the four field buffers, rounded down to MiB. It excludes other allocations and overlapping replacement fields.

| Scene | Coarse bricks | Original MiB | Combined MiB |
|---|---:|---:|---:|
| Room | 324 | 102 | 33 |
| Sponza | 1,539 | 236 | 186 |
| Room plus four objects 16 km apart | 484 | 265 | 211 |

The sparse scene adds one `solid("square", x, z, 1.0, 0.4, 0.4, 0.4, 0.8, 1.0)` at each combination of x and z equal to ±8,000 m. Keep the original floor and camera. This measures the cost of empty distance. It does not exercise continuous terrain, streaming, or a camera traverse. At 0.5 m voxels, an eight-voxel brick spans 4 m. A 16 km square needs about 4,000 × 4,000 entries per vertical slice at that level alone. The dense lookup over the bounding box accounts for most of the remaining growth. The [world plan](../../world/plan.md#w6-large-scale-lighting) still needs bounded residency. A sparse lookup would need separate validation for shader cost, missing entries and seams.

## Replay and checks

Use the reference revision and this branch in the same checkout with the Sponza LFS assets present. Run one job at a time with adequate memory headroom. Build `cargo build --release -p genos-lighting`. Run the two scenes separately.

```sh
target/release/genos-lighting --headless --menu hidden --scene room --size 1920x1080 --preset high --gpu-times 1 --out genos-debug/cost/room
target/release/genos-lighting --headless --menu hidden --scene sponza --checkpoint atrium --size 1920x1080 --preset high --gpu-times 1 --out genos-debug/cost/sponza
```

Unpause time, fix EV100 at −1, turn bloom, fog and reflections off and verify `lighting.get_settings`. Wait for the fine field in `lighting.cone_stats` and warm it before measuring. The CSV records the probe and lamp drop counters sampled at the end of each window. Values stayed at zero. A run marked fast samples only the two motion paths.

| Scene | Camera position, yaw, pitch | Lamp index | A | B | C |
|---|---|---:|---|---|---|
| Room | (0, 6, −10), 3.141593, −0.42 | 0 | (0, 3, −5) | (0, 3, 6) | (4, 3, 6) |
| Sponza | (−13, 1.8, 0), 1.570796, 0 | 1 | (−6, 6, −0.4) | (4, 6, −0.4) | (8, 6, −0.4) |

Park at A, loop A → B → A over 120 frames, loop B → C → B over 120 frames, then park at B. Discard at least 38 frames after each switch and 100 extra at the last stop. Collect the next full loop of GPU timings. Read only completed lines. Match each frame to the reported GPU span and check that the component sums agree. The lab builds added five temporary timestamp boundaries to separate lamp work and voxel passes. A standard build provides `GPU_MS frame` and `lighting.cone_stats.pass_ms` with grouped lamp work.

For the image run, hold A for 104 frames. Use the seven path points A, A, 20%, 40%, 60%, 80%, B over 72 frames without looping. Record 102 frames via `capture.flicker`, full view without the UI. The local capture harness saved raw RGB and path steps. The lab instrumentation is absent from the branch. Local videos `genos-debug/cost/room.mp4` and `sponza.mp4` replay steps 9–101 at 15 fps. The first two columns compare the reference and combined changes. Sponza adds the rejected alternating trial.

Run `cargo test -p genos-render --lib room_field_fits_in_one_upload`. The original field needed 107,480,392 bytes against a 67,108,864-byte upload budget. The test requires both fine and coarse bricks. Run the existing `cone_stability`, `cone_moving_shadow` and `cone_specular` suites on a hardware Vulkan display for the presented-frame checks.

The workspace build and all 205 renderer library tests passed. On the RTX 4070, the moving shadow, stability, specular, shader define and shader loop suites passed all 13 active checks. One manual measurement is ignored by default. Weston required the GL renderer for this driver. A headless Pixman display could not present any Vulkan frame. These checks do not cover an entire 16 km traversal or explain the existing wall glow.
