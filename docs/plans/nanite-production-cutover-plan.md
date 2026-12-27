# Nanite Production Cutover Plan

Worktree: `/home/zanven/worktree/github.com/anthonyposchen/genos-engine/nanite/production-cutover`
Branch: `nanite/production-cutover`
Architecture reference: [nanite-virtualized-geometry-plan.md](nanite-virtualized-geometry-plan.md)

## Goal

Make `NanitePass` the only opaque 3D geometry path in Genos Engine across rigid
meshes, cooked `.gcook` v3 scenes, terrain, instanced foliage, and skinned
characters. Keep only non-opaque and screen-space passes outside Nanite:
glass, water, mirrors, portals, particles, froxels, wireframe, UI overlays,
and GI SDFs.

## Completed Stages

### Stage 1: Unified Multi-Mesh `NanitePass` Foundation — DONE (`b0eeb555`)

- [x] Switch default `ClusterLimits` to `LIMITS_128_128` in `crates/load/src/cluster_dag.rs`.
- [x] Upgrade `nanite_common.glsl` and all Nanite shaders to 64-byte full-affine `GpuInstanceTransform`, 48-byte `ClusterVertex`, `VisibleCluster` indirection, and scope/scissor masking.
- [x] Build `NaniteScenePack`, 30-bit Morton runtime clusterer (`build_runtime_clusters`), 0-attachment HW VisBuffer pipeline (`vkCmdDrawIndexedIndirectCount`), `D32_SFLOAT` depth resolve (`nanite_depth_resolve`), and multi-mip Reversed-Z Hi-Z builder.
- [x] Verify workspace build, 20 Nanite tests, 0 VVL errors, Mesa lavapipe parity, and visual output (`multi_batch_hybrid.png`).

### Stage 2: Rigid Opaque Scene, Cooked `.gcook` v3, glTF, and Terrain Cutover — DONE (`dd66ee22`, `b34fc890`)

- [x] Align `vis_shade.comp` PBR shading, `object_id == 0` preservation, two-sided flag packing, normal Z reconstruction, and Bayer dither with `gbuffer.frag`.
- [x] Preserve decoded `.gcook` v3 `ClusterDag`s on `World::cooked_dags`.
- [x] Route all rigid opaque `DrawKind::Fixed`, rigid `DrawKind::Mesh`, `.gcook` v3 `ClusterDag`s, `DrawKind::Terrain` (with CPU `terrain_morph`), and heightfield `Shader::Mesh` draws through `NaniteWorldCompiler` and `NanitePass` with `gpu_shapes` at 0 bytes for rigid worlds.
- [x] Support multi-view scope/monitor rendering, near-plane clipped homogeneous barycentrics, scoped per-buffer barriers, and lazy `wait_flight`.
- [x] Verify `nanite_presented` (3/3), `cooked_package` (3/3), `pbr_parity`, `reflections_frame`, `occlusion`, `froxel_gpu`, 0 VVL/sync errors, knockout red check, and visual output (`world_room_nanite_only.png`).

### Stage 3: Foliage Assemblies, Skeletal Dynamic Wind, and Voxels Cutover — DONE (`7a7135f4`)

- [x] Route all instanced `World::add_plants` and `PlantLods` foliage through `NanitePass` with 128v/128t clusters, 4-bone bottom-up skeletal dynamic wind (zero WPO), and distant 4x4x4 voxel bricks (`foliage/nanite_foliage.rs`).
- [x] Delete legacy `crates/render/src/gpu/plant_pass.rs` and `crates/render/src/gpu/plant_inputs.rs`.
- [x] Convert `vis_classify.comp` and `nanite_shade_args.comp` to a 2-pass compact material worklist with constant `width * height * 4` byte `bin_pixels` (3.6 MB at 720p, down from 354 MB).
- [x] Add monotonic buffer-generation tracking to descriptor keys, 2x geometric scratch growth, and split single-view Nanite vis/depth from deferred shade so legacy foreground `MAT_STRAND` passes do not overwrite via `atomicMin`.
- [x] Port anisotropic `filtered_material`, `grass_cover`, and `terrain_material` into `vis_shade.comp`.
- [x] Tighten distant foliage voxel switch (`dist > (220 * height).max(80)`) and sub-pixel 1x1 voxel splatting with vertical canopy shading.
- [x] Verify workspace build, `gate_presented` (56/57; the 1 failure `landscape_props_block_the_sun_until_hidden` is a pre-existing infinite-Reversed-Z `_far` issue), `nanite_presented` (4/4 on RTX 4070 + lavapipe + red knockout), 0 VVL/sync errors, and side-by-side visual parity on botanical forest `ridge-100.png` (`plant_raster.draws == 0`).

### Stage 4: Skinned Meshes (`DrawKind::SkinnedMesh`) to Nanite Skinning — DONE (`c9bd6d94`)

- [x] Widen `skin_cache.rs` compute barrier to `COMPUTE_STAGE | VERTEX_STAGE` so HW vertex, SW compute, and VisShade compute safely read `Transforms`.
- [x] Add `NANITE_INST_FLAG_SKIN_DQS` and `NANITE_INST_FLAG_SKIN_CORRECTIVE` plus exact DQS + corrective helpers (`skin_dqs.glsl` parity) to `nanite_common.glsl`, `nanite_skin_dqs.glsl`, `vis_hw.vert`, `cluster_sw_raster.comp`, and `vis_shade.comp`.
- [x] Bind per-flight `bone_bufs[slot]` (`Bones`) and `skin_cache.output(slot)` (`Transforms`) via double-buffered descriptor sets in `NanitePass` with zero per-frame descriptor churn and scoped barriers.
- [x] Route eligible `DrawKind::SkinnedMesh` draws (excluding `MAT_STRAND`) through `NaniteWorldCompiler` with bind-pose `morph`, hidden triangle range skipping, per-vertex `joints`/`weights` packing, and pose-expanded `SkinnedClusterBounds`.
- [x] Delete legacy `crates/render/src/gpu/skin_draws.rs` and `crates/render/src/gpu/plant_hiz.rs`, and wire `SkinDrawStats` / Hi-Z visible count directly from Nanite GPU culling (`QueueCounts`).
- [x] Add live animated skinned character proof test and PNG capture (`nanite_skinned_character.png`) in `crates/render/tests/nanite_presented.rs`.
- [x] Verify `cargo build --workspace`, `skinned_regions` (all checks pass on RTX 4070 + lavapipe; crowd `visible=Some(65)` and distant `visible=Some(130)` with `gpu_shapes live_bytes=0`), `nanite_presented` (5/5 + red knockout), `gate_presented` (56/57, zero regressions), 0 VVL/sync errors, and eyes-on review of `nanite_skinned_character.png`.

### Stage 5: Final Legacy Opaque Removal, Caller Migration, and End-to-End Verification — DONE

- [x] Route `MAT_VIEWMODEL` (weapons and scope bodies) exclusively through `NanitePass` with exact `scope_portal.glsl` ray-disc portal cutting and zoomed-view skipping (`scope_picture` 9/9 PASS, including `the_lens_makes_no_render_image` with 0 legacy shape bytes).
- [x] Wire `view_quality.far` draw-distance clipping into Nanite (`vis_hw.frag`, `cluster_sw_raster.comp`, `vis_shade.comp`) while preserving infinite Reversed-Z (`crates/scene/src/camera.rs`, ADR 0050 Decision 7), bringing `gate_presented` to 57/57 (100% PASS).
- [x] Document retained non-primary / specialized passes outside the primary opaque Nanite VisBuffer: non-opaque/screen-space passes (`glass`, `water`, `particles`, `froxels`, `wireframe`, UI overlays, GI SDFs), offscreen planar mirror/portal views (`reflections_frame.rs::draw_scene_spans`), and specialized overlay surfaces (`MAT_STRAND` grass blades, `MAT_DETAIL_HEIGHT`, `MAT_OCCLUSION`, runtime finish, alpha-cutout `cutoff > 0`).
- [x] Delete dead legacy plant and skin shaders (`plant_cull.comp`, `plant_hiz.comp`, `plant_depth.vert`, `plant_depth.frag`, `skin_draws.comp`), remove dead `build.rs` rules and `PLANT_DRAW` branches in `gbuffer.vert`/`gbuffer.frag`, extract `gpu/times.rs`, and shrink `crates/render/src/gpu.rs` (392,419 B <= 401,716 B) and `crates/render/src/pack.rs` (102,163 B <= 102,400 B) below `scripts/max-file-size.sh` ceilings.
- [x] Audit callers across `examples/stress` (42/42 lib tests), `examples/camera`, `debug/geometry` (`--nanite-check` pass, botanical forest 4.24 ms median GPU time on RTX 4070 vs 9.80 ms legacy — 2.3x faster, `plant_raster.draws == 0`), and `editor` (all presets including `LightingPreset::Fallback` route through Nanite).
- [x] Run final full verification suite: `cargo build --workspace`, 433/433 crate unit tests (`genos-render`, `genos-load`, `genos-cook`, `genos-scene`), `gate_presented` (57/57), `scope_picture` (9/9), `skinned_regions` (1/1), `nanite_presented` (5/5 on RTX 4070 + lavapipe + 5/5 RED under `GENOS_KNOCKOUT=nanite_vis_gbuffer --features knockout`), 36/36 additional render GPU/parity tests, Khronos VVL + `VK_LAYER_VALIDATE_SYNC=1` (17/17 PASS, 0 VVL errors, 0 SYNC-HAZARDs), and eyes-on visual verification of `world_room_nanite_only.png`, `multi_batch_hybrid.png`, `nanite_foliage_voxels.png`, `nanite_skinned_character.png`, and botanical forest `ridge-100.png`.

## Post-Cutover Optimization and Hitch Elimination

### Stage 5.5: Real-Game Profiling, 2-Pass Reprojected Hi-Z, and VRAM OOM Fix — DONE (`284ee43d`..`61b701a9`)

- [x] Depth-first per-view Nanite Early-Z, native `MAT_OCCLUSION`, non-refined `MAT_DETAIL_HEIGHT`, alpha-masked `cutoff > 0.0`, `O(V)` vertex welding, watertight 28.4 SW raster, and live `NANITE_MS` timing/counter probes (`284ee43d`, `4f51c961`).
- [x] 2-pass reprojected moving-camera Hi-Z occlusion culling (`cluster_cull.comp`, `nanite_post_args.comp`, `live.rs`) with pixel-exact parity regression test `nanite_two_pass_hiz_disoccludes_on_first_moved_camera_frame` (`6f4fda6a`), cutting dense-sector `gbuffer` from `7.79 ms` to `1.33 ms` avg (`2x` faster than Legacy `2.68 ms`).
- [x] Recycled `NaniteFrameUpload` heap capacities, `FastFxHasher`, and knockout parity for `SHAPE_GROWTH`, `TERRAIN_MORPH`, `NORMAL_DISTANCE`, and `NORMAL_ORIENTATION` (`80fd13af`, `50a6589b`).
- [x] Fixed live 4K playtest `VK_ERROR_OUT_OF_DEVICE_MEMORY`: moved all Nanite transfer staging buffers to host RAM (`Memory::Staging`) with automatic post-flight release (`buffers.rs:428` dropped from `719 MB` to `66 MB`), moved `terrain_morph` onto the GPU (`vis_hw.vert`, `cluster_sw_raster.comp`, `vis_shade.comp`, removing `fold_terrain_key` pool duplication), fed indexed `PackedVertices` directly into `build_runtime_clusters_terrain`, drained `retired_pool[other]` whenever the opposite flight is idle, added `reclaim_unconsumed_frame` across `OUT_OF_DATE` resizes, and added `pool_mb` + `nanite_pool_compact` probes (`61b701a9`). Steady-state VRAM dropped to `5.76 GB` vs Legacy `5.77 GB`.

### Stage 6: Production Streaming, Zero-Hitch Async Clustering, and Free-List GPU Pool — DONE

Real-world testing on `assault-element` (`long_rise_turn_profile`, 65 km valley, `15,555` un-cooked meshes) showed that steady-state rendering beat Legacy (`968 ms` vs `1041 ms` Lap 1, `1.32 ms` `gbuffer`), while cold-turn Lap 0 hitched up to `257.5 ms` (`183.7 ms` single-threaded CPU clustering + monolithic GPU buffer growth copies, vs `102.2 ms` Legacy). Stage 6 eliminates these hitches, enforces `< 2 GiB` SSBO safety ceilings, and wires live GPU-driven page streaming to meet the GTX 1060 6 GB hardware floor.

#### Stage 6A: Free-List Slotted GPU Geometry Pool (`crates/render/src/nanite_pool.rs`, `crates/render/src/gpu/nanite_pass/streaming.rs`)
- [x] Replace append-only monolithic pool growth and whole-pool compaction resets with `FreeListSpanAllocator` across `clusters`, `vertices`, and `indices` with a 3-frame GPU-safety cooldown (`POOL_COOLDOWN_FRAMES = 3`) before slot reuse (zero `wait_flight` stalls on eviction/reuse, zero whole-pool compaction freezes).
- [x] Support multi-range scatter delta uploads (`PoolWrite` coalescing + `vkCmdCopyBuffer` region batches in `streaming.rs`) backed by per-flight host-RAM `Memory::Staging` buffers (retaining up to `128 MiB` per flight, releasing `> 128 MiB` boot bursts after 4 flights, and dropping `> 128 MiB` CPU staging vectors off-thread).
- [x] Enforce dynamic VRAM pool ceilings from `VramBudget` and `GeometrySettings::max_resident_cluster_mb` with LRU eviction back to the free-list, coarser ramp steps (`grow_pool_capacity`), and a strict `MAX_POOL_SSBO_BYTES` (`1984 MiB`) / `MAX_POOL_VERTEX_BYTES` (`1920 MiB`) ceiling below `2 GiB` (`0x8000_0000`) so GLSL `vertices.length()` (`OpArrayLength`) never wraps signed 32-bit int on NVIDIA drivers.
- [x] Add deterministic unit tests for free-list allocation, 3-frame cooldown safety, coalescing, LRU eviction under strict VRAM caps (`free_list_lru_eviction_reuses_slots_without_bumping_epoch`), scatter-copy range packing, and `grow_pool_capacity_never_pads_ssbo_to_two_gib`.

#### Stage 6B: Multi-Threaded, Direct-Slice, and Background-Prefetch Runtime Clustering (`crates/render/src/nanite_worker.rs`)
- [x] Eliminate intermediate 64-byte `Vec<GpuVertex>` expansion for `DrawKind::Mesh`, `DrawKind::Terrain`, and `DrawKind::SkinnedMesh` (`build_direct_mesh_clusters`, `build_direct_terrain_clusters`, `build_direct_skinned_clusters`), and replace per-cluster `local_map: HashMap` in `build_runtime_clusters_inner` with an O(1) generation-stamped remapping table.
- [x] Cluster newly visible Nanite misses (including instanced foliage batches) in parallel across up to 6 worker threads (`std::thread::scope`, largest-first work stealing, deterministic insertion order) via `prepare_visible_clusters`.
- [x] Add a 3-thread persistent background prefetch pool (`NaniteWarmupWorker`, `"nanite-bg-0..2"`) scanning offscreen meshes and terrain patches in a rotating window (`4096` stride, 1 ms render-thread budget, VRAM headroom gate) so meshes entering the frustum during turns are already clustered off-thread.
- [x] Recycle CPU delta staging heap capacities across frames (`take_delta_recycling`) while keeping `readback` / `keep_pictures` frames synchronous and deterministic for all visual gates.

#### Stage 6C: Live `GpuPageRequest` Readback and `ClusterStreamPool` Residency Loop (`crates/render/src/nanite_stream.rs`)
- [x] Add per-flight post-fence `Memory::Readback` buffers (`live_feedback_cnt[2]`, `live_feedback_reqs[2]`) in `NanitePass` and collect GPU `GpuPageRequest` feedback after `wait_flight` / `wait_gpu` with zero current-frame stalls.
- [x] Upgrade cooked `.gcook` v3 `ClusterDag` handling via `NaniteStreamManager` and `World::attach_cooked_dag`: upload cluster metadata + root page immediately (`residency[root] = 1`, `residency[child] = 0`), reconstruct exact `child_group_id` mappings from `dag.groups`, decode both page (`flags == 0`) and child-group (`flags == 1`) requests into `ClusterStreamPool` with SHA-256 verification and free-list vertex/index allocation, patch cluster offsets atomically, flip group residency, and evict cold stream pages over budget with instant parent fallback.
- [x] Wire `world.scene.geometry` (`GeometrySettings`: `lod_error_px`, `lod_bias`, `hiz`, `cluster_lod`, `max_resident_cluster_mb`, `raster_path`, `sw_raster_tri_px`, `stream_upload_budget_mb`) into `NaniteWorldCompiler` and `live.rs`, expose `Renderer::nanite_stream_stats` / `Renderer::set_nanite_stream_budget`, and report live counters (`free_mb`, `evict`, `bg`, `reqs`, `strm_mb`) in `NANITE_MS`.
- [x] Add live GPU integration test `nanite_cooked_dag_live_gpu_streaming_and_parent_fallback` in `crates/render/tests/nanite_presented.rs` proving root-only start (`root_bytes=13008`) -> GPU `GpuPageRequest` feedback -> child page streaming (`fine_stream_bytes=159168`) -> forced eviction (`evictions=1`) -> instant root fallback with 0 holes and 0 VVL/sync errors (`nanite_cooked_streaming.png`).

#### Stage 6D: Multi-Level `.gcook` v3 Verification, Strict Budget Enforcement, and Real-Game Benchmarks
- [x] Verify `genos-cook` `.gcook` v3 multi-level Cluster DAGs stream end-to-end when loaded via `World` (root-page bounds, multi-level group reconstruction, `ClusterStreamPool` active over-budget eviction and re-stream).
- [x] Validate strict streaming caps (`GeometrySettings::max_resident_cluster_mb < 512` for 6 GB GPUs, forced budget eviction in `ClusterStreamPool` and `NaniteWorldCompiler`, and `< 2 GiB` SSBO clamping across all pool buffers).
- [x] Run full verification: `cargo build --workspace` (0 errors, 0 new warnings), `genos-render` (328 lib tests) + `genos-load` + `genos-cook` + `genos-scene` unit tests, 86/86 GPU tests under Khronos VVL + `VK_LAYER_VALIDATE_SYNC=1` (0 VVL errors, 0 SYNC-HAZARDs), red knockout checks (`shape_growth`, `terrain_morph`, `nanite_vis_gbuffer`), file-size checks under ceilings, `eyes-on` review of `nanite_cooked_streaming.png`, `nanite_skinned_character.png`, `nanite_foliage_voxels.png`, `return-0-v9.png`, `return-1-v9.png`, and `mountain-v9.png`, and `assault-element` RTX 4070 release benchmarks (`long_rise_turn_profile` Lap 0 `1937.3 ms` / max `92.3 ms` / `8 >50ms` vs Legacy `2105.4 ms` / max `102.2 ms` / `13 >50ms`; Lap 1 `992.8 ms` / med `7.18 ms` / max `14.4 ms` / `0 >20ms` vs Legacy `1041.3 ms` / med `8.20 ms` / max `14.1 ms`; Frame 1 `1637.9 ms` vs Legacy `1767.2 ms`; median `gbuffer` `1.399 ms` vs Legacy `3.029 ms`).

### Stage 7: Sidecar `.gcook` v3 Auto-Loading, 5 ms Interactive Slicing, and Production Merge — DONE (`55568ccb`..`977631fd`)

- [x] Add `genos-cook --sidecar` (`crates/cook/src/lib.rs`, `crates/cook/src/bin/genos-cook.rs`) to cook per-primitive Nanite Cluster DAG `.gcook` v3 sidecars next to `.glb`/`.gltf` files (skipping SDF baking and discrete v2 LODs), with <= 1 mm quantization clamped to exact `f32` integer range, face-normal and `[-1, -1]` UV fallbacks, bounded simplification error (`0.25 * geom_bounds.radius` using explicit inter-group locks without `LockBorder`), O(V) leaf vertex welding, and 32K-triangle Morton spatial chunking for multi-million-triangle canopies (`579 MB` `approach.glb` cooks in `12.5 s`; all 39 `assault-element` GLBs cook into `729 MB` in `16 s`).
- [x] Auto-load SHA-256-verified sidecar `<asset>.gcook` v3 DAGs in `genos_load::load_gltf_file` and `load_gltf_file_phased` (`crates/load/src/sidecar.rs`), attach them automatically in `World::import_parts` (`crates/render/src/gltf_draw.rs`, folding uniform `COLOR_0` and charging only root-page bytes in `pack.rs`), skip `ClusterStreamPool` tracking for single-page DAGs, and skip eviction scans when `evictions_total` is unchanged.
- [x] Add 5 ms interactive time-slicing for un-cooked runtime clustering on live frames (`nanite_worker.rs`, `nanite_world.rs`, `gpu.rs`), keeping boot and readback/capture frames complete and deterministic.
- [x] Clear all Vulkan validation errors (`vis_hw.frag` and `nanite_depth_resolve.frag` target `vulkan1.2`) and `SYNC-HAZARD-WRITE-AFTER-READ` on `feedback_cnt`/`requests` in `streaming.rs`: `cargo run -q -p genos-lighting-tools --bin vk-validation-gate --` reports `vk validation: clean` on lavapipe, and `nanite_presented` (8/8 including `sidecar_gcook_auto_loads_streams_and_renders_via_add_gltf`) reports 0 VVL errors and 0 sync hazards under `VK_LAYER_VALIDATE_SYNC=1`.
- [x] Verify cooked `assault-element` on RTX 4070 (`long_rise_turn_profile` Lap 0 `1774.9 ms` / max `45.11 ms` vs un-cooked `92.3 ms` and Legacy `102.2 ms`; Lap 1 `1035.6 ms` / avg `8.63 ms` / max `16.75 ms` / `0 >20ms`; live streaming `strm_mb=237.7`, `reqs=1212`, `pool_mb=1365.1`; `nanite_gpu_ms` median `1.458 ms`; `mountain_through_prism` `nanite_gpu_ms` median `1.265 ms`, `pool_mb=907.2`), `eyes-on` verified across `return-0.png`, `return-1.png`, `active-0.png`, and `mountain.png`, plus 280/280 `assault-element` locked lib and integration tests passing.

## Status

Stages 1–7 are complete and merged on `genos-engine` `master`. All 39 `assault-element` GLBs are cooked to Git LFS `.gcook` v3 sidecars and verified end-to-end.
