# Dunlin B6 spherical eyes and blink

[Play the test](../../assets/source/dunlin-b6/motion.mp4) ·
[Frame sheet](../../assets/source/dunlin-b6/motion.jpg) ·
[Files and controls](../../assets/source/dunlin-b6/CREDITS.md)

B6 rebuilds the eye region on B4. It retains B4's mouth rather than
B5's experimental lip changes. Compare the eyes with [B5](dunlin-b5.md).
The motion runs in Blender. The native head is a static inspection asset.

## Study before construction

I inspected six runs of eight consecutive frames, 48 frames in all,
from local lesson copies. The time links mark sample starts.

- Andrew Joseph Keith, Large Eye Sculpture in Clay, at
  [5:56](https://www.youtube.com/watch?v=Rki5ZNYMZjI&t=356s),
  [8:13](https://www.youtube.com/watch?v=Rki5ZNYMZjI&t=493s) and
  [10:55](https://www.youtube.com/watch?v=Rki5ZNYMZjI&t=655s).
  The hand obscures part of the second sequence. When it clears, the
  upper margin stands out separately from the fold. The turned view
  shows the lower rim following the globe.
- Philippe Faraut, Sculpting a Portrait in Clay, at
  [1:30](https://www.youtube.com/watch?v=3lXy-G3UVKA&t=90s),
  [1:50](https://www.youtube.com/watch?v=3lXy-G3UVKA&t=110s) and
  [2:16](https://www.youtube.com/watch?v=3lXy-G3UVKA&t=136s).
  The tool moves from the upper socket to the lid and later the plane
  under the inner corner. Keep the crease local to the lid.

The 3D Scan Store expression previews paired [Male 01 neutral](https://www.3dscanstore.com/3d-head-models/expression-scans/male-01/expression-scans-male-01-neutral)
with [eyes closed](https://www.3dscanstore.com/3d-head-models/expression-scans/male-01/expression-scans-male-01-eyes-closed)
and [Female 01 neutral](https://www.3dscanstore.com/3d-head-models/expression-scans/female-01/expression-scans-female-01-neutral)
with [eyes closed](https://www.3dscanstore.com/3d-head-models/expression-scans/female-01/expression-scans-female-01-eyes-closed).
The upper arc is more pronounced than the lower one. At closure the
seam sits low and the upper fold softens. These are retopologised
frontal endpoints with fitted eyes. They provide no blink timing.
No geometry was transferred. The clay comparison retains the separate
Lee Perry-Smith scan for consistency with earlier rounds.

## Comparison

[Eye crops](../../assets/source/dunlin-b6/eyes.jpg) ·
[Gaze](../../assets/source/dunlin-b6/gaze.jpg) ·
[Head views](../../assets/source/dunlin-b6/comparison.jpg) ·
[Outlines](../../assets/source/dunlin-b6/registration.jpg) ·
[Front lighting](../../assets/source/dunlin-b6/lighting.jpg) ·
[Oblique lighting](../../assets/source/dunlin-b6/oblique.jpg)

Both versions use the same orthographic camera, soft light and two
opposing grazing lights. Distances in mm. The radial check uses the
declared centres and radii, without fitting a new centre to the sample.

| Measurement | B5 | B6 |
|---|---:|---:|
| Maximum vertex radius error, left globe | 1.1664 | <0.000001 |
| Eye centre depth error | +1.81 | +0.41 |
| Outer socket depth error | +10.54 | +8.11 |
| Visible globe width, each | 23.8 | 22.6 |
| Height inward 6 mm / centre / outward 6 mm | 8.0 / 8.4 / 6.0 | 8.2 / 9.2 / 6.8 |
| Front / profile outline mean absolute error | 1.51 / 0.83 | 1.51 / 0.83 |

The default 0.25 mm pitch hit a back face at X 31.5, Y 1687.5 on B6.
Moving 0.001 mm either way hit front faces at the same depth. I repeated
both heads at 0.20 mm pitch. This explains small differences from B5's
original figures. Both B6 globes have 2,050 vertices. The sphere check
applies to vertices, not the planar facets between them.

## Motion checks

The upper lid travels farther than the lower. Four successive blink keys
wrap the margins around 12.3 mm globes. Hooks rotate the globe geometry
and rest coordinates carry the iris. The 49 frames at 24 fps include
22 degrees either side, 13 up and 15 down, then a gaze change during
closure. These are test angles. The head is fixed.

- Both cage and one subdivision level passed all 49 sampled frames with
  zero nonadjacent face intersections in the eye regions. The entire
  head passed at rest. Gaps at 92 margin points per eye ranged from
  0.212–0.384 mm on the cage and 0.390–0.490 mm after subdivision.
- Each frontal check casts 10,560 rays per eye, spaced 0.25 mm horizontally
  and 0.1 mm vertically. After subdivision, each globe received 6,705 hits
  at rest, 3,424 at frame 31 and zero at frames 33–37. The check covers
  this view and sampling grid only.
- [Engine inspection](../../assets/source/dunlin-b6/engine.jpg) includes
  the live renderer and a final Blender guide tile. The rest mesh has
  55,060 quads, no boundary edges, slivers below 10 degrees or folds
  over 160 degrees. All 14 eye and nostril samples passed.

## Remaining faults

1. **High, lid strain.** At closure the shortest relative edge shrinks to
   11.2% near the inner corner. The most stretched reaches 198% above
   the eye. Redistribute the corner loops before production rigging.
2. **High, gaze.** Looking down reveals too much white above the iris.
   Couple lid follow to vertical gaze and test it together with blinking.
   No engine animation playback, head movement or speech was tested.
3. **Medium, likeness.** The aperture is rounder and narrower than B5.
   The inner corner still ends abruptly. Shape the tear duct separately
   and reduce the outer socket error without stretching the globe.

## Repeat from the engine root

```sh
set -eo pipefail
tools/mesh/test-globe-fit.sh
head=assets/built/dunlin-b6/head.json
tools/mesh/globe-fit.sh "$head" eye_l 31.5 1684 98.05 12.3
tools/mesh/globe-fit.sh "$head" eye_r -31.5 1684 98.05 12.3
for version in b5 b6; do
  h=assets/built/dunlin-$version/head.json
  tools/mesh/eye-span.sh "$h" eye_l 31.5 1684 --columns -6,6 --step 0.2
  tools/mesh/eye-span.sh "$h" eye_r -31.5 1684 --columns 6,-6 --step 0.2
done
tools/mesh/aperture.sh "$head" assets/source/dunlin-b3/samples.json | jq -e '.ok'
blender -b assets/source/dunlin-b6/B6.blend --python-exit-code 1 --python-text 'Check eyes.py'
```

The embedded check prints subdivision, frame, intersection count,
minimum and maximum gap, a forward vertex position and globe hit counts.
An empty list means no visibility grid ran on that frame.

## Session retro

The old static test missed B5's radial error. One probe per globe now
reports the extrema. A single Blender command checks 98 evaluated states.
The first collision-free blink still exposed 43 rays per eye at closure.
Tilting the outer margin closed the visible gap. Relaxing the compressed
corner created 40 intersecting cage pairs, so I rejected that trial.
