# What flashes when a lamp crosses the Sponza curtain

14 December 2026 · RTX 4070 · Vulkan · 1920 × 1080 High

**The strongest flash is a dip in bounced light as the test lamp crosses the drape.** With [three mesh rays](MESH-shadows.md), 72,841 of 73,371 large reversals in the bounce view happened on steps 27 and 71. Direct light changes sides as expected. The bounce briefly darkens and recovers, covering a much wider patch. This result concerns the point lamp sweep. The slow moving sun and [Room wall leakage](RANGE-world-layer.md) remain separate cases.

![Steps 25 through 28 from left to right. Direct light, bounced light and combined lighting from top to bottom. The dip is strongest in the third column.](img/cloth-crossing.png)

## Two unsuccessful changes

| Trial | Direct reversals | Bounce reversals | Combined reversals |
|---|---:|---:|---:|
| Three rays | 18,310 | 73,371 | 79,275 |
| [Refresh every world layer face](CLOTH-fresh.patch) | 18,310 | 73,370 | 79,274 |
| [Reduce the influence of a nearby lamp on a probe](CLOTH-spreadtest.patch) | 18,310 | 76,852 | 78,683 |

A moving lamp already changes `cone_light_key` and requests full world layer refreshes through `light_flush` in `cone_gpu.rs`. Forcing full refresh continuously made almost no difference. Scaling lamp irradiance by squared distance divided by squared distance plus squared half-cell width made the bounce count worse. Neither change belongs in the renderer.

The lamp path runs along x at y = 6, z = −0.4. It intersects two faces in Sponza mesh 4 near x = −0.464 and −0.444 m. A 10 m crossing over 24 frames moves about 42 cm per frame. The light changes sides in one step. [The scene file](../../../../debug/scenes/sponza.scene) already warns that lamps close to these folds are unstable. Keeping the lamp on the near side between x = −6 and −1.4 gave 727 combined reversals. This shorter path also changes speed and light levels. It localizes the problem without measuring a renderer improvement.

For the next comparison keep the crossing as a stress case. Include a second pass at the same speed with clearance from the fabric, and a sun-only pass. Inspect probe seating, which side receives lamp irradiance and where the two faces share a voxel. A lower whole-frame error can hide a one-frame flash in this crop.

## Replay

Recreate `thin3` from [MESH](MESH-shadows.md#reproduction). Apply each patch independently to that variant. Recompile world and light for the full refresh trial, or lamp for the irradiance trial. The archived patches reproduced the tested binaries with `glslc` and passed `spirv-val`.

At the atrium checkpoint with fixed EV100 −1 and bloom, reflections and fog off, let the field settle. Place lamp 1 at A = (−6, 6, −0.4) for 95 frames. Set B = (4, 6, −0.4) and M to their midpoint. Run A, A, M, B, B, B, M, A, A over 96 frames without looping. Repeat each pass for the full, direct and bounce views, recording 102 presented frames per pass. Align by the lamp's path step. Use steps 7–101 and crop 420 × 412 at (786, 48). For the clearance run use B = (−1.4, 6, −0.4) and the full view only.

[Per-step counts](CLOTH-steps.csv) use 8-bit luma. Count a reversal at the middle of three frames when consecutive steps have opposite signs and both magnitudes reach the threshold. The table uses 24. The file also includes the threshold of eight and the mean luma of each middle frame. Counts include real light changes and can count a pixel more than once.
