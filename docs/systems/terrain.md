# Terrain

Status: design stub (11 Dec 2026). Nothing is built. Plan: [world plan](world/plan.md) phase W5 (runtime and MCP tools) and W9 (editor surfaces). Earlier design: [rendering extras plan](rendering/extras-plan.md) Terrain and step 11.

## Goal

A game can have a 16 km × 16 km terrain that an agent or an author sculpts, erodes, and paints. It streams with the world cells, draws with LOD to the horizon, collides as a heightfield, and blends PBR layers by rules and biomes.

## Intent

- Heights are 16-bit. The spacing starts at one sample per metre; W5's first step measures 0.5 m, 1 m, and 2 m and keeps the winner (Anthony, 11 Dec 2026: try 1 m and measure). At 1 m, there is one 257 × 257 tile per world cell with a shared border row, plus a mip pyramid of tiles for far levels.
- LOD is a world-anchored quadtree of cooked levels with locked borders. The camera selects levels and residency. It does not move vertices or change texel size (lighting rule S57; the extras plan keeps clipmaps as a deviation).
- A terrain layer is a PBR material (base colour, normal, ORM, height). A texel stores 4 to 8 layer weights. Rules (slope, height, curvature, noise, biome mask) make the weights. Painted overrides win over rules. The blend is height-based, triplanar on steep slopes, with stochastic tiling.
- A biome is a named rule set: layers, foliage scatter, wind exposure, and an audio reverb preset.
- Every edit (a brush, erosion, a paint stroke, a rule change) is a journaled, undoable command on the source tiles. Erosion is deterministic for its seed.
- Caves and overhangs are meshes placed in cells, not terrain.

## Code

Not built. Planned: `crates/terrain` (`genos-terrain`): tiles, LOD selection, rules, brushes, erosion. A heightfield shape in `crates/physics`. A terrain draw and material blend in `crates/render`. A tile cook in `crates/cook`. The debug binary is `debug/terrain` (`genos-terrain-view`).

## Game use

Planned: `Terrain::height_at(x, z)`, `normal_at`, `layer_weights_at`, `biome_at`, and a crater notice (`deform(centre, radius, depth)`) that the server sends. Runtime deformation is supported in the code paths and the data format, but it is **not a tested or committed feature** yet (Anthony, 11 Dec 2026). MCP: `terrain.sculpt`, `terrain.erode`, `terrain.paint_layer`, `terrain.set_rule`, `terrain.sample`, `get_terrain_settings`, `set_terrain_settings`.

## Limits

Everything. Open: the runtime virtual texture fallback, the 0.25 m detail layer, the tracer's heightfield path (world plan W6), and water and road interaction (W10).

## Networking

- Replicated state: the terrain content hash per cell. A runtime deformation is a notice (centre, radius, depth, tick); supported in the format, not a committed feature.
- Authority: the server.
- Prediction / rollback: none.
- Determinism: brushes and erosion are deterministic in one process for the same inputs and seed. The cooked tile hash is the shared check.
- Headless server: height tiles and colliders for resident cells. No materials.

## Decisions

- [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md) (proposed): tiles stream with world cells.
- [ADR 0050](../adr/0050-gpu-driven-rendering.md) (proposed): GPU culling and, later, the cluster DAG for tiles.
- [ADR 0012](../adr/0012-gi.md): stored light does not depend on the camera.
