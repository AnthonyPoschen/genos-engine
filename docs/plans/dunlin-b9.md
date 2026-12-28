# B9 ear shape and transfer

![Dunlin study](../../assets/source/dunlin-b9/comparison.jpg)

[Three human scans](../../assets/source/dunlin-b9/scans.jpg) ·
[Whole portrait](../../assets/source/dunlin-b9/portrait.jpg) ·
[Lighting and rear views](../../assets/source/dunlin-b9/lighting.jpg) ·
[Topology](../../assets/source/dunlin-b9/mesh.jpg) ·
[Credits](../../assets/source/dunlin-b9/CREDITS.md)

## Dunlin

The front view in [B8](dunlin-b8.md) exposed the thin tip that the relief
rays missed. The new shell separates the lobe surfaces, eases the cheek
blend near the tip and varies roll width from crown to descending rim.
Broader branches soften the angular junction. Local projection brings
the tragus forward over the canal recess. The first large displacement
made it look swollen. The retained version reduces the displacement and
adds a shallow groove on the cheek side.

| Check | B8 | B9 |
| --- | ---: | ---: |
| Lower tip span | 5.1 mm | 7.8 mm |
| Default ear fold warnings | 8 | 0 |
| Default whole head fold warnings | 39 | 31 |
| Ear relief comparisons passed | 14/14 | 14/14 |
| Left lower branch above fossa | 4.75 mm | 0.63 mm |

The lower fork has lost some definition. A positive value passes the
ordering test even when the shadow is weak. Retain the smoother junction
and refine the underside of that branch separately. The tip measurement
uses the X range of ear vertices 0.5–1.5 mm above each side's minimum Y.
It describes visible breadth. Both ear patches retain 10,528 quads in
total. The rest head retains 60,516 quads, zero slivers, no open or
non-manifold edges and 31 inherited fold warnings outside the ears.

## Second sitter

![Scan comparison](../../assets/source/dunlin-b9/second-fit.jpg)

Lee Perry-Smith's upper shelf is broader, the lower return is narrower
and the outline is longer. HUTUBS pp3 and pp4 show how much the lower
sweep varies. I fitted Lee's right ear to the existing Dunlin cut and
mirrored the design. The second asset is a static ear study on the same
head. It cannot establish a full likeness or bilateral asymmetry.

The profile cameras in the sheets retain head placement. For the separate
numeric comparison, cast from anatomical right toward +X on a 1 mm grid.
At each listed Y and Z, sample the scan 4 mm higher and 17 mm farther
forward to align its ear. Record outward X in mm at the first surface,
with one subdivision on each design and two on the scaled scan. Use the
same 1,090 positions inside a hand-drawn ear mask for every comparison.
The [depth table](../../assets/source/dunlin-b9/fit.csv) contains the
samples used for the scores.

| Design | Mean absolute error | Median | 90th percentile |
| --- | ---: | ---: | ---: |
| B8 | 4.78 | 4.36 | 8.61 |
| B9 Dunlin | 3.94 | 3.34 | 8.08 |
| B9 second fit | 1.47 | 1.14 | 2.98 |

The first custom design reached 2.12 mm. I then sampled the median
signed depth difference in 3 × 3 neighbourhoods on a coarser 5 mm grid.
Local projection offsets corrected the broad shelf. I adjusted the lower
edge and canal separately. An extra pass exaggerated the lower ridge and
worsened mean error to 1.69 mm. I kept the previous fit. The table
measures fitting error on the reference used during shaping. First hits
cannot report the rear gap, inner occlusion or depth of an open canal.

**Remaining faults.** The rear root looks too narrow against all three
scans. The second fit loses the sharp overhang into the bowl, particularly
from the front. Both designs have a sealed recess. Get a second rear and
front constraint before spending more vertices on the profile.

## Rebuild and verify

Run from the root with the release mesh_do example and LFS assets.
See the [builder controls](../systems/mesh-kernel.md#fit-the-roll-and-lobe-independently).

```sh
base=assets/built/dunlin-b7/head.json
src=assets/source/dunlin-b9
python tools/mesh/build-ears.py "$base" "$src/dunlin.json" --height 1.025 --lobe 1 --key bb09ac01ab220001 --out genos-debug/b9/dunlin
python tools/mesh/build-ears.py "$base" "$src/second.json" --projection 3.2 --key bb09ac01ab220002 --out genos-debug/b9/second
tools/mesh/test-build-ears.sh
tools/mesh/portrait-regression.sh assets/built/dunlin-b8/head.json assets/built/dunlin-b9/head.json assets/source/dunlin-b8/portrait.json --ears assets/source/dunlin-b8/ear.json
```

Both designs rebuild in one invocation each. The same smoke test now
checks three outputs, their fold limits and both lower tips. The B8 design
still reproduces byte for byte. The 92 facial measures were unchanged.
Local resting intersection tests passed on both designs at cage and one
subdivision. Dunlin also passed the whole-head rest check at both levels.

Play [B9.gmesh](../../assets/built/dunlin-b9/B9.gmesh) with B8's two
clips or open [B9.blend](../../assets/source/dunlin-b9/B9.blend) and run
the embedded eye and ear scripts. Both passed at cage and subdivision
over 49 frames each. The [native samples](../../assets/source/dunlin-b9/motion.csv)
use B8's local test region at 48 Hz. Neither clip had local intersections
in 97 samples. Peak ear travel under the closed-mouth jaw and cheek load
was 1.59 mm. Local edge lengths ranged from 91.4% to 111.5% of rest.
Gaze globe positions were identical to B8. Open-jaw speech and animation
of the second fit remain untested.
