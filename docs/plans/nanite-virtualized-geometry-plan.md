# Nanite virtualized geometry plan

Status: decisions locked (24 Dec 2026). This document is a multi-phase plan for full UE5-style Nanite virtualized geometry across Genos Engine. It changes no runtime code or defaults until Phase 0 begins.

This plan unifies Unreal Engine 5 Nanite architecture, Nanite streaming, and Nanite asset preparation rules with Genos Engine. It covers both the engine runtime and the mesh generation, checking, and authoring tools.

## 1. Outcome and constraints

**Target outcome.** Every art asset in Genos Engine (props, architecture, terrain, foliage, weapons, gear, and characters) authors at source detail, passes automated Nanite-readiness checks, cooks into a crack-free cluster directed acyclic graph (DAG) with compressed streaming pages, and renders through a GPU-driven pipeline with bounded VRAM and zero visible LOD pop.

**Primary constraint.** Genos Engine keeps one Vulkan renderer ([ADR 0003](../adr/0003-one-vulkan-renderer-moltenvk-on-macos.md), [ADR 0007](../adr/0007-native-calls-go-to-the-system-and-vulkan.md)) and supports a GTX 1060 6 GB / RX 580 hardware floor ([ADR 0050](../adr/0050-gpu-driven-rendering.md) Tier 0). Every Nanite tier (cluster DAG, mesh shaders, compute software rasterizer, visibility buffer) must keep Tier 0 indirect drawing as a working fallback that matches the same picture within gate tolerance.

**Core check.** A 100,000-instance dense scene with high-poly art assets renders within the device frame budget (8.3 ms at 1440p on RTX 4070 High; 16.6 ms at 1080p on GTX 1060 Low), with 0 false-negative culls, 0 silhouette cracks, luminance switch delta <= 16/255 (<= 4/255 for far stand-ins), and bounded streaming VRAM with zero synchronous frame stalls.

## 2. Existing repository inventory

Genos Engine already has substantial foundations. Build on these files and do not duplicate them.

| Area | Current state | Existing code and records |
|---|---|---|
| Architecture and tiers | Tier 0–3 raster path, bindless materials, persistent GPU scene, two-pass Hi-Z, and reversed-Z are defined. Decisions 4 and 5 are accepted. | [ADR 0050](../adr/0050-gpu-driven-rendering.md), [virtual-geometry.md](../systems/virtual-geometry.md), [geometry-lod.md](../systems/geometry-lod.md) |
| Offline cook | `genos-cook` links `meshopt = "0.6"` (cook-only). Stage 1 discrete 4-level LOD chain (50/25/12.5%) with `LockBorder` and certified two-sided surface error bound is implemented in `.gcook` v2. | `crates/cook/src/lod.rs`, `crates/cook/src/format.rs`, `crates/cook/Cargo.toml` |
| Runtime loader and selector | `genos-load` decodes `.gcook` v2, keeps the LOD chain, and provides CPU projected-error selection with shear-safe scale and 10% hysteresis. | `crates/load/src/cooked.rs`, `crates/load/src/lod.rs` |
| Page streaming and VRAM budget | View-driven texture mip streaming, page miss fallback, and VRAM budget enforcement exist for textures and shape blocks. | `crates/load/src/stream.rs`, `crates/load/src/pages.rs`, `crates/load/src/vram.rs`, `crates/render/src/material_stream.rs`, `crates/render/src/budget.rs` |
| GPU culling and Hi-Z prototype | Procedural plants already run compute frustum/occlusion culling (`plant_cull.comp`), current-frame Hi-Z (`plant_hiz.comp`), and indirect draws. General scene meshes still use CPU frustum culling (`in_view`), `MAX_OBJECTS = 8192`, and direct `vkCmdDraw`. | `crates/render/src/gpu/plant_pass.rs`, `crates/render/src/gpu/plant_hiz.rs`, `crates/render/shaders/plant_cull.comp`, `crates/render/shaders/plant_hiz.comp`, `crates/render/src/pack.rs`, `crates/render/src/aa_gpu.rs` |
| Lighting and GI integration | Lighting traces mesh SDFs and shades a world-anchored surface cache. Coarse proxy SDFs live in `.gbake`. | [ADR 0012](../adr/0012-gi.md), `crates/bake/`, `crates/render/src/mesh_field.rs` |
| Mesh authoring and build tools | `genos-mesh-build` forces high-poly master to low-poly cage projection plus baked normal/AO/curvature maps. `genos-meshcheck` validates topology, UVs, skin weights, rig fit, pose stress, and discrete triangle budgets. `genos-meshasset` stores parts, manual LODs, material slots, rig, clips, and collision shapes. | `crates/meshkernel/src/build_asset.rs`, `crates/meshkernel/src/bin/genos_mesh_build.rs`, `crates/meshcheck/src/`, `crates/meshasset/src/`, `crates/source/src/` |
| Debug binary and benchmarks | `debug/geometry` (`genos-geometry-view`) runs ridge, forest, soldier, and weapon benchmarks, including the 406,756-placement botanical valley (`--scene botanical`, `--cover-test`). | `debug/geometry/src/`, [geometry.md](../systems/geometry.md), [flora-generation.md](../systems/flora-generation.md) |
| Procedural foliage and wind | `crates/foliage` generates seeded trees, shrubs, and grass with shared `branch_parts`, 31-segment breakable tree skeletons with 120 Hz damped springs, advected wind waves, and sphere/chassis contacts. Cosmetic plants currently use vertex WPO (`strands.glsl`). | `crates/foliage/src/procedural.rs`, `crates/foliage/src/tree.rs`, `crates/render/src/foliage/`, `crates/render/shaders/strands.glsl`, [foliage.md](../systems/foliage.md) |
| Agent art skills | Art skills enforce low-poly cage workflows and stage gates. | `skills/genos-engine/SKILL.md`, `skills/mesh-editing/SKILL.md`, `skills/hard-surface-weapons/SKILL.md`, `skills/humanoid/SKILL.md`, `skills/mesh-critique/GATES.md`, `skills/pbr-materials/SKILL.md` |

## 3. ADR alignment and conflicts

- **ADR 0050 (GPU-driven rendering):** Aligned. Decisions 4 (bindless materials) and 5 (tiered raster paths: Tier 0 indirect, Tier 1 cluster DAG indirect, Tier 2 mesh shaders, Tier 3 compute software rasterizer) are accepted. Decisions 1–3 and 6–8 (persistent GPU scene, two-pass Hi-Z, GPU LOD, far stand-ins, reversed-Z) move from proposed to accepted in Phase 1.
- **ADR 0012 (GI):** Aligned with a named boundary. GI SDFs and surface-cache cards continue to bake from a fixed coarse proxy mesh (`.gbake`), never from streamed micro-clusters. Anthony's 11 Dec 2026 ruling in ADR 0050 supersedes ADR 0012's earlier ban on mesh shaders and software rasterization by requiring Tier 0 indirect fallback.
- **ADR 0020 and ADR 0035 (Asset pipeline and cooked load):** Aligned. `meshopt` stays cook-only in `crates/cook`. `genos-render` never links `meshopt`. `.gcook` bumps from version 2 to version 3 while retaining v2 discrete chains for backward compatibility and Tier 0 fallback.
- **ADR 0044 (Agent source assets) and ADR 0049 (World streaming):** Aligned. Cluster pages integrate into `AssetId`-keyed shared residency and world-cell admission.
- **ADR 0052 (Scopes are a screen-space lens):** Open for revision. Scopes will use Nanite-native rendering (local pixels-per-degree for DAG cut and streaming priority, plus a revised ADR 0052 if a dedicated narrow-frustum visibility-buffer pass or non-uniform projection proves cleaner and faster than a 1x screen-space lens).

## 4. Mapping UE5 Nanite concepts to Genos Engine

### 4.1 Architecture pillars (UE5 Tutorial 1)

| Nanite pillar | Genos Engine design | Target tier |
|---|---|---|
| Clusters (micro-meshes, 64–128 tris) | Cook partitions meshes with `meshopt_buildMeshlets` (64 vertices, 64 triangles initially; benchmark 128 triangles for Tier 2/3). Each cluster stores a tight bounding sphere, cone bounds for backface culling, quantized positions, and material range. | Tier 1+ |
| Hierarchical Cluster DAG | Bottom-up grouping of 4–8 spatially adjacent clusters, locked shared boundary edges (`LockBorder`), QEM simplification with UV/normal attribute preservation, re-partitioning into parent clusters, and monotonic parent error bounds (Karis 2021; Cignoni 2005). | Tier 1+ |
| GPU-driven culling | Persistent 48-byte GPU instance buffer (ADR 0050), two-pass Hi-Z occlusion culling (Pass 1 previous visible -> build Hi-Z -> Pass 2 test remaining), hierarchical BVH/DAG traversal in compute, cluster frustum + Hi-Z + backface cone + sub-pixel rejection. | Tier 0 (instance), Tier 1+ (cluster) |
| Dual rasterization (HW + SW) | Large-triangle clusters route to hardware rasterization (`vkCmdDrawIndexedIndirectCount` on Tier 1, `VK_EXT_mesh_shader` on Tier 2). Sub-pixel and micro-triangle clusters (projected bounding box <= threshold pixels) route to a compute software rasterizer using 64-bit atomics (`depth << 32 | vis_id`) on Tier 3. | Tier 1 (HW indirect), Tier 2 (mesh shader), Tier 3 (SW compute) |
| Visibility Buffer and 1x1 shade binning | Visibility buffer stores packed `(instance_id, cluster_id, triangle_id)` plus `D32_SFLOAT` reversed-Z. A material classification pass bins visible pixels by material ID and runs compute shading to reconstruct barycentrics and screen derivatives, eliminating 2x2 quad helper-lane overdraw on micro-triangles. Built directly in Phase 3. | Tier 1+ (Phase 3) |
| Trade-offs and exclusions | Translucent, alpha-blended, and heavy WPO/deforming materials stay on the hardware raster path or certified discrete fallback until measured. Simple low-poly planes stay on Tier 0 indirect when cluster overhead exceeds savings. | All tiers |

### 4.2 Streaming architecture (UE5 Tutorial 2)

| Streaming stage | Genos Engine design |
|---|---|
| Storage (disk / NVMe) | `.gcook` v3 separates the **always-resident root block** (DAG hierarchy nodes, cluster group metadata, and coarsest root cluster page) from **streamable fixup pages** (compressed 64 KB–128 KB cluster pages, LZ4 or bit-packed quantized streams). |
| System RAM transit | `genos-asset-io` async I/O thread reads requested pages into a bounded staging ring. `genos-jobs` decodes and validates page checksums off the frame thread. |
| Fixed VRAM streaming pool | Fixed-size GPU buffer pool configured by preset (`max_resident_cluster_mb`: Low 128 MB, Med 256 MB, High 512 MB), accounted inside `crates/render/src/budget.rs` alongside texture mips (`crates/load/src/stream.rs`). |
| GPU feedback loop | During GPU DAG traversal, a cluster group whose projected error exceeds `lod_error_px` but whose child pages are non-resident writes a deduplicated `(asset_id, page_id, priority)` entry to a GPU request buffer. The CPU reads the buffer only after the frame fence completes (zero current-frame stalls). |
| Atomic group switch and eviction | A parent group stays pinned until every child page in its replacement group finishes uploading and pointer fixup completes. Eviction uses LRU weighted by screen importance, never evicting root pages or pages used by in-flight frames. Stale generations from hot-reload or eviction are rejected safely. |

### 4.3 Seven essential model preparation rules (UE5 Tutorial 3)

Every rule becomes a concrete engine check in `crates/meshcheck`, a build behavior in `crates/meshkernel` (`genos-mesh-build`), and an authoring rule in `skills/`.

| # | UE5 Nanite rule | Tooling and pipeline change in Genos Engine |
|---|---|---|
| 1 | **Geometry density** (match hero vs. prop tier; avoid wasteful ultra-density) | Replace rigid low-poly-only triangle caps in `crates/meshcheck/src/budget.rs` with asset-role density tiers (`hero`, `prop`, `architecture`, `foliage`) reporting triangles per m^2, estimated cluster count, and cooked disk footprint. |
| 2 | **Topology and triangle shape** (avoid long, thin sliver triangles) | Add a sliver-triangle check in `crates/meshcheck/src/topology.rs` (aspect ratio and minimum interior angle). Add an optional edge-split / triangle-regularize pass in `crates/meshkernel` before cook. |
| 3 | **Intersecting and hidden geometry** (remove internal/overlapping faces to avoid overdraw) | Add an interior/self-intersection and coplanar-overlap detector in `crates/meshcheck` (using `genos-mesh` BVH ray/triangle tests) that flags hidden faces and wasted cluster area. |
| 4 | **Correct object scale** (real-world metres, unit transform scale) | Enforce metre-scale bounds checks in `crates/meshcheck` and warn in scene validation (`crates/scene`) when an instance applies non-uniform scale or extreme scale (< 0.25x or > 4.0x) that distorts error projection and HW/SW raster routing. |
| 5 | **Splitting large objects** (modular parts for culling and streaming) | Add a part-extent check in `crates/meshcheck` and `genos-meshasset` that flags monolithic meshes exceeding a spatial threshold (for example > 16 m bounding diagonal for props/architecture) and recommends or executes modular splitting into sub-parts. |
| 6 | **UVs and Lerp UVs** (preserve UV continuity during simplification) | Add attribute-weighted simplification (`meshopt_simplifyWithAttributes`) in `crates/cook/src/lod.rs` and cluster DAG cook, interpolating UVs across collapses while locking UV chart seams. Add a UV seam-stretch and chart-count check in `crates/meshcheck/src/uv.rs`. |
| 7 | **Decoupled collision** (never use high-poly render mesh as physics collider) | Enforce in `crates/meshasset`, `genos-mesh-build`, and `crates/cook` that every Nanite-mode asset ships explicit simple collision shapes (box, sphere, capsule, convex hull, or low-poly proxy <= 256 tris) in the `Sim` subset. High-poly render clusters never enter `genos-physics` or the headless server. |

### 4.4 Nanite Foliage: Assemblies, Voxels, and Dynamic Wind (UE 5.7)

Traditional foliage relies on alpha-tested cards (severe pixel overdraw) and World Position Offset (WPO) wind shaders (which tear or break tracking against clustered and voxelized LODs). UE 5.7 replaces that workflow with three coupled pillars. Real-world UE 5.7 testing shows that voxelizing monolithic static foliage alone yields minimal gains; performance scales only when Assemblies, Voxels, and Nanite Skinning work together.

| UE 5.7 pillar | Genos Engine design | Existing hook |
|---|---|---|
| **Nanite Assemblies** (modular part instancing inside one asset) | Extend `MeshAsset` and `.gcook` v3 so a tree or shrub asset stores a small library of reusable part meshes (trunk, branch forks, needle sprays, leaf clusters) plus local part transforms and bone attachments. One cooked part library serves thousands of plant placements, cutting disk and VRAM footprint while keeping individual part culling. | `crates/foliage/src/procedural.rs` (`branch_parts`), `crates/render/src/foliage/plant_lod.rs` (`PlantLods::add_branched`) |
| **Nanite Voxels** (volumetric distant representation) | Replace coarse triangle decimation and alpha cards on distant canopies, pine needles, and grass with pixel-sized volumetric voxels stored on the coarsest DAG nodes. Voxels preserve projected canopy area, sky gaps, backlighting normals, and bone indices, transitioning to high-resolution triangles up close without LOD pop or concealment loss. | `crates/render/src/gpu/` (Tier 3 SW compute rasterizer), [virtual-geometry.md](../systems/virtual-geometry.md) coverage gates |
| **Nanite Skinning and Dynamic Wind** (skeletal foliage replacing WPO) | Drive foliage motion through GPU skeletal skinning (`crates/render/src/gpu/skinning.rs`) instead of material WPO (`strands.glsl`). At cook time, inspect geometry, skin weights, and wood-vs-leaf tags (including attached Assembly parts) to compute per-bone mass, center of mass, center of pressure, and cumulative wind-catching area up the hierarchy. Feed those values into the existing wind advection and interactive push-capsule contacts (`Contact::from_body`, vehicle impacts, blasts). | `crates/foliage/src/tree.rs` (31-segment tree skeleton), `crates/foliage/src/lib.rs` (wind and contacts), `crates/render/src/gpu/skinning.rs` |

**Foliage authoring rules.** Do not author foliage as flat alpha-cutout cards where opaque leaf/needle geometry fits the cluster budget. Export modular branch/leaf parts into a Nanite Assembly with skeletal weights and wood/leaf density tags, and avoid material WPO on voxelized foliage.

## 5. Multi-phase implementation plan

Each phase is independently verifiable. Stop and measure before advancing to the next hardware tier.

### Phase 0: Tooling foundation and Nanite-ready asset preparation

- **Depends on:** Existing `crates/meshcheck`, `crates/meshasset`, `crates/meshkernel`, `crates/source`, and `skills/`.
- **Change:**
  - `crates/meshcheck`: Add `--nanite` check profile implementing all 7 rules (density tier, sliver aspect ratio, hidden/overlapping faces, metre scale, modular part extent, UV seam/lerp readiness, and decoupled collision presence), plus foliage checks (flag alpha-masked leaf cards, WPO on virtual foliage, and missing assembly reuse or skeletal weights).
  - `crates/meshasset` and `crates/source`: Add `geometry_mode: discrete | virtual` and optional `assembly` part-instance records (part ref, local transform, bone attachment, wood/leaf density tag) on `MeshAsset`. In `virtual` mode, manual `_lodN` entries are optional, while explicit simple `collision` shapes and a coarse GI proxy (auto-generated or authored) are required.
  - `crates/foliage`: Add an assembly export path on `PlantRecipe` that emits reusable trunk, branch, spray, and leaf-cluster parts with skeletal bone weights and wood/leaf tags instead of one flattened static mesh.
  - `crates/meshkernel` (`build_asset.rs`, `genos_mesh_build.rs`): Add `--mode virtual` and make it the default for new builds (keeping `--mode cage` available as an explicit opt-in for legacy assets). In `virtual` mode, `genos-mesh-build` keeps the high-poly master geometry (regularizing extreme slivers if requested), preserves UVs, bakes only surface material maps (albedo/ORM/material_id/tint_mask) without forcing a low-poly normal-map cage, and generates a lightweight collision hull + GI SDF proxy.
  - `skills/`: Update `skills/genos-engine/SKILL.md`, `skills/mesh-editing/SKILL.md`, `skills/hard-surface-weapons/SKILL.md`, `skills/humanoid/SKILL.md`, `skills/pbr-materials/SKILL.md`, and `skills/mesh-critique/GATES.md` with the Nanite authoring workflow and the 7-rule stage gates.
- **Proof:**
  - Unit tests in `crates/meshcheck`, `crates/meshasset`, and `crates/meshkernel` with planted defects for all 7 rules (each rule must fail on a bad fixture and pass on a clean fixture).
  - Run `genos-mesh-build --mode virtual` and `genos-meshcheck --nanite` on `assets/test/meshes/test_rifle.json` and a high-poly test fixture. Verify `build_report.json`, decoupled collision shape count, and 0 findings from `genos-assets check`.
- **Transition:** Unlocks authoring and converting all art assets into Nanite-ready sources while the runtime pipeline is built. Existing `--mode cage` assets remain untouched and continue to load.

### Phase 1: Persistent GPU scene, reversed-Z, and Tier 0 indirect rendering

- **Depends on:** Existing `crates/render/src/gpu/plant_pass.rs`, `plant_hiz.rs`, `crates/cook/src/lod.rs`, and [ADR 0050](../adr/0050-gpu-driven-rendering.md).
- **Change:**
  - `crates/render`: Promote the plant GPU culling prototype to a general persistent GPU scene buffer (48-byte instance records, delta uploads, capacity setting 256k Low / 1M High, removing the `MAX_OBJECTS = 8192` cap in `pack.rs`).
  - Flip depth buffer to reversed-Z `D32_SFLOAT` with infinite far plane across depth prepass, G-buffer, reflections, fog, and scopes.
  - Wire cooked discrete LOD chains (`.gcook` v2) into GPU compute frustum + two-pass Hi-Z occlusion culling and `vkCmdDrawIndexedIndirectCount` binned by pipeline (opaque, alpha-tested, skinned, foliage) with bindless material indexing.
  - Add `GeometrySettings` implementing `EngineSettings` in `crates/scene/src/settings.rs`, plus MCP commands (`get_geometry_settings`, `set_geometry_settings`, `geom_metrics`, `geom_pick`) and `debug/geometry` HUD controls.
- **Proof:**
  - Lavapipe correctness tests in `crates/render/tests/geometry_lod.rs` and `gate_presented.rs` (registered in `scripts/ci-gate-knockout.sh`), plus `cargo run -q -p genos-lighting-tools --bin vk-validation-gate --` with 0 validation errors.
  - Owner PC (`debug/geometry`): ADR 0050 exit tests — 100,000 instances in <= 16 draw calls, <= 0.3 ms CPU submission, 0 false-negative culls over 600 frames with camera cuts, 5 cm plane separation at 16 km without z-fighting.
- **Transition:** Establishes the permanent Tier 0 fallback floor required by ADR 0050. If any later tier fails a gate, `geometry.raster_path = auto` falls back here cleanly.

### Phase 2: Offline Cluster DAG cook and `.gcook` v3 format

- **Depends on:** Phase 0 (asset metadata and collision decoupling) and existing `crates/cook/src/lod.rs` (`meshopt = "0.6"`).
- **Change:**
  - `crates/cook`: Add `crates/cook/src/cluster_dag.rs`. Benchmark cluster limits (64v/64t, 64v/128t, and 128v/128t) against hardware occupancy, compression ratio, and cull efficiency, then lock the winning cluster size into `.gcook` v3. Quality presets (Low / Med / High) do **not** require separate cooked cluster sizes; one cooked DAG serves all quality presets via runtime `lod_error_px` and `max_resident_cluster_mb`. For each mesh primitive:
    1. Optimize vertex cache and overdraw, then partition into leaf clusters with `meshopt_buildMeshlets` using the benchmark-selected vertex/triangle limit.
    2. Build adjacency graph across clusters; partition into groups of 4–8 spatially adjacent clusters (graph partitioning with minimized cut edges).
    3. Lock group-external boundary vertices, simplify each group by ~50% using `meshopt_simplifyWithAttributes` (interpolating UVs and normals, locking seams), compute certified surface error, and enforce monotonic parent error (`parent_error = max(child_errors) + group_error`).
    4. Split simplified group into parent clusters and repeat until a single root cluster remains.
    5. Quantize cluster positions relative to cluster bounds (preserving shared border quantization so mixed levels stay watertight), compute bounding spheres and backface cones, and pack into fixed-size compressed pages (root page + streamable child pages).
  - `crates/cook/src/format.rs` and `crates/load/src/cooked.rs`: Bump `.gcook` to v3 with a versioned cluster-DAG section, an optional **Assembly** part-instance table, cook-time skeletal wind-physics metadata (per-bone mass, center of mass, center of pressure, cumulative wind-catching area), and root/page directory, keeping the v2 discrete chain for Tier 0 fallback and the separate `Sim` collision subset hash.
- **Proof:**
  - Deterministic CPU tests in `crates/cook` and `crates/load`: two cooks produce identical SHA-256 bytes; finest leaf clusters match source triangle count exactly; every cut across the DAG covers every source triangle region exactly once with zero boundary cracks; planted unlocked-border mutation fails the crack test.
  - Verify `LoadProfile::Sim` loads collision and bounds with 0 cluster bytes read.
- **Transition:** Unlocks Phase 3 (Tier 1 GPU cluster culling) and Phase 4 (cluster page streaming) in parallel.

### Phase 3: GPU cluster DAG traversal, Visibility Buffer, and 1x1 shade binning

- **Depends on:** Phase 1 (persistent GPU scene + Hi-Z) and Phase 2 (`.gcook` v3 cluster DAG).
- **Change:**
  - `crates/render`: Upload DAG hierarchy nodes and cluster buffers (fully resident first to isolate traversal and visibility-buffer correctness from streaming).
  - Add compute DAG traversal shader (`cluster_cull.comp`): traverse from root nodes using a GPU work queue, evaluate projected error `e * s * H / (2 * d * tan(fov/2))` against `lod_error_px` (with nearest depth corner, shear-safe scale, and local scope pixels-per-degree), perform frustum + two-pass Hi-Z + backface cone culling, and emit visible cluster draws into `vkCmdDrawIndexedIndirectCount`.
  - Implement the **Visibility Buffer** (`R64_UINT` or split depth + packed `(instance_id, cluster_id, tri_id)` target) filled by the cluster hardware raster pass, followed by material classification (`vis_classify.comp`) and **1x1 compute shade binning** (`vis_shade.comp`) that reconstructs barycentrics, vertex attributes, and analytic screen-space derivatives (`ddx`/`ddy`) for bindless PBR materials and writes into the existing lighting inputs.
  - Add debug view modes (`view cluster`, `view dag_level`, `view overdraw`, `view hiz`, `view vis_bins`) to `debug/geometry` and `crates/render/src/debug_view.rs`.
- **Proof:**
  - Lavapipe + `gate_presented.rs` + `ci-gate-knockout.sh`: silhouette crack test (0 background pixels inside LOD0 silhouette), error oracle (CPU reprojection deviation <= `lod_error_px + 0.5 px`), pop test (luminance delta <= 16/255), visibility-buffer parity vs. Tier 0 G-buffer, and GPU-vs-CPU cull completeness (0 false negatives).
  - Planted mutations (unlock border, reverse error test, drop distance term, skip Hi-Z pass 2) all fail their respective gates.
  - Owner PC (`debug/geometry`): benchmark 64v/64t vs. 64v/128t vs. 128v/128t on ridge, forest, and hero-prop scenes; measure geometry time, shade-bin time, triangles per visible pixel, and VRAM vs. Tier 0.
- **Transition:** Delivers crack-free Nanite LOD and visibility-buffer shading while keeping Tier 0 discrete indirect as the fallback floor.

### Phase 4: Cluster page streaming and bounded VRAM pool

- **Depends on:** Phase 2 (root + streamable pages), Phase 3 (GPU DAG traversal), and existing `crates/load/src/stream.rs` + `crates/render/src/budget.rs`.
- **Change:**
  - `crates/load`: Add `crates/load/src/cluster_stream.rs` sharing the VRAM budget and relevancy rules of `stream.rs` and [world-streaming.md](../systems/world-streaming.md). Keep hierarchy metadata and root pages always resident for admitted assets.
  - `crates/render`: Allocate a fixed VRAM cluster pool (`max_resident_cluster_mb`). Have `cluster_cull.comp` check page residency during DAG traversal: if a child page is missing, draw the resident parent cluster and append a deduplicated page request to the GPU feedback buffer.
  - Consume the feedback buffer asynchronously after the frame fence; schedule async disk reads on `genos-asset-io` and decode on `genos-jobs`; upload pages within a per-frame byte/time cap; atomically flip parent-to-child pointers only when all pages in a replacement group are ready; defer page retirement until in-flight frames complete.
  - Coordinate cluster page priority with `material_stream.rs` so geometry detail and texture mips refine together.
- **Proof:**
  - Deterministic CPU tests for dependency closure, atomic group flip, stale-generation rejection on hot-reload, and LRU eviction order.
  - Lavapipe and owner PC stress tests under forced eviction, artificial slow I/O, rapid camera cuts, and hot-reload: 0 holes, 0 duplicate surfaces, 0 synchronous frame waits, and resident bytes <= `max_resident_cluster_mb`.
- **Transition:** Removes VRAM scaling limits for large worlds and high-poly asset libraries.

### Phase 5: Dual Rasterization (Compute SW Rasterizer + Mesh Shaders) and Nanite Voxels

- **Depends on:** Phase 3 (Visibility Buffer + DAG traversal) and Phase 4 (cluster page streaming) passing all gates.
- **Change:**
  - **Tier 2 (`VK_EXT_mesh_shader`):** Replace indirect draw emission for the HW visibility-buffer queue with task/mesh shaders that cull and emit clusters directly when supported.
  - **Tier 3 (Compute SW Rasterizer into the Phase 3 Visibility Buffer):**
    - Split visible clusters in `cluster_cull.comp` into two queues: **HW raster queue** (clusters with large projected triangles or near-plane clips) and **SW compute raster queue** (clusters whose triangles are below the pixel-area threshold).
    - Implement compute triangle rasterizer (`cluster_sw_raster.comp`) writing packed `(depth, instance_id, cluster_id, tri_id)` into the Phase 3 Visibility Buffer via 64-bit atomics.
    - Add **Nanite Voxel** compute rasterization (`cluster_voxel_raster.comp`) for distant porous foliage DAG nodes, feeding the same Visibility Buffer and 1x1 compute shade pipeline.
  - Device startup (`crates/render/src/gpu/opening.rs`) probes `VK_EXT_mesh_shader`, `shaderInt64`, and 64-bit buffer/image atomics to select `geometry.raster_path = auto`.
- **Proof:**
  - Parity test on owner PC: Tier 2 and Tier 3 match Tier 0/Tier 1 depth, material ID, and final lit color within gate tolerance across `instances_100k`, `terrain_16km`, `sponza`, and the 406,756-placement botanical valley.
  - Whole-frame benchmark on RTX 4070 (1440p High <= 8.3 ms) and GTX 1060 (1080p Low <= 16.6 ms, falling back to Tier 0/1).
- **Transition:** Completes full UE5 Nanite dual-rasterization and foliage voxel parity while preserving the GTX 1060 floor.

### Phase 6: Content-wide rollout across all art asset categories

- **Depends on:** Phase 0 (tooling) and Phases 3–4 (cluster DAG + streaming).
- **Change:**
  - **Static props, architecture, and weapons:** Switch default `genos-mesh-build` profile to `--mode virtual`. Preserve sockets, sight apertures, and moving-part rigid sub-instances.
  - **Terrain and cliffs:** Keep heightfields on `crates/terrain`, cook cliff/rock overlays and far stand-ins as cluster DAGs, and unify screen-error selection.
  - **Foliage (trees, shrubs, grass):** Author and cook plants as **Nanite Assemblies** (reusable trunk, branch, spray, and leaf-cluster parts) driven by **GPU skeletal Nanite Skinning** and cook-time wind-physics metadata (replacing material WPO on trees/shrubs while keeping `crates/foliage` interactive wind waves, breakable trunks, and body/vehicle push capsules). Add **Nanite Voxels** on the coarsest DAG nodes of porous canopies (gated on Tier 3 compute rasterization and measured against area-preserving triangle clusters and W7 impostors in `debug/geometry --scene botanical --cover-test`). Keep concealment and sky gaps invariant across quality profiles.
  - **Skinned characters:** Start on certified discrete skinned levels while validating GPU-skinned cluster bounding-box expansion (`crates/render/src/gpu/skinning.rs`) and border-weight preservation across poses; keep discrete fallback for uncertified rigs.
  - **Lighting and scopes:** Keep `.gbake` SDFs decoupled from cluster streaming. Pass local pixels-per-degree from `crates/render/src/scope.rs` into cluster selection and page priority.
- **Proof:**
  - `debug/geometry` combined encounter replay (ridge + forest + soldier + weapon + 8x scope + moving sun + wind).
  - Run `genos-meshcheck --nanite` and `genos-assets check` (0 findings) across all production and test fixtures.
- **Transition:** All engine art assets run on the virtualized geometry pipeline.

## 6. Observability, settings, and debug binary

Follow [docs/agent-rubric.md](../agent-rubric.md) rows 1–2 and [docs/engine/settings-principles.md](../engine/settings-principles.md).

- **Debug binary:** Extend `debug/geometry` (`genos-geometry-view`) on shared `genos-debug` scaffolding with scene picker, checkpoints (`ridge`, `forest_dense`, `hero_prop`, `scope_slats`, `zfight`, `evict_stress`), reset/loop, deterministic replay, live sliders, guided-review panel, and headless CLI/MCP drive. Output writes to `./genos-debug/geometry/` (overridden by `--out`).
- **Settings (`GeometrySettings` implementing `EngineSettings`):**
  - `lod_error_px` (Low 2.0, Med 1.25, High 1.0)
  - `lod_bias` (f32)
  - `hiz` (bool, default on)
  - `cluster_lod` (bool)
  - `max_resident_cluster_mb` (Low 128, Med 256, High 512)
  - `raster_path` (`auto` | `indirect` | `mesh` | `software`)
  - `sw_raster_tri_px` (float threshold for HW vs. SW split)
  - `stream_upload_budget_mb` (per-frame upload ceiling)
  - CLI flags win over `GENOS_GEOM_*` environment mirrors. Round-trip through MCP (`get_geometry_settings`, `set_geometry_settings`) and the debug menu.
- **Failure modes and probes:**

| Failure mode or tunable | Probe (MCP / CLI / overlay) |
|---|---|
| Missing object, wrong bin, or false-negative occlusion | `geom_metrics` + `geom_pick` (stable ID, rejection reason, bin, pass). `view hiz`. |
| Silhouette cracks, wrong error projection, or LOD pop | `geom_pick` (selected vs. requested cluster/group ID, projected error, border flags). `view cluster`, `view dag_level`. |
| Streaming thrash, late refinement, or VRAM overshoot | `geom_stream_stats` (resident MB, budget MB, queue depth, page misses, pinned ancestors, upload ms, evictions). `view residency`. |
| HW/SW raster split imbalance or quad overdraw | `geom_raster_stats` (HW vs. SW cluster/triangle counts, SW atomic contention, shade bin counts, pass GPU ms). `view raster_path`, `view overdraw`. |
| Foliage assembly bloat, voxel transition pop, or wind tearing | `geom_foliage_stats` (unique assembly parts, instanced part count, triangle vs. voxel cluster split, skeletal wind ms, concealment cover delta). `view voxel`. |
| Asset violates one of the 7 Nanite preparation rules | `genos-meshcheck --nanite --json` (per-rule counts and offending face/part IDs). |
| Reproducing a transient streaming or culling fault | `geom_snapshot` and `geom_restore` (camera, resident page set, settings). |

## 7. Networking contract

Follow [docs/systems/core-networking/plan.md](../systems/core-networking/plan.md):

- **Replicated state:** None for geometry choices. `AssetId` and `Sim` subset hashes replicate through existing entity and asset relevancy; cluster pages and DAG cuts stay local.
- **Authority:** The server controls interest, collision, and hit registration using the `Sim` collision subset. The client chooses cluster detail only for resident assets in interest.
- **Prediction / rollback:** No geometry prediction. Rollback applies corrected entity transforms and invalidates affected instance bounds in the GPU scene.
- **Determinism:** Cook outputs (`.gcook` v3 and `Sim` collision hash) are byte-deterministic across machines. Local page residency, GPU culling, and raster tier never enter simulation checksums.
- **Headless server:** Loads `LoadProfile::Sim` only (simple collision shapes and bounds). Zero cluster pages, zero Vulkan device, zero visibility buffer.

## 8. Locked decisions

Decisions confirmed by Anthony on 24 Dec 2026:

1. **Full-plan execution and default build mode:** Implement the complete Nanite pipeline end-to-end. Make `genos-mesh-build --mode virtual` the default in Phase 0 (keeping `--mode cage` as an explicit opt-in for legacy assets).
2. **Cluster vertex/triangle size:** Benchmark 64v/64t, 64v/128t, and 128v/128t in Phases 2–3 and lock the winning size into `.gcook` v3. One cooked DAG serves all quality tiers; Low / Med / High quality sliders control `lod_error_px`, `max_resident_cluster_mb`, and `raster_path` rather than cooking separate cluster sizes per quality preset.
3. **Visibility Buffer timing:** Build the Visibility Buffer and 1x1 compute shade binning directly in Phase 3.
4. **Skinned characters:** Keep skinned characters on discrete LODs until Phase 6, then graduate them to GPU-skinned cluster DAGs.
5. **Scopes (ADR 0052):** Revise ADR 0052 as needed so scopes use full Nanite-based rendering (local pixels-per-degree for DAG traversal and streaming priority, plus a dedicated narrow-frustum visibility-buffer pass or non-uniform projection if measured better).
6. **Nanite Foliage:** Ship Nanite Assemblies and skeletal Dynamic Wind across Phases 0–3, and add Nanite Voxels into the Visibility Buffer in Phase 5.
7. **Hardware floor and CI:** Keep the GTX 1060 / RX 580 Tier 0 indirect fallback (ADR 0050). Lavapipe stays the software-Vulkan fallback for CI correctness gates and no-GPU agent visual evaluation.

## 9. References

- Epic Games, [How Nanite Works in UE5 (Architecture & Performance Breakdown)](https://dev.epicgames.com/community/learning/tutorials/l05k6/unreal-engine-how-nanite-works-in-ue5-architecture-performance-breakdown)
- Epic Games, [How Nanite Streaming Works (CPU vs. GPU Performance Trade-Offs)](https://dev.epicgames.com/community/learning/tutorials/9m9YE/unreal-engine-how-nanite-streaming-works-cpu-gpu-performance-trade-offs)
- Epic Games, [7 Essential Rules for Preparing Models for Nanite in UE5](https://dev.epicgames.com/community/learning/tutorials/7xG1b/7-essential-rules-for-preparing-models-for-nanite-in-unreal-engine-5)
- Epic Games, [Nanite Foliage (Unreal Engine 5.7 Documentation)](https://dev.epicgames.com/documentation/unreal-engine/nanite-foliage?application_version=5.7&lang=en-US)
- Brian Karis, "A Deep Dive into Nanite Virtualized Geometry", SIGGRAPH 2021 Advances in Real-Time Rendering
- Paolo Cignoni et al., "Batched Multi Triangulation", IEEE Visualization 2005
- Ulrich Haar and Sebastian Aaltonen, "GPU-Driven Rendering Pipelines", SIGGRAPH 2015
- Ned Greene et al., "Hierarchical Z-Buffer Visibility", SIGGRAPH 1993

## 10. Implementation status (24 Dec 2026)

All six phases (Phases 0–6) are implemented, compiled to Vulkan 1.3 SPIR-V, and verified with deterministic test suites and the headless `genos-geometry-view --nanite-check` probe.

| Phase | Implemented modules and shaders | Verification |
|---|---|---|
| Phase 0 | `crates/meshcheck/src/nanite.rs` (`--nanite`, `--asset-role`), `crates/meshasset/` (`GeometryMode::Virtual`, `AssemblyPart`, `gi_proxy`), `crates/meshkernel/src/build_asset.rs` (`--mode virtual` default + collision/GI proxies), `crates/foliage/src/assembly.rs` (`PlantRecipe::generate_assembly`), `skills/` (6 art skills updated) | `genos-meshcheck` (28 passed), `genos-meshasset` (17 passed), `genos-meshkernel --test build_game_mesh` (6 passed), `genos-foliage` (40 passed) |
| Phase 1 | `crates/scene/src/geometry.rs` (`GeometrySettings`), `crates/debug/src/commands_geometry.rs` (9 MCP probes), `crates/render/src/gpu_scene.rs` (48-byte `GpuInstanceRecord`, up to 1M instances), `crates/render/src/reversed_z.rs` (5 cm @ 16 km), `scene_cull.comp`, `scene_hiz.comp` | `genos-scene` (54 unit + integration passed), `genos-debug --lib` (55 passed), `genos-render --test gpu_scene` (4 passed) |
| Phase 2 | `crates/load/src/cluster_dag.rs`, `crates/cook/src/cluster_dag.rs`, `.gcook` v3 (`format.rs`, `cooked.rs`, v2 backward compatible) | `genos-cook` + `genos-load` (all passed, 7/7 in `cluster_dag`) |
| Phase 3 | `crates/render/src/nanite_vis.rs`, `cluster_cull.comp`, `vis_hw.vert`, `vis_hw.frag`, `vis_classify.comp`, `vis_shade.comp` (64-bit VisBuffer + 1x1 compute shade binning) | `genos-render --test nanite_vis` (7 passed; 5 SPIR-V modules valid) |
| Phase 4 | `crates/load/src/cluster_stream.rs` (`ClusterStreamPool`, fixed VRAM pool, post-fence feedback, atomic group flip, deferred retirement, SHA-256 + generation checks, snapshot/restore) | `genos-load --test cluster_stream` (8 passed) |
| Phase 5 | `crates/render/src/nanite_raster.rs`, `cluster_sw_raster.comp` (64-bit atomic SW raster), `cluster_voxel_raster.comp` (4x4x4 foliage `VoxelBrick`), `cluster_task.task`, `cluster_mesh.mesh` (Tier 2 `GL_EXT_mesh_shader`), `DeviceRasterCaps` + `select_raster_tier` (GTX 1060 / lavapipe floor preserved) | `genos-render --test nanite_raster` (6 passed; 4 Vulkan 1.3 SPIR-V modules valid) |
| Phase 6 | `crates/render/src/nanite_skin.rs` (pose-expanded bounds, border-weight certification, `NaniteScopeView`), `crates/foliage/src/dynamic_wind.rs` (skeletal Dynamic Wind solver, zero WPO), `debug/geometry/src/nanite_probe.rs` (`--nanite-check`), [ADR 0052](../adr/0052-scopes-are-a-screen-space-lens.md) Nanite Scope amendment | `genos-geometry-view --nanite-check`: `clusters=83 dag_levels=7 root_bytes=2912 stream_bytes=258368 reuse=45.33x wind_bones=58 pass=true` |

### Measured cluster-size benchmark (24x48 UV sphere)

- `64v/64t`: 73 clusters, 3.55 vertex reuse ratio, 39.1 bytes/triangle
- `64v/128t`: 59 clusters, 3.68 vertex reuse ratio, 38.1 bytes/triangle (fits NVIDIA 64v/126t mesh-shader output limit)
- `128v/128t`: 37 clusters, 3.92 vertex reuse ratio, 36.5 bytes/triangle (lowest cluster count and bytes/triangle)

### Production cutover validation (26 Dec 2026)

All six production cutover stages (Stages 1–6) are complete on branch `nanite/production-cutover`. `NanitePass` now handles all opaque 3D geometry with a free-list GPU pool (`MAX_POOL_SSBO_BYTES = 1984 MiB`), parallel and background runtime clustering, live post-fence `GpuPageRequest` feedback + `ClusterStreamPool` residency for cooked `.gcook` v3 DAGs, and `GeometrySettings` wiring. On RTX 4070 `assault-element` (`long_rise_turn_profile`, 65 km valley, `15,555` meshes), Stage 6 achieves `1637.9 ms` Frame 1 (vs `1767.2 ms` Legacy), `1937.3 ms` cold Lap 0 / `92.3 ms` max hitch / `8 >50ms` frames (vs `2105.4 ms` / `102.2 ms` / `13 >50ms` Legacy), `992.8 ms` warm Lap 1 / `0 >20ms` frames (vs `1041.3 ms` Legacy), and `1.399 ms` median `gbuffer` GPU time (vs `3.029 ms` Legacy, 2.17x faster). Full stage checklists and evidence live in [nanite-production-cutover-plan.md](nanite-production-cutover-plan.md).
