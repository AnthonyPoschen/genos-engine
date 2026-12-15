# A moving lamp cast a false edge across the Sponza curtains

Moving Light 4 by about a centimetre could darken a patch in the middle
of a fold for one frame. The lamp stayed clear of the arch. The same
motion broke up the shadows under the hems.

![Before and after at matching lamp positions. From top to bottom, the blue upper curtain, blue and red middle folds, and blue hem.](img/curtain-shadows.png)

## Why the fine map flashed

At pixel (2343, 705) on the blue curtain, the fine lamp map switched
from a plane to an edge and back. At Z = 0.0948 m the two fitted depths
were 4.309 and 4.340 m. That 31 mm split was about the thickness of
the mesh field's shell on a single fold. The map's visible fraction
went from 1 to 0.091 to 1. The short ray from the pixel stayed clear.
At Z = 0.2596 m a neighbouring cell supplied the false edge even
though the pixel's own cell was lit.

The contact ray could only darken the map's answer. It also skipped
most of the space under a real fold by allowing for the whole shell
after the pixel had already been lifted off the surface.

On a front face, use the nearest blocker depth from the cell and any
contributing edge next door. Let the existing contact ray decide
close mesh shadows. Blend the map back in as the gap grows from 25%
to 65% of the ray's reach (at most one metre). Keep the map for
back faces, distant shadows and intervening solid walls. The ray
now skips the remaining shell plus half a skin and fades the first
hit over one skin. This keeps the fine tiles and needs no second ray.
Some pixels that were fully shadowed now run the contact check.

## Repeat the drag

Use High in the release editor at 2526 × 1376. Set the Sponza camera
to (10.72128, 1.72613, 0.06995), yaw −1.58122 and pitch 0.072.
Set Light 2 to (−6, 6, 0.33697). Move Light 4 at X = 5 and Y = 4
from Z = −0.050694 to 0.298389 m and back in 36 equal steps each way.
Capture every frame. Wider sweeps can put the light inside the arch.

Average display luma over 6 × 6 pixel blocks. Count a reversal when
the mean rises then falls or falls then rises by at least the given
amount on both steps. Score the 35 interior positions in each direction.
For each rectangle below, divide the pixel coordinates by six and round
down to get block indices. Exclude the right and bottom bounds.

| Region | Left, top, right, bottom |
|---|---|
| Blue top, middle, hem | (1950, 400, 2380, 580), (2280, 560, 2440, 1040), (1920, 1150, 2250, 1340) |
| Red top, middle, hem | (570, 380, 848, 590), (410, 660, 610, 1140), (570, 1140, 840, 1340) |
| Upper, left, right arch | (1740, 40, 1950, 440), (80, 65, 820, 330), (1930, 10, 2480, 330) |

| Minimum change on a 0–255 scale | Before (`ca468364`) | After |
|---|---:|---:|
| 24 | 187 | 0 |
| 16 | 505 | 0 |
| 8 | 2,014 | 6 |

All six remaining reversals were near the blue hem. At Z = 0.0851,
0.0948 and 0.1045 m the block starting at (2340, 702) on the blue
middle fold read 43.2, 30.0, 43.2 before and 43.3, 43.3, 43.3 after.

On an RTX 4070, run each build three times in alternating order
(before/after, after/before, before/after). After warmup, collect two
120-frame `capture.timing` windows per case per run without captures.
The median of the six average frame times rose from 14.93 to 15.30 ms
parked and from 21.19 to 21.52 ms moving. These are elapsed frame
times for this view. They include the editor.

## Regression test

The test renders a folded sheet and moves a lamp 5 mm per frame.
It requires lit, shadowed and changing pixels, active fine tiles
and fewer than ten single-pixel reversals of at least 24 levels.
On lavapipe the first command recorded zero. The second disables
the fix and must fail. It recorded 1,097 with the same 1,335 fine tiles.

```sh
cargo test -p genos-render --test cone_stability a_moving_lamp_does_not_flash_in_curtain_folds -- --exact --nocapture
GENOS_KNOCKOUT=cone_fold_shadow cargo test -p genos-render --features knockout --test cone_stability a_moving_lamp_does_not_flash_in_curtain_folds -- --exact --nocapture
```
