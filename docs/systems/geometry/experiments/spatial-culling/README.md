# Spatial culling in the valley

The native 8× soldier view went from **25.6 to 39.8 FPS**. The biggest saving
came from removing the 1× plants hidden by the glass. The 1× ridge and
the scoped soldier view now take about the same time. Both still exceed
the 16.67 ms budget for 60 FPS.

[Run data, submission counts and image hashes](measurements.json) ·
[Original plant and scope benchmark](../native-scope/README.md) ·
[Visibility controls](../../../geometry.md#plant-visibility)

## Three paired runs

18 December 2026 · RTX 4070 · 2560 × 1440 · release build · headless Weston
with the GL renderer · fixed fallback lighting

| Camera | FPS before → after | FPS gain | Wall ms before → after | GPU ms before → after | LOD ms before → after |
|---|---:|---:|---:|---:|---:|
| Soldier 1× | 36.9 → 40.6 | 9.8% | 27.07 → 24.66 | 15.09 → 13.15 | 1.21 → 0.89 |
| Soldier 8× | 25.6 → 39.8 | 55.5% | 39.09 → 25.15 | 24.57 → 15.09 | 2.82 → 1.46 |
| Mountain 1× | 70.3 → 77.6 | 10.4% | 14.23 → 12.89 | 7.39 → 6.70 | 1.13 → 1.01 |
| Mountain 8× | 55.4 → 84.2 | 52.0% | 18.06 → 11.88 | 8.92 → 6.28 | 2.30 → 1.17 |

Each time is the median of three run medians. FPS equals 1,000 divided by
the unrounded wall time in milliseconds. Each pair used the same 60-frame
yaw sweep after 24 warmup frames. The previous build ran first in pairs
one and three. The optimized build ran first in pair two. Readback took
place after the timed sweep. Wall time includes event processing, selection,
rendering and waits. GPU time and wall time overlap.

| Camera | Range of median wall ms before | Range after | Median p95 wall ms before → after |
|---|---:|---:|---:|
| Soldier 1× | 26.50–30.08 | 23.84–25.81 | 32.64 → 30.59 |
| Soldier 8× | 38.79–39.98 | 24.69–25.54 | 40.94 → 27.60 |
| Mountain 1× | 14.15–14.33 | 12.48–14.35 | 15.59 → 15.08 |
| Mountain 8× | 17.59–18.71 | 11.79–13.20 | 20.88 → 13.41 |

The unscoped mountain ranges overlap. One pair ran slightly slower after
the change. More paths and machines are needed to estimate this gain.

## Where the work went

These individual prototype runs show how the 8× soldier view changed.
Each row adds one step. Use the paired runs above for the final speedup.

| Step | Main plant triangles | Lens plant triangles | Wall ms | GPU ms |
|---|---:|---:|---:|---:|
| Original renderer | 11,815,176 | 4,804,457 | 38.15 | 23.44 |
| Shared placement hierarchy and frustum checks | 11,815,176 | 4,804,457 | 35.69 | 23.90 |
| Skip main draws under the lens | 4,440,206 | 4,804,457 | 27.23 | 15.95 |
| Test the terrain skyline | 3,855,836 | 4,561,218 | 25.48 | 14.64 |
| Skip lens draws outside the circle | 3,855,836 | 4,319,266 | 24.29 | 14.51 |
| Select distant groups together | 3,855,836 | 4,319,266 | 24.16 | 14.72 |

The counts cover one color pass at the capture pose. The same removals
apply to the depth prepass. The new renderer submitted 50.8% fewer plant
triangles across the two projections. The main view still draws everything
that crosses the rim. The lens still uses the original native resolution.

## Density and soldier cover

All runs used 31,079 trees, 112,232 shrubs and 263,445 grass clumps.
The four main views kept the same LOD counts. The fresh CPU pack reported
zero refused objects in view. Each saved PNG matched the previous build
byte for byte across the three pairs. The 8× economy scope and 32× mountain
scope with paired branches and 0.2 wind also matched. These additional
captures check fidelity only.

The [soldier test](../../../geometry.md#mountain-zoom-and-soldier-cover)
compares the image with the soldier present and hidden. All 24 PNGs matched
the original captures. The table counts pixels that revealed the soldier.

| Zoom | Open trail | Screen LOD cover | Original cover meshes |
|---|---:|---:|---:|
| 8× | 2,948 | 1,613 | 1,620 |
| 16× | 12,064 | 6,580 | 6,581 |
| 32× | 49,686 | 26,544 | 26,521 |
| 64× | 195,802 | 106,689 | 106,691 |

These checks cover fixed captures. They do not compare every frame of a pan.
The CPU tests also compare the placement and LOD choices through turns,
wind, zoom changes and a terrain admission failure.

## Reproduce

Build the previous renderer at `03f3decf` in a separate checkout for the
original timings. The current `--culling linear` mode retains compact
placement storage. It is a control for visibility decisions.

Run each binary with its own output root. Repeat each pair three times.

```sh
cargo build --release -p genos-geometry-view
viewer=target/release/genos-geometry-view
for view in scope ridge mountain-scope mountain; do
    "$viewer" --scene botanical --lod screen --height 1440 --view "$view" \
        --frames 60 --settle 24 --out ./genos-debug/paired
done
for zoom in 8 16 32 64; do
    "$viewer" --scene botanical --lod screen --height 1440 --zoom "$zoom" \
        --cover-test --out ./genos-debug/cover
done
```

## Next measurement

Profile the 1× ridge and the native scope together. Separate CPU time for
placement packing, uploads and frame waits. Measure GPU time for the depth
and color passes separately before changing mesh quality.
