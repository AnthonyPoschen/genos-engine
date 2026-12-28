# Dunlin B8 ear reconstruction

B8 replaces the ears on [B7](dunlin-b7.md). In profile the outer edge
now curls over the bowl. In front the lobe still comes to a point.
Keep this as a study baseline. It needs another likeness pass.

![Dunlin target, B7, B8 and a different human](../../assets/source/dunlin-b8/comparison.jpg)

[Whole portrait](../../assets/source/dunlin-b8/portrait.jpg) ·
[H0 to B8](../../assets/source/dunlin-b8/history.jpg) ·
[Outline overlay](../../assets/source/dunlin-b8/registration.jpg) ·
[Credits](../../assets/source/dunlin-b8/CREDITS.md)

## Lesson samples

I used 56 consecutive frames in seven eight-frame runs from the first
two lessons and 17 single-stepped browser views from the next two.
The time codes locate the sampled passages. This was selective study.
- [Follygon, Sphere to Realistic Face](https://www.youtube.com/watch?v=EdueuMmGZMo&t=631s), 631, 644, 672 and 703 seconds. Isolated blank shown with an edge view. An overhanging rim and a central excavation develop independently. The front flap interrupts the contour. The ear is then assessed on the head.
- [On Mars 3D, Facial Features](https://www.youtube.com/watch?v=gMY1EMLLaTQ&t=2294s), 2294, 2392 and 2491 seconds. The upper edge meets a cutout in the skull. Seen from behind, the free rim stands off a narrower return. Check the lower bridge edge-on. The character is stylised.
- [Blender Art, Retopology the Ears](https://www.youtube.com/watch?v=HlEWZG53wSQ&t=2170s), 36:10 and 37:40, four and three browser views. The perimeter strip turns inward on the anterior side. The edge view shows a narrower attachment behind the outer shell. Useful for loop planning, too simple for realistic internal anatomy.
- [Andrew Joseph Keith, Sculpting the Ear in Clay](https://www.youtube.com/watch?v=TvM6zGvCWJ4&t=420s), 07:00, 10:30 and 11:30, four, three and three browser views. The upper rolled edge casts its own shadow. A second shelf overhangs the bowl. The artist's fingers obscure the floor at 10:30. In the last sample, the notch is tapered and deep and stops above the broad lobe. An end card partly covers the upper sculpture.

## What the scans changed

Compare the [three scans](../../assets/source/dunlin-b8/scan-ears.jpg).
HUTUBS pp3 turns forward at the lobe. In pp4 the notch is tucked farther
in. Lee Perry-Smith has a narrower lower return. These are different
people. The processed acoustic meshes provide useful outlines but cannot
establish the depth of Dunlin's ear canal.

Dunlin's profile calls for more width behind the root and a forward
turn at the bottom. H0 had a more convincing front blend than H2, whose
interior shapes stood out like a separate insert. B7 softened both the
root and the folds until the ear looked like a single oval. B8 keeps the
front continuous and takes the back away from the skull before folding
the rim in. Compare the posterior gap and the underside in the history
sheet. The target has no rear view, so this return is an interpretation.

## How to reproduce the static head

Follow the [builder instructions](../systems/mesh-kernel.md#rebuild-both-ears-on-a-portrait).
The [design](../../assets/source/dunlin-b8/design.json) controls the outline,
fork, inner shelf, tragus, antitragus, bowl and notch. The B8 run adds
2.5% height and draws the lower end inward by 1.8 mm. The perimeter follows
the roll. A relaxed quad grid carries the inner relief. Individual edge
loops do not follow each branch. There is a recess at the canal entrance
and no open tunnel.

The first patch produced 365 slivers and 20 folds. A local intersection
test on one side counted 102 non-neighbour pairs on the cage and 196
after subdivision. Matching the ring order, widening the transition and
relaxing the root fixed the overlap. Triangle angle correction checks
both diagonals. The final [native head](../../assets/built/dunlin-b8/head.json)
has 60,522 vertices, 60,516 quads and 121,032 triangles. That adds 5,376
vertices over B7. Native checks found no boundary edges, bad winding, degenerates or
non-manifold edges. At the [portrait thresholds](dunlin-b3.md) of 10°
for slivers and 160° for folds, B7 and B8 each had zero of either.
The default 100° fold threshold flagged 31 faces or edges on B7 and
39 on B8. The eight additional turns (100.36–103.29°) sit near the
rear lip of the roll, four per side. Keep the undercut for this study
and soften the turn in a future pass. The builder test bounds both
location and severity of these warnings. Whole-head rest checks
found zero non-adjacent face intersections at 60,516 and 242,064 faces.

![Cage, surface and engine checks](../../assets/source/dunlin-b8/mesh.jpg)

## Relief, light and regression

Run from the repository root with LFS files present and mesh_do built.

```sh
tools/mesh/test-portrait-regression.sh
tools/mesh/test-build-ears.sh
src=assets/source/dunlin-b8
b7=assets/built/dunlin-b7/head.json
b8=assets/built/dunlin-b8/head.json
tools/mesh/portrait-regression.sh "$b7" "$b8" "$src/portrait.json" --ears "$src/ear.json"
tools/mesh/ear-relief.sh "$b8" "$src/ear.json" --side right --part ear_mass
```

Substitute B7 for the candidate to reproduce 12 failures at 14 B8 ear
comparisons. Some B7 rays land on the scalp. That result describes the
fit at the target coordinates, not a score for arbitrary ears. B8 passed
all 14 and both ear-only casts covered all landmarks. The 92 face and eye
measurements had zero change. Both globe fits passed. B6 as candidate
without the ears option failed 12 of 92, a separate eye regression test.

| Lateral difference in B8 | mm |
| --- | ---: |
| Helix above scapha | 3.07 |
| Upper and lower forks above fossa | 7.38 and 4.75 |
| Tragus and antitragus above notch | 6.59 and 7.52 |
| Tragus and antitragus above bowl | 5.77 and 6.70 |

[Sections](../../assets/source/dunlin-b8/sections.jpg) use first hits along
X at Y 1668 and 1650 mm, from Z −17 to 26 in 1 mm steps. These rays cannot
see behind the roll. In the [lighting comparison](../../assets/source/dunlin-b8/lighting.jpg)
look for the dark band that moves under the rim and the second shadow
at the inner fork. In the original 420-square profile renders, median
8-bit grey in 9 × 9 patches at (199,107) and (199,126) was 179 and 197
on B7 under the upper light. B8 gave 192 and 55. In soft light B8 gave
185 and 125. This is contrast at fixed screen positions. Exposure,
placement and surface direction all affect it.

## Motion

Play [B8.gmesh](../../assets/built/dunlin-b8/B8.gmesh) with B7's eye atlas.
[GazeBlinkTurn and EarAttachment measurements](../../assets/source/dunlin-b8/motion.csv)
use Mesh::sample_clip every 1/48 s including endpoints. Each clip has
97 samples. For the local collision and edge tests, retain faces touching
the rest region |X| > 53, |Y − 1655| < 50, |Z| < 52 mm. Compare unique
edge lengths with rest and count intersecting face pairs without shared
vertices. Travel uses ear_mass only and includes head turn.

- GazeBlinkTurn had no local intersections. All 4,100 globe vertices
  matched B7 at every sample. The head turn moved the ear up to 21.22 mm.
- [EarAttachment in Genos](../../assets/source/dunlin-b8/attachment.mp4)
  loads the jaw, resets, lifts the cheek, combines both and resets. Peak
  poses occur at frames 11, 31 and 41 at 24 fps. The jaw uses a weighted
  rotation up to 5 degrees with the mouth sealed. The smile is a cheek
  displacement. Neither tests speech. Local edge ratios ranged from
  0.9144 to 1.1150. Peak ear travel was 1.60 mm with no intersecting pairs.

In [B8.blend](../../assets/source/dunlin-b8/B8.blend), play frames 1–49 for
eyes and 50–98 for the attachment. Run the embedded Check eyes.py and
Check ears.py from Blender's text editor. Both passed 49 frames on the
cage and again at subdivision level one. The ear check rejects local
overlaps, absent motion and edge ratios outside 0.75–1.25. These are
engineering limits for this study. The static builder does not regenerate
the rig or movie.

## Session review

The builder replaces seven exploratory versions with one repeatable
command for this head. The combined check replaces separate face, eye
and two ear runs with one report. Whole-head profile error stayed at
0.83 mm and front error changed from 1.51 to 1.50 mm. Neither caught
the lost folds. The new depth tests still miss a thin lobe.

1. **High priority.** Round the pinched lower edge and thicken its
   underside. Check the front and three-quarter target before accepting it.
2. **Medium.** Soften the angular fork, separate the tragus more clearly
   from the cheek and vary the near-uniform rim thickness. Both ears
   currently share one design. Test a different sitter before generalising.
3. **Untested.** Repeat with a moving lower lip, open jaw and actual
   dialogue. Recheck the posterior gap after fitting hair or headgear.
