# The arch cast a jagged shadow on the ceiling behind it

Raising Light 4 in Sponza made dark strips appear on the stone before
the rest of the arch went into shadow. Lowering it revealed teeth along
the shadow on the ceiling above the blue curtain.

![Before and after at matching positions. The top pair shows the ceiling shadow. The bottom pair shows stripes on the arch.](img/ceiling-arch.png)

## Why both edges broke up

The fine lamp map showed full light at (1341, 425) and (1341, 433).
The contact ray at the first pixel skimmed the stone. Its first two
distances from the mesh were 31 and 28 mm. The second sample fell
inside the 30 mm skin, so the pixel went dark. At the other pixel
the first sample was already inside the skin. The ray skipped 90 mm
to clear its own face and stayed lit. That change of step painted
strips across one continuous surface.

On the ceiling there was a real blocker. At (1410, 445) and (1414, 445)
samples near its edge read 28 and 33 mm. The same hard threshold
switched the whole shadow on or off. Removing the ray lost the shadow.

On a thin mesh, accumulate partial coverage along the existing contact
ray. Start with a narrow filter. Widen it as the ray leaves the plane
of the receiving face, so a ray skimming the face stays clear. Overlap
the samples by half a skin away from the surface and fade coverage
back into the lamp map at the end of the ray. Closed meshes still
use the nearest hit. This adds no ray or lamp map tiles.

## Repeat the check

Use High at 1694 × 1376. Set the camera to (12.05762, 1.06543, −0.42557),
yaw 4.67479, pitch 0.168. Use these overrides in a copy of the scene.

```text
override light 1 z -0.53900456
override light 2 y 2.087902
override light 2 z 4.0888243
override light 3 y 1.533348
override light 3 z -0.66618234
override sun 0 rotation -0.012999843 -0.055861324 0.00072738586 0.99835366
```

Keep Light 4 at X = 5 and Z = −0.66618234 m. Wait 240 frames after
each move for the brightness to settle. At Y = 1.533348 m,
trace the ceiling shadow in columns 1400–1439 on rows 382–469.
Smooth display luma horizontally with weights (1, 2, 1) / 4. Interpolate
the first crossing above 87 on a 0–255 scale in each row. At Y = 2.68030 m,
check the arch in columns 1336–1345 on rows 425, 433, 441 and 445.

| Presented image | Before (`9d788b44`) | After |
|---|---:|---:|
| Largest sideways step between rows on the ceiling | 9.10 px | 3.16 px |
| Mean luma of each ten-pixel strip on the arch | 59.8, 87.7, 55.1, 79.2 | 99.1, 89.8, 79.7, 81.1 |

The ceiling still has a slight ripple. The [curtain replay](FOLDS-shadows.md#repeat-the-drag)
kept zero reversals of at least 16 levels in all nine regions. The
same six smaller reversals remained near the blue hem.

For the vertical drag, interpolate between the recorded heights in
metres. The samples include the start, one reading per second while
held and the release. They do not capture motion between readings.

```text
1.61149 1.40219 1.49188 1.72667 1.70295 1.70308 2.08722
1.52824 2.09393 1.72116 1.89157 2.45990 2.27316 2.45410
2.45364 2.68030 2.10569 1.43805 1.53335
```

For timing, take 20 equal steps per interval and use the alternating
[release editor comparison](FOLDS-shadows.md#repeat-the-drag) on an
RTX 4070. The median of six 120-frame windows rose from 11.848 to
12.015 ms parked and from 18.556 to 18.725 ms moving. These are
elapsed frame times for this view with screenshots off.

## Regression tests

Run on a Wayland display. The first command checks the presented image.
The second disables the filter and both tests should fail.

```sh
cargo test -p genos-render --test cone_stability -- a_grazing_lamp_does_not_stripe_flat_stone a_straight_lip_casts_a_smooth_shadow --exact --nocapture
GENOS_KNOCKOUT=cone_contact_shadow cargo test -p genos-render --features knockout --test cone_stability -- a_grazing_lamp_does_not_stripe_flat_stone a_straight_lip_casts_a_smooth_shadow --exact --nocapture
```

The largest change in mean luma between rows of flat stone fell
from 178.1 to 0.3. The sum of steps backwards along a straight
shadow fell from 12 pixels to 1. The test also counts dark pixels
so erasing the shadow cannot pass.
