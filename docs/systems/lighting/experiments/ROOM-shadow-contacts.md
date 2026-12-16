# Room shadows during a lamp drag

The cylinder shadow had teeth. Light reached under the corners of the
boxes and the wall. A thin strip of floor flashed between overlapping
shadows, sometimes for just one frame. Waiting for the map to settle
missed some of the defects.

![Before and after at the cylinder tip, two crossings, the green box contact and the wall corner](img/room-shadow-contacts.png)

Each row uses the same frame and brightness adjustment on both sides.
From the top, the crops show frames 309, 213, 447, 257 and 331 of the replay.

## What changed

The [box corner filter](ROOM-shadow-corners.md) had no cylinder outline.
A straight line fitted to a few samples could cut into the curved tip.
The filter now projects the cylinder sides and elliptical end caps onto
the plane perpendicular to the lamp ray.

Two surfaces can be too close to split where a box touches the floor.
Lifting the floor sample also moved the shadow away from the contact.
The renderer now tests the floor at its actual height. A depth range
has a spare word for up to two shape indices. At a distinct edge with a
gap wider than twice the depth bias, the far minimum cannot affect the
test. Its half-word can hold the second index. The far maximum stays
available for depth checks.

A ray can miss the floor at its boundary. At a crossing every sample
can hit a blocker. The filter evaluates both outlines together, including
when it borrows an edge from the neighbouring cell. When the samples find
just one shape on a boundary, the filter looks one cell beyond each
side for a second shape. With analytic shapes the tile traces an
11 × 11 grid of corner rays together. Its usual 9 × 9 grid and the
40 rays around it fit in the same two batches of 64. This avoids
tracing individual rays as cells check across a tile boundary.
Keeping a flat wall as a plane prevents the seam between two panels
from admitting light.

A lamp map cell still takes two words. Mesh hits and cells with more
than two sampled shapes keep the general filter.

## Replay

Room, High, 2526 × 1376, with the red box at Z = −0.058828. The
camera was at (0.02759, 19.7186, −12.42989), yaw 3.144 and pitch
−1.02328. Lamp 1 stayed at Y = 4.275947 and Z = 6.769498.

The X path was estimated from the centre of the selected lamp in the
recording, anchored at the last position, X = 7.0803385. It spans
−3.519 to 7.809. Replay all 603 frames at 60 Hz, including pauses and
reversals. Use a fixed time step and start full frame capture before the
lamp moves. Align the captures on the first moving frame.

Compare the same 960 × 590 crop starting at (760, 500) on each
frame against the preceding and following frames. Count a pixel if
its 8-bit luma is more than 16 levels above both neighbours, or more
than 16 below both. Count each pixel once per frame. Across 601
interior frames, the release builds on an RTX 4070 gave these counts.

| Change lasting one frame | Before (cfb52cb7) | After |
|---|---:|---:|
| Brighter than both neighbours | 12,314 | 19 |
| Darker than both neighbours | 3,979 | 38 |

This scan can also flag grain, real changes of direction and glimpses
of floor between two moving edges. Inspect the surrounding frames.
The remaining bright changes near the green box and wall crossings
each covered a single pixel in the regions checked.

## Regression test

Run the presented-frame test in a Wayland session. The second run must
fail on the same scene with the filter disabled.

```sh
test=the_room_shadows_keep_their_outlines_as_the_lamp_moves
cargo test -p genos-render --test cone_stability "$test" -- --exact --nocapture
GENOS_KNOCKOUT=cone_lamp_outline cargo test -p genos-render --features knockout --test cone_stability "$test" -- --exact --nocapture
```

The test uses the direct view and a narrower field of view to keep the
floor at a similar pixel scale. It checks the curvature of the cylinder,
the first 12 rows of each contact and a strip the wall should always
shade. It draws consecutive positions in both directions. Where an edge
passes a pixel once, a flash is the middle frame's brightness above
both neighbours. Where the two edges uncover a real triangle of floor,
each row should have one lit interval. A dark gap inside it exposes
a separate strip of light. At the wall corner, compare the pixels
above the penumbra. The last two rows of the penumbra brighten even
when the renderer evaluates both walls directly.

With the filter disabled on the RTX 4070, the cylinder had a
10-pixel tooth and the largest box contact step was 8 pixels. With
the filter enabled those measured 0 and 1 pixel respectively. The
wall contact step fell from 3 pixels to 1. The peak brightness
jump between the boxes fell from 179 levels to 0.

## When the wall shadow reaches the green box

Moving the lamp farther away at Y = 6.852528 exposed two gaps in the
original replay. The wall shadow had bright triangles on the top of the
green box. A V-shaped notch cut into the floor shadow just as the two
shadows merged.

![The same lamp position before and after, with both crops brightened equally](img/room-wall-crossing.png)

The filter used both outlines only on the floor. On the box, a cell
that held both shapes could accept light all the way to the farther
surface. The filter now clips each shape to the height interval between
the horizontal surface and the lamp before projecting its outline. The
box itself has no height left above its top, so it cannot shade that face.

On the floor, a narrow strip of the box could appear only in the rays
that refine the wall edge. The map now keeps the shape indices from
those rays too. When the wall hides the box from every sample, the box
can still block part of the lamp. If the neighbouring corners cannot
supply a second shape, the map continues one ray beyond the first
blocker. This extra check runs only at floor boundaries and wall tops
beside a floor sample. It happens once per eligible cell. The cell size
and number of rays per pixel stay the same.

The [presented-frame test](#regression-test) also moves the lamp through
five positions from X = 17.60 to 17.919285. On each surface it finds
the first lit pixel above 15 luma levels in each row and compares its
column with the midpoint of the columns ten rows above and below. The
tolerance is two pixels. At X = 17.679285, the original renderer
(`d6feca89`) missed by 13 pixels on the box and 5.5 pixels on the floor.
The corrected renderer missed by 0 and 0.5 pixels respectively.

To check the motion between test positions, use the same scene and
resolution as in the [replay](#replay). Set the camera to
(0.81213, 15.94163, −13.17752), yaw 3.208, pitch −0.88728. Keep
Z = 6.769498 and move X from 14.879285 to 19.279285 in steps of 0.04
at 60 Hz, then reverse without repeating the endpoint. Compare all
221 frames, aligning on the first movement.

In the full view use the green channel so the same measurement works
on the box and the white floor. Read an 85 × 62 region at (1066, 705)
on the box and a 248 × 75 region at (1240, 830) on the floor. Find the
first value above 18 on the box or 15 on the floor. Only compare rows
when the last two columns of the whole region exceed the threshold by
more than two in both builds. As the wall shades the entire box, its
edge leaves the region.

| Region | Frames compared | Frames over 2 pixels before | After |
|---|---:|---:|---:|
| Green box top | 148 | 97 | 0 |
| Floor | 221 | 8 | 0 |

On an RTX 4070, the median of six 120-frame samples during the drag
was 5.34 ms before and 5.34 ms after. With the lamp still at the
reported position the medians were 4.79 ms and 4.61 ms. No lamp
was dropped.

## Frame time

On the same RTX 4070, alternate the old and new release editors in
three pairs. In each run take two 120-frame samples with the lamp
at X = 7.202837 and two as it moves through the recording. Use
frames 194 through 469 for the moving path. The table shows the median
of the six sample means in milliseconds and the range across samples.

| Room | Before | After |
|---|---:|---:|
| Still lamp | 4.50 (4.49–4.56) | 4.51 (4.41–4.55) |
| Moving lamp | 5.01 (4.92–5.05) | 5.06 (5.04–5.12) |

All six runs reported zero dropped lamps. These timings cover the
recorded Room setup and depend on the scene and hardware.

The separate camera orbit test also moves a lamp. In 16 alternating
release runs per build, the median of the slowest frame in each run
was 10.60 ms before and 9.70 ms after. The frame-time limit tripped in
10 runs before and one after. This test varies between runs. The
updated median frame time during the orbit was 3.16 ms, up from
3.11 ms.
