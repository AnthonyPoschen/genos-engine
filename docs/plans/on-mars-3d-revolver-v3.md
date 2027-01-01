# Revolver V3

This static exterior prop continues the [V2 visual study](on-mars-3d-revolver-v2.md). I reused its source commands and the side trace from [The Met](https://www.metmuseum.org/art/collection/search/24854). Depth remains an estimate. V3 tests whether the same low mesh can survive two levels of Catmull–Clark subdivision.

## Result

| Measure | V2 | V3 |
| --- | ---: | ---: |
| Native build commands and separate parts | 24 | 21 |
| Base triangles | 2,912 | 2,864 |
| Editable quads | 1,229 / 1,515 | 1,320 / 1,376 |
| Base minimum triangle angle | 10.061° | 10.474° |
| Median of the base triangle minima | 22.50° | 21.48° |
| Base sliver faces and folds | 0 and 0 | 0 and 0 |
| Level two triangles | 47,536 | 44,928 |
| Level two minimum angle | 5.58° | 10.35° |
| Level two sliver faces / thin triangles | 261 / 402 | 0 / 0 |
| Level two folds above 160° | 0 | 0 |
| Photo trace overlap with openings | 94.20% | 94.10% |
| Photo trace overlap with holes filled on both masks | 95.72% | 95.65% |
| Side overlap between base and level two | 94.90% | 95.25% |
| Oblique overlap between base and level two | 92.70% | 94.20% |

I reloaded both native documents and rendered the base and level two at 900 pixels with extent 0.3, center at the origin, hard edges at 40°, side yaw 90°, oblique yaw 55° and pitch 16°. The base side and oblique masks reproduced exactly. V3 overlaps V2 by 97.77% from the side and 98.37% obliquely. I kept the grip shoulder and rod changes for contact and contour despite falling short of the earlier 99% side goal. The photo fit and median triangle angle also fell slightly. Both base versions pass boundary, winding, manifold and degeneracy checks.

## Controlled comparisons

- **Continuous border.** The frame, back, post and rear shield became one chamfered strip with 126 quads. The reflection follows the lower edge into the rear housing. The old shield intersection is gone. A surface intersection test found no frame contact with the drum in V3 at either level. The guard and neck also use strip bevels. One command still creates each part. Section spacing came from local numerical trials on the editable rows. The kernel checks adjacent cells. It cannot guarantee a distant row will clear another.
- **Support loops.** I compared the same 16-sided drum with and without two profile rings, at the same camera and subdivision level. The rings cost 64 base triangles. Along the positive x generator the first sampled point reaching 99.9% of the straight wall radius moved from photo x 339.31 to 323.50, closer to the rim at 318. This measures how far the rounding spreads at those samples. A separate segment sweep found 48 sliver faces after smoothing a 24-sided pole and zero on the 16-sided version. The coarser base rim shows facets in close-up.
- **Contact.** The V2 lower rod had 8 of 8 judged samples inside the rail at base level. After smoothing it had 0 of 66, with a maximum observed gap of 7.99 mm. V3 adds end support and embeds the end in the rail. At base level 2 of 2 samples were inside, up to 4 mm deep. At level two 68 of 76 were inside, up to 2.83 mm deep with zero positive gap among judged samples. A separate Blender triangle overlap check found a path from the frame to all 21 V3 parts at both levels. This checks contact through overlaps. It does not establish a single welded shell.
- **Diagnostic controls.** The original V2 failure now reports 124 sliver faces and 247 thin triangles in one query. The unchanged repaired V2 mesh and V3 both report zero backfacing pixels at yaw ±90° at 899, 900, 901 and 1,200 pixels after the [shared edge correction](../systems/mesh-kernel.md#shared-edge-pixels). A reversed cube still fails.

## Repeat the checks

Run the [assembly gates](../../skills/mesh-critique/GATES.md#weapons-and-materials) on a fresh copy of each document. Use 10° for slivers and 160° for folds. Recheck the entire model after editing one part. On V2 the level two counts were 91 on the frame, 70 on the neck, 48 on the drum, 40 on the shield and 12 on the guard. V3's first pass still had 118 on the neck and drum. The final pass cleared both. The [modelling procedure](../../skills/hard-surface-weapons/SKILL.md#shape-a-continuous-surface) covers the decisions.

Run `cargo test -p genos-meshkernel --test hard_surface --test junk_report --test shade` for the tool regressions. The mesh debug binary took the V3 frame from 126 faces to 2,016 with `genos-mesh-scale --master frame.primitive.json --strokes 0 --undo 0 --mirror-strokes 0 --mirror-undo 0 --selects 0`.

## Remaining faults

1. **Medium, close view.** The simpler rear housing loses some of the rounded relief visible on V2. The base rim catches light in facets. Test a quad cap that accepts more radial segments before increasing the count again.
2. **Medium, assembly.** Uncreased subdivision softens the upper ridge and spur. The studs are shallower but remain separate pieces. The grip and mounts still intersect. Review deliberate seams and individual crease placement before baking.
3. **Scope.** Studio colours and the reflective red pass use Blender preview materials on the native meshes. Engine captures use neutral shading. UVs, baking, collision and production readiness remain untested.
