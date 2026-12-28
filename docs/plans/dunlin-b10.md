# B10 multi-view ear fitting

![Dunlin, B9, B10 and the donor](../../assets/source/dunlin-b10/comparison.jpg)

[Whole head](../../assets/source/dunlin-b10/portrait.jpg) ·
[Three human scans](../../assets/source/dunlin-b10/scans.jpg) ·
[Rear and grazing light](../../assets/source/dunlin-b10/lighting.jpg) ·
[Native topology](../../assets/source/dunlin-b10/mesh.jpg) ·
[Credits](../../assets/source/dunlin-b10/CREDITS.md)

## What changed

[B9](dunlin-b9.md) fit one profile. From behind, the second ear looked
like a smooth plate. B10 adds a raised return, broadens the skull under
the attachment and brings the inner shelf over the bowl. Compare the two
rear lighting directions. Under direct light the crease sweeps down the
back. With the light in front the lower gap still looks too dark.

Dunlin has only portrait references. I reduced the donor's influence
near the outline and restored the branch and notch after fitting. The
left lower branch stands 1.01 mm above the fossa, up from 0.63 mm.
The upper recess is still too round, and the tragus looks soft beside
the portrait. Left helix relief above the scapha fell from 2.31 to
1.25 mm. All 14 ordering tests pass. These changes are artistic
estimates of Dunlin's anatomy.

## Second sitter

![Profile, oblique, below and rear oblique](../../assets/source/dunlin-b10/second-fit.jpg)

The stronger fit targets Lee Perry-Smith's right ear. Both studies
mirror one ear onto the B9 skull. Differences in the surrounding jaw,
skull width and ear asymmetry remain outside the test.

For the registered scan I retained B9's translation of 17 mm back and
4 mm down. Sample first hits at 0.5 mm intervals after two subdivisions
on the scan. Use side, front, rear and upper views to fit. The sample
archive holds 21,408 local point and normal pairs. Three further viewing
directions were excluded from fitting and reviewed during iteration.
They see overlapping anatomy on the same person.

| Reserved view | Rays | B9 error mm | B10 error mm | Misses B9 → B10 |
| --- | ---: | ---: | ---: | ---: |
| Front oblique | 6,384 | 2.11 | 0.98 | 295 → 138 |
| Below | 4,660 | 3.91 | 2.16 | 0 → 0 |
| Rear oblique | 3,551 | 3.92 | 2.13 | 0 → 0 |

Each model receives one subdivision. Compare the first hit to the
registered target along the ray. Cap absolute error at 10 mm and give
a miss the full 10 mm penalty. The fitted rear view improved from 2.48
to 0.89 mm. An earlier trial reached 0.69 mm with a pointed lobe.
I retained a fuller lower edge. The result looks too flat from below.
On B9's separate 1,090 profile rays, uncapped mean error went from
1.47 to 0.76 mm. The scan still has a better defined canal entrance
and the fitted recess remains sealed.

## Rebuild and check

Use LFS assets, Python with NumPy and SciPy, Blender and the release
mesh_do example. The [tool record](../systems/mesh-kernel.md#fit-registered-ear-surfaces)
describes the coordinate system and controls.

```sh
base=assets/built/dunlin-b7/head.json
old=assets/source/dunlin-b9
src=assets/source/dunlin-b10
python tools/mesh/build-ears.py "$base" "$old/dunlin.json" --height 1.025 --lobe 1 --fit "$src/dunlin.json" --key bb10ac01ab220001 --out genos-debug/b10/dunlin
python tools/mesh/build-ears.py "$base" "$old/second.json" --projection 3.2 --fit "$src/second.json" --key bb10ac01ab220002 --out genos-debug/b10/second
tools/mesh/test-build-ears.sh
tools/mesh/test-ear-surface.sh
tools/mesh/portrait-regression.sh assets/built/dunlin-b9/head.json assets/built/dunlin-b10/head.json assets/source/dunlin-b8/portrait.json --ears assets/source/dunlin-b8/ear.json
```

One builder call per design now includes scan fitting and posterior
correction. The new test reconstructs both static files, checks the ear
warnings and rejects repeated view names. Comparing B9 with itself fails
the improvement test. The previous three static outputs still reproduce.
The builder produces the rest mesh. The rig is supplied separately.

## Geometry and motion review

The first Dunlin trial had 53 intersecting local face pairs before
subdivision and 106 afterwards. Spatial smoothing of the displacement
kept the two sides of the cartilage together. Both final fits had zero
local intersections on the inspected right side at both levels. Whole-head
Dunlin rest checks found none either. Both heads have 60,516 quads,
10,528 in the ear patches, zero slivers and zero ear folds at default
thresholds. The 31 pre-existing fold warnings elsewhere remain.

Dunlin preserved the 92 facial measurements. Play the
[native clips](../../assets/built/dunlin-b10/B10.gmesh) or run the
embedded eye and ear checks in [Blender](../../assets/source/dunlin-b10/B10.blend).
Both Blender checks passed 49 frames at cage and one subdivision.
In [native playback samples](../../assets/source/dunlin-b10/motion.csv)
each clip passed 97 local collision checks. Peak ear travel under the
closed-mouth jaw and cheek load was 1.59 mm. Local edge ratios ranged
from 0.914 to 1.115. Every gaze globe position matched B9. Open-mouth
speech and movement of the second fit remain untested.
