# World plan: a 16 km streamed world

Status: **proposed** (11 Dec 2026). Anthony answered the plan questions on 11 Dec 2026; [Decisions recorded](#decisions-recorded-11-dec-2026) lists them. This is a plan. It is not a system record. Each phase edits the matching record when it changes a goal, an intent, a game use, or a limit. Anthony Poschen reviews the plan and the three ADRs before any phase starts.

## Goal

A game can ship one 16 km × 16 km world that streams as the player moves. It has sculpted, eroded, and painted terrain, forests and grass that move in the wind, a sky and a sun that follow the time of day, and lighting to the horizon. The lighting keeps its accuracy near the camera and costs less per frame than today, with coarseness that grows with distance by a measured curve (phase W6, the centre of this plan). Physics, navigation, and audio work everywhere on the map. A headless server simulates the same world for many clients. Water, roads, and weather have reserved data so they can be added without a format break.

## Where the engine is today

The engine is built around rooms. These facts were checked on master `560d9615`.

| Area | Today | Limit for the world |
|---|---|---|
| Positions | `f32` everywhere. Only the physics orbit has `f64` (`WidePos`) and `World::shift_origin`. | 1 to 2 mm steps at 8 to 16 km. |
| View | `CAMERA_FAR = 200 m` (`crates/scene/src/camera.rs`). | No horizon. |
| Objects | `MAX_OBJECTS = 8192` (`crates/render/src/pack.rs`). One draw per object. CPU frustum test. CPU LOD pick. | No forests. |
| World data | One scene file loads whole. No world cells. | No 16 km map. |
| Terrain | A displacement grid in `DrawKind::Shader`. No terrain system. | — |
| Lighting | Mesh SDF tracer, surface light cache keyed by world cells around the eye, reach about 64 m. No far field. Flat `Scene::sky`. Sun clock exists. | Dark or flat past 64 m. |
| Networking | No code. The plan did not exist until [core-networking](../core-networking/plan.md). | — |

## Decisions this plan proposes

- [ADR 0048](../../adr/0048-64-bit-world-positions-camera-relative-rendering.md): `f64` world positions, camera-relative `f32` on the GPU, world-anchored lighting keys.
- [ADR 0049](../../adr/0049-world-cells-and-shared-ref-counted-residency.md): 256 m world cells, one copy of each asset with a reference count, a residency cache, budgets, priority, and hysteresis.
- [ADR 0050](../../adr/0050-gpu-driven-rendering.md): GPU culling with a two-pass depth pyramid, indirect draws by bin, bindless materials, far stand-ins, reversed-Z with an infinite far plane.

## Decisions recorded (11 Dec 2026)

Anthony answered these. The ADRs stay "proposed" until this PR merges, and record the accepted parts.

1. **Positions.** ADR 0048 is accepted, including the supersession of Math's "positions stay `f32`" and ADR 0040 decision 8. The wire must be lossless: `i32` millimetres is rejected. The client holds the server's exact bits (cell index plus a 2⁻¹⁶ m fixed-point offset, delta-encoded; [core-networking](../core-networking/plan.md#positions-on-the-wire-lossless)).
2. **Cells.** 256 m is accepted. The streaming unit keeps the name **world cell**, shared with the lighting cache's world cell; the glossary and `CONTEXT.md` carry the disambiguation. A teleport shows a loading state.
3. **Rendering tiers.** Mesh shaders and a software rasterizer are allowed as higher tiers with the indirect-draw path as the fallback; the GTX 1060 and RX 580 run with features off or at lower quality (ADR 0050 decision 5). Bindless materials are accepted.
4. **Networking.** 128 players per dedicated server. 60 Hz tick, 30 Hz snapshots. PR #14's open decisions wait. Dedicated servers and peer-to-peer (a listen-server host, hole punching, relay) both work.
5. **Terrain.** Try 1 m heights and measure (W5). Runtime deformation is supported in the code paths and the data format, but it is not a tested or committed feature yet.
6. **The sun always moves.** Real, continuous time of day. Nothing may assume a still sun or bake one time. W6 bounds the relight cost by the sun's angular speed.
7. **Schedule.** Networking runs in parallel with W1 and W2, not strictly first. World work starts now, alongside the soldier work.

## Conflicts with earlier decisions

The plan names each conflict. It does not override any ADR in silence.

1. **`f32` positions.** [ADR 0040](../../adr/0040-vehicle-domains.md) decision 8 ("a wide position for every body stays out"), [Math](../math.md) ("positions stay `f32`"), and the **Wide position** entry in `CONTEXT.md`. Superseded by ADR 0048 (accepted by Anthony 2026-12-11); each file now carries a note.
2. **"World cell" in two systems.** The [glossary](../../lighting/GLOSSARY.md) uses it for a cell of the surface light cache. By Anthony's decision the streaming unit also is a **world cell**. Lighting text writes "world cell (streaming)" when it means the 256 m cell.
3. **One colour atlas.** [ADR 0035](../../adr/0035-cooked-package-runtime-load.md) decision 4. A streamed world needs bindless texture arrays. ADR 0050 decision 4 (bindless, accepted by Anthony 2026-12-11) replaces the atlas on the streamed path.
4. **Foliage wind as a vertex function of time** ([extras plan](../rendering/extras-plan.md), Foliage). The user asked for trees with a bone hierarchy pushed by a wind field. Phase W7 extends that section: grass keeps a vertex function (of the wind field, not only of time), and trees gain bones.
5. **Networking waits.** `docs/architecture.md` and the rubric say "gameplay networking waits". The user decided to start it. The plan is written now. The text in those files changes when Anthony accepts the core-networking plan.
6. **Names in the UI plan and closed PR #14** (`EntityId`, `InputCommand`, "authority runtime"). The core-networking plan locks `NetId`, `InputFrame`, server, and client, as the physics, ECS, and asset plans already use.
7. **Physics plan wire row.** It sends `i32` millimetres relative to `World::origin` and 20 Hz snapshots. The core-networking plan replaces both (lossless `NetPos`, 30 Hz).
8. **A still sky.** The [extras plan](../rendering/extras-plan.md) step 12 rebuilds the sky LUTs only when the parameters change, so "a still sky is a stable scene key". With a sun that always moves, the sky-view LUT rebuilds every frame (it is small). The transmittance and multi-scattering LUTs still rebuild only when the atmosphere changes.
9. **Geometry LOD stage 3** (mesh shaders) was a deviation from ADR 0012's non-goals awaiting a ruling. ADR 0050's tiers are that ruling.

No conflict with [ADR 0012](../../adr/0012-gi.md) is proposed. GI v1 stays removed. Every far-field piece in phase W6 is world-anchored, not a camera-centred clipmap, and traced shadows stay the shadow method.

## Phases

The order is the dependency order. A phase starts when the phases it needs have met their exit tests. W0 (networking) runs in parallel with W1 and W2; it does not gate them. Only its steps N8 and N13 wait for W2. The world work starts now, alongside the soldier work.

| Phase | Name | Needs | New debug binary | Issue |
|---|---|---|---|---|
| W0 | Core networking | — (parallel with W1, W2; N8 and N13 need W2) | `debug/networking` | [#578](https://github.com/AnthonyPoschen/genos-engine/issues/578) |
| W1 | 64-bit world positions | — | extends `debug/physics`, adds `debug/world` | [#579](https://github.com/AnthonyPoschen/genos-engine/issues/579) |
| W2 | World cells and shared residency | W1 | `debug/world` | [#580](https://github.com/AnthonyPoschen/genos-engine/issues/580) |
| W3 | GPU-driven culling, instancing, LOD | W2 | `debug/geometry` | [#581](https://github.com/AnthonyPoschen/genos-engine/issues/581) |
| W4 | View distance and far stand-ins | W3 | `debug/geometry` | [#582](https://github.com/AnthonyPoschen/genos-engine/issues/582) |
| W5 | Terrain | W2, W3 | `debug/terrain` | [#583](https://github.com/AnthonyPoschen/genos-engine/issues/583) |
| W6 | Large-scale lighting | W4, W5 | `debug/lighting` | [#584](https://github.com/AnthonyPoschen/genos-engine/issues/584) |
| W7 | Foliage and wind | W3, W5 | `debug/foliage` | [#585](https://github.com/AnthonyPoschen/genos-engine/issues/585) |
| W8 | Physics, navigation, and audio at scale | W2, W5 | `debug/physics`, `debug/navigation`, `debug/audio` | [#586](https://github.com/AnthonyPoschen/genos-engine/issues/586) |
| W9 | Editor world tools | W5, W7 | `debug/editor` | [#587](https://github.com/AnthonyPoschen/genos-engine/issues/587) |
| W10 | Water, roads, and weather hooks | W2, W5 | — (data only) | [#588](https://github.com/AnthonyPoschen/genos-engine/issues/588) |

Each phase below has the same parts: goal, systems, networking (the five lines), debug binary and probes, settings, exit tests, and risks. Exit tests marked *owner* run on zanven-pc (RTX 4070) or the GTX 1060-class floor. Lavapipe checks correctness only.

### W0. Core networking

**Goal.** Steps N1 to N13 of the [core-networking plan](../core-networking/plan.md): the tick, `NetId`, `InputFrame`, the snapshot delta, a seeded lossy link, prediction and replay of the owned body, interpolation, interest by world cell, the byte budget, the UDP edge, and the headless server.

**Systems.** New `genos-net`, `genos-server`. Touches `genos-ecs` (dirty ticks), `genos-physics` (owned-body replay), `genos-jobs` (serial tick).

**Networking.** The plan's own five lines.

**Debug and probes.** `debug/networking` (`genos-net-view`): one server and N clients in one process. Probes: `net_metrics` (prediction error, rollbacks, bytes per snapshot, deferred records, interest enter and leave, tick time, RTT, loss), `net_dump`, `net_snapshot`, `net_restore`, view mode `interest`.

**Settings.** `NetSettings` (see the plan).

**Exit tests.** The plan's exit tests: 64 clients and 10 000 entities at 100 ms and 2 % loss with p99 prediction error ≤ 50 mm; ≤ 80 KB/s per connection; no pop inside a class distance on a corner-to-corner walk.

**Risks.** N8 and N13 need the world cell index from W2. The open decisions from PR #14 (replay, mods, lockdown) can change the datagram. Keep the datagram versioned from N3.

### W1. 64-bit world positions

**Goal.** ADR 0048: `WorldPos` (`f64`) in the scene, the ECS root transform, physics bodies, and Rhai. Camera-relative `f32` upload. World-anchored lighting keys from the camera's integer cell.

**Systems.** `genos-math` (`DVec3`), `genos-scene` (camera, `Position`), `genos-ecs` (root transform column), `genos-physics` (body position, local-frame solve), `genos-render` (upload, `scene_ubo` camera cell), lighting shaders (key rebuild), `genos-mcp` (JSON stays decimal metres).

**Networking.**
- Replicated state: the snapped `f64` position, lossless: world cell index plus a 2⁻¹⁶ m fixed-point offset, delta-encoded.
- Authority: the server's `f64` position.
- Prediction / rollback: the owned body predicts in `f64`, snapped like the server.
- Determinism: same-process; clients hold the server's bits for every replicated position.
- Headless server: `f64` positions, no GPU narrowing.

**Debug and probes.** `debug/world` scene `far_corner` (a room copied to (16 000, 0, 16 000)). Probes: `world_precision` (the largest narrowing error of the frame, in µm, and the object it came from), `physics_metrics.local_frame_resets`, lighting `cache_key_changes` for a still surface while the camera moves. View mode `precision` (a heat map of narrowing error).

**Settings.** None new. `map_origin` is content in the world file.

**Exit tests.** ADR 0048's four tests: < 1 µm eye-space deviation at 16 km; a 0.05 m/s slide at 16 km within 1 µm of the origin run; one cache key from 1 000 camera positions; a snapped position survives the wire with the same `f64` bits. The existing physics, lighting, and render tests stay green at the origin.

**Risks.** The change touches many crates. Do it in this order, one commit each: math type, scene and ECS, physics, render upload, lighting keys, scripts. Positions double in size. Measure `physics_metrics` step time before and after (budget: ≤ 10 % growth).

### W2. World cells and shared residency

**Goal.** ADR 0049: the cell grid, the `.cell` source and `.gcell` cook, the residency table keyed by `AssetId`, `AssetHandle` counts, the residency cache, budgets, stages, priority, hysteresis, and look-ahead.

**Systems.** `genos-cook` (cell cook), `genos-load` (residency table, handles), `genos-assets` (registry knows cells), `genos-scene` (a world is a set of cells), `genos-render` (resident instances), `genos-jobs` (Slack decode). New system record [world streaming](../world-streaming.md).

**Networking.** ADR 0049's five lines. Interest by world cell is core-networking step N8. Server residency is step N13.

**Debug and probes.** `debug/world` (`genos-world-view`). Scenes: `grid_16km` (generated cells with shared assets), `border_oscillate`, `flythrough`. Probes: `world_metrics` (cells per stage, requests, loads, evictions, `asset_copies_max`, `evicted_referenced`, CPU and VRAM bytes against budget, upload MB per frame, frame-thread streaming ms, p99 load latency), `cell_dump` (one cell: stage, handles, bytes, priority, why it is at that stage), `asset_dump` (count, users, cache age), `residency_snapshot` and `residency_restore`. View modes: `cells` (stage colour per cell from above), `residency` (resident and cached assets), `priority`.

**Settings.** `StreamingSettings`: `cell_size_m` (content, read-only at runtime), `render_radius_m`, `sim_radius_m`, `hysteresis_m`, `min_resident_s`, `lookahead_s`, `cpu_budget_mb`, `upload_mb_per_frame`, `frame_ms`, `cache_max_age_s`. MCP: `get_streaming_settings`, `set_streaming_settings`, `world_metrics`, `cell_dump`, `pin_cell`.

**Exit tests.** ADR 0049's tests: one copy of a shared asset; zero reloads while oscillating at a border; frame-thread streaming ≤ 0.5 ms on every frame of a 50 m/s fly-through (300 m/s on High, *owner*); resident bytes ≤ budgets; `evicted_referenced == 0`. A 16 km fly-through's p99 frame time grows ≤ 1 ms against a still camera (*owner*).

**Risks.** IO latency on a slow disk; the look-ahead hides it for a vehicle, not for a teleport (a teleport shows a loading state). Many small files: pack cells into one archive per region if file open time dominates.

### W3. GPU-driven culling, instancing, and LOD

**Goal.** ADR 0050 decisions 1 to 5: the persistent GPU scene, two-pass occlusion, GPU LOD, indirect draws by bin, bindless materials, and the capability detection and `geometry.raster_path` setting for the tiers. Tier 0 (indirect draws) is built first and is the fallback; tiers 1 to 3 (cluster DAG, mesh shaders, software raster) follow, each in its own change with a measurement and the tier-0 picture gate. This is [extras plan](../rendering/extras-plan.md) steps 8 and 9 and [geometry LOD](../geometry-lod.md) stage 1 GPU cull. The cluster DAG (stage 2) is assessed at the end of this phase with numbers, and built only if terrain or stand-ins need it.

**Systems.** `genos-render` (GPU scene, `cull.comp`, pyramid, bins), shaders, `genos-load` (bindless image table), lighting (tracer instance list as a filter of the GPU scene).

**Networking.** ADR 0050's five lines: nothing is replicated.

**Debug and probes.** `debug/geometry` (`genos-geometry-view`). Scenes: `instances_100k`, `occluder_wall`, `camera_cut`. Probes: `geom_metrics` (`instances_tested`, `instances_visible`, `draw_calls`, `tris_drawn`, `cull_ms`, `hiz_ms`, `lod_hist`, `false_negatives` against the CPU oracle), `geom_pick` (instance, LOD, mesh under a pixel). View modes: `lod`, `hiz`, `cull` (rejected by frustum, rejected by pyramid, drawn), `bins`.

**Settings.** `GeometrySettings` (the geometry LOD design's `settings.geometry`): `lod_error_px`, `lod_bias`, `fade_seconds`, `hiz`, `instance_capacity`, `cluster_lod`.

**Exit tests.** ADR 0050: ≤ 16 draw calls and ≤ 0.3 ms CPU for 100 000 instances; 0 false negatives over 600 frames with cuts; cull and pyramid ≤ 0.4 ms on the GTX 1060 at 1080p (*owner*). The lighting `gi-check` grades stay at their master values (the tracer sees the same instances).

**Risks.** The bindless change touches every material shader. The depth pyramid needs the previous frame's depth; a still frame that skips the raster must keep it. Keep the CPU path behind a setting until the GPU path matches the pictures.

### W4. View distance and far stand-ins

**Goal.** ADR 0050 decisions 6 to 8: reversed-Z with an infinite far plane, `view_distance_m` as a setting, the far stand-in quadtree, octahedral tree impostors, and a separate lighting reach.

**Systems.** `genos-render` (depth direction in every pass, projection), `genos-scene` (`ViewSettings`), `genos-cook` (stand-in build: merge, simplify, bake material, impostor atlas), fog (the froxel far slice), reflections (depth reads).

**Networking.** Nothing is replicated. The view distance is a client setting.

**Debug and probes.** `debug/geometry` scenes `zfight` (planes 5 cm apart from 1 m to 16 km), `horizon` (the 16 km grid with stand-ins). Probes: `geom_metrics.standin_nodes`, `standin_switches`, `depth_min_separation_mm` at 16 km, the pop test of geometry LOD §9. View mode `standin` (cells drawn, stand-in level per node).

**Settings.** `ViewSettings`: `view_distance_m` (default 20 000), `near_m` (0.05), `impostor_distance_m`, `standin_error_px`. `CAMERA_FAR` stays as a deprecated alias that logs a warning for one release.

**Exit tests.** No depth fighting in `zfight`. A stand-in switch changes luminance ≤ 4/255. Stand-ins for the whole 16 km map fit in ≤ 256 MB VRAM on High and ≤ 96 MB on Low. Draw cost of the full horizon ≤ 2 ms on the RTX 4070 at 1440p (*owner*).

**Risks.** Every depth consumer flips at once; the change is one commit with the gate tests of each pass. Stand-in material bakes must match the lit look at distance; compare with the `compare` reference at 1 km and 4 km.

### W5. Terrain

**Goal.** A streamed heightfield terrain, LOD'd in world space, with a heightfield collider and PBR layer materials with rule-based blending and biomes. Sculpt, erosion, and layer painting are MCP commands (agents author). The editor surfaces are W9. Record: [terrain](../terrain.md).

**Systems.** New `genos-terrain` (height tiles, LOD, rules, erosion, brushes). `genos-cook` (tile cook), `genos-render` (terrain draw, material blend), `genos-physics` (heightfield shape), lighting (terrain in the tracer as a heightfield, not as a mesh SDF), `genos-nav` (bake input), audio (occlusion input).

**Design.**
- **Heights.** Try one height sample per metre and measure it (Anthony, 11 Dec 2026). The first W5 step renders `terrain_16km` at 0.5 m, 1 m, and 2 m and records memory, cook size, draw ms, and a FLIP contact sheet at 2 m, 20 m, and 200 m eye heights; the spacing that wins becomes `TerrainSettings.sample_m` content. The starting point is one height sample per metre, 16-bit, per 256 m cell a 257 × 257 tile with a shared border row. The full map is 16 385² samples (537 MB raw). Tiles stream with their cell. A mip pyramid of tiles (1 m, 2 m, 4 m, … 256 m) gives far tiles from a few KB. Detail below 1 m comes from material height maps and an optional 0.25 m detail layer on painted areas.
- **LOD.** A world-anchored quadtree of cooked tile levels with locked borders and stitched edges. The camera selects levels and residency; it does not move vertices ([extras plan](../rendering/extras-plan.md), Terrain: clipmaps stay a deviation). When W3's cluster DAG exists, terrain tiles become DAG clusters.
- **Materials.** Up to 32 terrain layers per world, each a PBR material (base colour, normal, ORM, height). A tile stores 4 to 8 layer weights per texel (an index-weight splat). The weights come from rules (slope, height, curvature, noise, a biome mask) plus painted overrides. The blend is height-based (Mishkinis 2013) with triplanar projection on steep slopes and stochastic tiling (Heitz and Neyret 2018) against repetition. A runtime virtual texture is the fallback if the per-pixel blend is over budget.
- **Biomes.** A biome is a named rule set (layers, foliage scatter rules, wind exposure, audio reverb preset) painted as a low-resolution mask.
- **Collider.** A heightfield shape in `genos-physics`, one per resident cell, sampled from the 1 m tile.
- **Tools.** Brushes: raise, lower, smooth, flatten, ramp, noise, stamp. Erosion: hydraulic (Mei, Decaudin, and Hu 2007) and thermal (Musgrave, Kolb, and Mace 1989) on a GPU compute pass, over a region, deterministic for a seed. Each edit is a journaled, undoable command on the source tiles.

**Networking.**
- Replicated state: the terrain content hash per cell. A runtime deformation (a crater) is a notice: centre, radius, depth, tick. **Status:** the code paths and the data format support it, but it is not a tested or committed feature yet.
- Authority: the server.
- Prediction / rollback: none. A crater is not predicted.
- Determinism: brushes and erosion are deterministic for the same inputs and seed in one process. The cooked tile hash is the shared check.
- Headless server: loads height tiles and colliders for resident cells. No materials.

**Debug and probes.** `debug/terrain` (`genos-terrain-view`). Scenes: `terrain_16km` (a generated map), `seams` (four cells at different LODs), `layers`. Probes: `terrain_metrics` (tiles resident per level, crack pixels, draw ms, blend ms, layer count per pixel histogram), `terrain_dump` (one tile: level, layers, bytes, hash), `terrain_sample` (height, normal, layer weights at a point), `erosion_report` (moved volume, iterations, ms). View modes: `terrain_lod`, `layers`, `rules` (which rule set each weight), `slope`.

**Settings.** `TerrainSettings`: `lod_error_px`, `max_layers_per_pixel`, `triplanar_slope_deg`, `stochastic_tiling`, `virtual_texture`, `detail_layer`. MCP: `get_terrain_settings`, `set_terrain_settings`, and the edit commands `terrain.sculpt`, `terrain.erode`, `terrain.paint_layer`, `terrain.set_rule`, `terrain.sample`.

**Exit tests.** 0 crack pixels in `seams` (the crack test of geometry LOD §9). Terrain draw plus blend ≤ 1.5 ms on the RTX 4070 at 1440p (*owner*). A sphere that rolls across four cell borders has no bump > 1 mm. Erosion of 1 km² ≤ 10 s on the RTX 4070 (*owner*) and gives the same hash twice. A tile decode ≤ 2 ms on a Slack job.

**Risks.** Layer blending cost grows with layers per pixel; cap it. Heightfields cannot hold caves or overhangs; those are meshes placed in cells. The tracer needs a heightfield path (W6) or terrain will not cast traced shadows.

### W6. Large-scale lighting

The [Room replay](../lighting/experiments/ROOM-lamp-drag.md) measures the current cone-traced cascades. Their world layer reaches 24 m along each axis. Its outer fade addresses a local discontinuity. The distance bands below remain proposals for streamed terrain.

**The problem.** The near GI was never extended past about 64 m, because it was already hard to make it fast near the camera. This phase must do three things together: keep the GI accuracy, use **less** compute per frame than today, and light the **full 16 km** map. A design that buys distance with more rays per frame fails this phase. **And the sun is always moving** (Anthony, 11 Dec 2026): the time of day is real and continuous. No band may assume a still sun, and no result may bake one time of day. The work a moving sun causes must be a steady, budgeted trickle, bounded by the sun's angular speed.

**The idea.** Coarseness grows with distance, and the update rate falls with distance. A far surface covers few pixels, so a coarse, slow, cached result is enough there. How coarse each distance can be is **measured**, not guessed. The result is a tuned curve stored as settings, with the evidence beside it.

**Goal.** Light the full map with a set of **distance bands**. Each band has a cell size, an update rate, a ray budget, a millisecond budget, and a memory budget. The bands meet with no visible seam. Far sun shadows, the sky and atmosphere with aerial perspective, and the time of day work across all bands. The techniques are mapped with the glossary's "how to compare a new technique" table in [the large-world lighting note](../../lighting/research/large-world-lighting.md). New terms are in the [glossary](../../lighting/GLOSSARY.md), marked proposed. Nothing here is decided until Anthony accepts it.

#### Distance bands (proposal; the numbers are starting points for the tuning loop)

| Band | Distance | Indirect light | Update | Sun shadow |
|---|---|---|---|---|
| B0 near | 0 to `reach_m` (~64 m) | Today's path: level-0 voxels and world cells from 25 cm, ReSTIR direct | Every frame (today's schedule) | Traced, mesh SDFs |
| B1 mid | to ~512 m | The same hashed cache at coarser cache levels (the proposed **cache level** L2 to L4, 1 m to 4 m, then 8 m and 16 m) | Rolling stride: a bounded share per frame, change-driven | Traced, mesh SDFs, then the far shadow field |
| B2 far | to ~4 km | Coarse cache levels keyed per world cell (32 m to 64 m) | Time-sliced: a steady trickle set by the sun's angular speed (below), plus change-driven wakes | Far shadow field and terrain horizon map |
| B3 horizon | to 16 km and beyond | **Far sky fill**: per world cell, a cooked basis of terrain irradiance over a set of sun angles, plus sky visibility, plus one ground bounce | Interpolated for the current sun every frame; no rays | Terrain horizon map |

- **One cache, more levels.** B1 and B2 reuse the hashed surface light cache, its world-anchored keys, the cache level and coarsening design, and the work caps and priority of [the localized invalidation design](../lighting/localized-invalidation-design.md) ([ADR 0013](../../adr/0013-lighting-invalidation-is-local.md)). They add levels and a band per level. They do not add a second cache. A pixel reads a band through the same compose path. A pixel never reads a probe directly ([ADR 0012](../../adr/0012-gi.md) rejects that).
- **Amortised updates.** A band refreshes `1 / refresh_frames` of its live entries per frame on a rolling stride. A change drives invalidation: a moved object, a lamp, a terrain edit, or a world cell that loads wakes only the entries under its bounds, at that band's level. A far band with no change still pays the sun trickle below and the every-frame cheap check (lighting rule S74A); it never pays a full relight.
- **Far light on a sun-angle basis.** B3 is cooked per world cell: terrain irradiance for a fixed set of sun directions (a basis over azimuth and elevation, for example 16 directions over the sky), and sky visibility from the horizon map. Each frame the shader interpolates the basis for the current sun direction and scales it by the sun radiance from the transmittance LUT. Nothing bakes one time of day. It costs no rays. It is also the fallback when a nearer band's budget is spent.
- **A moving sun, a steady trickle.** Each cache entry keeps three separable terms: direct sun share (the sun visibility times the cosine), sky share, and bounce (the cache already keeps sun and sky share apart, E20). The sun radiance and direction are applied to the sun share **every frame**, at no ray cost. Only the stored sun *visibility* and the bounce go stale as the sun moves. Each band b has a staleness tolerance θ_b in degrees of sun travel, found by the tuning loop. With the sun's angular speed ω (degrees per second; real time is 0.0042 °/s, a sped-up clock of 24 h in 2 min is 3 °/s), each entry of band b must refresh within θ_b / ω seconds. So band b relights `N_b × ω × dt / θ_b` entries per frame, time-sliced on the rolling stride: a steady trickle that scales with ω, not a spike. When that count passes the band's ray budget, the band's real staleness grows past θ_b and `band_metrics[b].sun_stale_deg` reports it; the budget, not the frame, gives way. B0 keeps today's sun band. B3 has no staleness (the basis is interpolated every frame).
- **Error against staleness.** The tuning loop measures each band's error as a function of sun staleness, `e_b(Δθ)`, with FLIP against a reference rendered at the current sun. θ_b is the largest Δθ under the threshold.
- **Seams.** Two neighbouring bands blend over `band_blend_m`. The blend weight is a function of the pixel's distance only, as the per-frame cascades blend levels by footprint ([per-frame cascades](../lighting/per-frame-cascades.md)). A band edge is not a logical boundary, so it must not show (rubric row 9).

#### Far sun shadows, sky, atmosphere, time of day

- **Far sun shadows.** Shadows stay traced ([extras plan](../rendering/extras-plan.md) Shadows: no cascades or virtual shadow maps as the main method). A sun ray that leaves the near mesh SDFs continues into the **far shadow field**: a coarse SDF per world cell built in the cook from the cell's static meshes (the world-anchored far bricks that the lighting README's open item asks for), and the terrain through the **terrain horizon map**. Grass and other untraced casters use the one sun cascade of extras plan step 15.
- **Sky and atmosphere.** Hillaire 2020: a transmittance LUT, a multi-scattering LUT, and a sky-view LUT, rebuilt when the atmosphere changes (they do not depend on the sun). The sky-view LUT depends on the sun, so it is rebuilt every frame; it is small (Hillaire 2020 reports well under 0.1 ms). An **aerial perspective volume** (rebuilt every frame for the same reason) (a coarse camera froxel volume of in-scatter and transmittance to 32 km) that compose applies. `Scene::sky` stays the value a GI miss reads, filled from the sky-view LUT ([extras plan](../rendering/extras-plan.md) step 12). The fog froxel grid ([ADR 0018](../../adr/0018-fog-and-volumetric-lighting.md), [ADR 0026](../../adr/0026-fog-on-lighting-v3.md)) stays for height fog and local volumes. The two volumes do not count the same medium twice.
- **Time of day.** The sun clock drives the sun and the atmosphere continuously. The per-band trickle above bounds the cost at any clock speed. A paused clock (for a debug capture) is a setting, not a design assumption.

#### Budgets

Each band has a millisecond ceiling and a memory ceiling per preset. A budget is a ceiling, not a target (rubric row 8). These are the starting ceilings. The tuned values replace them.

| Band | High: RTX 4070, 1440p | Low: GTX 1060, 1080p | Memory, High / Low |
|---|---|---|---|
| B0 | today's lighting time, minus the savings this phase finds | today | today's table ([ADR 0036](../../adr/0036-light-cache-sized-per-preset.md)) |
| B1 | ≤ 0.6 ms | ≤ 0.8 ms | ≤ 48 MB / 24 MB |
| B2 | ≤ 0.3 ms | ≤ 0.4 ms | ≤ 24 MB / 12 MB |
| B3 and atmosphere | ≤ 0.3 ms | ≤ 0.4 ms | ≤ 32 MB / 16 MB (resident cells only) |
| Far shadow field | ≤ 0.4 ms | ≤ 0.6 ms | ≤ 64 MB / 32 MB |

The total stays inside the ~200 MB lighting soft budget of [ADR 0012](../../adr/0012-gi.md). The frame target: with a 16 km view, the total lighting time is **at or below** today's lighting time for the same near scene on the same preset.

#### The tuning loop

The coarseness curve comes from a measured loop. The loop is a script in `debug/lighting`, so it repeats.

1. **Fix the conditions.** Set `exposure_mode=fixed` with one EV100 for the whole run. Auto exposure fakes GI drift and flicker. Fix the preset. For the still stills, pause the clock at a few times of day (dawn, noon, dusk); the moving-sun sweep (step 8) runs the clock. Record the device and the preset with every number. Lavapipe runs the wiring check. The numbers come from the owner's PC.
2. **Fixed paths and viewpoints.** The scenes `valley_16km`, `forest_ridge`, and `town_far` each have viewpoints at 10 m, 50 m, 200 m, 1 km, 4 km, and 16 km from a target, and a camera sweep path that crosses every band edge.
3. **The reference.** For each viewpoint: the "fine everywhere" picture (every band at B0's settings, no frame budget, settled with `wait_settled`), and, where it runs, the offline path-traced `reference`.
4. **The candidates.** For each band, step its cell size, its refresh rate, and its ray budget from fine to coarse.
5. **The metric.** For each candidate and viewpoint: FLIP mean and p99 (the LDR-FLIP already in `crates/lighting-ref/src/flip.rs`), and the mean and regional error that `compare` already returns, measured on that band's pixels only (a band mask from the `bands` view mode). One side-by-side contact sheet per band (reference, candidate, FLIP heat map), at most 768 px wide.
6. **The threshold.** "Not noticeable" is a FLIP p99 under the threshold Anthony sets from the sheets of the first run. The starting value is the FLIP p99 that `lighting-ref`'s config already accepts as edge aliasing on a matched direct-only picture. A person looks at each sheet at a decision point.
7. **The choice.** For each band, take the coarsest candidate under the threshold at every viewpoint in that band. Its ms and MB must fit the band budget, including the sun trickle at the fastest supported clock speed. If they do not, move the band edge out and run the loop again.
8. **The moving-sun sweep.** Run the clock at 0.25, 1, and 3 °/s over a full day on each fixed viewpoint and on the camera sweep, with fixed exposure. For each frame, compare against a reference rendered at that frame's sun (settled). Record `e_b` against the measured staleness per band, the per-band ms, and `flicker`. This finds θ_b and checks that the trickle holds the budget at each speed.
9. **The record.** The chosen curve becomes the preset values of the band settings. The sheets, the FLIP numbers, the device, and the commit go into an experiment note under `docs/systems/lighting/experiments/` and into the lighting README's experiment index.

#### Systems

Lighting (`crates/render` lighting passes, `lighting_gpu.rs`, the cache levels), `genos-cook` (far shadow field, horizon maps, baked terrain irradiance), `genos-scene` (`AtmosphereSettings`, the sun clock), `genos-math` (a CPU reference of the atmosphere in `f64`, like the fog closed forms), `crates/lighting-ref` (band masks, the loop's report), fog.

#### Networking

- Replicated state: the time of day, the sun clock values, and the weather values that change the atmosphere.
- Authority: the server.
- Prediction / rollback: none.
- Determinism: the LUTs and the B3 interpolation are a function of the replicated values. Pixels are local.
- Headless server: no lighting. It holds the clock.

#### Debug and probes

`debug/lighting` (the reference binary). Scenes: `valley_16km`, `forest_ridge`, `town_far`, `band_sweep`, `day_cycle`. Script: `debug/lighting/scripts/band_tuning.rhai` (the loop above).

| Failure mode | Probe |
|---|---|
| A band is too coarse | `band_metrics[b].flip_p99` against the reference, the tuning sheet |
| A seam at a band edge | view mode `bands` (band colour per pixel), `band_metrics.edge_step` (luminance step across each edge on the sweep) |
| Popping while moving | `flicker` on the sweep capture, per band |
| A band is over budget | `band_metrics[b].ms`, `rays`, `entries_refreshed`, `bytes` |
| A far band never settles | `band_metrics[b].unsettled`, `stale_frames` |
| The sun outruns a band | `band_metrics[b].sun_stale_deg` (p50, max) against θ_b, `sun_relights_per_frame`, the clock's ω |
| An invalidation wakes too much | `band_metrics[b].woken`, and the change that woke them |
| A far shadow is wrong | view modes `far_shadow` and `sky_visibility`; `compare` at 1 km and 4 km |
| The sky does not match | `atmosphere_dump` (parameters, LUT hashes, error against the CPU reference) |

`lighting_snapshot` and `lighting_restore` include the band state.

#### Settings

`LightingSettings` gains a `bands` block. For each band `b0` to `b3`, the keys are `end_m`, `cell_m`, `refresh_frames`, `rays`, `budget_ms`, `budget_mb`, and `sun_stale_deg` (θ_b). `b3` adds `sun_basis` (the number of cooked sun directions). Shared keys: `band_blend_m`, `far_field`, `far_shadow_field`, `horizon_directions`. The presets hold the tuned curve. The keys are on `get_lighting_settings` and `set_lighting_settings`, and on the debug menu's lighting page (ordered values as sliders, on and off as checkboxes). `AtmosphereSettings`: the Rayleigh and Mie coefficients, ozone, the planet radius, `aerial_distance_m`, and `aerial_slices`, with `get_atmosphere_settings` and `set_atmosphere_settings`.

#### Exit tests

- At the chosen curve, each band's FLIP p99 against the reference is under the agreed threshold at every tuning viewpoint (*owner*, fixed exposure).
- With a 16 km view, the total lighting time is at or below today's lighting time for the same near scene and preset (*owner*: RTX 4070 at 1440p, GTX 1060 at 1080p). Each band stays under its ms ceiling.
- The camera sweep capture shows no seam and no pop: `edge_step` ≤ 2/255 at each band edge, and `flicker` per band no worse than the near band's today, with fixed exposure.
- Lighting memory stays under each band's ceiling and under the ~200 MB soft budget on Medium, at the 16 km view and after a 16 km fly-through (no growth).
- **Moving sun:** a full day cycle at a sped-up clock (24 h in 2 min, 3 °/s) on the camera sweep, with fixed exposure, shows no visible lighting lag or pop: per band, FLIP against the per-frame settled reference stays under the threshold, `sun_stale_deg` stays ≤ θ_b, `flicker` is no worse than at a still sun, and every frame stays under the preset budget with no unfilled pixel.
- A 30 m ridge casts a visible traced sun shadow at 5 km. The sky LUTs match the CPU reference within 1 % luminance.

#### Risks

The near band is already close to its budget. The phase must find savings there (for example, fewer B0 entries because B1 takes the 32 m to 64 m range), or the total target fails. The far field can look flat next to the near cache. The loop grades it, not a passing look. The B3 sun basis can blur a sharp terrain shadow edge at dawn and dusk; the basis size is a tuned setting. Baked far light goes stale when the terrain is edited: a terrain edit invalidates B3 for its cells, and the cook rebuilds them. A fast clock can exceed a band's ray budget; the loop records the fastest speed each preset holds. A far SDF for every cell costs memory, so it has a byte budget per cell.

### W7. Foliage and wind

**Goal.** Trees and grass on GPU instancing. Trees have a bone hierarchy (trunk, branches) that a wind field moves; there is no keyframed animation. Grass bends in the same wind field. Record: [foliage and wind](../foliage.md).

**Design.**
- **Placement.** Scatter rules per biome (density, slope, height, spacing) make tree instances in the cook. They are cell content. Grass is not stored: a compute pass makes grass instances per visible terrain tile from the density and layer weights, with a stable seed per tile.
- **Wind field.** A world-anchored 3D grid of wind velocity around the camera, updated each frame on the GPU: the global wind (direction, speed, gust noise) plus local emitters (an explosion, a rotor). It steps by real frame `dt`.
- **Trees.** Each near tree has up to 32 bones. A compute pass moves each bone as a damped angular spring driven by the wind sample at the bone (Habel, Kusternig, and Wimmer 2009), parent to child. The skinned foliage bin draws them. A mid-distance tree uses the same bones at a lower update rate. A far tree is an octahedral impostor with a vertex sway.
- **Grass.** A vertex bend from the wind sample and a trample map (bodies that pressed the grass).
- **Lighting.** Trees are in the tracer at their rest pose (a deviation to record: sway is not in the bounce). Grass is not in the tracer; it uses the sun cascade for untraced casters.

**Systems.** New `genos-foliage` (rules, wind field, bone step). `genos-render` (instancing bins, skinned foliage), `genos-cook` (scatter, tree rigs, impostors), `genos-terrain` (density input), lighting (rest-pose SDFs).

**Networking.**
- Replicated state: the global wind (direction, speed, gust seed). Tree instances are content. A cut tree is a notice.
- Authority: the server for global wind and for a cut tree.
- Prediction / rollback: none.
- Determinism: the wind field is a function of the replicated values, the seed, and time; it is cosmetic and is not compared.
- Headless server: no wind field and no grass. Tree colliders (trunks) load with cells.

**Debug and probes.** `debug/foliage` (`genos-foliage-view`). Scenes: `forest_1km`, `grass_field`, `gust`. Probes: `foliage_metrics` (trees by tier, grass instances, bone update ms, wind update ms, draw ms), `tree_dump` (one tree: tier, bones, wind sample), `wind_sample` (velocity at a point). View modes: `wind` (arrows), `foliage_tier`, `bones`.

**Settings.** `FoliageSettings`: `grass_density`, `grass_distance_m`, `tree_bone_distance_m`, `impostor_distance_m`, `bone_rate_hz`. `WindSettings`: `direction_deg`, `speed_mps`, `gust_strength`, `gust_scale_m`, `field_size_m`. MCP: `get_foliage_settings`, `set_foliage_settings`, `get_wind_settings`, `set_wind_settings`, `wind_sample`.

**Exit tests.** 2 000 near trees with bones update in ≤ 0.3 ms; foliage draw ≤ 2.5 ms on the RTX 4070 at 1440p (*owner*). Wind at frame rates of 30, 60, and 144 Hz gives the same branch angle at the same time within 1 % (delta time, not frames). A tier change (bones to impostor) shows ≤ 4/255 luminance pop.

**Risks.** Alpha-tested leaves are costly in the depth pass; measure overdraw. Rest-pose shadows on swaying trees may show; the sun cascade for untraced casters is the fallback.

### W8. Physics, navigation, and audio at scale

**Goal.** Physics, navigation, and audio work across the whole map with streamed data.

**Physics.** Cell colliders insert and remove in batches (`insert_many` on a job, then a swap). The heightfield shape from W5. Bodies in a cell that leaves `Sim` freeze (pinned asleep) until the cell returns. The island solver gap: islands today only sleep together; the solve is one pass over all awake bodies. This phase solves each island on its own, on the job system, with island order fixed for the hash (physics plan steps P22 to P24 and [ADR 0033](../../adr/0033-physics-scale-broadphase-and-sleep.md) "constraint coloring and threads"). Record: [physics](../physics.md).

**Navigation.** Navigation tiles (32 m, [ADR 0043](../../adr/0043-navigation-planners.md)) are cell content, 8 × 8 tiles per world cell. They stream with their cell. A terrain edit or a destruction marks the tiles under its bounds dirty; a job rebuilds them. A long path uses a coarse graph of tile portals (HPA*, listed in ADR 0043) so a 16 km query does not need every tile resident. The server keeps tiles near agents. Record: [navigation](../navigation.md).

**Audio.** The [world audio occlusion](../world-audio-occlusion.md) record: a segment test against the terrain horizon (a hill blocks a gunshot), the per-wall low-pass of the audio design's propagation stage (a wall muffles), resident occluders per cell, air absorption at distance (ISO 9613-1), and an outdoor reverb chosen by openness (sky visibility) and the biome's reverb preset, beside the existing reverb zones.

**Networking.**
- Replicated state: physics as the physics plan; navigation intent for agents in interest; audio nothing (sounds play from replicated events).
- Authority: the server for physics and navigation. Each client mixes its own audio.
- Prediction / rollback: the owned body only. Navigation and audio do not roll back.
- Determinism: island order by lowest `NetId`; tile rebuilds are pure functions of the tile's input bytes. Audio's offline hash stays.
- Headless server: physics and navigation for resident cells. No audio device.

**Debug and probes.** `debug/physics` scenes `cell_stream` and `heightfield_seams`; probes `physics_metrics.cell_inserts`, `cell_insert_ms`, `frozen_bodies`, `islands_solved`, `island_ms`. `debug/navigation` scenes `nav_16km`, `crater_rebuild`; probes `nav_metrics` (tiles resident, dirty, rebuild ms, query ms, portal graph nodes). `debug/audio` scenes `hill_gunshot`, `wall_muffle`, `valley_reverb`; probes `audio_metrics.occlusion_paths`, `terrain_blocked`, `cutoff_hz` per voice, `reverb_preset`.

**Settings.** `PhysicsSettings` keys `island_jobs`, `freeze_outside_sim`. `NavSettings` keys `rebuild_budget_ms`, `portal_graph`. `AudioSettings` keys `terrain_occlusion`, `air_absorption`, `outdoor_reverb`.

**Exit tests.** Inserting a cell of 5 000 static colliders costs ≤ 1 ms on the frame thread. 64 resident cells keep the 10 k statics plus 1 dynamic target of ADR 0033 (≤ 200 µs, *owner*). A 16 km path query returns in ≤ 5 ms with ≤ 64 tiles resident. A dirty tile rebuilds in ≤ 10 ms on a job. A source behind a 20 m hill is ≥ 12 dB quieter than in the open, and a wall lowers its cutoff below 2 kHz.

**Risks.** Island parallelism must keep the same hash as serial. Long paths across unloaded areas need the portal graph to be resident for the whole map (budget it: ≤ 8 MB for 16 km).

### W9. Editor world tools

**Goal.** A person can see and nudge the world; an agent authors it over MCP ([design principles](../../../.cursor/skills/design-principles/SKILL.md)). A world map view (cells, stages, residency heat map), terrain brushes as gizmos over the W5 commands, layer and biome painting, foliage scatter preview, cell and layer management, the stand-in build, and a "go to" by coordinate. Record: [editor](../editor/README.md), [editor status](../editor-status.md).

**Systems.** `editor/`, `genos-gizmo` (brush gizmo), `genos-mcp` (world commands), `genos-terrain`, `genos-foliage`, `genos-cook` (stand-in build on request).

**Networking.** The editor is local. It writes source files. A live session edit goes through the core-networking open decision 2.
- Replicated state: none.
- Authority: the editor process for source files.
- Prediction / rollback: none; undo is the journal.
- Determinism: a replay of the edit journal gives the same source bytes.
- Headless server: not used.

**Debug and probes.** `debug/editor` scene `world_edit`. Probes: `editor_world_view` (the map image and the cell list), the undo journal, `terrain.sculpt` timings. Each brush command replies with the changed tiles and their new hashes.

**Settings.** `EditorWorldSettings`: `brush_radius_m`, `brush_strength`, `map_overlay` (stages, priority, layers, biomes).

**Exit tests.** Every brush is an MCP command with undo; a journal replay matches the source hash. One brush stroke on one tile applies in ≤ 16 ms. The world map view of 4 096 cells draws in ≤ 2 ms.

**Risks.** The editor must not keep a second terrain model; it edits the W5 source tiles through the same commands.

### W10. Water, roads, and weather hooks

**Progress.** The [water trial](../water.md) already loads scene regions, floats rigid bodies and renders the surface. It uses straight river segments. Cell storage, streaming, spline sampling and terrain rules remain open.

**Goal.** Reserve the data now. Implement later.

- **Water.** A `water` section in the cell file: an ocean level for the world, lakes as polygons with a surface height, rivers as splines with width and flow speed. Terrain layers reserve a `wet` and a `shore` rule. The water draw is the [reflections design](../reflections-design.md) path ([ADR 0019](../../adr/0019-reflections.md)).
- **Roads and splines.** A `splines` section: cubic Bézier control points in cell-local `f32`, a width, a profile asset, and flags (deform terrain, nav cost, road mesh). A spline that crosses cells is owned by a far stand-in node (ADR 0049 decision 2).
- **Weather.** A replicated weather state (cloud cover, precipitation, wind, fog density, wetness) and regional weather volumes in a `weather` section. It drives the atmosphere (W6), the wind (W7), the fog settings, and a material wetness parameter.

**Networking.**
- Replicated state: the weather state. Water and splines are content.
- Authority: the server for weather.
- Prediction / rollback: none.
- Determinism: content hashes for water and splines.
- Headless server: water levels for buoyancy and splines for navigation cost.

**Debug and probes.** `debug/world` reads and lists the reserved sections (`cell_dump` shows them). Use `debug/water` for the runtime trial.

**Settings.** `WeatherSettings` (reserved keys, no effect until implemented).

**Exit tests.** A cell file with each reserved section round-trips through the cook with the same hash. A cell file without them still loads.

**Risks.** A reserved format that nobody uses goes stale. Keep each section versioned and covered by the round-trip test.

## New system records

- [World streaming](../world-streaming.md)
- [Terrain](../terrain.md)
- [Foliage and wind](../foliage.md)
- [World audio occlusion](../world-audio-occlusion.md)

## References

- [Core networking plan](../core-networking/plan.md), [asset plan](../assets/plan.md), [physics plan](../physics/plan.md), [rendering extras plan](../rendering/extras-plan.md), [geometry LOD](../geometry-lod.md), [large-world lighting note](../../lighting/research/large-world-lighting.md).
- Sébastien Hillaire, "A Scalable and Production Ready Sky and Atmosphere Rendering Technique", EGSR 2020.
- Xing Mei, Philippe Decaudin, and Bao-Gang Hu, "Fast Hydraulic Erosion Simulation and Visualization on GPU", Pacific Graphics 2007.
- F. Kenton Musgrave, Craig E. Kolb, and Robert S. Mace, "The Synthesis and Rendering of Eroded Fractal Terrains", SIGGRAPH 1989.
- Andrey Mishkinis, "Advanced Terrain Texture Splatting", Gamasutra, 2013.
- Eric Heitz and Fabrice Neyret, "High-Performance By-Example Noise using a Histogram-Preserving Blending Operator", HPG 2018.
- Filip Strugar, "Continuous Distance-Dependent Level of Detail for Rendering Heightmaps", Journal of Graphics, GPU, and Game Tools, 2009 (read for the quadtree; the vertex morph is not used).
- Ralf Habel, Alexander Kusternig, and Michael Wimmer, "Physically Guided Animation of Trees", Eurographics 2009.
- Tiago Sousa, "Vegetation Procedural Animation and Shading in Crysis", GPU Gems 3, chapter 16, 2007.
- Adi Botea, Martin Müller, and Jonathan Schaeffer, "Near Optimal Hierarchical Path-Finding", Journal of Game Development, 2004.
- ISO 9613-1:1993, "Acoustics — Attenuation of sound during propagation outdoors — Part 1: Calculation of the absorption of sound by the atmosphere".
- Nelson Max, "Horizon Mapping: Shadows for Bump-Mapped Surfaces", The Visual Computer, 1988.
- Ville Timonen and Jan Westerholm, "Scalable Height Field Self-Shadowing", Eurographics 2010.
