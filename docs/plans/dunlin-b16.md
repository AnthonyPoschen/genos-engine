# B16 facial topology template

![B15 and B16 wires](../../assets/source/dunlin-b16/flow.jpg)

[Oblique wire and clay](../../assets/source/dunlin-b16/oblique.jpg) ·
[Scan comparison](../../assets/source/dunlin-b16/review.jpg) ·
[Brows](../../assets/source/dunlin-b16/brows.jpg) ·
[Alternate proportions](../../assets/source/dunlin-b16/comparison.jpg) ·
[Pose sheet](../../assets/source/dunlin-b16/poses.jpg) ·
[Lid turns](../../assets/source/dunlin-b16/turns.jpg) ·
[Genos](../../assets/source/dunlin-b16/native.jpg) ·
[Blender file](../../assets/source/dunlin-b16/B16.blend) ·
[Credits](../../assets/source/dunlin-b16/CREDITS.md)

## Findings

1. **Brow and eyes, high.** Rows transition more evenly into the
   forehead. The inner eye still has a dark corner and closing turns
   reach 148°. The alternate brow has a much softer overhang than
   bunk's design. Test inner and outer brow control independently.
2. **Nose and cheek, high.** The underside of the nose lost some depth.
   Eight poles now fall inside the cheek mask, previously zero. Test
   one-sided cheek compression before treating this as production flow.
3. **Mouth, medium.** The chin band is continuous but the lip corners
   still crowd. The mouth stays slightly open. Preserve the tested gap
   while adding independent lip closure.

## Reference study

I reviewed the [Polycount collection](https://wiki.polycount.com/wiki/FaceTopology)
and visually stepped through eight successive frames at each of three
points in Dikko's lessons. The still references supply the finished
layouts. The clips show construction and brush movement.

- [17:17](https://www.youtube.com/watch?v=SwM19PgSdCM&t=1037s)
  shows the sparse cheek beside a separate mouth opening. The cursor
  travels from the cheek across the mouth area.
- [30:25](https://www.youtube.com/watch?v=DJbU_WfR2Z0&t=1825s)
  shows rows turning around the mouth beneath the side of the nose.
  [46:15](https://www.youtube.com/watch?v=DJbU_WfR2Z0&t=2775s)
  shows a narrow strip above the outer eye running to the temple.
- [Tom Parker](https://wiki.polycount.com/w/images/a/a4/TomCrazyfoolParker_topology_breakdown.jpg)
  connects the brow over the bridge and surrounds the mouth and chin.
  I used these routes for the gold and green bands. His lower band
  angles more sharply over the nose. [Naughty Dog](https://wiki.polycount.com/w/images/a/ab/Uncharted2_face.jpg)
  turns cheek rows diagonally toward the mouth. B16 retains more of a
  vertical grid. [Nazar Noschenko](https://wiki.polycount.com/w/images/e/ed/Nazar_Noschenko_topology.jpg)
  shows a broader transition into the temple.
- [bunk's example](https://wiki.polycount.com/w/images/8/8a/Bunk_minimum_1.jpg)
  keeps a tight brow overhang, large planar cheeks and a decisive chin
  with few edges. Compare the [second shape](../../assets/source/dunlin-b16/profile.jpg).
  The extra width alone did little to reproduce that expression.
  The references show projected edges. They do not establish exact
  angles, deformation quality or the artists' underlying rig controls.

## Template and fit

The B15 adapter operates on connectivity before reading surface positions
for fitting. It collapses the inset socket corners, splits each six-way
nasal junction and inserts two closed 52-edge paths with regular
four-edge vertices. The lower path splits both chin junctions. The
cage retains B15's inner lids, oral pocket, globes and ears. Both shapes
share 8,080 quads and 8,086 vertices. The 10,000-quad limit includes
hidden geometry. The second shape uses mirrored changes to the jaw,
chin, cheek and brow. This demonstrates reuse within the B15 family.
Arbitrary scans need landmark correspondence first.

[Flow data](../../assets/source/dunlin-b16/flow.json) uses facial skin
within 57 mm of centre, above 87 mm depth and between 1574 and 1722 mm
height. Brow height spans 1694–1718 mm. The cheek spans 1622–1672 mm
beyond 21 mm from centre. Each pose selects its own sample. Edge bend
measures deviation from straight through a four-edge vertex. Spacing is
the longer edge divided by its opposite. Face turn compares normals
across a shared edge. The following are 95th percentiles.

| Region | Bend B15 → B16 | Spacing B15 → B16 | Face turn B15 → B16 |
|---|---:|---:|---:|
| Brow | 44.90° → 31.36° | 2.65 → 1.53 | 41.25° → 29.80° |
| Cheek | 39.52° → 29.84° | 1.87 → 1.54 | 29.80° → 26.71° |
| Face | 71.95° → 63.54° | 3.09 → 2.39 | 69.19° → 61.63° |

The mask has 38 poles versus 48 and zero six-way junctions versus
four. The brow has two poles versus eight. The new head is 0.358 mm
from B15 on the [four-view depth test](../../assets/source/dunlin-b16/residuals.csv).
Against Lee Perry-Smith the error increased from 1.885 to 2.025 mm
and misses rose from 208 to 274 of 50,604. The right ear retained
1.06, 2.26 and 2.23 mm in the three B10 views.

## Motion and verification

The rest and combined fold warnings increased from 40 and 56 to 41
and 57. All 20 native targets passed the 20,000 triangle check with
zero slivers. Both shapes passed 57 samples at two resolutions with
no nonadjacent intersections. Full blinks sealed on the frontal grid.
Peak B16 blink stretch was 1.529× on the cage and 1.520× subdivided,
up from 1.504× and 1.515×. The middle brow sample rose 4.46 mm and
fell 2.67 mm. All 113 saved Blender frames matched the generated poses
within 0.001 mm. Inspect frames 1, 17, 41, 57, 73, 89 and 105.
Genos renders use static geometry. No engine facial rig was tested.

See the [tool options](../systems/mesh-kernel.md#fit-and-audit-the-b16-template).
The [native rest cage](../../assets/built/dunlin-b16/head.json) and
[closure](../../assets/built/dunlin-b16/blink.json) reproduce byte for byte.

```sh
python tools/mesh/dunlin-cage.py --b15 --out genos-debug/b15
python tools/mesh/face_template.py genos-debug/b15 --out genos-debug/b16
python tools/mesh/face_template.py genos-debug/b15 --profile assets/source/dunlin-b16/planes.json --out genos-debug/wide
python tools/mesh/face_flow.py assets/built/dunlin-b{15,16}/head.json
bash tools/mesh/test-face-template.sh
blender -b --python-exit-code 1 -P tools/mesh/compare-portraits.py -- genos-debug/b16/head.json --b15
```

## Session retro

- The previous pose test missed six-way junctions. One test command
  now compares both shapes and includes flow and brow travel.
- One call fits the complete expression set. Sharing displacement
  across new rows brought a failed 1.552× blink below 1.55×.
- Refitting against nearby triangles reduced nose drift from 0.875 to
  0.607 mm. Keep depth error beside the wire comparison.
