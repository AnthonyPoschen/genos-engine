# Mountain zoom and foreground cover

18 December 2026 · RTX 4070 · 2560 × 1440 · fixed fallback lighting

**Keep the present geometry thresholds for this shot.** Removing the foreground
plants exposes the soldier's legs and rifle. At 8× the selected meshes conceal
slightly more of the soldier than the original plants. At higher zoom the biggest
visible problem is the soft image inside the optic.

## Soldier at 150 m

Each link shows the open trail, screen-space cover and full-detail cover from
left to right. Only two shrubs and 80 grass clumps between the camera and the
soldier change. The measurements count pixels affected by hiding the soldier.
The width of the crop increases with magnification.

| Zoom | Open trail | Screen LOD | Source cover | Screen only | Source only |
|---|---:|---:|---:|---:|---:|
| [8×](cover-8.png) | 3,759 | 1,913 | 2,081 | 234 | 402 |
| [16×](cover-16.png) | 16,812 | 10,392 | 10,403 | 6 | 17 |
| [32×](cover-32.png) | 69,782 | 43,640 | 43,640 | 0 | 0 |
| [64×](cover-64.png) | 260,146 | 173,485 | 173,485 | 0 | 0 |

At 8×, removing the strip nearly doubles the number of affected pixels. The
two covered images have different gaps. The last two columns count pixels in
only one of the two masks. At 16× just 23 pixels differ. At 32× and 64× the
masks coincide. These are image differences for one pose. Blur can spread a
difference over more pixels even as recognition becomes harder. This test cannot
predict detection rates or guarantee concealment on other sightlines.

## Mountain sweep

[Wide shot through the 8× glass](mountain-scope.png) · [First four comparisons](sweep.png)

Each pair shows equal centre crops with the production screen lens on the left
and a separate native projection on the right. The mountain is about 1.1 km away.
The last column estimates how many unjittered base pixels span the lens diameter
before reconstruction. The counts are full-detail placements in the main pack,
including any outside the glass. A smaller field can promote fewer plants as
zoom increases.

| Zoom | Trees | Shrubs | Grass clumps | Base pixels across |
|---|---:|---:|---:|---:|
| [8×](zoom-8.png) | 0 | 0 | 0 | 144 |
| [16×](zoom-16.png) | 2 | 0 | 0 | 72 |
| [32×](zoom-32.png) | 20 | 0 | 0 | 36 |
| [64×](zoom-64.png) | 15 | 2 | 0 | 18 |
| [128×](zoom-128.png) | 9 | 5 | 4 | 9 |
| [256×](zoom-256.png) | 8 | 6 | 4 | 4.5 |
| [512×](zoom-512.png) | 7 | 3 | 1 | 2.25 |
| [1024×](zoom-1024.png) | 6 | 2 | 1 | 1.125 |

The lens softens noticeably at 16×. At 32× the native render resolves boughs
where the lens shows patches of green. At 128× the native view reveals individual
needles. At 1024× it exposes the triangular source surfaces. Increasing plant
detail alone cannot recover the missing samples. The next experiment should
compare a high-resolution render of the lens region with the current single-view
path using the same cover test.

## Cost of the denser mountain

The full planting has 31,079 trees, 112,232 shrubs and 263,445 grass clumps.
The [8× mountain scope](mountain-scope-60.json) submits 6,756 trees, 58,404 shrubs
and 128,759 clumps. The [ridge](ridge-60.json) submits 370,479 plants. Neither
fresh pack omitted an in-view batch. At 60 timed frames, median wall times
were 15.10 ms on the mountain and 25.61 ms on the ridge. The earlier
[screen-space run](../screen-lod/README.md) measured 6.42 ms and 15.51 ms
respectively on a multi-view route. Treat the difference as indicative because
the new captures ran as separate checkpoints. Distant grass is still subtle
in the scope and many clumps are smaller than one base pixel.

## Reproduce

See the [viewer controls and pixel test](../../../geometry.md#mountain-zoom-and-soldier-cover).
The [measurements](measurements.json) contain the original per-view reports,
the threshold counts and the two mask differences. The sweep uses short runs
for image inspection. The separate timing reports use 60 frames.

```sh
cargo build --release -p genos-geometry-view
for zoom in 8 16 32 64 128 256 512 1024; do
    for view in mountain-scope mountain-detail; do
        target/release/genos-geometry-view --scene botanical --lod screen --height 1440 --view "$view" --zoom "$zoom" --frames 12
    done
    if [ "$zoom" -le 64 ]; then
        target/release/genos-geometry-view --scene botanical --lod screen --height 1440 --zoom "$zoom" --cover-test
    fi
done
```
