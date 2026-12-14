# Wall visibility in the renderer

15 December 2026 · RTX 4070 · Vulkan

The [first experiment](WALL-visibility.md) checked which coarse faces each cone could see. The [second](WALL-parent.md) found two more ways through the wall. A probe could copy its parent across a partition, and a tiny fallback weight could become the only source of light at a pixel. Those experiments used replacement shaders. The editor now builds all three checks into the renderer.

## Try it in the editor

Run `make editor` on `lighting/cascade-shadows`. Open Room, choose High and leave `cone_cascades.sight_test` on. Put lamp 0 at (7, 1.86375, 6). Look towards the corner from (−6.27545, 5.6629, −10.02791) with yaw 2.4 and pitch −0.33528. The floor on the camera side should stay dark as the lamp moves behind the wall. Move it to (0, 2.5, 3) to see the near side light up. Return it to the first position. Room has open ends, so some light can travel around the walls.

For a repeatable comparison, use fixed exposure EV100 −1, with bloom, reflections and fog off. Check `lighting.cone_stats.field` for the visibility capacity per cascade to confirm the running build includes the change. This reports space reserved, not the number of cache hits.

![The same editor crop before and after integration. The lamp still lights the corridor beyond the wall.](img/wall-editor.png)

## What runs each frame

- **Trace.** Insert builds conservative X and Z bounds for groups of 32 analytic shapes. The outer bins extend to infinity. The mask rejects shapes outside the segment's bounds. The remaining shapes, floor and roof use the scene ray tests. Above 256 shapes or with fewer screen pixels than the table needs (256 per group), the shader uses the full scene check. The [courtyard comparison](RANGE-renderer.md) prompted this change from the initial limit of 128 shapes. Both paths can reuse visibility.
- **Reuse.** Each cone can save 63 blocked bits and one valid bit. The order counts dark faces too, so changing the lamp cannot renumber the tests. A new field, changed scene geometry, changed packed shapes or a missing previous frame forces a refresh. A matching probe must also have the same ray origin, surface orientation and seating. Traced cones still read current radiance. Segments past the bit limit and cones past the allocation get fresh checks.
- **Merge and gather.** With sight tests enabled, skip a blocked parent even when the lookup finds just one. Exclude hidden analytic probes before normalizing bounce weights. Keep their direct lamp candidates and preserve the mesh distance field's pass floor. This change does not address leaks through arbitrary triangle meshes.

## Resolution and storage

The work buffer holds one 32 KiB bounds table. Each cascade reserves two words per cone in each of the two frame buffers, up to the smallest of the cone count, the gather cell count and 524,288. The maximum for five cascades is 40 MiB plus the bounds table. A gather cell costs five words per buffer. Allocating only the cells the shader addresses saves 40 bytes for each omitted pixel across both buffers.

The allocation key includes both dimensions and the shade scale. Divide each axis by the scale and round up separately. A change of aspect ratio with the same pixel count can change the grid. At shade scale 1 there are no savings from the gather grid.

| High resolution | Slots per cascade | Reduction in work buffer size (MiB) |
|---|---:|---:|
| 1280 × 720 | 230,400 | 8.76 |
| 1920 × 1080 | 518,400 | 19.74 |
| 2560 × 1440 | 524,288 | 65.44 |
| 3840 × 2160 | 524,288 | 197.27 |

These are differences in requested buffer bytes from the two layouts, using the reported capacities at High. Driver memory totals include other buffers and allocator padding.

## Image checks

In the unmodified 1280 × 720 editor, the mean luma of the left wall fell from 121.11 to 3.09 out of 255 with the lamp behind it. It stayed at 238.72 with the lamp inside, against 238.87 before. The direct view of that patch was black in both builds. The 1920 × 1080 editor measured 3.06 outside and 238.78 inside. The patch spans x 360–420, y 292–326 in an 848 × 688 reference frame, scaled to the full window and rounded down.

For the [closed corner](WALL-parent.md), use the extended walls and the same camera and lamp positions. Wait 160 frames at each stop. [All eight runs](WALL-live-poses.csv) had a maximum RGB channel value of zero from row 280 down in 848 × 688 captures of the full and direct views outside and the bounce view after returning outside. Moving the light inside gave a peak of 255 in bounce. Render sizes included the four above, 2560 × 1080 and 1357 × 761. The odd size ran at High, Medium and Low. The others used High.

The 1080p moving lamp followed the [same path](WALL-parent.md) through seven points over 90 frames. The lighting tool's `flicker` capture wrote 96 distinct full-size PNGs. In the original rectangle (x 640–1340, y 465–660), every RGB channel stayed at zero on every frame.

## A lamp moving past the top of the wall

In Room on High, set the camera to (6.61944, 20.01812, 38.04828), yaw −0.024 and pitch −0.594. Set lamp 0 to (18.51027, 2.43129, 6), RGB (4.768, 4.768, 4.768). Use fixed EV100 −1.8 with bloom, fog and reflections off. Move only the lamp height.

![The bright patch in the left recess disappears while the corridor stays lit.](img/wall-corner-bounce.png)

At 2526 × 1376, pixel (1053, 580) hit the wall at (−0.777, 1.772, 5.2). Direct light there was zero. The patch survived with just the first bounce. Tagging that bounce by source face and height exposed a wall probe above the 2.6 m wall. When two walls shared a voxel, the first open position could be above the crossing wall. The probe lent light from there to the vertical face below it.

- For a buried wall probe, try the exits within the voxel and prefer one with solid material immediately behind the original face. Keep the first open exit if none has support.
- Above the wall, the coarse lamp map sometimes admitted light past the corner even with the corrected seat. Check the segment from the face to the lamp before adding a positive contribution to bounce. Reuse the analytic bounds from insert. Mesh-only scenes skip this check. The direct shadow map and its soft edge are unchanged.

At each height below, wait 55 frames after moving the lamp. The table gives the peak bounce luma in the recessed wall crop (x 1043–1105, y 561–600 at 2526 × 1376), in display codes. The 720p crop uses the same view rays.

| Height | Before at 2526 × 1376 | After | Before at 1280 × 720 | After |
|---|---:|---:|---:|---:|
| 2.20 m | 26 | 22 | 22 | 19 |
| 2.43129 m | 69 | 23 | 64 | 21 |
| 2.61 m | 132 | 23 | 130 | 22 |
| 3.00 m | 132 | 23 | 130 | 22 |

A 105-frame capture moved the lamp from 2.0 to 3.25 m and back over 100 frames. At (1053, 580), full-image luma ranged from 22 to 125 before and 18 to 21 after. In 45 frames of bounce alone the maximum change between successive frames across the crop was one code. At this stage the full image still showed a brief direct shadow change along the top edge. The two effects can be separated with the Direct and Bounce views.

Run the [presented-frame check](../../../../crates/render/tests/cone_stability.rs) at 640 × 360. It checks for changes inside the bay and requires a lit corridor. On the RTX 4070, disabling the fix raised the maximum change from one code to 46. On lavapipe it rose from two to 44.

```sh
cargo test -p genos-render --test cone_stability raising_a_lamp_past_the_wall_does_not_flash_the_inner_bay -- --exact --nocapture
```

On the RTX 4070 at 2526 × 1376, compare release builds against `7d4f1df5`. Two short runs varied with desktop GPU activity. Repeat with three 600-frame windows per build per case, taking GPU timestamps every frame. Median GPU frame time went from 2.527 to 2.558 ms with the lamp stationary, and from 3.153 to 3.165 ms as it moved up and down over 120 frames per cycle. The respective 95th percentiles went from 3.317 to 3.347 ms and 4.059 to 4.054 ms. Other desktop processes were active during some windows. This measures one lamp in Room.

## Direct light at a grazing angle

Use the same Room camera and lamp path as [the bounce check](#a-lamp-moving-past-the-top-of-the-wall). The first fix removed the patch in Bounce. In Direct, the top three rows of the crop could still flash in single frames. For example, at frame 20 the lamp map showed the face below the top of the wall as lit.

For a front face where the lamp direction has a cosine below 0.1 with the normal, check positive lamp-map samples against the same analytic bounds as the cone trace. Inside a candidate blocker, take the midpoint between the entry and exit along the segment. At that fraction of the way to the lamp, rays to the whole lamp fit inside a ball with the same fraction of the lamp radius. Shrink the blocker by that radius and check whether the midpoint is inside. If so, the whole lamp is hidden. Fade this correction out between cosines 0.05 and 0.1.

The midpoint check can miss a blocker. A partial overlap leaves the soft shadow map in charge. With a positive radius it also leaves the map in charge if the bounds table is unavailable, including scenes with more than 256 analytic shapes. This change does not address the separate problem of shadows on mesh curtains.

The test crops the editor view to 640 × 360 while retaining the original projection scale, steps through 51 heights and reads the presented Direct image each frame. With the grazing check disabled, peak luma below the wall top was 56 codes on the RTX 4070 and 48 on lavapipe. With it enabled, both peaked at zero and the brightest surface elsewhere exceeded 200 codes.

```sh
cargo test -p genos-render --test cone_stability a_grazing_lamp_does_not_flash_below_the_wall_top -- --exact --nocapture
```

### Both fixes together

The largest frame-to-frame luma change in the full 63 × 40 crop over the 105-frame run fell from 102 codes to one. The neighbouring corridor (x 1135–1264, y 565–600) stayed lit. Its mean ranged from 125.5 to 139.8 before and from 126.2 to 139.9 after. At 1280 × 720 the peak bounce in the bay at the reported lamp height fell from 64 to 21.

The [final timing windows](WALL-corner-gpu.csv) compare both fixes against `7d4f1df5` on a single RTX 4070. Use High at 2526 × 1376 with the camera fixed as above. Keep the lamp at 2.43129 m, then cycle between 2 and 3.25 m and back every 120 frames. Measure each condition over three windows of 600 frames each, with GPU timestamps every frame. The percentiles below pool the frames. Some windows overlapped other desktop GPU work. Small differences are estimates.

| Lamp | Median GPU frame before → after | 95th percentile before → after | Median lighting before → after |
|---|---:|---:|---:|
| Stationary | 2.539 → 2.566 ms | 3.334 → 3.363 ms | 2.277 → 2.302 ms |
| Moving | 3.169 → 3.184 ms | 4.191 → 4.269 ms | 2.900 → 2.917 ms |

## Regression check

```sh
cargo test -p genos-render --test cone_stability the_room_corner_blocks_bounce_after_a_resize -- --exact --nocapture
```

The [presented-frame test](../../../../crates/render/tests/cone_stability.rs) extends Room's walls beyond the floor and checks both sides of a lamp move. It starts at 320 × 180 with shade scale 2, resizes to 347 × 195 at scale 1, then switches to scale 4. The outside peak was 0 and the inside peak was 186 at each step. With `--features knockout` and `GENOS_KNOCKOUT=cone_wall_visibility`, the outside peak rose to 118 and the check failed. The separate eight-kilometre check still fails when `cone_face_sight` is disabled.

Run `GENOS_LIGHTING_PRESET=fallback bash scripts/ci-gpu-integrity.sh` under headless Weston with lavapipe for the same resize under Vulkan validation. Inheriting the job's Fallback preset left this test waiting 3,000 frames for a disabled cone field. The validation script now lets only the resize subprocess use the scene's High preset and shade scales. It still requires the 347 × 195 scale 4 marker. The image alone passed with two Vulkan errors. At 347 × 195 the memory allocation had eight bytes of padding beyond the G-buffer, and the clear used the larger size. The statistics readback also needed transfer-source usage on the cone work buffer. Clearing the logical range and declaring both transfer directions removed both errors on the 4070.

## GPU cost in Room

The [timing windows](WALL-live-gpu.csv) compare release builds of `genos-lighting` at `db4873b2` and with the integrated shaders. The table shows mean GPU frame time in milliseconds on an RTX 4070, driver 620.85.02. Each build ran twice per size, with 120 stationary frames and 240 moving frames per launch. The lamp loop went from (−1, 1.86, 6) to (7, 1.86, 6) and back in 120 frames. Use High, the editor pose above, `--headless --menu hidden --gpu-times 1`, and wait for fine records before sampling. The editor was closed.

| Resolution | Still before | Still after | Lamp moving before | Lamp moving after |
|---|---:|---:|---:|---:|
| 1280 × 720 | 1.549 | 1.491 | 2.278 | 2.161 |
| 1920 × 1080 | 2.506 | 2.488 | 3.230 | 3.167 |
| 2560 × 1440 | 3.990 | 4.078 | 4.901 | 4.864 |
| 3840 × 2160 | 8.250 | 7.729 | 8.777 | 8.571 |

At 1080p the moving lamp used 2.877 ms for lighting, compared with 2.944 ms before. The earlier full segment experiment took 4.095 ms per frame moving. These measurements show the integration kept the benefit of reuse. Background GPU activity varied, particularly at 4K. Differences smaller than the spread between launches are inconclusive. No sampled window ended with insertion or compaction drops.

Moving geometry still costs more. One 1080p pass moving the first solid from x −2 to 2 and back took 3.520 ms against 3.121 ms before. A moving camera cost 2.580 ms against 2.383 ms before. Fresh segments matter when a wall can move. Reusing visibility across a changed solid would need a conservative way to establish which rays it can affect.
