# Native shading and a 1080p lighting budget

At 2420 × 1376 the output has 3,329,920 pixels. High already samples
diffuse irradiance on a grid of 605 × 344 cells in large landscapes.
The number of grid cells alone understates the work. A blade or thin edge
can have no matching sample. That pixel still needs a fresh gather.

## Count the work

For a large landscape using the ranked lamp path on High, let the
spacing at full HD be 16 pixels. Multiply it by the larger of the
width ratio to 1920, the height ratio to 1080 and one. Round up to
the next whole pixel. This gives 21 pixels at 2420 × 1376 and 32 at
3840 × 2160. The table still has its original capacity. Multiple
surfaces in a small patch of forest can need separate probes.

The cap controls probe density. It does not limit the number of
silhouette repairs or reduce the display resolution. Small scenes,
material previews and explicit custom settings keep their probe spacing.
The editor still evaluates material visibility, native depth, sun
occlusion, moving beams, metals and the final composition at the output
resolution.

Read `lighting.cone_stats` in a separate inspection run. The call waits
for the GPU. Record the following values.

| Field | Meaning |
|---|---|
| `probe_px` | Effective spacing passed to the probe shaders |
| `gather_cells` | Maximum initial gathers, including sky cells |
| `fill_pixels` | Extra pixels that need a fresh gather |
| `reuse_pixels` | Fill pixels with an exact sample already calculated this frame |
| `specular_pixels` | Pixels on the specular list |

Add `gather_cells` and `fill_pixels` for an upper bound on fresh
diffuse gathers. Do not add `reuse_pixels` again. Watch
`dropped_insert`, `dropped_compact` and `lamp_dropped` during camera
travel. A zero count rules out table overflow but cannot establish that
the presented picture is free of flicker.

## Normal response

For a fixed set of visible bins, let S be their summed luminance
weighted by each bin's incoming cosine and W the sum of the support
cosines. The irradiance is π S / W. The derivative with respect to the
normal is π (∇S − S ∇W / W) / W. Use the existing directional moment
of each bin to differentiate S. Subtracting the change of support
keeps uniform illumination flat. Blend the derivatives with the same
level weights as the light. Only the contribution from the probe
integral has a derivative.

The gather packs the relative slope into one signed normalized word
per cell. Resolve projects it onto each native shading normal, limits
the correction to 6% and uses the same plane and facing weights that
guard interpolation at silhouettes. A full landscape sample has zero
probe slope. Flat patches keep the uniform-light shortcut. Metal,
two-sided leaves, direct lamps, debug colours and exact edge fills
do not receive the correction. No previous image enters the calculation.

## Visibility

Probe insertion marks coarse depth intervals for the shifted 8 × 8
tiles that resolve already reads. A screen reflection skips a depth
read only when all surfaces in that tile are beyond the current step.
It still checks the actual hit, neighbouring normals and object identity.
Glass uses its own screen-depth path. For world queries, the current
bounds of static, moving and trim trees provide a conservative rejection
test ahead of the hardware query. Touching any relevant root preserves
the exact query. A broad tree covering the view can leave little to skip.

See [materials](../../renderer.md#distant-texture-detail) and
[foliage](../../foliage.md) for the normal atlas, detail filtering
and shared wind palette.

## Verification

Run in the engine checkout on a Vulkan display.

```sh
cargo test --locked -p genos-render --lib -- --test-threads=1
cargo test --locked -p genos-render --test gate_presented -- landscape_sun landscape_occlusion_map landscape_props_block a_near_lamp --test-threads=1
cargo test --locked -p genos-render --test cone_moving_shadow --test cone_specular --test cone_stability -- --test-threads=1
cargo test --locked -p genos-render --test nanite_presented nanite_foliage_assemblies
```

Use the release Veyra editor in the game checkout on both the standard
walk, flight and return and the 800 m forest drive from the fallen log.
Time 85 frames per motion window. Compare native screenshots at rest
and after each leg. Repeat the forest drive with probe readbacks for
the recorded `veyra_forward` test. Keep those frames out of FPS results.

## RTX 4070 observations

Two runs per build at 2420 × 1376 compared the five changes together
against `b4118b84`. At the forest start, 24 snapshots per build showed
a median of 111,015 finest probes before and about 99,267 after. Median
traced cones fell from 2,352,432 to 1,905,736, a 19% reduction. The
extra word per grid cell costs about 0.79 MiB here. It preserves local
normal response without waiting for a previous frame.

In a separate drive, none of 73 samples showed a dropped probe or
lamp. The largest grid plus edge repair count was 596,655. Even this
upper bound was below 29% of the 2,073,600 pixels in a 1080p image.
Further cuts to that count leave native material and direct lighting
costs in place. In the 12 stationary captures the fallen log check
found no black flashes in its 24,300 pixels.

A separate trial shared triangle setup between neighbouring pixels.
Forest surface time rose from 4.51 to 7.13 ms in that comparison,
which also changed atlas filtering. We removed the pairing and kept
the filtering. The two effects were not timed in isolation.

In a controlled native TAA capture, the flashlight and headlight
responded on the first rendered frame to movement, blockers, removal
and reactivation. The measured wall returned to black on switch-off
and destruction. The slowest of 60 draws including readback took
10.214 ms. These samples exclude physical display latency.

### Whole-frame result

The two runs used opposite build orders. Each build contributed
510 moving frames on the standard route and 850 moving frames in the
forest. FPS uses elapsed time. All other columns are median milliseconds
during motion. Active CPU covers preparation and editor work outside
draw, excluding submit, wait and present. All lighting includes weather
lighting, glass and reflections.

| Route | Still FPS | Motion FPS | GPU | Active CPU | Geometry | Cone passes | All lighting |
|---|---:|---:|---:|---:|---:|---:|---:|
| Standard before | 59.93 | 54.12 | 16.66 | 6.02 | 3.86 | 7.38 | 10.20 |
| Standard after | 56.56 | 52.61 | 16.91 | 5.79 | 4.03 | 7.56 | 10.39 |
| Forest before | 43.06 | 37.21 | 22.96 | 8.62 | 8.91 | 8.16 | 12.04 |
| Forest after | 41.68 | 37.33 | 22.71 | 8.57 | 8.94 | 8.00 | 11.83 |

Neither route met 100 FPS or 4–8 ms for all lighting. The second run
was faster on both builds. Between-run variation exceeded the difference
between builds. The worst moving frames took 50.53 and 73.01 ms with
the changes, so the controlled light test cannot establish a 33 ms
response bound under load.

Tracing and merging got cheaper. Reconstruction rose from 3.52 to
3.63 ms on the standard route and from 2.65 to 2.70 ms in the forest.
The median per-frame difference between all lighting and cone passes
was 2.75 and 3.68 ms respectively. In the forest, work outside lighting
already took 10.77 ms of GPU time. Reaching 100 FPS also requires
cheaper geometry and other frame work.
