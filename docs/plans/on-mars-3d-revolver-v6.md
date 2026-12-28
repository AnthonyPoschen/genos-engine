# Revolver V6

The [V5 study](on-mars-3d-revolver-v5.md) left square drum recesses, a broad grip shoulder and an unverified engine finish. I kept the same hand trace of the [Met photograph](https://www.metmuseum.org/art/collection/search/24854), camera and 900 px masks. The single view constrains the silhouette. It leaves the depth, precise wear and hidden side uncertain.

## Geometry

| Measure | V5 | V6 |
| --- | ---: | ---: |
| Low triangles | 2,988 | 3,176 |
| Master triangles | 31,716 | 34,724 |
| Low overlap with trace | 96.036% | 96.484% |
| Master overlap with trace | 95.033% | 95.914% |
| Master overlap after filling enclosed openings | 96.253% | 96.922% |
| Grip crop mismatch, master pixels | 967 | 543 |
| Shoulder crop mismatch, master pixels | 394 | 165 |
| Largest cage corner turn | 90° | 54.77° |
| Native commands from empty, low / master | 25 / 30 | 24 / 29 |

I added two axial rows to the drum. The six recesses now have ten boundary vertices each. The [cylindrical inset](../systems/mesh-kernel.md#cylindrical-panels) rounds all six in one command. With the added rows alone, corners still turned 90°. One pass gave a softened rectangle. Two passes made the panel too oval. The selected cage has a 2.50 mm rim and a 2.00 mm recess in model units. With inner and outer creases of 1.65 and 1.5, the retained spans after smoothing measured 2.470–2.746 mm wide and 1.795–1.866 mm deep. The largest retained turn was 51.66°.

A first revision improved whole overlap to 95.22% yet raised the grip mismatch to 1,015 pixels. I split the metal shoulder from the grip, removed the decorative grip panel and adjusted the loft at the material break. The final grip crop covers photo coordinates (420,165) to (545,315). The shoulder crop runs from (422,166) to (482,231). The 95th percentile distance from traced shoulder edges to the nearest mesh edge fell from 4.81 to 1.69 photo pixels. The guard opening still differs visibly.

The 1,588 and 17,362 native faces are all quads. Minimum fan angles were 10.09° and 10.10°. The cage, master and 50,816-triangle whole subdivision control had zero slivers below 10° or folds over 160°. Side and oblique overlap with the cage reached 97.80% and 97.27%, versus 97.06% and 96.11% without creases. Five untouched parts kept their coordinates and face IDs. Command replay reproduced the meshes. Reloaded oblique images matched byte for byte. Neither side had backfacing pixels at 899, 900, 901 or 1,200 px. All 18 shells connected through overlaps. Rod and rail contact had 5/5 and 19/19 inside samples, depths up to 4.00 and 3.91 mm and no positive gap.

## Material comparison

I applied directional grain, worn edges, darker recesses and mottled metal in object space, then wrote the result to each UV layout. The reference and the side renders use the same crop at 599 × 428. The table gives mean absolute channel error in 8-bit RGB. The middle column isolates the material change under the same studio lights.

| Photo crop | V5 | V5 mesh with new finish | V6 |
| --- | ---: | ---: | ---: |
| Barrel | 70.77 | 37.00 | 36.63 |
| Drum | 54.89 | 47.64 | 45.99 |
| Frame | 40.44 | 29.46 | 29.39 |
| Grip | 25.25 | 18.91 | 19.00 |

Most colour improvement came from the finish. The grip is still darker than the photo. The drum highlight and panel pattern differ. In the reflective studio transfer test, error against V6's own high mesh fell from 14.26 to 3.57. V5 reached 3.50. The V6 Blender atlas had no overlapping sampled centres and 1,061 sharp edges with UV splits. The 2,048 px GLB has three embedded maps, one material, 18 meshes and tangents. Blender reimport changed common opaque pixels by 0.0044 RGB levels on average.

## Native verification

The [native bake tool](../systems/mesh-kernel.md#native-paired-bake-and-viewer-check) creates both the result and a neutral control in one invocation. The 1,024 px Genos bake sampled 542,884 V5 texels and 549,309 V6 texels. Both had zero misses at 6 mm reach including closest-point fallback. At 0.1 mm reach the same V6 atlas missed 379,032 texels and failed the check. The native maps and GLB have separate UV layouts.

I checked the native bake in the Genos mesh viewer with the recipe materials, then applied the aged colour and roughness/metalness to the restored native layout. This retained native AO and normals. Only the normal maps differed between each pair. In 1,060 × 620 captures excluding the UI, more than five levels changed in at least one channel on 8,836 full-view pixels and 21,404 pixels at 30 cm with the aged finish. Identical captures failed. A changed mesh also failed.

I cooked the GLB separately with `genos-cook --textures` and checked it with `--verify`. Genos lighting drew the cooked asset. Removing only the material normal binding from a copy with an identical binary payload changed 1,796 pixels in a matched 1,000 × 550 frame. Both tests establish map consumption. Neither proves an exact tangent match across renderers.

## Remaining faults

1. **Medium, finish.** The cooked view exaggerates yellow and surface grain. Check exposure, roughness and texture filtering at the same light before adjusting albedo again.
2. **Medium, silhouette.** The guard opening and the stepped transition at the rear still differ. Add a second reference angle before refining depth. The shells overlap and have no collision setup.
3. **Low, topology.** The cage has little margin above the 10° threshold. Measure the base, selective result and full stress mesh after any further changes. The rounded treatment applies to cylindrical panels. The lower frame retains its planar inset.
