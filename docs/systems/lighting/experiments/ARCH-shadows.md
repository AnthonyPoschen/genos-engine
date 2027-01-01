# Point lamp shadows on the Sponza arch

15 December 2026. These changes build on the [normal map correction](../../renderer.md#normal-maps-on-close-and-mirrored-surfaces) in `4ceaf099`.

## Start shadow rays from the mesh normal

![Original and revised shadows at the starting position, then the same pair 44 cm closer](img/arch-shadows.png)

The pale strip under the grooves had a row of dark dots. The short mesh ray started 2 cm along the normal from the material. A sharp groove in that texture could move the ray into the ledge or change how far the ray skipped through the mesh field. Separating the lamp map and the short ray into different colour channels put the dots in the short ray and the triangular patches in the map.

The G-buffer now keeps the interpolated mesh normal before the texture tilts it. It uses the 14 spare bits of material word 4, seven per octahedral coordinate. Unmapped pixels keep zero in those bits and use their existing normal. The pixel record stays at six words. On a depth tie the material still comes from the minimum packed word. The new bits can change which overlapping material wins.

Resolve and fill use the mesh normal to start the ray and estimate clearance through the mesh field. The normal map still controls shading and which side of a two-sided surface receives the lamp. The lamp map debug view uses the same lifted position. No extra ray is cast.

## Repeat the check

Use the [arch replay](../../renderer.md#normal-maps-on-close-and-mirrored-surfaces) at 2526 × 1376 on High. Keep yaw and pitch fixed. The two additional positions are `[-3.80812, 3.96417, 0.59532]` and `[-4.30419, 3.92499, 1.08764]`. Check the full picture first. For the counts, fix EV100 at 0 and turn off bloom and reflections. Set `cone_cascades.view=direct`, `cone_cascades.sun=0` and `cone_cascades.specular=0`. Save a full PNG without the UI after 36 frames at each pose.

```sh
cargo run -q -p genos-lighting-tools --bin edge_metrics -- --self-test
cargo run -q -p genos-lighting-tools --bin edge_metrics -- arch shots/lamp-000.png
```

The probe counts a dark red channel below 40 with bright neighbours above and below, both over 155. The fixed screen regions include different stones as the camera advances. Compare builds at the same pose. A genuine one-pixel groove can also count.

| Forward | Trim before | Trim after | Wider arch before | Wider arch after |
|---|---:|---:|---:|---:|
| 0 cm | 40 | 1 | 159 | 104 |
| 44 cm | 58 | 2 | 178 | 88 |
| 120 cm | 14 | 3 | 213 | 55 |
| 190 cm | 10 | 2 | 42 | 16 |

The starting normal views matched pixel for pixel. The [moving lamp replay](STEADY-lighting.md#repeat-the-picture-checks) had zero reversals of 24 codes or more on either pillar in both builds. The right ledge read 49, 48, 48, 47, 47 in both.

Three release runs per build on an RTX 4070, with two 120-frame windows per action, averaged 79.0 to 78.2 FPS parked and 68.9 to 69.8 FPS moving. The camera travelled forward 1.3 m and back. Run ranges overlapped.

## Close bright gaps under the lip

![Before and after the second change at the starting position, then 1.9 m closer](img/arch-edges.png)

The first change in `6db573cb` left triangular marks on the lip. Some bright gaps under the banner grew. Counting single dark rows missed these wider patches. A trace of the same stone under the overhead lamp showed a continuous shadow across most of the bright strip.

Three changes help the edge follow the stone without another ray.

- On a one-sided face, fade the point lamp when a groove tilts toward it enough to get more than twice the direct light of the underlying surface. The contribution reaches zero when the surface faces away. The normal texture stays at the same resolution.
- Where a lamp map cell holds two surfaces and a fitted edge, blend into that edge over at most one mesh field skin. Stop within half the gap so the blend cannot brighten the far surface.
- A short ray that hits a thin mesh just past its starting distance can hit the receiver itself. Bring in its shadow over the first step of the mesh it hit. A longer fade made the pillar pulse as the lamp moved. Solid hits retain the previous response.

## Compare the arch with a traced reference

Repeat the direct view above with the scene paused. Disable lights 0, 2 and 3 with `lighting.light`. Check that lamp 1 at `[-6, 6, -0.4]` is on. Save each live frame after 90 frames at the pose. Use `capture.reference` at the same pose with explicit width 2526, height 1376, `bounces=0`, `spp=1`, `max_spp=1`, `seconds=90` and `cache=off`. Check that the reply reports `shapes+gltf` and full coverage.

```sh
cargo run -q -p genos-lighting-tools --bin edge_metrics -- arch-compare start shots/one-000.png shots/point-000-reference.png
cargo run -q -p genos-lighting-tools --bin edge_metrics -- arch-compare near shots/one-190.png shots/point-190-reference.png
```

The CPU trace uses the mesh normal and a different display transform. Compare only strong disagreements in the red channel. A dark pixel is below 50 live and above 150 in the trace. A bright pixel is at least 120 live and below 15 in the trace. Each pose has its own crop. Check the full view too.

| Forward | Crop pixels | Dark before | Dark after | Bright before | Bright after | Fewer disagreements |
|---|---:|---:|---:|---:|---:|---:|
| 0 cm | 132,704 | 1,504 | 1,257 | 8,719 | 5,448 | 34% |
| 190 cm | 233,020 | 4,052 | 1,173 | 37,306 | 5,560 | 84% |

These captures compare `6db573cb` with the second change. Both used fixed frame counts. The renderer still reported `picture_settled=false`. With all three point lamps the narrow trim had zero one-row breaks at each of the four poses, down from 1, 2, 3 and 2. On the moving lamp replay the right ledge read 50, 48, 48, 47, 47. Neither pillar had a reversal of 24 codes or more in either build.

The close view still shows a dark wedge under the centre and small marks near the banner. The count does not distinguish those marks from differences in normal mapping or exposure.

## Frame time for the second change

Three release runs per build used the RTX 4070 on High at 2526 × 1376. Each run recorded two 120-frame windows per action with `capture.timing` before any video readback. The moving camera travelled forward 1.3 m and back over 128 frames. The second pair ran in reverse build order.

| Camera | Mean ms before | Mean ms after | FPS before, mean and range | FPS after, mean and range |
|---|---:|---:|---:|---:|
| Parked | 12.63 | 11.84 | 79.2 (71.9–86.6) | 84.4 (83.3–85.9) |
| Moving | 13.76 | 13.15 | 72.7 (63.8–79.6) | 76.0 (69.0–81.6) |

The ranges overlap. The reversed pair was slightly slower in motion with the change. These runs show no consistent frame time penalty or speedup.

## Light leaking through the green banner

![Stone beneath the banner before and after the contact change at the start and 1.9 m closer](img/banner-contact.png)

In `a4dad6b5` the overhead lamp lit a row of triangles under the fabric. The trace showed a continuous shadow. The pattern followed the lamp map cells. Changing the depth tolerance left most of the leaks and darkened exposed stone.

At pixel (1370, 622) in the close view the ray crossed the fabric 5.8 and 8.7 cm from the lifted stone. Its first mesh field sample was about 7.4 cm out, between those crossings. To avoid shadowing its own surface the ray skipped another 9 cm. That left no contact shadow to cover the bright gaps.

The point lamp now uses the distance at that first sample before stepping past a thin surface. Within the inner third of the skin the sample blocks the lamp. The middle third gives a smooth transition. The outer third leaves grazing stone lit. This keeps the existing ray and sample count. A later hit can still cast its shadow. Other rays ignore the contact result.

Use the [same reference and direct captures](#compare-the-arch-with-a-traced-reference). The `--banner` option moves the crop to the stone under the fabric. Compare both counts. Blocking every first sample closed most of the gaps but raised the close crop's dark count from 37 to 3,253.

```sh
cargo run -q -p genos-lighting-tools --bin edge_metrics -- arch-compare start shots/one-000.png shots/point-000-reference.png --banner
cargo run -q -p genos-lighting-tools --bin edge_metrics -- arch-compare near shots/one-190.png shots/point-190-reference.png --banner
```

| Forward | Crop pixels | Bright before | Bright after | Dark before | Dark after |
|---|---:|---:|---:|---:|---:|
| 0 cm | 35,465 | 2,492 | 1,427 | 861 | 880 |
| 190 cm | 65,340 | 9,007 | 541 | 37 | 200 |

The close crop has 94% fewer bright leaks and 163 more dark pixels by this measure. The main row of triangles is gone. A notch remains on the left and the wider view still shows some light beneath the lower fold. The first sample measures distance to the nearest surface. It cannot tell which mesh triangle the ray started on. Extending the shadow through more of the skin darkened the exposed lip.

The fixed frame captures still reported `picture_settled=false`. The narrow trim had zero one-row breaks at all four distances. Both builds gave the same five ledge readings in the [moving lamp replay](STEADY-lighting.md#repeat-the-picture-checks). Neither pillar had a reversal of 24 codes or more.

Two release runs per build repeated the [camera timing](#frame-time-for-the-second-change) with the second pair reversed. Moving averaged 13.21 to 12.79 ms (75.7 to 78.2 FPS), with windows spanning 71.6–80.3 and 74.9–80.9 FPS. Parked averaged 12.26 to 11.70 ms (81.6 to 85.5 FPS). The ranges overlap for both actions.
