# Navigation (design)

Status: proposed, 10 Nov 2026. Owner: Engine. Stages N1 and N2 are in `genos-nav`: one tile bakes, and A* with a funnel searches across border portals. The ADR is still proposed.

The decision is [ADR 0043](../adr/0043-navigation-planners.md). This file is the system note. The bake, the planner trait, the research, the budgets, and the stages live in the ADR. When a stage changes a goal, an intent, a game use, or a limit, that stage edits this file.

Binds to [ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md), the [job system](job-system.md) and the [scene ECS](ecs-scene.md) (ADR 0031 and ADR 0032, [PR #131](https://github.com/AnthonyPoschen/genos-engine/pull/131)), ADR 0040 ([PR #176](https://github.com/AnthonyPoschen/genos-engine/pull/176)), ADR 0042 ([PR #214](https://github.com/AnthonyPoschen/genos-engine/pull/214)), [the agent rubric](../agent-rubric.md), and [the settings principles](../engine/settings-principles.md). ADR 0031, ADR 0032, ADR 0040, and ADR 0042 are proposed and are not on `master` yet.

## Goal

Compute a path for an agent on a navigation mesh or on a sparse volume graph, follow it, and steer around neighbors, inside a fixed expansion budget. The authority runtime is the only writer of that path.

## Intent

- One representation, several planners behind one trait. The default planner is A* with a funnel. Further planners arrive as later stages of ADR 0043.
- The baked mesh is integer millimetres. Two bakes of the same geometry and the same agent profile match bytes.
- The slice counts expanded nodes, in scene-handle order. A clock does not choose the corridor.
- A player runtime follows the replicated navigation intent. It does not run a planner for a remote agent.
- A learned heuristic stays refused until ADR 0043's five conditions all hold.

## Code

The crate is `crates/nav`, package `genos-nav`. It is listed in [Architecture](../architecture.md). `[lints] workspace = true`. It does not call Vulkan.

N1 bakes one 32 m tile. `TileSlot::bake` and `NavMesh::bake` read `BakeInput`: an `AgentProfile`, a tile index, the Y origin, and solid boxes whose maximum is exclusive. The published `NavTile` stores vertices as millimetres and convex polygons of three to six vertices. `TileSlot::tile_hash` is the FNV-1a 64 of those millimetre bytes. `TileSlot::poly_cap` and `NavMesh::poly_cap` count bakes that would exceed 256 polygons; the previous tile stays. `TileSlot::source_was_simplified` stays 0, because the boxes are the input.

The heightfield keeps a border of `radius + 1` cells. Erosion and the outer ledge fall in that border. A floor that stops at the tile edge still bakes the N1 interior. A floor that continues into the neighbour leaves a border portal: the contour edge on the shared side. `NavMesh` links portals whose intervals overlap, including a T-junction, and links polygon edges inside a tile the same way. A border portal is not an off-mesh link.

N2 searches that graph. `AStarFunnel` implements `Planner`. `NavGraph::Ground` runs A*; `NavGraph::Volume` returns `SearchStep::Unsupported` and increments `AStarFunnel::unsupported` (`nav.planner_unsupported`). Edge cost is `ceil` of the 3D millimetre length between centroids (`edge_cost_mm`). The heuristic is `floor` of the same length. The open set pops lower `f`, then lower `g`, then lower node id. Neighbour ids are sorted. The funnel pulls the corridor in XZ with `i64` cross products. A kept corner uses that portal vertex's height, not the start height. `Budget.expansions_left` counts popped nodes; a spent budget returns `SearchStep::Running` and the next call with the same query resumes. `AStarFunnel::scratch_grew` is false on a warm query after `recycle` put the previous corridor's buffers back. `AStarFunnel::recycle` is the probe for that scratch.

Span order is +X then +Z. A region id is the 1-based compact-span index of the span that opened the region. Polygon order is (minimum vertex x, minimum vertex z, region id). Node order is (tile x, tile z, polygon index).

## Game use

A game can bake tiles for `walker_human`, `walker_large`, or `ground_vehicle` and ask `AStarFunnel` for a corridor across those tiles. Later calls are: read the wish the avoidance step wrote, and read `NavIntent` for the replicator. A game sets `PlannerSelect` on the archetype. The default is `AStarFunnel`. A game does not link Recast, and it does not run its own search on the mesh.

## Limits

No dirty-tile rebuild, no off-mesh link, no avoidance, no debug binary, and no replicated field. A search does not allocate on the scratch after the caller recycles the previous corridor; the returned corridor is the result buffer. ADR 0040 still has no vehicle in `step`. A ground vehicle's wish has nowhere to land until that payload exists. Sea has no mesh. The learned planner id is specified and refused. A flying query returns `Unsupported` until stage N14.

The Low ceilings, as layout and as owner's-PC targets, are in ADR 0043: 3.0 ms for one fixture tile, 0.50 ms for the query slice, 0.40 ms avoidance at 200 agents, 1.20 ms avoidance at 1000 agents, and 48 MiB resident for a 1 km² world with two profiles at the polygon cap.

## Networking

The implementing commit copies these lines if it changes them. ADR 0042 owns the socket and the snapshot codec. N9 only packs the bytes.

- Replicated state: `NavIntent` (goal in millimetres, generation, next corner in millimetres), sent when it changes, and omitted when the change tick is clear. The mesh and the planner stay on the authority.
- Authority: the authority runtime, including a listen-server, runs the planners. Clients do not accept one another's corridors.
- Prediction / rollback: a remote agent extrapolates toward the last corner for at most 3 ticks, then holds. It does not search. The pose residual corrects it.
- Determinism: serial tick, expansion quanta, integer millimetres, scene-handle order. Two runs in one process match corridor bytes. The wire compares the quantized intent.
- Headless server: the same bake and the same planners. No window and no Vulkan device.

## Decisions

- [ADR 0043](../adr/0043-navigation-planners.md). Proposed. The search recommendation, the trait, and the stages.
