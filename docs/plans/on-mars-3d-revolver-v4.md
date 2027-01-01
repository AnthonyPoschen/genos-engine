# Revolver V4

I started from the [V3](on-mars-3d-revolver-v3.md) commands for the same static prop. I kept the [Met side trace](https://www.metmuseum.org/art/collection/search/24854), camera, lighting and material assignments for the comparison. The decorative panels and inlay are design choices. Depth is still an estimate.

## Results

| Measure | V3 base | V4 base | V3 level two | V4 selective master |
| --- | ---: | ---: | ---: | ---: |
| Parts | 21 | 17 | 21 | 17 |
| Cumulative native commands | 21 | 25 | 22 | 29 |
| Rendered triangles | 2,864 | 2,988 | 44,928 | 31,716 |
| Quad faces | 1,320 / 1,376 | 1,494 / 1,494 | 22,464 / 22,464 | 15,858 / 15,858 |
| Minimum triangle angle | 10.47° | 10.47° | 10.35° | 10.23° |
| Median triangle minimum | 21.48° | 27.65° | 27.30° | 30.88° |
| Thin triangles below 10° | 0 | 0 | 0 | 0 |
| Folds over 160° | 0 | 0 | 0 | 0 |
| Side overlap with photo | 94.10% | 94.07% | 90.70% | 91.99% |
| Side overlap with holes filled | 95.65% | 94.31% | 91.28% | 93.98% |

The base meshes overlap by 99.87% from the side and 99.91% obliquely. Filling holes changes the score sharply when a narrow gap opens to the exterior. I retained both measurements. The V4 base costs 124 more triangles and four more commands. Its master saves 29.4% against the V3 smooth mesh. The V4 whole-mesh control costs 47,808 triangles, so part selection saves 33.7% on the same cage.

## Decisions and controls

- **Caps.** One lathe command now produces the full drum with 24 segments and a 6 × 6 quad grid at each end. V3 used a 16-sided fan. I also used grids on the other lathes and on the grip loft. The isolated V4 drum went from 312 to 4,992 faces in the mesh debug tool. Both end views show the topology directly.
- **Relief.** Four selection and inset pairs made six drum recesses, recessed panels on the lower frame and grip, and raised cheeks on the rear housing. These share edges with the surrounding surface. Three separate studs and the grip badge were removed. The two remaining studs are separate. One oversized panel produced four folds before smoothing. The new rim check rejected that original command. I adjusted nearby section spacing and inset size until the base and the two smooth variants passed.
- **Subdivision.** Apply two levels to frame, guard, grip and drum with a 42° threshold and strength 0.45. Apply one level to rail, neck, trigger, pivot, band and rod at 58° and 0.6, to the spur at 50° and 0.74, and to the barrel at 35° and 0.8. I compared positions and face IDs on the untouched sight, ridge, tie and two studs with the original V4 cage. They matched.
- **Creases.** The recessed panels use 68 inner edges at 1.5 and 68 outer edges at 1.1. The raised cheeks use 16 inner edges at 0.78 and 16 outer edges at 0.572. The gentler setting keeps a broad reflection over the housing. With the same part groups and no creases, side and oblique overlap with the cage were 96.19% and 95.98%. Creases raised those figures to 97.35% and 97.23%. V3's whole-mesh figures were 95.25% and 94.20%.
- **Contact.** With reach 0.01 the rod and rail had 3 of 3 judged samples inside at base level and 17 of 17 in the selective master. Maximum depths were 4.00 and 3.91 mm. The largest positive gap was zero in each sample. An independent triangle overlap check found a path from the frame to every part on both meshes. Separate parts still overlap. This test cannot certify a welded shell.

## Verification and limits

I replayed native commands from empty documents. I reloaded both V4 files and reproduced the 900 px oblique images byte for byte at yaw 55° and pitch 16°. The side check at yaw ±90° found zero backfacing pixels at 899, 900, 901 and 1,200 px. The base and master have zero boundary edges, non-manifold edges, inconsistent winding or degenerate faces. An independent fan triangulation confirmed the angle counts. The [tool record](../systems/mesh-kernel.md#grid-caps-relief-and-selective-smoothing) lists the regression tests.

1. **Medium, grip and panels.** The rectangular panel corners still look abrupt in the reflective close view. The grip inlay uses Blender material slots. The neutral engine view shows only the geometry.
2. **Medium, outline.** The smooth master still loses some thickness around small features. Use the [part comparison](../../skills/mesh-critique/GATES.md#weapons-and-materials) when editing their support rows.
3. **Scope.** The two Blender files contain the evaluated native faces and studio lights. The native command arrays preserve the editable build sequence including crease edge IDs. UVs, baking, collision and production readiness remain untested.
