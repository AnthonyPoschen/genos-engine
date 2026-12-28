# B11 facial surface fitting

![B10, partial transfer, full transfer and scan](../../assets/source/dunlin-b11/comparison.jpg)

[Feature crops](../../assets/source/dunlin-b11/features.jpg) ·
[Lighting](../../assets/source/dunlin-b11/lighting.jpg) ·
[Portrait](../../assets/source/dunlin-b11/portrait.jpg) ·
[Outline overlay](../../assets/source/dunlin-b11/registration.jpg) ·
[Native cage and curvature](../../assets/source/dunlin-b11/mesh.jpg) ·
[Credits](../../assets/source/dunlin-b11/CREDITS.md)

## Two different tests

The [B10](dunlin-b10.md) heads shared a face and had different ears.
B11 uses five registered views of Lee Perry-Smith to fit each face.
Dunlin receives 55% of the displacement and a correction from his own
profile. The second sitter receives full displacement. The latter keeps
the base skull, eye openings and existing B10 ears. The donor has closed
eyes. This study evaluates orbital tissue outside the lid mask.

The partial transfer softened the harsh cheek plane and reduced the
pucker below the lips. The full fit reproduces the cheek volume and
mouth arc more closely. Both heads retain narrower nostril openings than
the scan. The high contrast near the outer eye and a tight crease at the
nose wing are still visible. Compare under low light before accepting
another pass. Neither face has finished skin or a speaking mouth.

## Measurement

I kept B10's approximate scan scale, moved the facial reference 5.5 mm
forward and 2 mm down, and kept that registration for all candidates.
Fitting rays came from front, yaw ±49°, below at −38° and above at 31°.
The scan used two subdivisions. The solver matches positions and normals
and smooths nearby displacements in physical space. The second pass
narrows its smoothing radius. Corrective offsets guide the alar wings,
mouth corners and cheek transition.

![Front oblique absolute error](../../assets/source/dunlin-b11/error.jpg)

The verifier measures one subdivision of each candidate. The validation
rays use yaw and elevation pairs (−28°, 9°), (32°, −24°) and (−71°, −6°).
These views were excluded from the solver and reviewed during development.
They sample the same donor. Error is the absolute difference along each
ray to the first visible hit, capped at 12 mm with a miss costing 12 mm.
The figures below average the three view means equally. The whole mask
excludes the eye openings and includes forehead and chin.

| Area | B10 mm | B11 Dunlin mm | B11 second sitter mm |
| --- | ---: | ---: | ---: |
| Nose | 3.22 | 2.55 | 1.52 |
| Lips | 4.26 | 2.24 | 0.26 |
| Cheeks | 6.27 | 3.15 | 0.11 |
| Orbits | 4.61 | 3.52 | 2.54 |
| Whole mask | 4.31 | 2.56 | 0.68 |

The [scores](../../assets/source/dunlin-b11/scores.csv) cover 34,679
whole-mask rays. Near-profile misses rose from 27 to 35 for Dunlin,
especially around the nose, even as mean error fell. The second sitter
missed 17. These are distances to a processed reference. A low value
does not establish anatomical accuracy or Dunlin likeness.

Dunlin's first partial fit raised side outline error from 0.83 to 1.42 mm.
Applying his [profile](../../assets/source/humanoid-h1/profile.json)
brought that to 0.42 mm. This is a fit to the supplied contour. The
front outline stayed at 1.49 mm. The unmodified B10 preservation gate
flags 63 of 92 values outside 0.2 mm, comprising 60 changed section
depths, one rim depth and two nostril recess measurements. Both recesses
still pass the original 5–13 mm gate at 6.39 and 6.49 mm. All 14 ear
comparisons pass. No globe or ear vertices moved at rest.

## Repeat the experiment

See [arguments and inputs](../systems/mesh-kernel.md#fit-a-registered-face).
Run from the repository root with NumPy, SciPy, Blender, LFS assets and
the release mesh_do example.

```sh
old=assets/built/dunlin-b10
src=assets/source/dunlin-b11
python tools/mesh/fit-face.py "$old/head.json" "$src/fit.json" --amount .55 --profile assets/source/humanoid-h1/profile.json --key bb11ac01ab220001 --out genos-debug/b11/dunlin
python tools/mesh/fit-face.py "$old/second.json" "$src/fit.json" --key bb11ac01ab220002 --out genos-debug/b11/second
tools/mesh/test-face-surface.sh
tools/mesh/test-ear-surface.sh
tools/mesh/test-build-ears.sh
# Intentional preservation failures on reshaped regions
tools/mesh/portrait-regression.sh "$old/head.json" assets/built/dunlin-b11/head.json assets/source/dunlin-b8/portrait.json --ears assets/source/dunlin-b8/ear.json
```

One call per rest head replaces the manual fitting trials. The previous
ear commands still reproduce B8–B10. The new test checks byte reproduction,
fixed parts, profile, nostril openings, topology and every reserved view.
It rejects B10 compared with itself. The builder only produces static
geometry. Use the supplied rig for playback.

## Geometry and motion

The first full transfer produced 122 intersecting facial pairs on the cage
and 236 at one subdivision. Protecting the globe volume cleared them.
A later rest mesh passed while a fully closed blink stretched an upper
lid edge to 1.69 times rest. Protecting the moving margin brought peak
stretch back to 1.54. Both final heads passed local rest checks before
and after subdivision. Dunlin passed the whole-head rest checks as well.
Each retains 60,516 quads with zero slivers. Default fold warnings
changed from 31 to 13 on Dunlin and 20 on the second head.

Play [B11.gmesh](../../assets/built/dunlin-b11/B11.gmesh) or run Check
eyes.py and Check ears.py inside [B11.blend](../../assets/source/dunlin-b11/B11.blend).
The two Blender checks span 49 frames each at both subdivision levels.
The [native checks](../../assets/source/dunlin-b11/motion.csv) inspect
faces touching Z above 48 mm or the B8 ear test volume. They found zero
non-adjacent intersections in 97 samples per clip at 48 Hz. Gaze globe
positions matched B10 exactly. The jaw and cheek load keeps the lips
sealed. Speech, open-mouth deformation and animation of the static
second head remain untested.
