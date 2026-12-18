# Geometry benchmark

## Goal

Measure what the current renderer draws as an author adds vegetation to the same sightline.
[Phase 0](virtual-geometry.md#0-establish-the-reference-and-cost) starts with one static encounter and a repeatable pan.
The player looks across a valley at a soldier between two trees.
Compare the outline at 150 m, through a 4× optic, in a native 4× view and on approach.

## Game use

Run from the repository root with the soldier and M4 Git LFS assets present.
The benchmark uses the existing renderer, scene loader, foliage and native mesh path.
It needs a compositor and a Vulkan device. Recording also needs Vulkan timestamps.

```sh
cargo run --release -p genos-geometry-view -- --play --mode reference
cargo build --release -p genos-geometry-view
for mode in baseline geometry reference; do
    target/release/genos-geometry-view --mode "$mode" --height 1440 --frames 60
done
```

| Argument | Effect |
|---|---|
| `--mode baseline` | Keep the engine's shape budget and texture streaming defaults. This is the default. |
| `--mode geometry` | Raise only the shape budget to 512 MiB. Compare with baseline to find missing geometry. |
| `--mode reference` | Use 512 MiB, zero texture dwell and a mip bias of −12. Check the reported mip before treating the image as full detail. |
| `--density N` | Keep 0 to 100 percent of optional trees and grass patches. Default 100. Two trees always frame the soldier. |
| `--view NAME` | Record one checkpoint or start review there. The default records all checkpoints in file order. |
| `--height N` | Request a 16:9 window at 360 to 2160 pixels high. Default 720. Check the actual dimensions in the report. |
| `--frames N` | Time 1 to 10,000 frames per checkpoint. Default 60. In interactive review an explicit count saves `review.png` and exits. |
| `--play` | Start interactive review. V advances, R returns to the initial checkpoint and Loop advances every 3 seconds. Select density and press Apply. Keys 1 and 2 select 0% and 100%. H hides the panel. Escape exits. |
| `--out DIR` | Replace the default `./genos-debug` root. Each mode writes under `DIR/geometry/MODE/`. |
| `-h`, `--help` | Print usage without loading assets or opening a window. |

Each run replaces matching `VIEW-DENSITY.png` and `all-DENSITY.json` files.
A single view writes `VIEW-DENSITY.json` and replaces the same PNG as a complete run.
Use a different output root per repetition. A cold single view has different texture history from the full sequence.

## Intent

| Checkpoint | Inspect |
|---|---|
| ridge | Count the tree groups beside the path and check gaps against the mountains. |
| scope | Inspect the same target through the production lens. The base projection remains at 1×. |
| detail | Compare the center of the lens with this separate narrow-field render at 4×. The reference has no glass or reticle. |
| clearing | Check the outline at 24 m and the grass at the edges of the trail. |
| soldier | Check the feet, uniform and weapon silhouette at 3 m. |
| kit | Inspect the webbing, cloth and pouches. |
| rifle | Inspect the receiver, optic and grip. |

Run the same route at densities 0, 25, 50, 75 and 100.
Within each mode, density selects a stable prefix of each population.
The full scene contains 58 trees and 12 grass patches. Grass root counts come from the live generator.
Keep the camera, sun and pose fixed across modes.
Compare like resolutions. A frame that omits content cannot establish the speed of the complete scene.

## Code

The [shared scene](../../debug/scenes/geometry/ridge.scene) supplies checkpoints and the existing foliage script supplies sunlight.
The [viewer](../../debug/geometry/src/main.rs) replaces the script's test solids with [terrain and plants](../../debug/geometry/src/ridge.rs)
and the [dressed soldier](../../debug/geometry/src/subject.rs). The soldier carries the default M4.
The [interactive panel](../../debug/geometry/src/play.rs) can rebuild vegetation while the subject and terrain stay resident.

The [replay](../../debug/geometry/src/bench.rs) records first-draw wall time separately.
It warms 5 more frames, or 64 for the lens. Each 60 timed frames pan through one sine cycle of amplitude 0.015 radians.
The camera then returns to center. The lens gets another 64 still frames before capture.
Wall time includes window pumping, drawing, presentation calls and polling. GPU time comes from Vulkan queries.
Readback, PNG encoding, final query drain and the CPU admission check are outside both distributions.
The report uses nearest-rank percentiles.

- `fresh_cpu_pack` runs the production packer again with empty memory and the base camera projection.
  It reports accepted draws, subject draws, bytes and the IDs of in-view objects absent from that pack.
  This diagnostic can differ from the live draw after reuse, near-plane adjustment and jitter. Verify the missing shapes in the images.
- `streamed_atlases` gives requested, resident and displayed mip levels at capture. Level 0 is finest.
- `shape_upload_bytes` includes first draw, warmup and capture. `device_bytes` samples renderer allocations at capture.
- Compare `scope` and `detail` at native size. A legacy byte display bypassed the lens during development.
  The viewer now uses fixed AgX exposure. Check that the lens and reticle appear only in the scope shot.

## First measurements on 18 Dec 2026

The renderer was at `d63b94d7`. The benchmark used release builds, an RTX 4070, driver 620.85.02 and private headless Weston with the GL renderer.
Each of 3 repetitions ran baseline, geometry and reference in fresh processes at 2560 × 1440.
Each process captured all 7 views at 100% density with 60 timed frames per view.
These ranges cover the ridge checkpoint only.

| Mode | Fresh CPU draws | In-view objects absent | Median GPU time | p95 wall time |
|---|---:|---:|---:|---:|
| baseline | 24 | 70 | 3.43–3.95 ms | 5.28–5.40 ms |
| geometry | 94 | 0 | 4.48–4.58 ms | 6.02–6.32 ms |
| reference | 94 | 0 | 4.37–4.47 ms | 5.85–6.51 ms |

At 64 MiB the fresh pack accounted for 66,911,616 bytes. The wider budget admitted 246,099,264 bytes.
The 512 MiB limit is a diagnostic ceiling. It does not allocate that amount up front.
The ridge images show the missing foreground grass and tree groups along the trail.
The geometry and reference runs had no missing draws in the fresh check across all 7 views.
Both streamed atlases displayed level 0 in every reference capture.
The reference lens softened the soldier and foliage edges relative to the narrow view.
The narrow view also showed aliasing. Neither image establishes the correct shape of a subpixel feature.

A separate density sweep used `--mode geometry --height 1440 --view ridge --frames 60`.
The 100% row uses the first checkpoint of the third complete run.
Each row is a single observation. The sweep changes trees and grass together.

| Density | Trees | Grass roots | Packed draws | Median GPU time |
|---|---:|---:|---:|---:|
| 0% | 2 | 0 | 17 | 3.33 ms |
| 25% | 16 | 14,212 | 36 | 3.76 ms |
| 50% | 30 | 27,409 | 55 | 3.90 ms |
| 75% | 44 | 44,854 | 74 | 4.25 ms |
| 100% | 58 | 64,236 | 94 | 4.48 ms |

Keep the complete geometry capture as the comparison for subsequent optimization.
The first test for a cheaper representation is whether it preserves the missing tree groups and grass within the smaller budget.

## Limits

This is a diagnostic workload with fallback lighting, hemisphere ambient and fixed exposure.
The soldier holds the default rest pose. Wind and animation stay frozen. Trees use their original full meshes.
The terrain is a procedural patch with a 6 km horizon. The soldier stands 150 m away.
The route cuts between views and pans at each stop. It does not test continuous world streaming.
The reference uses the same source art, material loader and renderer. It cannot certify art quality or a High preset FPS target.
Review actual images for absent textures, ground contact, dark terrain patches and aliasing.

## Decisions

[ADR 0050](../adr/0050-gpu-driven-rendering.md) defines the rendering tiers.
[ADR 0052](../adr/0052-scopes-are-a-screen-space-lens.md) describes the one-frame lens.
The narrow-field control uses a separate checkpoint and never supplies the in-game lens.

## Networking

- Replicated state — None for benchmark settings or camera checkpoints.
- Authority — The local viewer owns replay and captures.
- Prediction / rollback — None.
- Determinism — Placement seeds, poses and pan steps are fixed. Timings and texture readiness vary by device.
- Headless server — No viewer, render data or GPU work. Automated capture uses a client with a private compositor.
