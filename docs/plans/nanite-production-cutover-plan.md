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

### Stage 4: Skinned Meshes (`DrawKind::SkinnedMesh`) to Nanite Skinning — DONE

- [x] Widen `skin_cache.rs` compute barrier to `COMPUTE_STAGE | VERTEX_STAGE` so HW vertex, SW compute, and VisShade compute safely read `Transforms`.
- [x] Add `NANITE_INST_FLAG_SKIN_DQS` and `NANITE_INST_FLAG_SKIN_CORRECTIVE` plus exact DQS + corrective helpers (`skin_dqs.glsl` parity) to `nanite_common.glsl`, `nanite_skin_dqs.glsl`, `vis_hw.vert`, `cluster_sw_raster.comp`, and `vis_shade.comp`.
- [x] Bind per-flight `bone_bufs[slot]` (`Bones`) and `skin_cache.output(slot)` (`Transforms`) via double-buffered descriptor sets in `NanitePass` with zero per-frame descriptor churn and scoped barriers.
- [x] Route eligible `DrawKind::SkinnedMesh` draws (excluding `MAT_STRAND`) through `NaniteWorldCompiler` with bind-pose `morph`, hidden triangle range skipping, per-vertex `joints`/`weights` packing, and pose-expanded `SkinnedClusterBounds`.
- [x] Delete legacy `crates/render/src/gpu/skin_draws.rs` and `crates/render/src/gpu/plant_hiz.rs`, and wire `SkinDrawStats` / Hi-Z visible count directly from Nanite GPU culling (`QueueCounts`).
- [x] Add live animated skinned character proof test and PNG capture (`nanite_skinned_character.png`) in `crates/render/tests/nanite_presented.rs`.
- [x] Verify `cargo build --workspace`, `skinned_regions` (all checks pass on RTX 4070 + lavapipe; crowd `visible=Some(65)` and distant `visible=Some(130)` with `gpu_shapes live_bytes=0`), `nanite_presented` (5/5 + red knockout), `gate_presented` (56/57, zero regressions), 0 VVL/sync errors, and eyes-on review of `nanite_skinned_character.png`.

## Remaining Plan

### Stage 5: Final Legacy Opaque Removal, Caller Migration, and End-to-End Verification — IN PROGRESS

- [ ] Migrate remaining opaque surface flags (`MAT_VIEWMODEL` scope portal cuts, `MAT_DETAIL_HEIGHT`, `MAT_OCCLUSION`, runtime finish, alpha-cutout `cutoff > 0`, and `MAT_STRAND` if feasible) or document any retained special-effect pass explicitly, so `scope_picture::the_lens_makes_no_render_image` passes 9/9 with zero legacy opaque `shapes` pages.
- [ ] Migrate planar mirror and portal scene spans (`reflections_frame.rs::draw_scene_spans`) off legacy opaque `self.draws`/`self.shapes` onto Nanite vertex/index/cluster buffers, or eliminate legacy opaque `raster_world` / `gbuffer_pipe` / `depth_pipeline` paths completely.
- [ ] Remove dead legacy opaque shaders and `build.rs` entries (`plant_cull.comp`, `plant_hiz.comp`, `plant_depth.vert`, `plant_depth.frag`, `skin_draws.comp`, unused `PLANT_DRAW` variants) and shrink `crates/render/src/gpu.rs` and `crates/render/src/pack.rs`.
- [ ] Audit and migrate all callers across `examples/stress`, `examples/camera`, `debug/*`, `editor`, and `crates/render/tests/*` (including checking the pre-existing `landscape_props_block_the_sun_until_hidden` far-clip behavior if in scope).
- [ ] Run final full verification suite: `cargo build --workspace`, RTX 4070 and Mesa lavapipe render/Nanite tests, Khronos VVL + `VK_LAYER_VALIDATE_SYNC=1` (0 errors), `scripts/ci-gate-knockout.sh`, `scripts/max-file-size.sh`, and eyes-on visual inspection of final screenshots across rigid room, hybrid scene, botanical forest, and skinned character.
- [ ] Commit Stage 5 cleanly and mark every step complete.
