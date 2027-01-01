# Revolver V2

## Visual study before modelling

I used silent video for this pass. The frame numbers start at zero at 60 fps. A scan compared adjacent grayscale frames at 144 × 80. We inspected selected sequences at full frame rate and sampled wider intervals for context. The scan measures changes in pixels. It cannot identify an edit or explain why the artist made it.

| Lesson and time | Visible change | Test for V2 |
| --- | --- | --- |
| [Workflow, 2m13s](https://www.youtube.com/watch?v=p5N5oikFWE8&t=133s) | The artist compares the blockout to reference planes. In nine consecutive frames from 167.48 s the camera passes through an end view and reveals the long side strip. At 194 s the assembled prop turns in reflective red. | Inspect the end, side and oblique views. Look for interrupted highlights with the wires hidden. |
| [Edge flow, 4m28s](https://www.youtube.com/watch?v=rwW6HpOcAuw&t=268s) | The extension widens from three strips to seven. Connections at frames 16876–16897 and 16973–16974 keep the extra cuts near the end. | Place rows around the tight bends. Check the cost on the straight spans separately. |
| [Cylinder, 14m36s](https://www.youtube.com/watch?v=rwW6HpOcAuw&t=876s) | Smooth preview bows the wall at frames 52612–52613. At 53777–53778 two rings near the rims keep the wall straight in preview. | Give the rim its own transition. Check its reflection. A baked chamfer and a subdivision support loop serve different purposes. |
| [Repair, 21m59s](https://www.youtube.com/watch?v=bQqr8ImjScU&t=1319s) | Two corners converge at the centerline. At 25m16s and 27m12s the two recessed panels have different grids and corner cuts. The denser one shows less pinching. We inspected 60 successive frames at each of those three times. | Verify connectivity separately. Compare the adjacent surface as well as the recess. These clips cannot isolate the effect of density. |
| [Helmet, 11m16s](https://www.youtube.com/watch?v=70hefEEuejw&t=676s) | The view follows a raised step around a corner. Nine frames from 17m19s show a switch between shade and cage on the dome. | Check that paired rows follow the whole border. |
| [Face loops, 19m30s](https://www.youtube.com/watch?v=4-mPIVSBt9g&t=1170s) | The camera pulls back from a local junction on the dragon to show the head. Nine frames from 20m10s show the cage and another nine at 20m17s show the shaded form. | Judge triangles by their placement and shaded effect. Keep a separate count of editable quads. |
| [Wheel, 14m00s](https://www.youtube.com/watch?v=y2IBB7aprfw&t=840s) | A curved tread patch turns in isolation. The nine frames at 14m10s show its edge. | Inspect a small repeated detail before placing copies. |
| [Finishing, 13m48s](https://www.youtube.com/watch?v=2njmoOswJEk&t=828s) | The view goes from the whole car to the wheel arch. Nine frames at 14m30s look along its lip. | Look underneath a narrow rim for gaps the side view hides. |

The completed scan covered 707,087 frames across the seven lessons. It ran independently of the visual review. The two longest car clips finished processing after modelling began.

## Rebuild and comparison

V2 started in an empty native document with the [Met side photograph](https://www.metmuseum.org/art/collection/search/24854). I estimated depth and added a decorative grip medallion. I compared each pass with the saved [V1 after sliver repair](on-mars-3d-revolver.md). I adjusted the outlines after measuring their differences. Both versions use the same hand trace, so this measures fit to a known reference.

| Measure | V1 | V2 |
| --- | ---: | ---: |
| Native commands and parts | 22 | 24 |
| Rendered triangles | 3,662 | 2,912 |
| Editable quad faces | 869 / 2,445 | 1,229 / 1,515 |
| Median minimum triangle angle | 14.58° | 22.50° |
| Smallest triangle angle | 10.057° | 10.061° |
| Slivers below 10° / folds above 160° | 0 / 0 | 0 / 0 |
| Side overlap with the photo trace | 93.37% | 94.20% |

I reloaded both documents and reproduced the same side and oblique images byte for byte. The 900 px side masks overlap by 97.18%, short of the 99% target. At yaw 55° and pitch 16° they overlap by 94.99%. The largest visible differences are around the rear housing, guard and grip. I kept the revised outline because it fits the photo trace better. Only a side reference was available. The independent triangle check used a fan from each face's first vertex. Both documents passed the boundary, winding, non-manifold and degeneracy checks.

The V2 grip shows a more continuous reflection through the bend. A shallow groove separates the two drum highlights. A narrow top strip restored a highlight missing in the first blockout. The reflective red and coloured studio views use the same Blender camera, lights and 40° smoothing threshold without subdivision. The native engine captures use neutral shading and ambient specular. The coloured materials belong to the Blender study.

## Remaining faults

1. **Frame and guard, medium.** The rear shield intersects the frame. The guard still has square edges and the studs look applied. Inspect the rear junction and try a chamfered strip on a copy before treating this as a close-up asset.
2. **Reverse outline, diagnostic.** At yaw −90° V2 has 215 backfacing pixels against 24 in V1. The isolated rod accounts for 199. At +90° the counts are 36 and 30. At 899 and 901 px both versions give zero on both sides. Both oblique views at 900 px give zero. This sensitivity suggests a raster edge issue. Its cause remains unverified.
3. **Scope.** This is a static exterior modelling study with overlapping closed parts. UVs, baking, collision and production readiness remain untested.

## What to reuse

- The old flat-profile advice led to triangulated guard caps. One native strip replaces one prism command. V1 has 17 quads and 46 triangles there. V2 has 50 quads, so that region costs 100 rendered triangles against 80. The overall savings come from other parts.
- The first V2 build had 124 flagged faces containing 247 thin triangles. Five studs repeated 24 bad faces each. Test a single stud before the four copies. Changing the ring from 12 to 8 segments and reshaping the end sections of the grip cleared those faults. A later change to the drum introduced more slivers, so rerun the whole check after each edit.
- Run `cargo test -p genos-meshkernel --test hard_surface strip` to exercise a bent band in both directions, undo, budget limits and invalid input. The V2 guard also went through the [native mesh debug tool](../../debug/mesh-kernel/README.md) from 50 to 800 faces at subdivision level two. The [critique checks](../../skills/mesh-critique/GATES.md#weapons-and-materials) cover the assembled result.
