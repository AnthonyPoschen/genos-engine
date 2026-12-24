//! Live-frame Nanite compute pass recording directly into Lighting v3 `self.lighting.gbuf.buffer`.
//!
//! Runs inside `Gpu::record_and_submit` right after `raster_scene` finishes and before
//! `lighting_passes` reads `self.lighting.gbuf.buffer`, depth-merging Nanite pixels
//! directly into the live Lighting v3 G-buffer with zero intermediate copy.

use std::mem::{size_of, size_of_val};

use super::super::{pod_bytes, pod_slice, Gpu, Memory};
use super::buffers::{
    collect_instance_transforms, compute_residency_layout, ensure_buffer, ensure_sampler_and_hiz,
    extract_normalized_frustum_planes, stage_nanite_textures, u32_to_f32, ClassifyPush,
    ClusterCullUniforms, ShadeArgsPush, ShadePush, ShadeUniforms, SwRasterUniforms,
    DRAW_INDIRECT_BYTES, MAX_PAGE_REQUESTS, USAGE_INDIRECT, USAGE_STORAGE, USAGE_TRANSFER_DST,
    USAGE_TRANSFER_SRC, USAGE_UNIFORM,
};
use super::execute::bind_compute;
use super::pipelines::{ensure_full_pipelines, update_full_descriptors_with_gbuf};
use super::vk_ops::{
    cmd_copy_buffer_to_image, cmd_image_layout, cmd_memory_barrier, COMPUTE_STAGE,
    DRAW_INDIRECT_STAGE, FRAGMENT_STAGE, HOST_STAGE, HOST_WRITE, INDIRECT_READ, SHADER_READ,
    SHADER_WRITE, TOP_OF_PIPE_STAGE, TRANSFER_READ, TRANSFER_STAGE, TRANSFER_WRITE,
};
use super::NanitePass;
use crate::nanite_vis::{GpuPageRequest, NaniteMaterialDesc};
use crate::reversed_z::DEFAULT_NEAR_PLANE_M;
use crate::world::{NaniteBatch, World};

struct LiveDispatch {
    width: u32,
    height: u32,
    total_work: u32,
    clusters_per_mesh: u32,
    material_count: u32,
    bin_capacity: u32,
    residency_bytes: u64,
    vis_bytes: u64,
    upload_color: Option<(u64, u32, u32)>,
    upload_normal: Option<u64>,
}

impl Gpu {
    /// Record the live GPU-driven Nanite visibility-buffer chain directly into `self.cmd`,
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

        let Some(batch) = world
            .nanite_batches
            .iter()
            .find(|b| !b.clusters.is_empty() && !b.vertices.is_empty() && !b.indices.is_empty())
        else {
            return Ok(());
        };

        // Ensure the previous in-flight frame is no longer referencing `nanite_pass`
        // upload buffers or descriptor sets before updating them.
        let other = 1 - self.flight;
        if self.flight_live[other] {
            self.wait_flight(other)?;
            self.flight_live[other] = false;
        }

        let mut pass = std::mem::take(&mut self.nanite_pass);
        let result = self.record_nanite_batch_live(
            &mut pass,
            batch,
            world.nanite_revision,
            width,
            height,
            *view_proj,
            eye,
        );
        self.nanite_pass = pass;
        result
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "live frame dispatch bundles viewport, camera, and batch revision"
    )]
    fn record_nanite_batch_live(
        &self,
        pass: &mut NanitePass,
        batch: &NaniteBatch,
        revision: u64,
        width: u32,
        height: u32,
        view_proj: [f32; 16],
        eye: [f32; 3],
    ) -> Result<(), String> {
        let inst_transforms = collect_instance_transforms(&batch.instances);
        if inst_transforms.is_empty() {
            return Ok(());
        }

        let clusters_per_mesh = u32::try_from(batch.clusters.len())
            .map_err(|_| "nanite live cluster count overflow".to_string())?;
        let instance_count = u32::try_from(inst_transforms.len())
            .map_err(|_| "nanite live instance count overflow".to_string())?;
        let total_work = instance_count
            .checked_mul(clusters_per_mesh)
            .ok_or_else(|| "nanite live total work overflow".to_string())?;
        let (group_residency_offset, residency_count) = compute_residency_layout(&batch.clusters);
        let residency_bytes = u64::from(residency_count)
            .checked_mul(4)
            .ok_or_else(|| "nanite live residency size overflow".to_string())?;

        let default_mat = [NaniteMaterialDesc::default()];
        let mats = if batch.materials.is_empty() {
            &default_mat[..]
        } else {
            &batch.materials[..]
        };
        let material_count =
            u32::try_from(mats.len()).map_err(|_| "nanite live material overflow".to_string())?;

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

        let max_hw_cap = (u64::from(self.max_storage_range) / DRAW_INDIRECT_BYTES)
            .min(u64::from(total_work))
            .max(1);
        let max_sw_cap = (u64::from(self.max_storage_range) / 4)
            .min(u64::from(total_work))
            .max(1);
        let max_sw_u32 = u32::try_from(max_sw_cap).unwrap_or(u32::MAX);

        let tan_half_fov = if view_proj[5].abs() > 1.0e-4 {
            1.0 / view_proj[5].abs()
        } else {
            (60.0_f32.to_radians() * 0.5).tan()
        };
        let cull_ubo = ClusterCullUniforms {
            view_proj,
            frustum_planes: extract_normalized_frustum_planes(view_proj),
            cam_pos_and_near: [eye[0], eye[1], eye[2], DEFAULT_NEAR_PLANE_M],
            viewport_and_lod: [
                u32_to_f32(height.max(1)),
                tan_half_fov,
                batch.lod_error_px.max(0.01),
                batch.sw_raster_tri_px.max(0.0),
            ],
            counts_and_hiz: [clusters_per_mesh, 0, 0, MAX_PAGE_REQUESTS],
            scale_and_capacities: [
                1.0,
                1.0,
                u32_to_f32(u32::try_from(max_hw_cap).unwrap_or(u32::MAX)),
                u32_to_f32(max_sw_u32),
            ],
            inst_and_residency: [instance_count, total_work, group_residency_offset, 0],
        };
        let sw_ubo = SwRasterUniforms {
            view_proj,
            viewport_and_count: [width, height, max_sw_u32, 0],
            meta: [clusters_per_mesh, instance_count, 0, 0],
        };
        let shade_ubo = ShadeUniforms {
            view_proj,
            cam_pos_and_pad: [eye[0], eye[1], eye[2], 0.0],
            viewport_and_bin: [width, height, 0, bin_capacity],
            mesh_and_atlas: [clusters_per_mesh, 0, 0, 0],
            atlas_grids: [1, 1, 1, 1],
        };

        let cull_ubo_bytes = u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(240);
        ensure_buffer(self, &mut pass.bufs.cull_ubo, cull_ubo_bytes, USAGE_UNIFORM, Memory::Upload)?;
        self.write_buffer(&pass.bufs.cull_ubo, pod_bytes(&cull_ubo))?;
        ensure_buffer(self, &mut pass.bufs.sw_ubo, 96, USAGE_UNIFORM, Memory::Upload)?;
        self.write_buffer(&pass.bufs.sw_ubo, pod_bytes(&sw_ubo))?;
        ensure_buffer(self, &mut pass.bufs.shade_ubo, 128, USAGE_UNIFORM, Memory::Upload)?;
        self.write_buffer(&pass.bufs.shade_ubo, pod_bytes(&shade_ubo))?;

        let need_static_upload = pass.bufs.uploaded_revision != revision
            || pass.bufs.clusters.buffer.is_null()
            || pass.bufs.vertices.buffer.is_null()
            || pass.bufs.indices.buffer.is_null()
            || pass.bufs.instances.buffer.is_null()
            || pass.bufs.materials.buffer.is_null();

        let (upload_color, upload_normal) = if need_static_upload {
            let cluster_bytes = u64::try_from(size_of_val(batch.clusters.as_slice()))
                .map_err(|_| "nanite live cluster size".to_string())?;
            let vert_bytes = u64::try_from(size_of_val(batch.vertices.as_slice()))
                .map_err(|_| "nanite live vertex size".to_string())?;
            let idx_bytes = u64::try_from(size_of_val(batch.indices.as_slice()))
                .map_err(|_| "nanite live index size".to_string())?;
            let inst_bytes = u64::try_from(size_of_val(inst_transforms.as_slice()))
                .map_err(|_| "nanite live instance size".to_string())?;
            let mat_bytes = u64::try_from(size_of_val(mats))
                .map_err(|_| "nanite live material size".to_string())?;
            let residency = vec![1_u32; usize::try_from(residency_count).unwrap_or(1)];

            ensure_buffer(self, &mut pass.bufs.clusters, cluster_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.clusters, pod_slice(&batch.clusters))?;
            ensure_buffer(self, &mut pass.bufs.vertices, vert_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.vertices, pod_slice(&batch.vertices))?;
            ensure_buffer(self, &mut pass.bufs.indices, idx_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.indices, pod_slice(&batch.indices))?;
            ensure_buffer(self, &mut pass.bufs.instances, inst_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.instances, pod_slice(&inst_transforms))?;
            ensure_buffer(self, &mut pass.bufs.materials, mat_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.materials, pod_slice(mats))?;
            ensure_buffer(self, &mut pass.bufs.residency, residency_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.residency, pod_slice(&residency))?;

            let color_opt = batch
                .color_atlas_rgba
                .as_ref()
                .map(|(bytes, w, h)| (bytes.as_slice(), *w, *h));
            let staged = stage_nanite_textures(self, &mut pass.bufs, color_opt)?;
            pass.bufs.uploaded_revision = revision;
            pass.bufs.uploaded_residency_bytes = residency_bytes;
            (staged.color, staged.normal)
        } else {
            (None, None)
        };

        let req_bytes = u64::from(MAX_PAGE_REQUESTS)
            * u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16);
        ensure_buffer(self, &mut pass.bufs.req_seen, residency_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.requests, req_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.feedback_cnt, 16, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.hw_indirect, max_hw_cap * DRAW_INDIRECT_BYTES, USAGE_STORAGE | USAGE_INDIRECT, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.sw_queue, max_sw_cap * 4, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.queue_cnt, 16, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.vis_buffer, vis_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_counts, bin_counts_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_pixels, bin_pixels_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.shade_indirect, shade_indirect_bytes, USAGE_STORAGE | USAGE_INDIRECT, Memory::Device)?;
        ensure_sampler_and_hiz(self, &mut pass.bufs)?;
        ensure_full_pipelines(self, &mut pass.pipes)?;
        update_full_descriptors_with_gbuf(self, &pass.pipes, &pass.bufs, self.lighting.gbuf.buffer)?;

        let dispatch = LiveDispatch {
            width,
            height,
            total_work,
            clusters_per_mesh,
            material_count,
            bin_capacity,
            residency_bytes,
            vis_bytes,
            upload_color,
            upload_normal,
        };
        self.record_live_commands(pass, &dispatch);
        Ok(())
    }

    fn record_live_commands(&self, pass: &mut NanitePass, d: &LiveDispatch) {
        let cmd = self.cmd;
        let bufs = &mut pass.bufs;
        let pipes = &pass.pipes;
        let cull_groups = d.total_work.div_ceil(64).max(1);
        let classify_x = d.width.div_ceil(8).max(1);
        let classify_y = d.height.div_ceil(8).max(1);
        let args_groups = d.material_count.div_ceil(64).max(1);
        let init_queue_cnt: [u32; 4] = [0, 1, 1, 0];
        let bin_counts_bytes = u64::from(d.material_count).saturating_mul(4).max(4);
        let classify_push = ClassifyPush {
            width: d.width,
            height: d.height,
            max_materials: d.material_count,
            bin_capacity: d.bin_capacity,
            clusters_per_mesh: d.clusters_per_mesh,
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
            TRANSFER_STAGE | COMPUTE_STAGE,
            HOST_WRITE | SHADER_WRITE,
            TRANSFER_READ | SHADER_READ | SHADER_WRITE,
        );

        if !bufs.hiz_ready {
            cmd_image_layout(self, cmd, bufs.hiz_image.image, 0, 5, TOP_OF_PIPE_STAGE, COMPUTE_STAGE, 0, SHADER_READ);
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
            (self.fns.cmd_update_buffer)(cmd, bufs.queue_cnt.buffer, 0, 16, pod_bytes(&init_queue_cnt).as_ptr().cast());
            cmd_memory_barrier(
                self,
                cmd,
                TRANSFER_STAGE | COMPUTE_STAGE,
                COMPUTE_STAGE,
                TRANSFER_WRITE | SHADER_WRITE,
                SHADER_READ | SHADER_WRITE,
            );

            // Stage 1: Cluster Cull
            bind_compute(self, cmd, &pipes.cull);
            (self.fns.cmd_dispatch)(cmd, cull_groups, 1, 1);
            cmd_memory_barrier(self, cmd, COMPUTE_STAGE, COMPUTE_STAGE | DRAW_INDIRECT_STAGE, SHADER_WRITE, SHADER_READ | INDIRECT_READ);

            // Stage 2: SW Compute Raster (GPU-driven indirect dispatch)
            bind_compute(self, cmd, &pipes.sw_raster);
            (self.fns.cmd_dispatch_indirect)(cmd, bufs.queue_cnt.buffer, 0);
            cmd_memory_barrier(self, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ);

            // Stage 3: 8x8 Tile Classify
            bind_compute(self, cmd, &pipes.classify);
            (self.fns.cmd_push)(cmd, pipes.classify.pipe_layout, 0x20, 0, 20, pod_bytes(&classify_push).as_ptr().cast());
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
