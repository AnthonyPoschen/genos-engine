# Steps and spikes at box shadow corners

The [detached lines](ROOM-shadow-lines.md) disappeared from the lit
floor, but two edges of the red box shadow still met at different
heights. Narrow dark points also extended past the far corners.
The top pair shows the box drag and the lower pair shows the lamp
drag. Each pair uses the same pose and contrast adjustment.

![The stepped peak and thin points on the left become smooth corners on the right.](img/room-shadow-corners.png)

## Why the corner split

The lamp map fitted one straight line to a silhouette in each cell.
Where two edges met, one line could extend a face past the corner.
Adjacent cells could also fit different lines and leave a step.

When the rays find a depth jump and all near hits belong to one box,
the cell now stores the box index in place of the line. The filter
projects the box onto a plane perpendicular to the lamp ray. Each
box axis gives a pair of parallel edges. The filter softens each pair
over the penumbra and multiplies their coverage. This approximates
the soft corner. The depth checks still run first.

The index fits in 13 bits for the 8192 occluders the renderer supports.
Each cell still occupies two words. The 81 shared corner samples per
tile take 324 extra bytes to keep the indices. These cells skip the
rays that fitted the line. Cells with mixed near hits, cylinders or
meshes keep the existing line or coverage calculation.

## Replay

Repeat the [four Room drags](ROOM-shadow-lines.md#replay) from
`4589dddd` with the same paths, camera poses and High settings.
In the closer lamp drag the second capture started one frame earlier.
Align the first moving frames. The other three pairs already lined up.

To find thin extensions, use the same crops and brightness thresholds
as the floor scan. Exclude pixels within five pixels of the dark shadow
**before** grouping the remaining pixels into runs. This keeps the tips
of spikes attached to the shadow. Count frames with a run of at least
10 pixels. The scan can miss a short step, so also check the four corners
in the presented frame.

| Drag | Frames | Flagged before | Flagged after |
|---|---:|---:|---:|
| Red box along Z | 234 | 90 | 0 |
| Light 1 along X, wide view | 40 | 2 | 0 |
| Light 1 along X, closer view | 192 | 29 | 0 |
| Light 1 along X, small adjustments | 92 | 2 | 0 |

## Regression test

The test uses two poses from the replay, with the box at Z = −0.451838
and then the lamp at X = 6.845076. It checks each 32 × 32 corner region
for both shadow and lit floor. A step is a pixel more than three display
levels below the mean of its horizontal or vertical neighbours. On
lavapipe the counts fell from 8, 13, 16 and 9 to zero at all four
corners. Disabling the box calculation restored the four original counts.
The second command must fail.

```sh
cargo test -p genos-render --test cone_stability the_red_box -- --test-threads=1 --nocapture
GENOS_KNOCKOUT=cone_lamp_corner cargo test -p genos-render --features knockout --test cone_stability the_red_box_shadow_has_no_steps_or_spikes_at_its_corners -- --exact --nocapture
```

## Frame time

Using the [same timing procedure](ROOM-shadow-lines.md#frame-time)
on an RTX 4070, each entry gives the median and range of six 120-frame
windows in milliseconds. The stationary view cost 0.17 ms more. The
ranges overlap during both drags. The six end samples showed no dropped
lamps.

| Action | Before | After |
|---|---:|---:|
| Parked | 3.70 (3.65–3.75) | 3.87 (3.80–3.95) |
| Move the box | 4.70 (4.59–5.29) | 4.77 (4.64–4.90) |
| Move the lamp | 4.58 (4.46–4.85) | 4.62 (4.57–4.79) |
