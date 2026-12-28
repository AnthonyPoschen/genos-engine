# B15 ears and cheek flow

![Right ear in four views](../../assets/source/dunlin-b15/ears.jpg)

[Facial wires](../../assets/source/dunlin-b15/flow.jpg) ·
[Clay and scan](../../assets/source/dunlin-b15/review.jpg) ·
[Other people](../../assets/source/dunlin-b15/people.jpg) ·
[Genos ear roots](../../assets/source/dunlin-b15/roots.jpg) ·
[Genos head](../../assets/source/dunlin-b15/native.jpg) ·
[Corner turns](../../assets/source/dunlin-b15/turns.jpg) ·
[Expressions](../../assets/source/dunlin-b15/poses.jpg) ·
[Blender study](../../assets/source/dunlin-b15/B15.blend) ·
[Credits](../../assets/source/dunlin-b15/CREDITS.md)

## Assessment

B15 uses 7,878 of 10,000 base quads (15,756 triangles), including the
neck, eye globes, oral and nasal interiors. The ears and joins take
3,864 quads, nearly half the head. This preserves the donor rim and
bowl at the cost of a dense ear next to a sparse cheek. B14 remains
the 4,092-quad control.

1. **High, eyes and mouth.** The lower orbit is smoother, but the
   eyelids still look punched out. A band turns sharply during closure.
   The resting lips remain 1.2 mm apart and the smile lacks cheek lift.
   Test lid contact in oblique views and asymmetric mouth poses next.
2. **Medium, ears.** Both ears use the same shape. The tragus is soft
   and the rear gap looks shallow from below. Test a different sitter
   and fit the two sides independently before claiming a general fit.
3. **Medium, jaw.** The side of the jaw is still broad and the turn
   under the mouth corners is abrupt. Test the jaw outline against the
   intended portrait before spending the remaining 2,122 quads.

## Ear recovery

B10 has two different heads. The new cage takes alternate spokes of
the **scan-fitted** ear in second.json, retains the cartilage roll and
reduces the rear rows. The 14 by 14 bowl grid replaces a 28 by 28
grid. Four quads connect each two skull edges to four shell edges.
Each ear shares 28 vertices with the face. The source used one
registered right ear mirrored to both sides.

[Right-ear errors](../../assets/source/dunlin-b15/ear-errors.csv)
are mean absolute first-hit differences in mm, capped at 10 mm with
misses charged 10 mm, after one subdivision.

| View | Rays | B14 | B10 Dunlin | B10 scan fit | B15 |
|---|---:|---:|---:|---:|---:|
| Front oblique | 6,384 | 7.46 | 3.27 | 0.98 | 1.06 |
| Below | 4,660 | 8.09 | 5.33 | 2.16 | 2.26 |
| Rear oblique | 3,551 | 7.40 | 6.28 | 2.13 | 2.23 |

Front oblique misses fell from 2,340 to 151. The B10 fit missed
138. The other views had no misses. These tests measure how much of
the B10 fit survived reduction. They reuse the same person.

## Face and motion

Six columns on each side connect the lower orbit and jaw. Two turn
under the lip instead of ending at the nose. The outer eye and chin
gain one support loop each. The skull and neck regain two rows.
B11 front scan depths guide the cheeks, outer sockets and mouth.
The [face measurements](../../assets/source/dunlin-b15/residuals.csv)
combine redistribution and refitting. The front view participated
in the fit. The other three directions share anatomy with it.

| Face region | B14 mm | B15 mm |
|---|---:|---:|
| Facial mask | 3.268 | 1.885 |
| Cheeks | 3.893 | 0.961 |
| Orbits | 3.744 | 2.648 |
| Lips | 2.418 | 1.281 |
| Nose | 2.736 | 2.533 |

Each view has equal weight and a 12 mm cap. Misses fell from 519 to
208 of 50,604. Lip misses rose from zero to six. The closed-eye donor
cannot validate the eye opening. Against B12, facial error rose from
1.495 to 1.756 mm. The two HUTUBS heads are visual references only.
The face mask excludes the ears.

All eight native targets passed the triangle check with zero slivers
and zero boundary edges at rest. Fold warnings went from 47 to 40 at
rest, 57 to 50 closed and 63 to 56 combined. At 41 samples on each
of two resolutions there were no nonadjacent intersections. Full
closure and the combined pose exposed no globe on the frontal grid.
Peak stretch reached 1.504× on the cage and 1.515× subdivided.
The 5.58 mm jaw gap matches B14. Wider opening remains untested.

All 81 Blender frames matched the generated poses within 0.001 mm.
Review frames 1, 17, 41, 57 and 73 with the subdivision modifier on
and off. Genos inspection uses the static head. The native documents
are [rest](../../assets/built/dunlin-b15/head.json) and
[closure](../../assets/built/dunlin-b15/blink.json). This study has
no native facial rig, dental forms, UV or collision qualification.

## Repeat the study

See the [tool requirements](../systems/mesh-kernel.md#rebuild-the-sparse-dunlin-study).
Use separate output directories for each version.

```sh
python tools/mesh/dunlin-cage.py --b15 --out genos-debug/b15
bash tools/mesh/test-dunlin-cage.sh --b15
blender -b --python-exit-code 1 -P tools/mesh/compare-portraits.py -- genos-debug/b15/head.json
blender -b --python-exit-code 1 -P tools/mesh/verify-ear-views.py -- assets/built/dunlin-b14/head.json genos-debug/b15/head.json assets/source/dunlin-b10/validation.npz
```

## Session retro

- The previous face test accepted placeholder ears. One B15 test command
  now includes the separate ear comparison and shared-root checks.
  Substituting B14 for the candidate fails all three ear views.
- The first reduced ear had seven intersections. Halving the posterior
  rows and relaxing the join removed all seven.
- One motion test caught 1.59× jaw stretch on the new support ring.
  Following both neighboring rings reduced this to 1.31× at equal opening.
