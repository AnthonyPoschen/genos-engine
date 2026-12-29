# Fresh portrait retry with a reserved profile

[Photographs and Blender](../../assets/source/pinkett/study.jpg) ·
[Profile traces](../../assets/source/pinkett/traces.jpg) ·
[Colour and rear](../../assets/source/pinkett/colour.jpg) ·
[Genos](../../assets/source/pinkett/viewer.jpg) ·
[Credits](../../assets/source/pinkett/CREDITS.md)

A new agent received only the front crop of LeRoy Pinkett and the B19
template. It had no chat history. It could read the new builder and the
skills in the shared checkout. Instructions excluded the original pair,
other sessions and previous sitter fits. The reviewer held the profile
and supplied no modelling corrections. This was an instruction boundary.

The agent found the builder through the head skill. It produced the
first pass with one recipe. It then needed local code for the ear span,
lip volume, nasal bridge, brow and hairline. Of three further attempts,
the intersection check rejected one. I preserved the final front-only
result and turned the local changes into shared controls. The final
recipe includes that work. This tests one new person with manual edits.

## Measured comparison

| Mean absolute error in estimated mm | B19 | First recipe | Refined |
|---|---:|---:|---:|
| Front half-width at three heights | 7.85 | 13.02 | 1.84 |
| Reserved profile, 131 levels | 7.86 | 7.54 | 6.13 |
| Nose band | 10.42 | 11.32 | 12.35 |
| Mouth band | 12.02 | 9.60 | 4.27 |

The scale assumes 63 mm between pupils. I measured frontal half-widths
of 65.88, 63.72 and 59.76 mm at 20, 40 and 60 mm below the eyes.
The comparison uses the forward part of the head at Z above 33 mm and
omits the groom. These samples only describe the frontal outline.

Before viewing the attempt, I fixed the profile registration on an
850-pixel-wide copy of a 1,300 × 1,210 crop starting at (90, 210).
The eye line is row 400 and the root of the nose is column 710. I used
the front image scale adjusted for the two crop sizes, about 3.06 px/mm.
I sampled the rightmost pixel below grey 130 between columns 660 and 829
at integer heights from −100 to +30 mm. The mesh depth at eye level is
the zero point. Head pitch and camera differences remain uncertain.

The raw profile errors were 8.11, 7.79 and 6.38 mm. The overlay revealed
isolated dark marks outside the contour. A three-row median with mirrored
endpoints removed the spikes for all three comparisons. The table and
[trace](../../assets/source/pinkett/profile.csv) use that correction.
Rows −40 to −1 cover the nose, −75 to −41 the mouth. No shape changes
followed the reveal.

## Visual review

1. **High, nose.** The bridge has a horizontal crease in clay. The tip
   is too short and the underside sits high. The profile gains came
   mostly from the mouth. Check the bridge and tip separately next time.
2. **High, eyes and mouth.** The whites stand out too much, the lips
   remain parted and Genos shows bright lines along the lids and seam.
   Check lid contact and the mouth cavity under the same light.
3. **Medium, groom and ears.** The revised crop follows the hairline
   better and reduces the ear span. The temples look narrow. The crown
   appears thinner in Genos with only primary strips and colour mip 0.
   The photo cannot establish colour or the back of the head.

## Replay and session retro

Run from the checkout root using the [builder prerequisites](../systems/mesh-kernel.md#build-a-frontal-portrait).
For the first pass substitute first.json and use a different output folder.

```sh
src=assets/source/pinkett
python tools/mesh/build-portrait.py "$src/front.png" "$src/recipe.json" --out genos-debug/pinkett
tools/mesh/test-portrait.sh --generated genos-debug/pinkett/FrontStudy.gmesh --profile "$src/profile.csv"
python tools/mesh/portrait-viewer.py genos-debug/pinkett/FrontStudy.gmesh --out genos-debug/pinkett-viewer
```

The new command replaces the private skin, projection and groom scripts.
Replaying the frozen result reproduced every vertex and face and all
three PNG files byte for byte. The initial short strips exceeded the UV
tolerance in 1,991 components. Measuring after conversion to Blender
world precision changed UVs by at most 0.000004 and passed the original
0.000002 tolerance. Both the saved asset and a clean replay passed.

The head and eyes have 32,320 closed quads and no detected nonadjacent
intersections. The 15,195 open boundaries correspond to 15,000 scalp
and 195 brow strips. UV stretch p95 was 1.56 with zero mirrored or
degenerate faces. The scoped asset check passed. The project inventory
reported 580 existing findings. Contact of individual hair strips,
rigging, motion and full material parity remain untested.
