# Revolver V5

I kept the [V4](on-mars-3d-revolver-v4.md) topology budget, camera and hand trace of the [Met photograph](https://www.metmuseum.org/art/collection/search/24854). This is a static prop study. The trace guided the edits, so overlap measures fit to that trace. It cannot establish depth or agreement with unseen angles.

| Measure | V4 cage | V5 cage | V4 master | V5 master |
| --- | ---: | ---: | ---: | ---: |
| Side mask overlap with trace, including openings | 94.074% | 96.036% | 91.991% | 95.033% |
| Overlap after filling enclosed gaps in both masks | 94.311% | 97.101% | 93.975% | 96.253% |
| Quads | 1,494 | 1,494 | 15,858 | 15,858 |
| Triangles | 2,988 | 2,988 | 31,716 | 31,716 |
| Minimum fan angle | 10.47° | 10.09° | 10.23° | 10.23° |
| Slivers below 10° or folds over 160° | 0 | 0 | 0 | 0 |
| Native commands from empty | 25 | 25 | 29 | 30 |

## Shape and panel transitions

I compared vertical runs on the 900 px side masks. The biggest gains came from the long upper and lower outlines, the gap under the drum and the grip shoulder. The first pass introduced three grip slivers and six smooth frame slivers. Adjusting section spacing and separating frame creases from the other parts removed them. The sharpest cage triangle has only 0.09° of margin. The 47,808-triangle whole-mesh stress test also passed with zero slivers or folds.

The new [cylindrical inset and rim probe](../systems/mesh-kernel.md#cylindrical-panels) measure width and radial offset independently. The following values are model millimetres. I changed the artistic target from a 3.6 mm rim and 3.4 mm recess to 3.0 and 2.4 mm. For a controlled test I also ran the old method on the new shape with the new target.

| Six drum panels, 36 retained pairs | Width range | Depth range |
| --- | ---: | ---: |
| V4 cage | 3.600–3.643 | 3.400–3.621 |
| V5 cage with ordinary inset | 2.957–3.026 | 2.400–2.624 |
| V5 cylindrical cage | 3.000–3.000 | 2.400–2.400 |
| V5 smooth without creases | 3.013–6.594 | 1.449–1.513 |
| V5 smooth with initial creases | 2.992–4.503 | 1.915–1.980 |
| V5 smooth with chosen creases | 2.878–3.362 | 2.132–2.275 |

A single region inset handles all six panels. Its command count stayed at one. Inner and outer drum crease strengths of 1.8 and 1.7 kept both errors within 0.4 mm after smoothing. Stronger settings narrowed the median rim to 2.84 mm. The frame uses body sharpness 0.45 and the grip, drum and guard use 0.75. Separate subdivision groups cost one more command. Side and oblique overlap with the cage reached 97.90% and 97.34%, up from 97.09% and 96.13% without creases. The five unaffected parts retained their vertex coordinates and face IDs.

## High-to-low transfer

I ran the [Blender study tool](../systems/mesh-kernel.md#paired-tangent-normal-study) once per pair, including a retrospective V4 bake. Each source projected only to its matching named part. Both used a 2,048 square tangent +Y atlas and the same reflective material and camera. Mean absolute error uses common opaque RGB pixels on a 0–255 scale, with each version's master as its own target.

| Pair | Raw low | Baked low | Reduction |
| --- | ---: | ---: | ---: |
| V4 | 15.71 | 3.59 | 77.1% |
| V5 | 15.64 | 3.50 | 77.6% |

Most of the shading gain comes from baking. Both versions benefit similarly. The V5 atlas covered 1,694,170 strictly interior texel centres with zero duplicate hits. An early atlas passed that check with three sharp edges sharing UVs. After changing projection and checking the packed seams, zero of 1,112 sharp edges shared UVs. Projection hit rate remains unmeasured.

The exported GLB embeds the normal map, UVs and tangents. Reimport into Blender retained 17 parts and 2,988 triangles. Rendering it in the same studio changed each channel by under 0.004 on average. The dark metal and cream grip are a separate presentation finish. The neutral Genos captures show the native master with ambient specular lighting. They do not verify the GLB material in Genos.

## Verification and remaining faults

Replaying the cage, master and stress commands reproduced their mesh data. Reloaded oblique renders matched byte for byte. Both sides at 899, 900, 901 and 1,200 px had zero backfacing pixels. Both native meshes have zero boundary, non-manifold, winding or degenerate-face faults. The rod and rail had 5 of 5 cage samples and 19 of 19 master samples inside at reach 0.01, maximum depths 4.00 and 3.91 mm and zero positive gap. Triangle overlap connected all parts to the frame.

1. **Medium, grip and rear housing.** The low outline still has visible facets and the shoulder is fuller than the photograph. Add local silhouette support after checking another angle. A normal map cannot move the outline.
2. **Medium, panel corners.** The highlights are narrower, but the recess corners still look square at close range. The cylindrical option covers constant radius walls only. The grip uses the ordinary inset. Try rounded corner topology and check the retained spans again.
3. **Scope.** The separate shells intersect. The finish omits the photograph's wear and markings. Collision, engine material parity and production readiness remain open.
