# Forest before renderer changes

Captured 18 December 2026 at `51a81c4622ce88da290154281b8635945d134363`.
The [benchmark](../../../geometry.md) describes the scene, camera and timing protocol.
Keep this record fixed. Store later experiments in sibling directories.

## What went missing

| Inspect | Default 64 MiB | Same scene at 2 GiB | Finest mip request at 2 GiB |
|---|---|---|---|
| Valley | [Canopy](baseline/canopy-100.png) | [Canopy](geometry/canopy-100.png) | [Canopy](reference/canopy-100.png) |
| Treeline | [Wide](baseline/mountain-100.png) | [Wide](geometry/mountain-100.png) | [Wide](reference/mountain-100.png) |
| Production 4× lens | [Scope](baseline/mountain-scope-100.png) | [Scope](geometry/mountain-scope-100.png) | [Scope](reference/mountain-scope-100.png) |
| Native 4× projection | [Detail](baseline/mountain-detail-100.png) | [Detail](geometry/mountain-detail-100.png) | [Detail](reference/mountain-detail-100.png) |
| Ground cover | [Understory](baseline/understory-100.png) | [Understory](geometry/understory-100.png) | [Understory](reference/understory-100.png) |
| Soldier | [On route](baseline/soldier-100.png) | [On route](geometry/soldier-100.png) | [On route](reference/soldier-100.png) |

The default panorama shows isolated stands and open slopes. The default scope magnifies a bare patch where the separate narrow projection shows trees.
At the soldier checkpoint the default route loses the body and most of the equipment. Starting a [fresh process there](cold/soldier-100.png) restores the soldier.
The route image repeated byte for byte in all three baseline runs. The fresh CPU pack accepts 14 subject draws even when the body is absent on screen.
Keep the full sequence and inspect screenshots when checking future fixes. These observations isolate a dependence on prior views. They do not identify the underlying fault.

The larger budget restores the forest and subject. Procedural branch planes, simple leaves, dark ground patches and the rest pose remain visible.
No mode adds source detail. Treat timing comparisons as measurements of these exact frames.

## Warm pan results

Each timing is the median of three per-run statistics in milliseconds. Counts are from the first run's fresh CPU pack.
Trees include whole accepted stands. Grass counts draw calls. Missing counts in-view objects absent from that pack.
The geometry run's first ridge draw took 1,114–1,177 ms and the ridge checkpoint uploaded 1,353,119,232 shape bytes in run one.
These startup costs sit outside the warm pan.

| View | Mode | Trees | Grass | Missing | Wall median | Wall p95 | GPU median | GPU p95 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| ridge | baseline | 232 | 1 | 1042 | 6.10 | 7.26 | 3.84 | 4.89 |
| canopy | baseline | 236 | 3 | 815 | 5.62 | 7.59 | 3.87 | 4.64 |
| mountain-scope | baseline | 1011 | 4 | 275 | 4.11 | 4.93 | 3.27 | 4.10 |
| mountain-detail | baseline | 1019 | 36 | 19 | 4.20 | 7.54 | 3.54 | 4.60 |
| understory | baseline | 227 | 2 | 869 | 6.18 | 7.37 | 3.72 | 4.35 |
| soldier | baseline | 216 | 5 | 946 | 6.44 | 8.23 | 3.95 | 4.85 |
| ridge | geometry | 28865 | 467 | 0 | 14.29 | 15.90 | 11.37 | 12.19 |
| canopy | geometry | 28929 | 245 | 0 | 12.64 | 13.54 | 10.79 | 11.36 |
| mountain-scope | geometry | 7948 | 137 | 0 | 5.80 | 6.65 | 5.05 | 5.72 |
| mountain-detail | geometry | 1876 | 36 | 0 | 4.45 | 5.08 | 3.96 | 4.53 |
| understory | geometry | 19629 | 486 | 0 | 12.23 | 13.41 | 9.39 | 10.12 |
| soldier | geometry | 22570 | 502 | 0 | 13.43 | 15.23 | 10.40 | 11.09 |
| ridge | reference | 28865 | 467 | 0 | 14.84 | 16.48 | 11.69 | 12.71 |
| canopy | reference | 28929 | 245 | 0 | 12.96 | 13.75 | 10.63 | 11.34 |
| mountain-scope | reference | 7948 | 137 | 0 | 5.89 | 6.79 | 5.06 | 5.78 |
| mountain-detail | reference | 1876 | 36 | 0 | 4.28 | 5.08 | 3.76 | 4.57 |
| understory | reference | 19629 | 486 | 0 | 12.25 | 13.00 | 9.40 | 10.35 |
| soldier | reference | 22570 | 502 | 0 | 13.40 | 14.95 | 10.51 | 11.29 |

## Reproduction

AMD Ryzen 7 9800X3D, NVIDIA RTX 4070 (12,282 MiB), driver 620.85.02, Rust 1.100.1.
Private headless Weston with GL at 2560 × 1440, NVIDIA Vulkan, release build and the existing pipeline cache.
Each mode starts a new process. The run order is baseline, geometry, reference.

```sh
cargo build --release -p genos-geometry-view
viewer=target/release/genos-geometry-view
for i in 1 2 3; do
    for mode in baseline geometry reference; do
        nice "$viewer" --scene forest --height 1440 --frames 60 --mode "$mode" --out "genos-debug/comparison/run-$i"
    done
done
nice "$viewer" --scene forest --height 1440 --frames 60 --mode baseline --view soldier --out genos-debug/comparison/cold
```

Each mode directory contains the original `all-100.json` from run one, `run-2.json`, `run-3.json` and device logs.
The cold directory contains the separate soldier control. The three raw PNG sets matched byte for byte within each mode.
All 37 archived images were losslessly recompressed and checked for zero pixel differences.
Images use Git LFS. From this directory run `sha256sum -c SHA256SUMS` after fetching them.

| Input | SHA-256 |
|---|---|
| Release viewer | `003e859a256f3295f23f378fddd4fd5e3c44fae38e1cede30fccfa6ff96187cd` |
| dressed_cage.gmesh | `c4600b13cee6aebe352ed0d69323896b2907ed6c1b8f9fa27dfdaeb058f1cc25` |
