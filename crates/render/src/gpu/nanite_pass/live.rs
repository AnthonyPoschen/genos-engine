//! Live-frame Nanite multi-batch dual HW+SW+Voxel visibility-buffer pass recording directly
//! into Lighting v3 `self.lighting.gbuf.buffer`, `self.depth`, and multi-mip Reversed-Z Hi-Z.

use std::mem::{size_of, size_of_val};

use super::super::{pod_bytes, pod_slice, Gpu, Handle, Memory};
use super::buffers::{
    compute_residency_layout, ensure_buffer, extract_normalized_frustum_planes,
    extract_view_forward_and_ortho, stage_nanite_textures, u32_to_f32, ClassifyPush,
    ClusterCullUniforms, ShadeArgsPush, ShadePush, ShadeUniforms, SwRasterUniforms,
    VoxelRasterUniforms, DRAW_INDIRECT_BYTES, MAX_PAGE_REQUESTS, USAGE_INDEX, USAGE_INDIRECT,
    USAGE_STORAGE, USAGE_TRANSFER_DST, USAGE_TRANSFER_SRC, USAGE_UNIFORM, USAGE_VERTEX,
};
use super::execute::bind_compute;
use super::graphics::{
    ensure_depth_resolve_framebuffer, ensure_hiz_pyramid, ensure_hw_vis_framebuffer,
    record_depth_resolve_pass, record_hiz_build, record_hw_vis_pass,
};
use super::pipelines::{ensure_full_pipelines, update_full_descriptors_with_gbuf, AtlasBinding};
use super::vk_ops::{
    cmd_copy_buffer_to_image, cmd_image_layout, cmd_image_layout_range, cmd_memory_barrier,
    COMPUTE_STAGE, DRAW_INDIRECT_STAGE, FRAGMENT_STAGE, HOST_STAGE, HOST_WRITE, INDEX_READ,
    INDIRECT_READ, SHADER_READ, SHADER_WRITE, TOP_OF_PIPE_STAGE, TRANSFER_READ, TRANSFER_STAGE,
    TRANSFER_WRITE, VERTEX_ATTR_READ, VERTEX_INPUT_STAGE, VERTEX_SHADER_STAGE,
};
use super::NanitePass;
use crate::nanite_scene::NaniteScenePack;
use crate::nanite_vis::{GpuPageRequest, NaniteMaterialDesc};
use crate::reversed_z::DEFAULT_NEAR_PLANE_M;
use crate::world::{identity_pose, World};

struct LiveDispatch {
    width: u32,
    height: u32,
    view_proj: [f32; 16],
    total_work: u32,
    max_hw_draws: u32,
    max_vis_clusters: u32,
    material_count: u32,
    bin_capacity: u32,
    voxel_count: u32,
    residency_bytes: u64,
    vis_bytes: u64,
    depth_fb: Handle,
    upload_color: Option<(u64, u32, u32)>,
    upload_normal: Option<u64>,
}

impl Gpu {
    /// Record the live GPU-driven Nanite visibility-buffer chain directly into `self.cmd`,
    /// merging all non-empty `world.nanite_batches` via [`NaniteScenePack::from_batches`],
    /// executing HW + SW + Voxel rasterization, resolving `self.depth`, building Hi-Z, and
    /// writing shaded Nanite pixels straight into `self.lighting.gbuf.buffer`.
    pub(in crate::gpu) fn record_nanite_into_live_gbuf(
        &mut self,
        world: &World,
        width: u32,
        height: u32,
        view_proj: &[f32; 16],
        eye: [f32; 3],
    ) -> Result<(), String> {
        if world.nanite_batches.is_empty()
            || !self.nanite_caps.atomic_int64_buffer
            || !self.lighting_active()
            || self.lighting.gbuf.buffer.is_null()
            || !crate::gate::guard(crate::gate::NANITE_VIS_GBUFFER)
            || width == 0
            || height == 0
        {
            return Ok(());
        }

        // Ensure the previous in-flight frame is no longer referencing `nanite_pass`
        // upload buffers or descriptor sets before updating them.
        let other = 1 - self.flight;
        if self.flight_live[other] {
            self.wait_flight(other)?;
            self.flight_live[other] = false;
        }

        let mut pass = std::mem::take(&mut self.nanite_pass);
        let result = self.record_nanite_scene_live(&mut pass, world, width, height, *view_proj, eye);
        self.nanite_pass = pass;
        result
    }

    fn record_nanite_scene_live(
        &self,
        pass: &mut NanitePass,
        world: &World,
        width: u32,
        height: u32,
        view_proj: [f32; 16],
        eye: [f32; 3],
    ) -> Result<(), String> {
        let need_static_upload = pass.bufs.uploaded_revision != world.nanite_revision
            || pass.bufs.clusters.buffer.is_null()
            || pass.bufs.vertices.buffer.is_null()
            || pass.bufs.indices.buffer.is_null()
            || pass.bufs.instances.buffer.is_null()
            || pass.bufs.candidates.buffer.is_null()
            || pass.bufs.materials.buffer.is_null();

        let (upload_color, upload_normal) = if need_static_upload {
            self.upload_live_scene_pack(pass, world)?
        } else {
            (None, None)
        };

        let total_work = pass.bufs.uploaded_candidate_count;
        let voxel_count = pass.bufs.uploaded_voxel_count;
        if total_work == 0 && voxel_count == 0 {
            return Ok(());
        }

        let instance_count = pass.bufs.uploaded_instance_count;
        let group_residency_offset = pass.bufs.uploaded_group_offset;
        let residency_bytes = pass.bufs.uploaded_residency_bytes.max(16);
        let material_count = pass.bufs.uploaded_material_count.max(1);
        let bone_count = pass.bufs.uploaded_bone_count.max(1);

        let pixel_count = u64::from(width)
            .checked_mul(u64::from(height))
            .ok_or_else(|| "nanite live pixel count overflow".to_string())?;
        let bin_capacity = u32::try_from(pixel_count).unwrap_or(u32::MAX);
        let vis_bytes = pixel_count.saturating_mul(8);
        let bin_counts_bytes = u64::from(material_count).saturating_mul(4).max(16);
        let bin_pixels_bytes = u64::from(material_count)
            .saturating_mul(u64::from(bin_capacity))
            .saturating_mul(4);
        let shade_indirect_bytes = u64::from(material_count).saturating_mul(12).max(16);

        let work_u64 = u64::from(total_work.max(1));
        let max_hw_cap = (u64::from(self.max_storage_range) / DRAW_INDIRECT_BYTES)
            .min(work_u64)
            .max(1);
        let max_sw_cap = (u64::from(self.max_storage_range) / 4).min(work_u64).max(1);
        let max_vis_cap = (u64::from(self.max_storage_range) / 8)
            .min(work_u64)
            .clamp(1, 0x00FF_FFFF);
        let max_hw_u32 = u32::try_from(max_hw_cap).unwrap_or(u32::MAX);
        let max_sw_u32 = u32::try_from(max_sw_cap).unwrap_or(u32::MAX);
        let max_vis_u32 = u32::try_from(max_vis_cap).unwrap_or(0x00FF_FFFF);

        ensure_hiz_pyramid(self, &mut pass.bufs, width, height)?;

        let use_hiz = pass.bufs.hiz_populated
            && pass.bufs.hiz_dims == (width, height)
            && pass.bufs.prev_view_proj == Some(view_proj);
        let (hiz_w, hiz_h) = if use_hiz { (width, height) } else { (0, 0) };

        let tan_half_fov = if view_proj[5].abs() > 1.0e-4 {
            1.0 / view_proj[5].abs()
        } else {
            (60.0_f32.to_radians() * 0.5).tan()
        };

        let use_live_atlas = !pass.bufs.uploaded_has_color_override
            && !self.sampled_color.view.is_null()
            && !self.atlas_sampler.is_null();
        let (atlas_binding, mesh_and_atlas, atlas_grids, atlas_bases) = if use_live_atlas {
            let normal_view = if !self.sampled_normal.view.is_null() {
                self.sampled_normal.view
            } else {
                pass.bufs.normal_image.view
            };
            let grid_i32 = |v: u32| i32::try_from(v).unwrap_or(1).max(1);
            let strips = crate::gate::guard(crate::gate::ATLAS_STRIPS);
            let color_grid = if strips { self.atlas_layout[0].grid } else { [1, 1] };
            let normal_grid = if strips { self.atlas_layout[1].grid } else { [1, 1] };
            let color_base = if strips { self.atlas_layout[0].base } else { 0 };
            let normal_base = if strips { self.atlas_layout[1].base } else { 0 };
            let last_lod = |color: bool| -> u32 {
                let slot = usize::from(!color);
                if self.sampled_format[slot] == 37
                    && crate::gate::guard(crate::gate::ATLAS_MINIFY)
                    && self
                        .stream_sources
                        .iter()
                        .any(|s| s.sampled && s.color == color && s.shown.is_some())
                {
                    self.sampled_mips[slot].saturating_sub(1)
                } else {
                    0
                }
            };
            (
                AtlasBinding {
                    color_view: self.sampled_color.view,
                    normal_view,
                    sampler: self.atlas_sampler,
                },
                [0, self.atlas_linear, self.atlas_lod[0], self.atlas_lod[1]],
                [
                    grid_i32(color_grid[0]),
                    grid_i32(color_grid[1]),
                    grid_i32(normal_grid[0]),
                    grid_i32(normal_grid[1]),
                ],
                [color_base, normal_base, last_lod(true), last_lod(false)],
            )
        } else {
            (
                AtlasBinding {
                    color_view: pass.bufs.color_image.view,
                    normal_view: pass.bufs.normal_image.view,
                    sampler: pass.bufs.sampler,
                },
                [0, 0, 0, 0],
                [1, 1, 1, 1],
                [0, 0, 0, 0],
            )
        };

        let cull_ubo = ClusterCullUniforms {
            view_proj,
            frustum_planes: extract_normalized_frustum_planes(view_proj),
            cam_pos_and_near: [eye[0], eye[1], eye[2], DEFAULT_NEAR_PLANE_M],
            viewport_and_lod: [
                u32_to_f32(height.max(1)),
                tan_half_fov,
                pass.bufs.uploaded_lod_error_px.max(0.01),
                pass.bufs.uploaded_sw_raster_tri_px.max(0.0),
            ],
            // counts_and_hiz[0] = 0 -> read heterogeneous (inst_idx, cluster_idx) from Candidates
            counts_and_hiz: [0, hiz_w, hiz_h, MAX_PAGE_REQUESTS],
            scale_and_capacities: [1.0, 1.0, u32_to_f32(max_hw_u32), u32_to_f32(max_sw_u32)],
            inst_and_residency: [instance_count, total_work, group_residency_offset, 0],
        };
        let sw_ubo = SwRasterUniforms {
            view_proj,
            viewport_and_count: [width, height, max_sw_u32, 0],
            scissor_rect: [0, 0, width, height],
            circle_mask: [0.0; 4],
        };
        let voxel_ubo = VoxelRasterUniforms {
            view_proj,
            viewport_and_count: [width, height, voxel_count, bone_count],
            projection_params: [tan_half_fov, DEFAULT_NEAR_PLANE_M, 1.0, 0.0],
        };
        let shade_ubo = ShadeUniforms {
            view_proj,
            cam_pos_and_pad: [eye[0], eye[1], eye[2], 0.0],
            viewport_and_bin: [width, height, 0, bin_capacity],
            mesh_and_atlas,
            atlas_grids,
            view_forward_and_ortho: extract_view_forward_and_ortho(&view_proj),
            atlas_bases,
        };

        let cull_ubo_bytes = u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(240);
        ensure_buffer(self, &mut pass.bufs.cull_ubo, cull_ubo_bytes, USAGE_UNIFORM, Memory::Upload)?;
        self.write_buffer(&pass.bufs.cull_ubo, pod_bytes(&cull_ubo))?;
        ensure_buffer(self, &mut pass.bufs.sw_ubo, 112, USAGE_UNIFORM, Memory::Upload)?;
        self.write_buffer(&pass.bufs.sw_ubo, pod_bytes(&sw_ubo))?;
        ensure_buffer(self, &mut pass.bufs.voxel_ubo, 96, USAGE_UNIFORM, Memory::Upload)?;
        self.write_buffer(&pass.bufs.voxel_ubo, pod_bytes(&voxel_ubo))?;
        ensure_buffer(self, &mut pass.bufs.shade_ubo, 160, USAGE_UNIFORM, Memory::Upload)?;
        self.write_buffer(&pass.bufs.shade_ubo, pod_bytes(&shade_ubo))?;

        let req_bytes = u64::from(MAX_PAGE_REQUESTS)
            * u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16);
        ensure_buffer(self, &mut pass.bufs.req_seen, residency_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.requests, req_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.feedback_cnt, 16, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.hw_indirect, max_hw_cap * DRAW_INDIRECT_BYTES, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.sw_queue, max_sw_cap * 4, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.queue_cnt, 32, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.visible_clusters, max_vis_cap * 8, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.vis_buffer, vis_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_counts, bin_counts_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_pixels, bin_pixels_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.shade_indirect, shade_indirect_bytes, USAGE_STORAGE | USAGE_INDIRECT, Memory::Device)?;

        ensure_full_pipelines(self, &mut pass.pipes)?;
        ensure_hw_vis_framebuffer(self, &mut pass.pipes.hw_vis, width, height)?;
        let depth_fb = ensure_depth_resolve_framebuffer(
            self,
            &mut pass.pipes.depth_resolve,
            self.depth.view,
            width,
            height,
        )?;
        update_full_descriptors_with_gbuf(
            self,
            &pass.pipes,
            &pass.bufs,
            self.lighting.gbuf.buffer,
            &atlas_binding,
        )?;

        let dispatch = LiveDispatch {
            width,
            height,
            view_proj,
            total_work,
            max_hw_draws: max_hw_u32,
            max_vis_clusters: max_vis_u32,
            material_count,
            bin_capacity,
            voxel_count,
            residency_bytes,
            vis_bytes,
            depth_fb,
            upload_color,
            upload_normal,
        };
        self.record_live_commands(pass, &dispatch);
        pass.bufs.prev_view_proj = Some(view_proj);
        Ok(())
    }

    fn upload_live_scene_pack(
        &self,
        pass: &mut NanitePass,
        world: &World,
    ) -> Result<(Option<(u64, u32, u32)>, Option<u64>), String> {
        let pack = NaniteScenePack::from_batches(&world.nanite_batches);
        if pack.is_empty() {
            pass.bufs.uploaded_revision = world.nanite_revision;
            pass.bufs.uploaded_candidate_count = 0;
            pass.bufs.uploaded_voxel_count = 0;
            return Ok((None, None));
        }

        let (group_residency_offset, residency_count) = compute_residency_layout(&pack.clusters);
        let residency_bytes = u64::from(residency_count)
            .checked_mul(4)
            .ok_or_else(|| "nanite live residency size overflow".to_string())?;
        let residency = vec![1_u32; usize::try_from(residency_count).unwrap_or(1)];

        let default_mat = [NaniteMaterialDesc::default()];
        let mats = if pack.materials.is_empty() {
            &default_mat[..]
        } else {
            &pack.materials[..]
        };

        let cluster_bytes = u64::try_from(size_of_val(pack.clusters.as_slice())).unwrap_or(16).max(16);
        let vert_bytes = u64::try_from(size_of_val(pack.vertices.as_slice())).unwrap_or(16).max(16);
        let idx_bytes = u64::try_from(size_of_val(pack.indices.as_slice())).unwrap_or(16).max(16);
        let inst_bytes = u64::try_from(size_of_val(pack.instances.as_slice())).unwrap_or(16).max(16);
        let cand_bytes = u64::try_from(size_of_val(pack.candidates.as_slice())).unwrap_or(16).max(16);
        let mat_bytes = u64::try_from(size_of_val(mats)).unwrap_or(16).max(16);

        ensure_buffer(self, &mut pass.bufs.clusters, cluster_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !pack.clusters.is_empty() {
            self.write_buffer(&pass.bufs.clusters, pod_slice(&pack.clusters))?;
        }
        ensure_buffer(self, &mut pass.bufs.vertices, vert_bytes, USAGE_STORAGE | USAGE_VERTEX, Memory::Upload)?;
        if !pack.vertices.is_empty() {
            self.write_buffer(&pass.bufs.vertices, pod_slice(&pack.vertices))?;
        }
        ensure_buffer(self, &mut pass.bufs.indices, idx_bytes, USAGE_STORAGE | USAGE_INDEX, Memory::Upload)?;
        if !pack.indices.is_empty() {
            self.write_buffer(&pass.bufs.indices, pod_slice(&pack.indices))?;
        }
        ensure_buffer(self, &mut pass.bufs.instances, inst_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !pack.instances.is_empty() {
            self.write_buffer(&pass.bufs.instances, pod_slice(&pack.instances))?;
        }
        ensure_buffer(self, &mut pass.bufs.candidates, cand_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !pack.candidates.is_empty() {
            self.write_buffer(&pass.bufs.candidates, pod_slice(&pack.candidates))?;
        }
        ensure_buffer(self, &mut pass.bufs.materials, mat_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.materials, pod_slice(mats))?;
        ensure_buffer(self, &mut pass.bufs.residency, residency_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.residency, pod_slice(&residency))?;

        let voxel_bytes = u64::try_from(size_of_val(pack.voxel_bricks.as_slice())).unwrap_or(48).max(48);
        ensure_buffer(self, &mut pass.bufs.voxel_bricks, voxel_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !pack.voxel_bricks.is_empty() {
            self.write_buffer(&pass.bufs.voxel_bricks, pod_slice(&pack.voxel_bricks))?;
        }
        let default_bone = [identity_pose()];
        let bones = if pack.bone_matrices.is_empty() {
            &default_bone[..]
        } else {
            &pack.bone_matrices[..]
        };
        let bone_bytes = u64::try_from(size_of_val(bones)).unwrap_or(64).max(64);
        ensure_buffer(self, &mut pass.bufs.bone_matrices, bone_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.bone_matrices, pod_slice(bones))?;

        let color_opt = pack
            .color_atlas_rgba
            .as_ref()
            .map(|(bytes, w, h)| (bytes.as_slice(), *w, *h));
        let staged = stage_nanite_textures(self, &mut pass.bufs, color_opt)?;

        pass.bufs.uploaded_revision = world.nanite_revision;
        pass.bufs.uploaded_residency_bytes = residency_bytes;
        pass.bufs.uploaded_group_offset = group_residency_offset;
        pass.bufs.uploaded_instance_count = u32::try_from(pack.instances.len()).unwrap_or(0);
        pass.bufs.uploaded_candidate_count = u32::try_from(pack.candidates.len()).unwrap_or(0);
        pass.bufs.uploaded_material_count = u32::try_from(mats.len()).unwrap_or(1);
        pass.bufs.uploaded_voxel_count = u32::try_from(pack.voxel_bricks.len()).unwrap_or(0);
        pass.bufs.uploaded_bone_count = u32::try_from(bones.len()).unwrap_or(1);
        pass.bufs.uploaded_lod_error_px = pack.lod_error_px;
        pass.bufs.uploaded_sw_raster_tri_px = pack.sw_raster_tri_px;
        pass.bufs.uploaded_has_color_override = pack.color_atlas_rgba.is_some();
        Ok((staged.color, staged.normal))
    }

    fn record_live_commands(&self, pass: &mut NanitePass, d: &LiveDispatch) {
        let cmd = self.cmd;
        let bufs = &mut pass.bufs;
        let pipes = &pass.pipes;
        let cull_groups = d.total_work.div_ceil(64).max(1);
        let classify_x = d.width.div_ceil(8).max(1);
        let classify_y = d.height.div_ceil(8).max(1);
        let args_groups = d.material_count.div_ceil(64).max(1);
        let init_queue_cnt: [u32; 8] = [0, 1, 1, 0, 0, d.max_vis_clusters, 0, 0];
        let bin_counts_bytes = u64::from(d.material_count).saturating_mul(4).max(4);
        let classify_push = ClassifyPush {
            width: d.width,
            height: d.height,
            max_materials: d.material_count,
            bin_capacity: d.bin_capacity,
        };
        let args_push = ShadeArgsPush {
            material_count: d.material_count,
            bin_capacity: d.bin_capacity,
        };

        // Wait for host uploads and `raster_scene` fragment writes to `self.lighting.gbuf`.
        cmd_memory_barrier(
            self,
            cmd,
            HOST_STAGE | FRAGMENT_STAGE,
            TRANSFER_STAGE | COMPUTE_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE,
            HOST_WRITE | SHADER_WRITE,
            TRANSFER_READ | SHADER_READ | SHADER_WRITE | INDEX_READ | VERTEX_ATTR_READ,
        );

        if !bufs.hiz_ready {
            cmd_image_layout_range(
                self,
                cmd,
                bufs.hiz_image.image,
                0,
                5,
                TOP_OF_PIPE_STAGE,
                COMPUTE_STAGE,
                0,
                SHADER_READ,
                0,
                bufs.hiz_mips.max(1),
            );
            bufs.hiz_ready = true;
        }
        if let Some((off, w, h)) = d.upload_color {
            cmd_image_layout(self, cmd, bufs.color_image.image, 0, 7, TOP_OF_PIPE_STAGE, TRANSFER_STAGE, 0, TRANSFER_WRITE);
            cmd_copy_buffer_to_image(self, cmd, bufs.tex_staging.buffer, off, bufs.color_image.image, w, h);
            cmd_image_layout(self, cmd, bufs.color_image.image, 7, 5, TRANSFER_STAGE, COMPUTE_STAGE, TRANSFER_WRITE, SHADER_READ);
            bufs.color_ready = true;
        }
        if let Some(off) = d.upload_normal {
            cmd_image_layout(self, cmd, bufs.normal_image.image, 0, 7, TOP_OF_PIPE_STAGE, TRANSFER_STAGE, 0, TRANSFER_WRITE);
            cmd_copy_buffer_to_image(self, cmd, bufs.tex_staging.buffer, off, bufs.normal_image.image, 1, 1);
            cmd_image_layout(self, cmd, bufs.normal_image.image, 7, 5, TRANSFER_STAGE, COMPUTE_STAGE, TRANSFER_WRITE, SHADER_READ);
            bufs.normal_ready = true;
        }

        // SAFETY: `self.cmd` is recording inside `record_and_submit`, all bound buffers/images
        // stay alive across this flight, and `self.lighting.gbuf` is already initialized.
        unsafe {
            // Clear only Nanite's own scratch buffers; preserve `self.lighting.gbuf` from `raster_scene`.
            (self.fns.cmd_fill_buffer)(cmd, bufs.vis_buffer.buffer, 0, d.vis_bytes, 0);
            (self.fns.cmd_fill_buffer)(cmd, bufs.bin_counts.buffer, 0, bin_counts_bytes, 0);
            (self.fns.cmd_fill_buffer)(cmd, bufs.req_seen.buffer, 0, d.residency_bytes, 0);
            (self.fns.cmd_fill_buffer)(cmd, bufs.feedback_cnt.buffer, 0, 16, 0);
            if pipes.hw_vis.draw_indirect_count_fn.is_none() && d.total_work > 0 {
                let clear_hw = u64::from(d.max_hw_draws.min(65_536)).saturating_mul(20);
                if clear_hw > 0 {
                    (self.fns.cmd_fill_buffer)(cmd, bufs.hw_indirect.buffer, 0, clear_hw, 0);
                }
            }
            (self.fns.cmd_update_buffer)(cmd, bufs.queue_cnt.buffer, 0, 32, pod_bytes(&init_queue_cnt).as_ptr().cast());
            cmd_memory_barrier(
                self,
                cmd,
                TRANSFER_STAGE | COMPUTE_STAGE,
                COMPUTE_STAGE | DRAW_INDIRECT_STAGE,
                TRANSFER_WRITE | SHADER_WRITE,
                SHADER_READ | SHADER_WRITE | INDIRECT_READ,
            );

            if d.total_work > 0 {
                // Stage 1: Cluster Cull (heterogeneous Candidates)
                bind_compute(self, cmd, &pipes.cull);
                (self.fns.cmd_dispatch)(cmd, cull_groups, 1, 1);
                cmd_memory_barrier(
                    self,
                    cmd,
                    COMPUTE_STAGE,
                    COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
                    SHADER_WRITE,
                    SHADER_READ | SHADER_WRITE | INDIRECT_READ | INDEX_READ | VERTEX_ATTR_READ,
                );

                // Stage 2a: HW VisBuffer Graphics Raster (large triangles & near-plane clips)
                record_hw_vis_pass(
                    self,
                    cmd,
                    &pipes.hw_vis,
                    bufs,
                    d.width,
                    d.height,
                    &d.view_proj,
                    d.max_hw_draws,
                );
                cmd_memory_barrier(
                    self,
                    cmd,
                    FRAGMENT_STAGE,
                    COMPUTE_STAGE,
                    SHADER_WRITE,
                    SHADER_READ | SHADER_WRITE,
                );

                // Stage 2b: SW Compute Raster (micro-triangles via indirect dispatch)
                bind_compute(self, cmd, &pipes.sw_raster);
                (self.fns.cmd_dispatch_indirect)(cmd, bufs.queue_cnt.buffer, 0);
            }

            // Stage 2c: Voxel Compute Raster (distant porous foliage bricks)
            if d.voxel_count > 0 {
                bind_compute(self, cmd, &pipes.voxel_raster);
                (self.fns.cmd_dispatch)(cmd, d.voxel_count, 1, 1);
            }

            cmd_memory_barrier(self, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ);

            // Stage 2d: Depth Resolve (`vis_buffer` -> `self.depth` with COMPARE_OP_GREATER)
            record_depth_resolve_pass(self, cmd, &pipes.depth_resolve, d.depth_fb, d.width, d.height);

            // Stage 2e: Build Multi-Mip Reversed-Z Hi-Z Pyramid for next frame's occlusion culling
            record_hiz_build(self, cmd, pipes, bufs, d.width, d.height);

            // Stage 3: 8x8 Tile Classify
            bind_compute(self, cmd, &pipes.classify);
            (self.fns.cmd_push)(cmd, pipes.classify.pipe_layout, 0x20, 0, 16, pod_bytes(&classify_push).as_ptr().cast());
            (self.fns.cmd_dispatch)(cmd, classify_x, classify_y, 1);
            cmd_memory_barrier(self, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ);

            // Stage 4: Build Shade Indirect Args
            bind_compute(self, cmd, &pipes.shade_args);
            (self.fns.cmd_push)(cmd, pipes.shade_args.pipe_layout, 0x20, 0, 8, pod_bytes(&args_push).as_ptr().cast());
            (self.fns.cmd_dispatch)(cmd, args_groups, 1, 1);
            cmd_memory_barrier(self, cmd, COMPUTE_STAGE, DRAW_INDIRECT_STAGE, SHADER_WRITE, INDIRECT_READ);

            // Stage 5: Indirect 1x1 PBR Shade directly into `self.lighting.gbuf.buffer`
            bind_compute(self, cmd, &pipes.shade);
            for mat_id in 0..d.material_count {
                let push = ShadePush { mat_id };
                (self.fns.cmd_push)(cmd, pipes.shade.pipe_layout, 0x20, 0, 4, pod_bytes(&push).as_ptr().cast());
                (self.fns.cmd_dispatch_indirect)(cmd, bufs.shade_indirect.buffer, u64::from(mat_id) * 12);
            }
            // Publish Nanite G-buffer writes to Lighting v3 compute passes.
            cmd_memory_barrier(self, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ | SHADER_WRITE);
        }
    }
}
