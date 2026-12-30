# B21 · LeRoy Pinkett from two views

[Photographs and matched renders](../../assets/source/dunlin-b21/study.jpg) ·
[Contours](../../assets/source/dunlin-b21/traces.jpg) ·
[Blender studio](../../assets/source/dunlin-b21/studio.jpg) ·
[Surface inspection](../../assets/source/dunlin-b21/surface.jpg) ·
[Genos views](../../assets/source/dunlin-b21/views.jpg) ·
[Material comparison](../../assets/source/dunlin-b21/seams.jpg)

The side view shows the largest gain. The nose projects farther and the
lips meet more naturally. From the front the smaller eye openings and
darker sclera reduce the stare. The sitter's expression and asymmetry
are still missing. The photographs are monochrome, so colour is inferred.

## What the second photograph changed

We froze [FrontStudy](pinkett.md) before fitting the side trace. B21
uses that trace, so only the first column tests a previously unseen view.
Measurements assume 63 mm pupil separation. We used 7 mm local vertical
registration around the nose and scored against the original rows.

| Measurement | Front only | B21 |
|---|---:|---:|
| Mean absolute profile error, 131 rows, mm | 6.13 | 1.69 |
| Nose, −40 to −1 mm above eyes, mean absolute error, mm | 12.35 | 3.43 |
| Mouth, −75 to −41 mm, mean absolute error, mm | 4.27 | 1.08 |
| Three frontal half-widths, mean absolute error, mm | 1.84 | 1.85 |
| Visible area per globe from front, mm² | 168.91 | 132.76 |

The width measurements are effectively unchanged. Eye area measures
exposure, with no ground truth for ideal area. The first fit made the
profile worse at 7.01 mm. One anchor pulled the bridge into a ridge.
Across five builds we switched to a median bridge offset, softened the
depth corrections and tuned local registration and lip contact. Later
errors fell through 3.91 and 3.23 to 1.69 mm.

## Genos close-up

A uniform albedo still showed the streaks. The colour channel alone
looked clean. Varying roughness changed the brightness on upturned
surfaces. Genos only found the map when named for the colour texture.
The last two captures hold geometry and base colour fixed.

| Bright pixels at 30 cm | Lower lid | Bridge | Lip | Total |
|---|---:|---:|---:|---:|
| FrontStudy | 133 | 123 | 306 | 562 |
| B21 without roughness sibling | 114 | 0 | 184 | 298 |
| B21 with sibling | 0 | 0 | 0 | 0 |

The missing-map control failed the [regression check](../systems/mesh-kernel.md#two-view-portrait-fitting)
and the saved asset passed. This establishes a fix for these highlights
in the tested lighting. It does not establish shader parity or rule out
other seams. The dark lip contact remains visible.

## Review and next pass

- High priority · Check the nasal root and cheek-to-wing transition
  against a new three-quarter reference. The nostril openings still
  look rectangular. A single side contour cannot constrain their width.
- Medium · Break the symmetry of the lid corners and soften the angular
  lip ends. Test blinks and speech before rig approval. This was static.
- Medium · The primary groom looks thin from behind in Genos. Check
  rear coverage before changing the hair colour.

## Session retro

- Front-only advice protected the baseline. The new skill separates
  that test from a deliberate fit and requires checking both views.
- Five exploratory builds led to one recipe replay. All four maps
  matched byte for byte. The builder now fits lids and profile together.
- Clean UVs missed specular streaks. Three manual region checks now
  take one command after capture. The omitted map still fails it.
- The saved mesh has 32,320 closed head and eye quads with no detected
  nonadjacent intersections and 15,204 open three-quad hair ribbons.
  UV stretch p95 was 1.525 with no mirrored or degenerate UV faces.
- Both generated portraits and the default, B20 and fresh regressions
  passed. B21 inventory was clean. The full checkout reported 531
  duplicate keys, 45 bone mismatches and four missing references elsewhere.
