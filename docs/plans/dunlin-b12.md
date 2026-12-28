# B12 facial openings and forehead

![B11, B12, donor fit and human scan](../../assets/source/dunlin-b12/comparison.jpg)

[Features](../../assets/source/dunlin-b12/features.jpg) ·
[Lighting](../../assets/source/dunlin-b12/lighting.jpg) ·
[Native mesh](../../assets/source/dunlin-b12/mesh.jpg) ·
[Outlines](../../assets/source/dunlin-b12/registration.jpg) ·
[Credits](../../assets/source/dunlin-b12/CREDITS.md)

## Forehead

![B10, B11 and B12 in three views](../../assets/source/dunlin-b12/forehead.jpg)

The centre of B11 drops behind the neighbouring skin near the final
profile sample at 1729 mm. B11 combines a narrow profile correction
with a broader donor displacement that continues above the last sample.
The centre briefly moves forward again as height increases. A single
profile average missed the reversal.

We sampled the front cage every millimetre from 1715 through 1744 mm.
At the worst section the centre lay 0.85 mm behind the mean of points
12 mm either side. In B10 and B12 it stays at least 0.68 mm ahead.
The first repair left a mark at the temple. The final blend starts
lower at the sides and returns to B10 across the upper forehead.
Dunlin's overall profile error rose from 0.42 to 0.48 mm.

## What changed

- [Orbital comparison](../../assets/source/dunlin-b12/orbits.jpg).
  Three open-eyed scan previews informed the lower lid roll, upper fold
  and cheek transition. The globe and opening are inherited. The fold
  beneath each eye is less shelf-like. The contours still look too
  regular. The previews supply no depth measurements.
- Both nasal wings have two extra support rings, an oblique opening
  and a tapered return to a quad floor. The old left and right rays
  now measure 7.68 and 7.83 mm of recess. The openings look larger
  than Lee's and the transition to the tip still looks sharp.
- [Mouth section](../../assets/source/dunlin-b12/mouth.jpg).
  The builder removes 36 quads, turns the two lip margins into a
  connected cavity and adds twelve detached front crowns and a tongue.
  The pocket is 46.6 mm deep on Dunlin. The centre gap changes from
  0.96 to 10.58 mm. The corners remain pointed. There are no gums,
  molars, tongue articulation, lip seal or speech controls.

## Three human donors

Results use the [B11 protocol](dunlin-b11.md#measurement). The table
gives mean capped depth errors in mm over three views excluded from
fitting. Lee Perry-Smith has closed eyes and lips. Eye openings are
excluded. Agreement with his surface cannot establish Dunlin's likeness.

| Region | B11 Dunlin | B12 Dunlin | B11 donor fit | B12 donor fit |
|---|---:|---:|---:|---:|
| Nose | 2.55 | 2.23 | 1.52 | 1.28 |
| Lips | 2.24 | 2.38 | 0.26 | 0.45 |
| Orbits | 3.52 | 3.54 | 2.54 | 2.52 |
| Cheeks | 3.15 | 3.15 | 0.11 | 0.12 |
| Whole mask | 2.56 | 2.72 | 0.68 | 0.66 |

The strict B11 improvement test fails. Dunlin's low-view misses rose
from 155 to 181. The parted lips expose deeper surfaces. The original
[preservation test](../../assets/source/dunlin-b12/preservation.csv)
flags 19 of 92 measurements at the nose, mouth and under the eyes.
Three centre rays now reach the mouth interior and fail the old skin
test. All 14 ear checks pass. Keep B11 as the sealed reference.

![HUTUBS scans and fitted heads](../../assets/source/dunlin-b12/people.jpg)

HUTUBS pp3 and pp4 are smoothed human scans. We mapped their PLY
coordinates to engine Y-up as (Y,Z,X), translated the foremost point
to (0,1654,153) mm and sampled the B11 directions. Both use 48% transfer
from the same B10 cage. The fitted noses and cheeks vary, but the
openings look very similar. These trials test transfer of broad forms
and topology across subjects. They cannot resolve fine eyelid anatomy.

| Target | B10 | B11 fitter on this subject | After B12 |
|---|---:|---:|---:|
| pp3 | 4.93 | 2.94 | 2.95 |
| pp4 | 5.53 | 3.28 | 3.32 |

The [per-view scores](../../assets/source/dunlin-b12/scores.csv) call
the two B11-style fits f3 and f4 and the B12 results g3 and g4.
The B11 donor fit is second and the B12 donor fit is full.

## Verification and repeatability

![Dunlin playback](../../assets/source/dunlin-b12/motion.jpg)

Play [B12.gmesh](../../assets/built/dunlin-b12/B12.gmesh) or open
[B12.blend](../../assets/source/dunlin-b12/B12.blend). Run the embedded
Check eyes.py, Check ears.py and Check mouth.py scripts. The first
covers frames 1–49. The other two cover frames 50–98. All three
passed on the cage and at one subdivision. The native
[motion measurements](../../assets/source/dunlin-b12/motion.csv)
use the B11 face and ear masks at 48 Hz. Neither clip showed
non-adjacent intersections across 97 samples. GazeBlinkTurn peaked
at 1.54 times rest edge length. EarAttachment now combines a jaw
opening and cheek lift and peaked at 1.52. Only Dunlin has a rig.

Run the [builder](../systems/mesh-kernel.md#rebuild-the-b11-facial-openings)
from the repository root.

```sh
python tools/mesh/build-face.py assets/built/dunlin-b11/head.json --forehead-from assets/built/dunlin-b10/head.json --key bb12ac01ab221001 --out genos-debug/b12/rest
tools/mesh/test-build-face.sh
```

One command builds each static head. The test covers four heads at
rest, half and full opening, both before and after subdivision. No
anterior intersections appeared in 24 checks. All rest meshes have
63,776 quads and zero slivers. Dunlin's default fold warnings rose
from 13 to 21. The other three report 17, 24 and 25.

## Session lessons

The old profile advice omitted the end of the measured interval.
The new forehead check catches that fault in the same build call.
The first combined head had 32 slivers. Local angle correction on
the nasal patch and mouth corners cleared them. Rounding the crowns
reduced default fold warnings from 39 to 21. The first jaw sweep
passed collisions while stretching the lateral cheek. The
[head skill](../../skills/humanoid/HEAD.md) now asks for the combined
pose and edge ratios. The next priority is lip contact and corner
motion, then subject-specific orbital depth from open-eyed geometry.
