# Reflected light flickered at the base of the Sponza pillar

The front-right pillar beside the blue curtain changed brightness when
Light 4 moved a few centimetres. The front face stayed in shadow.
The bright patch at the base appeared in the bounce view and disappeared
in the direct view. Disabling specular light left it in place.

![Two successive frames at the base of the pillar, before and after the fix.](img/pillar-bounce.png)

## Why a small lamp movement lit a large patch

The floor reflects light onto the pillar. A world probe supplies light
to a patch of that floor, so a change in the probe can affect much of
the pillar at once. The probe read the lamp map two levels coarser
than a visible pixel would. A cell that spanned the edge of the pillar
could switch between lit and blocked as the lamp moved.

Reading one level finer still left two large jumps in the sweep below.
Using the finest available level up to the pixel's choice removed both.
The world probe still requests only its usual coarse tiles. If the screen
has already paid for a finer tile, the probe uses it with the existing
fade and falls back through coarser levels when needed. The change adds
no shadow ray or frame of history.

## Repeat the sweep

Use High at 1694 × 1376 and the [Sponza overrides](CONTACT-shadows.md#repeat-the-check).
Set the camera to (12.23373, 1.44600, −0.41551), yaw 4.68280 and pitch 0.
Keep Light 4 at X = 5 and Z = −0.66618234 m. Move it in Y only.
Use `lighting.light` with a path and capture the presented frames with
`capture.flicker`. Hold the start and end heights for several frames.

Measure mean display luma over the 12 × 12 pixels starting at
(1668, 1188). Count a jump when successive frames differ by more
than five levels on a 0–255 scale. The neighbouring patch at
(1584, 1176) also went from 11 jumps to zero in the wide sweep.

| Lamp heights, inclusive | Steps | Jumps before → after | Largest jump before → after |
|---|---:|---:|---:|
| 1.770 to 1.890 m | 60 | 1 → 0 | 14.51 → 0.05 |
| 1.22636 to 2.69308 m | 98 | 13 → 0 | 17.28 → 0.27 |

A separate replay interpolated the recorded drag heights and pauses
over 150 positions. It had 30 jumps before and zero after. The largest
change fell from 17.28 to 0.26. The recording sampled a held drag once
a second, so this replay approximates the motion between readings.

## Frame time

Run the release editor on an RTX 4070 with the original editor still
open. Alternate builds three times in each state, taking two 120-frame
`capture.timing` windows per run after warmup. Leave screenshots off.
With the lamp parked at Y = 1.81472 m, the median frame time rose from
20.679 to 20.749 ms. Moving the lamp through the sampled heights over
400 frames gave 27.889 and 27.934 ms.

At the two moving checkpoints, `lighting.cone_stats` reported the same
1,016 and 927 tiles requested and 1,657 and 1,497 traced in every run.
The parked lamp requested and traced zero. No lamps or probes dropped.

## Regression test

The test places a pillar on a mesh floor, moves one lamp vertically in
3 cm steps and measures the presented bounce view. The minimum brightness
check prevents a black image from passing. In the 6 × 6 pixel patch the
largest jump was 0.23 on the RTX 4070. Disabling the finer reads raised
it to 34.05. The second command must fail.

```sh
cargo test -p genos-render --test cone_stability a_moving_lamp_does_not_flash_bounce_on_the_pillar_base -- --exact --nocapture
GENOS_KNOCKOUT=cone_world_lamp_detail cargo test -p genos-render --features knockout --test cone_stability a_moving_lamp_does_not_flash_bounce_on_the_pillar_base -- --exact --nocapture
```
