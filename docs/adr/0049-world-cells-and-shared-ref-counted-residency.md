# 0049: World cells and shared, reference-counted residency

Status: **Proposed** (11 Dec 2026) until this PR merges. **Accepted by Anthony 2026-12-11**: 256 m world cells (decision 1), the name "world cell" shared with the lighting cache (with a disambiguation note), and a loading state after a teleport. The rest is proposed. Plan: [world plan](../systems/world/plan.md) phase W2. Record: [world streaming](../systems/world-streaming.md).

## Context

A scene today is one file that loads whole. [ADR 0020](0020-asset-pipeline-import-cook-stream.md) and [ADR 0035](0035-cooked-package-runtime-load.md) give a hashed cook, an async load, and texture page streaming under one VRAM budget (#77). The [asset plan](../systems/assets/plan.md) adds cluster pages and a relevancy set. There is no unit of the world that loads and unloads on its own. A 16 km × 16 km world does not fit in memory, and many places in it use the same assets.

**Name.** The streaming unit is a **world cell**. The [lighting glossary](../lighting/GLOSSARY.md) also uses "world cell" for a cell of the surface light cache. Anthony decided on 11 Dec 2026 that the two systems share the word. The glossary and `CONTEXT.md` carry a note: "world cell (streaming)" against "world cell (lighting cache)". Lighting text writes the qualifier. "Chunk" is a fracture term and "tile" is a navigation term, so they are not used.

## Decision

1. **World cells.** The world is a grid of square world cells on the XZ plane, `cell_size_m` = 256 m by default. A 16 km map is 64 × 64 = 4 096 cells. A cell index is `(i32, i32)`. The cell's origin is `index * cell_size_m` from the map corner ([ADR 0048](0048-64-bit-world-positions-camera-relative-rendering.md)).
2. **A cell owns what its pivot is in.** A placed object belongs to the cell that holds its pivot. The cell's bounds grow to hold the object's bounds (a loose cell). An object larger than `cell_size_m` (a bridge, a long road) belongs to a coarser level of the far stand-in tree (decision 8).
3. **A cell file.** The cooked cell (`.gcell`) holds: the placed objects as asset references and `f32` transforms relative to the cell origin, the terrain tile reference, navigation tile references, collider references, foliage sets, audio occluders, and reserved, versioned sections for water, splines, and weather. The authoring source is text (`world/<name>/cells/<x>_<z>.cell`) that an agent edits and a diff reads.
4. **One copy of each asset.** The residency table is keyed by `AssetId` (the cook's SHA-256). A load request for an `AssetId` that is already resident or loading returns the same handle. A cell holds an `AssetHandle`. A handle clone increments the asset's reference count. A handle drop decrements it. Two cells that use the same rock share one resident rock.
5. **Unused is not unloaded.** An asset whose count reaches zero moves to the **residency cache** with its last-used tick. It stays resident and can be reused at no cost. It is evicted only when a CPU or VRAM budget would be exceeded, least recently used first, lowest priority first. An asset with a count above zero is never evicted. When the budget cannot hold every referenced asset, the lowest-priority *cells* drop to a coarser stage (decision 7) and release their handles.
6. **Budgets.** `cpu_budget_mb` (decoded data in main memory) and the existing `VramBudget` (`VK_EXT_memory_budget`, textures and geometry share it, [ADR 0020](0020-asset-pipeline-import-cook-stream.md) decision 3). An upload cap per frame (`upload_mb_per_frame`) and a main-thread cap per frame (`frame_ms`) bound the hitch.
7. **Stages, priority, hysteresis.** Each cell moves through `Unloaded → Requested → Loading → Sim → Render`. `Sim` holds collision, navigation, and gameplay data. `Render` adds draw data. The priority of a cell is its distance to the nearest viewpoint (the camera, or each view body on the server), reduced for a cell ahead of the viewpoint's velocity (a look-ahead of `lookahead_s` seconds) and for a cell in the view cone. A cell enters a stage inside `radius_m` and leaves it only outside `radius_m + hysteresis_m`, and only after `min_resident_s`. Pinned cells (gameplay, a script request) never leave. A teleport, or any jump past the look-ahead, shows a **loading state** until the cells inside `radius_m` reach `Render` (accepted by Anthony 2026-12-11).
8. **Far stand-ins.** A quadtree over the cells holds a **far stand-in** for each node: a merged, simplified mesh with a baked material (2 × 2 cells at level 1, 4 × 4 at level 2, …). A node that is far away draws its stand-in instead of its cells. The cook builds stand-ins. They are assets with an `AssetId` like any other ([ADR 0050](0050-gpu-driven-rendering.md)).
9. **Threads.** File reads run on the pumped `genos-asset-io` thread. Decode runs as Slack jobs ([ADR 0031](0031-job-system.md)). The frame thread does only the stage change and the GPU upload record, inside `frame_ms`. No frame waits on IO.
10. **The relevancy set gates the client.** A client streams only the cells and assets in its relevancy set ([asset plan](../systems/assets/plan.md), [core-networking plan](../systems/core-networking/plan.md)). The server's residency is the union of its connections' interest cells.

## Rejected

- **One copy per cell.** It is simpler, but memory grows with the number of cells that use an asset, and a cell border shows two loads of one mesh.
- **Free at reference count zero.** A camera that moves back and forth across a cell border would reload the same assets every crossing.
- **Load by distance only, without hysteresis.** It thrashes at the border.
- **Unreal World Partition's runtime hash as a copy.** The ideas are the same (a grid, loading ranges, HLOD). The data layout and the editor stay ours.
- **Camera-centred clipmap streaming for world data.** Clipmaps suit textures. Cells are world-anchored, so a stored cell never depends on the camera.

## Consequences

- `crates/load` gains the residency table and `AssetHandle`. The texture page streamer (#77) and the cluster page table stay. They stream the pages of a resident asset by the camera.
- [ADR 0035](0035-cooked-package-runtime-load.md) keeps one colour atlas. A world with many materials needs bindless texture arrays or atlas pages. That is a renderer change in [ADR 0050](0050-gpu-driven-rendering.md). It is named here because streaming exposes it.
- Lighting reads only resident geometry. A cell that leaves `Render` removes its instances from the tracer. The lighting cache keys stay valid, because they are world-anchored.

## Exit tests

- 100 cells that all reference one `AssetId`: `asset_copies_max == 1`.
- A camera that oscillates ±10 m across a cell border for 60 s: zero loads after the first crossing.
- A fly-through at 50 m/s across the 16 km diagonal (and at 300 m/s on High): the frame thread's streaming work is ≤ `frame_ms` (0.5 ms) on every frame. No cell inside `radius_m` is below `Render` for more than 1 s.
- Resident bytes stay ≤ the CPU and VRAM budgets on every frame.
- An asset with a count above zero is never evicted (`evicted_referenced == 0`).

## Networking

- Replicated state: none from this system. Interest (by world cell) comes from the core-networking plan. Relevancy (`AssetId`s) comes from the asset plan.
- Authority: the server decides interest. Each peer decides its own residency.
- Prediction / rollback: none. A rollback does not unload.
- Determinism: the request order is a pure function of the viewpoints, the resident set, and the budgets, sorted by cell index for ties. Two runs with the same inputs request the same cells in the same order.
- Headless server: `LoadProfile::Sim`. Cells stop at the `Sim` stage. No VRAM budget.

## References

- Unreal Engine 5, "World Partition" and "Hierarchical Level of Detail" documentation.
- Brian Karis, "A Deep Dive into Nanite Virtualized Geometry", SIGGRAPH 2021 (cluster pages; the hierarchy stays resident).
- J. M. P. van Waveren, "id Tech 5 Challenges: From Texture Virtualization to Massive Parallelization", SIGGRAPH 2009 (page residency and feedback).
- Ka Chen, "Adaptive Virtual Texture Rendering in Far Cry 4", GDC 2015.
- [Asset plan](../systems/assets/plan.md) steps 14, 15, and 20.
