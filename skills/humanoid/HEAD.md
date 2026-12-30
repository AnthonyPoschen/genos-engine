# Humanoid head: build it from photographs and measurements

For ear anatomy and relief measurements, use [Building an ear](EARS.md).

Use this file when you build or change a human head. For the `base_head` template, `target/release/character-fit design` writes the v2 cage and `assets/source/head/` holds its references and numbers. For a character built from cross sections, see [Dunlin](#a-head-built-from-cross-sections).

## 1. Get the references and the numbers first

- **One primary set.** Choose matched front and side views of one adult with a neutral expression, even light and unobstructed features. Check the rights for each source, including archival photographs. Keep the untouched originals with their provenance, permitted uses and checksums in `CREDITS.md`. See `mesh-references`.
- **Structure-only references**: an anatomy plate (Gray's figure 904 for the ear). Use them for how a part is built, not for its size.
- **Published sizes**: ANSUR II (the public CSV; take the men near the character's stature) and the Farkas norms. Write each target with its source in `MEASUREMENTS.md`.
- **Trace the photographs**: the side profile with `target/release/character-fit trace-profile` (the threshold must include the lit nose bridge: 200 on a 217 backdrop, 175 lost the bridge), the lower-face outline by hand on a gridded, auto-contrast crop. Store sizes as fractions (pupil-to-chin height, interpupillary breadth), so the photo's scale does not matter.

## 2. Write the checks, and make them fail on the head you have

Keep a registered baseline for later edits. Run the
[portrait suite](../../docs/systems/mesh-kernel.md#check-a-portrait-against-a-registered-baseline)
with `--ears` after rebuilding any region. Compare eye openings, globe fits,
nose and mouth sections and bilateral relief together. Refit sample
positions for a different subject. Review intentional changes before
promoting a new baseline. Repeat moving tests on the exported rig.

- `face_measure` (`crates/meshkernel/src/face_measure.rs`, example `face_measure`) reads the surface (one more subdivision): the midline profile and its landmarks (g, n, prn, sn, ls, sto, li, sm, pg, gn), the depths from rays cast from the front and the side, the eyeball, the lid margin, the alar groove, the philtrum, the temple hollow, the ear's ridges over its own plane, and the outline scores against the photographs.
- The test `every_face_check_fails_on_the_old_head_except_the_guards` (`crates/meshkernel/tests/head_proportions.rs`) keeps the calibration: every gate failed on the 2026-12-08 head; the guards (sizes it already had right) are listed.
- The old head looked wrong because of numbers you can see: face height 99 mm (norm 121), interpupillary 52 mm (64), glabella only 9.5 mm ahead of the cornea (13 to 24), no eyeball, no alar groove, no philtrum, a nasofrontal angle of 154 (115 to 145). A short face under a full cranium reads as a child or a mask.
- A check can pass for the wrong reason. The first alar-groove probe gave 0.93 mm on a nose with no ala; the probe that gates now (a 2.5 mm second difference, 1.3 mm or more) fails it. The first fissure probe read the visible eyeball and missed the canthi; it now reads the lid margin part.

## Measure a face in two views

Turn off albedo and normal maps. A projected portrait can make a flat mask
convincing from the front. Save front, profile and low three-quarter clay
renders of the finished surface. Keep projection, scale and light fixed
between revisions. Overlay the front and side contours on the reference.
Check the surfaces inside those contours separately.

1. Register the two views independently. Work in original pixels, origin at
   top left. Mark the frontal centre line and the eye line in each view.
   Set each scale from a known span and cross-check the brow, chin and ear.
   For the profile, use a visible ear landmark at a known model depth.
   Record the facing direction. Check for head tilt, yaw and perspective
   before treating a turnaround as orthographic.
2. Pick the **same anatomical point** in both views. Front horizontal
   position gives X, front height gives Y and the profile gives Z.
   Compare the two heights before changing the mesh. Trace the midline at
   brow, bridge, tip, underside of the nose, lips, chin crease and chin turn.
   Then pair the eye surface, lid corners, nasal wing, fold behind the wing,
   lip corners and ear. Each width needs its own depth. A nose tip within
   1 mm of its target once hid a fold 15 mm too far forward.
3. Save the registration beside the reference. Each row holds a name,
   front U and V, profile U and V, then the kind. Use `outline` for visible
   frontal points, `rear` for the nape, `paired` for points you can identify
   from both directions and `estimate` for uncertain or hidden landmarks.

```json
{
  "front": {"centre_u": 270.4, "eye_v": 1548, "px_per_mm": 1.084},
  "side": {"ear_u": 678, "eye_v": 1548, "px_per_mm": 1.06, "facing": "right"},
  "eye_height_mm": 1669,
  "ear_depth_mm": 38,
  "landmarks": [
    ["tip", 270, 1590, 823, 1590, "outline"],
    ["alar wing", 286, 1590, 802, 1591, "paired"],
    ["alar fold", 290, 1589, 792, 1589, "paired"]
  ]
}
```

Run `portrait-depth` on the saved mesh in metres,
facing +Z with its centre line at X = 0. Hide anything covering the points.
The Rust tool batches Genos `probe` commands without changing the document.

```sh
cargo run -q -p genos-tools --bin portrait-depth -- human.gmesh portrait.json \
  --mesh-do target/release/examples/mesh_do --limit 4
```

- `dy` is profile height minus front height in mm. Positive `delta` means
  the hit projects too far forward. Use `"facing": "left"` for a left-facing
  profile. The script reverses the horizontal depth direction for that view.
- `sideDX` compares the visible half-width from the side at the target Z
  with the width marked in front. Inspect the hit part and the near surface.
  A jaw estimate once missed by 29 mm from the front and 4.5 mm from the
  side. The front ray met the cheek first. Check an oblique view and a
  horizontal section before carving into a cheek to reach a hidden jaw.
- `--limit` checks both height and depth for observed points. Choose it from
  source resolution and registration uncertainty. The example allows 4 mm.
  Estimates and side widths are diagnostic. A missed primary ray always
  fails. Save `--json` before and after edits to compare like points.

Change the cross sections and the relief between them. Check curvature and
silhouette again after subdivision. Inspect the planes between landmarks
under side light before restoring the material. Two views constrain the
surface but leave parts of the cheek, jaw and back of the skull uncertain.

## Review the blockout before adding features

Start with the cranial vault, jaw, neck and a continuous facial surface.
Turn the brow into the temple, cut the socket beneath it and carry the
cheek wedge toward the ear. Check the width of the chin against the
mouth mass. Rotate under the jaw and behind the ear. A raised jaw edge
should fade into the neck before it reaches the nape. Save matched clay
views before adding eyelids, lip returns or ear folds.

Trace left and right borders separately. Save absolute Y in mm as each
JSON key and signed [left X, right X] in mm as its value. Record which
rows estimate skin under hair. Exclude rows where neck or ears supply
the extreme X instead of the jaw. Keep the original face selection and
its child polygons through subdivision. A weight threshold can silently
include the ear root. Run both views with the same registration each time.

```sh
tools/mesh/profile-error.sh head.json front.json --view front --part face
tools/mesh/profile-error.sh head.json profile.json --part face
```

Keep a separate assessment of the nasal wing and mouth corner. In
Dunlin B1, the profile improved from 5.54 to 0.82 mm while the mouth
corner drifted from 3.28 to 3.92 mm forward. Inspect the clay at the
same scale and report that regression alongside the outline scores.

### Compare the surface inside the silhouette

Save `portrait-depth --json` for the isolated head before and after
each pass. Run `tools/mesh/compare-portrait.sh before.json after.json`.
Read both axes of each paired point. Negative improvement means the
absolute error grew. If a separate eye is the intended first hit, pass
the actual part name, for example `--before-part 'eye centre=eye_l'`.
The tool checks the front or rear hit. Inspect the side ray in section
because its part name is absent from the probe output.

On Dunlin B2, moving the nasal wing back brought its front depth error
to 1.54 mm while the side error reached 12.86 mm. At that depth the
cheek projected across the ray. Plot a horizontal section through the
tip, wing, fold and cheek. Adjust the transitions together. Keep the
wing rounded as it meets the cheek and check the base from below.

Check the upper lid arc and lower lid rim around the same globe volume.
Compare the native surface with smooth clay. A continuous grid can
suggest an opening in clay while the native rim looks stepped. Test
actual lid contact only after constructing a separate globe and returns.
Keep a generated third angle labelled as an interpretation. Reserve
independent photographs for a test of likeness.

### Check the turn from the mouth into the cheek

Render bare clay at the same scale with soft light and again with a
light far to one side. Look for paired pits at the nose wings, a flat
upper lip with steep sides, a straight ledge under the eyelid and a
narrow vertical highlight on the chin. Compare with an actual human
photograph or scan. Record expression, pose and scale differences.
Use another subject to test whether the form is plausible. Keep the
chosen sitter as the source of dimensions.

Trace three horizontal rows just above the lip seam. Compare the front
depth from the centre through the lip corner into the cheek. Check
that no ray passed through the mouth. Move off the seam if it did.
Dunlin B3 hit its mouth corner within 0.61 mm yet fell back about 15 mm
over the preceding 10 mm. A point check missed the steep sides. Adjust
the broad curvature first, then restore the seam and corner folds.

Run `tools/mesh/face-section.sh HEAD FIXTURE` from the engine root
with paired frontal skin samples on both sides of the centre. See
`assets/source/dunlin-review/sections.json` for the layout. Read
`centre_drop_mm`, `drop_mm` and the steepest segment together. On B4
the outer 10 mm fell back 8.4 mm instead of 15.1 mm, but the inner
15 mm went from 2.6 to 11.6 mm. The lip looked pinched in the middle.
Plot the entire curve before accepting an improvement in one interval.

Check the corner and nasal wing from the side after changing the cheek.
A nearer cheek can take over the ray even if it still hits skin.
Exclude the globes, lid margins and socket returns from broad smoothing.
Repeat the opening and intersection checks after applying all edits.

### Verify the eye and nostril openings

Cut the skin grid back far enough to fit new loops around each opening.
Keep the upper fold separate from the lid margin. Follow the globe with
the inner lid, then turn the margin into the socket. Check the tear duct
and outer corner from below. Use an iris guide on the globe to judge
coverage with the head at rest. Keep a clay view for comparison.

Shape the nasal tip, wing and central column together. Roll each nostril
rim inward and up into a closed recess. Cut a vertical section through
each opening. Trace parallel rays from below across the column, floor,
rim and cheek. Pick the local rim peak before measuring depth. On Dunlin,
a sample 1.8 mm beyond the rim hit the slope toward the cheek.

In the engine checkout run `tools/mesh/aperture.sh HEAD.json SAMPLES.json`.
Use `--help` for the fixture format. A project can supply its own probe
executable with `--mesh-do`. Give each eye centre and flank the expected
globe part and each lid the skin part. Use parallel rim and floor rays
with a depth range specific to this head. Run the same fixture on a
solid blockout to show that the test can fail. Check margin clearances
and intersections on the cage and the smoothed result separately.

Use `tools/mesh/eye-span.sh HEAD.json eye_l X_MM Y_MM` in the engine
checkout. Repeat on the other side. Compare visible globe widths on
the same pupil row and heights on the same column. Measure the full
distance between lid corners separately. Include the inner corner
tissue in the latter. Increasing the globe radius to reach a tear
duct can spoil the lid fit.

For the lid arc, add `--columns -6,6` to that command. Choose offsets
inside the visible globe for the specific head. X is signed in model
space, so the inward offset changes sign across the face. Record both
upper and lower offsets at each column. Keep the comparison row fixed
across revisions. If the centre of a column hits skin, inspect the crop
before interpreting the failed measurement.

Dunlin B5 gained 3 mm of visible width with a slightly lower central
height. The outer socket depth error also increased. Check the profile
and an oblique iris view before accepting a wider aperture. Preserve the
globe's rotational shape for moving eyes. A horizontal stretch can fit a
static lid yet change clearance when the eye turns. Check the full gaze
range and blink on the evaluated mesh before rigging the final head.

### Check the globe and blink together

For a spherical eye, test every native globe vertex about the intended
rotation pivot before fitting the lids. From the engine root run
`tools/mesh/globe-fit.sh HEAD.json eye_l X_MM Y_MM Z_MM RADIUS_MM`.
Use the actual pivot, including its depth. A fitted centre can hide an
offset pivot. B5 missed its nominal radius by 1.17 mm. A sphere passing
this check can still have gaps at its margins or collide with a lid.
Exclude intentional corneal offsets from claims of perfect sphericity.

A ray on a shared vertex may hit a back face. Inspect the same location
just to either side. If both neighbours agree, retain the failed sample
and repeat both versions at the same finer pitch. Never count a back
face as valid skin or silently replace a missing edge with zero.

Give the thin lid margin and the fold above it separate curves. Wrap
intermediate lid poses around the globe. Let the upper fold flatten
during closure. Check the [motion procedure](ANIMATION.md#check-gaze-and-blink)
before accepting the shape.

### Preserve the corners through closure

Give each corner its own connected quad patch. Keep the perimeter shared
with the surrounding lid. Bias the medial patch outward and taper the
lateral fold into the temple. Check the shaded result before adding the
waterline. Remove replaced interior vertices and verify winding, loose
vertices and triangle angles. In B7, four insets initially left 60
unreferenced vertices. Reusing those indices kept the final mesh clean.

Space the margin vertices along the closing seam. Carry their displacement
through adjacent rings with a smooth falloff to the fixed socket. Preserve
the angle of the lip of the lid as it rolls over the globe. Relaxing
the rings can reopen a slit after subdivision. Check both surfaces.
See [gaze and blink](ANIMATION.md#check-gaze-and-blink) for the strain probe.

## Moving eyes and lips

A ray at the centre of a painted eye once hit skin only 0.46 mm from
the cornea target. The 4 mm depth test passed a face with no eyeballs.
For separate eyes add an optional field to the registration, for example
`"expected_parts": {"cornea": "eye_l", "outer canthus": "body"}`.
Use the actual names from the mesh and the landmark table. The command
above now fails if the primary ray hits a different part. Check the result
with the eye open. To probe a blink, put
the positions returned by `sample_clip` into a temporary copy before
using `probe`. That command reads the document surface at rest.

1. **Build the orbit around the eye.** Mark inner and outer corners, upper
   and lower lid peaks, cornea and brow separately. Measure how far each
   corner recedes in profile. The width between the corners includes soft
   tissue beyond the globe. Scaling the eyeball to fill that width makes
   the lid bulge. Fit a round globe and a small corneal dome, then turn
   the skin through a wet margin and back into a closed socket. Keep the
   iris, pupil and catchlight off the skin. Check a closed lid in colour
   for a second eye left by the front projection.
2. **Fit the blink after smoothing.** Save both margins in one ordered loop
   per eye with a vertex at each corner. Pair the two arcs at matching
   horizontal positions. Pick a meeting height nearer the lower lid.
   For each vertex measure the angle to that height around the lid pivot
   in the YZ plane. Check whether the vertex can reach it. With two
   normalized quaternion influences, an identity head and a lid rotation
   of A, the lid weight for a turn t is
   `sin(t/2) / (sin(t/2) + sin((A-t)/2))`. Use consistent signs and units.
   Fade into the socket and pin the corners. One constant weight left a
   crescent of exposed globe next to the temple.
3. **Make a real mouth opening.** Give the lips separate contact rows
   joined at the corners. Roll them behind the visible lip edges, then
   bridge to the cheeks, palate, floor and a closed rear wall. Seat the
   upper arch in the head and the lower arch in the jaw. Parent the tongue
   to the jaw with an independent control. Check the tongue tip, rear
   molars and gum margins from inside at maximum opening. A closed-mouth
   photograph leaves tooth shape, bite and tongue placement inferred.
4. **Test the exported controls.** Sample open, closing, closed and reopening
   lids, then sealed, open, spread and rounded lips. Check both ends of
   each rim and the centre in front, side and oblique clay views. Measure
   signed vertical gaps, depth offsets and globe exposure separately.
   Matching heights alone cannot establish contact. In one test all paired
   heights matched within 0.1 mm and the globe still showed through 0.74 mm²
   of lower lid. Rasterize triangles from the posed mesh in front and oblique
   views. Count samples where globe depth is ahead of skin depth. Check
   that the open eye registers first. Adding clearance over the outer
   sclera removed the exposure at 0.1 mm sample spacing.
5. **Check local strain.** Taper jaw influence into the corners. One 0.15 mm
   lip edge stretched 5.16 times during speech before the corner weights
   changed. Afterward it was 2.67 times.
   Check the surface between poses and [test the layers](ANIMATION.md#the-head)
   over a moving base.

### Check the hidden returns

Run the [soft-body review](../mesh-critique/GATES.md#soft-bodies-in-motion)
inside the socket and mouth as well as outside. A blink passed globe
coverage while a triangle near the outer corner compressed 92×. Compare
both triangulations in partial closure and reopening. Leave space for
the wet margin to turn around the pinned corner. Carry each column's
rotation through the return and taper into the socket. Verify the seal
again from several angles and vary the upper and lower controls separately.
Test opposing margins with [crossing_quads](../../docs/systems/mesh-checks.md#animated-surface-deformation).
A fully covered eye still had 68 crossing pairs. Ease the local rotation
at the first contact, then recheck the uncovered area. Apply the same
test to the lip seal. Leave room in bind for the travel of both controls
through the inner rows as well as the visible edge.

At the lips, distribute the corner pull over the inner cheek. Average
weights along connected edges with greater weight on short edges. Keep
the ordered upper and lower arcs distinct. Transfer stray influence from
the opposite lip to its parent rather than allowing both lip controls to
pull a point apart. Check open, rounded, sealed and intermediate shapes
with a moving neck. Compare tooth, gum and tongue clearance. An isolated
stress rotation far outside the rig limit needs a separate report.

## Leave room for hair

Fit a complete shaved skull first. At the temples, crown and back, estimate
the skin surface inside the visible hair contour. Take more height out under
a swept fringe than under clipped sides. Preserve the brow, ears, facial
width and neck anchors. Keep the exposed scalp free of hair colour.

Put the cut in an optional slot. Fit roots to the scalp, taper their lift
towards the hairline and add height and forward sweep independently. Measure
the colour fade from the final rim on the mesh. A height-only fade cuts
straight through a sloping temple or a fringe that overhangs the brow. Check
the reference outline **with** the style enabled. Hide it and inspect the
whole skull, temples, behind the ears and the nape again. Look up and down
in pose to catch a floating rim or scalp breaking through the cut.

## A head built from cross sections

The engine checkout includes Dunlin's [original front and profile portrait](../../assets/source/dunlin/portrait.png).
It depicts a fictional adult. The [source record](../../assets/source/dunlin/CREDITS.md)
identifies the generated sheet and its checksum. Keep it at native size.
The projection reads pixels directly from that file.

1. **Register each view.** In [Dunlin's projection](../../scripts/rust-tools/src/bin/dunlin/finishes.rs),
   the midpoint between the eyes is at pixel (385, 393). The eyes are about 210 px
   apart on the sheet and 62 mm apart on the head. Check the chosen
   scale of 3.32 px/mm against the chin and brow. Align the profile
   separately at the ear, nose and jaw. Recheck the landmarks when
   the source changes.
2. **Shape the bare head and neck together.** In [the head pattern](../../assets/source/dunlin/patterns/head.json),
   one surface runs from below the collar to the crown. Give the nape
   its own curve. Round the chin at equal distances along the surface,
   then restore the rising jaw edge locally below the ear. Fit collars
   and straps after the uncovered profile reads well.
3. **Place samples where the surface turns.** Run a column through
   the nose tip and add rows through the nostril wings and lid margins.
   Round the bridge into the tip, recess the nostrils underneath and
   check the projected openings from below. Wrap the lids over the eye,
   taper the corners and let the upper lid cover part of the iris.
   Halve the column count as the crown narrows.
4. **Join the ear at its root.** Cut a patch out of the head and give
   both regions the same boundary vertices. Turn the free rim back
   underneath itself. At the front of the lobe let the skin sweep out
   onto the cheek. Look up from below to check where the shadow ends.
5. **Keep the approach to the ear level.** A smooth join can still feel
   raised a few millimetres in. Trace horizontal sections from the cheek
   up to the opening. Keep the cheek plane across that strip. Shape the
   tragus separately by curling its edge towards the hollow behind it.
   Check that fold in clay and [align the shadow](../pbr-materials/SKILL.md#4-read-the-maps)
   with the hollow. Flattening the whole front erased this detail on Dunlin.

5. **Check the ear again after binding.** The shared cheek edge, the
   lobe, the tragus and the free rim should follow the skull together.
   Keep neck weights below the jaw. Turn and nod the head with the
   helmet off. Compare a grazing view of the cheek with a profile of the
   canal. A flat approach to the ear can coexist with a raised flap and
   a shadow inside it. If only the lit view shows a line, inspect the
   projected colour, normals and occlusion before changing the shape.

Use the [Dunlin checks and matched views](../../docs/plans/dunlin-review.md#shape-and-fit)
to review the result. The cage dimensions below apply to the v2 template.

## 3. Build the cage from the targets

- Put the targets in the design script as surface points, then the cage points. A convex cage point sits 3 to 5 mm outside its surface target (the nose tip, the chin), because the subdivision pulls it in. Run `face_measure`, read the misses, move the cage, run again.
- **Eyes**: a real eyeball sphere (radius 12 mm, a 1 mm cornea dome) in its own part; five lid rings: crease, lid fold, lid front, lid margin, and a tuck that turns back into the socket behind the eyeball. The upper lid sits 3.4 mm off the ball, the lower lid 1.2 mm. Keep the rings in order at the canthi (crease outside fold outside front outside margin); crossed rings fold the faces and flip their UVs. Cut the eye's UV island along the crease ring: in the head's island the socket stretched faces 130 times.
- **Nose**: a straight dorsum from a sellion 7 to 8 mm behind the glabella; the tip 4 mm proud in the cage; the nostril rim and cavity on the underside so the nostrils face down; the alar-facial groove at the c1 column.
- **Mouth**: philtral columns 4.5 mm off the midline, with creases on the columns and down the groove (without them the subdivision fills the groove); the vermilion border is the upper lip's most forward point; the lower lip's fullest point near its border; the corners 20 mm behind the midline.
- **Ear**: build it from a traced side view of a real ear, not from rings. Concentric rings round the concha (helix, scapha, antihelix, fossa, all closed round the front) measured every ridge and still read as rings round a funnel: the user called it "really really bad".
  - Trace one clean side photograph (`assets/source/head/ear_lateral.csv`): the outline, the concha rim, the crest lines of the antihelix with its superior crus, the inferior crus and the helix crus, and the landmarks of Gray's fig. 904 (add the incisura anterior between the tragus and the crus root). Check the tracing with an overlay before you use it.
  - Topology (`design/spoke.rs` `rings`, `head.rs` `add_ear`): 24 spokes from the cavum to the outline; loops cross them. Behind the ear: the attachment (12, on the skull under the concha's back wall), the back of the concha wall, the back of the scapha, the back of the helix. Round the rim: edge, crest, inner lip. On the front: nine loops evenly down to a 12-vertex floor. The 12-to-24 steps are pentagons. The relief is a height field per vertex (ridge lines, bowl, bumps), so features do not follow the rings.
  - Point each even spoke part of the way (0.3) toward its head-grid hole vertex. With spokes picked by arc length only, the skin rings between the hole and the ear twisted.
  - On the attached front, make the ear's edge a ramp of the back loops just inside the outline. Back loops laid on the cheek (or a raised skin fillet there) stood up as a fin along the whole front and folded faces past 170 degrees.
  - Keep every back loop at least 2 mm under the front surface above it, and the skin fillet behind the ear at 1 mm (it was 3 mm, over an attachment at 0.8 mm): a back loop over the front made a spike at the helix root.
  - The front of the ear has no root edge: the tragus and the helix crus run into the cheek. Keep the attached front edge's loops level with the cheek and out of the head smoothing's lock (`ear_skin_l`); clamp a back loop under the front surface only where the ear stands free (on the attached edge that clamp dug a 0.7 mm groove, a ring round the root). Gate: `front root: no groove` (0.15 mm or less, rows tragus to helix crus).
  - A band along the front with no groove is a curvature ripple: the attachment, the three back loops and the rim were stacked in 1.8 mm, each with its own height, and made a staircase of creases. On the attached front, take every loop height from one smooth field (`design/seam.rs` `Field`: the cheek's fall toward the head grid's hole outside the outline, the concha, tragus and crus inside, blurred 2 mm across the edge), spread the edge loops over the band to the third rim loop, and put the attachment loop 3 mm out on the cheek (its 12-to-24 pentagons and the 3-valent vertices after them made the stripes when they lay on the curved seam). Do not even out ring heights spoke to spoke there: it made ripples across the rings. Let the crus root rise from the edge's height (a 3 mm cap there was a knob). Gate: `front seam: no ripple at edge` (largest curvature ripple 0.8 of the render's colour range or less; the banded ear read 1.30).
  - Where the ear changes from free to attached (the top front, where the helix root meets the temple), keep the attachment loop at its free place until the free weight is under 0.45 (`SEAM_ATTACH`), and turn the skin rows to within 75 degrees of the attachment ring's outward normal (`SKIN_TURN_MAX`). A linear fade put the attachment inside loop B1 on one spoke and outside it on the next, and the head grid's hole corner lay along the ring, so the skin rows ran along it: 8 faces folded to 174 degrees (issue #567). Probe: `target/release/fold-probe DOC [LIMIT] [--offset X Y Z]` (the templates test's ear-zone fold check, with the nearest cage vertices).
  - Make the canal's mouth the deepest point (a dimple behind the tragus): the concha checks look for the floor there.
  - Gate: `target/release/ear-gate DOC.json [--offset X Y Z] --png OUT.png` (outline IoU and distance against the tracing; ridges and grooves at the landmarks; horizontal sections behind the ear for the cranioconchal angle and the scaphoconchal turn; the lower lid against the eyeball). Concentric rings pass the ridge checks (rings put a ridge everywhere); the ring ear failed the outline, the open incisura, the antitragus, both back angles and the lid.
- **Lower lid**: keep the lid's fold ring off the eyeball at the inner corner too (at most 1.5 mm behind the margin, not 4 mm): the subdivided lower lid went 0.8 mm into the eyeball and the ball showed through under the lid. Gate: lid skin 0.05 mm or more over the eyeball, margin within 0.5 mm of it.
- Keep the topology contract: 8 cage columns a side, the 28-vertex neck ring, the eye and mouth loops and the ear root ring. A body then takes a new head with `soldier-s1-head-v2-swap`: delete the old head, its eyeballs and the top row of the neck bridge, place the template at the old offset, and bridge the rings.

- **Jaw, chin and neck**: the face template ends at the neck ring, so the jaw border and the neck are body work. On a rigged, dressed character, change them with one displacement field by position (`target/release/character-fit reshape` and `field.json`): build it on the bare body's skin, and give every other document (the dressed character) the field from the nearest skin vertices. The collars, the chin strap and the chin cup then keep their gap to the skin (`target/release/character-fit layer-gaps`), and the weights, the UVs and the slot shapes stay. Skip the eyeballs, the ears and the eyewear. Make the lower border of the mandible a step across it (out above, in under it, along the radius from a vertical axis behind the jaw), and raise the angle so the mandibular plane rises 15 to 25 degrees from the chin. Lift the submental onto a near-level line to the throat with a lift of d (1 - d / D), so rows do not cross. Gate: `target/release/jaw-gate` (it failed 5 of 9 on the 2026-12-11 soldier).

## 4. Look, and record what is not fixed

When the chin profile turns up to the cheek, stop the change below
the ear. Check the rear of the skull on independent sections. Round
the turn under the chin over a distance along the surface. Counted
rows can span very different distances near a lip or chin. Keep the
corner of the jaw visible in the low three-quarter view. Check both
the [profile and the lit result](../mesh-critique/GATES.md#body-and-head).

- Render front, 3/4, side and a low side, flat-shaded, curvature and wire, as one contact sheet per round, and a before/after pair on the body.
- Not fixed at cage density on the v2 head (S4 sculpt): the lips read as two bars; the subnasale is 6.8 mm off the photo profile; the ear's front blends into the cheek in clay, but the curvature render still shows short streaks at the helix root above the crus and a soft line down the tragus front (the spoke fan is thin there); the concha floor shows the spokes' pole as a faint spiral; the medial canthus has no caruncle, so a dark wedge shows at the inner corner of the eye.
- Ear renders: side straight at ear height, 3/4 front, 3/4 back and back, clay, flat and curvature, on one sheet per round (`target/release/character-fit ear-views DOC.json OUTDIR LABEL`).

## Torso outline (found on the same body)

- A "slight step" in a plan becomes a hard step at cage density (rows 3 to 5 cm apart). The S1 torso's side profile was a polyline: a point on the pectoral, a dent under it, a step at the rib edge, lumps down the belly. Its landmark widths and depths all passed.
- The gate `cargo run -q -p genos-character --bin torso-profile --` reads the outline: the kink along the side outlines and the front midline (12 degrees), bumps on the front (3 or fewer), and the face-normal band across rows on the chest and belly (20 degrees). It failed the S1 body at 35.4 and 75.7 degrees.
- `soldier-s1-torso-smooth` lays the front and back into smooth masses (Gaussian depth, sigma 2 cm across and 2.5 cm down, faded at the region edges and at the turn onto the sides). Two passes took the S1 torso to 8.6 and 15.0 degrees. The pectoral is now a broad soft plane; add a rounded lower border in the S4 sculpt, not with cage steps.

## Test the returns behind the lids and lips

1. Place the globes before the lids. Draw the opening and work outwards to
   the brow and cheek. Turn the rim inwards with enough rows for its depth.
   Keep the socket outside the globe and inside the face. Check each corner
   from below. Follow the same sequence around the lip opening and oral pocket.
2. Match the ear boundary count to the opening in the skull. Review the
   approach in flat light. A bright shelf below the lobe can survive a
   watertight join. Relax the cheek side separately from the free rim.
3. Exclude socket and mouth interiors when sharpening external landmarks.
   In H1 a brow edit also displaced the inner wall into both globes.
4. On the control mesh and the evaluated surface, build a triangle bounding
   volume hierarchy over the skin and eyes together. Count each intersecting
   face pair once, excluding faces that share a vertex. Group hits by feature.
   Inspect the shaded and wire views even at zero hits. The test skips
   adjacent faces and cannot prove clearance during a blink.
5. Freeze the registration before comparing shapes. Sample the frontmost
   edge crossing each reference height, keep signed residuals and report
   missing rows. Inspect an independent view. A profile fit can hide a
   narrow jaw or eyes that sit too deep.

### Let opposing margins slide along their contact surface

In H2, setting each lid to the same height left 7.03 mm² of visible
globe per eye after smoothing. Give the wet edge a contact row between
the front rim and the socket return. Align both sides to a common sloped
surface that follows the globe. Allow vertices to slide along that surface
as you redistribute strain. Pinning the entire row can compress the corners.
Check the unmodified cage, the smoothed result and the exported clip.

Drive the jaw, lip seal, smile, rounding and tongue separately. Test
their combined peaks. A neutral dental fit passed while lower teeth
crossed the inner cheek on opening. Check that the teeth clear the cheek
and tongue, then inspect the open mouth in the light. Keep tracking the
peak strain between keys even after the individual control sweeps pass.

## Transfer facial volume while retaining the sitter

Use the [registered face fitter](../../docs/systems/mesh-kernel.md#fit-a-registered-face)
when a compatible static head and registered scan are available. Keep the
full donor reconstruction separate from the portrait. Set aside front
oblique, low and near-profile views before fitting. Record the same rays,
miss counts and regional error before and after. A cheek can dominate
an aggregate while the nostril rim drifts. Inspect the underside and
keep the original aperture rays. Refit a failed opening before accepting it.

Protect the full blink and globe envelope. In [B11](../../docs/plans/dunlin-b11.md),
protecting only the visible lid let an edge stretch to 1.69 times rest at
closure. Replaying the blink after widening the mask brought this to 1.54.
Use a different person's closed-eye scan only for surrounding tissue.
Keep the subject's profile constraint active. The first partial transfer
improved donor depth but raised Dunlin's own profile error to 1.42 mm.

Keep the previous preservation report. Identify every changed region,
including intentional changes. Require unchanged parts and lid vertices,
aperture checks, rig playback and a separate view of the sitter before
adopting the next baseline.

## Check an open face in motion

On a [B11 cage](../../docs/systems/mesh-kernel.md#rebuild-the-b11-facial-openings),
fit the volume first. Keep the original rest surface and registration.
When the last profile section cuts through the forehead, inspect the
centre and temples in grazing light. Blend to the subject across the
whole affected area. A narrow centre patch can leave lateral dents.

Use open-eyed evidence for the lower lid roll and upper crease. Record
whether you have scan geometry or only a preview. Keep the upper fold
off the moving margin and replay the full blink. In [B12](../../docs/plans/dunlin-b12.md)
an early fold stretched a blink edge to 1.62 times rest. Moving it
above the fast part of the lid restored the previous 1.54 peak.

Check each nostril from below and from the front. Match wing thickness
and the direction of the return as well as its depth. Replace the lip
seam with a continuous return. Diffuse jaw weights along connected
edges so they cannot cross the gap. Taper into the cheek. Keep upper
teeth fixed to the head and transform the lower crowns only once.
Inspect a section and a first-hit ray through the opening. Sweep jaw,
cheek lift and their combined peak. A small rest gap still needs a
separate contact test before you claim the lips can seal.

## Test the edge flow on a sparse face

Use the [shared loop review](../mesh-editing/SKILL.md#check-where-the-loops-go)
before fitting more detail. Keep the existing head as the comparison.
Trace the loops from the upper and lower lids through both corners,
then from the nostril wing past the lip corner and into the cheek.
If each feature ends in a rectangular frame, test a route along
the cheek before increasing the resolution.

In [B13](../../docs/plans/dunlin-b13.md) two short edges joined the
upper and lower lid runs. Moving poles outside the corner boxes helped
closure, yet the open inner corner became sharper. Compare rest,
partial blink and closure on both the cage and subdivided surface.
Record ray coverage as well as turns. Check the back of the lid
when peak strain moves away from the rim. For a recessed feature
count the walls and floor separately, then inspect it along its axis.

In [B14](../../docs/plans/dunlin-b14.md), keeping one quad at each socket
corner let the outer loop turn sooner. Move the inset points inward with
the new poles. A regular ellipse on the stepped border folded a cheek quad
through 168°. Follow opposite edges around the lip opening until the walk
returns through the other lip. Check where the outer bands join the nasal
wing and turn under the chin. Budget the rear wall separately. Test a small
jaw opening and corner lift before adding teeth. Record the actual gap,
since reducing motion can hide excessive strain.

### Preserve ears when rebuilding a head

Save the last accepted ear and its root loop before replacing the loft.
Count the rear surface and join in the budget. When reducing spokes,
keep the roll, inner shelf and bowl. Reduce posterior rows separately.
Match the start and winding of the boundary on each side before welding.
[B15](../../docs/plans/dunlin-b15.md) joined 56 rim samples to 28 skull
edges per side. Keeping too many posterior rows caused seven lobe
intersections. Compare the profile, underside and rear against both the
old ear and the donor. Report which side was fitted and which was mirrored.

Trace the bands from below the orbit past the wing to the jaw. Refit
depth after redistributing the cheek edges. When inserting a support
loop between two animated loops, preserve its rest offset and interpolate
their motion. Retest at the original jaw gap and in combination with a smile.

### Separate the layout from the surface fit

Trace paths across the nose bridge and around the chin in a front view,
then inspect their spacing and the brow silhouette at three quarters.
Mark intended turns and places where loops end. A regular row may still
produce a hard ridge when depth changes too fast. Compare edge bends,
length ratios, adjacent face turns and pole locations separately.
Do this on the cage before judging the smoothed face.

In [B16](../../docs/plans/dunlin-b16.md) a continuous band across the
brows initially made the worst 5% of row bends sharper. Smoothing depth
locally helped. Raising the bridge too far intersected both lower lids.
Fade edits before the moving lid rows. Transfer motion across the new
support rows and retest the blink, frown and brow raise on two shapes.
Check the original surface again after fitting. A cleaner wireframe
can still lose the nose or soften an intentional brow overhang.

## Review a low-poly plane study

Name the intended shadow break before fitting. For example, keep a
short plane below the outer eye and let it fade well before the ear.
Lock the scale, camera, light and expression. Mark the brow, cheek
and ear on the flat cage. Show the reverse angle and the profile
beside each edit, including one rejected pass. Check the silhouette
against the original at the same scale. Then subdivide once. A
recessed eye can disappear even when the wire looks orderly.

Separate a diagonal inside a quad from a ridge across several rows.
Use [the two probes](../../docs/plans/dunlin-b17.md#reproduce) before
adding rows. For the former, redistribute depth among the four corners
and check both triangulations. For the latter, taper the displacement
over neighbouring rows and inspect both sides in fixed spatial boxes.
Keep the lip seam and lid margin out of cheek relaxation. Repeat on a
wide and a narrow head with identical connectivity. Keep any sealed
eye or lip studies separate from the moving template.

## Transfer a closed-mouth pose between heads

Measure each lip corner against the midpoint of the upper and lower
seam at rest. Set a signed target for the intended expression. Scale the
displacement by the remaining distance and the local mouth width.
Inspect both corners, the central lip roll and cheek response in the
same light. A head that already smiles may need very little movement.
In [B18](../../docs/plans/dunlin-b18.md) one shared displacement left
the broad and long smiles 9 mm apart. The fitted corners agreed, but
the long frown still compressed one edge to 61% of its rest length.
Check strain separately. A shared face list alone proves neither result.

Save each shape key from the basis with the others at zero. Reopen the
file, check the starting values, and compare intermediate vertex positions
to the intended targets. Inspect intersections on both the cage and its
subdivision. Keep the view that shows the defect even if the other passes.

## Check a textured portrait with the groom removed

Lock the camera. Compare untextured clay, painted skin with hair meshes
hidden, and the full groom. The painted roots can hide a gap even with
all strips off. Look under the moustache and along the lower lid in clay.
Check the crown from behind in the actual viewer once maps settle.
List which hair layers and maps reached it.

For tapered strips, map distance along the centreline to one UV axis
and use the measured width at each station on the other. Give the tip
finite width. A constant width left p95 stretch at 31.10 in
[B19](../../docs/plans/dunlin-b19.md). The measured taper reduced it to 1.53.

### Fitting a photographed sitter

Lock scale, eye origin and camera before comparing the old and new heads.
Measure visible profile depth and frontal half-width on the ungroomed
surface. Inspect overlays too. The same contours used to fit a head
cannot establish identity. Compare lid coverage, mouth slope and ear
position separately. Record guessed colours for monochrome references.

After moving the lips, isolate colour and inspect both corners without
the beard. Recompute the cavity mask in lip coordinates. A fixed depth
threshold painted black blocks on the [first B20 pass](../../assets/source/dunlin-b20/studio.jpg).
Check the nape and under-chin planes after changing jaw width. Hide fine
strands to see the actual coverage of a reduced groom.

### Repeat a portrait in another session

For the B19 to Tilghman exercise, use [photo_fit.py](../../tools/mesh/photo_fit.py).
Pass a floating copy of head and eye vertices in mm relative to world
Y 1.684 m, zero-based head quads and the trace folder. For example,
`fit(vertices_m * 1000 - [0, 1684, 0], quads, Path("assets/source/head"))`.
The corrections encode this sitter. Use a different subject to evaluate
generality. Keep native IDs when deleting parts and index UVs by both
face and vertex ID.

Mark the part on the photo and draw arrows on each side before transferring
a groom. Moving roots with the scalp preserves the old sweep. Check the
two directions, temple length, brow mass and nape against the photo where
visible. After shaving, inspect the bare colour beneath the chin and from
the ear to the lip. Repaint the mask using the fitted faces and their UVs.
Removing ribbons alone leaves the painted roots behind.

Use the [matched cameras and groom checks](../../docs/systems/mesh-kernel.md#review-a-second-attempt-on-the-same-portrait)
for both attempts. Record which maps were inherited and which came from
the new photos. Save the first failure before painting over it.

### Build a new clean-shaven portrait from a front view

Use [build-portrait.py](../../tools/mesh/build-portrait.py) in the engine
checkout with the B19 family when template reuse is appropriate. See
[recipe controls](../../docs/systems/mesh-kernel.md#build-a-frontal-portrait).
Mark both pupils in pixel coordinates first. Use 63 mm divided by their
pixel separation to estimate landmark distances. Choose the base of the
nose, mouth seam and chin relative to the eye line. Compare widths against
B19 before setting scale factors. A frontal photo cannot establish the
profile. Keep estimates separate from measurements.

Choose skin, hair and iris colours and groom settings explicitly. Use
a null part and short length for a close crop. Review with the matched
studio and viewer commands above. Look at the cheek, mouth corners,
temples and crown at full resolution. Keep the recipe with the source.

Before refining a new face, compare a frontal render and the source at
the same pupil spacing. Measure the outside ear span separately from
cheek width. A wider jaw can push both ears out. Check the lip seam,
bridge and lower lids in clay and at 30 cm in the target viewer. See the
[Pinkett retry](../../docs/plans/pinkett.md). Freeze the front-only result
before revealing a reserved angle. A good frontal outline can still
underestimate nasal projection.

### Adding a profile to a front fit

Freeze the front fit and record its side error before using the profile.
Align both views at the pupils, check head pitch, then register over
several bridge rows. A single landmark dragged a ridge across Pinkett's
nose. Blend corrections over different widths at the bridge, tip, lips
and chin. Check the unshifted contour and front widths again. A fitted
profile can hide a poor three-quarter alar transition.

Seat the lid margins on the globes before baking. Compare projected eye
openings and inspect both canthi in clay. Check lip contact separately
from roll volume and cavity shade. Require a separate blink and speech
test before using the resting fit for animation. See the
[B21 example](../../docs/plans/dunlin-b21.md).
