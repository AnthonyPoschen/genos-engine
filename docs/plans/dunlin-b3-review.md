# Why Dunlin B3 still looks artificial

Keep B3 as the baseline. Start the next sculpt with the volume between
the nose, lip corners and cheeks. The strong paired shadows beside the
nose survive changes of light. The mouth projects like a flat strip
with steep sides. These problems remain visible in clay.

![Matched clay renders](../../assets/source/dunlin-review/clay.jpg)

## What the comparison can establish

The [archive photograph and Dunlin close-ups](../../assets/source/dunlin-review/photo-study.jpg)
show two different people. Inspect the lid corners, the mouth seam and
the jaw behind the cheek. The archive profile turns slightly toward
the camera. The Dunlin pictures are generated, including the third angle.
The [scan and credits](../../assets/source/dunlin-review/CREDITS.md) provide
a second real human example. The eyes are closed. Never derive open eye
dimensions or Dunlin's expression from that scan.

I used the same 296 mm orthographic field, material and lights for both
meshes at 0, 40 and 90 degrees. I repeated the front view under side
light. The scan is uniformly scaled to a similar head size by eye.
A millimetre on that render is a scene unit. It cannot establish the
person's actual dimensions. The scan has two levels of subdivision and
B3 has one. Both comparisons omit skin detail.

## What to fix first

1. **Mouth and cheek.** Round the surface over the teeth and carry the
   volume out into the cheek. Preserve the lip projection in profile.
   Work on a separate layer so the corner crease can be reviewed alone.
   [Stan Prokopenko's lip lesson](https://www.proko.com/course-lesson/how-to-draw-lips-anatomy-and-structure)
   shows how the curved dental arch and tissue around the corners affect
   the oblique view. [Billy Lord](https://80.lv/articles/working-at-facial-details-of-the-game-characters)
   describes keeping large changes and secondary forms on separate layers.
2. **Nasal wings.** Resolve the paired pits beside the nostrils and
   restore a continuous transition from the wing to the upper lip.
   Preserve the underside openings. Inspect the row at Y 1642 mm and a
   low view. A shadow at the nostril is expected. The second hollow
   farther out reads as another opening.
3. **Eyes.** B3 has a long straight shadow under the brow, a short
   horizontal ledge below each eye and an abrupt inner corner. Turn
   the lower lid into the cheek and build a distinct tear duct. Check
   [Prokopenko's eye lesson](https://www.proko.com/course-lesson/how-to-draw-eyes-anatomy-and-structure)
   for how the inner corner becomes obscured as the head turns. Check
   the same fixed views after every change, following
   [Patrick van Rooijen's multi-view approach](https://80.lv/articles/how-to-create-a-realistic-moody-portrait-of-eminem).
4. **Chin and ear.** The light breaks into a central spot under the
   lower lip and a stripe on the chin. Unify that pad and soften the
   parallel bands across the jaw. Restore the ear's front flap and
   recess. The scan shows how the rim fades into the lobe.

## Why a correct mouth corner was insufficient

![Transverse sections](../../assets/source/dunlin-review/section.jpg)

Each plot shows the front surface over X = −35 to +35 mm at 1 mm
intervals. The white dots mark 15 and 25 mm from the centre on either
side. At the upper lip, positive X, B3 recedes 15.0 mm between the dots.
The scaled scan recedes 4.9 mm. Across three adjacent rows the ranges
are 15.0–15.5 and 4.5–5.1 mm respectively. The rows follow the local
lip position. Use this as a visual diagnosis. A different sitter's
4.9 mm is not a target. The next pass should show a smoother curve
without losing Dunlin's distinctive mouth width or profile.

## Repeat on the native mesh

```sh
set -eo pipefail
head=assets/built/dunlin-b3/head.json
tools/mesh/test-eye-span.sh
tools/mesh/eye-span.sh "$head" eye_l 31.5 1684
tools/mesh/eye-span.sh "$head" eye_r -31.5 1684
tools/mesh/aperture.sh "$head" assets/source/dunlin-review/sections.json |
  jq '.samples | group_by(.at[1]) | map({
    y_mm: .[0].at[1],
    drop_mm: (map(select(.at[0]==15))[0].depth_mm -
              map(select(.at[0]==25))[0].depth_mm)})'
```

The 60 native rays hit skin. The three lip rows at Y 1614–1616 mm
recede 15.40, 15.06 and 15.23 mm. The fourth row is for the nose.
The new eye tool measures 20.75 × 8.75 mm for each visible globe
through the nominal pupil centre. Each endpoint is bracketed within
0.25 mm. These spans omit corner tissue. Check gaze and the entire
lid outline separately before changing the globe size.

## Session retro

- The old aperture check passed 14 samples. It could not describe
  shape between hits. The new eye tool brackets four edges in one
  batch per eye. B2 fails at the centre as expected.
- One section was wasted on the scan's open lip seam. It caught an
  interior surface about 89 mm behind the next sample. Check continuity
  before interpreting the plot and confirm it on neighbouring rows.
- No sculpt or rig changed. A future pass must keep the B3 aperture
  checks and repeat the same light, section and portrait comparisons.
