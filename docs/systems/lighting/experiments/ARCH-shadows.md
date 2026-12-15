# Point lamp shadows on the Sponza arch

15 December 2026. The reference is `4ceaf099`, with the [normal map correction](../../renderer.md#normal-maps-on-close-and-mirrored-surfaces) already applied.

![Original and revised shadows at the starting position, then the same pair 44 cm closer](img/arch-shadows.png)

The pale strip under the grooves had a row of dark dots. The short mesh ray started 2 cm along the normal from the material. A sharp groove in that texture could move the ray into the ledge or change how far the ray skipped through the mesh field. Separating the lamp map and the short ray into different colour channels put the dots in the short ray and the triangular patches in the map.

The G-buffer now keeps the interpolated mesh normal before the texture tilts it. It uses the 14 spare bits of material word 4, seven per octahedral coordinate. Unmapped pixels keep zero in those bits and use their existing normal. The pixel record stays at six words. On a depth tie the material still comes from the minimum packed word. The new bits can change which overlapping material wins.

Resolve and fill use the mesh normal to start the ray and estimate clearance through the mesh field. The normal map still controls shading and which side of a two-sided surface receives the lamp. The lamp map debug view uses the same lifted position. No extra ray is cast.

## Repeat the check

Use the [arch replay](../../renderer.md#normal-maps-on-close-and-mirrored-surfaces) at 2526 × 1376 on High. Keep yaw and pitch fixed. The two additional positions are `[-3.80812, 3.96417, 0.59532]` and `[-4.30419, 3.92499, 1.08764]`. Check the full picture first. For the counts, fix EV100 at 0 and turn off bloom and reflections. Set `cone_cascades.view=direct`, `cone_cascades.sun=0` and `cone_cascades.specular=0`. Save a full PNG without the UI after 36 frames at each pose.

```sh
python3 scripts/lighting/edge_metrics.py --self-test
python3 scripts/lighting/edge_metrics.py arch shots/lamp-000.png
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

## Remaining limits

The lamp map still draws triangular marks at the lip and bright gaps under the banner. Some gaps grow with the revised clearance. A fixed clearance made the arch darker. Fading the fitted plane's depth threshold left visible triangles. Check these edges in the full image, since the count only measures narrow dark breaks.
