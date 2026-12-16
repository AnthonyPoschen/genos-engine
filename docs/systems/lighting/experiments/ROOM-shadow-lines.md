# Detached lines around the red box shadow

Moving the red box along Z or Light 1 along X left parallel dark lines
on the lit floor in Room. They followed the shadow. They also remained
in the direct view after motion stopped.

![Shadow tip with raised contrast. The top row shows the box drag and the bottom row shows the lamp drag.](img/room-shadow-lines.png)

## Why the floor went dark

A lamp map cell at a silhouette stores the outline of the blocker and
the depths of the surfaces on either side. The shadow filter continues
that outline into adjacent cells to soften the edge. It also applied
the farthest depth of the neighbouring cell to the current pixel.
On a floor that slopes away from the lamp, the pixel can be farther
from the lamp than any floor sample in that neighbour.

Marking pixels that lost light to this depth test reproduced the lines.
In `cone_map_taps`, the pixel's own cell now checks whether the lamp
reaches that surface. When it does, the neighbouring edge can still
shade the pixel, but the neighbour's far depth cannot cut off the light.
The checks for a blocked surface, a back face and a sample inside
the edge cell stay in place. This uses the same map reads and rays.

## Replay

Use a private Room scene on High at 1494 × 1376. Set Light 1 to
(8.608398, 4.275947, 6.769498) and its RGB channels to 0.18338463.
Aim the camera at (0, 0.915497, −0.965743). Use `scene.object` and
`lighting.light` with index 0. Each drag starts where the last one
left the scene. The editor sampled the held movements once per second.
Interpolate between samples at 20 frames per second and hold each end
for several frames. Capture with `capture.flicker` and the UI hidden.

| Drag | Yaw, pitch, distance | Axis range (m) | End (m) | Frames |
|---|---|---|---:|---:|
| Box, starting at Z = −0.14881 | 4.24800, −1.15128, 11.62190 | Z −1.01460 to 0.00900 | −0.05883 | 234 |
| Lamp, wide view | 2.68000, −1.16728, 25.02540 | X 8.24613 to 8.60840 | 8.44490 | 40 |
| Lamp, closer view | 2.68000, −1.16728, 19.37967 | X 6.32387 to 8.44490 | 7.69306 | 192 |
| Lamp, small adjustments | 2.68000, −1.16728, 19.37967 | X 7.49799 to 7.69306 | 7.49799 | 92 |

For a repeatable path, use the start of each drag as frame zero.
Interpolate each interval linearly, rounding its duration to the
nearest frame. Prepend 8 copies of the first position and append 25
copies of the last. The wide drag ended just 20 ms after its held
sample, so the release takes that frame. The last interpolated
position before release was X = 8.264240.

| Axis | Samples in metres at one-second intervals, including start | Release frame |
|---|---|---:|
| Box Z | −0.148813, −1.014598, −0.080415, −0.257807, −0.311784, −0.026048, −0.379677, −0.381908, −0.015613, −0.325077, 0.008998 | 214 |
| Wide X | 8.608398, 8.246126 | 20 |
| Closer X | 8.444904, 6.613632, 7.385111, 7.745320, 6.658507, 7.077243, 7.470547, 6.323872, 7.579801 | 172 |
| Small X | 7.693057, 7.629312, 7.516591, 7.557753 | 72 |

Both builds used the same paths. Capture began one frame apart for
the box and two frames apart for the wide view. Align the first
moving frame in each pair before comparing the pictures.

Inspect a 380 × 300 crop starting at (918, 405) for the box, (658, 706)
for the wide view and (658, 794) for both closer views. To find candidate
lines, smooth display luma with a Gaussian of 0.8 pixels. Look for pixels
more than 1.1 display levels darker than both neighbours four pixels
away horizontally or vertically. Keep connected runs at least 10 pixels
long that stay five pixels clear of luma 17 or below.

The scan flagged at least one run in 546 of 558 frames before the fix
and 31 afterwards. All 31 remaining candidates were parts of short
spikes attached to sharp corners. The scan can miss the faint connection
to the main shadow. Check the pictures for a strip of lit floor.
No detached lines were visible in the corrected replay. The
[box corner test](ROOM-shadow-corners.md) covers the attached spikes.

## Regression test

The test narrows the camera view to keep the pixel scale at the shadow
tip on a 320 × 180 surface. It uses the stock lamp intensity and fixed
display settings. It checks for a dark shadow, lit floor and isolated
dark pixels in a strip beyond the shadow. The RTX 4070 and lavapipe
both counted 70 isolated dark pixels before the change and zero after.
The second command restores the faulty depth check and must fail.

```sh
cargo test -p genos-render --test cone_stability the_red_box_casts_no_detached_shadow_lines -- --exact --nocapture
GENOS_KNOCKOUT=cone_lamp_edge cargo test -p genos-render --features knockout --test cone_stability the_red_box_casts_no_detached_shadow_lines -- --exact --nocapture
```

## Frame time

Use the closer lamp view on an RTX 4070. After 100 warmup frames,
take two 120-frame `capture.timing` windows without screenshots.
Move one object at a time along its recorded path and back. Keep
Light 1 at X = 8.44490 for the box timing. Alternate the release
builds over three runs each. The table gives median frame time and
the range of the six windows in milliseconds.

| Action | Before | After |
|---|---:|---:|
| Parked | 5.80 (5.62–5.94) | 5.72 (5.60–6.12) |
| Move the box | 7.03 (6.71–7.28) | 7.21 (7.06–7.30) |
| Move the lamp | 7.07 (6.80–7.22) | 6.83 (6.66–6.94) |

The ranges overlap. No lamp dropped in the six end-of-run samples.
