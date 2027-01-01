# B18 character planes and expression transfer

![B17 and B18 at the same scale](../../assets/source/dunlin-b18/compare.jpg)

[Blender study](../../assets/source/dunlin-b18/B18.blend) ·
[Native documents](../../assets/built/dunlin-b18) ·
[Wire comparison](../../assets/source/dunlin-b18/flow.jpg) ·
[Silhouettes](../../assets/source/dunlin-b18/outline.jpg) ·
[Three characters](../../assets/source/dunlin-b18/characters.jpg) ·
[Genos](../../assets/source/dunlin-b18/engine.jpg) ·
[Attribution](../../assets/source/dunlin-b18/CREDITS.md)

Keep the separate eyes, wider mouth surround and expression controls.
The broad jaw and narrow smile are distinct, but the three heads still
share a severe brow and thin lips. The silhouette overlay shows how
little the base shape changed. [B17](dunlin-b17.md) supplied the skull,
neck, nasal patches and outer grid. The orbit, chin, muzzle and ear
attachments were rebuilt within that scaffold. The horizontal grid is
still visible on the side of the cheek.

## What I studied

I inspected six consecutive frames at each of eight points in four
locally available lessons. These short samples show construction states.
They do not cover the whole modelling process.

- Dikko at [14m10s](https://www.youtube.com/watch?v=SwM19PgSdCM&t=850s)
  and [20m10s](https://www.youtube.com/watch?v=SwM19PgSdCM&t=1210s).
  The eye has its own surface. A few long quads turn from the cheek
  toward the mouth. I used separate 54-quad globes and a larger orbit.
- Dikko at [37m30s](https://www.youtube.com/watch?v=DJbU_WfR2Z0&t=2250s)
  and [52m50s](https://www.youtube.com/watch?v=DJbU_WfR2Z0&t=3170s).
  The coloured mouth surround extends to the chin. I expanded the
  mouth patch to six 36-vertex rings and a sealed centre.
- Anatomy for Sculptors at [3m37s](https://www.youtube.com/watch?v=5DZMV1kdXX8&t=217s)
  and [6m02s](https://www.youtube.com/watch?v=5DZMV1kdXX8&t=362s).
  The profile separates lip projection, the recess below it and the
  chin. I checked them in flat light before smoothing.
- Philippe Faraut at [1m03s](https://www.youtube.com/watch?v=3lXy-G3UVKA&t=63s)
  and [1m34s](https://www.youtube.com/watch?v=3lXy-G3UVKA&t=94s).
  The socket reads in shadow while the eye is unfinished. Compare the
  unpainted clay before adding irises.

## Art review

![Marked revisions](../../assets/source/dunlin-b18/edits.jpg)

Following the [On Mars review](https://onmars3d.ai/ai-assisted-3d-workflows-breakdown/),
I marked the problem areas, kept the cameras and studio light fixed,
and checked the reverse side. The oblique cameras use ±34° yaw and
4° elevation. Compare the professional stills qualitatively. Their
camera settings, actual angles and vertex counts are unknown.

1. **Cheek and lip volume, high.** The early muzzle looked like a ring
   glued onto the face. Blending its outer two rings into the jaw
   helped. [bunk](https://wiki.polycount.com/w/images/8/8a/Bunk_minimum_1.jpg)
   gets a stronger scowl from a projecting lip and wide chin with few
   cheek divisions. The B18 lip still collapses to a line in smooth
   light. [Tom Parker](https://wiki.polycount.com/w/images/a/a4/TomCrazyfoolParker_topology_breakdown.jpg)
   connects the nose and mouth surround more clearly. Next, replace the
   lateral grid between the eye, ear and lip with a few directed strips.
2. **Orbit and nose, high.** One trial had 12 intersecting face pairs
   before subdivision and zero after it. Moving the globes back cleared
   the collision. A dark inner corner, sharp brow and drilled nostril
   remain. The lower orbit blends into the cheek more gradually in
   [Uncharted 2](https://wiki.polycount.com/w/images/a/ab/Uncharted2_face.jpg).
   Check the corner in close-up before attempting gaze or blink.
3. **Ear, high.** The [ear sheet](../../assets/source/dunlin-b18/ears.jpg)
   shows a clearer rim and bowl. The lobe remains angular and the
   inner fold is shallow. B16 still wins on all three views.
4. **Expression, high.** The same displacement produced smiles with
   corners 1.30, 5.32 and 10.34 mm above the centre. [Fitting each
   displacement](../../assets/source/dunlin-b18/adjust.jpg) brought all
   three to +5 mm. The frown target was −6 mm. These are study targets.
   The [poses](../../assets/source/dunlin-b18/expressions.jpg) still
   lack cheek compression and convincing lid response. Across the test,
   the shortest relative edge was 0.611× on the long frown and the
   longest was 1.435× on the broad smile. This needs further work.

## Measurements

| Whole head | Quads | Slivers | Fold warnings | Quads over 30° twist | Worst twist | Steepest cheek turn |
|---|---:|---:|---:|---:|---:|---:|
| B17 | 1,456 | 0 | 58 | 12 | 40.8° | 20.9° |
| B18 | 1,986 | 0 | 42 | 4 | 46.8° | 7.7° |
| Broad | 1,986 | 0 | 42 | 8 | 44.1° | 9.4° |
| Long | 1,986 | 0 | 50 | 7 | 55.3° | 6.2° |

B18 spends 530 extra quads. Faces touching ear vertices increased
from 288 to 490. Globes account for 108 quads. The worst twist rose
at the ear on the base head and occurs below the nose on the long head.
The cheek values sample the same physical boxes as B17. A gentle
turn there does not establish good edge routing.

| Ear view | Rays | B17 misses → B18 | B17 capped mean → B18 | B16 mean |
|---|---:|---:|---:|---:|
| Angle | 6,384 | 738 → 475 | 2.93 → 2.24 mm | 1.06 mm |
| Below | 4,660 | 0 → 0 | 4.34 → 3.45 mm | 2.26 mm |
| Back | 3,551 | 226 → 189 | 4.08 → 3.42 mm | 2.23 mm |

## Repeat the test

Run `tools/mesh/test-facial-planes.sh` and `tools/mesh/test-character.sh`
from the repository root with [these prerequisites](../systems/mesh-kernel.md#offline-quad-plane-studies).
The second test checks regenerated bytes, topology, slivers, folds,
cheek turns and twist. It compares the base ear against B17 on B10 rays.

The three Blender objects open at rest. Set one shape key at a time.
The test samples both keys at 0, 25, 50, 75 and 100 percent per head.
It checks saved cage positions to 0.001 mm, edge ratios, corner lift
and nonadjacent intersections at both subdivision levels. No hits
occurred. Genos was inspected on the static base head. The eye shader
and expressions are Blender studies. No speech, gaze, blink or engine
animation was tested.

## Session retro

- B17's global checks missed expression transfer. The three smile
  heights now have a common local measurement and a matched sheet.
- A saved file opened with both keys at full weight. The second key
  included the first. The new check failed on that file and passed on
  the corrected basis-relative keys.
- One test invocation now covers regeneration, scan comparison and
  Blender checks. Separate cage and smooth previews remain necessary.
