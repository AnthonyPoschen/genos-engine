# World streaming

Shared world streaming remains planned for [phase W2](world/plan.md). [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md) proposes the residency model. Anthony accepted the 256 m world cell on 11 Dec 2026.

[Terrain](terrain.md#camera-residency) already streams heightfields through a separate camera window. Scene spacing changes only the terrain grid. For placed models, [scenery residency](terrain.md#scenery-residency) streams dense draw arrays independently of the ground.

## Goal

A game can ship a 16 km × 16 km world that loads and unloads in world cells as the camera, or each player on a server, moves. No frame waits on a load. Each asset is resident once, however many cells use it.

## Intent

- The world is a grid of square **world cells** (256 m by default). A cell owns the objects whose pivot is in it. A cell's bounds grow to hold those objects.
- Residency is keyed by `AssetId`. One `AssetId` has one resident copy. A cell holds `AssetHandle`s; the count decides when an asset is unused.
- An unused asset stays in the **residency cache** until a budget needs its bytes. A referenced asset is never evicted.
- A cell moves through `Unloaded → Requested → Loading → Sim → Render`. Priority is distance to the nearest viewpoint, with a velocity look-ahead and the view cone. A cell leaves a stage only outside the radius plus the hysteresis and after the minimum resident time.
- IO is on the `genos-asset-io` pumped thread. Decode is Slack jobs. The frame thread does stage changes and upload records inside `frame_ms`.
- The client streams only its relevancy set. The server streams the union of its connections' interest cells.
- The request order is a pure function of the viewpoints, the resident set, and the budgets.

## Code

The terrain stream implements distance-based scenery residency in `crates/scene-program/src/terrain/scenery.rs`. Still planned: the residency table and `AssetHandle` in `crates/load`, the cell cook (`.cell` source, `.gcell` output) in `crates/cook`, the world type in `crates/scene`, and `debug/world` (`genos-world-view`).

## Game use

Planned: `World::open(path)`, `World::set_viewpoints(&[WorldPos])`, `World::pin_cell(index)`, `World::cell_stage(index)`, and the `world_ready(radius)` check a game calls before it drops a loading screen.

## Limits

The current stream builds a temporary cache during import. The persistent cell file format and the archive layout are open. A teleport shows a loading state until the cells inside the render radius are ready (accepted by Anthony 2026-12-11). Texture pages (#77) and cluster pages stream inside a resident asset by the camera; they are not replaced.

## Networking

- Replicated state: none. Interest by world cell is the core-networking plan's. Relevancy is the asset plan's.
- Authority: the server decides interest. Each peer decides its own residency.
- Prediction / rollback: none. A rollback does not unload.
- Determinism: the request order is a pure function of its inputs, ties broken by cell index.
- Headless server: `LoadProfile::Sim`. Cells stop at `Sim`. No VRAM budget.

## Decisions

- [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md) (proposed): world cells and shared, reference-counted residency.
- [ADR 0048](../adr/0048-64-bit-world-positions-camera-relative-rendering.md) (proposed): `f64` world positions; the cell index is integer.
- [ADR 0020](../adr/0020-asset-pipeline-import-cook-stream.md) and [ADR 0035](../adr/0035-cooked-package-runtime-load.md): the cook and the async load.
- [ADR 0031](../adr/0031-job-system.md): Slack decode jobs.
