//! Live-frame Nanite multi-batch dual HW+SW+Voxel visibility-buffer pass recording directly
//! into Lighting v3 `self.lighting.gbuf.buffer`, `self.depth`, and multi-mip Reversed-Z Hi-Z.

use std::mem::{size_of, size_of_val};

use super::super::{pod_bytes, pod_slice, Gpu, Handle, Memory};
use super::buffers::{
    compute_residency_layout, ensure_buffer, extract_normalized_frustum_planes,
    extract_view_forward_and_ortho, grow_capacity, stage_nanite_textures, u32_to_f32,
    ClassifyPush, ClusterCullUniforms, PersistentBuffers, ShadeArgsPush, ShadePush, ShadeUniforms,
    SwRasterUniforms, VoxelRasterUniforms, DRAW_INDIRECT_BYTES, MAX_PAGE_REQUESTS, USAGE_INDEX,
    USAGE_INDIRECT, USAGE_STORAGE, USAGE_TRANSFER_DST, USAGE_TRANSFER_SRC, USAGE_UNIFORM,
    USAGE_VERTEX,
};
use super::execute::{bind_compute, bind_compute_set};
use super::graphics::{
    ensure_depth_resolve_framebuffer, ensure_hiz_pyramid, ensure_hw_vis_framebuffer,
    record_depth_resolve_pass, record_hiz_build, record_hw_vis_pass,
};
use super::pipelines::{
    ensure_full_pipelines, update_flight_skin_descriptors, update_shared_descriptors, AtlasBinding,
};
use super::vk_ops::{
    cmd_buffer_barriers, cmd_copy_buffer, cmd_copy_buffer_to_image, cmd_image_layout,
    cmd_image_layout_range, read_u32s, COMPUTE_STAGE, DRAW_INDIRECT_STAGE, FRAGMENT_STAGE,
    HOST_READ, HOST_STAGE, HOST_WRITE, INDEX_READ, INDIRECT_READ, LATE_FRAG_STAGE, SHADER_READ,
    SHADER_WRITE, TOP_OF_PIPE_STAGE, TRANSFER_READ, TRANSFER_STAGE, TRANSFER_WRITE, UNIFORM_READ,
    VERTEX_ATTR_READ, VERTEX_INPUT_STAGE, VERTEX_SHADER_STAGE,
};
use super::NanitePass;
use crate::nanite_scene::NaniteScenePack;
use crate::nanite_vis::{GpuPageRequest, NaniteMaterialDesc};
use crate::nanite_world::{NaniteFrameUpload, NaniteStaticGeometry};
use crate::world::{identity_pose, BoneDualQuat, World};

/// Deferred single-view Nanite classify+shade payload executed AFTER `raster_scene_after_nanite`
/// so legacy `gbuffer.frag` (`MAT_STRAND` grass, skinned meshes) writes into a fresh `~0u` G-buffer
/// without `atomicMin` color poisoning from occluded Nanite terrain behind it.
pub(in crate::gpu) struct PendingNaniteShade {
    width: u32,
    height: u32,
    material_count: u32,
    bin_capacity: u32,
}

type StagedTextures = (Option<(u64, u32, u32)>, Option<u64>);

struct ViewPass {
    view_proj: [f32; 16],
    scissor_i32: [i32; 4],
    circle_mask: [f32; 4],
    cull_ubo: ClusterCullUniforms,
    sw_ubo: SwRasterUniforms,
    voxel_ubo: VoxelRasterUniforms,
    shade_ubo: ShadeUniforms,
    build_hiz: bool,
}

struct LiveDispatch {
    width: u32,
    height: u32,
    total_work: u32,
    max_hw_draws: u32,
    max_vis_clusters: u32,
    material_count: u32,
    bin_capacity: u32,
    voxel_count: u32,
    residency_bytes: u64,
    vis_bytes: u64,
    depth_fb: Handle,
    skin_bones_buf: Handle,
    skin_transforms_buf: Handle,
    readback_counts: bool,
    upload_color: Option<(u64, u32, u32)>,
    upload_normal: Option<u64>,
    views: Vec<ViewPass>,
}

impl Gpu {
    /// Return the static geometry hash currently resident in `NanitePass` GPU buffers.
    pub(in crate::gpu) const fn nanite_uploaded_geometry_hash(&self) -> u64 {
        self.nanite_pass.bufs.uploaded_geometry_hash
    }

    /// Force a full Nanite geometry re-upload and Hi-Z reset on the next frame (e.g. world switch).
    pub(in crate::gpu) fn invalidate_nanite_cache(&mut self) {
        self.nanite_pass.bufs.uploaded_geometry_hash = 0;
        self.nanite_pass.bufs.uploaded_instances_hash = 0;
        self.nanite_pass.bufs.uploaded_bones_hash = 0;
        self.nanite_pass.bufs.uploaded_grass_cover_hash = 0;
        self.nanite_pass.bufs.uploaded_revision = 0;
        self.nanite_pass.bufs.shared_desc_key = 0;
        self.nanite_pass.bufs.live_desc_key = [0; 2];
        self.nanite_pass.bufs.hiz_populated = false;
        self.nanite_pass.bufs.prev_view_proj = None;
    }

    /// Read back GPU-culled tracked visibility counts after `wait_gpu` on readback frames.
    pub(in crate::gpu) fn collect_nanite_cull_stats(&mut self) -> Result<(), String> {
        if !self.nanite_pass.bufs.readback_counts_ready
            || self.nanite_pass.bufs.counts_readback.buffer.is_null()
        {
            return Ok(());
        }
        self.nanite_pass.bufs.readback_counts_ready = false;
        let counts = read_u32s(self, &self.nanite_pass.bufs.counts_readback, 0, 8)?;
        self.nanite_pass.skin_stats.visible = Some(usize::try_from(counts[6]).unwrap_or(0));
        Ok(())
    }

    /// True when the current frame has rigid world geometry or explicit Nanite batches to render.
    pub(in crate::gpu) fn has_nanite_work(&self, world: &World) -> bool {
        self.nanite_caps.atomic_int64_buffer
            && self.lighting_active()
            && !self.wire_on
            && (self.nanite_frame.as_ref().is_some_and(|f| f.has_work)
                || !world.nanite_batches.is_empty())
    }

    /// Record the live GPU-driven Nanite visibility-buffer chain directly into `self.cmd`,
    /// consuming the compiled rigid world + explicit Nanite batches, executing HW + SW + Voxel
    /// rasterization across all active views (main, scope, monitor), resolving `self.depth`,
    /// building Hi-Z, and writing shaded Nanite pixels straight into `self.lighting.gbuf.buffer`.
    fn nanite_needs_host_sync(
        &self,
        world: &World,
        frame: Option<&NaniteFrameUpload>,
        width: u32,
        height: u32,
    ) -> bool {
        let bufs = &self.nanite_pass.bufs;
        let pipes = &self.nanite_pass.pipes;
        if pipes.cull.pipeline.is_null()
            || pipes.hw_vis.pipeline.is_null()
            || pipes.depth_resolve.pipeline.is_null()
            || bufs.shared_desc_key == 0
            || bufs.dummy_skin.buffer.is_null()
            || (self.copy_picture && bufs.counts_readback.size < 32)
            || bufs.hiz_dims != (width.max(1), height.max(1))
            || pipes.hw_vis.fb_dims != (width.max(1), height.max(1))
        {
            return true;
        }
        let pixel_count = u64::from(width).saturating_mul(u64::from(height));
        if bufs.vis_buffer.size < pixel_count.saturating_mul(8) {
            return true;
        }
        let depth_cached = pipes
            .depth_resolve
            .fbs
            .iter()
            .any(|&(v, w, h, fb)| v == self.depth.view && w == width && h == height && !fb.is_null());
        if !self.depth.view.is_null() && !depth_cached {
            return true;
        }
        if let Some(f) = frame {
            if f.geometry.is_some()
                || bufs.uploaded_geometry_hash != f.geometry_hash
                || bufs.uploaded_instances_hash != f.instances_hash
                || bufs.uploaded_bones_hash != f.bones_hash
                || bufs.uploaded_grass_cover_hash != f.grass_cover_hash
                || bufs.clusters.buffer.is_null()
                || bufs.instances.buffer.is_null()
                || bufs.bone_matrices.buffer.is_null()
                || bufs.grass_cover.buffer.is_null()
            {
                return true;
            }
        } else if bufs.uploaded_revision != world.nanite_revision
            || bufs.clusters.buffer.is_null()
            || bufs.instances.buffer.is_null()
        {
            return true;
        }
        let expected_shared = compute_shared_desc_key(bufs);
        bufs.shared_desc_key != expected_shared
    }

    pub(in crate::gpu) fn record_nanite_vis_and_depth(
        &mut self,
        world: &World,
        width: u32,
        height: u32,
        view_proj: &[f32; 16],
        eye: [f32; 3],
    ) -> Result<Option<PendingNaniteShade>, String> {
        let frame = self.nanite_frame.take();
        let has_work = frame.as_ref().is_some_and(|f| f.has_work) || !world.nanite_batches.is_empty();
        if !has_work
            || !self.nanite_caps.atomic_int64_buffer
            || !self.lighting_active()
            || self.wire_on
            || self.lighting.gbuf.buffer.is_null()
            || !crate::gate::guard(crate::gate::NANITE_VIS_GBUFFER)
            || width == 0
            || height == 0
        {
            return Ok(None);
        }

        // Wait on the other flight ONLY when host-visible Nanite buffers, allocations,
        // or descriptor sets must mutate. Steady-state frames overlap freely on the GPU.
        let other = 1 - self.flight;
        if self.flight_live[other] && self.nanite_needs_host_sync(world, frame.as_ref(), width, height) {
            self.wait_flight(other)?;
            self.flight_live[other] = false;
        }

        let mut pass = std::mem::take(&mut self.nanite_pass);
        let result = self.record_nanite_scene_live(
            &mut pass,
            world,
            frame,
            width,
            height,
            *view_proj,
            eye,
        );
        self.nanite_pass = pass;
        result
    }

    /// Execute Phase B (2-pass tile classify + prefix-sum shade args + indirect 1x1 PBR shade)
    /// for a single-view frame AFTER `raster_scene_after_nanite` has written legacy foreground
    /// surfaces (such as `MAT_STRAND` grass and skinned meshes) into `self.lighting.gbuf.buffer`.
    pub(in crate::gpu) fn record_nanite_deferred_shade(&self, shade: &PendingNaniteShade) {
        let cmd = self.cmd;
        let bufs = &self.nanite_pass.bufs;
        let pipes = &self.nanite_pass.pipes;
        // Make legacy fragment G-buffer writes (or initial lighting_begin clear) visible to compute shade.
        cmd_buffer_barriers(
            self,
            cmd,
            TRANSFER_STAGE | FRAGMENT_STAGE,
            COMPUTE_STAGE,
            TRANSFER_WRITE | SHADER_WRITE,
            SHADER_READ | SHADER_WRITE,
            &[self.lighting.gbuf.buffer],
        );
        self.record_classify_and_shade(
            cmd,
            pipes,
            bufs,
            shade.width,
            shade.height,
            shade.material_count,
            shade.bin_capacity,
        );
        // Publish Nanite G-buffer writes to Lighting v3 compute passes and any subsequent raster.
        cmd_buffer_barriers(
            self,
            cmd,
            COMPUTE_STAGE,
            COMPUTE_STAGE | FRAGMENT_STAGE,
            SHADER_WRITE,
            SHADER_READ | SHADER_WRITE,
            &[self.lighting.gbuf.buffer],
        );
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "live Nanite pass requires world, compiled frame payload, viewport, matrix, and eye"
    )]
    fn record_nanite_scene_live(
        &self,
        pass: &mut NanitePass,
        world: &World,
        frame: Option<NaniteFrameUpload>,
        width: u32,
        height: u32,
        view_proj: [f32; 16],
        eye: [f32; 3],
    ) -> Result<Option<PendingNaniteShade>, String> {
        let geometry_or_instances_changed = match frame.as_ref() {
            Some(f) => {
                f.geometry.is_some()
                    || pass.bufs.uploaded_geometry_hash != f.geometry_hash
                    || pass.bufs.uploaded_instances_hash != f.instances_hash
            }
            None => pass.bufs.uploaded_revision != world.nanite_revision,
        };

        let (tracked_candidates, tracked_batches) = frame
            .as_ref()
            .map_or((0, 0), |f| (f.tracked_candidates, f.tracked_batches));
        let (upload_color, upload_normal, relative_z, parallel_half, view_forward) =
            if let Some(frame) = frame {
                let (c, n) = self.upload_compiled_frame(pass, &frame)?;
                (c, n, frame.relative_z, frame.parallel_half, frame.view_forward)
            } else {
                let (c, n) = self.upload_legacy_batches(pass, world)?;
                (c, n, 0.0, 0.0, [0.0, 0.0, -1.0])
            };

        let total_work = pass.bufs.uploaded_candidate_count;
        let voxel_count = pass.bufs.uploaded_voxel_count;
        if total_work == 0 && voxel_count == 0 {
            return Ok(None);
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
        let bin_pixels_bytes = pixel_count.saturating_mul(4).max(16);
        let shade_indirect_bytes = u64::from(material_count).saturating_mul(12).max(16);

        let work_u64 = u64::from(total_work.max(1));
        let vis_work_u64 = u64::from(total_work)
            .saturating_add(u64::from(voxel_count))
            .max(1);
        let max_hw_cap = (u64::from(self.max_storage_range) / DRAW_INDIRECT_BYTES)
            .min(work_u64)
            .max(1);
        let max_sw_cap = (u64::from(self.max_storage_range) / 4).min(work_u64).max(1);
        let max_vis_cap = (u64::from(self.max_storage_range) / 8)
            .min(vis_work_u64)
            .clamp(1, 0x00FF_FFFF);
        let max_hw_u32 = u32::try_from(max_hw_cap).unwrap_or(u32::MAX);
        let max_sw_u32 = u32::try_from(max_sw_cap).unwrap_or(u32::MAX);
        let max_vis_u32 = u32::try_from(max_vis_cap).unwrap_or(0x00FF_FFFF);

        ensure_hiz_pyramid(self, &mut pass.bufs, width, height)?;

        let use_live_atlas = !pass.bufs.uploaded_has_color_override
            && !self.sampled_color.view.is_null()
            && !self.atlas_sampler.is_null();
        let (atlas_binding, mesh_and_atlas, atlas_grids, atlas_bases) =
            self.resolve_atlas_binding(pass, use_live_atlas);

        let views = self.build_view_passes(
            pass,
            width,
            height,
            view_proj,
            eye,
            relative_z,
            parallel_half,
            view_forward,
            instance_count,
            total_work,
            group_residency_offset,
            max_hw_u32,
            max_sw_u32,
            voxel_count,
            bone_count,
            bin_capacity,
            mesh_and_atlas,
            atlas_grids,
            atlas_bases,
            geometry_or_instances_changed,
        );

        let cull_ubo_bytes = u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(240);
        let shade_ubo_bytes = u64::try_from(size_of::<ShadeUniforms>()).unwrap_or(224);
        let gen = &mut pass.bufs.buf_generation;
        ensure_buffer(
            self,
            &mut pass.bufs.cull_ubo,
            gen,
            cull_ubo_bytes,
            USAGE_UNIFORM | USAGE_TRANSFER_DST,
            Memory::Upload,
        )?;
        ensure_buffer(
            self,
            &mut pass.bufs.sw_ubo,
            gen,
            112,
            USAGE_UNIFORM | USAGE_TRANSFER_DST,
            Memory::Upload,
        )?;
        ensure_buffer(
            self,
            &mut pass.bufs.voxel_ubo,
            gen,
            96,
            USAGE_UNIFORM | USAGE_TRANSFER_DST,
            Memory::Upload,
        )?;
        ensure_buffer(
            self,
            &mut pass.bufs.shade_ubo,
            gen,
            shade_ubo_bytes,
            USAGE_UNIFORM | USAGE_TRANSFER_DST,
            Memory::Upload,
        )?;

        let req_bytes = u64::from(MAX_PAGE_REQUESTS)
            * u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16);
        let hw_alloc = grow_capacity(max_hw_cap * DRAW_INDIRECT_BYTES, 4096 * DRAW_INDIRECT_BYTES);
        let sw_alloc = grow_capacity(max_sw_cap * 4, 4096 * 4);
        let vis_cluster_alloc = grow_capacity(max_vis_cap * 8, 4096 * 8);
        let bin_meta_alloc = grow_capacity(bin_counts_bytes, 256 * 4);
        let shade_ind_alloc = grow_capacity(shade_indirect_bytes, 256 * 12);
        let req_seen_alloc = grow_capacity(residency_bytes, 4096);
        ensure_buffer(self, &mut pass.bufs.req_seen, gen, req_seen_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.requests, gen, req_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.feedback_cnt, gen, 16, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.hw_indirect, gen, hw_alloc, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.sw_queue, gen, sw_alloc, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.queue_cnt, gen, 32, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.visible_clusters, gen, vis_cluster_alloc, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.vis_buffer, gen, vis_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_counts, gen, bin_meta_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_offsets, gen, bin_meta_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_cursors, gen, bin_meta_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_pixels, gen, bin_pixels_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.shade_indirect, gen, shade_ind_alloc, USAGE_STORAGE | USAGE_INDIRECT, Memory::Device)?;
        if pass.bufs.dummy_skin.buffer.is_null() {
            ensure_buffer(self, &mut pass.bufs.dummy_skin, gen, 32, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.dummy_skin, pod_slice(&[BoneDualQuat::IDENTITY]))?;
        }
        let readback_counts = self.copy_picture && total_work > 0;
        if readback_counts {
            ensure_buffer(
                self,
                &mut pass.bufs.counts_readback,
                gen,
                32,
                USAGE_TRANSFER_DST,
                Memory::Readback,
            )?;
        }

        ensure_full_pipelines(self, &mut pass.pipes)?;
        ensure_hw_vis_framebuffer(self, &mut pass.pipes.hw_vis, width, height)?;
        let depth_fb = ensure_depth_resolve_framebuffer(
            self,
            &mut pass.pipes.depth_resolve,
            self.depth.view,
            width,
            height,
        )?;
        let slot = self.flight & 1;
        let skin_bones_buf = if !self.bone_bufs[slot].buffer.is_null() {
            self.bone_bufs[slot].buffer
        } else {
            pass.bufs.dummy_skin.buffer
        };
        let skin_transforms_ref = self.skin_cache.output(slot, &self.bone_bufs[slot]);
        let skin_transforms_buf = if !skin_transforms_ref.buffer.is_null() {
            skin_transforms_ref.buffer
        } else {
            skin_bones_buf
        };
        let shared_key = compute_shared_desc_key(&pass.bufs);
        if pass.bufs.shared_desc_key != shared_key {
            update_shared_descriptors(self, &pass.pipes, &pass.bufs)?;
            pass.bufs.shared_desc_key = shared_key;
        }
        let flight_key = compute_flight_desc_key(
            &pass.bufs,
            self.lighting.gbuf.buffer,
            &atlas_binding,
            skin_bones_buf,
            skin_transforms_buf,
        );
        if pass.bufs.live_desc_key[slot] != flight_key {
            update_flight_skin_descriptors(
                self,
                &pass.pipes,
                &pass.bufs,
                self.lighting.gbuf.buffer,
                &atlas_binding,
                slot,
                skin_bones_buf,
                skin_transforms_buf,
            )?;
            pass.bufs.live_desc_key[slot] = flight_key;
        }

        let used_hiz = views.first().is_some_and(|v| v.cull_ubo.counts_and_hiz[1] > 0);
        pass.bufs.last_hiz_used = used_hiz;
        pass.bufs.readback_counts_ready = readback_counts;
        pass.skin_stats = super::SkinDrawStats {
            candidates: tracked_candidates,
            batches: tracked_batches,
            indexed: 0,
            visible: None,
            hiz: used_hiz,
        };

        let primary_vp = views.first().map(|v| v.view_proj);
        let dispatch = LiveDispatch {
            width,
            height,
            total_work,
            max_hw_draws: max_hw_u32,
            max_vis_clusters: max_vis_u32,
            material_count,
            bin_capacity,
            voxel_count,
            residency_bytes,
            vis_bytes,
            depth_fb,
            skin_bones_buf,
            skin_transforms_buf,
            readback_counts,
            upload_color,
            upload_normal,
            views,
        };
        let pending = self.record_live_commands(pass, &dispatch);
        pass.bufs.prev_view_proj = primary_vp;
        Ok(pending)
    }

    fn resolve_atlas_binding(
        &self,
        pass: &NanitePass,
        use_live_atlas: bool,
    ) -> (AtlasBinding, [u32; 4], [i32; 4], [u32; 4]) {
        let aniso = self.materials.anisotropy.taps().max(1);
        if use_live_atlas {
            let (normal_view, normal_layout) = if !self.sampled_normal.view.is_null() {
                (self.sampled_normal.view, 1)
            } else {
                (pass.bufs.normal_image.view, 5)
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
                    color_layout: 1,
                    normal_view,
                    normal_layout,
                    sampler: self.atlas_sampler,
                },
                [aniso, self.atlas_linear, self.atlas_lod[0], self.atlas_lod[1]],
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
                    color_layout: 5,
                    normal_view: pass.bufs.normal_image.view,
                    normal_layout: 5,
                    sampler: pass.bufs.sampler,
                },
                [aniso, 0, 0, 0],
                [1, 1, 1, 1],
                [0, 0, 0, 0],
            )
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "view-pass builder packs camera, viewport, capacities, and atlas uniforms"
    )]
    fn build_view_passes(
        &self,
        pass: &NanitePass,
        width: u32,
        height: u32,
        matrix: [f32; 16],
        eye: [f32; 3],
        relative_z: f32,
        parallel_half: f32,
        view_forward: [f32; 3],
        instance_count: u32,
        total_work: u32,
        group_residency_offset: u32,
        max_hw_u32: u32,
        max_sw_u32: u32,
        voxel_count: u32,
        bone_count: u32,
        bin_capacity: u32,
        mesh_and_atlas: [u32; 4],
        atlas_grids: [i32; 4],
        atlas_bases: [u32; 4],
        geometry_or_instances_changed: bool,
    ) -> Vec<ViewPass> {
        let full_w = i32::try_from(width).unwrap_or(i32::MAX);
        let full_h = i32::try_from(height).unwrap_or(i32::MAX);
        let full_sc = [0_i32, 0, full_w, full_h];
        let wf = u32_to_f32(width);
        let hf = u32_to_f32(height);
        let base_origin = if relative_z != 0.0 { eye } else { [0.0; 3] };

        let pass_count = if self.monitor.is_some() {
            3_usize
        } else if self.scope_mask.is_some() {
            2_usize
        } else {
            1_usize
        };
        let mut views = Vec::with_capacity(pass_count);

        for pass_idx in 0..pass_count {
            let zoomed = pass_idx != 0;
            let mut raw_vp = matrix;
            let mut scissor = full_sc;
            let mut circle_mask = [0.0_f32; 4];
            let mut cam_pos = [
                eye[0] - base_origin[0],
                eye[1] - base_origin[1],
                eye[2] - base_origin[2],
            ];
            let mut near_plane = if relative_z != 0.0 {
                relative_z
            } else {
                genos_scene::CAMERA_NEAR
            };

            if let Some(frame) = self.monitor {
                if zoomed {
                    let Some(panel) = frame.panels[pass_idx - 1] else {
                        continue;
                    };
                    let mon_eye = [frame.words[0][0], frame.words[0][1], frame.words[0][2]];
                    raw_vp = adjust_monitor_projection(panel.projection, base_origin, mon_eye);
                    cam_pos = [
                        mon_eye[0] - base_origin[0],
                        mon_eye[1] - base_origin[1],
                        mon_eye[2] - base_origin[2],
                    ];
                    near_plane = panel.projection[14].abs().max(genos_scene::CAMERA_NEAR);
                    let sx = clamp_f32_to_i32(panel.scissor[0], 0, full_w);
                    let sy = clamp_f32_to_i32(panel.scissor[1], 0, full_h);
                    let sw = clamp_f32_to_i32(panel.scissor[2], 0, full_w.saturating_sub(sx));
                    let sh = clamp_f32_to_i32(panel.scissor[3], 0, full_h.saturating_sub(sy));
                    scissor = [sx, sy, sw, sh];
                }
            } else if let Some(mask) = self.scope_mask {
                let radius = mask.radius * hf * 0.5;
                let cx = (1.0 + mask.centre[0]) * wf * 0.5;
                let cy = (1.0 + mask.centre[1]) * hf * 0.5;
                let side = if zoomed { -1.0 } else { 1.0 };
                circle_mask = [cx, cy, radius * radius, side];
                if zoomed {
                    raw_vp = mask.project(raw_vp);
                    let x0 = clamp_f32_to_i32((cx - radius).max(0.0), 0, full_w);
                    let y0 = clamp_f32_to_i32((cy - radius).max(0.0), 0, full_h);
                    let x1 = clamp_f32_to_i32((cx + radius).ceil(), x0, full_w);
                    let y1 = clamp_f32_to_i32((cy + radius).ceil(), y0, full_h);
                    scissor = [x0, y0, x1 - x0, y1 - y0];
                }
            }

            // Convert world-space perspective matrix to eye-relative when `relative_z != 0.0`.
            if relative_z != 0.0 && parallel_half <= 0.0 && !raw_vp[15].is_infinite() && !(self.monitor.is_some() && zoomed) {
                raw_vp[12] = 0.0;
                raw_vp[13] = 0.0;
                raw_vp[14] = relative_z;
                raw_vp[15] = 0.0;
            }

            let is_ortho = parallel_half > 0.0;
            let use_hiz = !pass.hiz_disabled
                && !zoomed
                && !is_ortho
                && !geometry_or_instances_changed
                && pass.bufs.hiz_populated
                && pass.bufs.hiz_dims == (width, height)
                && pass.bufs.prev_view_proj == Some(raw_vp);
            let (hiz_w, hiz_h) = if use_hiz { (width, height) } else { (0, 0) };

            let tan_half_fov = if raw_vp[5].abs() > 1.0e-4 {
                1.0 / raw_vp[5].abs()
            } else {
                (60.0_f32.to_radians() * 0.5).tan()
            };

            let sc_x0 = u32::try_from(scissor[0].max(0)).unwrap_or(0);
            let sc_y0 = u32::try_from(scissor[1].max(0)).unwrap_or(0);
            let sc_x1 = sc_x0.saturating_add(u32::try_from(scissor[2].max(0)).unwrap_or(width));
            let sc_y1 = sc_y0.saturating_add(u32::try_from(scissor[3].max(0)).unwrap_or(height));

            let vf_ortho = if is_ortho {
                [view_forward[0], view_forward[1], view_forward[2], 1.0]
            } else {
                extract_view_forward_and_ortho(&raw_vp)
            };

            let max_view_dist = self.lighting.view_quality.far_limit();
            let scope_portal_a = [
                f32::from_bits(self.scope_portal[0]),
                f32::from_bits(self.scope_portal[1]),
                f32::from_bits(self.scope_portal[2]),
                f32::from_bits(self.scope_portal[3]),
            ];
            let scope_portal_b = [
                f32::from_bits(self.scope_portal[4]),
                f32::from_bits(self.scope_portal[5]),
                f32::from_bits(self.scope_portal[6]),
                f32::from_bits(self.scope_portal[7]),
            ];
            let scope_portal_c = [
                f32::from_bits(self.scope_portal[8]),
                f32::from_bits(self.scope_portal[9]),
                f32::from_bits(self.scope_portal[10]),
                f32::from_bits(self.scope_portal[11]),
            ];

            let cull_ubo = ClusterCullUniforms {
                view_proj: raw_vp,
                frustum_planes: extract_normalized_frustum_planes(raw_vp),
                cam_pos_and_near: [cam_pos[0], cam_pos[1], cam_pos[2], near_plane],
                viewport_and_lod: [
                    u32_to_f32(height.max(1)),
                    tan_half_fov,
                    pass.bufs.uploaded_lod_error_px.max(0.01),
                    pass.bufs.uploaded_sw_raster_tri_px.max(0.0),
                ],
                counts_and_hiz: [0, hiz_w, hiz_h, MAX_PAGE_REQUESTS],
                scale_and_capacities: [1.0, 1.0, u32_to_f32(max_hw_u32), u32_to_f32(max_sw_u32)],
                inst_and_residency: [instance_count, total_work, group_residency_offset, u32::from(zoomed)],
            };
            let sw_ubo = SwRasterUniforms {
                view_proj: raw_vp,
                viewport_and_count: [width, height, max_sw_u32, 0],
                scissor_rect: [sc_x0, sc_y0, sc_x1.min(width), sc_y1.min(height)],
                circle_mask,
            };
            let voxel_ubo = VoxelRasterUniforms {
                view_proj: raw_vp,
                viewport_and_count: [width, height, voxel_count, bone_count],
                projection_params: [tan_half_fov, near_plane, 1.0, 0.0],
            };
            let shade_ubo = ShadeUniforms {
                view_proj: raw_vp,
                cam_pos_and_pad: [cam_pos[0], cam_pos[1], cam_pos[2], max_view_dist],
                viewport_and_bin: [width, height, 0, bin_capacity],
                mesh_and_atlas,
                atlas_grids,
                view_forward_and_ortho: vf_ortho,
                atlas_bases,
                world_origin_and_pad: [base_origin[0], base_origin[1], base_origin[2], relative_z],
                scope_portal_a,
                scope_portal_b,
                scope_portal_c,
            };

            views.push(ViewPass {
                view_proj: raw_vp,
                scissor_i32: scissor,
                circle_mask,
                cull_ubo,
                sw_ubo,
                voxel_ubo,
                shade_ubo,
                build_hiz: !zoomed && !is_ortho,
            });
        }
        views
    }

    fn upload_compiled_frame(
        &self,
        pass: &mut NanitePass,
        frame: &NaniteFrameUpload,
    ) -> Result<StagedTextures, String> {
        let mut upload_color = None;
        let mut upload_normal = None;

        if let Some(geo) = frame.geometry.as_ref() {
            let (c, n) = self.upload_static_geometry(pass, geo)?;
            upload_color = c;
            upload_normal = n;
            pass.bufs.uploaded_geometry_hash = frame.geometry_hash;
        }

        let need_instances = frame.geometry.is_some()
            || pass.bufs.uploaded_instances_hash != frame.instances_hash
            || pass.bufs.instances.buffer.is_null()
            || pass.bufs.materials.buffer.is_null();

        if need_instances {
            let default_mat = [NaniteMaterialDesc::default()];
            let mats = if frame.materials.is_empty() {
                &default_mat[..]
            } else {
                &frame.materials[..]
            };
            let inst_bytes = grow_capacity(
                u64::try_from(size_of_val(frame.instances.as_slice())).unwrap_or(16),
                16_384,
            );
            let mat_bytes = grow_capacity(
                u64::try_from(size_of_val(mats)).unwrap_or(16),
                16_384,
            );

            let gen = &mut pass.bufs.buf_generation;
            ensure_buffer(self, &mut pass.bufs.instances, gen, inst_bytes, USAGE_STORAGE, Memory::Upload)?;
            if !frame.instances.is_empty() {
                self.write_buffer(&pass.bufs.instances, pod_slice(&frame.instances))?;
            }
            ensure_buffer(self, &mut pass.bufs.materials, gen, mat_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.materials, pod_slice(mats))?;

            pass.bufs.uploaded_instance_count = u32::try_from(frame.instances.len()).unwrap_or(0);
            pass.bufs.uploaded_material_count = u32::try_from(mats.len()).unwrap_or(1);
            pass.bufs.uploaded_instances_hash = frame.instances_hash;
        }

        let need_bones = frame.geometry.is_some()
            || pass.bufs.uploaded_bones_hash != frame.bones_hash
            || pass.bufs.bone_matrices.buffer.is_null();
        if need_bones {
            let default_bone = [identity_pose()];
            let bones = if frame.bone_matrices.is_empty() {
                &default_bone[..]
            } else {
                &frame.bone_matrices[..]
            };
            let bone_bytes = grow_capacity(
                u64::try_from(size_of_val(bones)).unwrap_or(64),
                16_384,
            );
            ensure_buffer(
                self,
                &mut pass.bufs.bone_matrices,
                &mut pass.bufs.buf_generation,
                bone_bytes,
                USAGE_STORAGE,
                Memory::Upload,
            )?;
            self.write_buffer(&pass.bufs.bone_matrices, pod_slice(bones))?;
            pass.bufs.uploaded_bone_count = u32::try_from(bones.len()).unwrap_or(1);
            pass.bufs.uploaded_bones_hash = frame.bones_hash;
        }

        let need_grass_cover = frame.geometry.is_some()
            || pass.bufs.uploaded_grass_cover_hash != frame.grass_cover_hash
            || pass.bufs.grass_cover.buffer.is_null();
        if need_grass_cover {
            let dummy_grass = [BoneDualQuat { real: [0.0; 4], dual: [0.0; 4] }];
            let nodes = if frame.grass_cover.is_empty() {
                &dummy_grass[..]
            } else {
                &frame.grass_cover[..]
            };
            let grass_bytes = grow_capacity(
                u64::try_from(size_of_val(nodes)).unwrap_or(32),
                4096,
            );
            ensure_buffer(
                self,
                &mut pass.bufs.grass_cover,
                &mut pass.bufs.buf_generation,
                grass_bytes,
                USAGE_STORAGE,
                Memory::Upload,
            )?;
            self.write_buffer(&pass.bufs.grass_cover, pod_slice(nodes))?;
            pass.bufs.uploaded_grass_cover_hash = frame.grass_cover_hash;
        }

        Ok((upload_color, upload_normal))
    }

    fn upload_static_geometry(
        &self,
        pass: &mut NanitePass,
        geo: &NaniteStaticGeometry,
    ) -> Result<StagedTextures, String> {
        if geo.candidates.is_empty() && geo.voxel_bricks.is_empty() {
            pass.bufs.uploaded_candidate_count = 0;
            pass.bufs.uploaded_voxel_count = 0;
            return Ok((None, None));
        }

        let (group_residency_offset, residency_count) = compute_residency_layout(&geo.clusters);
        let residency_bytes = u64::from(residency_count)
            .checked_mul(4)
            .ok_or_else(|| "nanite live residency size overflow".to_string())?;
        let residency = vec![1_u32; usize::try_from(residency_count).unwrap_or(1)];

        let cluster_bytes = grow_capacity(
            u64::try_from(size_of_val(geo.clusters.as_slice())).unwrap_or(16),
            16_384,
        );
        let vert_bytes = grow_capacity(
            u64::try_from(size_of_val(geo.vertices.as_slice())).unwrap_or(16),
            65_536,
        );
        let idx_bytes = grow_capacity(
            u64::try_from(size_of_val(geo.indices.as_slice())).unwrap_or(16),
            65_536,
        );
        let cand_bytes = grow_capacity(
            u64::try_from(size_of_val(geo.candidates.as_slice())).unwrap_or(16),
            16_384,
        );
        let res_alloc = grow_capacity(residency_bytes, 4096);
        let voxel_bytes = grow_capacity(
            u64::try_from(size_of_val(geo.voxel_bricks.as_slice())).unwrap_or(48),
            4096,
        );

        let gen = &mut pass.bufs.buf_generation;
        ensure_buffer(self, &mut pass.bufs.clusters, gen, cluster_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !geo.clusters.is_empty() {
            self.write_buffer(&pass.bufs.clusters, pod_slice(&geo.clusters))?;
        }
        ensure_buffer(self, &mut pass.bufs.vertices, gen, vert_bytes, USAGE_STORAGE | USAGE_VERTEX, Memory::Upload)?;
        if !geo.vertices.is_empty() {
            self.write_buffer(&pass.bufs.vertices, pod_slice(&geo.vertices))?;
        }
        ensure_buffer(self, &mut pass.bufs.indices, gen, idx_bytes, USAGE_STORAGE | USAGE_INDEX, Memory::Upload)?;
        if !geo.indices.is_empty() {
            self.write_buffer(&pass.bufs.indices, pod_slice(&geo.indices))?;
        }
        ensure_buffer(self, &mut pass.bufs.candidates, gen, cand_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !geo.candidates.is_empty() {
            self.write_buffer(&pass.bufs.candidates, pod_slice(&geo.candidates))?;
        }
        ensure_buffer(self, &mut pass.bufs.residency, gen, res_alloc, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&pass.bufs.residency, pod_slice(&residency))?;

        ensure_buffer(self, &mut pass.bufs.voxel_bricks, gen, voxel_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !geo.voxel_bricks.is_empty() {
            self.write_buffer(&pass.bufs.voxel_bricks, pod_slice(&geo.voxel_bricks))?;
        }

        let color_opt = geo
            .color_atlas_rgba
            .as_ref()
            .map(|(bytes, w, h)| (bytes.as_slice(), *w, *h));
        let staged = stage_nanite_textures(self, &mut pass.bufs, color_opt)?;

        pass.bufs.uploaded_residency_bytes = residency_bytes;
        pass.bufs.uploaded_group_offset = group_residency_offset;
        pass.bufs.uploaded_candidate_count = u32::try_from(geo.candidates.len()).unwrap_or(0);
        pass.bufs.uploaded_voxel_count = u32::try_from(geo.voxel_bricks.len()).unwrap_or(0);
        pass.bufs.uploaded_lod_error_px = geo.lod_error_px;
        pass.bufs.uploaded_sw_raster_tri_px = geo.sw_raster_tri_px;
        pass.bufs.uploaded_has_color_override = geo.color_atlas_rgba.is_some();
        Ok((staged.color, staged.normal))
    }

    fn upload_legacy_batches(
        &self,
        pass: &mut NanitePass,
        world: &World,
    ) -> Result<StagedTextures, String> {
        let need = pass.bufs.uploaded_revision != world.nanite_revision
            || pass.bufs.clusters.buffer.is_null()
            || pass.bufs.instances.buffer.is_null();
        if !need {
            return Ok((None, None));
        }
        let pack = NaniteScenePack::from_batches(&world.nanite_batches);
        if pack.is_empty() {
            pass.bufs.uploaded_revision = world.nanite_revision;
            pass.bufs.uploaded_candidate_count = 0;
            pass.bufs.uploaded_voxel_count = 0;
            return Ok((None, None));
        }
        let geo = NaniteStaticGeometry {
            clusters: pack.clusters,
            vertices: pack.vertices,
            indices: pack.indices,
            candidates: pack.candidates,
            voxel_bricks: pack.voxel_bricks,
            color_atlas_rgba: pack.color_atlas_rgba,
            lod_error_px: pack.lod_error_px,
            sw_raster_tri_px: pack.sw_raster_tri_px,
        };
        let frame = NaniteFrameUpload {
            geometry_hash: world.nanite_revision.max(1),
            instances_hash: world.nanite_revision.max(1),
            bones_hash: world.nanite_revision.max(1),
            grass_cover_hash: 0,
            instances: pack.instances,
            materials: pack.materials,
            bone_matrices: pack.bone_matrices,
            grass_cover: Vec::new(),
            geometry: Some(geo),
            has_work: true,
            tracked_candidates: 0,
            tracked_batches: 0,
            relative_z: 0.0,
            parallel_half: 0.0,
            view_forward: [0.0, 0.0, -1.0],
        };
        let res = self.upload_compiled_frame(pass, &frame)?;
        pass.bufs.uploaded_revision = world.nanite_revision;
        Ok(res)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared 2-pass classify + prefix-sum shade args + indirect shade helper"
    )]
    fn record_classify_and_shade(
        &self,
        cmd: Handle,
        pipes: &super::pipelines::PersistentPipelines,
        bufs: &PersistentBuffers,
        width: u32,
        height: u32,
        material_count: u32,
        bin_capacity: u32,
    ) {
        let classify_x = width.div_ceil(8).max(1);
        let classify_y = height.div_ceil(8).max(1);
        let classify_count_push = ClassifyPush {
            width,
            height,
            max_materials: material_count,
            bin_capacity,
            pass_mode: 0,
        };
        let classify_scatter_push = ClassifyPush {
            width,
            height,
            max_materials: material_count,
            bin_capacity,
            pass_mode: 1,
        };
        let args_push = ShadeArgsPush {
            material_count,
            bin_capacity,
        };
        // SAFETY: `cmd` is recording, `vis_buffer` is readable by compute, and `bin_counts` is zeroed.
        unsafe {
            // Stage 3a: 8x8 Tile Classify (pass 0: count per material)
            bind_compute(self, cmd, &pipes.classify);
            (self.fns.cmd_push)(cmd, pipes.classify.pipe_layout, 0x20, 0, 20, pod_bytes(&classify_count_push).as_ptr().cast());
            (self.fns.cmd_dispatch)(cmd, classify_x, classify_y, 1);
            cmd_buffer_barriers(
                self,
                cmd,
                COMPUTE_STAGE,
                COMPUTE_STAGE,
                SHADER_WRITE,
                SHADER_READ,
                &[bufs.bin_counts.buffer],
            );

            // Stage 3b: Prefix Sum Offsets + Shade Indirect Args (single workgroup)
            bind_compute(self, cmd, &pipes.shade_args);
            (self.fns.cmd_push)(cmd, pipes.shade_args.pipe_layout, 0x20, 0, 8, pod_bytes(&args_push).as_ptr().cast());
            (self.fns.cmd_dispatch)(cmd, 1, 1, 1);
            cmd_buffer_barriers(
                self,
                cmd,
                COMPUTE_STAGE,
                COMPUTE_STAGE | DRAW_INDIRECT_STAGE,
                SHADER_WRITE,
                SHADER_READ | SHADER_WRITE | INDIRECT_READ,
                &[
                    bufs.bin_offsets.buffer,
                    bufs.bin_cursors.buffer,
                    bufs.shade_indirect.buffer,
                ],
            );

            // Stage 3c: 8x8 Tile Classify (pass 1: scatter compact worklist)
            bind_compute(self, cmd, &pipes.classify);
            (self.fns.cmd_push)(cmd, pipes.classify.pipe_layout, 0x20, 0, 20, pod_bytes(&classify_scatter_push).as_ptr().cast());
            (self.fns.cmd_dispatch)(cmd, classify_x, classify_y, 1);
            cmd_buffer_barriers(
                self,
                cmd,
                COMPUTE_STAGE,
                COMPUTE_STAGE,
                SHADER_WRITE,
                SHADER_READ,
                &[bufs.bin_pixels.buffer],
            );

            // Stage 5: Indirect 1x1 PBR Shade directly into `self.lighting.gbuf.buffer`
            bind_compute_set(self, cmd, &pipes.shade, pipes.shade.desc_sets[self.flight & 1]);
            for mat_id in 0..material_count {
                let push = ShadePush { mat_id };
                (self.fns.cmd_push)(cmd, pipes.shade.pipe_layout, 0x20, 0, 4, pod_bytes(&push).as_ptr().cast());
                (self.fns.cmd_dispatch_indirect)(cmd, bufs.shade_indirect.buffer, u64::from(mat_id) * 12);
            }
        }
    }

    fn record_live_commands(&self, pass: &mut NanitePass, d: &LiveDispatch) -> Option<PendingNaniteShade> {
        let cmd = self.cmd;
        let bufs = &mut pass.bufs;
        let pipes = &pass.pipes;
        let cull_groups = d.total_work.div_ceil(64).max(1);
        let init_queue_cnt: [u32; 8] = [0, 1, 1, 0, 0, d.max_vis_clusters, 0, 0];
        let bin_counts_bytes = u64::from(d.material_count).saturating_mul(4).max(4);
        let defer_shade = d.views.len() == 1;

        // Synchronize host uploads and prior-flight Nanite scratch buffers without
        // imposing a global COMPUTE memory barrier on unrelated passes (e.g. particles).
        cmd_buffer_barriers(
            self,
            cmd,
            HOST_STAGE | COMPUTE_STAGE | FRAGMENT_STAGE | LATE_FRAG_STAGE,
            TRANSFER_STAGE | COMPUTE_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
            HOST_WRITE | SHADER_READ | SHADER_WRITE,
            TRANSFER_READ | TRANSFER_WRITE | SHADER_READ | SHADER_WRITE | INDEX_READ | VERTEX_ATTR_READ,
            &[
                bufs.cull_ubo.buffer,
                bufs.sw_ubo.buffer,
                bufs.voxel_ubo.buffer,
                bufs.shade_ubo.buffer,
                bufs.clusters.buffer,
                bufs.vertices.buffer,
                bufs.indices.buffer,
                bufs.instances.buffer,
                bufs.materials.buffer,
                bufs.voxel_bricks.buffer,
                bufs.bone_matrices.buffer,
                bufs.grass_cover.buffer,
                bufs.residency.buffer,
                bufs.candidates.buffer,
                bufs.visible_clusters.buffer,
                bufs.vis_buffer.buffer,
                bufs.bin_counts.buffer,
                bufs.bin_offsets.buffer,
                bufs.bin_cursors.buffer,
                bufs.bin_pixels.buffer,
                bufs.req_seen.buffer,
                bufs.requests.buffer,
                bufs.feedback_cnt.buffer,
                bufs.hw_indirect.buffer,
                bufs.sw_queue.buffer,
                bufs.queue_cnt.buffer,
                bufs.shade_indirect.buffer,
                bufs.tex_staging.buffer,
                d.skin_bones_buf,
                d.skin_transforms_buf,
                self.lighting.gbuf.buffer,
            ],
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
            for (view_idx, view) in d.views.iter().enumerate() {
                if view_idx > 0 {
                    cmd_buffer_barriers(
                        self,
                        cmd,
                        TRANSFER_STAGE | COMPUTE_STAGE | FRAGMENT_STAGE | LATE_FRAG_STAGE,
                        TRANSFER_STAGE,
                        TRANSFER_READ | SHADER_READ | SHADER_WRITE,
                        TRANSFER_WRITE,
                        &[
                            bufs.cull_ubo.buffer,
                            bufs.sw_ubo.buffer,
                            bufs.voxel_ubo.buffer,
                            bufs.shade_ubo.buffer,
                            bufs.vis_buffer.buffer,
                            bufs.bin_counts.buffer,
                            bufs.bin_offsets.buffer,
                            bufs.bin_cursors.buffer,
                            bufs.req_seen.buffer,
                            bufs.feedback_cnt.buffer,
                            bufs.hw_indirect.buffer,
                            bufs.queue_cnt.buffer,
                        ],
                    );
                }

                // Update per-view UBOs inline on the command buffer.
                (self.fns.cmd_update_buffer)(
                    cmd,
                    bufs.cull_ubo.buffer,
                    0,
                    u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(240),
                    pod_bytes(&view.cull_ubo).as_ptr().cast(),
                );
                (self.fns.cmd_update_buffer)(
                    cmd,
                    bufs.sw_ubo.buffer,
                    0,
                    u64::try_from(size_of::<SwRasterUniforms>()).unwrap_or(112),
                    pod_bytes(&view.sw_ubo).as_ptr().cast(),
                );
                (self.fns.cmd_update_buffer)(
                    cmd,
                    bufs.voxel_ubo.buffer,
                    0,
                    u64::try_from(size_of::<VoxelRasterUniforms>()).unwrap_or(96),
                    pod_bytes(&view.voxel_ubo).as_ptr().cast(),
                );
                (self.fns.cmd_update_buffer)(
                    cmd,
                    bufs.shade_ubo.buffer,
                    0,
                    u64::try_from(size_of::<ShadeUniforms>()).unwrap_or(224),
                    pod_bytes(&view.shade_ubo).as_ptr().cast(),
                );

                // Clear Nanite's own scratch buffers for this view pass.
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
                (self.fns.cmd_update_buffer)(
                    cmd,
                    bufs.queue_cnt.buffer,
                    0,
                    32,
                    pod_bytes(&init_queue_cnt).as_ptr().cast(),
                );
                cmd_buffer_barriers(
                    self,
                    cmd,
                    TRANSFER_STAGE | COMPUTE_STAGE,
                    COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
                    TRANSFER_WRITE | SHADER_WRITE,
                    UNIFORM_READ | SHADER_READ | SHADER_WRITE | INDIRECT_READ,
                    &[
                        bufs.cull_ubo.buffer,
                        bufs.sw_ubo.buffer,
                        bufs.voxel_ubo.buffer,
                        bufs.shade_ubo.buffer,
                        bufs.vis_buffer.buffer,
                        bufs.bin_counts.buffer,
                        bufs.req_seen.buffer,
                        bufs.feedback_cnt.buffer,
                        bufs.hw_indirect.buffer,
                        bufs.queue_cnt.buffer,
                    ],
                );

                if d.total_work > 0 {
                    // Stage 1: Cluster Cull (heterogeneous Candidates)
                    bind_compute(self, cmd, &pipes.cull);
                    (self.fns.cmd_dispatch)(cmd, cull_groups, 1, 1);
                    cmd_buffer_barriers(
                        self,
                        cmd,
                        COMPUTE_STAGE,
                        COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE | TRANSFER_STAGE,
                        SHADER_WRITE,
                        SHADER_READ | SHADER_WRITE | INDIRECT_READ | TRANSFER_READ,
                        &[
                            bufs.visible_clusters.buffer,
                            bufs.hw_indirect.buffer,
                            bufs.sw_queue.buffer,
                            bufs.queue_cnt.buffer,
                            bufs.requests.buffer,
                            bufs.feedback_cnt.buffer,
                        ],
                    );
                    if view_idx == 0 && d.readback_counts {
                        cmd_copy_buffer(self, cmd, bufs.queue_cnt.buffer, 0, bufs.counts_readback.buffer, 0, 32);
                        cmd_buffer_barriers(
                            self,
                            cmd,
                            TRANSFER_STAGE,
                            HOST_STAGE,
                            TRANSFER_WRITE,
                            HOST_READ,
                            &[bufs.counts_readback.buffer],
                        );
                    }

                    // Stage 2a: HW VisBuffer Graphics Raster (large triangles & near-plane clips)
                    record_hw_vis_pass(
                        self,
                        cmd,
                        &pipes.hw_vis,
                        bufs,
                        d.width,
                        d.height,
                        &view.view_proj,
                        view.scissor_i32,
                        view.circle_mask,
                        d.max_hw_draws,
                        self.flight & 1,
                    );
                    cmd_buffer_barriers(
                        self,
                        cmd,
                        FRAGMENT_STAGE,
                        COMPUTE_STAGE,
                        SHADER_WRITE,
                        SHADER_READ | SHADER_WRITE,
                        &[bufs.vis_buffer.buffer],
                    );

                    // Stage 2b: SW Compute Raster (micro-triangles via indirect dispatch)
                    bind_compute_set(self, cmd, &pipes.sw_raster, pipes.sw_raster.desc_sets[self.flight & 1]);
                    (self.fns.cmd_dispatch_indirect)(cmd, bufs.queue_cnt.buffer, 0);
                }

                // Stage 2c: Voxel Compute Raster (distant porous foliage bricks)
                if d.voxel_count > 0 {
                    if d.total_work > 0 {
                        cmd_buffer_barriers(
                            self,
                            cmd,
                            COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
                            COMPUTE_STAGE,
                            SHADER_READ | SHADER_WRITE | INDIRECT_READ,
                            SHADER_READ | SHADER_WRITE,
                            &[
                                bufs.visible_clusters.buffer,
                                bufs.queue_cnt.buffer,
                                bufs.vis_buffer.buffer,
                            ],
                        );
                    }
                    bind_compute(self, cmd, &pipes.voxel_raster);
                    (self.fns.cmd_dispatch)(cmd, d.voxel_count, 1, 1);
                }

                cmd_buffer_barriers(
                    self,
                    cmd,
                    COMPUTE_STAGE | FRAGMENT_STAGE,
                    COMPUTE_STAGE | FRAGMENT_STAGE,
                    SHADER_WRITE,
                    SHADER_READ,
                    &[bufs.vis_buffer.buffer, bufs.visible_clusters.buffer],
                );

                // Stage 2d: Depth Resolve (`vis_buffer` -> `self.depth` with COMPARE_OP_GREATER)
                record_depth_resolve_pass(self, cmd, &pipes.depth_resolve, d.depth_fb, d.width, d.height);

                // Stage 2e: Build Multi-Mip Reversed-Z Hi-Z Pyramid for next frame's occlusion culling
                if view.build_hiz {
                    record_hiz_build(self, cmd, pipes, bufs, d.width, d.height);
                }

                if !defer_shade {
                    self.record_classify_and_shade(
                        cmd,
                        pipes,
                        bufs,
                        d.width,
                        d.height,
                        d.material_count,
                        d.bin_capacity,
                    );
                }
            }
            if defer_shade {
                return Some(PendingNaniteShade {
                    width: d.width,
                    height: d.height,
                    material_count: d.material_count,
                    bin_capacity: d.bin_capacity,
                });
            }
            // Publish Nanite G-buffer writes to Lighting v3 compute passes and any subsequent raster.
            cmd_buffer_barriers(
                self,
                cmd,
                COMPUTE_STAGE,
                COMPUTE_STAGE | FRAGMENT_STAGE,
                SHADER_WRITE,
                SHADER_READ | SHADER_WRITE,
                &[self.lighting.gbuf.buffer],
            );
        }
        None
    }
}

fn compute_shared_desc_key(bufs: &PersistentBuffers) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    bufs.buf_generation.hash(&mut h);
    for buf in [
        &bufs.cull_ubo,
        &bufs.voxel_ubo,
        &bufs.clusters,
        &bufs.instances,
        &bufs.voxel_bricks,
        &bufs.bone_matrices,
        &bufs.residency,
        &bufs.req_seen,
        &bufs.requests,
        &bufs.feedback_cnt,
        &bufs.hw_indirect,
        &bufs.sw_queue,
        &bufs.queue_cnt,
        &bufs.candidates,
        &bufs.visible_clusters,
        &bufs.vis_buffer,
        &bufs.bin_counts,
        &bufs.bin_offsets,
        &bufs.bin_cursors,
        &bufs.bin_pixels,
        &bufs.shade_indirect,
    ] {
        buf.buffer.addr().hash(&mut h);
        buf.size.hash(&mut h);
    }
    bufs.hiz_image.view.addr().hash(&mut h);
    bufs.sampler.addr().hash(&mut h);
    h.finish().max(1)
}

fn compute_flight_desc_key(
    bufs: &PersistentBuffers,
    gbuf: Handle,
    atlas: &AtlasBinding,
    skin_bones: Handle,
    skin_transforms: Handle,
) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    bufs.buf_generation.hash(&mut h);
    gbuf.addr().hash(&mut h);
    skin_bones.addr().hash(&mut h);
    skin_transforms.addr().hash(&mut h);
    for buf in [
        &bufs.sw_ubo,
        &bufs.shade_ubo,
        &bufs.clusters,
        &bufs.vertices,
        &bufs.indices,
        &bufs.instances,
        &bufs.materials,
        &bufs.bone_matrices,
        &bufs.grass_cover,
        &bufs.sw_queue,
        &bufs.visible_clusters,
        &bufs.vis_buffer,
        &bufs.bin_counts,
        &bufs.bin_offsets,
        &bufs.bin_pixels,
    ] {
        buf.buffer.addr().hash(&mut h);
        buf.size.hash(&mut h);
    }
    for handle in [atlas.color_view, atlas.normal_view, atlas.sampler] {
        handle.addr().hash(&mut h);
    }
    atlas.color_layout.hash(&mut h);
    atlas.normal_layout.hash(&mut h);
    h.finish().max(1)
}

fn adjust_monitor_projection(
    mut vp: [f32; 16],
    base_origin: [f32; 3],
    monitor_eye: [f32; 3],
) -> [f32; 16] {
    let dx = base_origin[0] - monitor_eye[0];
    let dy = base_origin[1] - monitor_eye[1];
    let dz = base_origin[2] - monitor_eye[2];
    let near_z = vp[14];
    vp[12] = vp[0] * dx + vp[4] * dy + vp[8] * dz;
    vp[13] = vp[1] * dx + vp[5] * dy + vp[9] * dz;
    vp[14] = vp[2] * dx + vp[6] * dy + vp[10] * dz + near_z;
    vp[15] = vp[3] * dx + vp[7] * dy + vp[11] * dz;
    vp
}

fn clamp_f32_to_i32(value: f32, lo: i32, hi: i32) -> i32 {
    if !value.is_finite() {
        return lo;
    }
    let clamped = genos_math::floor_i32(f64::from(value));
    clamped.clamp(lo, hi)
}
