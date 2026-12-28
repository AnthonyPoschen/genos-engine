# Dunlin B5 eye and brow study

[Editable source](../../assets/source/dunlin-b5/CREDITS.md) ·
[Eye crops](../../assets/source/dunlin-b5/eyes.jpg) ·
[Gaze](../../assets/source/dunlin-b5/gaze.jpg) ·
[Matched views](../../assets/source/dunlin-b5/comparison.jpg)

B5 exposes more of the eye toward both corners and gives the upper lid a
visible fold. The eyes still look recessed and the inner corners end too
abruptly. Keep the [B4](dunlin-b4.md) globe as the starting point for a
rigged version. B5 is a static experiment.

## Reference and edit

The Dunlin portrait shows an upper lid overlapping the iris and a distinct
inner corner. The archive photograph shows how the lower lid catches light
below the globe. Its tilt, expression and identity differ. Use it to
inspect forms only. The closed-eyed scan helps judge the brow and cheek.
The generated oblique portrait is approximate. The clay sheets use B4's
camera and lighting, with [front](../../assets/source/dunlin-b5/lighting.jpg)
and [oblique](../../assets/source/dunlin-b5/oblique.jpg) rows under left,
soft studio and right lights.

Four additive keys modify B4. The placement key widens the globe and
socket horizontally by 9.6% near the centre, raises them 0.39 mm and
advances them 1.10 mm. The second reshapes the lid arcs and separates
the fold from the margin. The third softens the brow shelf and adjusts
the cheek and outer lid spacing. The last restores volume either side
of the upper lip. The iris guide is fixed to the B5 position. Compare
geometry in clay when switching keys.

## Measured changes

All distances in mm. The eye row stays at Y 1684 for both heads.
The 0.25 mm sampling pitch limits interpretation of small changes.
The widths exclude corner tissue.

| Check | B4 | B5 |
|---|---:|---:|
| Visible globe width on each side | 20.75 | 23.75 |
| Height inward 6 mm / centre / outward 6 mm | 7.75 / 8.75 / 6.00 | 8.00 / 8.50 / 6.25 |
| Lower / upper edge at centre | −5.875 / +2.875 | −5.125 / +3.375 |
| Eye centre depth error | +0.68 | +1.81 |
| Outer socket depth error | +6.96 | +10.54 |
| Upper lip drop at Y 1615, X 0–15 / 15–25 | 11.58 / 8.40 | 10.47 / 9.28 |
| Front / profile outline mean absolute error | 1.51 / 0.82 | 1.51 / 0.83 |

## Remaining issues in priority order

1. **High, eyes.** The opening reads wider, especially under side light.
   The inner corners have no tear duct detail and the outer socket
   depth regressed. Inspect the first hit near the outer lid before
   pushing it back. Rebuild the corners around a rotationally symmetric
   globe for motion. The stretched globe can change clearance in rotation.
2. **Medium, lips.** A little less pointed centrally, still pursed. The
   outer drop grew on all three rows. Check the seam and corners together
   before moving more volume outwards. There is no opening mouth.
3. **Medium, nose and ears.** The slit-like nostrils and simple ear folds
   remain visible. Neither was the target of this pass.

[Outline overlay](../../assets/source/dunlin-b5/registration.jpg) and
[engine views](../../assets/source/dunlin-b5/engine.jpg) include the
native mesh. The last engine sheet tile is the Blender iris guide.
No rear reference was available. The cage has 55,060 quads, no boundaries,
nonmanifold edges, slivers under 10 degrees or folds over 160 degrees.
There were zero nonadjacent intersections before and after one subdivision.
Across 92 samples per lid, gaps were 0.16–0.27 mm on the cage and
0.29–0.43 mm after subdivision. The Blender cage matched the native
positions within 0.00025 mm. No poses or blinks were tested.

## Repeat from the engine root

```sh
set -eo pipefail
tools/mesh/test-eye-span.sh
for version in b4 b5; do
  head=assets/built/dunlin-$version/head.json
  tools/mesh/eye-span.sh "$head" eye_l 31.5 1684 --columns -6,6
  tools/mesh/eye-span.sh "$head" eye_r -31.5 1684 --columns 6,-6
  tools/mesh/aperture.sh "$head" assets/source/dunlin-b3/samples.json |
    jq -e '.ok and (.samples|length==14)'
  tools/mesh/face-section.sh "$head" assets/source/dunlin-review/sections.json |
    jq '.rows[] | [.y_mm, .positive.centre_drop_mm, .positive.drop_mm]'
done
```

## Session retro

The centre span missed lid taper. The new option measures both flanks in
the same batch, saving two extra measurements per eye. The first trial
passed intersection checks with a startled gaze, 24.75 mm width, +4.42 mm
eye depth error and 14 slivers. Reducing projection and adjusting the
outer lid spacing removed the slivers. The table records the remaining
tradeoffs. The critique gate now pairs the opening with socket depth.
