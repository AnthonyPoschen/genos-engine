# B17 facial planes at 1,456 quads

![B16 and two B17 shapes](../../assets/source/dunlin-b17/planes.jpg)

[Editable Blender cage](../../assets/source/dunlin-b17/B17.blend) ·
[Native heads](../../assets/built/dunlin-b17) ·
[Wires](../../assets/source/dunlin-b17/flow.jpg) ·
[Outlines](../../assets/source/dunlin-b17/outline.jpg) ·
[Three shapes](../../assets/source/dunlin-b17/variants.jpg) ·
[Genos](../../assets/source/dunlin-b17/engine.jpg) ·
[Credits](../../assets/source/dunlin-b17/CREDITS.md)

Use B17 to judge the planes. Keep [B16](dunlin-b16.md) for expression work.
B17 has 82% fewer quads. The budgets include the head, ears and neck in
both cases. B17 seals the mouth and uses fixed patches in place of
separate eyeballs. Its two Blender keys change proportions. No gaze,
speech, blink, skinning or likeness test was performed.

## Artistic review

![Marked changes](../../assets/source/dunlin-b17/edits.jpg)

I adapted the [On Mars vehicle review](https://onmars3d.ai/ai-assisted-3d-workflows-breakdown/)
to a face. I kept the orthographic framing and area lights fixed across
passes, marked three regions and inspected the reverse angle before
accepting a change. The clay views use a 285 mm field, with the
oblique cameras at ±34° yaw and 4° elevation. The Genos views include
a live placement at 2,912 triangles and separate mesh inspections.
The silhouette overlay shows that the largest outline change is the
neck taper. Most of the change in the cheek is internal.

1. **Eyes and brow, high.** The straight visor now rises toward the
   temple. The [eye trials](../../assets/source/dunlin-b17/lids.jpg)
   show why the 46-warning pass lost. The lid all but disappears
   after subdivision. Raising it too far made a tube with 86 whole-head
   fold warnings. The compromise gives 58 and leaves a blunt inner corner.
   Build the next lid around a separate globe and test closure.
2. **Cheek to ear, high.** A local correction made a shelf across the
   entire side. Feathering depth across several rows cut the worst turn
   in each cheek box from 79.5° to 20.9°. The draft was flatter still.
   A horizontal shadow remains below the ear. The 16-spoke rim and bowl
   read better than the draft ring, but the back is angular and the
   tragus and lobe lack separation. Move rows from the rear skull to
   the root and test a shorter cheek plane.
3. **Mouth and nose, high.** The nasal bridge now separates the two
   nostril patches without six-edge junctions. The underside still
   looks drilled. The lower lip vanishes into the chin in smooth light.
   Block out the wedge of the upper lip, the roll of the lower lip and
   the plane below it before cutting a mouth opening.
4. **Jaw, medium.** The broad shape pushes the chin forward and the long
   shape narrows the jaw. The three faces still share the same severe
   brow and similar mouth. Try opposing expressions on a coarse cage
   before assuming that the topology transfers to different people.

## Professional comparison

The [Polycount gallery](https://wiki.polycount.com/wiki/FaceTopology)
contains different cameras, materials and subdivision states. These are
visual guides. Their actual edge angles cannot be measured from the images.

- [bunk](https://wiki.polycount.com/w/images/8/8a/Bunk_minimum_1.jpg)
  carries the scowl through the nose, projecting lip and wide chin. A
  handful of broad cheek faces let those small turns stand out. B17
  spends too many parallel rows on the side and too few on lip volume.
- [Tom Parker](https://wiki.polycount.com/w/images/a/a4/TomCrazyfoolParker_topology_breakdown.jpg)
  shows the eye bands meeting over the nose and a wider mouth surround.
  B17 still reads as separate eye and mouth inserts in a horizontal grid.
- [Uncharted 2](https://wiki.polycount.com/w/images/a/ab/Uncharted2_face.jpg)
  shows a clearer transition from the lower orbit to the side plane.
  Compare the wire to our oblique view before judging the textured result.

## Reproduce

Run `tools/mesh/test-facial-planes.sh` from the repository root with
[these prerequisites](../systems/mesh-kernel.md#offline-quad-plane-studies).
The test rebuilds all three documents, compares bytes, checks the two
rejected cages and samples both cheeks. It checks the same face order,
valence ≤5 and nonadjacent intersections at subdivision levels 0 and 1.
It does not score artistic quality. The local limits only apply here.

| Cage | Quads | Slivers | Fold warnings | Quads twisted over 30° | Worst twist | Steepest cheek turn |
|---|---:|---:|---:|---:|---:|---:|
| B16 | 8,080 | 0 | 41 | 343 | 114.5° | 11.5° |
| Draft | 1,450 | 0 | 80 | 44 | 120.1° | 14.3° |
| Rejected ridge | 1,450 | 0 | 46 | 14 | 41.4° | 79.5° |
| B17 | 1,456 | 0 | 58 | 12 | 40.8° | 20.9° |
| Broad | 1,456 | 0 | 56 | 10 | 40.7° | 23.1° |
| Long | 1,456 | 0 | 46 | 12 | 43.4° | 20.1° |

The worst final twist is at the ear. Counts depend on density. The
B16 cheek boxes sample the same space on a different surface.

```sh
python tools/mesh/quad_planes.py assets/source/dunlin-b17/draft.json assets/built/dunlin-b17/head.json
python tools/mesh/topology-flow.py assets/source/dunlin-b17/ridge.json --box R 58 1643 68 14 14 22 --box L -58 1643 68 14 14 22
```

## Session retro

- The original sparse-face advice covered adjacent turns. It missed
  diagonal changes inside one quad. The new probe checks both splits
  in one call across all meshes, replacing one scratch call per mesh.
- The ridge and first feathered pass both had zero slivers and 46
  folds. The two cheek boxes distinguish them. Require a populated
  sample on both sides. Keep the annotated rejection next to the edit.
- The new generator uses one call for three shapes. One regression
  command replaces separate generation, inspection and Blender checks.
  Keep the matched visual review separate. It caught the recessed eye.

## Ear regression

[Matched Genos details](../../assets/source/dunlin-b17/earcheck.jpg)
show the loss of the inner fold and a broad flat rear attachment.
The separate ear improvement gate fails on every B10 validation view.
Keep B16 as the accepted ear. The static cage checks above do not
establish agreement with the scan.

| View | Rays | B16 misses | B17 misses | B16 capped mean mm | B17 capped mean mm |
|---|---:|---:|---:|---:|---:|
| Angle | 6,384 | 151 | 738 | 1.06 | 2.93 |
| Below | 4,660 | 0 | 0 | 2.26 | 4.34 |
| Back | 3,551 | 0 | 226 | 2.23 | 4.08 |

```sh
blender -b --factory-startup --python-exit-code 1 -P tools/mesh/verify-ear-views.py -- assets/built/dunlin-b16/head.json assets/built/dunlin-b17/head.json assets/source/dunlin-b10/validation.npz
```
