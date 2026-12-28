# H2 expression study and A1 animation fixes

H2 builds on the [H1 neutral head](on-mars-3d-humanoid-h1.md).
A1 changes the shared rig and solver and the existing dressed soldier.
The head study remains separate. H0 Dunlin provides the registered portrait.
H0 Soldier has a different identity and a more complete production rig.

## H2 results

The head has 14,876 vertices and 14,828 quads, including separate eyes,
twenty simplified teeth and a tongue. The native bind mesh has no open
edges, inconsistent winding, degenerates, slivers under 10° or folds over
160°. Profile mean absolute error increased from H1's 0.67 to 0.72 mm on
the same 33 rows. H0 Dunlin measured 5.54 mm. The jaw is broader and the
nose wings and cheek breaks are stronger. The smile still moves the lower
face more than the cheeks and eyes. The lips and teeth look stiff.

The four-second clip drives left and right blinks, jaw opening, lip seal,
smile, rounding and tongue lift. Genos uses corrective shapes driven by
local X rotations. Blender uses shape keys. At eleven times, all 14,876
native vertex positions agreed with the unsmoothed Blender poses within
0.00021 mm. The GLB contains seven morph targets and one animation.

### Ear study

The [ear instructions](../../skills/humanoid/EARS.md) describe the
attachment, forked ridge, recesses, notch and lobe. The first patch had
204 intersecting face pairs. The second had 18. The revised attachment
clears the cheek. The outer rim still looks thin and the shadow behind the
lobe looks heavy. The bowl is more legible, but the small cartilage forms
remain soft compared with the portrait.

The same registered left-side rays gave these lateral depth differences
in millimetres. Positive means the first point stands farther out.
The values only describe these models.

| Pair | H1 | H2 |
|---|---:|---:|
| Tragus minus notch | −0.98 | 6.61 |
| Antitragus minus notch | 2.26 | 7.55 |
| Lower branch minus fossa | −1.82 | 3.44 |

Run from the checkout with the Git LFS assets present.

```sh
marks=assets/source/humanoid-h2/ear.json
for version in h1 h2
do
    tools/mesh/ear-relief.sh assets/built/humanoid-$version/head.json "$marks" --part skin
done
tools/mesh/test-ear-relief.sh
head=assets/built/humanoid-h2/head.json
tools/mesh/ear-relief.sh "$head" "$marks" --side right --part skin
tools/mesh/profile-error.sh "$head" assets/source/humanoid-h1/profile.json --part skin
cargo run -q -p genos-meshkernel --example mesh_do -- "$head" \
  '{"command":"check","triangle_budget":30000}' --no-save --full
cargo run -q -p genos-character --bin human-deform -- "$head" \
  --clip expression --part skin --fps 24
```

### Motion review

- The first blink left 7.03 mm² of globe visible per eye after subdivision.
  A sloped contact surface with an intermediate row lets vertices slide
  along the rim while the two sides meet. At frame 12 the final ray grid
  found zero exposed samples in both eyes at 0° and 31.5° yaw at levels
  zero and two. Spacing was 0.1 mm. Frame zero showed 166.19 mm² per eye
  from the front at level two. These are sampled views.
- The first moving cavity crossed the teeth. Widening the rear chamber and
  smoothing how the jaw drives its walls removed those contacts. A face
  overlap scan excluding shared vertices found zero pairs at all 97 frame
  boundaries at levels zero and one, and at ten poses at level two.
- **Open, high priority.** The native sweep fell from 406 edges beyond
  1.5× to zero. The combined clip still peaks at 1.85× principal stretch
  near the mouth at frame 43, 2.51× compression and a 175.6° turn near
  the eyelid at frame 12. Inspect the hidden return before integration.
  A single-control edge test cannot detect every triangle distortion.
- **Open, rig integration.** The native check returns false. Seven driver
  bones have no directly weighted vertices. All geometry follows the head,
  so 3,486 vertices fail the nearest-bone heuristic. Keep these warnings
  visible. The temporary neck cap, jaw binding, oral forms and independent
  expression controls need review on a moving body. There is no finished
  skin material or hair.

## A1 results

| Measured case | H0 | A1 |
|---|---:|---:|
| M4 aim poses over the 1.15× neck limit | 7 of 9 | 0 of 9 |
| Centre skin and collar peak | 1.225× / 1.178× | 1.130× / 1.130× |
| Down-left torso side bend | 3.7° | 2.4° |
| AK partial / empty reload peak speed change | 3.67 / 3.67 | 1.56 / 1.82 °/tick |
| M4 bolt-locked reload peak speed change | 3.27 | 1.56 °/tick |
| In-plane backward / over-flexed elbow | −63.23° / 155.77° | 0° / 145° |

The [signed elbow limits](../systems/animation/skeleton.md) preserve a
93.77° bend under all tested twists. Lateral swing remains available.
The [grip changes](../systems/animation.md#keep-the-elbow-and-wrist-steady-through-a-grip-change)
preserve 26, 25 and 35 full-reach ticks with 0.00 cm reported hand miss.
The AK partial magazine step rose from 2.4 to 2.6 cm within the 10 cm
bound. Eleven printed speed limits passed. One peak has no printed maximum.

The [neck fit](../systems/character-fit.md) uses 191 vertices across skin
and shirt and includes a reload sample. The forward head posture in centre
aim remains. The down-left chest and foot keys are authored adjustments.
Reapply them after regenerating that row. Clavicle checks passed, but the
tests do not establish natural shoulder roll in every reach.

## Session retro

One registered ear probe replaces eleven manual depth readings per side.
A clean rest check missed moving dental contacts. A closed-looking blink
missed residual exposure. The motion sweep exposed compression after the
intersection test passed. Keep all three checks. Local evidence under
`genos-debug/humanoid-h2/` includes heads.jpg, ear-study.jpg, motion.jpg,
expressions.mp4, globe.log, full.log, fine.log, parity.log, strain-final.json,
solver-final.log and the aim, elbow and reload comparisons.
