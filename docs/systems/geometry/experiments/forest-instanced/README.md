# Shared forest meshes at 1440p

18 Dec 2026. Each row compares unique stands at 2 GiB with instanced plants at 64 MiB.
The [original 64 MiB run](../forest-before/README.md) dropped most of the forest.
Both runs below kept every in-view candidate in a fresh CPU pack across all twelve views.

The two forests contain the same 7,171,298 planted triangles before culling. Instancing stores 7,160 of them
once across 50 variants. The original stores all of them in 627 stands. Both keep the detailed encounter trees separate.
Different crown shapes and frustum granularity mean the two images and visible triangle counts can differ.

At the ridge, median first-draw wall time fell from 1,161 to 545 ms. Device allocations at capture fell from
2,823 to 1,488 MiB. The renderer still processes millions of visible triangles and uploads transforms on every frame.
Warm frame time changed little. In the narrow mountain view the original frustum intersects only 41 stands,
while all 50 variants still have visible plants.

## Measurements

Memory counts all shapes in the fresh CPU pack. Draws count plant batches per raster pass.
Times are medians of three per-run medians for a 60-frame pan. Arrows run from unique stands to instances.

| View | Plant draws | Shape MiB | Wall ms | GPU ms |
|---|---:|---:|---:|---:|
| ridge | 582 → 50 | 1274.9 → 54.1 | 14.55 → 14.83 | 11.59 → 11.54 |
| scope | 582 → 50 | 1274.9 → 54.1 | 15.08 → 14.67 | 12.13 → 11.66 |
| detail | 146 → 50 | 399.8 → 48.8 | 8.59 → 8.34 | 7.11 → 6.40 |
| canopy | 582 → 50 | 1257.4 → 48.5 | 13.17 → 13.33 | 11.12 → 10.95 |
| mountain | 165 → 50 | 344.0 → 24.1 | 6.18 → 6.15 | 5.23 → 5.05 |
| mountain-scope | 165 → 50 | 344.0 → 24.1 | 6.39 → 6.19 | 5.42 → 5.20 |
| mountain-detail | 41 → 50 | 98.7 → 23.8 | 4.71 → 4.62 | 4.05 → 3.86 |
| understory | 392 → 50 | 874.0 → 56.3 | 12.78 → 13.02 | 10.05 → 9.85 |
| clearing | 467 → 50 | 1018.3 → 54.5 | 13.65 → 13.58 | 10.94 → 10.25 |
| soldier | 454 → 50 | 994.5 → 55.5 | 14.02 → 13.41 | 11.11 → 10.27 |
| kit | 398 → 50 | 882.9 → 55.4 | 13.19 → 13.04 | 10.29 → 10.15 |
| rifle | 450 → 50 | 985.9 → 55.7 | 13.62 → 13.37 | 10.80 → 10.19 |

## Reproduction

RTX 4070, driver 620.85.02, Ryzen 7 9800X3D, headless Weston with GL, release build.
The [benchmark](../../../geometry.md) describes capture and timing. The six adjacent JSON files
contain the full reports. Start a fresh process per scene and keep the complete route.

```sh
cargo build --release -p genos-geometry-view
viewer=target/release/genos-geometry-view
for i in 1 2 3; do
    nice "$viewer" --height 1440 --frames 60 --scene instanced --mode baseline --out "genos-debug/instances/run-$i"
    nice "$viewer" --height 1440 --frames 60 --scene forest --mode geometry --out "genos-debug/instances/run-$i"
done
```
