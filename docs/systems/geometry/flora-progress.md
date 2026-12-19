# Flora experiment history

**19 December 2026.** The dense soldier scene reached **82.4 FPS at 1× and 65.6 FPS at 8×** with Hi-Z in three paired trials.
The mountain passed 100 FPS in both views. The dense scene still exceeds the 10 ms budget for 100 FPS.
Use the [generation guide](../flora-generation.md) to run the current viewer.

## What changed at each step

Each link below leads to the original measurements, images or reproduction commands.
The records preserve their original build identifiers. The integration commits carry those identifiers in their cherry-pick trailers.
The planting, optic and controls changed across experiments. Compare each result with the control in its own record.

| Stage | Observation | Decision |
|---|---|---|
| [Ridge](../geometry.md#first-measurements-on-18-dec-2026) | A fixed camera route exposes the soldier, kit, rifle, terrain and vegetation to the same memory budget. | Separate admission failures from missing texture detail. Keep a narrow-field reference for the optic. |
| [Forest before optimization](experiments/forest-before/README.md) | At 64 MiB, stands disappeared and the soldier vanished on the route. A cold start at the soldier restored the body. | Preserve the whole route. A fresh CPU pack alone missed the problem. The 2 GiB comparison restored the forest. |
| [Shared meshes](experiments/forest-instanced/README.md) | At the ridge, plant draws fell from 582 to 50 and packed shapes from 1,274.9 to 54.1 MiB. Warm wall time barely changed. | Share 20 tree and 30 shrub variants. Instancing saves storage and submission work. It still draws the visible triangles. |
| [Detailed source plants](experiments/flora-source/README.md) | Six grass recipes joined the trees and shrubs. The 56 ridge draws submitted 1.68 billion triangles. | Keep the nursery for close inspection. Use source meshes as the visual reference. |
| [Screen-space levels](experiments/screen-lod/README.md) | The same ridge placements fell to 4.71 million triangles. The 8× glass raised the count to 9.05 million. | Select detail per site. Keep distant plants and check branch gaps as well as triangle counts. |
| [Mountain and cover](experiments/mountain-zoom/README.md) | The slopes needed more shrubs and grass. At 32×, the old lens magnified just 36 base pixels across its diameter. | Add clustered understory. Double zoom from 8× to 1024× and compare each crop with a native projection. |
| [Seeded families and native glass](experiments/native-scope/README.md) | All 224 original mesh streams matched with single forks. The native 8× soldier view cost 38.45 ms per frame before spatial culling. | Keep the exterior at 1×. Add shared forks, optional economy meshes and cubic wind. Check the cost on the dense sightline. |
| [Spatial hierarchy](experiments/spatial-culling/README.md) | Group bounds, lens masks and terrain tests raised the 8× soldier median from 25.6 to 39.8 FPS. | Share a spatial tree across levels. Keep any plant whose crown can clear a ridge. |
| [GPU and indirect draws](experiments/gpu-culling/README.md) | Against the paired CPU control, 1× rose from 33.5 to 59.8 FPS and 8× from 32.6 to 40.0 FPS. Images matched. | Move visibility and draw counts to compute. Keep CPU level selection and fallback. Test ridge crowns in eight directions. |
| [Current-frame Hi-Z](experiments/hi-z/README.md) | Depth eliminated 114,334 placements at the 1× soldier pose. The magnified mountain slowed down in short runs. | Keep Hi-Z optional. Verify texture readiness before counting soldier pixels. |

## Where the tradeoffs show up

**Variation costs memory.** Across four levels, 100 woody shapes used 2,019,614 stored triangles with shared forks.
Separate versions needed 3,237,672. That saves 37.6% against two complete versions.
A single set of 50 shapes still costs less. Paired forks also raised the number of draws in the [32× mountain comparison](experiments/native-scope/branches.png).

**Area can hide new holes.** The [economy comparison](experiments/native-scope/plants.png) reduced the 56 finest meshes from 1,562,148 triangles to 232,332.
Average woody silhouette area grew by 0.5%, but only 92.1% of the original covered pixels stayed covered.
A gap beside a branch can expose a soldier even when another branch grows wider.
Grass keeps the full finest level. The [cover images](experiments/native-scope/cover.png) show why position matters.

**Zoom needs samples.** In the [early sweep](experiments/mountain-zoom/sweep.png), increasing geometric detail left a soft image.
The [native sweep](experiments/native-scope/sweep.png) reveals finer branches and eventually the source triangles.
The 1024× view is a stress test. It does not establish gameplay quality at extreme magnification.

## Latest paired measurements

The [Hi-Z trials](experiments/hi-z/README.md#paired-trials) used a GeForce RTX 4070, 2560 × 1440, a release build and headless Weston GL.
The scene used full botanical density, fixed fallback lighting, still plants and native glass.
Each short pair used 24 warmup frames and a 60-frame pan. The longer pair used 48 and 240.
FPS equals 1,000 divided by median wall time in milliseconds. GPU time overlaps wall time.

| Camera | GPU → Hi-Z, three short pairs (FPS) | GPU → Hi-Z, one longer pair (FPS) | Hi-Z short median / p95 (ms) |
|---|---:|---:|---:|
| Soldier 1× | 65.3 → 82.4 | 76.4 → 91.2 | 12.14 / 17.75 |
| Soldier 8× | 61.9 → 65.6 | 65.9 → 72.1 | 15.24 / 16.56 |
| Mountain 1× | 127.7 → 131.0 | 137.0 → 136.9 | 7.63 / 8.76 |
| Mountain 8× | 118.6 → 107.3 | 131.0 → 129.5 | 9.32 / 10.66 |

The four camera captures matched byte for byte between GPU and Hi-Z at equal frame counts.
The [raw measurements](experiments/hi-z/measurements.json) include the image hashes.
The spread between runs rules out a reliable 100 FPS claim for the soldier.
These tests exclude world streaming, animated soldiers and production lighting.

## How much cover remains

The [cover test](../geometry.md#mountain-zoom-and-soldier-cover) adds two shrubs and 80 clumps in the trail.
Each case hides and restores the soldier. A pixel counts if any RGB channel changes by at least 12 out of 255.
A larger count means more of the image changed. This is one sightline and pose. It cannot predict player detection rates.

| Native zoom | Open trail | Selected cover | Full source cover | Selected minus source |
|---|---:|---:|---:|---:|
| 8× | 2,949 | 1,617 | 1,622 | −5 |
| 16× | 12,066 | 6,584 | 6,580 | +4 |
| 32× | 49,692 | 26,522 | 26,519 | +3 |
| 64× | 196,119 | 106,690 | 106,692 | −2 |

At 64× the initial captures showed colour mip 3 and normal mip 5 while both requested mip 0.
Equipment shading changed between repeats. A fixed short warmup gave misleading comparisons.
The viewer now waits 320 frames by default and checks the displayed levels against demand.
The [settled test](experiments/hi-z/README.md#image-and-soldier-checks) produced identical images and reports across both culling modes.
The selected cover counts give no reason to increase detail for this pose. Check the masks on new poses before changing thresholds.

## Next work toward 100 FPS

1. **Measure the remaining wall time.** Compare CPU selection, submission, GPU timestamps and waits at 1× and 8×.
   Keep the same placement counts and separate output directories. Report median and p95 across alternating pairs.
2. **Target the lens.** Hi-Z removed 56% of main-view triangles in the scoped shot and only 0.53% inside the glass.
   A branch grouping prototype cut the lens to 3.33 million triangles but changed the image. We discarded it.
   Test smaller conservative bounds on visible trees before attempting a general cluster renderer.
3. **Test GPU detail selection against the CPU.** Preserve the same per-site errors, transition history, fork choice and lens weighting.
   Keep CPU fallback and compare both views at cuts, during wind and after a fast turn.
4. **Keep the proof repeatable.** Use the [paired commands](experiments/hi-z/README.md#reproduce) and the checks below.
   Reject a culling change if it exposes extra soldier pixels, hides a visible crown or delays a newly revealed plant.
   Save new measurements alongside the archived runs. Keep the original baseline intact.

```sh
cargo test -p genos-foliage procedural
cargo test -p genos-geometry-view
cargo test -p genos-render --test gate_presented -- \
  shared_branches native_glass gpu_culling_keeps hiz_keeps --test-threads=1
```

The presented-frame checks need Wayland and Vulkan. They exercise [shared branches](../../../crates/render/tests/gate_presented/vegetation.rs),
[visible crowns](../../../crates/render/tests/gate_presented/plant_skyline.rs) and [a gap in an occluder](../../../crates/render/tests/gate_presented/plant_hiz.rs).
The [scope tests](../../../crates/render/tests/scope_picture.rs) cover the existing game lens.
