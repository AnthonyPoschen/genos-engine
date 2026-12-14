# Lamp shadows, wall leakage and GPU time in motion

14 December 2026. The starting point was `2a3c8558`. High keeps 21 lamp rays, 1,024 tiles, the 2 × 2 gather grid and the existing probe update schedule. There is no new temporal reconstruction or change to the direct and shadow update rates.

## What the pictures show

![Shadow on the Room floor during motion and after stopping, before above and after below](img/motion-edge.png)

**Shadow edge.** In Room the red block casts a straight shadow on the floor. The top row shows teeth in both the moving frame (left) and the parked frame (right). Sampling the neighbouring cell's silhouette at the cell border and interpolating back to the receiver put a triangle at every seam. Evaluate the line at the receiver and clamp the change to zero at the limit of its reach. Ignore a neighbour from a stale lamp version. Simply extending the line without a limit left black flecks beyond corners.

The inset under each crop doubles the pixel size. At step 97 the standard deviation of the row at 10% of the dark-to-light transition fell from 2.98 to 0.55 pixels. Mean 10–90% width went from 20.48 to 18.65 pixels. The largest horizontal one-pixel jump fell from 26 to 7 luma codes. Measure x = 860…1059, search rows 705…1054 for the largest mean increase over ten rows, then normalize each column by its first and last five rows in the 50-row band about that edge. At step 65 the deviation fell from 1.87 to 0.54 pixels. This measures the teeth on one straight edge. It cannot certify every contact or curved shadow.

![Closed wall at 8 km with the original above the updated renderer](img/motion-wall.png)

**Closed wall.** Each pair of rows shows direct light then the full image. Left to right, the camera is 1.5, 3 and 6 m from the wall. Three faults needed separate checks.

* At 8 km the small ray step past a grid face could round back onto that face, leaving a bright stripe on the floor. Subtracting the grid origin before the step removed the stripe. At 3 m, 8,815 pixels in the centre exceeded eight luma codes in direct view. Now the whole direct image is black.
* A face borrowed light from a probe in the same coarse cell even when a wall separated them. Checking visibility on this path costs about 0.25 ms in the moving Sponza scene. The bright patch at the wall base at the origin fell from a peak of 212 to 33 in the close view.
* At 8 km a dotted line still peaked at 234 at 3 m. All the nearby probes could be blocked. Normalizing the pass floor then gave them full weight again. Keep their lamp targets for direct lighting. Skip the pixel's bounce from a level if analytic geometry blocks every path at that level. The mesh fallback remains for folds of cloth. Removing the targets as well made dark pinholes on the lit side. The updated peak at 3 m is 41.

A control moves the lamp to the camera side. The automated test uses the presented image at 320 × 180 with legacy output. It measured 1 behind and 199 in front. Knocking out face visibility raised the blocked value to 129 on lavapipe. The 1080p sweep matters because the dotted line missed the smaller frame.

```sh
cargo test --release -p genos-render --lib light_dispatch_covers_each_surface_once_in_record_order
cargo test --release -p genos-render --test cone_stability a_wall_blocks_lamp_and_bounce_at_eight_kilometres -- --exact --nocapture
GENOS_KNOCKOUT=cone_face_sight cargo test --release -p genos-render --features knockout --test cone_stability a_wall_blocks_lamp_and_bounce_at_eight_kilometres -- --exact --nocapture
```

The last command should fail at the blocked-light assertion. To reproduce the higher resolution sweep, use this Rhai scene. For the origin control translate just the floor, walls, light and camera by (−8000, 0, 8000). Keep the three marker solids in place.

```rhai
floor(8000.0, -8000.0, 16.0, 16.0);
wall(7996.0, -8000.0, 8.0, 0.16, 2.6);
wall(8004.0, -8000.0, 8.0, 0.16, 2.6);
light(8000.0, 1.3, -7999.3, 4.768, 4.768, 4.768);
solid("square", -8000.0, -8000.0, 1.0, 0.4, 0.4, 0.4, 0.8, 1.0);
solid("square", -8000.0, 8000.0, 1.0, 0.4, 0.4, 0.4, 0.8, 1.0);
solid("square", 8000.0, 8000.0, 1.0, 0.4, 0.4, 0.4, 0.8, 1.0);
```

Use yaw 3.141593, pitch −0.55 and eye (8000, 1.5, −8000 − distance). Draw 100 frames per pose. Read the third of three consecutive captures. The centre is the rectangle [550, 1370) × [300, 1060). For the lit control set the lamp z to −8001.2. Use the same exposure and display settings as the motion test below.

## GPU work

The original light pass launched a thread for every interior voxel of every brick. For Sponza that was (3,171 + 1,539) × 512 = 2,411,520 invocations. The field builder appends one index per occupied voxel after the fine headers. The fine masks yield records in order, so a fine invocation already knows its record address. Coarse indices skip padding. Original voxel identities still drive sun updates. The indices and dispatch counts swap with the field. There is no frame-by-frame CPU scan.

Sponza submits 350,966 surface voxels before workgroup rounding, including 232,883 fine records. Two counts and the indices cost 1,403,872 bytes. The field went from 186 to 187 MiB rounded down. The apron copy is separate. A trace also skips face reads for coarse voxels without a seat. The field test checks record order, coarse interiors, empty aprons and the coarse-only startup field. The mesh distance sampler uses an unsigned bounds comparison, rejecting negative coordinates in the same test as coordinates beyond the far edge.

## Measurement

Use the [FRAME paths and camera poses](FRAME-cost.md) on an RTX 4070 at 1920 × 1080 High under headless Weston. Fix EV100 at −1 and disable bloom, fog and reflections. Warm the fine field, then take 120 timestamped frames per path after at least 64 warmup frames and 100 more after parking. Capture images on a separate replay. The [individual windows](MOTION.csv) report whole GPU frame time, median, p95 and component means in milliseconds. The component columns overlap. Field includes faces and aprons. Trace includes the five cascade traces. Temporary timestamp boundaries split these components in both builds. Display, CPU, recording and editor overhead are outside the GPU FPS estimate.

The Sponza entries below use the median of three 120-frame means per revision. The range includes all three. Rates are reciprocals of the selected mean. A change in desktop load affects these numbers. The earlier [FRAME](FRAME-cost.md) runs were on a different day, so the control here was rebuilt and measured in this session.

| Sponza path | Before ms | Updated ms | Updated range ms | GPU FPS before → updated |
|---|---:|---:|---:|---:|
| Parked at B | 6.87 | 6.32 | 6.30–6.33 | 146 → 158 |
| A to B and back | 13.34 | 11.12 | 11.12–13.42 | 75 → 89.9 |
| B to C and back | 14.10 | 11.72 | 11.70–11.82 | 71 → 85 |

The 144 FPS parked target held in these samples. The 90 FPS motion target requires at most 11.111 ms. The fastest crossing mean was 11.116 ms and the slowest repeat reached a p95 of 17.58 ms. The distant loop still misses the target. One Room window each gave 3.42 → 3.33 ms crossing, 2.42 → 2.38 ms parked, 3.05 → 3.01 ms with a moving solid and 2.36 → 2.32 ms on a camera dolly. Those small differences need more samples before claiming a speedup.

| Sponza crossing, first paired windows | Before ms | Updated ms |
|---|---:|---:|
| Whole GPU frame | 13.34 | 11.12 |
| Lighting | 12.20 | 10.00 |
| Voxel lighting including aprons | 3.41 | 1.85 |
| Cone tracing | 1.97 | 1.59 |
| Lamp map tracing | 2.91 | 2.73 |
| Gather | 0.85 | 0.81 |
| Resolve | 0.70 | 0.71 |

No sampled probe or lamp drop counter was positive. The target machine is a single discrete GPU. These results cannot establish editor FPS, older GPU performance or the cost of filling 16 km with geometry.

![Atrium comparison at the same lamp position, before on the left](img/motion-atrium.jpg)

**Image checks.** Replay a 72-step path with the first of six segments parked at A and the remaining five equally spaced to B. Match by simulation step, since the first readback varied by several frames. Check luma from steps 13–72, and again through step 101 after stopping. A 150 ms tile fade depends on elapsed time. The moving averages of absolute luma difference were 0.29 codes in Room and 1.18 in Sponza. At the end of the Room movement 7.47% of pixels differed by more than eight codes. The change includes real differences in indirect light, especially at the wall. The work list alone changed at most four Sponza pixels by more than eight during motion and none in Room. Adding the empty-sample skip to the Room visibility fix changed no moving pixel by more than one code. The same bound held between the Sponza candidate and combined build. The distant vertical streaks in the atrium are present in both pictures.

## Remaining Room corner

![Recorded Room camera pose before and after, before on the left](img/motion-corner.png)

Use the [recorded camera](ROOM-lamp-drag.md) at (−1.738, 10.114, −7.279), yaw 2.944 and pitch −0.97528, with the lamp at (7.345, 1.391, 6). The original broad glow receded. A bright patch and a more uneven transition remain near the foot of the wall. Check [645, 715) × [145, 225) in the full-resolution frame. Mean luma there fell from 169 to 152 but the peak stayed at 241. This corner and the straight closed wall exercise different failure modes.

The following diagnostic masks were removed. Each measurement starts with the combined build and mutes a single source of light.

| Diagnostic | Mean in corner | Interpretation |
|---|---:|---|
| Mute surface light where x > 5.79 or z > 4.79 m | 0 | Light from the outside region feeds the patch. |
| Mute the interior where x < 5.81 and z < 4.81 m | 116 | Removing the interior alone leaves the patch. |
| Require a clear ray to the lamp for a probe's direct contribution | 139 | Lamp visibility alone cannot remove it. |
| Mute levels finer than or equal to 0.5 m | 56 | Fine and coarse samples both contribute. |
| Mute levels coarser than 0.5 m | 115 | The issue survives without distant samples. |
| Stop each cone at an analytic hit | 81 | A cone still reads across the wall before the hit. |

Testing a segment from each probe to each coarse sample brought the mean close to zero but lost useful bounce. A version allowing half a voxel at the endpoint up to 25 cm (`broad-room`) took 4.11 ms during the crossing and 2.96 ms parked. The next experiment should distinguish which side of a thin surface supplies a coarse sample. Check the lit side, the dark corner and the hallway's useful bounce together before accepting it.

## Trial key

* `base` is the starting point and `final` includes all retained changes. Numbered fast runs skip the image replay. Short runs omit the initial and distant windows.
* `adj` checks lamp versions. `carry` extends the line without limiting it. `limit` and `clip` bound it with different falloffs. The final clamp is equivalent to the limit case.
* `packed` dispatches occupied voxels. `grouped` and `interior` try different mesh addressing. `check` tests all face paths and `cap` permits a short unchecked distance. `axis` and `simple` combine the cap with alternative bounds tests. The compact unsigned comparison was competitive with calculating offsets for each axis separately.
* `candidate` combines the work list, mesh comparison, edge and face checks. `fold` iterates set face bits and skips sorting flat cells, with no reliable gain. `empty` skips coarse samples without seats. One of its subsequent capture runs stopped at frame 44 and is excluded from image grades. Its completed timing windows are included. `sides` also selected one facing side per axis in two more loops, with no clear advantage.
* `solid` discards blocked probes and produces pinholes. `sight` preserves direct targets. `broad` is the rejected segment check. The earlier [alternating upper cone trial](FRAME-cost.md) left stale illumination and remains off.

## Verification

Run `cargo build --workspace`, the two tests above with production guards enabled and the existing renderer suites for moving shadows, cone stability, specular, presented frames, shader definitions and shader loops. The 209 library tests and 18 active tests in those suites passed with the 4070. The paused-drag error was 0.51 luma codes. The Vulkan validation gate found no API error. Its separate picture assertions need their own check. On the 4070 the same 8 of 19 legacy `gpu_frame` cases failed on the starting revision and the updated renderer. The failures cover spin, floor tint, bounce, shadow, fire, low lamps and cached light. No thresholds changed.
