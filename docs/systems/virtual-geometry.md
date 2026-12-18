# Virtual geometry across Genos

Proposed 18 Dec 2026. This is the delivery plan for [geometry LOD](geometry-lod.md) and [world phases W3–W7](world/plan.md).
It adds a fidelity test across systems. It changes no runtime default.

## The picture to deliver

From a ridge, the player sees a continuous forest across a valley.
A gap between two trees frames a soldier on the opposite slope.
At 8× the same gap reveals the soldier's pack and the branches around it.
The forest outside the glass stays at 1×.
On approach, the soldier's straps lift away from the cloth, the weapon has distinct parts, and the grass bends underfoot.
Wind, movement and a sudden turn must all work in this shot.

Use [Bellum gameplay](https://www.youtube.com/watch?v=JdSwyXl3Mmk) for forest density, soldier equipment and weapon detail.
Use [Ghost Recon Breakpoint](https://www.youtube.com/shorts/2hr38s51iTU) as an additional target for individual plant quality.
Judge grass clumps, shrub leaves and branch silhouettes separately from the number of plants on screen.
The [Bellum developer](https://playbellum.com/) confirms UE5, Nanite and Lumen.
The specific foliage and optic algorithms remain unknown.
Use original Genos assets for the comparison.
Record the reference timestamps, matching crops, display resolution and differences before grading the art.

**Keep the best available source detail. Let a game reduce what it puts on screen to meet its frame budget.**
A sparse scene can spend more on each visible object.
A dense scene can combine distant detail, or the author can remove optional clutter.
Preserve recognizable shapes, cover and gaps through every change.

## Two independent controls

| Control | Owner | Example |
|---|---|---|
| How much to show | Game and level author | Choose which decorative layers appear, their density and their maximum reach. Keep the skyline through far stand-ins. |
| How finely to draw it | Renderer | Choose geometry, texture mips and animation detail for each visible region from its projected size. |

Start with fixed profiles. Each profile declares its minimum content, optional layers, allowed error and memory ceilings.
Use the same stable seed and a nested subset of placements at lower densities.
Group shrubs, leaf litter and grass into patches. Fade complete patches over a band with hysteresis.
Preserve canopy coverage by grouping leaves before removing whole plants.
Keep the projected area, color and gaps of each group close to the reference.

Treat terrain, tactical concealment, destructible cover, characters, gear silhouettes and sight alignment as required content.
A bush that hides a player belongs to this set even if it has no collider.
Test concealment with the same camera across profiles. A low setting cannot expose a hidden player or erase a visible one.
An author can change the shared level layout if required content alone exceeds the budget.
A client cannot make that choice independently.

### Find the affordable scene first

1. Lock resolution, view, pose, sun, wind seed, material settings and geometry error. Draw required content alone.
2. Add optional layers separately. Sweep 0%, 25%, 50%, 75% and 100% of authored density on the same route.
3. Repeat with all layers together. Record visible instances, shaded pixels, overdraw, triangles and frame time for each checkpoint.
4. Hold content fixed and sweep projected error separately. Compare the same crops. Identify where detail loss becomes visible.
5. Publish the densest passing combination for each device and shot. Replay the worst combined route before choosing a default.

Use the editor to show the layers that cost the most in a selected view.
Try narrower sightlines, natural occluders, fewer overlapping plant layers or shorter decorative reach.
Check the view from the next ridge too.
If the required scene misses budget, report the limiting pass and the deficit.
Reducing triangles cannot fix a frame dominated by lighting or simulation.

Only try automatic adjustment after fixed profiles pass.
Use delayed timings from completed frames. Reduce one optional layer at a time during sustained overload.
Restore slowly after sustained headroom. Log each change and test repeated crossings for oscillation.
Keep the target resolution, field of view and protected content fixed during this experiment.

## Build on the existing renderer

At `b054cfc6`, the [cook](../../crates/cook/src/lod.rs) produces discrete levels.
The [loader](../../crates/load/src/cooked.rs) retains the chain and exposes level 0 as the mesh.
The [CPU selector](../../crates/load/src/lod.rs) supplies the error calculation and hysteresis.
The [frame packer](../../crates/render/src/pack.rs) tests visibility on the CPU and caps object admission at 8,192.
The [scene draw](../../crates/render/src/aa_gpu.rs) still issues direct draws.
The [texture streamer](../../crates/render/src/material_stream.rs) and [memory budget](../../crates/render/src/budget.rs) provide integration points.
These pieces do not yet select and stream clusters for scene draws.

Keep one Vulkan renderer. [ADR 0050](../adr/0050-gpu-driven-rendering.md) decisions 4 and 5 allow bindless materials and optional raster paths.
Its remaining decisions are proposals. Retain indexed indirect rendering as the floor.
Keep the current path for comparison during migration.
The [world plan](world/plan.md) gates cluster development on measured terrain or stand-in need.
This plan proposes adding forest, equipment and optic evidence to that decision.
Collect the evidence before committing to a new asset format.

## Delivery order and exit tests

Each numbered step is a milestone. Split the cook, loader, drawing and migration work into independently tested changes.
Keep a working reference at every step. Stop a more expensive path if the cheaper one meets the same picture and time limits.

### 0. Establish the reference and cost

The [geometry benchmark](geometry.md) includes the original ridge and a dense forest stress test.
The original forest uses simplified stand meshes to expose budget failures.
The [nursery and botanical replays](geometry.md#full-source-geometry) add fixed high-detail vegetation at the same planting density.
Use their [source frames](geometry/experiments/flora-source/README.md) to check later screen-space selection and scoped views.
Material fidelity, motion and visual reference grading remain open.

Build the planned `debug/geometry` binary on [shared debug scaffolding](debugging.md).
Use shared scenes, a picker and hotkey, checkpoints, reset, loop, deterministic replay, live sliders, guided review and headless CLI or MCP.
Start with a ridge, one detailed tree, a soldier and a weapon. Add the dense forest after the single assets pass.
Use the existing terrain, foliage, character, weapon and scope viewers to isolate defects.

Capture matched full-detail reference crops with fixed poses and lighting.
Render small regions separately when the complete source scene exceeds memory.
Compare source art to the visual reference first. A renderer cannot restore missing seams, roughness, branch structure or skin weights.
Record a baseline with the current path, including refused objects and missing data.
**Exit** when a replay can distinguish missing content, coarse geometry, blurry textures and inadequate sampling.

### 1. Make whole-object rendering scale

[Procedural plants](flora-generation.md) now use CPU detail selection with optional GPU visibility, indirect draws and current-frame Hi-Z.
The [experiment history](geometry/flora-progress.md) tracks the ridge, soldier and mountain comparisons.
General cooked mesh selection and a persistent GPU scene remain open.

Wire the cooked levels into real depth and color draws. Compare each choice with the CPU selector.
Keep a stable instance ID through moves, hiding, breakage and editor picks.
Upload changed records into a persistent GPU scene. Share geometry across placements.
Group indirect draws by pipeline and resolve materials by index. Check optional Vulkan device features at startup.
Use the existing draw path if a required feature is unavailable.

Draw previously visible candidates at their current poses. Build a depth pyramid from this frame.
Test the remaining candidates conservatively against it and draw survivors in the same frame.
Invalidate reuse on view, pose, bounds, page, material coverage or optic changes.
A stale depth result cannot veto a newly visible object.
Keep separate visibility for mirrors and portals. Retain offscreen contributors to lighting.

**Exit** at the [ADR 0050 exit tests](../adr/0050-gpu-driven-rendering.md#exit-tests).
Check 100,000 instances, at most 16 scene draw calls across bins and at most 0.3 ms CPU submission.
Require zero missed visible instances over 600 frames with cuts.
Report every overflow. Reserve required content first and use a complete coarse representation when capacity runs out.

### 2. Prove where finer selection pays

Compare whole-object levels against a small offline cluster prototype on a cliff, tree crown, building and equipped character.
Measure triangles per visible pixel, rejected work, geometry time, memory and picture error.
Advance where a large object forces invisible detail or loses visible detail at the same budget.

Follow [asset steps 8 and 9](assets/plan.md#step-8-meshlets).
Start with 64 vertices and 64 triangles per cluster. Group adjacent clusters, simplify the group and split the result again.
Lock shared borders and preserve material, UV, normal and deformation seams.
Quantize shared positions consistently. Include quantization in the error.
Store conservative bounds and monotonic parent error in a directed acyclic graph.
Verify identical cook hashes, exact finest triangle coverage and watertight mixed levels.
Version the cooked block and cache key. Retain the discrete chain for old content and the hardware floor.

Select the coarsest complete set of groups within projected error.
Use the nearest view depth, transform scale and actual sample density from [geometry LOD §5](geometry-lod.md).
Test near-plane crossings, shear and orthographic views.
Use compute traversal and indexed indirect draws first.
At each group, refine only when the parent exceeds tolerance and the complete replacement fits.
Have all members use the same group bounds and error for that decision.
Test that each source region has exactly one representation along every traversal path. Reuse the selection across depth and color for the same view.
**Exit** when the GPU matches an independent source projection and saves measured work at matched quality.

### 3. Bound memory and survive rapid changes

Keep hierarchy metadata and a complete coarse root resident for admitted assets.
Account for both before accepting a world cell. Use [shared residency](world-streaming.md) and the existing texture budget.
Pack finer groups into independently validated pages. Deduplicate requests across instances.
Prioritize visible error reduction per byte, including the matching material mips.
Limit reads, decompression and uploads per frame. Consume feedback asynchronously.

Switch an entire replacement group only when all dependencies are ready.
Pin its ancestor until the switch completes. Retire old pages after in-flight frames finish.
Reject stale generations after edits or eviction. Keep the ancestor on late, corrupt or missing pages.
Report the actual error and time above tolerance during fallback.
**Exit** with no holes, duplicate surfaces, unbounded queues or synchronous frame waits under forced eviction, slow reads, camera cuts and reloads.

### 4. Prove the ridge and the scope together

Run the sampling experiment in parallel with step 1. Use a fixed, fully resident scene to isolate sampling from streaming.
The game lens magnifies one 1× render. Extra triangles alone cannot reveal missing samples.
The [geometry viewer](scopes.md#native-detail-in-the-geometry-viewer) now tests a magnified projection and a 1× exterior in one G-buffer.
Compare both paths against a narrow-field reference at the same eye and pose.

Prototype a single projection with more raster samples per degree inside the lens cone.
Use an invertible mapping and bound triangle distortion through subdivision near the transition.
Apply the same mapping to visibility, the scope portal, depth, material gradients, lighting reconstruction, motion and picking.
Keep 1× scale and resolution outside the glass. Charge the extra samples to the frame.
Measure the cost of a larger raster and the error at the rim.
[ADR 0052](../adr/0052-scopes-are-a-screen-space-lens.md) specifies the current uniform 1× frame.
Record a revised decision before shipping a change to that contract. Keep the single camera and avoid a second scene capture.

Once steps 2 and 3 pass, use local pixels per degree for geometry, terrain, grass and texture requests.
Start requests during aim entry, with a small margin for motion. Avoid refining the full mountain range.
Keep a complete coarse image during rapid sweeps. Measure frames to first resolved detail after each stop.

**Exit** with the existing [scope checks](../../crates/render/tests/scope_picture.rs) green.
Add a pair of slats separated by 0.75 base pixels. At 4× the separation spans 3 lens pixels.
Require two distinct peaks and a visible gap in the presented lens during a pan and at rest.
Check that the same gap stays open between moving branches. Compare time to detail with warm and cold pages.
If this fails, keep the current optic and report the fidelity gap separately.

### 5. Extend the same selection policy across content

| Work | Implementation and dependency | Evidence to advance |
|---|---|---|
| Terrain and buildings | Use W4 depth tests and W5 stitched terrain. Keep heightfields on their own hierarchy. Select fine insets, cliff clusters and far stand-ins together. | Cross 16 km, turn back and zoom. Check ridges, wall openings, seams and 5 cm separation at 16 km. |
| Trees and shrubs | Instance reusable forks and leaf groups. Start with opaque leaves. Compare area-preserving groups with W7 impostors. Test volumetric groups only where those fail. | Match sky gaps, crown silhouettes, backlighting and wind at 100 m, 1 km and 4 km. Cut a branch and revisit after eviction. |
| Grass and understory | Retain [paint, guides and distant tufts](foliage.md). Add view-dependent refinement to distance grids. Share wind at distance. Bound simulation separately from draws. | Replay the grass flight, zoom across a slope and walk through it. Check clumps, ground contact, overdraw and concealment. |
| Weapons and gear | Use rigid instances per moving part. Preserve sockets, sight apertures, webbing and magazine gaps. Coordinate texture mips with geometry. | Compare close and third-person crops through aim and reload. Inspect edges, stitching, metal, polymer and cloth under moving light. |
| Soldiers | Start with the [character pipeline](../plans/character-pipeline-roadmap.md) and discrete skinned levels. Bound clusters over poses and wind. Preserve weights across borders. Use the discrete path for uncertified poses. | Compare face, fingers, straps and silhouette across crouch, turn and sprint. Check clipping, detached equipment and motion against full skinning. |
| Lighting and materials | Keep lighting reach independent of view distance. Preserve [instance and bone invalidation](../../crates/render/src/gpu/skinning.rs). Test W6 and W7 canopy shading separately. | Pan under moving sunlight. Check for missing shade, flicker, texture lag or a change in stored light from a geometry switch alone. |

For each row, compare an isolated asset and the combined encounter.
Use the same source identity for picking and edits across all representations.
Keep gameplay collision and animation events independent of the displayed level.

### 6. Accelerate only measured bottlenecks

Keep tier 0 discrete indirect and tier 1 compute clusters as comparison paths.
Test tier 2 mesh shaders if index expansion costs more than 15% of geometry time.
Test tier 3 compute rasterization only if small triangles dominate after culling.
Compare depth, visibility, material identity and final color across paths at matched settings.
Require a repeatable whole-frame saving on the target device before automatic selection.
Fall back on unsupported features, image failure or regression.

## Performance and acceptance

Use the [preset targets](../engine/quality-settings.md) and keep the [moving stress goal](rendering/perf-review.md) separate.
The numbers below are targets. No new measurements accompany this proposal.

| Run | Resolution | Whole frame | Initial geometry error |
|---|---|---|---|
| RTX 4070 High | 1440p | 8.3 ms, 120 FPS | 1 px |
| RTX 2060 or RX 6600 Medium | 1440p | 16.6 ms, 60 FPS | 1.25 px |
| GTX 1060 6 GB or RX 580 Low | 1080p | 16.6 ms, 60 FPS | 2 px |
| Steam Deck | 800p | 25 ms, 40 FPS with a 30 FPS floor | Low as a starting point |
| RTX 4070 moving stress | 1080p | 5 ms, 200 FPS | Record the selected profile |

Run release builds on real devices. Pin commit, content hashes, driver, resolution, profile and camera path.
Record cold entry separately from 3 warm replays. Include cuts, scope sweeps, wind and the busiest encounter.
The proposed gate passes if each warm run's p95 wall time fits the frame limit.
Report median, p95, p99, worst frame, missed frames and longest hitch for both cases.
Record CPU submission, GPU pass timestamps, residency, uploads and streaming stalls separately.
The [geometry ceilings](geometry-lod.md#8-low-preset-gtx-1060-6gb-1080p) and W4–W7 ceilings share one frame.
Do not sum overlapping GPU timers or claim a win from fewer triangles alone.

Use [geometry LOD §9](geometry-lod.md#9-verification-harness-and-mutation-tests) for cracks, projection and transitions.
Compare stand-in switches against 4/255 and ordinary level changes against 16/255 with motion and exposure controlled.
Compare masked regions against the full-detail reference. Record canopy coverage, sky gaps and visible character pixels across profiles.
Require zero lost marked gaps and zero changes to the visibility of marked targets.
Save full frames, difference images and matching crops. Review them at display size and in motion.
Judge art against the reference shots separately from numerical parity with Genos source assets.

## Diagnostics and regression tests

Extend the W3 probes on the [shared command catalogue](debugging.md). These are proposed interfaces.
Expose per-frame and per-instance dumps, overlays, heatmaps, snapshot and restore.
Round-trip settings through [EngineSettings, MCP and the debug menu](../engine/settings-principles.md).
Record requested and effective values with a reason for every fallback.

| Failure or setting | Probe and test |
|---|---|
| Missing object, wrong bin, capacity, occlusion | `geom_metrics` and `geom_pick` report stable ID, rejection reason, capacity and draw bin. Disable the second pass on a camera cut. |
| Wrong error, bias, fade, seam or raster path | Show selected and requested levels, projected error, border IDs, path and pass times. Unlock a border or reverse the error test. |
| Page budget, late refinement or upload spike | Residency view shows bytes, queue age, generation, pinned ancestor and missing mips. Withhold one child page. |
| Density, reach, wind or patch flicker | Layer view shows seed, coverage, retained count, guide time and profile transition. Remove a protected bush. |
| Blurred lens or unstable pose | Show samples per degree, deformation bounds and time to detail. Force 1× sampling or freeze bounds during a turn. |

Use deterministic CPU tests for the cook, dependency closure and profile selection.
Use lavapipe for correctness. Put new picture checks in [gate_presented.rs](../../crates/render/tests/gate_presented.rs).
Register their named guards in [ci-gate-knockout.sh](../../scripts/ci-gate-knockout.sh).
Require the intended failure with each guard disabled. Run Vulkan validation before pushing renderer work.

## Networking

Follow the [core networking plan](core-networking/plan.md#interest-and-relevancy).

- Replicated state — No geometry choices. Existing entity state, placement data and break events retain their owners.
- Authority — The server controls interest, collision and hits. A client selects rendering detail only for available content.
- Prediction / rollback — No geometry prediction. Apply corrected poses and invalidate affected bounds.
- Determinism — Stable content IDs, cook hashes and placement seeds. Local timing and page choices never enter simulation checksums.
- Headless server — Load the simulation subset without render pages, GPU visibility or an optic. Zoom cannot grant interest in a distant entity.

## Technical references

- [Epic, How Nanite works](https://dev.epicgames.com/documentation/en-us/unreal-engine/nanite-virtualized-geometry-in-unreal-engine) describes view-dependent clusters and streaming. Genos starts with discrete indirect draws.
- [Fortnite Chapter 4, Preserve Area, Wind animation and Grass](https://www.unrealengine.com/tech-blog/bringing-nanite-to-fortnite-battle-royale-in-chapter-4) motivates the coverage test. Genos keeps interactive guides and breakable branches.
- [Epic, Nanite Foliage](https://dev.epicgames.com/documentation/unreal-engine/nanite-foliage) describes experimental assemblies, skinning and voxels. Measure reuse first. Volumetric foliage remains an experiment.
