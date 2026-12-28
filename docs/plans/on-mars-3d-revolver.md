# Revolver study 1 — choosing topology for a curved grip

**Use shaped rings for the next curved-grip trial.** The side view alone could not distinguish a folded bevel from a sound one. The rings also held up after a width edit. Their construction cost and the faceted base mesh still need work.

This is the first experiment in the [On Mars 3D plan](on-mars-3d-modelling.md). The subject changed from a fender to a static revolver prop at the user's request. The test covers exterior geometry for close inspection. It does not establish production readiness or reproduce Mohammed's 4×4 review sessions.

## Lesson notes and decisions

I studied the English automatic captions for 6 lessons. Times point to the relevant passages. The last column describes my application in Genos. I did not verify the demonstrations frame by frame. YouTube rate-limited captions for [loop connections](https://www.youtube.com/watch?v=4-mPIVSBt9g&t=1210s), so that lesson remains open.

| Lesson | Decision in the narration | Genos trial |
|---|---|---|
| [Workflow, 0:52–2:35](https://www.youtube.com/watch?v=p5N5oikFWE8&t=52s) | Identify construction and material breaks. Choose the intended view before judging density. Delay bevels until the proportions work. | Start with 10 plain shapes. Check the side silhouette before adding details. Reserve a close oblique view for shading. |
| [Edge flow, 0:37 and 11:15–18:45](https://www.youtube.com/watch?v=rwW6HpOcAuw&t=37s) | The fingers need local density. In the curved example, extra edges on a straight span do little. Support spacing controls the smoothed transition. | Keep the other 21 parts fixed. Shape the grip with cross sections. Move the bottom support ring and recheck the narrow faces. |
| [Hard surfaces, 11:22 and 17:19](https://www.youtube.com/watch?v=70hefEEuejw&t=682s) | Redirect a corner locally. Keep repeated pieces separate when the reference shows separate construction. | Keep the grip independent. Inspect the junction in the assembly because an isolated part cannot show fit. |
| [Surface repair, 1:02, 11:47 and 17:58](https://www.youtube.com/watch?v=bQqr8ImjScU&t=62s) | A broad highlight exposes dents. A straight cut can flatten an arc. Preserve the form when rebuilding the defining loops. | Compare narrowing the bevel with rebuilding the cross sections. Check clay, wire, subdivision and engine light. A glossy material sweep remains open. |
| [Wheel repetition, 4:31 and 14:10](https://www.youtube.com/watch?v=y2IBB7aprfw&t=271s) | Establish the repeat count and inspect adjacent copies before committing relief. | Compare 16 and 8 samples around each section. This adapts the spacing idea. It does not test tread duplication. |
| [Car finishing, 13:48–16:30](https://www.youtube.com/watch?v=2njmoOswJEk&t=828s) | A lip gives the panel depth at close range. Decide the spacing of repeated details before extrusion. | Inspect the transition from frame to grip at 30 cm. The upper corner still looks angular. Defer decorative details. |

## Experiment and controls

The [Met reference, object 24854](https://www.metmuseum.org/art/collection/search/24854) is public domain. I hand-traced its side outline and openings. The same photo guided the model, so the overlap measures fit to the trace, not independent accuracy. Depth is an estimate.

I used the standalone Genos mesh server and native commands at revision `23da632a` with the existing debug binary. I set a 5,000-triangle study ceiling. The plain blockout had 456 triangles, 2 degenerate faces and 0.9146 silhouette intersection over union. The detailed versions passed native `check` without UVs. All figures below refer to the grip except the silhouette column.

| Grip trial | Native build commands | Triangles | Folds over 160° | Slivers under 10° | Slivers after edit and subdivision | Whole side overlap |
|---|---:|---:|---:|---:|---:|---:|
| 1a · Wide prism bevel | 1 | 224 | 6 | 53 | 150 | 0.9335 |
| 2b · Narrow prism bevel | 1 | 224 | 0 | 85 | 208 | 0.9335 |
| 2c · 16 rings of 16 | 49 | 508 | 0 | 3 | 20 | 0.9351 |
| 2d · 13 rings of 8 | 40 | 204 | 0 | 3 | 0 | 0.9337 |
| 2e · Adjusted bottom spacing | 40 | 204 | 0 | 0 | 0 | 0.9337 |

Each build fits in 1 MCP batch. I replayed each grip alone in a fresh document. I widened the middle band by 20% across the thickness and applied 1 Catmull-Clark level. The selection contained 22, 24, 32, 16 and 16 vertices respectively. All 5 edits retained their source fold and sliver counts before subdivision. The final grip had 96 quads and 2 octagonal caps. Its subdivided copy had 800 triangles.

The prism wireframe shows long fans across the side. Narrowing its bevel removes the folds but leaves thinner triangles. The ring version carries the width change around the grip. The low-resolution shoulder still looks faceted under engine light. The dense and sparse versions differ in both row spacing and circumference. Only 2d versus 2e isolates bottom spacing.

## Reproduce the missed fold

Open an empty native document. Send the following array as the `command` of `mesh.doc_command`. Inspect both replies. Repeat in a fresh document with only `bevel` changed to `0.001`.

```json
[
  {
    "command": "add_primitive", "part": "grip", "rotate": [0,-90,0], "at": [0,0,0],
    "primitive": {
      "kind": "prism", "depth": 0.034, "bevel": 0.004, "segments": 2,
      "outline": [
        [-0.123,0.028],[-0.148,0.027],[-0.166,0.024],[-0.177,0.019],[-0.189,0.009],
        [-0.199,-0.004],[-0.205,-0.017],[-0.218,-0.05],[-0.226,-0.07],[-0.237,-0.09],
        [-0.235,-0.094],[-0.159,-0.096],[-0.161,-0.08],[-0.162,-0.061],[-0.16,-0.045],
        [-0.156,-0.032],[-0.148,-0.02],[-0.138,-0.013],[-0.123,-0.008]
      ]
    }
  },
  {"command":"check"},
  {"command":"junk_report","part":"grip","fold_deg":160,"sliver_deg":10}
]
```

Both versions return `check.ok=true`. The wide bevel produces 6 folds and the narrow bevel produces 0. Inspect the source before subdivision. Subdivision hid all 6 folds from the later report.

## What remains

1. **Resolved — whole prop slivers.** The [repair trial](#sliver-repair) cleared all 412 warnings within the original budget. Do not apply subdivision to every part.
2. **High — ambiguous pixel counts.** The isolated collar returned 0, 15 and 0 backfacing pixels at 899, 900 and 901 pixels. Yaw was 90°, pitch 0°, extent 0.3 and center the origin. Its geometry report was clean. Preserve the warning until a raster test explains the difference.
3. **Resolved — edit cost.** The [native loft replay](#native-loft-replay) replaces the lathe and 13 sets of box selections, scales and moves.
4. **Unverified.** The work used a single author and one side reference. Blinded review, an independent asset, UVs, final materials and the full art gates remain open. The screen captures show a study mesh.

Local evidence lives in `genos-debug/om-revolver/` in the study checkout. Each trial has a native document, a command batch, a check report and an isolated replay report. Compare `grip-comparison.png`, `lit-oblique.png` and `lit-closeup.png`. The scratch files are outside Git.

## Native loft replay

I tested the existing workflow on a second prop before implementing [loft](../systems/mesh-kernel.md#loft-a-curved-part). The vase has a curved neck, 12 elliptical sections and a closed top. Its center moves along both x and z. The grip uses 13 sections and moves along z alone.

| Model | Native commands before → after | Compact JSON bytes before → after | Triangles in both | Folds / slivers in both |
|---|---:|---:|---:|---:|
| Vase | 37 → 1 | 3,005 → 480 | 284 | 0 / 0 |
| Grip 2e | 40 → 1 | 3,156 → 565 | 204 | 0 / 0 |
| Complete revolver | 61 → 22 | 7,810 → 5,219 | 2,344 | 0 / 412 |

Each construction used 1 MCP batch. Byte counts cover only the command array with whitespace removed. The comparison measures command count and payload size. It does not establish an elapsed-time improvement.

I replayed the original 2e command array in an empty document. Its vertex coordinates, faces and parts matched the saved study exactly. I replaced only the first 40 commands with a loft. Each row uses the original ring height, center and final radii. The remaining 21 commands stayed unchanged.

- **Geometry.** All face indices and part assignments matched. The largest absolute coordinate difference across the three comparisons was below 3 × 10⁻¹⁷ scene units.
- **Edit.** On each isolated shape, select vertices between y = −0.066 and −0.031. Scale x by 1.2 about the origin. Subdivide once. The grip reached 800 triangles and the vase reached 1,104. Both retained 0 folds over 160° and 0 slivers under 10°.
- **Visual check.** I compared 768-pixel square clay and wireframe renders of all three sources and both edited shapes. All 10 pairs matched pixel for pixel. The grip still shows the angular shoulder before subdivision.
- **Refusal.** With a 97-face limit, the 98-face grip failed before allocation. The empty document kept its revision and zero vertices. The [kernel tests](../../crates/meshkernel/tests/hard_surface.rs) also check an existing part and undo.

Run `cargo test -p genos-meshkernel --test hard_surface loft` for the command contracts. Follow the [debug replay](../../debug/mesh-kernel/README.md#test-a-native-loft) for a small independent example. The local study directory `genos-debug/loft/` holds the before and after command arrays, reports and `comparison.png`. Send each array to `mesh.doc_command` on a separate empty native document.

## Sliver repair

I reproduced the 412 warnings with the unchanged loft batch. The native topology check passed. The [part report](../systems/mesh-kernel.md#prevent-thin-faces-in-a-prism-or-lathe) identified 10 of the 22 parts. The guard was the largest contributor. The top strip had the smallest angle.

| Original geometry | Flagged faces | Cause |
|---|---:|---|
| Prism quads | 270 | Long edges crossed very narrow bevel bands. The top strip also had long walls. |
| Prism triangles | 44 | Cap triangulation joined widely separated outline points across narrow regions. |
| Lathe quads | 96 | Straight spans were too long for the ring spacing. The upper tube also had thin end bands. |
| Drum caps | 2 | The fan started at a perimeter vertex of each 40-sided polygon. |

The counts by part were guard 94, frame 56, nose 48, spur 46, drum 42, lip 38, tab 32, upper 24, lower 16 and trim 16. The grip, collar and studs had no slivers.

### Replay the comparison

Start each run with an empty native document. Use the same 22 `add_primitive` commands as the loft replay. Keep the profile coordinates, placements, part names and circumference counts fixed.

1. **Control.** Use the original commands unchanged.
2. **Bevel changes alone.** Set prism `segments` to 1. Set `bevel` to 0 on the guard, spur and lip. The frame, nose and tab retain a single chamfer.
3. **Final.** Keep those bevel changes. Add `"min_angle_deg":10,"triangle_budget":950` inside each of the 10 affected primitives. The per-part cap limits growth. Check the whole assembly separately.

Run both commands on each document. Use `part` instead of `all` and a positive `top` to inspect individual examples.

```json
[
  {"command":"check","triangle_budget":5000},
  {"command":"junk_report","all":true,"by_part":true,"top":0,"sliver_deg":10,"fold_deg":160}
]
```

| Run | Triangles | Sliver faces | Folds over 160° | Degenerate faces |
|---|---:|---:|---:|---:|
| Control | 2,344 | 412 | 0 | 0 |
| Bevel changes alone | 1,924 | 192 | 0 | 0 |
| Final, 22 commands | 3,662 | 0 | 0 | 0 |

The original two-step bevels on the nose, frame, guard, spur and lip exceeded 950 triangles each during refinement. The kernel refused those trials. I changed the bevels to keep the total under 5,000. The new construction still costs 1,318 extra triangles. It retains 869 quads. Keep the source cage for subdivision.

### What the checks establish

- **Independent angle check.** I triangulated each saved face from its first vertex and used the three side lengths to compute its smallest angle. The control had 852 triangles under 10° across 412 faces. The minimum rose from 0.0688° to 10.0571°. No triangle failed after repair. I reopened the saved document and repeated the native report.
- **Shape and shading.** At 900 pixels, the side masks matched. At yaw 55° and pitch 16°, the silhouette overlap was 0.9953. The oblique view lost 35 covered pixels and gained 228. The close clay view shows a stronger chamfer on the frame and sharper edges on the guard, spur and lip. The neutral engine render confirms the assembly still reads as a single prop.
- **Separate warnings.** The default 100° fold test still flags 8 sharp edges. All 8 angles existed on the original parts. The 900-pixel side render still reports 30 backfacing pixels in both versions. Neither count measures slivers.
- **Limits.** The repair changes the source geometry. It does not establish UV quality, material finish or production readiness.

The local study folder `genos-debug/slivers/` contains the replay batches, saved meshes, counts and matched views. The [debug strip](../../debug/mesh-kernel/README.md#test-thin-faces) and [kernel test](../../crates/meshkernel/tests/hard_surface.rs) reproduce a thin face without the study files.
