# Dunlin mesh review

Dunlin is a new, static study of a U.S. Army soldier in Iraq in 2003.
A three-colour desert uniform, woodland vest, raised goggles and tan boots
set the period. The [sources and rebuild](../../assets/source/dunlin/CREDITS.md)
explain the references. The previous soldier remains available for
wardrobe and animation tests.

[Genos captures](../../assets/source/dunlin/review/final-gpu.jpg) ·
[Blender views of the GLB](../../assets/source/dunlin/review/final.png) ·
[Clay and wireframe](../../assets/source/dunlin/review/inspected.jpg) ·
[Reference overlays](../../assets/source/dunlin/review/forms.jpg)

The profile makes the biggest remaining faults clear. There is a hard
step from the scalp to the nape, the thumb has a blunt end and some
trouser creases look angular. The portrait carries more detail than the
clay face. Inspect the lids and jaw with colour off before adding facial
motion. The current gaze is fixed.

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
| Dress the body | For swaps, keep clothing outside the skin hierarchy and fit it using slots. For this fixed look, fit each mounting panel to the actual triangles beneath it. | Putting a coat under the body made a one-island skin check report two. A rigid panel could clear the skin while hovering on one edge. |
| Bake and view | Use `genos-mesh-build` and miss maps for high-to-low projection. Dunlin samples procedural fabrics and the portrait directly in a single atlas. | Keep removable items out of a mount's occlusion pass. Inspect the actual maps in the GPU viewer after the requested mip loads. |
| Evaluate | Measure named surfaces and sampled contacts. Review clay and curvature, then overlays, wireframe and lit close-ups. | A silhouette cannot assess the eyelid ridge. A rest fit cannot assess a moving shoulder or ankle. |

## Repeat the checks

Build `mesh_do` as described in the [system record](../systems/mesh-kernel.md#check-a-saved-character).
From the repository root run the following on the installed model or set
`doc` to the scratch build.

```sh
doc=assets/characters/dunlin/dunlin.gmesh
python3 tools/character/check_form.py "$doc" \
  --surface face --surface glove_l --surface glove_r --surface trousers \
  --references --contact tape,pack,pocket,straps,pack_strap:vest \
  --contact flap,tab:pocket --contact pack_lid:pack --max-gap-mm 2
target/release/examples/mesh_do "$doc" \
  '[{"command":"reference_score","name":"dunlin_front"},{"command":"reference_score","name":"dunlin_side"},{"command":"evaluate"}]' \
  --no-save --full | jq '[.replies[].iou],.replies[-1].uv'
python3 tools/character/test_check_form.py
python3 assets/source/dunlin/test_atlas.py
```

The native file has 54 named parts, 41,118 vertices and 81,072 triangles.
It has zero boundary loops, non-manifold edges, winding conflicts or
degenerate faces. All triangles have UVs. Stretch at the 95th percentile
is 1.42. The viewer loaded colour, normal, occlusion, roughness and
metallic channels. A second build produced identical GLB and PNG bytes.
Scratch native documents receive their own asset keys.

The face, both gloves and trousers each have one island with zero folds.
Slivers remain on the face (1.21%) and trousers (0.55%). The four
surface checks do not certify the other parts. Eight selected mount
groups passed at rest. These samples cannot exclude every intersection.
There is no hidden full body, interchangeable wardrobe, rig or clip.
For animation, measure the boot against both shin and foot through a
walk cycle, check edge compression and repeat the mount checks per pose.

## Session retro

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
