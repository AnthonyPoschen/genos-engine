# Current-frame Hi-Z in the valley

The dense 1× view improved from **65.3 to 82.4 FPS** across three pairs.
The 8× soldier view improved from **61.9 to 65.6 FPS**. The mountain scope
slowed down in the short trials and was nearly even on the longer sweep.
Keep Hi-Z selectable with `--culling hiz` while we measure more views.

[Measurements and PNG hashes](measurements.json) · [Prior GPU culling](../gpu-culling/README.md) · [Depth pyramid](../../../renderer.md#plant-depth-pyramid)

## Paired trials

19 December 2026 · GeForce RTX 4070 · 2560 × 1440 · headless Weston GL ·
release · fixed fallback lighting · native 8× lens · full botanical density

| Camera | GPU → Hi-Z, FPS | Change | Median wall ms | p95 wall ms | Median GPU ms |
|---|---:|---:|---:|---:|---:|
| Soldier 1× | 65.3 → 82.4 | +26.3% | 15.32 → 12.14 | 19.30 → 17.75 | 10.44 → 7.87 |
| Soldier 8× | 61.9 → 65.6 | +6.0% | 16.16 → 15.24 | 17.75 → 16.56 | 11.57 → 10.15 |
| Mountain 1× | 127.7 → 131.0 | +2.6% | 7.83 → 7.63 | 8.76 → 8.73 | 5.59 → 5.41 |
| Mountain 8× | 118.6 → 107.3 | −9.5% | 8.43 → 9.32 | 10.66 → 11.24 | 5.55 → 5.41 |

The control was the saved release binary at `b9f26626`. Each trial ran
24 warmup frames and a 60-frame yaw sweep. The control ran first in pairs
one and three, Hi-Z first in pair two. Each column uses the median of
the three trial statistics. FPS is 1,000 divided by median wall ms. Wall
time includes CPU selection, rendering and waits. GPU timestamps overlap
it. The renderer reads the counters and image after timing.

### One longer pair

The follow-up ran Hi-Z first with 48 warmup frames and 240 timed frames.
The spread between runs matters. For example, the three short Hi-Z mountain
scope trials took 12.26, 9.32 and 7.96 ms per frame at the median.

| Camera | GPU → Hi-Z, FPS | p95 wall ms | Median GPU ms |
|---|---:|---:|---:|
| Soldier 1× | 76.4 → 91.2 | 14.36 → 12.14 | 9.74 → 7.63 |
| Soldier 8× | 65.9 → 72.1 | 16.34 → 14.99 | 11.27 → 9.84 |
| Mountain 1× | 137.0 → 136.9 | 8.32 → 8.13 | 5.19 → 5.14 |
| Mountain 8× | 131.0 → 129.5 | 8.69 → 8.64 | 5.10 → 5.21 |

## What the depth test removed

All captures kept 31,079 trees, 112,232 shrubs and 263,445 clumps. LOD
counts matched the control and the independent pack found no missing
in-view meshes. Each main and lens triangle count below covers the colour
pass at the capture pose. The early depth column excludes deferred small
meshes, which draw their surviving depth after culling.

| Camera | Fully hidden placements | Main triangles before → after | Lens triangles before → after | Early depth triangles |
|---|---:|---:|---:|---:|
| Soldier 1× | 114,334 | 5,438,131 → 2,771,659 | 0 | 3,038,644 |
| Soldier 8× | 80,257 | 3,375,000 → 1,477,173 | 4,142,076 → 4,120,301 | 6,079,786 |
| Mountain 1× | 7,823 | 1,882,938 → 1,802,851 | 0 | 498,494 |
| Mountain 8× | 4,071 | 1,075,207 → 1,035,214 | 261,238 → 256,509 | 620,686 |

The scope spends most of its plant geometry on the lens. Hi-Z removed
56% of the main triangles there and just 0.53% of the lens triangles.
An optimization that skips every hidden whole plant still has to process
the visible parts of large trees. A branch grouping prototype reduced
the lens to 3.33 million triangles but changed the image. We discarded it.

Scenery alone rejected 6,094 plants at the soldier scope. That first run
took 26.70 ms of GPU time, falling to 11.03 ms on repeat. With all plant
depth written early, 80,844 plants were rejected but the full depth cost
remained. Deferring meshes below 96 triangles kept most of the rejection
and saved depth work. These single development runs are recorded separately
from the paired results.

## Image and soldier checks

The four camera images matched byte for byte in all short and long pairs
at equal frame counts. The 32× mountain scope with paired branches and
0.2 wind and the economy soldier scope also matched their earlier controls.
The [gap test](../../../../../crates/render/tests/gate_presented/plant_hiz.rs)
kept the partial plant, skipped a plant fully covered by another plant and
restored it on the first frame after the occluder disappeared. It passed on
the RTX 4070 and lavapipe. Disabling the Hi-Z guard failed the rejection check.

At 64× the old cover warmup captured different equipment shading between
runs. After 63 scoped frames the viewer was still showing colour mip 3
and normal mip 5. Both wanted mip 0. The [cover test](../../../geometry.md#mountain-zoom-and-soldier-cover)
now warms up for 320 frames before the six fixed captures and checks the
displayed mips. The timed sweeps above keep their original frame counts.

With matching texture levels, all 24 cover images and the four visibility
reports matched exactly between GPU and Hi-Z. Counts are pixels that
change when the soldier is removed. Smaller counts mean more cover.

| Zoom | Colour and normal mip | Open | Screen LOD | Source cover |
|---|---:|---:|---:|---:|
| 8× | 2 | 2,949 | 1,617 | 1,622 |
| 16× | 1 | 12,066 | 6,584 | 6,580 |
| 32× | 0 | 49,692 | 26,522 | 26,519 |
| 64× | 0 | 196,119 | 106,690 | 106,692 |

## Reproduce

Use a 2560 × 1440 Wayland output. Run each timing pair three times with
separate outputs and reverse the order on the second pair. Use 240 frames
and 48 settle frames for the longer run. Use the same build for both cover
modes so both checks wait for texture detail.

```sh
cargo build --release -p genos-geometry-view
viewer=target/release/genos-geometry-view
for view in scope ridge mountain-scope mountain; do
  for mode in gpu hiz; do
    "$viewer" --scene botanical --lod screen --height 1440 --view "$view" \
      --frames 60 --settle 24 --culling "$mode" --out "genos-debug/$mode"
  done
done
for zoom in 8 16 32 64; do
  for mode in gpu hiz; do
    "$viewer" --scene botanical --lod screen --height 1440 --culling "$mode" \
      --zoom "$zoom" --cover-test --out "genos-debug/cover-$mode"
  done
done
diff -qr genos-debug/cover-gpu/geometry genos-debug/cover-hiz/geometry
```
