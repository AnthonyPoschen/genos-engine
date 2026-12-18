# Screen-space vegetation at full valley density

18 December 2026 · RTX 4070 · driver 620.85.02 · Ryzen 7 9800X3D · Weston · 2560 × 1440

The [ridge](ridge-100.png) submits 4,714,897 plant triangles instead of 1,677,203,564.
Both versions submit 25,819 trees, 14,516 shrubs and 39,213 clumps. The [8× scope](scope-100.png)
raises the selected count to 9,048,696 triangles without changing those placements.
The soldier stays visible between the two trunks.

## Image checks

- Compare the [canopy](canopy-100.png) and [understory](understory-100.png) with the
  [original planting](../flora-source/README.md). Crown coverage survives the wide shot.
  The exact gaps, brightness and fine branch outlines change. Some leaf groups look angular.
- Compare the [mountain](mountain-100.png), [8× glass](mountain-scope-100.png)
  and [native 8×](mountain-detail-100.png). The near proxy count rises from 13 to 249
  through the glass. Distant trees gain branch detail without all 6,756 trees reverting
  to the original meshes. The lens still reconstructs a magnified image from the main view.
  Movement can soften it. Judge the settled frame against the native control.
- Inspect the same nursery trees at [150 m](distant-100.png), [8×](distant-scope-100.png)
  and [native 8×](distant-detail-100.png). Both return to their original meshes in the glass.
  The lens prioritizes the reticle, so the separate [narrow render](detail-100.png)
  can choose different geometry.
- On the horizontal centre line of the 1440p ridge scope, the clear aperture spans
  columns 704 through 1855. This is 1,152 pixels, or 80% of frame height.
  The true field is 6.61°. Earlier archives use a smaller 4× lens.

## How to read the timings

The first two timing columns compare median wall time for the same three pan samples
after four warmup frames. Use this short comparison to estimate the scale of the gain.
The other columns come from a separate 60-frame pan per view, with five warmup frames
for ordinary views and 64 for scopes. Wall time includes CPU selection. The GPU and CPU
can overlap. FPS is 1,000 divided by median wall time, rounded to the nearest frame.

| View | Source ms | Screen ms | 60-frame GPU ms | Wall ms | Wall p95 ms | FPS |
|---|---:|---:|---:|---:|---:|---:|
| ridge | 1165.15 | 16.81 | 11.19 | 15.51 | 17.42 | 64 |
| scope | 1164.50 | 19.36 | 14.90 | 19.59 | 20.90 | 51 |
| detail | 101.55 | 15.04 | 12.59 | 15.44 | 16.43 | 65 |
| canopy | 1136.24 | 11.68 | 8.68 | 11.95 | 12.91 | 84 |
| mountain | 299.90 | 5.75 | 4.16 | 5.67 | 6.81 | 176 |
| mountain-scope | 301.50 | 6.59 | 4.80 | 6.42 | 7.39 | 156 |
| mountain-detail | 35.88 | 5.93 | 5.00 | 6.06 | 7.26 | 165 |
| understory | 839.16 | 15.43 | 11.46 | 15.20 | 16.26 | 66 |
| clearing | 939.10 | 14.88 | 11.02 | 15.75 | 17.07 | 63 |
| soldier | 875.84 | 15.12 | 11.44 | 15.55 | 16.95 | 64 |
| kit | 837.80 | 15.87 | 12.11 | 16.07 | 17.42 | 62 |
| rifle | 865.39 | 14.62 | 11.37 | 15.44 | 16.28 | 65 |

The 8× ridge lens costs the most. It misses a 16.67 ms frame budget by 2.92 ms at the median.
The first ridge draw took 564 ms and entering the scope took 85 ms before warmup.
The soldier and kit pans each had a frame over 48 ms. These runs use fixed lighting
and static plants. They do not establish sustained gameplay FPS.

## Design and iteration

[Unity's LOD group](https://docs.unity3d.com/es/current/Manual/class-LODGroup.html)
uses relative screen height. Genos uses pixel thresholds so resolution and the optic
affect the choice. [Epic's foliage guidance](https://dev.epicgames.com/documentation/unreal-engine/working-with-naniteenabled-content)
describes the coverage problem with disconnected leaves. The generators keep the seed,
merge shoots and widen the remaining surfaces. No plant disappears at the last level.

| Mesh | Source | Near | Middle | Far |
|---|---:|---:|---:|---:|
| Fir | 49,440 | 1,512 | 406 | 54 |
| Broadleaf | 66,924 | 1,692 | 366 | 42 |
| Shrub | 14,380 | 480 | 110 | 20 |
| Trail grass | 324–390 | 66 | 12 | 5 |

The first ridge pass cost 14.56 ms on the GPU. Larger switch thresholds exposed
flat fir branches through the mountain optic. Sampling individual shoots restored gaps.
Precomputing the thresholds per batch reduced selection from 2.59 ms to about 0.30 ms
on the ridge. An 8× experiment promoted full meshes across the lens and submitted
14.98 million triangles. Tapering the extra detail away from the reticle saved about
5.94 million of them.

All levels together store 1,621,410 triangles across 224 meshes. The ridge now needs
175 plant draws instead of 56. The next costs to investigate are first-use uploads,
the extra work inside the lens and the draw count. Discrete switches have hysteresis
but no cross-fade. This experiment covers the instanced benchmark path only.

## Reproduce

Run from the repository root. See the [viewer guide](../../../geometry.md#screen-space-vegetation)
for controls and interpretation.

```sh
cargo build --release -p genos-geometry-view
for mode in source screen; do
  target/release/genos-geometry-view --scene botanical --lod "$mode" --height 1440 --frames 3 --settle 4 --out genos-debug/paired
done
target/release/genos-geometry-view --scene botanical --lod screen --height 1440 --frames 60
target/release/genos-geometry-view --scene nursery --lod screen --height 1440 --frames 15
cargo test -p genos-geometry-view scope_promotes_only_the_target_and_keeps_each_placement_once
cargo test -p genos-render --lib batch_selection_tracks_the_cooked_selector_on_approach_and_retreat
```

Read the [source](source-3.json) and [screen](screen-3.json) pair, the [60-frame report](screen-60.json)
and the [nursery report](nursery-15.json). The first test checks the packed transforms and levels
on scope entry, exit and resize. The second checks selection against the cooked mesh selector.
The PNGs are selected native frames from the longer valley and nursery runs.
