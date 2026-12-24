//! Cached World -> Nanite compiler for rigid opaque scene geometry.
//!
//! Compiles rigid opaque `PackedDraw::Shape` entries (floors, ceilings, walls, solids,
//! un-cooked glTFs, terrain patches, and shader heightfields) into cached `128v/128t`
//! `GpuClusterRecord` clusters, converts cooked `.gcook` v3 [`genos_load::ClusterDag`]s
//! once with multi-primitive deduplication, and merges them with explicit
//! `world.nanite_batches` into a frame upload payload with geometry-hash caching.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use genos_load::ClusterDag;

use crate::foliage::nanite_foliage::{
    build_foliage_clusters, build_wind_bone_palettes, mul_mat4, plant_model_matrix,
    wind_bucket_base, CachedFoliageMesh, NANITE_INST_FLAG_TWO_SIDED, NANITE_INST_FLAG_WIND_MAT4,
    WIND_BONES_PER_CHAIN,
};
use crate::nanite_scene::{build_runtime_clusters, GpuVoxelBrick, NaniteScenePack};
use crate::nanite_vis::{
    GpuClusterRecord, GpuInstanceTransform, NaniteMaterialDesc, INVALID_GPU_ID,
};
use crate::pack::{build_shape, CopyRanges, ShapeSource};
use crate::world::{BoneDualQuat, DrawKind, World, MAT_BASE, MAT_PBR, MAT_TERRAIN};
use crate::NaniteClusterVertex;

/// Hybrid HW+SW raster threshold (triangle projected area in square pixels) for rigid world shapes:
/// large walls/floors/rooms route to HW VisBuffer (`vis_hw`), micro-triangles to SW compute.
const WORLD_SW_RASTER_TRI_PX: f32 = 32.0;

#[derive(Clone, Debug)]
struct CachedClusters {
    clusters: Vec<GpuClusterRecord>,
    vertices: Vec<NaniteClusterVertex>,
    indices: Vec<u32>,
}

struct ShapeSubmission {
    cache_key: u64,
    model: [f32; 16],
    object_id: u32,
    two_sided: bool,
    grass_cover: u32,
    material: NaniteMaterialDesc,
}

struct CookedSubmission {
    dag_addr: usize,
    model: [f32; 16],
    object_id: u32,
    two_sided: bool,
    materials: Vec<NaniteMaterialDesc>,
}

struct PlantPlacement {
    root: [f32; 3],
    height: f32,
    cos_yaw: f32,
    sin_yaw: f32,
    wind_base: u32,
}

struct PlantBatchSubmission {
    cache_key: u64,
    object_id: u32,
    material: NaniteMaterialDesc,
    tri_placements: Vec<PlantPlacement>,
    voxel_placements: Vec<PlantPlacement>,
}

/// Inputs for one instanced plant `PackedDraw::Shape` pushed into [`NaniteWorldCompiler`].
pub(crate) struct NanitePlantInput<'a> {
    pub key: u64,
    pub object_id: u32,
    pub color: [f32; 3],
    pub emission: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    pub material_flags: u32,
    pub obj_index: Option<usize>,
    pub placements: &'a [BoneDualQuat],
    pub branches: CopyRanges,
    pub eye: [f32; 3],
}

/// Inputs for one rigid opaque `PackedDraw::Shape` pushed into [`NaniteWorldCompiler`].
pub(crate) struct NaniteRigidInput<'a> {
    pub key: u64,
    pub model: [f32; 16],
    pub object_id: u32,
    pub color: [f32; 3],
    pub emission: [f32; 3],
    pub color_rect: [f32; 4],
    pub normal_rect: [f32; 4],
    pub roughness: f32,
    pub metallic: f32,
    pub material_flags: u32,
    pub two_sided: bool,
    pub grass_cover: u32,
    pub obj_index: Option<usize>,
    pub source: &'a ShapeSource,
}

/// Static geometry buffers uploaded to GPU only when `geometry_hash` changes.
pub(crate) struct NaniteStaticGeometry {
    pub clusters: Vec<GpuClusterRecord>,
    pub vertices: Vec<NaniteClusterVertex>,
    pub indices: Vec<u32>,
    pub candidates: Vec<[u32; 2]>,
    pub voxel_bricks: Vec<GpuVoxelBrick>,
    pub color_atlas_rgba: Option<(Vec<u8>, u32, u32)>,
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
}

/// Per-frame merged Nanite payload consumed by `Gpu::record_nanite_into_live_gbuf`.
pub(crate) struct NaniteFrameUpload {
    pub geometry_hash: u64,
    pub instances_hash: u64,
    pub bones_hash: u64,
    pub grass_cover_hash: u64,
    pub instances: Vec<GpuInstanceTransform>,
    pub materials: Vec<NaniteMaterialDesc>,
    pub bone_matrices: Vec<[f32; 16]>,
    pub grass_cover: Vec<BoneDualQuat>,
    pub geometry: Option<NaniteStaticGeometry>,
    pub has_work: bool,
    pub relative_z: f32,
    pub parallel_half: f32,
    pub view_forward: [f32; 3],
}

/// Persistent CPU cluster cache and per-frame World -> Nanite scene assembler.
#[derive(Default)]
pub(crate) struct NaniteWorldCompiler {
    shape_cache: HashMap<u64, CachedClusters>,
    dag_cache: HashMap<usize, CachedClusters>,
    foliage_cache: HashMap<u64, CachedFoliageMesh>,
    frame_shapes: Vec<ShapeSubmission>,
    frame_cooked: Vec<CookedSubmission>,
    frame_cooked_map: HashMap<(usize, [u32; 16]), usize>,
    frame_plants: Vec<PlantBatchSubmission>,
    frame_grass_cover: Vec<BoneDualQuat>,
}

impl NaniteWorldCompiler {
    /// Drop all cached CPU clusters on a world switch so memory never leaks across scenes.
    pub(crate) fn clear(&mut self) {
        self.shape_cache.clear();
        self.dag_cache.clear();
        self.foliage_cache.clear();
        self.frame_shapes.clear();
        self.frame_cooked.clear();
        self.frame_cooked_map.clear();
        self.frame_plants.clear();
        self.frame_grass_cover.clear();
    }

    /// Reset per-frame staging lists while keeping persistent CPU cluster caches warm.
    pub(crate) fn begin_frame(&mut self) {
        self.frame_shapes.clear();
        self.frame_cooked.clear();
        self.frame_cooked_map.clear();
        self.frame_plants.clear();
        self.frame_grass_cover.clear();
    }

    /// True when any terrain shape submitted this frame references a `grass_cover` disc index.
    pub(crate) fn needs_grass_cover(&self) -> bool {
        self.frame_shapes.iter().any(|s| s.grass_cover != 0)
    }

    /// Snapshot the packed `GrassNode` records (`pack.bones`) for terrain grass-cover shading.
    pub(crate) fn set_grass_cover(&mut self, nodes: &[BoneDualQuat]) {
        self.frame_grass_cover.clear();
        self.frame_grass_cover.extend_from_slice(nodes);
    }

    /// Push one instanced foliage/plant species batch into Nanite (near/mid `128v/128t`
    /// clusters with 4-bone skeletal dynamic wind + distant 4x4x4 `GpuVoxelBrick`s).
    /// Returns the number of placements accepted.
    pub(crate) fn push_plant_batch(&mut self, world: &World, input: &NanitePlantInput<'_>) -> usize {
        if input.placements.is_empty() {
            return 0;
        }
        let Some(DrawKind::Mesh {
            vertices,
            normals,
            colors,
            ..
        }) = input.obj_index.and_then(|i| world.objects.get(i)).map(|o| &o.kind)
        else {
            return 0;
        };
        if vertices.is_empty() {
            return 0;
        }

        let material = NaniteMaterialDesc::from_world_surface(
            input.color,
            input.emission,
            [0.0; 4],
            [0.0; 4],
            input.roughness,
            input.metallic,
            input.material_flags | MAT_BASE | MAT_PBR,
            true,
            0.0,
        );

        let is_branched = input.branches.head > 0 || input.branches.tail > 0;
        let total = input.placements.len();
        if !is_branched {
            return self.push_plant_slice(
                input.key,
                vertices,
                normals,
                colors,
                input.object_id,
                material,
                input.placements,
                input.eye,
            );
        }

        let alt_count = usize::try_from(input.branches.alternate).unwrap_or(0).min(total);
        let orig_count = total.saturating_sub(alt_count);
        let head = usize::try_from(input.branches.head).unwrap_or(0).min(vertices.len());
        let tail = usize::try_from(input.branches.tail).unwrap_or(0).min(vertices.len());
        let orig_end = vertices.len().saturating_sub(tail);

        let mut accepted = 0_usize;
        if orig_count > 0 && orig_end > 0 {
            accepted += self.push_plant_slice(
                input.key ^ 0x51A0_0001,
                &vertices[..orig_end],
                &normals[..orig_end.min(normals.len())],
                &colors[..orig_end.min(colors.len())],
                input.object_id,
                material,
                &input.placements[..orig_count],
                input.eye,
            );
        }
        if alt_count > 0 && head < vertices.len() {
            accepted += self.push_plant_slice(
                input.key ^ 0x51A0_0002,
                &vertices[head..],
                &normals[head.min(normals.len())..],
                &colors[head.min(colors.len())..],
                input.object_id,
                material,
                &input.placements[orig_count..],
                input.eye,
            );
        }
        accepted
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "internal helper caches one foliage species slice and splits near clusters vs distant voxels"
    )]
    fn push_plant_slice(
        &mut self,
        cache_key: u64,
        vertices: &[[f32; 3]],
        normals: &[[f32; 3]],
        colors: &[[f32; 3]],
        object_id: u32,
        material: NaniteMaterialDesc,
        placements: &[BoneDualQuat],
        eye: [f32; 3],
    ) -> usize {
        let cached = self
            .foliage_cache
            .entry(cache_key)
            .or_insert_with(|| build_foliage_clusters(vertices, normals, colors, 0));
        let has_clusters = !cached.clusters.is_empty();
        let has_voxels = cached.voxel_brick.occupied_count() > 0;
        if !has_clusters && !has_voxels {
            return 0;
        }

        let mut tri_placements = Vec::with_capacity(placements.len());
        let mut voxel_placements = Vec::new();
        for rec in placements {
            let root = [rec.real[0], rec.real[1], rec.real[2]];
            let height = rec.real[3].max(1.0e-3);
            let cos_yaw = rec.dual[0];
            let sin_yaw = rec.dual[1];
            let dx = root[0] - eye[0];
            let dy = root[1] - eye[1];
            let dz = root[2] - eye[2];
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            let use_voxel = has_voxels && {
                let voxel_switch_m = (220.0 * height).max(80.0);
                dist > voxel_switch_m
            };
            let item = PlantPlacement {
                root,
                height,
                cos_yaw,
                sin_yaw,
                wind_base: wind_bucket_base(root, cos_yaw, sin_yaw),
            };
            if use_voxel {
                voxel_placements.push(item);
            } else if has_clusters {
                tri_placements.push(item);
            } else if has_voxels {
                voxel_placements.push(item);
            }
        }
        let accepted = tri_placements.len() + voxel_placements.len();
        if accepted == 0 {
            return 0;
        }
        self.frame_plants.push(PlantBatchSubmission {
            cache_key,
            object_id,
            material,
            tri_placements,
            voxel_placements,
        });
        accepted
    }

    /// Push one eligible rigid opaque `PackedDraw::Shape` for the current frame.
    pub(crate) fn push_rigid_shape(&mut self, world: &World, input: &NaniteRigidInput<'_>) {
        let material = NaniteMaterialDesc::from_world_surface(
            input.color,
            input.emission,
            input.color_rect,
            input.normal_rect,
            input.roughness,
            input.metallic,
            input.material_flags,
            input.two_sided,
            0.0,
        );

        // Fast path: cooked `.gcook` v3 ClusterDag attached to this object.
        if let Some(dag) = input.obj_index.and_then(|i| world.cooked_dag(i)) {
            let dag_addr = std::ptr::from_ref(dag.as_ref()).addr();
            let model_bits = input.model.map(f32::to_bits);
            if let Some(&slot) = self.frame_cooked_map.get(&(dag_addr, model_bits)) {
                if let Some(existing) = self.frame_cooked.get_mut(slot) {
                    existing.materials.push(material);
                    existing.two_sided |= input.two_sided;
                }
                return;
            }
            self.dag_cache
                .entry(dag_addr)
                .or_insert_with(|| convert_cooked_dag(dag));
            if self
                .dag_cache
                .get(&dag_addr)
                .is_none_or(|c| c.clusters.is_empty())
            {
                return;
            }
            let slot = self.frame_cooked.len();
            self.frame_cooked.push(CookedSubmission {
                dag_addr,
                model: input.model,
                object_id: input.object_id,
                two_sided: input.two_sided,
                materials: vec![material],
            });
            self.frame_cooked_map.insert((dag_addr, model_bits), slot);
            return;
        }

        // Runtime-clustered path: Fixed floors/ceilings/walls/solids, un-cooked glTFs, terrain, shaders.
        let terrain_blend = input
            .obj_index
            .and_then(|i| world.objects.get(i))
            .and_then(|o| match o.kind {
                DrawKind::Terrain { blend, .. } => Some(blend),
                DrawKind::Fixed(_)
                | DrawKind::Mesh { .. }
                | DrawKind::SkinnedMesh { .. }
                | DrawKind::Shader { .. }
                | DrawKind::Particles { .. } => None,
            });
        let cache_key = match terrain_blend {
            Some(blend) => fold_terrain_key(input.key, blend),
            None => input.key,
        };
        let untextured_terrain =
            (input.material_flags & MAT_TERRAIN) != 0 && input.color_rect[2] <= 0.5;
        let cached = self.shape_cache.entry(cache_key).or_insert_with(|| {
            build_cached_shape(world, input.source, terrain_blend, untextured_terrain)
        });
        if cached.clusters.is_empty() {
            return;
        }
        self.frame_shapes.push(ShapeSubmission {
            cache_key,
            model: input.model,
            object_id: input.object_id,
            two_sided: input.two_sided,
            grass_cover: input.grass_cover,
            material,
        });
    }

    /// Assemble the per-frame upload payload, skipping static geometry rebuilds when
    /// `geometry_hash == last_geometry_hash`.
    pub(crate) fn finish_frame(
        &self,
        world: &World,
        eye: [f32; 3],
        relative_z: f32,
        parallel_half: f32,
        view_forward: [f32; 3],
        last_geometry_hash: u64,
    ) -> NaniteFrameUpload {
        let has_explicit = !world.nanite_batches.is_empty();
        let has_plants = !self.frame_plants.is_empty();
        if self.frame_shapes.is_empty() && self.frame_cooked.is_empty() && !has_plants && !has_explicit {
            return NaniteFrameUpload {
                geometry_hash: 0,
                instances_hash: 0,
                bones_hash: 0,
                grass_cover_hash: 0,
                instances: Vec::new(),
                materials: Vec::new(),
                bone_matrices: Vec::new(),
                grass_cover: Vec::new(),
                geometry: None,
                has_work: false,
                relative_z,
                parallel_half,
                view_forward,
            };
        }

        let geometry_hash = self.compute_geometry_hash(world);
        let need_geometry = geometry_hash != last_geometry_hash || last_geometry_hash == 0;
        let plant_inst_cap: usize = self
            .frame_plants
            .iter()
            .map(|p| p.tri_placements.len() + p.voxel_placements.len())
            .sum();
        let cap = self.frame_shapes.len()
            + self.frame_cooked.len()
            + plant_inst_cap
            + world.nanite_batches.len();
        let mut instances = Vec::with_capacity(cap);
        let mut materials = Vec::with_capacity(32);
        let mut material_map: HashMap<[u32; 16], u32> = HashMap::with_capacity(32);
        let mut bone_matrices = if has_plants {
            build_wind_bone_palettes(world.plant_wind)
        } else {
            Vec::new()
        };
        let mut geo = need_geometry.then(|| NaniteStaticGeometry {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            candidates: Vec::new(),
            voxel_bricks: Vec::new(),
            color_atlas_rgba: None,
            lod_error_px: 1.0,
            sw_raster_tri_px: WORLD_SW_RASTER_TRI_PX,
        });

        let mut page_base = 0_u32;
        let mut group_base = 0_u32;

        for sub in &self.frame_shapes {
            let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
            let mat_idx = intern_material(&mut materials, &mut material_map, sub.material);
            let mut xform = make_instance_transform(
                sub.model,
                sub.object_id,
                sub.two_sided,
                eye,
                relative_z,
            );
            if sub.grass_cover != 0 {
                xform = xform.with_skin(sub.grass_cover, 0);
            }
            instances.push(xform);
            if let (Some(g), Some(cached)) = (geo.as_mut(), self.shape_cache.get(&sub.cache_key)) {
                append_cached_clusters(g, cached, inst_idx, mat_idx, 1, &mut page_base, &mut group_base);
            }
        }

        for sub in &self.frame_cooked {
            let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
            let mat_base = u32::try_from(materials.len()).unwrap_or(0);
            let mat_count = u32::try_from(sub.materials.len()).unwrap_or(1).max(1);
            instances.push(make_instance_transform(
                sub.model,
                sub.object_id,
                sub.two_sided,
                eye,
                relative_z,
            ));
            if sub.materials.is_empty() {
                materials.push(NaniteMaterialDesc::default());
            } else {
                materials.extend_from_slice(&sub.materials);
            }
            if let (Some(g), Some(cached)) = (geo.as_mut(), self.dag_cache.get(&sub.dag_addr)) {
                append_cached_clusters(g, cached, inst_idx, mat_base, mat_count, &mut page_base, &mut group_base);
            }
        }

        let plant_flags_hi = (NANITE_INST_FLAG_TWO_SIDED | NANITE_INST_FLAG_WIND_MAT4) << 16;
        let wind_chain_len = u16::try_from(WIND_BONES_PER_CHAIN).unwrap_or(4);
        for sub in &self.frame_plants {
            let Some(cached) = self.foliage_cache.get(&sub.cache_key) else {
                continue;
            };
            let mat_idx = intern_material(&mut materials, &mut material_map, sub.material);

            if !sub.tri_placements.is_empty() && !cached.clusters.is_empty() {
                let species_cluster_base = geo
                    .as_ref()
                    .map_or(0, |g| u32::try_from(g.clusters.len()).unwrap_or(0));
                let species_cluster_count = u32::try_from(cached.clusters.len()).unwrap_or(0);
                if let Some(g) = geo.as_mut() {
                    let vert_base = u32::try_from(g.vertices.len()).unwrap_or(0);
                    let idx_base = u32::try_from(g.indices.len()).unwrap_or(0);
                    let mut max_page = 0_u32;
                    for &orig in &cached.clusters {
                        max_page = max_page.max(orig.page_id);
                        let mut rec = orig;
                        rec.vertex_offset = rec.vertex_offset.saturating_add(vert_base);
                        rec.index_offset = rec.index_offset.saturating_add(idx_base);
                        rec.material_id = mat_idx;
                        rec.page_id = rec.page_id.saturating_add(page_base);
                        g.clusters.push(rec);
                    }
                    page_base = page_base.saturating_add(max_page.saturating_add(1));
                    g.vertices.extend_from_slice(&cached.vertices);
                    g.indices.extend_from_slice(&cached.indices);
                    g.candidates.reserve(
                        sub.tri_placements
                            .len()
                            .saturating_mul(cached.clusters.len()),
                    );
                }

                for p in &sub.tri_placements {
                    let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
                    let model = plant_model_matrix(p.root, p.height, p.cos_yaw, p.sin_yaw);
                    let mut xform =
                        make_instance_transform(model, sub.object_id, true, eye, relative_z)
                            .with_skin(p.wind_base, wind_chain_len);
                    xform.col1[3] =
                        f32::from_bits(plant_flags_hi | (xform.col1[3].to_bits() & 0xFFFF));
                    instances.push(xform);
                    if let Some(g) = geo.as_mut() {
                        for lc in 0..species_cluster_count {
                            g.candidates
                                .push([inst_idx, species_cluster_base.saturating_add(lc)]);
                        }
                    }
                }
            }

            if !sub.voxel_placements.is_empty() && cached.voxel_brick.occupied_count() > 0 {
                let mut voxel_mat = sub.material;
                voxel_mat.base_color_factor = [
                    sub.material.base_color_factor[0] * cached.avg_color[0],
                    sub.material.base_color_factor[1] * cached.avg_color[1],
                    sub.material.base_color_factor[2] * cached.avg_color[2],
                    0.0,
                ];
                let voxel_mat_idx = intern_material(&mut materials, &mut material_map, voxel_mat);

                let voxel_cluster_idx = geo
                    .as_ref()
                    .map_or(0, |g| u32::try_from(g.clusters.len()).unwrap_or(0));
                if let Some(g) = geo.as_mut() {
                    let mut vrec = cached.voxel_cluster;
                    vrec.material_id = voxel_mat_idx;
                    vrec.page_id = page_base;
                    page_base = page_base.saturating_add(1);
                    g.clusters.push(vrec);
                }

                for p in &sub.voxel_placements {
                    let inst_idx = u32::try_from(instances.len()).unwrap_or(0);
                    let mut model = plant_model_matrix(p.root, p.height, p.cos_yaw, p.sin_yaw);
                    if relative_z != 0.0 {
                        model[12] -= eye[0];
                        model[13] -= eye[1];
                        model[14] -= eye[2];
                    }
                    let xform = GpuInstanceTransform::from_matrix(model, sub.object_id, true);
                    instances.push(xform);

                    let crown_idx = usize::try_from(p.wind_base.saturating_add(3)).unwrap_or(0);
                    let sway_mat = bone_matrices
                        .get(crown_idx)
                        .copied()
                        .unwrap_or_else(crate::world::identity_pose);
                    let brick_world = mul_mat4(model, sway_mat);
                    let bone_idx = u32::try_from(bone_matrices.len()).unwrap_or(0);
                    bone_matrices.push(brick_world);

                    if let Some(g) = geo.as_mut() {
                        let mut brick = GpuVoxelBrick::from_voxel_brick(&cached.voxel_brick);
                        brick.mask_and_ids[2] = inst_idx;
                        brick.mask_and_ids[3] = voxel_cluster_idx;
                        brick.meta[1] = voxel_mat_idx;
                        brick.meta[2] = bone_idx;
                        g.voxel_bricks.push(brick);
                    }
                }
            }
        }

        let has_rigid = !self.frame_shapes.is_empty() || !self.frame_cooked.is_empty() || has_plants;
        let has_explicit_work = has_explicit
            && append_explicit_batches(
                world,
                eye,
                relative_z,
                has_rigid,
                &mut instances,
                &mut materials,
                &mut bone_matrices,
                geo.as_mut(),
                &mut page_base,
                &mut group_base,
            );
        let has_work = has_rigid || has_explicit_work;
        let instances_hash = compute_instances_hash(&instances, &materials);
        let bones_hash = compute_bones_hash(&bone_matrices);
        let grass_cover_hash = compute_grass_cover_hash(&self.frame_grass_cover);

        NaniteFrameUpload {
            geometry_hash,
            instances_hash,
            bones_hash,
            grass_cover_hash,
            instances,
            materials,
            bone_matrices,
            grass_cover: self.frame_grass_cover.clone(),
            geometry: geo,
            has_work,
            relative_z,
            parallel_half,
            view_forward,
        }
    }

    fn compute_geometry_hash(&self, world: &World) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.frame_shapes.len().hash(&mut hasher);
        for sub in &self.frame_shapes {
            sub.cache_key.hash(&mut hasher);
            sub.two_sided.hash(&mut hasher);
            hash_material(&sub.material, &mut hasher);
        }
        self.frame_cooked.len().hash(&mut hasher);
        for sub in &self.frame_cooked {
            sub.dag_addr.hash(&mut hasher);
            sub.two_sided.hash(&mut hasher);
            sub.materials.len().hash(&mut hasher);
            for mat in &sub.materials {
                hash_material(mat, &mut hasher);
            }
        }
        self.frame_plants.len().hash(&mut hasher);
        for sub in &self.frame_plants {
            sub.cache_key.hash(&mut hasher);
            sub.tri_placements.len().hash(&mut hasher);
            sub.voxel_placements.len().hash(&mut hasher);
            hash_material(&sub.material, &mut hasher);
        }
        world.nanite_revision.hash(&mut hasher);
        world.nanite_batches.len().hash(&mut hasher);
        world.color_atlas.key.hash(&mut hasher);
        world.normal_atlas.key.hash(&mut hasher);
        let h = hasher.finish();
        if h == 0 { 1 } else { h }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "merges explicit world.nanite_batches into frame accumulators with offset rebasing"
)]
fn append_explicit_batches(
    world: &World,
    eye: [f32; 3],
    relative_z: f32,
    has_rigid: bool,
    instances: &mut Vec<GpuInstanceTransform>,
    materials: &mut Vec<NaniteMaterialDesc>,
    bone_matrices: &mut Vec<[f32; 16]>,
    geo: Option<&mut NaniteStaticGeometry>,
    page_base: &mut u32,
    group_base: &mut u32,
) -> bool {
    let pack = NaniteScenePack::from_batches(&world.nanite_batches);
    if pack.is_empty() {
        return false;
    }
    let inst_base = u32::try_from(instances.len()).unwrap_or(0);
    let mat_base = u32::try_from(materials.len()).unwrap_or(0);
    let bone_base = u32::try_from(bone_matrices.len()).unwrap_or(0);

    for mut xform in pack.instances {
        if relative_z != 0.0 {
            xform.col3[0] -= eye[0];
            xform.col3[1] -= eye[1];
            xform.col3[2] -= eye[2];
        }
        if bone_base > 0 {
            let skin_count = xform.col1[3].to_bits() & 0xFFFF;
            if skin_count > 0 {
                let skin_base = xform.col0[3].to_bits().saturating_add(bone_base);
                xform.col0[3] = f32::from_bits(skin_base);
            }
        }
        instances.push(xform);
    }
    if pack.materials.is_empty() {
        materials.push(NaniteMaterialDesc::default());
    } else {
        materials.extend_from_slice(&pack.materials);
    }
    for mut m in pack.bone_matrices {
        if relative_z != 0.0 && !pack.voxel_bricks.is_empty() {
            m[12] -= eye[0];
            m[13] -= eye[1];
            m[14] -= eye[2];
        }
        bone_matrices.push(m);
    }

    if let Some(g) = geo {
        let cluster_base = u32::try_from(g.clusters.len()).unwrap_or(0);
        let vert_base = u32::try_from(g.vertices.len()).unwrap_or(0);
        let idx_base = u32::try_from(g.indices.len()).unwrap_or(0);

        let mut max_page = 0_u32;
        let mut max_group = 0_u32;
        let mut any_group = false;
        for mut rec in pack.clusters {
            max_page = max_page.max(rec.page_id);
            rec.vertex_offset = rec.vertex_offset.saturating_add(vert_base);
            rec.index_offset = rec.index_offset.saturating_add(idx_base);
            rec.material_id = rec.material_id.saturating_add(mat_base);
            rec.page_id = rec.page_id.saturating_add(*page_base);
            if rec.child_group_id != INVALID_GPU_ID {
                max_group = max_group.max(rec.child_group_id);
                any_group = true;
                rec.child_group_id = rec.child_group_id.saturating_add(*group_base);
            }
            g.clusters.push(rec);
        }
        *page_base = page_base.saturating_add(max_page.saturating_add(1));
        if any_group {
            *group_base = group_base.saturating_add(max_group.saturating_add(1));
        }

        g.vertices.extend_from_slice(&pack.vertices);
        g.indices.extend_from_slice(&pack.indices);
        for [li, lc] in pack.candidates {
            g.candidates
                .push([inst_base.saturating_add(li), cluster_base.saturating_add(lc)]);
        }
        for mut brick in pack.voxel_bricks {
            brick.mask_and_ids[2] = brick.mask_and_ids[2].saturating_add(inst_base);
            brick.mask_and_ids[3] = brick.mask_and_ids[3].saturating_add(cluster_base);
            brick.meta[1] = brick.meta[1].saturating_add(mat_base);
            brick.meta[2] = brick.meta[2].saturating_add(bone_base);
            g.voxel_bricks.push(brick);
        }
        if g.color_atlas_rgba.is_none() && pack.color_atlas_rgba.is_some() {
            g.color_atlas_rgba = pack.color_atlas_rgba;
        }
        let batch_lod = pack.lod_error_px.max(0.01);
        let batch_sw = pack.sw_raster_tri_px.max(0.0);
        if has_rigid {
            g.lod_error_px = g.lod_error_px.min(batch_lod);
            g.sw_raster_tri_px = g.sw_raster_tri_px.min(batch_sw);
        } else {
            g.lod_error_px = batch_lod;
            g.sw_raster_tri_px = batch_sw;
        }
    }
    true
}

fn make_instance_transform(
    mut model: [f32; 16],
    object_id: u32,
    two_sided: bool,
    eye: [f32; 3],
    relative_z: f32,
) -> GpuInstanceTransform {
    if relative_z != 0.0 {
        model[12] -= eye[0];
        model[13] -= eye[1];
        model[14] -= eye[2];
    }
    GpuInstanceTransform::from_matrix(model, object_id, two_sided)
}

fn append_cached_clusters(
    out: &mut NaniteStaticGeometry,
    cached: &CachedClusters,
    inst_idx: u32,
    mat_base: u32,
    mat_count: u32,
    page_base: &mut u32,
    group_base: &mut u32,
) {
    let cluster_base = u32::try_from(out.clusters.len()).unwrap_or(0);
    let vert_base = u32::try_from(out.vertices.len()).unwrap_or(0);
    let idx_base = u32::try_from(out.indices.len()).unwrap_or(0);
    let max_mat = mat_count.saturating_sub(1);

    let mut max_page = 0_u32;
    let mut max_group = 0_u32;
    let mut any_group = false;

    for &orig in &cached.clusters {
        max_page = max_page.max(orig.page_id);
        let mut rec = orig;
        rec.vertex_offset = rec.vertex_offset.saturating_add(vert_base);
        rec.index_offset = rec.index_offset.saturating_add(idx_base);
        rec.material_id = mat_base.saturating_add(orig.material_id.min(max_mat));
        rec.page_id = rec.page_id.saturating_add(*page_base);
        if rec.child_group_id != INVALID_GPU_ID {
            max_group = max_group.max(orig.child_group_id);
            any_group = true;
            rec.child_group_id = rec.child_group_id.saturating_add(*group_base);
        }
        out.clusters.push(rec);
    }

    *page_base = page_base.saturating_add(max_page.saturating_add(1));
    if any_group {
        *group_base = group_base.saturating_add(max_group.saturating_add(1));
    }

    out.vertices.extend_from_slice(&cached.vertices);
    out.indices.extend_from_slice(&cached.indices);

    let cluster_count = u32::try_from(cached.clusters.len()).unwrap_or(0);
    out.candidates
        .reserve(usize::try_from(cluster_count).unwrap_or(0));
    for lc in 0..cluster_count {
        out.candidates
            .push([inst_idx, cluster_base.saturating_add(lc)]);
    }
}

fn fold_terrain_key(key: u64, blend: f32) -> u64 {
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    blend.to_bits().hash(&mut hasher);
    hasher.finish()
}

fn convert_cooked_dag(dag: &ClusterDag) -> CachedClusters {
    let mut clusters = Vec::with_capacity(dag.clusters.len());
    let mut vertices = Vec::new();
    let mut indices = Vec::new();

    for header in &dag.clusters {
        let Some(page) = dag.page(header.page_id) else {
            continue;
        };
        let v_start = usize::try_from(header.vertex_offset).unwrap_or(0);
        let v_count = usize::from(header.vertex_count);
        let i_start = usize::try_from(header.triangle_offset.saturating_mul(3)).unwrap_or(0);
        let i_count = usize::from(header.triangle_count).saturating_mul(3);

        let vert_base = u32::try_from(vertices.len()).unwrap_or(0);
        let idx_base = u32::try_from(indices.len()).unwrap_or(0);

        for local in 0..v_count {
            let idx = v_start.saturating_add(local);
            let pos = page
                .positions_q
                .get(idx)
                .map_or([0.0; 3], |&q| page.dequantize(q));
            let nrm = page.normals.get(idx).copied().unwrap_or([0.0, 1.0, 0.0]);
            let uv = page.uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
            vertices.push(NaniteClusterVertex::new(pos, nrm, uv));
        }
        if let Some(slice) = page.indices.get(i_start..i_start.saturating_add(i_count)) {
            indices.extend_from_slice(slice);
        }

        let child_group_id = if header.is_leaf {
            INVALID_GPU_ID
        } else {
            header.group_id
        };
        let mut rec = GpuClusterRecord::from_header(header, 0, child_group_id);
        rec.vertex_offset = vert_base;
        rec.index_offset = idx_base;
        clusters.push(rec);
    }

    CachedClusters {
        clusters,
        vertices,
        indices,
    }
}

fn build_cached_shape(
    world: &World,
    source: &ShapeSource,
    terrain_blend: Option<f32>,
    untextured_terrain: bool,
) -> CachedClusters {
    const NORMAL_SCALE_U16: f32 = 2.0 / 65_535.0;
    const INV_U16: f32 = 1.0 / 65_535.0;

    let verts = build_shape(world, source);
    if verts.is_empty() {
        return CachedClusters {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
        };
    }

    let tri_count = verts.len() / 3;
    let mut positions = Vec::with_capacity(tri_count * 3);
    let mut normals = Vec::with_capacity(tri_count * 3);
    let mut uvs = Vec::with_capacity(tri_count * 3);
    let mut colors = Vec::with_capacity(tri_count * 3);
    let blend = terrain_blend.unwrap_or(0.0);

    for tri in verts.as_chunks::<3>().0 {
        // Match `gbuffer.frag`: `if (v_shade < 0.5 || v_shade > 1.5) discard;`
        if tri.iter().any(|v| v.shade < 0.5 || v.shade > 1.5) {
            continue;
        }
        for v in tri {
            let mut pos = v.pos;
            let mut normal = v.normal;
            let mut albedo = v.albedo;
            let mut uv = v.uv;

            if blend > 0.0 {
                // Exact CPU parity with `crates/render/shaders/terrain_morph.glsl`.
                pos[1] = if (blend - 1.0).abs() <= f32::EPSILON {
                    uv[1]
                } else {
                    (uv[1] - pos[1]).mul_add(blend, pos[1])
                };
                let cn = [
                    f32::from(v.joints[0]) * NORMAL_SCALE_U16 - 1.0,
                    f32::from(v.joints[1]) * NORMAL_SCALE_U16 - 1.0,
                    f32::from(v.joints[2]) * NORMAL_SCALE_U16 - 1.0,
                ];
                normal = [
                    normal[0] + (cn[0] - normal[0]) * blend,
                    normal[1] + (cn[1] - normal[1]) * blend,
                    normal[2] + (cn[2] - normal[2]) * blend,
                ];
                let len2 = normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2];
                if len2 > 1.0e-12 {
                    let inv = len2.sqrt().recip();
                    normal = [normal[0] * inv, normal[1] * inv, normal[2] * inv];
                }
                let ca = [
                    f32::from(v.weights[0]) * INV_U16,
                    f32::from(v.weights[1]) * INV_U16,
                    f32::from(v.weights[2]) * INV_U16,
                ];
                albedo = [
                    albedo[0] + (ca[0] - albedo[0]) * blend,
                    albedo[1] + (ca[1] - albedo[1]) * blend,
                    albedo[2] + (ca[2] - albedo[2]) * blend,
                ];
            }
            if untextured_terrain {
                uv = [-1.0, 0.0];
            }

            positions.push(pos);
            normals.push(normal);
            uvs.push(uv);
            colors.push(albedo);
        }
    }

    if positions.is_empty() {
        return CachedClusters {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
        };
    }

    let (mut clusters, vertices, indices) =
        build_runtime_clusters(&positions, &normals, &uvs, &colors, &[], 0, 0);
    // Genos Engine's legacy G-buffer uses `VK_CULL_MODE_NONE` (some fixed shapes
    // such as floors are CW-wound, and one-sided backfaces must still write depth
    // and shade black via `inside_out` in `vis_shade.comp`).
    for rec in &mut clusters {
        rec.cone_axis_cutoff[3] = 1.0;
    }
    CachedClusters {
        clusters,
        vertices,
        indices,
    }
}

fn compute_instances_hash(
    instances: &[GpuInstanceTransform],
    materials: &[NaniteMaterialDesc],
) -> u64 {
    let mut hasher = DefaultHasher::new();
    instances.len().hash(&mut hasher);
    for inst in instances {
        for v in inst.col0 {
            v.to_bits().hash(&mut hasher);
        }
        for v in inst.col1 {
            v.to_bits().hash(&mut hasher);
        }
        for v in inst.col2 {
            v.to_bits().hash(&mut hasher);
        }
        for v in inst.col3 {
            v.to_bits().hash(&mut hasher);
        }
    }
    materials.len().hash(&mut hasher);
    for mat in materials {
        for v in mat.base_color_factor {
            v.to_bits().hash(&mut hasher);
        }
        for v in mat.emissive_rm {
            v.to_bits().hash(&mut hasher);
        }
        for v in mat.color_atlas_rect {
            v.to_bits().hash(&mut hasher);
        }
        for v in mat.normal_atlas_rect {
            v.to_bits().hash(&mut hasher);
        }
    }
    let h = hasher.finish();
    if h == 0 { 1 } else { h }
}

fn intern_material(
    materials: &mut Vec<NaniteMaterialDesc>,
    map: &mut HashMap<[u32; 16], u32>,
    mat: NaniteMaterialDesc,
) -> u32 {
    let key = [
        mat.base_color_factor[0].to_bits(),
        mat.base_color_factor[1].to_bits(),
        mat.base_color_factor[2].to_bits(),
        mat.base_color_factor[3].to_bits(),
        mat.emissive_rm[0].to_bits(),
        mat.emissive_rm[1].to_bits(),
        mat.emissive_rm[2].to_bits(),
        mat.emissive_rm[3].to_bits(),
        mat.color_atlas_rect[0].to_bits(),
        mat.color_atlas_rect[1].to_bits(),
        mat.color_atlas_rect[2].to_bits(),
        mat.color_atlas_rect[3].to_bits(),
        mat.normal_atlas_rect[0].to_bits(),
        mat.normal_atlas_rect[1].to_bits(),
        mat.normal_atlas_rect[2].to_bits(),
        mat.normal_atlas_rect[3].to_bits(),
    ];
    if let Some(&idx) = map.get(&key) {
        return idx;
    }
    let idx = u32::try_from(materials.len()).unwrap_or(0);
    materials.push(mat);
    map.insert(key, idx);
    idx
}

fn hash_material(mat: &NaniteMaterialDesc, hasher: &mut DefaultHasher) {
    for v in mat.base_color_factor {
        v.to_bits().hash(hasher);
    }
    for v in mat.emissive_rm {
        v.to_bits().hash(hasher);
    }
    for v in mat.color_atlas_rect {
        v.to_bits().hash(hasher);
    }
    for v in mat.normal_atlas_rect {
        v.to_bits().hash(hasher);
    }
}

fn compute_grass_cover_hash(nodes: &[BoneDualQuat]) -> u64 {
    let mut hasher = DefaultHasher::new();
    nodes.len().hash(&mut hasher);
    for n in nodes {
        for v in n.real {
            v.to_bits().hash(&mut hasher);
        }
        for v in n.dual {
            v.to_bits().hash(&mut hasher);
        }
    }
    let h = hasher.finish();
    if h == 0 { 1 } else { h }
}

fn compute_bones_hash(bones: &[[f32; 16]]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bones.len().hash(&mut hasher);
    for m in bones {
        for v in m {
            v.to_bits().hash(&mut hasher);
        }
    }
    let h = hasher.finish();
    if h == 0 { 1 } else { h }
}
