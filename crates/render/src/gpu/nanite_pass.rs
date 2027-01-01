//! Persistent GPU-driven Vulkan Nanite compute pipeline:
//! `cluster_cull.comp` -> `cluster_sw_raster.comp` (indirect) -> `vis_classify.comp`
//! -> `nanite_shade_args.comp` -> `vis_shade.comp` (indirect) writing Lighting v3 `GBuffer`.

mod buffers;
mod execute;
mod graphics;
mod live;
mod pipelines;
mod streaming;
mod vk_ops;

use std::mem::size_of;

use super::{pod_bytes, pod_slice, Gpu, Memory, Renderer};
use crate::gpu_scene::GpuInstanceRecord;
use crate::nanite_vis::{
    GpuClusterRecord, GpuPageRequest, NaniteMaterialDesc, GBUF_STRIDE,
};
use crate::reversed_z::DEFAULT_NEAR_PLANE_M;

use buffers::{
    collect_instance_transforms, compute_residency_layout, ensure_buffer, ensure_sampler_and_hiz,
    extract_normalized_frustum_planes, extract_view_forward_and_ortho, physical_device_name,
    stage_nanite_textures, u32_to_f32, ClusterCullUniforms, PersistentBuffers, ShadeUniforms,
    SwRasterUniforms, DRAW_INDIRECT_BYTES, GBUF_HEADER_BYTES, MAX_PAGE_REQUESTS, USAGE_INDEX,
    USAGE_INDIRECT, USAGE_STORAGE, USAGE_TRANSFER_DST, USAGE_TRANSFER_SRC, USAGE_UNIFORM,
    USAGE_VERTEX,
};
use execute::{
    read_cull_timestamps, read_full_timestamps, record_and_submit_cull, record_and_submit_full,
    FullDispatchParams,
};
use graphics::ensure_hw_vis_framebuffer;
use pipelines::{
    ensure_cmd_and_cull, ensure_full_pipelines, ensure_query_pool, update_cull_descriptors,
    update_full_descriptors, PersistentPipelines,
};
use vk_ops::read_u32s;

// QueueCounts in cluster_cull.comp. The two dispatch commands start at
// words 0 and 7. Both need Y and Z set to one even on empty passes.
const QUEUE_BYTES: u64 = 40;
const PLANT_DISPATCH: u64 = 28;

fn initial_queues(visible_capacity: u32) -> [u32; 10] {
    [0, 1, 1, 0, 0, visible_capacity, 0, 0, 1, 1]
}

/// 48-byte interleaved cluster vertex matching `ClusterVertex` in `nanite_common.glsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NaniteClusterVertex {
    /// `xyz` = local position, `w` = texture coordinate `u`.
    pub pos_u: [f32; 4],
    /// `xyz` = local unit normal, `w` = texture coordinate `v`.
    pub normal_v: [f32; 4],
    /// `x` = packed RGBA8 vertex color (`0xFFFF_FFFF` = white), `y` = joints01,
    /// `z` = joints23, `w` = packed RGBA8 bone weights.
    pub color_skin: [u32; 4],
}

const _: () = assert!(size_of::<NaniteClusterVertex>() == 48);

impl Default for NaniteClusterVertex {
    fn default() -> Self {
        Self {
            pos_u: [0.0; 4],
            normal_v: [0.0, 1.0, 0.0, 0.0],
            color_skin: [0xFFFF_FFFF, 0, 0, 0],
        }
    }
}

impl NaniteClusterVertex {
    /// Construct a static cluster vertex with white (`0xFFFF_FFFF`) vertex color and no skinning.
    #[must_use]
    pub const fn new(pos: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Self {
        Self {
            pos_u: [pos[0], pos[1], pos[2], uv[0]],
            normal_v: [normal[0], normal[1], normal[2], uv[1]],
            color_skin: [0xFFFF_FFFF, 0, 0, 0],
        }
    }
}

/// Inputs for a live Vulkan GPU Nanite cluster-culling dispatch.
#[derive(Clone, Copy, Debug)]
pub struct NaniteGpuFrameInput<'a> {
    pub width: u32,
    pub height: u32,
    pub instances: &'a [GpuInstanceRecord],
    pub clusters: &'a [GpuClusterRecord],
    pub view_proj: [f32; 16],
    pub eye: [f32; 3],
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
}

/// GPU timestamp and readback counts returned by [`Renderer::run_nanite_cull_gpu`].
#[derive(Clone, Debug)]
pub struct NaniteGpuFrameReport {
    pub device_name: String,
    pub cull_gpu_ms: f64,
    pub total_gpu_ms: f64,
    pub hw_draw_count: u32,
    pub sw_cluster_count: u32,
    pub page_request_count: u32,
    pub dispatches_run: u32,
}

/// Inputs for the full GPU-driven Nanite chain (`Renderer::run_nanite_full_gpu`).
#[derive(Clone, Copy, Debug)]
pub struct NaniteFullFrameInput<'a> {
    pub width: u32,
    pub height: u32,
    pub instances: &'a [GpuInstanceRecord],
    pub clusters: &'a [GpuClusterRecord],
    pub vertices: &'a [NaniteClusterVertex],
    pub indices: &'a [u32],
    pub materials: &'a [NaniteMaterialDesc],
    pub color_atlas_rgba: Option<(&'a [u8], u32, u32)>,
    pub view_proj: [f32; 16],
    pub eye: [f32; 3],
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
    pub readback_gbuf: bool,
}

/// Per-pass GPU timings, visibility counters, and optional Lighting v3 G-buffer readback
/// returned by [`Renderer::run_nanite_full_gpu`].
#[derive(Clone, Debug)]
pub struct NaniteFullFrameReport {
    pub device_name: String,
    pub cull_ms: f64,
    pub sw_raster_ms: f64,
    pub classify_ms: f64,
    pub shade_ms: f64,
    pub total_gpu_ms: f64,
    pub hw_draw_count: u32,
    pub sw_cluster_count: u32,
    pub page_request_count: u32,
    pub visible_pixels: u32,
    pub shaded_gbuf_pixels: u32,
    pub gbuf_words: Vec<u32>,
}

/// Per-frame GPU-driven visibility & occlusion stats for skinned meshes and distant scenery.
#[derive(Clone, Copy, Debug, Default)]
pub struct SkinDrawStats {
    /// Submitted tracked instances before GPU occlusion.
    pub candidates: usize,
    /// Number of unique tracked mesh batches.
    pub batches: usize,
    pub indexed: usize,
    /// Surviving tracked clusters after GPU Hi-Z occlusion on readback frames.
    pub visible: Option<usize>,
    pub hiz: bool,
}

/// Persistent Vulkan pipelines, descriptors, and device-local buffers for Nanite passes.
#[derive(Default)]
pub(super) struct NanitePass {
    bufs: PersistentBuffers,
    pipes: PersistentPipelines,
    pub(super) hiz_disabled: bool,
    pub(super) skin_stats: SkinDrawStats,
}

impl NanitePass {
    pub(super) fn destroy(&mut self, gpu: &Gpu) {
        self.pipes.destroy(gpu);
        self.bufs.destroy(gpu);
    }
}

impl Renderer {
    /// Toggle Nanite Hi-Z occlusion culling for comparison against unculled rendering.
    pub fn set_skin_draws_enabled(&mut self, enabled: bool) {
        self.gpu.nanite_pass.hiz_disabled = !enabled;
    }

    /// Return the latest GPU-driven Nanite skinned / distant-scenery culling statistics.
    #[must_use]
    pub fn skin_draw_stats(&self) -> SkinDrawStats {
        self.gpu.nanite_pass.skin_stats
    }

    /// Run `cluster_cull.comp` on the active Vulkan device for `iterations` dispatches
    /// and return GPU timestamps plus HW/SW/page-request counts.
    ///
    /// # Errors
    /// Returns an error if Vulkan resource allocation, pipeline creation, submission,
    /// or readback fails.
    pub fn run_nanite_cull_gpu(
        &mut self,
        input: &NaniteGpuFrameInput<'_>,
        iterations: u32,
    ) -> Result<NaniteGpuFrameReport, String> {
        self.gpu.run_nanite_cull_gpu(input, iterations)
    }

    /// Run the full persistent GPU-driven Nanite chain (Cull -> SW Compute Raster ->
    /// 8x8 Tile Classify -> Indirect 1x1 PBR Shade into Lighting v3 `GBuffer`) for
    /// `iterations` dispatches.
    ///
    /// # Errors
    /// Returns an error if Vulkan resource allocation, pipeline creation, submission,
    /// or readback fails.
    pub fn run_nanite_full_gpu(
        &mut self,
        input: &NaniteFullFrameInput<'_>,
        iterations: u32,
    ) -> Result<NaniteFullFrameReport, String> {
        self.gpu.run_nanite_full_gpu(input, iterations)
    }
}

impl Gpu {
    pub(super) fn destroy_nanite_pass(&mut self) {
        let mut pass = std::mem::take(&mut self.nanite_pass);
        pass.destroy(self);
    }

    fn run_nanite_cull_gpu(
        &mut self,
        input: &NaniteGpuFrameInput<'_>,
        iterations: u32,
    ) -> Result<NaniteGpuFrameReport, String> {
        let dispatches = iterations.max(1);
        let device_name = physical_device_name(self);
        let inst_transforms = collect_instance_transforms(input.instances);
        if input.clusters.is_empty() || inst_transforms.is_empty() {
            return Ok(NaniteGpuFrameReport {
                device_name, cull_gpu_ms: 0.0, total_gpu_ms: 0.0,
                hw_draw_count: 0, sw_cluster_count: 0, page_request_count: 0, dispatches_run: 0,
            });
        }
        let mut pass = std::mem::take(&mut self.nanite_pass);
        let outcome = self.execute_cull_only(&mut pass, input, &inst_transforms, dispatches, device_name);
        self.nanite_pass = pass;
        outcome
    }

    fn run_nanite_full_gpu(
        &mut self,
        input: &NaniteFullFrameInput<'_>,
        iterations: u32,
    ) -> Result<NaniteFullFrameReport, String> {
        let dispatches = iterations.max(1);
        let device_name = physical_device_name(self);
        let inst_transforms = collect_instance_transforms(input.instances);
        if input.clusters.is_empty()
            || input.vertices.is_empty()
            || input.indices.is_empty()
            || inst_transforms.is_empty()
            || input.width == 0
            || input.height == 0
        {
            return Ok(NaniteFullFrameReport {
                device_name, cull_ms: 0.0, sw_raster_ms: 0.0, classify_ms: 0.0, shade_ms: 0.0,
                total_gpu_ms: 0.0, hw_draw_count: 0, sw_cluster_count: 0, page_request_count: 0,
                visible_pixels: 0, shaded_gbuf_pixels: 0, gbuf_words: Vec::new(),
            });
        }
        let mut pass = std::mem::take(&mut self.nanite_pass);
        let outcome =
            self.execute_full_chain(&mut pass, input, &inst_transforms, dispatches, device_name);
        self.nanite_pass = pass;
        outcome
    }

    fn prepare_cull_buffers(
        &self,
        pass: &mut NanitePass,
        clusters: &[GpuClusterRecord],
        inst_transforms: &[crate::nanite_vis::GpuInstanceTransform],
        view_proj: [f32; 16],
        eye: [f32; 3],
        viewport: [u32; 2],
        lod_error_px: f32,
        sw_raster_tri_px: f32,
    ) -> Result<(u32, u32, u64, u32, u32, u32), String> {
        let clusters_per_mesh = u32::try_from(clusters.len())
            .map_err(|_| "nanite cluster count overflow".to_string())?;
        let instance_count = u32::try_from(inst_transforms.len())
            .map_err(|_| "nanite instance count overflow".to_string())?;
        let total_work = instance_count
            .checked_mul(clusters_per_mesh)
            .ok_or_else(|| "nanite total work overflow".to_string())?;
        let (group_residency_offset, residency_count) = compute_residency_layout(clusters);
        let residency_bytes = u64::from(residency_count)
            .checked_mul(4)
            .ok_or_else(|| "nanite residency buffer size overflow".to_string())?;
        let cluster_bytes = u64::try_from(size_of_val(clusters))
            .map_err(|_| "nanite cluster buffer size overflow".to_string())?;
        let instance_bytes = u64::try_from(size_of_val(inst_transforms))
            .map_err(|_| "nanite instance buffer size overflow".to_string())?;
        let max_hw_cap = (u64::from(self.max_storage_range) / DRAW_INDIRECT_BYTES)
            .min(u64::from(total_work))
            .max(1);
        let max_sw_cap = (u64::from(self.max_storage_range) / 4)
            .min(u64::from(total_work))
            .max(1);
        let max_vis_cap = (u64::from(self.max_storage_range) / 8)
            .min(u64::from(total_work))
            .clamp(1, 0x00FF_FFFF);
        let max_hw_u32 = u32::try_from(max_hw_cap).unwrap_or(u32::MAX);
        let max_sw_u32 = u32::try_from(max_sw_cap).unwrap_or(u32::MAX);
        let max_vis_u32 = u32::try_from(max_vis_cap).unwrap_or(0x00FF_FFFF);
        let uniforms = ClusterCullUniforms {
            view_proj,
            prev_view_proj: view_proj,
            frustum_planes: extract_normalized_frustum_planes(view_proj),
            cam_pos_and_near: [eye[0], eye[1], eye[2], DEFAULT_NEAR_PLANE_M],
            prev_cam_and_far: [eye[0], eye[1], eye[2], 0.0],
            viewport_and_lod: [
                u32_to_f32(viewport[1].max(1)),
                (60.0_f32.to_radians() * 0.5).tan(),
                lod_error_px.max(0.01),
                sw_raster_tri_px.max(0.0),
            ],
            counts_and_hiz: [clusters_per_mesh, 0, 0, MAX_PAGE_REQUESTS],
            scale_and_capacities: [
                1.0,
                1.0,
                u32_to_f32(max_hw_u32),
                u32_to_f32(max_sw_u32),
            ],
            inst_and_residency: [instance_count, total_work, group_residency_offset, 0],
            raster_size: [viewport[0], viewport[1], 0, 0],
            pixel_axes: buffers::pixel_axes(&view_proj, viewport),
        };

        let ubo_bytes = u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(368);
        let req_bytes = u64::from(MAX_PAGE_REQUESTS)
            * u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16);

        pass.bufs.pool_epoch = 0;
        pass.bufs.pool_cluster_bytes = 0;
        pass.bufs.pool_vertex_bytes = 0;
        pass.bufs.pool_index_bytes = 0;
        pass.bufs.pool_residency_filled_bytes = 0;
        let gen = &mut pass.bufs.buf_generation;
        ensure_buffer(self, &mut pass.bufs.cull_ubo, gen, ubo_bytes, USAGE_UNIFORM | USAGE_TRANSFER_DST, Memory::Upload)?;
        self.write_buffer(&pass.bufs.cull_ubo, pod_bytes(&uniforms))?;
        ensure_buffer(self, &mut pass.bufs.stage_clusters[0], gen, cluster_bytes, USAGE_TRANSFER_SRC, Memory::Staging)?;
        self.write_buffer(&pass.bufs.stage_clusters[0], pod_slice(clusters))?;
        ensure_buffer(self, &mut pass.bufs.clusters, gen, cluster_bytes, USAGE_STORAGE | USAGE_TRANSFER_SRC | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.residency, gen, residency_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.req_seen, gen, residency_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.requests, gen, req_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.feedback_cnt, gen, 16, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.hw_indirect, gen, max_hw_cap * DRAW_INDIRECT_BYTES, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST, Memory::Device)?;
        let sw_bytes = buffers::software_queue_bytes(max_sw_cap, self.max_storage_range);
        ensure_buffer(self, &mut pass.bufs.sw_queue, gen, sw_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.queue_cnt, gen, QUEUE_BYTES, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.candidates[0], gen, 16, USAGE_STORAGE, Memory::Upload)?;
        ensure_buffer(self, &mut pass.bufs.visible_clusters, gen, max_vis_cap * 8, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.post_candidates, gen, 16, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.post_dispatch, gen, 32, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.instances[0], gen, instance_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.instances[0], pod_slice(inst_transforms))?;
        ensure_buffer(self, &mut pass.bufs.dyn_spheres[0], gen, 16, USAGE_STORAGE, Memory::Upload)?;
        ensure_sampler_and_hiz(self, &mut pass.bufs)?;

        Ok((clusters_per_mesh, total_work, residency_bytes, max_hw_u32, max_sw_u32, max_vis_u32))
    }

    fn execute_cull_only(
        &mut self,
        pass: &mut NanitePass,
        input: &NaniteGpuFrameInput<'_>,
        inst_transforms: &[crate::nanite_vis::GpuInstanceTransform],
        dispatches: u32,
        device_name: String,
    ) -> Result<NaniteGpuFrameReport, String> {
        let cluster_bytes = u64::try_from(size_of_val(input.clusters))
            .map_err(|_| "nanite cluster buffer size overflow".to_string())?;
        let (_, total_work, residency_bytes, _, _, max_vis_u32) = self.prepare_cull_buffers(
            pass,
            input.clusters,
            inst_transforms,
            input.view_proj,
            input.eye,
            [input.width, input.height],
            input.lod_error_px,
            input.sw_raster_tri_px,
        )?;
        ensure_buffer(
            self,
            &mut pass.bufs.counts_readback,
            &mut pass.bufs.buf_generation,
            64,
            USAGE_TRANSFER_DST,
            Memory::Readback,
        )?;
        ensure_cmd_and_cull(self, &mut pass.pipes)?;
        ensure_query_pool(self, &mut pass.pipes, dispatches.saturating_mul(2))?;
        update_cull_descriptors(self, &pass.pipes, &pass.bufs, 0)?;
        record_and_submit_cull(
            self,
            &pass.pipes,
            &mut pass.bufs,
            total_work,
            max_vis_u32,
            residency_bytes,
            cluster_bytes,
            dispatches,
        )?;

        let (cull_gpu_ms, total_gpu_ms) = read_cull_timestamps(self, pass.pipes.query_pool, dispatches);
        let counts = read_u32s(self, &pass.bufs.counts_readback, 0, 8)?;
        Ok(NaniteGpuFrameReport {
            device_name,
            cull_gpu_ms,
            total_gpu_ms,
            hw_draw_count: counts[3],
            sw_cluster_count: counts[0] + counts[7],
            page_request_count: counts[4],
            dispatches_run: dispatches,
        })
    }

    fn execute_full_chain(
        &mut self,
        pass: &mut NanitePass,
        input: &NaniteFullFrameInput<'_>,
        inst_transforms: &[crate::nanite_vis::GpuInstanceTransform],
        dispatches: u32,
        device_name: String,
    ) -> Result<NaniteFullFrameReport, String> {
        let (_clusters_per_mesh, total_work, residency_bytes, max_hw_u32, max_sw_u32, max_vis_u32) = self
            .prepare_cull_buffers(
                pass,
                input.clusters,
                inst_transforms,
                input.view_proj,
                input.eye,
                [input.width, input.height],
                input.lod_error_px,
                input.sw_raster_tri_px,
            )?;

        let default_mat = [NaniteMaterialDesc::default()];
        let mats = if input.materials.is_empty() { &default_mat[..] } else { input.materials };
        let material_count = u32::try_from(mats.len()).map_err(|_| "nanite material overflow".to_string())?;
        let pixel_count = u64::from(input.width)
            .checked_mul(u64::from(input.height))
            .ok_or_else(|| "nanite pixel count overflow".to_string())?;
        let bin_capacity = u32::try_from(pixel_count).unwrap_or(u32::MAX);
        let vis_bytes = pixel_count.saturating_mul(8);
        let gbuf_words_total = pixel_count.saturating_mul(u64::try_from(GBUF_STRIDE).unwrap_or(6));
        let gbuf_bytes = GBUF_HEADER_BYTES.saturating_add(gbuf_words_total.saturating_mul(4));
        let bin_counts_bytes = u64::from(material_count).saturating_mul(4).max(16);
        let bin_offsets_bytes = u64::from(material_count.saturating_add(1)).saturating_mul(4).max(16);
        let bin_pixels_bytes = pixel_count.saturating_mul(4).max(16);
        let shade_indirect_bytes = 16_u64;

        let sw_ubo = SwRasterUniforms {
            view_proj: input.view_proj,
            viewport_and_count: [input.width, input.height, max_sw_u32, 0],
            scissor_rect: [0, 0, input.width, input.height],
            circle_mask: [0.0; 4],
        };
        let shade_ubo = ShadeUniforms {
            view_proj: input.view_proj,
            cam_pos_and_pad: [input.eye[0], input.eye[1], input.eye[2], 0.0],
            viewport_and_bin: [input.width, input.height, 0, bin_capacity],
            mesh_and_atlas: [1, 0, 0, 0],
            atlas_grids: [1, 1, 1, 1],
            view_forward_and_ortho: extract_view_forward_and_ortho(&input.view_proj),
            atlas_bases: [0, 0, 0, 0],
            world_origin_and_pad: [0.0; 4],
            scope_portal_a: [0.0; 4],
            scope_portal_b: [0.0; 4],
            scope_portal_c: [0.0; 4],
        };

        let gen = &mut pass.bufs.buf_generation;
        ensure_buffer(self, &mut pass.bufs.sw_ubo, gen, 112, USAGE_UNIFORM | USAGE_TRANSFER_DST, Memory::Upload)?;
        self.write_buffer(&pass.bufs.sw_ubo, pod_bytes(&sw_ubo))?;
        ensure_buffer(self, &mut pass.bufs.shade_ubo, gen, 224, USAGE_UNIFORM | USAGE_TRANSFER_DST, Memory::Upload)?;
        self.write_buffer(&pass.bufs.shade_ubo, pod_bytes(&shade_ubo))?;
        let cluster_bytes = u64::try_from(size_of_val(input.clusters)).map_err(|_| "cluster size".to_string())?;
        let vert_bytes = u64::try_from(size_of_val(input.vertices)).map_err(|_| "vertex size".to_string())?;
        let idx_bytes = u64::try_from(size_of_val(input.indices)).map_err(|_| "index size".to_string())?;
        let mat_bytes = u64::try_from(size_of_val(mats)).map_err(|_| "material size".to_string())?;
        ensure_buffer(self, &mut pass.bufs.stage_vertices[0], gen, vert_bytes, USAGE_TRANSFER_SRC, Memory::Staging)?;
        self.write_buffer(&pass.bufs.stage_vertices[0], pod_slice(input.vertices))?;
        ensure_buffer(self, &mut pass.bufs.vertices, gen, vert_bytes, USAGE_STORAGE | USAGE_VERTEX | USAGE_TRANSFER_SRC | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.stage_indices[0], gen, idx_bytes, USAGE_TRANSFER_SRC, Memory::Staging)?;
        self.write_buffer(&pass.bufs.stage_indices[0], pod_slice(input.indices))?;
        ensure_buffer(self, &mut pass.bufs.indices, gen, idx_bytes, USAGE_STORAGE | USAGE_INDEX | USAGE_TRANSFER_SRC | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.materials[0], gen, mat_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.materials[0], pod_slice(mats))?;
        let default_bone = [crate::world::identity_pose()];
        ensure_buffer(self, &mut pass.bufs.bone_matrices[0], gen, 64, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.bone_matrices[0], pod_slice(&default_bone))?;
        let dummy_grass = [crate::world::BoneDualQuat { real: [0.0; 4], dual: [0.0; 4] }];
        pass.bufs.uploaded_cover[0] = None;
        ensure_buffer(self, &mut pass.bufs.grass_cover[0], gen, 32, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.grass_cover[0], pod_slice(&dummy_grass))?;
        let dummy_skin = [crate::world::BoneDualQuat::IDENTITY];
        ensure_buffer(self, &mut pass.bufs.dummy_skin, gen, 32, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.dummy_skin, pod_slice(&dummy_skin))?;

        ensure_buffer(self, &mut pass.bufs.vis_buffer, gen, vis_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_counts, gen, bin_counts_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_offsets, gen, bin_offsets_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_cursors, gen, bin_counts_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_pixels, gen, bin_pixels_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.shade_indirect, gen, shade_indirect_bytes, USAGE_STORAGE | USAGE_INDIRECT, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.gbuf, gen, gbuf_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.counts_readback, gen, 32 + bin_counts_bytes, USAGE_TRANSFER_DST, Memory::Readback)?;
        if input.readback_gbuf {
            ensure_buffer(self, &mut pass.bufs.gbuf_readback, gen, gbuf_bytes, USAGE_TRANSFER_DST, Memory::Readback)?;
        }

        let staged = stage_nanite_textures(self, &mut pass.bufs, input.color_atlas_rgba)?;
        ensure_full_pipelines(self, &mut pass.pipes)?;
        ensure_hw_vis_framebuffer(self, &mut pass.pipes.hw_vis, input.width, input.height)?;
        ensure_query_pool(self, &mut pass.pipes, dispatches.saturating_mul(5))?;
        update_full_descriptors(self, &pass.pipes, &pass.bufs)?;

        let params = FullDispatchParams {
            width: input.width,
            height: input.height,
            view_proj: input.view_proj,
            total_work,
            max_hw_draws: max_hw_u32,
            max_vis_clusters: max_vis_u32,
            material_count,
            bin_capacity,
            residency_bytes,
            cluster_bytes,
            vertex_bytes: vert_bytes,
            index_bytes: idx_bytes,
            vis_bytes,
            gbuf_bytes,
            dispatches,
            readback_gbuf: input.readback_gbuf,
            upload_color: staged.color,
            upload_normal: staged.normal,
        };
        record_and_submit_full(self, &pass.pipes, &mut pass.bufs, &params)?;

        let timings = read_full_timestamps(self, pass.pipes.query_pool, dispatches);
        let mat_cnt_usize = usize::try_from(material_count).unwrap_or(1);
        let counts = read_u32s(self, &pass.bufs.counts_readback, 0, 8 + mat_cnt_usize)?;
        let visible_pixels: u32 = counts[8..8 + mat_cnt_usize]
            .iter()
            .copied()
            .fold(0_u32, u32::saturating_add);

        let (gbuf_words, shaded_gbuf_pixels) = if input.readback_gbuf {
            let word_cnt = usize::try_from(gbuf_words_total).unwrap_or(0);
            let words = read_u32s(self, &pass.bufs.gbuf_readback, GBUF_HEADER_BYTES, word_cnt)?;
            let shaded = words
                .chunks_exact(GBUF_STRIDE)
                .filter(|w| w[0] != u32::MAX && w[5] != u32::MAX && w[5] > 0)
                .count();
            (words, u32::try_from(shaded).unwrap_or(u32::MAX))
        } else {
            (Vec::new(), visible_pixels)
        };

        Ok(NaniteFullFrameReport {
            device_name,
            cull_ms: timings.cull_ms,
            sw_raster_ms: timings.sw_raster_ms,
            classify_ms: timings.classify_ms,
            shade_ms: timings.shade_ms,
            total_gpu_ms: timings.total_gpu_ms,
            hw_draw_count: counts[3],
            sw_cluster_count: counts[0] + counts[7],
            page_request_count: counts[4],
            visible_pixels,
            shaded_gbuf_pixels,
            gbuf_words,
        })
    }
}

#[cfg(test)]
mod terrain_test;
