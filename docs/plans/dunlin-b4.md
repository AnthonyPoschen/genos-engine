# Dunlin B4 facial volume study

[Source and controls](../../assets/source/dunlin-b4/CREDITS.md) ·
[Matched views](../../assets/source/dunlin-b4/comparison.jpg) ·
[Outline overlay](../../assets/source/dunlin-b4/registration.jpg)

B4 improves the transition from mouth to cheek and breaks up the stripe on
the chin. Keep it as a working sculpt. It still misses Dunlin's expression
and the shape of his eyes.

I kept B3's connectivity and built four additive corrections. The first
reshapes the dental arch, lip seam and chin pad from curved cross sections.
The second blends the wing of the nose into the cheek. The third softens
the orbital rim around protected eyes. The fourth smooths the jaw turn.
The mouth remains a sculpted seam. These controls have no animation rig.

## What the light revealed

Read the [front](../../assets/source/dunlin-b4/lighting.jpg) and
[40 degree](../../assets/source/dunlin-b4/oblique.jpg) sheets from top
to bottom under left grazing light, soft studio light and right grazing
light. Cameras use the same 296 mm orthographic field and clay material.
Dunlin uses one subdivision level and the scan uses two. The generated
portraits retain their own lighting. The oblique portrait is approximate.
The scan has a different expression, closed eyes and approximate scale.
See the [B3 study](dunlin-b3-review.md) for registration.

1. **High impact, sockets.** The ledge below each lid is softer. The
   [iris guide](../../assets/source/dunlin-b4/gaze.jpg) still shows small
   eyes under a continuous brow shelf. Trace Dunlin's inner and outer
   corners and lower lid arc before changing globe radius. The closed
   scan cannot validate gaze.
2. **High impact, mouth.** The corner now rolls into the cheek, but
   the lips look pursed. The [section](../../assets/source/dunlin-b4/section.jpg)
   shows why. The centre loses depth too early. Preserve more fullness
   either side of the philtrum and judge both lip borders against Dunlin.
3. **Medium, nose.** The pits beside the wings are shallower under both
   side lights. The nostrils still read as slits. Round the lower rim
   while preserving the return inside it.
4. **Medium, jaw and ear.** The narrow chin highlight broadens and the
   horizontal bands at the jaw fade. The ear still lacks the scan's
   distinct inner folds and attached lobe. Leave the ear for a dedicated
   comparison with the profile. No back portrait was available.

## Measurements

Native cage in mm. Section drops run outward on +X from 15 to 25 mm.
The steepest slope is the largest sampled depth loss per mm on that side.

| Check | B3 | B4 |
|---|---:|---:|
| Upper lip at Y 1614 / 1615 / 1616 | 15.40 / 15.06 / 15.23 | 6.08 / 8.40 / 9.85 |
| Y 1615 from centre to X 15 | 2.64 | 11.58 |
| Y 1615 steepest slope | 2.00 | 1.05 |
| Nose at Y 1642 | 12.21 | 10.10 |
| Mouth corner signed depth / side error | +0.61 / +0.51 | +0.01 / +0.07 |
| Nasal wing signed depth / side error | +3.66 / +1.24 | +3.44 / +1.42 |
| Front / profile outline mean absolute error | 1.50 / 0.79 | 1.51 / 0.82 |
| Visible globe width × height, each | 20.75 × 8.75 | 20.75 × 8.75 |
| Nostril recess left / right | 6.88 / 6.88 | 6.74 / 6.75 |

The plotted smoothed surfaces give 15.0 and 8.2 mm at 69 mm below
the eye line. The scan gives 4.9 mm at 64 mm below to avoid the open
seam. Do not fit Dunlin to this other person's dimensions.

[Engine inspection](../../assets/source/dunlin-b4/engine.jpg) includes
the live renderer and ends with the Blender gaze guide. The native head
has 55,060 quads, 110,120 triangles, no boundary or nonmanifold edges,
no degenerates, no slivers below 10 degrees and no folds over 160 degrees.
Blender found zero nonadjacent face intersections before and after one
subdivision. The 92 points per lid margin cleared the globe by 0.19–0.23
and 0.33–0.42 mm respectively. The evaluated cage agreed with the
native vertices within 0.00035 mm. All checks are at rest.

## Repeat from the engine root

```sh
set -eo pipefail
tools/mesh/test-face-section.sh
for version in b3 b4; do
  head=assets/built/dunlin-$version/head.json
  tools/mesh/face-section.sh "$head" assets/source/dunlin-review/sections.json |
    jq '.rows[] | [.y_mm, .negative.drop_mm, .positive.drop_mm, .positive.centre_drop_mm, .positive.steepest.slope]'
  tools/mesh/aperture.sh "$head" assets/source/dunlin-b3/samples.json |
    jq -e '.ok and (.samples | length == 14)'
  tools/mesh/eye-span.sh "$head" eye_l 31.5 1684
  tools/mesh/eye-span.sh "$head" eye_r -31.5 1684
done
```

## Session retro

The earlier guide checked the steep side of the mouth and missed the
centre. The section tool now reports both sides and every segment in
one batch. The table records the change. Two eye checks failed from
the scratch directory and took two extra calls. Run from the root.
A trial reduced the lip drop but missed the corner from the side by
5.30 mm. The skills now require both views and the full curve.
