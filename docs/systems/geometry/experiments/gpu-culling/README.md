# GPU culling and indirect plant draws

The mountain crossed 100 FPS at 1× and came within 0.15 ms of the 10 ms
frame budget at 8× in three paired trials. Both mountain views passed 100
in a longer follow-up. The dense soldier views still missed that target.
Every GPU capture matched the corresponding CPU image byte for byte.

[Timings, draw counts and hashes](measurements.json) ·
[CPU hierarchy experiment](../spatial-culling/README.md) ·
[Viewer controls](../../../geometry.md#plant-visibility)

## Three paired trials

18 December 2026 · GeForce RTX 4070 · 2560 × 1440 · release · headless
Weston with GL · fixed fallback lighting · 100% botanical density

| Camera | CPU → GPU culling, FPS | Gain | Median wall ms | Median GPU ms | p95 wall ms |
|---|---:|---:|---:|---:|---:|
| Soldier 1× | 33.5 → 59.8 | 78% | 29.83 → 16.72 | 16.65 → 12.80 | 39.61 → 18.77 |
| Soldier 8× | 32.6 → 40.0 | 23% | 30.70 → 25.01 | 18.38 → 13.85 | 34.97 → 37.24 |
| Mountain 1× | 60.6 → 108.4 | 79% | 16.50 → 9.22 | 8.45 → 6.61 | 18.81 → 11.02 |
| Mountain 8× | 63.5 → 98.5 | 55% | 15.74 → 10.15 | 8.48 → 6.69 | 19.45 → 11.88 |

The CPU control was the release binary from `7912b7f6`. The GPU build also
includes directional terrain tests and specialized plant shaders. The
reported gains cover the whole change. For each camera the CPU ran first
in pairs one and three. The GPU ran first in pair two. Each trial warmed up
for 24 frames and timed one 60-frame yaw sweep. Each column reports the
median of three trial statistics. FPS is 1,000 divided by median wall ms.
Wall time includes view selection, rendering, event handling and waits.
GPU timestamps overlap wall time. Frame readback happens after timing.

## Longer follow-up

One more pair per camera ran GPU first with 48 warmup frames and four
sweeps (240 frames). Both builds were faster. Keep these results separate
from the three pairs above.

| Camera | CPU → GPU culling, FPS | Wall ms | GPU ms | p95 wall ms |
|---|---:|---:|---:|---:|
| Soldier 1× | 40.0 → 73.2 | 25.01 → 13.65 | 14.49 → 10.37 | 26.32 → 15.05 |
| Soldier 8× | 37.3 → 59.7 | 26.82 → 16.75 | 16.86 → 12.73 | 29.46 → 18.24 |
| Mountain 1× | 76.8 → 127.6 | 13.03 → 7.84 | 7.36 → 5.77 | 13.79 → 8.40 |
| Mountain 8× | 75.7 → 120.8 | 13.22 → 8.28 | 7.54 → 5.81 | 14.37 → 9.04 |

The current binary with `--culling hierarchy` reached 38.6 FPS in the
soldier scope and 77.3 in the mountain scope over 240 frames. Both captures
matched the prior binary and the GPU path at the same replay length.

The soldier scope had the widest variation. Its short-run median improved
but p95 worsened by 2.27 ms. GPU-path CPU selection alone varied from
4.08 ms across the three short runs to 1.17 ms in the longer run. The
measurements do not establish the cause. Even the longer soldier runs
exceed 10 ms of GPU work alone.

## Where the work went

| Camera | Main plant triangles before → after | Lens plant triangles before → after |
|---|---:|---:|
| Soldier 1× | 6,446,207 → 5,438,131 | 0 |
| Soldier 8× | 3,855,836 → 3,375,000 | 4,319,266 → 4,142,076 |
| Mountain 1× | 2,177,648 → 1,882,938 | 0 |
| Mountain 8× | 1,252,022 → 1,075,207 | 460,390 → 261,238 |

These counts cover one colour pass at the capture pose. The depth pass
uses the same commands. In the soldier scope, compute tested 406,566
placements and rejected 81,318 behind terrain. The renderer kept 26.03 MB
of placement records and uploaded 1.93 MB of inputs at the capture pose.
The 390 indirect records include empty commands. Vulkan batches adjacent
records when supported.

Single development runs of the soldier scope measured 15.59 ms GPU time
before the change, 15.15 with compute and indirect draws, 15.50 after
batching, 14.89 with a position-only depth pass and 11.91 with specialized
colour shaders and less upload traffic. These samples give no clear win for
batching alone. The dense view still submits 7.52 million plant triangles
per pass. Profile the depth and colour passes separately before choosing
the next optimization.

## Visibility checks

All runs kept 31,079 trees, 112,232 shrubs and 263,445 grass clumps. The
four camera pairs preserved the CPU LOD counts with no missing in-view
meshes. The 32× mountain scope with paired branches and 0.2 wind and the
economy soldier scope also matched their CPU controls. Replay length affects
some pixels on both paths. Compare images with identical frame settings.

The 150 m soldier test compares the scene with and without the soldier.
All 24 images and all four visibility reports matched the prior renderer.

| Native zoom | Changed pixels in the open | With screen LOD cover | With source cover |
|---|---:|---:|---:|
| 8× | 2,948 | 1,613 | 1,620 |
| 16× | 12,064 | 6,580 | 6,581 |
| 32× | 49,686 | 26,544 | 26,521 |
| 64× | 195,802 | 106,689 | 106,691 |

The [ridge test](../../../../../crates/render/tests/gate_presented/plant_skyline.rs)
puts a short plant and a tall one behind a ridge. At eight headings 45°
apart the GPU rejected only the short plant and retained every visible
crown pixel. With the skyline disabled the image still looked correct
because depth testing hid the short plant. The rejection counter caught
the extra submission.

## Reproduce

Use a 2560 × 1440 Wayland output. These commands compare the current
CPU and GPU paths. For the historical control build `7912b7f6` separately.
Repeat the timing loop with 240 frames and 48 settle frames for the follow-up.

```sh
cargo build --release -p genos-geometry-view
viewer=target/release/genos-geometry-view
for view in scope ridge mountain-scope mountain; do
  for mode in hierarchy gpu; do
    "$viewer" --scene botanical --lod screen --height 1440 --view "$view" \
      --frames 60 --settle 24 --culling "$mode" --out "genos-debug/$mode"
  done
done
for zoom in 8 16 32 64; do
  "$viewer" --scene botanical --lod screen --height 1440 --cover-test --zoom "$zoom"
done
cargo test -p genos-render --test gate_presented gpu_culling_keeps_crowns_above_the_ridge -- --exact --nocapture
```
