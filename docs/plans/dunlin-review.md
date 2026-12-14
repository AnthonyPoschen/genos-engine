# Dunlin mesh review

Dunlin is a static character study of a U.S. Army soldier in Iraq in 2003.
The [sources](../../assets/source/dunlin/CREDITS.md) include the original
reference sheets and rebuild steps. The earlier soldier remains intact.

[Wardrobe in Genos](../../assets/source/dunlin/review/wardrobe.jpg) ·
[Neck and tread repairs](../../assets/source/dunlin/review/repairs.jpg) ·
[Default outfit in Genos](../../assets/source/dunlin/review/final-gpu.jpg) ·
[GLB in Blender](../../assets/source/dunlin/review/final.png) ·
[Clay and wireframe](../../assets/source/dunlin/review/inspected.jpg) ·
[Default silhouette overlays](../../assets/source/dunlin/review/forms.jpg)

## Try the wardrobe

From the root run the following command. Reopen the document if an
editor is still showing the fixed version.

```sh
./target/release/genos-editor --viewer-gpu \
  --drive '{"do":"open_file","path":"assets/characters/dunlin/dunlin.gmesh"}'
```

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
attachments. The slots use parts in this document. The outfit has no
rig or motion clips. The base is clothed and the hair is part of the
scalp material.

## Findings on the installed model

The 13 slots contain 127,244 triangles in total. The native viewer and
GLB both show 96,368 by default. Removing the helmet leaves 87,544,
removing the vest alone leaves 84,330, and removing the belt alone
leaves 93,944. Restoring each returned the viewer to 96,368. The CPU
test exercises visibility logic across all 13,824 selections with Body
on. I checked representative switches and rotations in the GPU viewer.

The head and neck now share continuous rings. The nape uses skin detail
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
overlap parts of the vest assembly. Inspect those areas before rigging.
The ray test includes overlaps under clothing. Its depth alone does not
say how much material is visible. The bare fingers are still angular.

The narrower mount check sampled 1,609 points across 11 named groups,
with zero inside and a largest gap of 1.100 mm. It measures the specified
panels against the surfaces named below. A pouch can meet the main vest
surface correctly while crossing its webbing. The hand and forearm use
one shared loop inside the sleeve and glove cuffs. The palms are still
simplified. Skinning and stress poses are untested.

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
| Start a shape | Native primitives, lofts, sweeps and humanoid templates make quick studies. Dunlin builds measured cross sections in Python, then uses the native store to save them. | Inspect the attached surface. A template can be clean before fitting. |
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
python3 tools/character/check_form.py "$doc" \
  --surface face --surface glove_l --surface glove_r --surface trousers \
  --references --contact tape,pack,pocket_l,pocket_r,straps,pack_strap:vest \
  --contact flap_l,tab_l:pocket_l --contact flap_r,tab_r:pocket_r \
  --contact pack_lid:pack --max-gap-mm 2
target/release/examples/mesh_do "$doc" '{"command":"layer_check"}' \
  --no-save --full | jq '{ok,checked,failing,pairs:[.pairs[]|select(.rest.vertices>0)|[.inner,.outer]]}'
python3 tools/character/test_check_form.py
python3 -m unittest discover -s assets/source/dunlin -p 'test_*.py'
```

The 64,294 vertices form 100 named parts and regions. There are no
boundary loops, non-manifold edges or winding conflicts. The four
tested surfaces each have one island and zero folds. Slivers remain on
the joined face and neck (1.67%) and trousers (0.55%). All triangles
have UVs. Stretch at the 95th percentile is 1.42. At 4096 the full
wardrobe covers 6,814,436 texel interiors with no repeats. The default
GLB covers 4,807,711. A second build matched the GLB and PNGs byte
for byte. The viewer loaded all five material channels.

For silhouette scores, use only the default outfit's exported triangles.
A score on the entire wardrobe includes alternate geometry. With the
same crops as the first study, the current front, side and back IoUs
were 0.881, 0.824 and 0.873. The change in the side profile includes
the belt bag moving to the hip. Judge the neck and soles separately.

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
take one `check_form.py` invocation and one native process. The clothing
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
