# B14 facial edge flow under 4,096 quads

![B13 and B14 projected cage edges](../../assets/source/dunlin-b14/flow.jpg)

[Clay and scan](../../assets/source/dunlin-b14/review.jpg) ·
[Two more people](../../assets/source/dunlin-b14/people.jpg) ·
[Lid turns](../../assets/source/dunlin-b14/turns.jpg) ·
[Poses](../../assets/source/dunlin-b14/poses.jpg) ·
[Genos](../../assets/source/dunlin-b14/native.jpg) ·
[Blender study](../../assets/source/dunlin-b14/B14.blend) ·
[Credits](../../assets/source/dunlin-b14/CREDITS.md)

## What still fails

1. **High, cheeks and eyes.** Dark hollows sit below the lower lids. The
   outer socket turns earlier but the cheek grid still runs sideways.
   The line from the eye to the mouth still meets a junction above the
   lip. Carry the next strip diagonally across the cheek and compare
   the low view and profile before adding more loops.
2. **High, mouth.** The lower lip is less wavy. Both corners still bunch
   and the symmetric smile barely moves the cheeks. The mouth rests
   partly open. Test lip contact and asymmetric cheek lift at a fixed
   jaw opening. The pocket has no teeth or tongue.
3. **Medium, skull and neck.** Long faces above the brow and on the neck
   pay for the face. Review their spacing in profile. The B1 ear blocks
   and untextured globes remain placeholders. This is a topology study
   with static native poses, no engine rig, UV or collision qualification.

## What the lessons changed

I measured consecutive frame changes across both Dikko lessons and
visually stepped through 75 frames in nine short runs around joins
and deformation, with overview samples between them.

- [Modelling for Animation 06](https://www.youtube.com/watch?v=SwM19PgSdCM&t=395s)
  maps poles and the chin loop at 6:35. At 11:43 a sparse bridge joins the
  inner orbit and nose. At 13:14 the chin strip is still isolated. At
  20:28 and 40:04 the cheek turn and jaw outline show where it connects.
- [Ultimate Character Modelling 6](https://www.youtube.com/watch?v=DJbU_WfR2Z0&t=1260s)
  shows the strip running below the orbit, past the mouth and toward
  the jaw at 21:00. I checked the buildup at 14:32 and 19:10, the fill at
  25:40 and the deformation at 81:40. The stylised nose gives little
  guidance on nostril depth, so B14 retains B13's nasal tubes.

B14 rebuilds from B1 and B12. Removing one neck and one skull row
saves 104 quads. Keeping four inset corners per socket costs eight.
Enlarging the mouth footprint removes another 48. Eight 44-edge bands
and a 14 by 8 rear wall replace seven 36-edge bands and a 12 by 6 wall.
The net change is −4, giving 4,092 quads including both globes and ears.
The expanded boundary curves from the nasal wings around the chin.
The inner eyelids retain B13's connectivity.

## Measurements

Mean absolute first-hit depth difference in mm against Lee Perry-Smith
after one subdivision. The donor has closed eyes. The main mask excludes
the openings. HUTUBS pp3 and pp4 are visual checks on broad planes only.

| Region | B13 | B14 |
|---|---:|---:|
| Whole mask | 3.384 | 3.268 |
| Orbits | 4.056 | 3.744 |
| Cheeks | 4.214 | 3.893 |
| Nose | 2.855 | 2.736 |
| Lips | 2.617 | 2.418 |

[Per-view data](../../assets/source/dunlin-b14/residuals.csv) shows
448 → 519 missed rays out of 50,604, including 296 → 354 from below.
Profile error rose from 3.591 to 3.610 mm. Against B12 itself the whole
mask worsened from 1.368 to 1.495 mm and the eye zone from 1.390 to
1.564 mm. The donor helped shape B12. This measures fit to a related
surface and includes position changes alongside topology changes.

The native check passed all eight targets with zero slivers. Fold
warnings went from 45 to 47 at rest and 58 to 57 closed, reaching
63 combined. The right and left lids sealed on the frontal grid.
Peak inner and outer closure turns remain 148.21° and 143.24° in the
B13 boxes. Sharing upper lid travel reduced the new outer peak stretch
from 1.332× to 1.306×. At 41 samples per resolution the whole head
had zero nonadjacent face intersections. Maximum stretch was 1.504×
on the cage and 1.515× after one subdivision.

The first jaw test stretched one corner edge 3.05×. Easing rotation
at the corners and reducing the angle from 0.08 to 0.047 radians
brought the final jaw-only maximum to 1.297×. The central cage gap
went from 1.20 to 5.58 mm. Wide opening remains untested.

## Repeat and review

See the [tool options](../systems/mesh-kernel.md#rebuild-the-sparse-dunlin-study).
The default B13 test still reproduces its published heads byte for byte.

```sh
python tools/mesh/dunlin-cage.py --anatomical --out genos-debug/b14
bash tools/mesh/test-dunlin-cage.sh --anatomical
blender -b --python-exit-code 1 -P tools/mesh/compare-portraits.py -- genos-debug/b14/head.json
```

All 81 Blender frames matched the pose interpolations within 0.001 mm.
Inspect frames 1, 17, 41, 57 and 73 for rest, closure, smile, jaw
and combined. Toggle subdivision to inspect the base wires.

## Session retro

- One test invocation now covers 41 samples per resolution versus 17
  for B13, including the failed jaw case and an actual 44-edge loop walk.
- One comparison invocation measures three heads in four views against
  both targets. Previously the blink test supplied no scan comparison.
- The revised critique calls for the gap alongside stretch and individual
  view misses alongside mean error. Both affected the verdict here.
