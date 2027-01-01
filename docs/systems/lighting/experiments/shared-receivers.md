# Share visible surface work

A receiver is a surface that needs light. Camera visibility can exclude
receivers from screen shading. It cannot exclude a hidden wall from
a shadow ray, the back of a lamp from a mirror, or a floor outside the
view from the next bounce.

## Four changes

1. The ranked landscape path overwrites four current lamp IDs per
   finest probe. It no longer clears, copies or allocates 16 slots at
   every level. With 172,480 finest probes, the two histories use
   11,038,720 bytes for lamp targets and visibility, down from
   55,057,664. The shifted receiver masks cost 209,676 bytes at
   2420 × 1376. A hardware lamp ray in the trim fade band can also
   answer the wall test on a miss or a structural hit. A trim hit
   requires a second ray, even if the first ray could have found a wall.
2. Probe insertion marks depth and sidedness once per shifted tile.
   Resolve can skip empty tiles. On a four-pixel grid the hardware path
   shares overlapping gather reads across a 16 × 16 group. An isolated
   wall or strand between sample centres still requests the full filter.
3. The [material shader](../../../../crates/render/shaders/vis_shade.comp)
   reuses each pixel's projected triangle axes for both gradients.
   It only builds gradients used by the material. Near leaves, textured
   plants, terrain, rocks and normal maps keep the original sampling.
4. A probe that cannot reach any voxel directory skips field traversal.
   Compaction computes a padded bound from the current directories.
   Even when the march is empty, a nonterminal interval passes light from
   its parent. A terminal interval still samples the sky. It never needs
   parent weights. Offscreen world probes keep their existing update rate.

## Rejected geometry paths

Two workgroup caches shared 32 whole triangles or 21 triangles with one
lane per corner. Their respective median surface times during the forest
drive were 5.26 and 5.02 ms. The original took 4.78 ms. A third trial
used subgroup exchange and reached 4.72 ms. The portable material path
took 4.74 ms on its first run without requiring subgroup ballot and
shuffle support. These trials also varied the lighting changes. Compare
the material stage directly before attributing a frame difference to it.

## How to check

Run the following from the engine checkout on a Vulkan display.

```sh
cargo test --locked -p genos-render --lib both_cascade_histories
cargo test --locked -p genos-render --test gate_presented -- landscape_sun landscape_props_block a_near_lamp --test-threads=1
cargo test --locked -p genos-render --test cone_stability --test cone_moving_shadow --test cone_specular --test scope_picture -- --test-threads=1
```

The trim check keeps both nodes at the same transform and moves the
decorative vertices towards the lamp. Moving the node breaks the
name-and-transform pairing in the importer. The far receiver should
relight after hiding the solid. At 75 m the trim alone should dim it.
Restoring the solid must block all light even with trim in front.

Compare a native release flight with an 800 m forest drive. Record
whole frames, `GPU_MS lighting_total`, `CONE_MS`, `NANITE_MS` and
`RENDER_US`. Inspect moving blockers, offscreen bounce and the first
frame after lamp removal separately. A clean first image does not
establish a 33 ms upper bound in a larger scene.

## Native results

On 2 January 2027, compare `85efbc4a` with `718330e4` in the release
Veyra editor on an RTX 4070 at 2420 × 1376 with TAA and hardware
landscape queries. The two runs per build reversed the route order.
The standard path includes a walk, flight and return. The forest path
starts beside the fallen log and travels 800 m. Each motion window is
85 frames. FPS uses total time and stage costs use the median in ms.

| Moving | Frames per build | FPS | GPU | All lighting | Reconstruction | Geometry |
|---|---:|---:|---:|---:|---:|---:|
| Standard before | 510 | 45.75 | 19.73 | 12.57 | 4.38 | 4.57 |
| Standard after | 510 | 46.21 | 19.50 | 12.32 | 4.32 | 4.38 |
| Forest before | 850 | 31.04 | 27.70 | 14.72 | 3.32 | 10.39 |
| Forest after | 850 | 31.97 | 26.85 | 14.07 | 3.19 | 10.23 |

The standard route change falls within run variation. The two original
runs ranged from 45.03 to 46.48 FPS. Forest resolve fell from 2.19 to
2.01 ms. Forest surface shading rose from 4.78 to 4.83 ms. The portable
gradient path had little effect on that cost. The GPU still spent 12.37 ms
outside lighting in the forest, so the 10 ms frame budget also requires
a reduction in geometry cost.

These forest runs sampled `lighting.cone_stats` during motion to check
probe coverage. The query waits for the GPU. In one final run, all 39
editor syncs over 10 ms followed counter requests. Keep this coverage
check separate from the timing run. In the game checkout, pass the data
file as `AE_FORWARD_DATA` to `cargo test --locked --test veyra_forward
recorded -- --ignored --nocapture` to check the recorded probes and the
foreground log.

With moving counter reads omitted, a separate pair of 425-frame drives
ran at 32.70 and 32.77 FPS. Lighting took 14.48 and 14.21 ms respectively.
The 95th percentile editor sync fell from 27.58 ms in the instrumented
final runs to 1.13 ms. Overall frame spikes remained, including one
84.80 ms frame. These changes do not establish a 33 ms worst-case bound.

## Test outcomes

Three `lighting_toggles` dispatch checks and the `shader_defines` water
expansion limit failed on both revisions. Six paired corner images were
identical with zero, one and two bounces at frames 16 and 128. Preset
images at six frames varied while the field loaded. Wait for the fine
field and compare the same camera movement before assessing a change.
Across five such pairs the largest mean absolute channel difference was
0.026 on a 0–255 scale. These comparisons establish agreement between
builds. They cannot establish that every setting has the intended effect.

The separate 2420 × 1376 headlight and flashlight check captured 60
pictures. Both beams lit the target on the first picture and cleared
it on the first picture after removal. Draw and readback took at most
11.15 ms in this fixture.
