# Full-detail vegetation before screen-space LOD

18 December 2026 · RTX 4070 · driver 620.85.02 · Ryzen 7 9800X3D · Weston · 2560 × 1440

The [ridge](botanical/ridge-100.png) took 1.17 seconds of GPU time per frame.
Instancing kept the plants to 56 draws, but those draws covered 1.68 billion triangles.
Use this replay to check how much geometry future changes can remove while preserving
the crown outlines, understory coverage and detail visible through the scope.

## Planting

The valley keeps the [original forest](../forest-before/geometry/ridge-100.png) tree and shrub sites.
The 56 source meshes store 1,562,148 triangles. Drawing every placement once would
produce 2,018,102,006 triangles, excluding the separate landscape grass, terrain and soldier.

| Plant | Variants | Placements | Triangles per mesh |
|---|---:|---:|---:|
| Fir | 12 | 18,809 | 49,440 |
| Broadleaf | 8 | 12,270 | 66,924 |
| Shrub | 30 | 17,540 | 14,380 |
| Grass clump | 6 | 42,798 | 324–390 |

## Valley checkpoints

Each row links to the native frame. Counts come from a fresh CPU pack after frustum
selection, before depth rejection. GPU times cover the whole frame. All 24 packs across
both scenes included every in-view ID. The ridge pack accounted for 333.4 MiB.
A separate 720p ridge smoke test with the engine's 64 MiB baseline left 488 IDs unpacked.
Keep the 2048 MiB geometry budget for image comparisons.

| View | Plant draws | Plant triangles | Median GPU ms |
|---|---:|---:|---:|
| [ridge](botanical/ridge-100.png) | 56 | 1,677,203,564 | 1170.00 |
| [scope](botanical/scope-100.png) | 56 | 1,677,203,564 | 1168.83 |
| [detail](botanical/detail-100.png) | 56 | 332,054,048 | 261.46 |
| [canopy](botanical/canopy-100.png) | 56 | 1,638,859,548 | 1139.83 |
| [mountain](botanical/mountain-100.png) | 50 | 425,675,508 | 303.24 |
| [mountain-scope](botanical/mountain-scope-100.png) | 50 | 425,675,508 | 302.74 |
| [mountain-detail](botanical/mountain-detail-100.png) | 50 | 80,579,704 | 65.95 |
| [understory](botanical/understory-100.png) | 56 | 1,194,528,618 | 838.48 |
| [clearing](botanical/clearing-100.png) | 56 | 1,341,212,874 | 943.36 |
| [soldier](botanical/soldier-100.png) | 56 | 1,251,575,412 | 878.83 |
| [kit](botanical/kit-100.png) | 56 | 1,195,800,330 | 835.07 |
| [rifle](botanical/rifle-100.png) | 56 | 1,235,799,014 | 878.23 |

The production mountain scope keeps the wide view's plant count. The separate 4×
projection narrows the frustum and cuts that count to 80.6 million triangles.
Compare the same treeline in all three images before deciding how to select detail for a lens.

## Nursery inspection

- Check branch spacing and ground contact from the [front](nursery/front-100.png),
  [quarter](nursery/quarter-100.png), [side](nursery/side-100.png) and [rear](nursery/rear-100.png).
- Inspect [fir sprays](nursery/needles-100.png), [folded leaves](nursery/leaves-100.png),
  [shrub shoots](nursery/shrub-100.png) and [grass blades](nursery/blades-100.png).
- Follow the pair from [22 m](nursery/medium-100.png) to [150 m](nursery/distant-100.png),
  then compare the [scope](nursery/distant-scope-100.png) and [4× projection](nursery/distant-detail-100.png).

The first pass left gaps between grass clumps and showed horizontal bands on trunks.
Denser clumps and irregular bark reduced both. Some ground patches remain dark or bare,
leaf edges still look angular and distant crowns show aliasing. The soldier remains
visible through the clearing. These are static, vertex-coloured plants under fixed
hemisphere lighting. Bark textures, leaf transmission and wind remain open art work.
The captures establish a geometry baseline and do not establish visual parity with either game.

## Reproduce

Run from the repository root on a Vulkan GPU with a compositor.

```sh
cargo test -p genos-geometry-view the_nursery_and_valley_share_full_source_meshes
cargo build --release -p genos-geometry-view
nice target/release/genos-geometry-view --scene nursery --height 1440 --frames 60 --out genos-debug/flora-final
nice target/release/genos-geometry-view --scene botanical --height 1440 --frames 3 --settle 4 --out genos-debug/flora-final
```

The test checks that the nursery and valley share the same source vertex positions.
Triangle totals alone would miss a change to the shape of a crown. Inspect the images
for coverage and shading. The short valley run estimates cost only. Use longer runs
with matching warmups and sample counts for frame pacing comparisons.

See the [valley report](botanical/all-100.json), [nursery report](nursery/all-100.json)
and [argument guide](../../../geometry.md). Run `sha256sum -c SHA256SUMS` in this
directory with the Git LFS images checked out to verify the archive.
