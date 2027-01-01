# What transferred to a fresh portrait session

A fresh agent reproduced the B20 face almost exactly. It inherited B19's
haircut and had to work out how to remove painted beard roots. The main
remaining question is whether our process can fit a different sitter.

[Photo and Blender](../../assets/source/fresh-portrait/comparison.jpg) ·
[Three-quarter and rear](../../assets/source/fresh-portrait/turns.jpg) ·
[Genos](../../assets/source/fresh-portrait/engine.jpg) ·
[First attempt and repair](../../assets/source/fresh-portrait/repair.jpg) ·
[Source and credits](../../assets/source/fresh-portrait/CREDITS.md)

## Conditions

One agent started with no conversation history. It received the same
1919 front and profile photos, the B19 baseline and the requested outputs.
It could use committed tools and skills. Its instructions excluded B20
assets, reviews, history and prior session scratch files. This was an
instruction boundary in a shared checkout. The agent did no new lesson
study. I supplied no art corrections. I took the GPU captures after the
agent asked for the capture command. It reviewed its own Blender renders
and Genos CPU inspection views. I used the B20 studio for both comparisons
and the same Genos viewer settings for both models.

## Evidence

| Measurement | B19 | B20 | Fresh |
|---|---:|---:|---:|
| Mean profile error in assumed mm | 9.41 | 0.85 | 0.85 |
| Mean jaw half-width error in assumed mm | 7.84 | 0.69 | 0.68 |
| Mean lip profile error in assumed mm | 3.00 | 1.90 | 1.90 |
| Primary scalp strips | 6,800 | 8,700 | 6,800 |
| Median tip travel left of part in mm | +22.40 | −20.58 | +23.36 |
| Median tip travel right of part in mm | +20.69 | +19.08 | +20.37 |

The fitter encodes Tilghman's registration and sculpt corrections. The
largest absolute coordinate difference across the 32,326 saved head and
eye vertices was 0.000015 mm rounded. The 0.01 mm difference in the
reported width scores has no visual significance. Both faces share the
wide eyes, hollow cheeks and downturned mouth. The score uses the input
traces and assumes 63 mm pupil spacing.

- **High, groom.** At an estimated part 25 mm to image right, 452 of
  452 sampled B20 strips on its left move left. Only 5 of 416 do so in
  the fresh attempt. The fresh silhouette looks softer along the top,
  but the part is absent and the sideburn ends in dark spikes.
- **High, skin.** The agent caught the black chin and cheek line, then
  replaced its atlas rectangle mask with a mask based on fitted face
  positions and UVs. Dark lower-chin samples fell from 149/206 to 0/206.
  The revised cheek is smoother. A dark line remains under the sideburn.
- **Medium, eyes and brows.** The inherited brown irises read less starkly
  in Blender. The heavy brows, pale sclera and wide lid openings still
  change the expression. The photo cannot establish eye colour.
- **Medium, materials.** The agent retained B19 normal and roughness
  maps. B20's masked photo detail transfer and procedural groom generation
  were left in scratch. The repository had no complete recipe for those
  steps. Genos displayed colour mip 0 and primary strips. The comparison
  does not establish shader parity.

## Verification and session retro

[Commands and assumptions](../systems/mesh-kernel.md#review-a-second-attempt-on-the-same-portrait).
The agent found the fitter through the kernel record. The head skill now
links it directly. Deleting the beard exposed a dense-ID assumption in
the verifier. One shared command now replaces a custom verifier and
separate native export. B19, B20 and the fresh test passed. The 53,830
native quads have UVs with p95 stretch 1.983. The 7,170 open boundaries
belong to the scalp and brow ribbons. The closed head and eyes passed
the intersection check. Strip contact and animation remain untested.

Two failed command searches led to a parent handoff for GPU captures.
The new viewer command produced six views in one run. The new studio
command matched the Blender cameras. The groom probe distinguishes the
first chin failure and the opposing sweeps even when contour checks pass.
The scoped asset check found zero issues. The full inventory reported
580 errors before and after, including duplicate scratch keys.

Next, hold out a new person's profile until review and require a documented
skin and hair recipe. A second run on Tilghman would mostly measure the
same stored corrections again.
