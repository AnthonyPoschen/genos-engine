# Dunlin mesh review

Dunlin is an animated character study of a U.S. Army soldier in Iraq in 2003.
The [sources](../../assets/source/dunlin/CREDITS.md) include the original
reference sheets and rebuild steps. The earlier soldier remains intact.

[Finger shading](../../assets/source/dunlin/review/shading.jpg) ·
[Finger roots](../../assets/source/dunlin/review/knuckles.jpg) ·
[First pinch comparison](../../assets/source/dunlin/review/hands.jpg) ·
[Motion and bones](../../assets/source/dunlin/review/motion.jpg) ·
[Ear attachment](../../assets/source/dunlin/review/attachment.jpg) ·
[Ear colour](../../assets/source/dunlin/review/ears.jpg) ·
[Ear shape, eyes and nose](../../assets/source/dunlin/review/features.jpg) ·
[Jaw and shoulders](../../assets/source/dunlin/review/shoulders.jpg) ·
[Wardrobe in Genos](../../assets/source/dunlin/review/wardrobe.jpg) ·
[Neck and tread repairs](../../assets/source/dunlin/review/repairs.jpg) ·
[Default outfit in Genos](../../assets/source/dunlin/review/final-gpu.jpg) ·
[GLB in Blender](../../assets/source/dunlin/review/final.png) ·
[Clay and wireframe](../../assets/source/dunlin/review/inspected.jpg) ·
[Default silhouette overlays](../../assets/source/dunlin/review/forms.jpg)

## Try the wardrobe

From the root run the following command. Reopen the document if an
editor still shows the standing version.

```sh
./target/release/genos-editor --viewer-gpu \
  --drive '{"do":"open_file","path":"assets/characters/dunlin/dunlin.gmesh"}'
```

Open **Clips**. Select **precision** for the right-hand pinch or
**count** for the left hand. Toggle **Bones** to inspect the joints.
Pause near 2 seconds in **precision** and clear **Gloves** under **Slots**.
**idle** runs for 4.8 seconds. **walk_f** takes 1.08 seconds for two
steps. For travel, advance 1.28 m along local +Z per loop. All four
clips leave the root in place.

Open **Slots**. Checkboxes toggle a slot and round buttons select an
option. Keep **Body** checked. The drawer previews the outfit until the
document closes. Saving a different default requires a native edit.
The portable GLB contains just the default look.

| Slot | Choices and dependencies |
|---|---|
| Body | Base clothing, skin, head and close-cropped hair |
| Helmet | Covered helmet, patrol cap or uncovered head |
| Eyewear | Raised goggles on the helmet, shades on any head or clear |
| Top | Desert blouse, rolled sleeves or the base T-shirt |
| Bottom | Desert trousers or shorts |
| Gloves, boots | Remove independently to show hands and socked feet |
| Armour | The vest carries both front pouches and the pack |
| Pouch L, Pouch R, Back | Toggle each pouch and the hydration pack independently |
| Belt, Belt bag | Removing the belt also removes its bag |

Selecting a cap hides the raised goggles. The choice remains checked and
returns with the helmet. The vest and belt apply the same rule to their
attachments. The slots use parts in this document. The base is clothed
and the hair is part of the scalp material.

## Findings on the installed model

The 13 slots contain 163,008 triangles in total. The native viewer and
GLB both show 115,749 by default. Removing the helmet leaves 106,925,
removing the vest alone leaves 104,472, and removing the belt alone
leaves 113,325. Restoring each returned the viewer to 115,749. The CPU
test exercises visibility logic across all 13,824 selections with Body
on. I checked representative switches and rotations in the GPU viewer.

### Hand and motion review

Dunlin's standing mesh sets the bind pose. The 56 bones include two
neck joints, a forearm twist joint on each side, toes and three joints
per digit. The hand and its glove share a joint chain. The 13 slots
remain native to Genos. The GLB includes the default outfit and all
four clips. Both formats use linear blend skinning. The motion is
authored here, with no other character, rig or animation as an input.

[Compare the earlier poses](../../assets/source/dunlin/review/hands.jpg) at
2 seconds in the right-hand pinch. The first pass looked closed from
one direction because the thumb approached the middle of the index.
The table measures the closest sampled surfaces of the two distal
segments in the saved native mesh. Negative distance means overlap.

| Surface | First pinch | Current open | Current pinch |
|---|---:|---:|---:|
| Bare | 5.75 mm | 58.78 mm | 0.19 mm |
| Leather | 4.02 mm | 57.65 mm | −0.62 mm |

The thumb grows out of the palm through a wide opening. The knuckles
step down to the little finger. Baked creases, stitch channels and
nail beds follow the same cross sections as the finger weights.
The glove and skin have different thicknesses. The vertex samples
allow a small clearance or overlap at the hold. They cannot prove
collision-free grasping on an arbitrary object.

Run the following command after rebuilding the installed files. It
uses Genos to sample both sides of the grip, all five counting poses,
the exposed arms and sleeves, loop endpoints and boot contact.

```sh
cargo test --release -p genos-tools --bin dunlin motion -- --include-ignored
```

#### Finger shading

[Compare the GPU captures](../../assets/source/dunlin/review/shading.jpg)
with gloves off at 1.14 seconds in **precision**. The top row shows the
lit surface and the bottom row isolates ambient occlusion. Both use
the same mesh, pose, UVs and source textures.

The sides of the fingers showed triangles even with a flat normal map.
The colour atlas had reached full detail, but the viewer had already
multiplied a 1024 × 1024 occlusion preview into it. A separate copy of
the original red channel showed smooth shadows. The native draw now
reads that channel from the 4096 × 4096 packed map for both views.

Run `cargo test -p genos-scene-program --features mesh packed_occlusion_keeps`
to check the two atlases in one call. On the failed build, adjacent
black and white samples both read 187 in the lit atlas. They now read
0 and 255. This tests the source detail before streaming. Inspect the
fingers again in the viewer to judge the final shading.

#### Finger roots

[Compare the same angle in Genos](../../assets/source/dunlin/review/knuckles.jpg)
at 1.14 seconds in **precision**. Clear **Gloves** to see the bare hand.
At `5e88fc3f`, each hand was continuous and passed the fold checks.
The three short notches above a flat palm made the fingers look separate.
I used [a photograph of both sides of a hand](https://commons.wikimedia.org/wiki/File:Hand_male_both_sides.jpg)
to judge the curve of the webbing. No pixels from the photograph enter the asset.

The revised skin extends past each knuckle, with a rounded slope into
the pads. The ridges over the four knuckles taper toward the wrist.
Splitting just this area removed triangular highlights.
The shared points follow the palm and both fingers during **count**.

| Bare hand in the bind pose | Previous | Current |
|---|---:|---:|
| Web reach past the knuckle line | 4.65–5.45 mm | 10.22–14.07 mm |
| Drop between adjacent knuckles | 0.91–1.93 mm | 3.15–4.22 mm |

The same motion test command now checks all twelve gaps across both
hands and gloves. All twelve failed on the old asset. The test slices
the saved triangles at fixed landmarks, traces the base of each opening
and compares the dorsal surface there with the adjacent peaks at the
knuckle line. The bounds apply to Dunlin in this pose. The largest edge
stretch during **count** was 2.68 times the rest length on the left hand
and 2.82 on the glove. Inspect the lit surface and wireframe during a
curl before extending the range of movement.

**Review notes**

- The initial coverage check missed the thin thumb. A single native
  test invocation now measures width, contact and opening. The first
  curved glove had eight folded edges at rest. The revised webs have
  zero. Measure the palm and the exposed arm as one surface per side.
- A scan of all 356 stored key times, including loop endpoints, found
  no adjacent face turn above 100° on the hands, gloves, forearms, coat,
  sleeves, trousers or face. Before reshaping the inner sleeve there
  were up to 25 such edges on the right during the pinch. This check
  detects local folds. It cannot rule out stretching or self-contact.
- The first walk lifted a planted boot 2.7 mm. Lowering the pelvis kept
  the boot within 0.6 mm of the floor at the stance keys through 58%
  of the cycle. The walk is for level ground. No controller or runtime
  hand or foot target is included.
- In Blender the GLB imported with 56 bones and all four actions. At
  2 seconds in **precision** every exported vertex was within 0.001 mm
  of a native posed vertex. This comparison covers one pose.

### Shape and fit

The T-shirt and both blouse options follow the same shoulder sections.
The torso and upper sleeves share underarm edges. The vest has open
armholes, and the builder fits its front, back and pads to the finished
blouse. The base is a clothed form. There is no separate bare torso.

The [shoulder comparison](../../assets/source/dunlin/review/shoulders.jpg)
uses the previous installed mesh at `d5ce6e67`. In front and rear views,
the top edge between 95 and 210 mm from centre fell only 4–15 mm and
rose again by up to 8 mm at the sleeve. The new edge falls 38–42 mm
without a second rise. The test reads the first covered pixel in each
column at 1 mm per pixel. The jaw rise measures the change in height
of the steepest chin transition from the centre to 46 mm either side.
The former horizontal step now rises 16 mm. At the nape the sharpest
turn between 2 mm profile samples fell from 12.5° to 1.4°.

The [face comparison](../../assets/source/dunlin/review/features.jpg)
starts after the jaw pass. Each ear now has one continuous surface,
including the rim and bowl. The largest depth change between 1 mm
samples under the eye at 23 mm from centre fell from 3.23 to 0.98 mm.
Across 2 mm steps up the centre of the nose it fell from 5.68 to 4.25 mm.
The bright streak under the eye disappeared in the matched front view.
Some shine remains when looking up at the nostrils.

The [ear colour comparison](../../assets/source/dunlin/review/ears.jpg)
starts with that geometry at `82f6afdb`. The raw profile had bright
highlights on the lobe and around the ear opening. Both ears now share
the temple's skin and pore detail. The [original portrait](../../assets/source/dunlin/portrait.png)
still supplies colour variation and depth in the folds. The subsequent
[ear attachment](#ear-attachment) pass joined each ear to the skull.

The head and neck share continuous rings. The nape uses skin detail
and a hair fade sampled from the portrait. The original two closed
surfaces had a visible ledge. The first texture correction stretched pores
into bands. Separating the fine detail from the colour gradient removed
the repetition. On each boot, 8 of 20 original blocks hung over the rim
by up to 17.16 mm. All 30 revised blocks sit at least 4.31 mm inside
the lower rim and enter the outsole by 1 mm.

**Open fit issues.** The default rest `layer_check` flags 9 of 91 pairs,
down from 19 in the first layered build. The shirt meets the neck,
sleeves and vest. The sleeves meet the vest, the trouser cuffs meet the
boots, and the raised goggles meet the helmet. Both pouches and the pack
overlap parts of the vest assembly. Inspect the visible edges in motion.
The ray test includes overlaps under clothing. Its depth alone does not
say how much material is visible.

The narrower mount check sampled 2,031 points across 13 named groups,
with zero inside and a largest gap of 1.100 mm. It measures the specified
panels against the surfaces named below. A pouch can meet the main vest
surface correctly while crossing its webbing. The hand and forearm use
one shared loop inside the sleeve and glove cuffs. The first walk also
caught a sleeve on the utility pouch and moved the belt through the
vest. Moving the arm outward and lowering the belt by 6 mm eliminated both extra pairs.
The default clip scan flags the same nine pairs across 356 poses.
Other clothing combinations have no exhaustive motion scan.

### Armour over each top

The [pad comparison](../../assets/source/dunlin/review/pads.jpg) starts
with the refitted vest before adding a T-shirt correction. The maximum
sampled gaps were 14.21 mm on the blouse and 24.03 mm on the T-shirt.
The native contact probe classifies inner vertices by their normals,
so thick rims can count in that measurement. A separate vertical check
of the seating surface found up to 20.74 mm of clearance on the T-shirt.

The revised pads follow the blouse with a tapered rim. Switching Top
off applies `pads_on_tee` to the pads alone. The native probe found no
penetrations and a maximum gap of 1.06 mm across 336 samples on each
blouse option and 335 on the T-shirt. The wardrobe test runs the three
contact queries in one call. The default GLB uses the blouse fit.

## What to keep from the earlier experiments

The [Three.js experiment's review at 04810f94](https://github.com/AnthonyPoschen/genos-engine/blob/04810f94/debug/character/review.md)
shows how much stubble and modelled boot laces add. It also records 26
pieces and 56 folds per hand, a painted iris over a ridge and up to
80.78 mm of boot shaft drift despite a planted sole. A trial blend
compressed an edge to 0.19 times its rest length. These are Kestrel's
measurements. Dunlin uses projected skin colour, separate eyes, continuous
finger webs and geometric laces. It takes no geometry or code from that branch.

On the older Genos body, generic evaluation succeeded. Naming the skin
revealed 60 folds and 842 slivers among 10,440 faces. Run the
[old body check](../systems/mesh-kernel.md#check-a-saved-character)
to expose them. Keep that body as a regression input.

## Choosing an authoring path

| Task | What worked | What needs an independent check |
|---|---|---|
| Start a shape | Native primitives, lofts, sweeps and humanoid templates make quick studies. Dunlin builds measured cross sections from Rust patterns, then uses the native store to save them. | Inspect the attached surface. A template can be clean before fitting. |
| Edit a native document | `mesh.doc_command` and local `mesh_do` share a store. Use selections, symmetry, cuts and shrinkwrap for local corrections. Multiresolution sculpting can refine a cage after the loops are in place. | A checkpoint can leave region marks behind. Recheck them. Port durable changes back to the generator before rebuilding. |
| Edit a workbench asset | Keep the workbench project, its recipes and `genos-meshcheck` together. Import to a native document for native tools. | The workbench and native command sets differ. A successful conversion needs a fresh check on the result. |
| Dress the body | For swaps, keep clothing outside the skin hierarchy and fit it using slots. Fit each mounting panel to the actual triangles beneath it. | Putting a coat under the body made a one-island skin check report two. A rigid panel could clear the skin while hovering on one edge. |
| Bake and view | Use `genos-mesh-build` and miss maps for high-to-low projection. Dunlin samples procedural fabrics and the portrait directly in a single atlas. | Keep removable items out of a mount's occlusion pass. Inspect the actual maps in the GPU viewer after the requested mip loads. |
| Evaluate | Measure named surfaces and sampled contacts. Review clay and curvature, then overlays, wireframe and lit close-ups. | A silhouette cannot assess the eyelid ridge. A rest fit cannot assess a moving shoulder or ankle. |

## Repeat the checks

Build `mesh_do` as described in the [system record](../systems/mesh-kernel.md#check-a-saved-character).
Run these commands from the repository root.

```sh
doc=assets/characters/dunlin/dunlin.gmesh
cargo run -q -p genos-character --bin check-form -- "$doc" \
  --surface face \
  --surface glove_l --surface glove_r --surface trousers \
  --references --contact flag,shoulder:coat --contact tape,pack,pocket_l,pocket_r,straps,pack_strap:vest \
  --contact flap_l,tab_l:pocket_l --contact flap_r,tab_r:pocket_r \
  --contact pack_lid:pack --max-gap-mm 2
target/release/examples/mesh_do "$doc" '{"command":"layer_check","poses":"clips","summary":true}' \
  --no-save --full | jq '{ok,poses,checked,failing,new:[.pairs[]|select(.rest==0)]}'
cargo test -p genos-character --test check_form
cargo test --release -p genos-tools --bin dunlin -- --include-ignored
```

For the longer standing-form audit, add `--surface ear_l --surface ear_r
--surface eye_l --surface eye_r --surface tee --surface coat` to the
first command. Each surface also triggers a full rig stress check.

The native document has 82,162 vertices in 98 named parts and regions.
The build found zero boundary loops. The four checked surfaces have
one island each and zero folds at rest. The face, gloves and trousers
retain 0.50%, 0.63% and 0.55% slivers respectively. At 4096 pixels per
side the full wardrobe covered 5,827,398 texel interiors and the GLB
covered 3,720,182, with no repeated interiors.

**The generic form check still fails.** It checks the entire skeleton
against each isolated surface, so it reports the pelvis outside a
glove. It also flags 16,489 vertices whose dominant bone is outside
the two nearest, the unweighted root, and edge distortion under
independent stress rotations. Distance alone cannot distinguish a
rigid helmet or pouch from a bad weight. The stress checks still
matter for extending the motion range. This rig has been reviewed
for the included clips only. The exposed sleeves, hip, neck and
finger joints need another check before using wider rotations.

The earlier silhouette overlays and outfit stills document the
standing mesh before rigging. Compare the current build against
[the motion review](../../assets/source/dunlin/review/motion.jpg).

## Ear attachment

The [matched Genos views](../../assets/source/dunlin/review/attachment.jpg)
show where the shadow ends under the lobe. The front lies against the
cheek and the free rim turns back towards the skull.

- **Clipping.** At `fcc660f0` the head and two ears were three closed
  pieces. Cut an opening on each side and share its 48 boundary vertices
  with the ear. The native head now forms one closed surface. A local
  triangle test found crossings on both old ears and none on the new pair.
- **Raised skin.** The first smooth join still left a ridge. Across nine
  horizontal sections the largest change in cheek height over 11 mm fell
  from 5.65 mm to 0.51 mm. The measurement stops just before the tragus.
- **Lost flap detail.** Flattening the whole strip left only 2.84 mm
  between the flap and the hollow. Shaping them separately restored
  3.57 mm of relief. The portrait shadow now lands inside the hollow.
- **Repeat.** The [test suite](#repeat-the-checks) checks the native join
  and both profile measurements in one run. Inspect the lit side and low
  views as well. The profile numbers describe Dunlin in the standing pose.

## Ear colour retro

- **Missed fault.** The shell and nape checks passed while the ears
  looked pasted on. A front view hid the difference. Inspect both
  [profiles](../../assets/source/dunlin/review/ears.jpg) with headgear off.
- **Repeatable check.** Two manual colour probes became one command,
  `cargo test --release -p genos-tools --bin dunlin ear_colour -- --include-ignored`. Before the
  attachment pass it sampled 161 outward-facing lobe triangles and 30 nearby
  skin triangles per side before grain and lighting. It checks variation and the
  contrast between lobe and bowl. The thresholds apply to this portrait.
- **Result.** The largest difference between mean red, green or blue
  values on a 0–255 scale fell from 8.2 to 5.7 on the right and from
  13.1 to 3.8 on the left. The 4096² bake changed 100,115 pixels within
  the ear charts including padding and zero elsewhere. The native mesh,
  normal map and ORM map were byte-identical.

## Head and shoulders retro

- **Guidance gap.** A continuous neck still let the front chin turn
  travel around the nape. Give the rear its own profile. Smoothing the
  whole jaw lost the corner below the ear.
- **Repeated work.** Six unarmoured front and rear renders across the
  three tops now run in one test invocation. It failed each view on the
  previous mesh. The same suite checks the ears, nose, lids and jaw.
- **Missing measurement.** An eye material change left the bright
  line intact. Measure the depth change through the inner lid, then
  recheck the same frame after baking.
- **Misleading pass.** A closed coat hid an almost flat shoulder line
  under the vest. The outline check catches the step on this standing
  character. Its distances belong to this pose and scale.

## Wardrobe retro

- **Guidance gap.** A slot's selected accessory can be hidden by its
  mount. Inspect the visible faces. The restored GPU frames had the
  same counts and slight pixel variation.
- **Repeated work.** One native batch now checks eleven changes of
  option and their hides. The generator tests both soles and two nape
  patches before a visual review.
- **Missing measurement.** The default GLB omits the unused options.
  The bake now checks all chart interiors before filtering for export.
- **Misleading pass.** Zero sampled penetrations on the selected mounts
  coexisted with layer warnings. Both checks belong in the report.

## First fixed outfit at 2b9b23ce

These comparisons record the original build before adding slots.

[First and revised shapes with measurements](../../assets/source/dunlin/review/comparison.jpg)

### Where the guidance misled

The old slot example omitted `under`. The editing guide nested clothes
inside the checked skin. A reference pair could look consistent with no
views, or match two subjects by filename. Require both credited views,
inspect the subject and check the profile direction before changing shape.

### Wasted calls

Four surface evaluations, three contact queries and a reference check now
take one `check-form` invocation and one native process. The clothing
wrapper still takes one invocation. It now propagates a failed combination.
The GLB overlap probe moved from a separate command into the build.

### Missing measurements

Use loaded triangles to fit panel backs. Sample the exported UVs again
after float conversion. The builder splits overlapping projected charts
by depth. A test permits a shared diagonal and rejects 28 repeated texel
interiors on the same square folded over itself.

### Scores

| Measure | First | Revised |
|---|---:|---:|
| Tested glove folds | 17 | 0 |
| Face folds | 2 | 0 |
| Penetrating samples / judged | 478 / 1,036 | 0 / 1,607 |
| Largest sampled gap | 24.099 mm | 1.100 mm |
| Front silhouette IoU | 0.878 | 0.884 |
| Side silhouette IoU after matching direction | 0.805 | 0.834 |
| Repeated texel interiors at 4096 | 196,238 | 0 |

Mirroring just the input raised side IoU from 0.662 to 0.805 on unchanged
geometry. The rear scored 0.877 using crop `[976,0,500,1024]` as a front
view on a temporary 180° turn around Y. Contact sample counts changed
when the panels were rebuilt. The final atlas covers 7,753,461 texel
interiors. Subpixel overlaps can escape a sample taken at texel centres.

### Checks that passed on visible faults

A 30 mm vest shift failed one of two clothing combinations and returned
success until the wrapper used `--gate`. All eight original rest cases pass.
UV coverage missed the trouser legs sharing one projection. The GPU viewer
reports skin and pose success with zero bones and zero stress poses.
Read those counts as untested.
