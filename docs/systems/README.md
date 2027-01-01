# Systems

A system record is the living note for one engine system. An ADR records a decision and stays. A system record states the current goal, the intent, the code, the game use, and the limits. Edit the system record in the same change that changes those facts.

Read the record before you write a game feature that uses the system. Read it before you change or rewrite the system.

Every new system is designed with networking in mind. Its plan states the five lines in the [agent rubric](../agent-rubric.md): replicated state, authority, prediction or rollback, determinism, and headless server. The commit that first implements the system copies those lines into the system record. The session, the socket, and the snapshot codec belong to the [core-networking plan](core-networking/plan.md). When a name in that file differs from another plan, that file wins.

Engine-feature settings follow [the settings principles](../engine/settings-principles.md). Lighting is the reference example. Quality tiers are in [quality settings](../engine/quality-settings.md).

Each record uses these headings:

- **Goal.** The result the system exists to produce.
- **Intent.** The rules that stay true while the code changes.
- **Code.** The crate, the entry points, and the files that own the behavior.
- **Game use.** The calls a game makes. A game does not reach past these calls.
- **Limits.** The work that is not done yet.
- **Decisions.** The ADRs that bind the system.

## Records

- [Game packaging](packaging.md) builds a release executable and bundles its project files for one desktop target.

- [Input](input.md) owns the keyboard, the mouse, the gamepad slots, the touch points, and the action maps.
- [Window](window.md) owns the Wayland seat, the X11 fallback, focus, pointer lock, and fullscreen.
- [Math](math.md) owns positions, directions, matrices, quaternions, the headless exposure curves, and the proposed bloom chain.
- [Physics](physics.md) owns the collision step, including mass, friction, springs, capsule, box, and mesh shapes, and the fracture hot-swap. The next pipeline is [physics/plan.md](physics/plan.md).
- [Water](water.md) owns the water column query, currents, waves and buoyancy on rigid bodies.
- [Fracture](fracture.md) owns the offline Voronoi cook and the `.gfract` asset. The step does not cook.
- [Heat haze](heat.md) warps the HDR scene from world-space exhaust and vent cones. Debug binary: `debug/heat`.
- [Scopes](scopes.md) owns the optic data, the aim-down-sights eye and the lens pass: the world is rendered once at 1x, a magnified optic is a screen-space lens that traces the eye's ray through a model of the optic (magnification, exit pupil, parallax, glass) and reads the 1x frame, with a bicubic sample and a jittered lens history; the lens is a hole in the weapon; a reflex dot is drawn at its parallax-free distance. No picture-in-picture (ADR 0052). Debug binary: `debug/scopes`.
- [Weapons](weapons.md) owns the weapon rigs (a bone per standard role), the `.weapon` mechanism data, the replicable weapon state model, the firing cycle and the cosmetic casings. Debug binary: `debug/weapons`.
- [Networking](networking.md) owns the tick, `NetId`, `InputFrame`, `NetPos`, the snapshot delta codec, the datagram, the seeded link, owned-body prediction, and interpolation (steps N1 to N7 of the [core-networking plan](core-networking/plan.md)). Debug binary: `debug/networking`. The [game server](game-server.md) covers UDP hosting, physics, scoped events and replay.
- [Scene](scene.md) owns the camera, the scripted layout, the coordinate frame, and the agent endpoint.
- [Project server](project-server.md) lets MCP clients select worktrees and share saved scene edits without a window.
- [Renderer](renderer.md) owns the Vulkan draw, the world, and culling.
- [Flora generation](flora-generation.md) covers seeded plants, shared branches, wind and visibility. The [experiment history](geometry/flora-progress.md) tracks density, cover and frame cost.
- [Geometry benchmark](geometry.md) compares a ridge, scope, soldier and weapon at fixed vegetation densities and memory budgets.
- [UI](ui.md) owns layout, pointer hits, the lighting panel, and the editor dock prototype ([ADR 0045](../adr/0045-editor-shell-stays-on-genos-ui.md)).
- [Lighting](lighting/README.md): how GI lights the picture (direct, shadows, GI, references, checks), each component against Lumen and the papers. Its debug tooling is the reference standard, inventoried in [the debug standard](lighting/debug-standard.md). The path-trace picture check is [the reference check](lighting/reference-check.md).
- [GI design](gi-design.md): meshes, two tracers, a surface cache and screen probes ([ADR 0012](../adr/0012-gi.md)).
- [Reflections design](reflections-design.md): specular reflections, planar mirrors, portals, and water ([ADR 0019](../adr/0019-reflections.md), accepted).
- [Bake](bake.md) owns the import-time GI data per mesh: sparse SDFs, surface cache cards and their cache.
- [Loading](loading.md) owns images, textures, texture maps, meshes, animations, PCM samples, and fonts.
- [Animation](animation.md) owns glTF skins, clip sampling, blends, the state machine, root motion, and the foot IK hook ([ADR 0038](../adr/0038-animation-adopts-design-and-fills-gaps.md)).
- [Asset loading](asset-loading.md) is the design for import, offline cook, and async streaming of glTF models (ADR 0020). A proposed editable source directory is [ADR 0044](../adr/0044-agent-source-assets.md) (`genos-source`).
- [Editor](editor/README.md) owns the full-window scene workspace. Stage 1 is the window. Stage 2 picks in the viewport and edits through the change record.
- [Editor status](editor-status.md) says where the editor stands and what is missing.
- [Agent inspection](editor/agent-inspection.md) is the MCP catalogue of entities, assets and the current picture.
- [Editor checklist](editor-checklist.md) is the running list for the editor and mesh work: the decisions, what is done, and what is next.
- [Mesh workbench](mesh-workbench.md) is the mesh viewer and the agent's path to mesh-workbench: a workspace opens as a `mesh` scene and the picture follows its edits.
- [Mesh checks](mesh-checks.md) are the numbers an agent asks of a mesh it edited: topology, UV stretch, skin weights, pose stress and the triangle budget, as a library and `genos-meshcheck`.
- [Asset browser](asset-browser.md) is the project's assets as one list: by type, with a used-in-scene filter and thumbnails, agent-queryable as `editor_asset_list`.
- [Mesh kernel](mesh-kernel.md) is the native modelling kernel, primitives, extrude, inset, loop cut, mirror, weld and delete over stable ids, UV projections and skin weights, each reporting what it changed, as the library `genos-meshkernel`.
- [Asset organization](asset-organization.md) is logical assets (companion files folded under their main file), a role and description on every top-level asset, families and libraries with manifests, compatibility by mount standard, and one search. The CLI is `genos-assets catalogue`, `search`, `related`, `fits` and `new`; the MCP commands `editor_assets_catalogue`, `editor_assets_search` and `editor_assets_related`.
- [Asset references](asset-references.md) are the paths with a key fallback between assets, the uses and used-by graph, shared skeletons, clip sets, variants, and slots ([ADR 0047](../adr/0047-asset-references-are-paths-with-a-key-fallback.md), proposed). The library is `genos-assets`, the CLI `genos-assets`, and the MCP commands `editor_asset_refs`, `editor_asset_check` and `editor_asset_actions`.
- [Character fit](character-fit.md): surface sockets, fit shapes (`fit_to_layer`), the contact check and the slot-combination gate (`debug/character`).
- [Slot hides and slot shapes](slot-hides-and-shapes.md): what an equipped slot option does to the wearer: the regions it hides and the shapes it drives, in the checks, the viewer and the skinned draw.
- [Mesh asset](mesh-asset.md) is the bundled mesh asset: parts, levels of detail, material slots, rig, clips and collision shapes in one document an agent edits, with checks, as the library `genos-meshasset`.
- [Material recipes](material-recipes.md) are the `.recipe` files a mesh part names, and the mesh build's material pass: base colour, ORM, material ID and tint mask maps, with build-time parameters and a runtime tint.
- [Audio](audio.md) owns playback, Doppler, stereo image, transmission and delayed echoes. The plan for one mix and device-output-only writes is [audio-design.md](audio-design.md) ([ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md), accepted).
- [Scripting](scripting.md) owns Rhai for games and mods.
- [Debugging](debugging.md) owns the shared debug scaffolding, the per-system binaries under `debug/<system>/`, the probes, the commands, the scripts, the captures, and the ground-truth reference.
- [World streaming](world-streaming.md) owns the world cells, the shared reference-counted residency, the residency cache, the budgets, and the load priority (design stub, [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md), proposed).
- [Terrain](terrain.md) packs heightfields and streams them into scenes. It covers camera residency, fine insets, ground queries, static scenery collision in the editor, detail levels and the `genos-terrain-view` probes. The physics heightfield collider and sculpt tools remain planned.
- [Foliage and wind](foliage.md) owns breakable trees, terrain grass painting and shared strand guides for wind and contact.
- [World audio occlusion](world-audio-occlusion.md) owns muffling through walls and terrain, air absorption, and the outdoor reverb choice (design stub).
- [Editor gizmos](editor/gizmos.md) own the virtual objects on a selection: translate, rotate, scale, and a component handle such as a vision range. They are not placed in the game world ([ADR 0046](../adr/0046-editor-gizmos.md), proposed).

## Plans

These are plans. They are not system records. A step edits the matching record when it changes a goal, an intent, a game use, or a limit.

- [Core networking](core-networking/plan.md): the server and clients, the tick, `NetId`, `InputFrame`, snapshots, interest by world cell, prediction of the owned body, and the headless server. Proposed 11 Dec 2026. Every other plan reads it first.
- [Virtual geometry](virtual-geometry.md) covers detail across terrain, foliage, characters, gear and optics, with scene density tests for each frame budget.
- [World plan](world/plan.md): a 16 km × 16 km streamed world in phases W0 to W10: 64-bit positions, world cells, GPU-driven rendering, view distance, terrain, large-scale lighting by distance bands, foliage and wind, physics, navigation and audio at scale, editor world tools, and water, road and weather hooks ([ADR 0048](../adr/0048-64-bit-world-positions-camera-relative-rendering.md), [ADR 0049](../adr/0049-world-cells-and-shared-ref-counted-residency.md), [ADR 0050](../adr/0050-gpu-driven-rendering.md), proposed).

- [Humanoid animation](animation/plan.md): layers with per-bone masks, an aim offset, 8-direction locomotion with phase sync and warping, finger bones and hand poses, weapon sockets with off-hand IK, and foot IK, built on the pose runtime and the shared humanoid skeleton. Decided 8 Dec 2026; stages 0 to 6.
- [Job system](job-system.md): a fiber-free work-stealing pool, serial when the server or a replay needs one order. Accepted ([ADR 0031](../adr/0031-job-system.md)). The crate is `genos-jobs`. The camera loop does not call it yet.
- [Scene ECS](ecs-scene.md): archetype storage, a stable scene handle, a transform parent, and change records for lighting. Accepted ([ADR 0032](../adr/0032-scene-ecs-and-transform-hierarchy.md)). The tables are `genos-ecs`. The draw lists are handle order over that world. `FixedPart` still uses the list index.
- [Asset plan](assets/plan.md): import, the cook, the cache, streaming, packaging, pre-fractured chunks, shared asset ids, and the assets debug binary.
- [CCD and destruction](physics-ccd-destruction-design.md): speculative contacts, time-of-impact sub-steps, offline Voronoi chunks, and the bond graph ([ADR 0016](../adr/0016-physics-ccd-destruction.md)). Accepted. Speculative contacts, swept time of impact, and the hot-swap are in the physics step. `slice_chunk` is not.
- [Vehicle domains](../adr/0040-vehicle-domains.md): ground, aircraft, and space forces on one chassis body ([ADR 0040](../adr/0040-vehicle-domains.md)). Proposed. G1 wheel rays, A1 aircraft forces, the T1 landing trial, and S1 thruster forces are in the physics step. Sea is not. Sea stays buoyancy and quadratic drag, and it is not a stage. The orbit is not in the step.
- [PBR materials design](pbr-materials-design.md): glTF metallic-roughness, the shared shade, textures, and emissive lights ([ADR 0014](../adr/0014-pbr-materials.md)). Proposed. It does not copy the mesh-loading parsers.
- [Rendering extras plan](rendering/extras-plan.md): materials, shadows outside the lighting pass, particles, post, terrain, foliage, water, sky, decals, and culling. Client culling follows the asset plan's relevancy set.
- [HDR output design](hdr-output-design.md): scene-referred colour, exposure, AgX, bloom, HDR10 on Linux and scRGB on Windows ([ADR 0015](../adr/0015-hdr-output.md)). The metric gate is `crates/render/tests/hdr_output_gate.rs`.
- [Renderer performance review](rendering/perf-review.md): the 1920×1080 moving stress frame against a 5 ms budget, ranked by the lighting passes that close the gap.
- [Fog and volumetric lighting](fog-and-volumetric-lighting-design.md): a budgeted froxel volume, height fog, local volumes, shadowed shafts, and a world-cache read. [ADR 0018](../adr/0018-fog-and-volumetric-lighting.md) is accepted. The froxel holds height fog and local volumes. Sun and point-lamp shafts use traced shadows. The world-cache read waits for lighting phase 3. `fog-check` grades the closed forms and each live renderer row. `debug/lighting` exposes the Fog page and `get_fog_settings`, `set_fog_settings`, and `get_fog_stats`.
- [UI plan](ui/plan.md): retained elements, text, input, and binding an element to replicated state. Steps that read `DamageTracker` require PR #5.
- [Lamp layering](lamp-layering-design.md): optional baked GI layer for a static point lamp, and fast-blend settling for the shared live layer ([ADR 0017](../adr/0017-lamp-layering.md), proposed).
- [ReSTIR DI plan](lighting/restir-di-plan.md): CPU reference first, then small GPU stages. The 4070 check is one batched run at the end ([ADR 0022](../adr/0022-lighting-v3-compute-architecture.md) stage C).
- [Audio design](audio-design.md): one mix in `genos-audio`, device outputs that only write that mix, disk-fed clips, reverb zones, a mix of propagation paths, and a bit-identical offline hash ([ADR 0041](../adr/0041-one-audio-mix-device-outputs-only.md), accepted).
- [Navigation](navigation.md): tiled navigation meshes, a sparse volume graph, and several planners behind one trait ([ADR 0043](../adr/0043-navigation-planners.md)). Proposed. Stages N1 and N2 bake tiles and search them with A* and a funnel in `genos-nav`.
- [Character pipeline roadmap](../plans/character-pipeline-roadmap.md): high-poly master to low-poly LOD0 pipeline, binary mesh storage, high-to-low normal/AO/curvature baking, PBR mesh viewer, clean quad head and hand templates, Dual Quaternion Skinning, and Laplacian bone heat.

The crate map and the frame loop are in [Architecture](../architecture.md). The words are in `CONTEXT.md`.
