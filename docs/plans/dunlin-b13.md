# B13 sparse face and edge flow

![B12 and B13 projected wires](../../assets/source/dunlin-b13/flow.jpg)

[Matched clay views and scan](../../assets/source/dunlin-b13/review.jpg) ·
[Genos mesh inspection](../../assets/source/dunlin-b13/native.jpg) ·
[Outlines](../../assets/source/dunlin-b13/outlines.jpg) ·
[Blender study](../../assets/source/dunlin-b13/B13.blend) ·
[Credits](../../assets/source/dunlin-b13/CREDITS.md)

## Findings in order of importance

1. **Cheek and mouth, high.** Both designs run mostly horizontal and
   vertical edges across the cheek. B13 exposes rectangular patches
   around the sockets and lips. The lip loops crowd into corners and
   the lower lip looks wavy. Route a band from the nasal wing past
   the mouth corner and around the chin. Test a smile and jaw opening
   before adopting this layout. Neither move is in this study.
2. **Lids, high.** The closed corners improved. The open inner corner
   became sharper and dark points remain on closure. Preserve separate
   upper and lower runs. Give the inner corner a wider turn and check
   the trough below it in oblique light.
3. **Nose, medium.** The underside still reads with much less geometry.
   The nose wing looks angular at its outer boundary. Recover the
   highlight there before adding segments behind the opening.
4. **Budget, medium.** Broad rows still continue into the neck and
   around the head. The ears are B1 blocks. B12 remains the detailed
   reference for ears, mouth anatomy and rig motion.

## What transferred from hard surfaces

The [V6 revolver](on-mars-3d-revolver-v6.md) used a low cage, local
support and a separate master. The same audit on the original V6
cage and master counted 1,588 and 17,362 quads. Both had 224 interior
poles. The drum alone went from 420 to 6,720 quads, kept 56 poles and
reduced its steepest adjacent face turn from 63.6° to 35.9°. This
angle measures the surface across an edge. The V6 panel test measures
a change of direction along the panel outline.

On the face, the practical equivalent is to inspect the cage and
smoothed result at the same scale and see what a support loop buys.
A rigid recess can use a crease. A moving lid also needs to clear
the globe, close and reopen. The shared [flow tool](../systems/mesh-kernel.md#audit-edge-flow-across-assets)
measures both kinds of asset. The acceptance checks differ.

## Budget and routing

B13 starts with the B1 head and neck loft. It fits front vertices
towards B12 samples, cuts local patches and builds new rings. The
eyelids use 14 vertices per side of the opening with short corner
edges. The mouth has seven 36-point rings and a rectangular back.
B13 omits teeth and tongue, retains placeholder ears, and uses simple
spherical globes. This is a diagnostic cage. The whole reduction
includes those omissions.

| Area | B12 quads | B13 quads |
|---|---:|---:|
| Face and neck, including sockets and mouth | 47,616 | 3,342 |
| Ear surfaces | 10,304 | 266 |
| Shared ear and skin seams | 224 | 56 |
| Globes | 4,096 | 432 |
| Crowns and tongue | 1,536 | 0 |
| Total | 63,776 | 4,096 |

![B12 nostril first hits](../../assets/source/dunlin-b13/nose-flow.png)

B12 has 44 points per nostril ring, with eight spans behind the
opening and an 11 by 11 floor. That costs 946 interior quads for the
pair. A 510 by 510 frontal ray grid over 43 mm reached 150 of them.
The same grid at 48° below reached 116 of 121 floor faces on each
side. B13 uses 12 points, two spans inside the sampled throat and
a three by three floor, 66 interior quads across both sides.
The complete nasal patches cost 1,650 and 138 quads respectively.

## Blink review

![Matched corner boxes and wireframe](../../assets/source/dunlin-b13/corners.jpg)

The boxes include hidden faces and the globe where it enters the box.
B12 uses its Blink 100% shape key. The B13 blink is newly authored,
so this tests two designs, not an isolated change in polygon count.

| Left eye | B12 inner | B13 inner | B12 outer | B13 outer |
|---|---:|---:|---:|---:|
| Interior poles | 7 | 0 | 4 | 0 |
| Peak turn open | 87.9° | 99.5° | 107.3° | 101.5° |
| Peak turn closed | 168.6° | 148.2° | 169.6° | 143.2° |
| Peak closed edge length relative to rest | 1.54 | 1.29 | 1.54 | 1.30 |

![Blink under subdivision](../../assets/source/dunlin-b13/lid.jpg)

All 34 whole-mesh checks passed with no detected non-adjacent
intersections. Each frontal eye grid saw 31,357 open hits on the cage,
33,890 after one subdivision and zero at closure on both. This checks
frontal occlusion only. Peak edge ratios were 1.504 and 1.515.
The five native poses passed topology with zero slivers. Default
fold warnings rose from 21 on B12 at rest to 45 on B13, reaching
58 at closure. The steepest rest turn is now at the mouth corner.
Those warnings and the visible pinches keep the study experimental.

## Repeat the test

```sh
tools/mesh/test-topology-flow.sh
tools/mesh/test-dunlin-cage.sh
python tools/mesh/dunlin-cage.py
python tools/mesh/topology-flow.py genos-debug/dunlin-cage/head.json \
  --pose genos-debug/dunlin-cage/blink.json \
  --box inner 19.73 1682.3 103 3 6 9 --box outer 43.29 1683.56 103 3 6 9
```

Scrub frames 1–33 of the Blender file. Frame 17 is closed. Toggle the
subdivision modifier to compare the cage with the render. The two
native documents are [rest](../../assets/built/dunlin-b13/head.json)
and [closure](../../assets/built/dunlin-b13/blink.json). All 33 saved
Blender frames matched the interpolated targets within 0.001 mm.

## Lessons for the next pass

The earlier gates missed the corner folds and the cost of hidden
faces. One audit now compares both corners, rest and pose. A first
sparse blink leaked after subdivision. One lid support row sealed
it. A later trial limited cage stretch to 1.48 but reached 1.69 after
smoothing. Adjusting the two interior bands reduced that to 1.52.
The updated skills require both resolutions before adding detail.
