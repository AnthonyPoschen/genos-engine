# Procedural cover and native scope

18 December 2026 · RTX 4070 · 2560 × 1440 · release build · headless Weston
with the GL renderer · fixed fallback lighting

**The soldier sightline misses 60 FPS even at 1×.** The dense scene is already
expensive before the scope promotes a single branch. At 8× the full native view
takes 23.92 ms on the GPU alone. Economy reduces that to 17.63 ms. The total
frame budget at 60 FPS is 16.67 ms.

[Full and economy plants](plants.png) · [32× branch comparison](branches.png) ·
[Mountain view](mountain.png) · [Zoom sweep](sweep.png) ·
[Soldier cover](cover.png) · [Measurements](measurements.json)

## What changes in the forest

The same 31,079 trees, 112,232 shrubs and 263,445 grass clumps stay planted.
The viewer uses 20 tree, 30 shrub and six grass recipes. Each recipe owns four
mesh levels. With single forks the original mesh streams matched all 224
pre-change position, normal and colour hashes.

| Plant | Full triangles | Economy triangles |
|---|---:|---:|
| Fir | 49,440 | 4,536 |
| Broadleaf | 66,924 | 11,628 |
| Shrub | 14,380 | 2,760 |

Economy uses larger clusters at the finest level. Grass keeps every blade and
seed head. The 56 finest meshes fall from 1,562,148 to 232,332 triangles.
All four levels together fall from 1,621,410 to 291,594 triangles.
At 32× the rightmost fir in [this comparison](branches.png) shows the cost
of the simpler clusters. The left image uses the old screen lens and the
centre image uses native full quality.

Across 50 woody recipes at six yaw angles, the economy meshes covered 0.5%
more area on average. They retained 92.1% of the actual covered pixels
(range 89.1–95.4%). This orthographic test used 192 pixels per plant height
unit. A different hole can reveal a target even if the total area matches.

Paired forks double the woody choices. The two versions share a trunk and
most limbs. Across the four levels, 100 woody choices use 2,019,614 stored
triangles compared with 3,237,672 for separate versions, a 37.6% saving.
The six grass recipes bring the total to 2,022,188. This costs more memory
than the original 50 woody choices. At 32× on the mountain, main plant draws
rose from 162 to 262 and lens draws from 135 to 204. The renderer still
submits each placement once per projection. Keep single forks for the
baseline and enable paired forks when the extra variety matters.

## Soldier sightline at 150 m

The two checkpoints have identical eyes and aim points. The camera pans for
60 timed frames after 64 warmup frames. FPS below is 1,000 divided by median
wall milliseconds. Wall time includes window events, LOD selection, frame
packing, rendering and waits. The GPU interval overlaps this time. PNG output,
initial generation and readback are outside the timed loop.

| View | FPS | Wall ms | GPU ms | Plant triangles at 1× | Additional lens triangles |
|---|---:|---:|---:|---:|---:|
| No lens | 38.7 | 25.83 | 14.62 | 7.48 M | 0 |
| Screen lens 8× | 31.9 | 31.38 | 18.20 | 11.82 M | 0 |
| Native 8× | 26.0 | 38.45 | 23.92 | 11.82 M | 4.80 M |
| Native 8× economy | 30.6 | 32.64 | 17.63 | 8.28 M | 1.87 M |

With optional plants removed (`--density 0`), the same camera reached 241 FPS
at 1× and 196 FPS through the native 8× glass. Two framing trees remain.
The control removes several vegetation layers together. It cannot separate
the cost of trees, shrubs and grass. At 1920 × 1080 and full density the
native soldier view reached 32.9 FPS and 15.84 GPU ms. Changing resolution
also changes screen-space LOD. Reducing pixel count alone cannot explain
that improvement.

The centred native pass submits 19,312 of 370,479 visible plant placements.
The table counts the colour pass for the centre frame. The depth pass also
processes opaque geometry. Both lenses promote plants in the main projection,
including geometry that the native mask later discards. The native view requests
mip 2 of the soldier colour and normal atlases where the screen view requests
mip 5. Wind was off. These are single runs and include normal scheduling noise.

## Soldier visibility

[Open trail, economy and original cover at 16×](cover.png). The counts measure
how many pixels change when the soldier disappears. Each row compares the
selected strip to the full source strip with the surrounding forest held fixed.
The last two columns count changed pixels unique to one mask.

| Zoom | Preset | Open | Selected | Source | Selected only | Source only |
|---|---|---:|---:|---:|---:|---:|
| 8× | Both | 2,948 | 1,613 | 1,620 | 255 | 262 |
| 16× | Full | 12,064 | 6,580 | 6,581 | 11 | 12 |
| 16× | Economy | 12,064 | 6,514 | 6,581 | 371 | 438 |
| 32× | Full | 49,686 | 26,544 | 26,521 | 75 | 52 |
| 32× | Economy | 49,830 | 26,342 | 26,615 | 1,472 | 1,745 |
| 64× | Full | 195,802 | 106,689 | 106,691 | 287 | 289 |
| 64× | Economy | 196,187 | 105,688 | 106,945 | 6,066 | 7,323 |

The strip hides about 45–47% of the soldier pixels in this pose. Economy
exposed slightly fewer pixels in total, but some gaps changed. The 8× shot
uses the same intermediate levels on both presets and warrants testing on
more sightlines. These counts cannot predict player detection rates.

## Next performance test

Keep the same planting and compare both soldier masks. Reject whole groups
outside the view before visiting each placement. In the main projection,
skip plants whose complete wind-padded bounds lie inside the opaque lens.
Keep any crossing the rim. Compare submitted triangles in both projections,
time spent selecting levels and total wall time. A GPU timestamp alone
cannot explain the time spent waiting on the host.

## Mountain sweep

[Sweep crops](sweep.png) show the screen lens on the left and native on the
right at 8×, 32×, 128× and 1024×. Detail reaches individual needles, then
the underlying triangles become visible. The native chart edge measured
0.82 pixels on the first frame against 0.80 pixels bare and 2.54 pixels
with screen magnification and no history. The peripheral chart stayed at 1×.

| Zoom | Screen FPS | Native FPS | Screen GPU ms | Native GPU ms |
|---|---:|---:|---:|---:|
| 8× | 65.8 | 56.5 | 7.42 | 9.10 |
| 16× | 64.9 | 58.7 | 7.21 | 8.16 |
| 32× | 59.8 | 54.4 | 8.38 | 9.44 |
| 64× | 60.5 | 55.0 | 8.37 | 9.47 |
| 128× | 59.8 | 56.7 | 8.26 | 8.73 |
| 256× | 61.4 | 53.7 | 7.89 | 8.87 |
| 512× | 51.1 | 57.7 | 8.11 | 8.45 |
| 1024× | 60.6 | 57.5 | 8.09 | 8.85 |

The mountain sweep preceded the change to request finer material mips.
The mountain has no visible soldier and its plants use vertex colours.
The separate 8× and 32× controls, soldier tests and cover comparisons
include the material change. No in-view batch missed the shape budget.

On the repeat at 8×, the mountain ran at 66.8 FPS unscoped, 64.7 FPS with
the screen lens and 58.0 FPS with the native lens. Gentle idle wind measured
53.3 FPS. Median selection rose from 2.21 to 2.71 ms and GPU time rose from
8.32 to 8.71 ms. More runs are needed to estimate wind cost reliably.
The soldier tests used still plants.

## Reproduce

Follow the [viewer instructions](../../../geometry.md) for the required assets.
Run each command separately. Use different output roots to preserve repeats.

```sh
cargo build --release -p genos-geometry-view
viewer=target/release/genos-geometry-view
"$viewer" --scene botanical --lod screen --height 1440 --view ridge --frames 60 --settle 64
"$viewer" --scene botanical --lod screen --height 1440 --view scope --frames 60 --lens native
"$viewer" --scene botanical --lod screen --height 1440 --zoom 16 --cover-test --flora-quality economy
"$viewer" --scene botanical --lod screen --height 1440 --view mountain-scope --zoom 32 --frames 60 --branch-variants paired
"$viewer" --scene nursery --lod screen --play --branch-variants paired --wind 0.2
```
