# Terrain

## Goal

A scene can display several heightfields. The editor streams the ground near the camera and can switch floors at the same horizontal position. Games supply the height, color and scenery data.

## Intent

A terrain cell contains 256 intervals on each horizontal axis. Each cell stores its own copy of the shared edge. The editor can read any cell with one seek. The scene controls the distance between samples. Height values stay in meters.

## Game use

### Pack and inspect a grid

Build the tools from the engine root.

```sh
cargo build --release --locked -p genos-terrain-view -p genos-editor
export PATH="$PWD/target/release:$PATH"
```

Use a raw grid of `(256 × NX + 1)` columns and `(256 × NZ + 1)` rows. X increases across each row. Rows follow increasing Z. The height input contains unsigned little-endian 16-bit values. The optional albedo input contains one sRGB triple per sample in RGB order.

Run this example in an empty directory. It creates two adjacent cells with a level surface at 12 m.

```sh
python3 - <<'PY'
from pathlib import Path
Path("grid.r16").write_bytes(bytes(2 * 513 * 257))
row = bytes([165, 136, 89]) * 257 + bytes([111, 133, 79]) * 256
Path("grid.rgb").write_bytes(row * 257)
PY
genos-terrain-view pack grid.r16 plain.terrain --cells 2 1 --origin -1 0 \
  --height-m 12 120 --albedo grid.rgb
genos-terrain-view metrics plain.terrain
genos-terrain-view dump plain.terrain 0 0
genos-terrain-view sample plain.terrain -1 0 255.5 40
```

`pack` requires a new output path. The origin identifies the first cell. The two heights map sample values 0 and 65535 to meters.

| Probe | Result for this example |
| --- | --- |
| `metrics FILE` validates the header and file length. | 660554 bytes, including two cells of 330245 bytes each. |
| `dump FILE X Z` reports the cell offset, size, hash and height range. | Cell (0, 0) starts at byte 330309. |
| `sample FILE X Z LOCAL_X LOCAL_Z` accepts local coordinates from 0 through 256. | Bilinear height 12 m and nearest color `[165, 136, 89]`. Without albedo the color is `null`. |

### Open the terrain in the editor

Save this file as `plain.scene` beside `plain.terrain`.

```text
name terrain-example
kind terrain
terrain plain.terrain
checkpoint start 0 95 190 look 0 12 128
check start mean 5
sun 1 -0.68 -0.5 3.8 3.25 2.75
sky 0.38 0.58 0.89
```

Run `GENOS_SCENES="$PWD" genos-editor --scene terrain-example`. The first checkpoint shows brown ground on the left and green ground on the right. Terrain paths resolve from the directory of the scene file.

| Scene line | Effect |
| --- | --- |
| `terrain PATH` | Loads a source at all camera heights. Repeat for adjacent sources. |
| `terrain-level LOW HIGH OFFSET PATH` | Selects the source when `LOW ≤ camera Y < HIGH`. Adds `OFFSET` to decoded heights. All three values use meters. |
| `terrain-spacing METERS` | Sets one positive horizontal spacing for the whole scene. The default is 1 m. |
| `terrain-detail PATH` | Supplies one shared detail texture. The shader combines triplanar samples at several scales with world-space noise. |
| `terrain-model PATH` | Adds a resident glTF model in world meters. Repeat for more models. Models stay visible across floor changes. |

For a second floor, copy `plain.terrain` to `lower.terrain`. Replace the `terrain` line with these lines.

```text
terrain-level -50 10000 0 plain.terrain
terrain-level -500 -50 -120 lower.terrain
```

At camera Y = −50 m the editor selects the upper floor at 12 m. At camera Y = −51 m it selects the lower floor at −108 m. The loader rejects sources that overlap in both cell coordinates and camera height.

For a coarse survey, `terrain-spacing 19.53125` makes each cell 5 km wide. A 16 × 16 grid then spans 80 × 80 km. The CLI reads file units. Divide a world distance from the cell corner by the scene spacing before a local sample query.

## Code

[genos-terrain](../../crates/terrain/src/lib.rs) exposes `pack`, `pack_with_albedo`, `Terrain::open`, `Terrain::offset` and `Terrain::load_cell`. The [debug binary](../../debug/terrain/src/main.rs) calls the same functions. The [scene parser](../../debug/scene-lib/src/lib.rs) reads the source list and spacing.

### Version 1 file layout

The [header](../../crates/terrain/src/header.rs) occupies 64 bytes. All numeric fields use little-endian order.

| Byte offset | Type | Meaning |
| --- | --- | --- |
| 0 | 8 bytes | Magic `GENTERR` followed by a zero byte |
| 8, 12 | u32 each | Version 1, payload offset 64 |
| 16, 20 | i32 each | First cell X and Z (`ox`, `oz`) |
| 24, 28 | u32 each | Cell counts `nx` and `nz` |
| 32, 36 | u32 each | File cell width 256 m, sample spacing 1 m |
| 40, 44 | f32 each | Minimum and maximum heights in meters |
| 48 | u32 | Height encoding 1, unsigned normalized 16-bit |
| 52 | u32 | Cell stride in bytes, 132098 without albedo or 330245 with albedo |
| 56 | u32 | Albedo encoding 0 for absent or 1 for RGB8 sRGB |
| 60 | u32 | Reserved, zero |

Each cell starts with a 257 × 257 height plane. The optional RGB plane follows it. Both cells and samples use X as the fastest axis. For an in-range cell, the reader uses 64-bit file offsets.

```text
index = (z - oz) * nx + (x - ox)
offset = 64 + index * stride
file_bytes = 64 + nx * nz * stride
```

### Camera residency

The [scene program](../../crates/scene-program/src/terrain.rs) loads the first window synchronously. One background worker handles subsequent requests. The editor keeps the previous view until a matching batch arrives. It discards stale batches and reuses resident samples when detail changes. The log reports loaded, evicted and resident counts.

The window covers up to 5 × 5 cells. The inner 3 × 3 uses every sample. The outer ring uses every fourth sample inside each patch. Each cell has 16 separately culled patches of 64 × 64 intervals. All patch edges retain every sample to prevent cracks.

The far plane is 448 times the scene spacing. At 1 m spacing it reaches 448 m. At 19.53125 m it reaches 8750 m.

Terrain scenes raise the [renderer budget](../../crates/render/src/budget.rs) for frame admission from 64 MiB to 384 MiB. The renderer allocates on demand. An exhausted budget can omit whole patches even when all cells are resident. Check a low, wide view as well as the cell counts.

## Limits

This first pass covers raster display. The editor has no terrain collision, shared [world streaming](world-streaming.md), distant tile pyramid, terrain brush or runtime deformation. The cascade reference cannot trace terrain. Separate files need matching edge samples. A large camera jump can expose missing ground until the worker finishes.

The [world plan](world/plan.md) covers terrain tools in W5 and W9. Planned work includes a heightfield collider, deterministic erosion, undoable edits, material layers, biome rules and [foliage](foliage.md). The [rendering plan](rendering/extras-plan.md) describes distant detail. Use meshes for caves and overhangs.

## Networking

The current stream runs locally. The [networking plan](core-networking/plan.md) guides future game use.

- **Replicated state.** Peers will compare terrain content hashes per cell.
- **Authority.** The server will own terrain changes.
- **Prediction and rollback.** Neither applies to the local display.
- **Determinism.** Peers will compare cooked data. Camera residency can differ.
- **Headless server.** The server will need height samples and colliders for resident cells. It can omit materials.

## Decisions

- [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md) proposes shared world cells. The scene spacing affects terrain only.
- [ADR 0050](../adr/0050-gpu-driven-rendering.md) proposes GPU culling.
- [ADR 0012](../adr/0012-gi.md) keeps stored light independent of the camera.
