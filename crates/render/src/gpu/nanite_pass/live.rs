//! Live-frame Nanite multi-batch dual HW+SW+Voxel visibility-buffer pass recording directly
//! into Lighting v3 `self.lighting.gbuf.buffer`, `self.depth`, and multi-mip Reversed-Z Hi-Z.
//!
//! Static geometry (`clusters`, `vertices`, `indices`, `residency`) lives in persistent
//! append-only `Memory::Device` pools (uploaded incrementally on first sight via per-flight
//! staging copies). Per-frame dynamic buffers (`instances`, `materials`, `candidates`,
//! `voxel_bricks`, `bone_matrices`, `grass_cover`, `dyn_spheres`) are double-buffered per
//! flight `[2]` so steady-state frames and camera turns execute with zero cross-flight stalls.

use std::ffi::c_void;
use std::mem::{size_of, size_of_val};

use super::super::{pod_bytes, pod_slice, tick_delta, Gpu, Handle, Memory};
use super::buffers::{
    ensure_buffer, ensure_device_pool_buffer, extract_normalized_frustum_planes,
    extract_view_forward_and_ortho, grow_capacity, release_oversized_staging, software_queue_bytes,
    shrink_device_pool_if_oversized, stage_nanite_textures, u32_to_f32, u64_to_f64, ClassifyPush,
    ClusterCullUniforms, CullPush, LiveProfileMeta, PersistentBuffers, ShadeArgsPush, ShadePush,
    ShadeUniforms, SwRasterUniforms, VoxelRasterUniforms, DRAW_INDIRECT_BYTES, MAX_PAGE_REQUESTS,
    MAX_RETAINED_STAGE_BYTES, STAGE_IDLE_RELEASE_FRAMES, USAGE_INDEX, USAGE_INDIRECT,
    USAGE_STORAGE, USAGE_TRANSFER_DST, USAGE_TRANSFER_SRC, USAGE_UNIFORM, USAGE_VERTEX,
};
use super::execute::{bind_compute, bind_compute_set, raster_software};
use super::graphics::{
    ensure_depth_resolve_framebuffer, ensure_hiz_pyramid, ensure_hw_vis_framebuffer,
    record_depth_resolve_pass, record_hiz_build, record_hw_vis_pass,
};
use super::pipelines::{
    ensure_full_pipelines, update_flight_skin_descriptors, update_shared_descriptors, AtlasBinding,
};
use super::streaming::{
    collect_feedback_requests, ensure_feedback_readback_buffers, record_feedback_readback,
    record_pool_copies, stage_pool_delta, stage_residency_words, PoolCopyPlan,
};
use super::vk_ops::{
    cmd_buffer_barriers, cmd_copy_buffer, cmd_copy_buffer_to_image, cmd_image_layout,
    cmd_image_layout_range, read_u32s, BOTTOM_OF_PIPE_STAGE, COMPUTE_STAGE, DRAW_INDIRECT_STAGE,
    FRAGMENT_STAGE, HOST_READ, HOST_STAGE, HOST_WRITE, INDEX_READ, INDIRECT_READ, LATE_FRAG_STAGE,
    SHADER_READ, SHADER_WRITE, TOP_OF_PIPE_STAGE, TRANSFER_READ, TRANSFER_STAGE, TRANSFER_WRITE,
    UNIFORM_READ, VERTEX_ATTR_READ, VERTEX_INPUT_STAGE, VERTEX_SHADER_STAGE,
};
use super::NanitePass;
use crate::nanite_vis::{GpuClusterRecord, GpuPageRequest, NaniteMaterialDesc};
use crate::nanite_world::NaniteFrameUpload;
use crate::world::{identity_pose, BoneDualQuat, World};
use crate::NaniteClusterVertex;

const MIN_POOL_CLUSTERS_BYTES: u64 = 1 << 20;
const MIN_POOL_VERTICES_BYTES: u64 = 4 << 20;
const MIN_POOL_INDICES_BYTES: u64 = 1 << 20;
const MIN_POOL_RESIDENCY_BYTES: u64 = 16 << 10;
const LIVE_QUERY_STRIDE: u32 = 16;
const LIVE_QUERY_READ_COUNT: u32 = 15;

struct ViewPass {
    view_proj: [f32; 16],
    scissor_i32: [i32; 4],
    circle_mask: [f32; 4],
    cull_ubo: ClusterCullUniforms,
    sw_ubo: SwRasterUniforms,
    voxel_ubo: VoxelRasterUniforms,
    shade_ubo: ShadeUniforms,
    build_hiz: bool,
    two_pass_hiz: bool,
}

struct LiveDispatch {
    slot: usize,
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
    stream_active: bool,
    profile_live: bool,
    interleave_legacy: bool,
    draw_overlay: bool,
    matrix: [f32; 16],
    upload_color: Option<(u64, u32, u32)>,
    upload_normal: Option<u64>,
    pool_copies: PoolCopyPlan,
    views: Vec<ViewPass>,
}

type CompiledUploadPlan = (PoolCopyPlan, Option<(u64, u32, u32)>, Option<u64>);

impl Gpu {
    /// Force a full Nanite pool reset and Hi-Z clear on the next frame (e.g. world switch).
    pub(in crate::gpu) fn invalidate_nanite_cache(&mut self) {
        self.nanite_pass.bufs.pool_epoch = 0;
        self.nanite_pass.bufs.pool_cluster_bytes = 0;
        self.nanite_pass.bufs.pool_vertex_bytes = 0;
        self.nanite_pass.bufs.pool_index_bytes = 0;
        self.nanite_pass.bufs.pool_residency_filled_bytes = 0;
        self.invalidate_nanite_view();
    }

    pub(in crate::gpu) fn invalidate_nanite_atlas(&mut self) {
        self.nanite_pass.bufs.live_desc_key = [0; 2];
    }

    pub(in crate::gpu) fn invalidate_nanite_view(&mut self) {
        self.nanite_pass.bufs.uploaded_instances_hash = 0;
        self.nanite_pass.bufs.uploaded_revision = 0;
        self.nanite_pass.bufs.shared_desc_key = 0;
        self.invalidate_nanite_atlas();
        self.nanite_pass.bufs.hiz_populated = false;
        self.nanite_pass.bufs.prev_view_proj = None;
        self.nanite_pass.bufs.live_feedback_pending = [false; 2];
        self.nanite_feedback.clear();
    }

    /// Collect completed post-fence `GpuPageRequest` feedback for `slot` with zero GPU stalls.
    pub(in crate::gpu) fn collect_nanite_feedback(&mut self, slot: usize) -> Vec<GpuPageRequest> {
        let mut pass = std::mem::take(&mut self.nanite_pass);
        let reqs = collect_feedback_requests(self, &mut pass.bufs, slot);
        self.nanite_pass = pass;
        reqs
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

    /// Collect live Nanite sub-pass GPU timestamps and cluster counters for `slot`
    /// after its flight fence has completed (active for a performance profile or printed GPU times).
    pub(in crate::gpu) fn collect_nanite_live_times(&mut self, slot: usize) -> Option<String> {
        let flight = slot & 1;
        if !self.nanite_pass.bufs.live_profile_pending[flight] {
            return None;
        }
        self.nanite_pass.bufs.live_profile_pending[flight] = false;
        let pool = self.nanite_pass.pipes.live_query_pool;
        if pool.is_null() || self.timestamp_period <= 0.0 {
            return None;
        }
        let qbase = u32::try_from(flight).unwrap_or(0).saturating_mul(LIVE_QUERY_STRIDE);
        let mut raw = [0_u64; 15];
        // SAFETY: `flight`'s fence was waited; `raw` holds 15 `u64` timestamps within `pool`.
        let status = unsafe {
            (self.fns.get_query_results)(
                self.device,
                pool,
                qbase,
                LIVE_QUERY_READ_COUNT,
                size_of_val(&raw),
                raw.as_mut_ptr().cast::<c_void>(),
                8,
                0x1,
            )
        };
        if status != 0 {
            return None;
        }
        let period = f64::from(self.timestamp_period);
        let to_ms = |a: u64, b: u64| -> f64 {
            let ms = u64_to_f64(tick_delta(a, b, self.timestamp_bits)) * period / 1_000_000.0;
            if ms.is_finite() && ms >= 0.0 { ms } else { 0.0 }
        };
        let counts = read_u32s(self, &self.nanite_pass.bufs.live_counts_readback[flight], 0, 8)
            .unwrap_or_else(|_| vec![0; 8]);
        let post = read_u32s(self, &self.nanite_pass.bufs.live_post_readback[flight], 0, 8)
            .unwrap_or_else(|_| vec![0; 8]);
        let meta = self.nanite_pass.bufs.live_profile_meta[flight];
        let frame = meta.frame;
        let legacy_ms = to_ms(raw[10], raw[11]);
        let cls_start = if self.monitor.is_none() { raw[11] } else { raw[7] };
        let nan_setup = to_ms(raw[0], raw[1]);
        let nan_cull = to_ms(raw[1], raw[2]);
        let nan_hw = to_ms(raw[2], raw[3]);
        let nan_sw = to_ms(raw[3], raw[4]);
        let nan_hiz1 = to_ms(raw[4], raw[14]);
        let nan_p2_cull = to_ms(raw[14], raw[12]);
        let nan_p2_rast = to_ms(raw[12], raw[13]);
        let nan_vox = to_ms(raw[13], raw[5]);
        let nan_dep = to_ms(raw[5], raw[6]);
        let nan_hiz = to_ms(raw[6], raw[7]);
        let nan_cls = to_ms(cls_start, raw[8]);
        let nan_shd = to_ms(raw[8], raw[9]);
        let nan_tot = nan_setup
            + nan_cull
            + nan_hw
            + nan_sw
            + nan_hiz1
            + nan_p2_cull
            + nan_p2_rast
            + nan_vox
            + nan_dep
            + nan_hiz
            + nan_cls
            + nan_shd;
        let total_hw = post[4].saturating_add(counts[3]);
        let pass_sw = counts[0] + counts[7];
        let total_sw = post[5].saturating_add(pass_sw);
        let bufs = &self.nanite_pass.bufs;
        let pool_used_mb = u64_to_f64(
            bufs.pool_cluster_bytes
                .saturating_add(bufs.pool_vertex_bytes)
                .saturating_add(bufs.pool_index_bytes),
        ) / (1024.0 * 1024.0);
        let pool_cap_mb = u64_to_f64(
            bufs.clusters
                .size
                .saturating_add(bufs.vertices.size)
                .saturating_add(bufs.indices.size),
        ) / (1024.0 * 1024.0);
        let free_mb = u64_to_f64(meta.pool_free_bytes) / (1024.0 * 1024.0);
        let strm_mb = u64_to_f64(meta.stream_bytes) / (1024.0 * 1024.0);
        Some(format!(
            "NANITE_MS total={:.3} legacy={:.3} setup={:.3} cull={:.3} hw={:.3} sw={:.3} hiz1={:.3} p2_cull={:.3} p2_rast={:.3} vox={:.3} depth={:.3} hiz={:.3} cls={:.3} shade={:.3} | cand={} cand_bytes={} vis={} hw_cnt={} sw_cnt={} post={} p2_hw={} p2_sw={} vox_cnt={} inst={} mats={} pool_cl={} pool_mb={:.1}/{:.1} free_mb={:.1} evict={} bg={} reqs={} strm_mb={:.1} hiz_on={} | leg_d={} strand={} cut={} occ={} det={} fin={} oth={} plant_cand={} branches={} folded={} plant_full={} plant_mid={} plant_far={} proxy_parts={} proxy_cand={} frame={frame}",
            nan_tot,
            legacy_ms,
            nan_setup,
            nan_cull,
            nan_hw,
            nan_sw,
            nan_hiz1,
            nan_p2_cull,
            nan_p2_rast,
            nan_vox,
            nan_dep,
            nan_hiz,
            nan_cls,
            nan_shd,
            meta.candidates,
            meta.candidate_bytes,
            counts[4],
            total_hw,
            total_sw,
            post[6],
            if meta.hiz_mode == 2 { counts[3] } else { 0 },
            if meta.hiz_mode == 2 { pass_sw } else { 0 },
            meta.voxels,
            meta.instances,
            meta.materials,
            meta.pool_clusters,
            pool_used_mb,
            pool_cap_mb,
            free_mb,
            meta.pool_evictions,
            meta.bg_ready,
            meta.page_reqs,
            strm_mb,
            meta.hiz_mode,
            meta.legacy_draws,
            meta.legacy_strand_tris,
            meta.legacy_cutoff_tris,
            meta.legacy_occ_tris,
            meta.legacy_detail_tris,
            meta.legacy_finish_tris,
            meta.legacy_other_tris,
            meta.plant_work.candidates,
            meta.plant_work.branches,
            meta.plant_work.folded,
            meta.plant_work.trees[0],
            meta.plant_work.trees[1],
            meta.plant_work.trees[2],
            meta.proxy_work[0],
            meta.proxy_work[1],
        ))
    }

    /// Record legacy-specialty draw counts for the active frame when collecting GPU times.
    pub(in crate::gpu) fn set_nanite_legacy_breakdown(
        &mut self,
        legacy_draws: u32,
        strand_tris: u64,
        cutoff_tris: u64,
        occ_tris: u64,
        detail_tris: u64,
        finish_tris: u64,
        other_tris: u64,
    ) {
        self.nanite_pass.bufs.next_legacy_meta = LiveProfileMeta {
            legacy_draws,
            legacy_strand_tris: strand_tris,
            legacy_cutoff_tris: cutoff_tris,
            legacy_occ_tris: occ_tris,
            legacy_detail_tris: detail_tris,
            legacy_finish_tris: finish_tris,
            legacy_other_tris: other_tris,
            ..LiveProfileMeta::default()
        };
    }

    pub(in crate::gpu) fn measure_nanite(&self) -> bool {
        self.profile.is_some() || self.gpu_times.as_ref().is_some_and(|t| t.print)
    }

    /// Stamp start (`end = false`) or end (`end = true`) of `raster_scene_after_nanite` in the live Nanite query pool.
    pub(in crate::gpu) fn stamp_nanite_legacy_raster(&mut self, end: bool) -> Result<(), String> {
        if !self.measure_nanite() || self.timestamp_period <= 0.0 {
            return Ok(());
        }
        if self.nanite_pass.pipes.live_query_pool.is_null() {
            self.nanite_pass.pipes.live_query_pool =
                self.make_query_pool_n(LIVE_QUERY_STRIDE.saturating_mul(2))?;
        }
        let pool = self.nanite_pass.pipes.live_query_pool;
        let slot = self.flight & 1;
        let qbase = u32::try_from(slot).unwrap_or(0).saturating_mul(LIVE_QUERY_STRIDE);
        // SAFETY: `self.cmd` is recording and `pool` has `2 * LIVE_QUERY_STRIDE` queries.
        unsafe {
            if !end {
                (self.fns.cmd_reset_query)(self.cmd, pool, qbase, LIVE_QUERY_STRIDE);
                (self.fns.cmd_write_timestamp)(self.cmd, TOP_OF_PIPE_STAGE, pool, qbase + 10);
            } else {
                (self.fns.cmd_write_timestamp)(self.cmd, BOTTOM_OF_PIPE_STAGE, pool, qbase + 11);
            }
        }
        Ok(())
    }

    /// True when the current frame has compiled Nanite geometry to render.
    pub(in crate::gpu) fn has_nanite_work(&self, _world: &World) -> bool {
        self.nanite_caps.atomic_int64_buffer
            && self.lighting_active()
            && !self.wire_on
            && self.nanite_frame.as_ref().is_some_and(|f| f.has_work)
    }

    /// True only when shared GPU resources (shared across both flights) must be created,
    /// resized, reset, or rebound. Steady-state per-flight `[slot]` updates never stall.
    fn nanite_needs_host_sync(
        &self,
        frame: &NaniteFrameUpload,
        width: u32,
        height: u32,
    ) -> bool {
        let bufs = &self.nanite_pass.bufs;
        let pipes = &self.nanite_pass.pipes;
        let profile_live = self.measure_nanite()
            && self.timestamp_period > 0.0;
        if pipes.cull.pipeline.is_null()
            || pipes.post_args.pipeline.is_null()
            || pipes.hw_vis.pipeline.is_null()
            || pipes.depth_resolve.pipeline.is_null()
            || (profile_live && pipes.live_query_pool.is_null())
            || bufs.shared_desc_key == 0
            || bufs.dummy_skin.buffer.is_null()
            || bufs.clusters.buffer.is_null()
            || bufs.vertices.buffer.is_null()
            || bufs.indices.buffer.is_null()
            || bufs.residency.buffer.is_null()
            || !bufs.color_ready
            || !bufs.normal_ready
            || frame.color_atlas_override.is_some()
            || bufs.pool_epoch != frame.pool_epoch
            || (self.copy_picture && bufs.counts_readback.size < 32)
            || bufs.hiz_dims != (width.max(1), height.max(1))
            || pipes.hw_vis.fb_dims != (width.max(1), height.max(1))
        {
            return true;
        }
        let pixel_count = u64::from(width).saturating_mul(u64::from(height));
        let vis_bytes = pixel_count.saturating_mul(8);
        let bin_pixels_bytes = pixel_count.saturating_mul(4).max(16);
        if bufs.vis_buffer.size < vis_bytes || bufs.bin_pixels.size < bin_pixels_bytes {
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
        if let Some(delta) = frame.pool_delta.as_ref() {
            let need_clusters = pool_end_bytes(delta.cluster_high_water, size_of::<GpuClusterRecord>());
            let need_vertices = pool_end_bytes(delta.vertex_high_water, size_of::<NaniteClusterVertex>());
            let need_indices = pool_end_bytes(delta.index_high_water, size_of::<u32>());
            if bufs.clusters.size < need_clusters
                || bufs.vertices.size < need_vertices
                || bufs.indices.size < need_indices
            {
                return true;
            }
        }
        let residency_count = frame
            .residency_words
            .as_ref()
            .map_or_else(
                || frame.total_pages.max(1).saturating_add(frame.total_groups).max(1),
                |w| u32::try_from(w.len()).unwrap_or(u32::MAX).max(1),
            );
        let residency_bytes = u64::from(residency_count).saturating_mul(4).max(16);
        if bufs.residency.size < residency_bytes || bufs.req_seen.size < residency_bytes {
            return true;
        }
        let expanded = frame.expanded_candidates();
        let voxel_count = u32::try_from(frame.voxel_bricks.len()).unwrap_or(u32::MAX);
        let work_u64 = u64::from(expanded.max(1));
        let vis_work_u64 = u64::from(expanded)
            .saturating_add(u64::from(voxel_count))
            .max(1);
        let max_hw_cap = (u64::from(self.max_storage_range) / DRAW_INDIRECT_BYTES)
            .min(work_u64)
            .max(1);
        let max_sw_cap = (u64::from(self.max_storage_range) / 4).min(work_u64).max(1);
        let max_vis_cap = (u64::from(self.max_storage_range) / 8)
            .min(vis_work_u64)
            .clamp(1, 0x00FF_FFFF);
        let material_count = u32::try_from(frame.materials.len()).unwrap_or(1).max(1);
        let bin_counts_bytes = u64::from(material_count).saturating_mul(4).max(16);
        let bin_offsets_bytes = u64::from(material_count.saturating_add(1))
            .saturating_mul(4)
            .max(16);
        if bufs.hw_indirect.size < max_hw_cap * DRAW_INDIRECT_BYTES
            || bufs.sw_queue.size < software_queue_bytes(max_sw_cap, self.max_storage_range)
            || bufs.visible_clusters.size < max_vis_cap * 8
            || bufs.post_candidates.size < max_vis_cap * 8
            || bufs.post_dispatch.size < 32
            || bufs.bin_counts.size < bin_counts_bytes
            || bufs.bin_offsets.size < bin_offsets_bytes
            || bufs.bin_cursors.size < bin_counts_bytes
            || bufs.shade_indirect.size < 16
        {
            return true;
        }
        bufs.shared_desc_key != compute_shared_desc_key(bufs)
    }

    pub(in crate::gpu) fn record_nanite_vis_and_depth(
        &mut self,
        _world: &World,
        width: u32,
        height: u32,
        view_proj: &[f32; 16],
        eye: [f32; 3],
        interleave_legacy: bool,
        draw_overlay: bool,
    ) -> Result<(), String> {
        let Some(mut frame) = self.nanite_frame.take() else {
            if interleave_legacy {
                self.raster_scene_after_nanite(self.framebuffer, width, height, view_proj, draw_overlay);
            }
            return Ok(());
        };
        if !frame.has_work
            || !self.nanite_caps.atomic_int64_buffer
            || !self.lighting_active()
            || self.wire_on
            || self.lighting.gbuf.buffer.is_null()
            || !crate::gate::guard(crate::gate::NANITE_VIS_GBUFFER)
            || width == 0
            || height == 0
        {
            if frame.pool_delta.is_some() {
                self.nanite_frame = Some(frame);
            } else {
                frame.clear_preserving_capacity();
                self.nanite_frame_recycle = Some(frame);
            }
            if interleave_legacy {
                self.raster_scene_after_nanite(self.framebuffer, width, height, view_proj, draw_overlay);
            }
            return Ok(());
        }

        // Wait on the other flight ONLY when shared buffers, pool capacities, or shared
        // descriptors must mutate. Steady-state frames and camera turns overlap freely.
        let other = 1 - self.flight;
        if self.flight_live[other] && self.nanite_needs_host_sync(&frame, width, height) {
            self.wait_flight(other)?;
            self.flight_live[other] = false;
        }

        let profile_live = self.measure_nanite()
            && self.timestamp_period > 0.0;
        let mut pass = std::mem::take(&mut self.nanite_pass);
        if profile_live && pass.pipes.live_query_pool.is_null() {
            pass.pipes.live_query_pool = self.make_query_pool_n(LIVE_QUERY_STRIDE.saturating_mul(2))?;
        }
        let result = self.record_nanite_scene_live(
            &mut pass,
            &frame,
            width,
            height,
            *view_proj,
            eye,
            interleave_legacy,
            draw_overlay,
        );
        self.nanite_pass = pass;
        frame.clear_preserving_capacity();
        self.nanite_frame_recycle = Some(frame);
        result
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "live Nanite pass requires compiled frame payload, viewport, matrix, eye, and legacy interleave flags"
    )]
    fn record_nanite_scene_live(
        &self,
        pass: &mut NanitePass,
        frame: &NaniteFrameUpload,
        width: u32,
        height: u32,
        view_proj: [f32; 16],
        eye: [f32; 3],
        interleave_legacy: bool,
        draw_overlay: bool,
    ) -> Result<(), String> {
        let slot = self.flight & 1;
        let other = 1 - slot;

        // Current flight's fence was already awaited in `draw_frame`; safe to free its retired pool buffers.
        for mut old in pass.bufs.retired_pool[slot].drain(..) {
            self.destroy_buffer(&mut old);
        }
        // When the opposite flight is idle (e.g. just awaited by `nanite_needs_host_sync`), drain its
        // retired pools and oversized staging buffers BEFORE allocating any new device pool buffers.
        if !self.flight_live[other] {
            for mut old in pass.bufs.retired_pool[other].drain(..) {
                self.destroy_buffer(&mut old);
            }
            if pass.bufs.stage_idle_frames[other] >= STAGE_IDLE_RELEASE_FRAMES {
                release_oversized_staging(self, &mut pass.bufs, other);
            }
            if !pass.bufs.tex_staging.buffer.is_null()
                && pass.bufs.tex_staging.size > MAX_RETAINED_STAGE_BYTES
                && frame.color_atlas_override.is_none()
                && pass.bufs.color_ready
                && pass.bufs.normal_ready
            {
                self.destroy_buffer(&mut pass.bufs.tex_staging);
            }
        }
        let needs_oversized_stage = frame.pool_delta.as_ref().is_some_and(|d| {
            u64::try_from(d.vertices.len()).unwrap_or(u64::MAX).saturating_mul(48)
                > MAX_RETAINED_STAGE_BYTES
                || u64::try_from(d.indices.len()).unwrap_or(u64::MAX).saturating_mul(4)
                    > MAX_RETAINED_STAGE_BYTES
                || u64::try_from(d.clusters.len()).unwrap_or(u64::MAX).saturating_mul(112)
                    > MAX_RETAINED_STAGE_BYTES
        });
        if !needs_oversized_stage {
            pass.bufs.stage_idle_frames[slot] = pass.bufs.stage_idle_frames[slot].saturating_add(1);
            if pass.bufs.stage_idle_frames[slot] >= STAGE_IDLE_RELEASE_FRAMES {
                release_oversized_staging(self, &mut pass.bufs, slot);
            }
        } else {
            pass.bufs.stage_idle_frames[slot] = 0;
        }

        let pool_epoch_changed = pass.bufs.pool_epoch != frame.pool_epoch;
        let geometry_or_instances_changed = pool_epoch_changed
            || frame.pool_delta.is_some()
            || frame.residency_words.is_some()
            || frame.instances_hash == 0
            || pass.bufs.uploaded_lod_error_px.to_bits() != frame.lod_error_px.to_bits()
            || pass.bufs.uploaded_sw_raster_tri_px.to_bits() != frame.sw_raster_tri_px.to_bits()
            || pass.bufs.uploaded_instances_hash != frame.instances_hash;

        let (pool_copies, upload_color, upload_normal) =
            self.upload_compiled_frame(pass, frame, slot)?;

        let total_work = pass.bufs.uploaded_candidate_count;
        let expanded = frame.expanded_candidates();
        let voxel_count = pass.bufs.uploaded_voxel_count;
        if total_work == 0 && voxel_count == 0 {
            if interleave_legacy {
                self.raster_scene_after_nanite(self.framebuffer, width, height, &view_proj, draw_overlay);
            }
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
        let bin_offsets_bytes = u64::from(material_count.saturating_add(1))
            .saturating_mul(4)
            .max(16);
        let bin_pixels_bytes = pixel_count.saturating_mul(4).max(16);

        let work_u64 = u64::from(expanded.max(1));
        let vis_work_u64 = u64::from(expanded)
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
        ensure_full_pipelines(self, &mut pass.pipes)?;

        let use_live_atlas = !pass.bufs.uploaded_has_color_override
            && !self.sampled_color.view.is_null()
            && !self.atlas_sampler.is_null();
        let (mut atlas_binding, mesh_and_atlas, atlas_grids, atlas_bases) =
            self.resolve_atlas_binding(pass, use_live_atlas);
        let filtered = use_live_atlas && !self.sampled_normal.view.is_null()
            && self.filter_live_atlas(&mut pass.bufs);
        if filtered {
            atlas_binding.sampler = pass.bufs.filtered_sampler;
        }

        let base_origin = if frame.relative_z != 0.0 { eye } else { [0.0; 3] };
        let views = self.build_view_passes(
            pass,
            width,
            height,
            view_proj,
            eye,
            frame.relative_z,
            frame.parallel_half,
            frame.view_forward,
            instance_count,
            total_work,
            frame.candidates.shift,
            expanded,
            group_residency_offset,
            max_hw_u32,
            max_sw_u32,
            voxel_count,
            bone_count,
            bin_capacity,
            filtered,
            mesh_and_atlas,
            atlas_grids,
            atlas_bases,
            pool_epoch_changed,
            geometry_or_instances_changed,
            frame.hiz_enabled,
        );

        let cull_ubo_bytes = u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(368);
        let gen = &mut pass.bufs.buf_generation;
        ensure_buffer(self, &mut pass.bufs.cull_ubo, gen, cull_ubo_bytes, USAGE_UNIFORM | USAGE_TRANSFER_DST, Memory::Upload)?;
        ensure_buffer(self, &mut pass.bufs.sw_ubo, gen, 112, USAGE_UNIFORM | USAGE_TRANSFER_DST, Memory::Upload)?;
        ensure_buffer(self, &mut pass.bufs.voxel_ubo, gen, 96, USAGE_UNIFORM | USAGE_TRANSFER_DST, Memory::Upload)?;
        super::buffers::ensure_shade_buffer(self, &mut pass.bufs.shade_ubo, gen)?;

        let req_bytes = u64::from(MAX_PAGE_REQUESTS)
            * u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16);
        let hw_alloc = grow_capacity(max_hw_cap * DRAW_INDIRECT_BYTES, 65_536 * DRAW_INDIRECT_BYTES);
        let sw_bytes = software_queue_bytes(max_sw_cap, self.max_storage_range);
        let sw_alloc = grow_capacity(sw_bytes, 65_536 * 4).min(u64::from(self.max_storage_range));
        let vis_cluster_alloc = grow_capacity(max_vis_cap * 8, 65_536 * 8);
        let bin_meta_alloc = grow_capacity(bin_counts_bytes, 256 * 4);
        let bin_off_alloc = grow_capacity(bin_offsets_bytes, 256 * 4);
        let req_seen_alloc = grow_capacity(residency_bytes, 4096);
        ensure_buffer(self, &mut pass.bufs.req_seen, gen, req_seen_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.requests, gen, req_bytes, USAGE_STORAGE | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.feedback_cnt, gen, 16, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.hw_indirect, gen, hw_alloc, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.sw_queue, gen, sw_alloc, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.queue_cnt, gen, super::QUEUE_BYTES, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.visible_clusters, gen, vis_cluster_alloc, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.post_candidates, gen, vis_cluster_alloc, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.post_dispatch, gen, 32, USAGE_STORAGE | USAGE_INDIRECT | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.vis_buffer, gen, vis_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_counts, gen, bin_meta_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST | USAGE_TRANSFER_SRC, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_offsets, gen, bin_off_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_cursors, gen, bin_meta_alloc, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.bin_pixels, gen, bin_pixels_bytes, USAGE_STORAGE, Memory::Device)?;
        ensure_buffer(self, &mut pass.bufs.shade_indirect, gen, 16, USAGE_STORAGE | USAGE_INDIRECT, Memory::Device)?;
        if pass.bufs.dummy_skin.buffer.is_null() {
            ensure_buffer(self, &mut pass.bufs.dummy_skin, gen, 32, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&pass.bufs.dummy_skin, pod_slice(&[BoneDualQuat::IDENTITY]))?;
        }
        let readback_counts = self.copy_picture && total_work > 0;
        let stream_active = frame.stream_active && total_work > 0;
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
        let profile_live = self.measure_nanite()
            && !pass.pipes.live_query_pool.is_null()
            && self.timestamp_period > 0.0;
        if profile_live {
            ensure_buffer(
                self,
                &mut pass.bufs.live_counts_readback[slot],
                gen,
                32,
                USAGE_TRANSFER_DST,
                Memory::Readback,
            )?;
            ensure_buffer(
                self,
                &mut pass.bufs.live_post_readback[slot],
                gen,
                32,
                USAGE_TRANSFER_DST,
                Memory::Readback,
            )?;
        }
        if stream_active {
            ensure_feedback_readback_buffers(self, &mut pass.bufs, slot)?;
        }

        ensure_hw_vis_framebuffer(self, &mut pass.pipes.hw_vis, width, height)?;
        let depth_fb = ensure_depth_resolve_framebuffer(
            self,
            &mut pass.pipes.depth_resolve,
            self.depth.view,
            width,
            height,
        )?;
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
            slot,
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

        let hiz_mode = views.first().map_or(0_u8, |v| {
            if v.two_pass_hiz {
                2
            } else if v.cull_ubo.counts_and_hiz[1] > 0 {
                1
            } else {
                0
            }
        });
        let used_hiz = hiz_mode > 0;
        pass.bufs.last_hiz_used = used_hiz;
        pass.bufs.readback_counts_ready = readback_counts;
        pass.bufs.live_feedback_pending[slot] = stream_active;
        pass.bufs.live_profile_pending[slot] = profile_live;
        if profile_live {
            let pool_clusters = u32::try_from(
                pass.bufs.pool_cluster_bytes
                    / u64::try_from(size_of::<GpuClusterRecord>()).unwrap_or(112),
            )
            .unwrap_or(u32::MAX);
            let leg = pass.bufs.next_legacy_meta;
            pass.bufs.live_profile_meta[slot] = LiveProfileMeta {
                frame: self.presented + 1,
                plant_work: frame.plant_work,
                proxy_work: frame.proxy_work,
                candidates: total_work,
                candidate_bytes: size_of_val(frame.candidates.data.as_slice()),
                instances: instance_count,
                materials: material_count,
                voxels: voxel_count,
                pool_clusters,
                pool_free_bytes: frame.pool_free_bytes,
                pool_evictions: frame.pool_evictions,
                bg_ready: frame.bg_ready,
                page_reqs: frame.page_reqs,
                stream_bytes: frame.stream_bytes,
                hiz_mode,
                legacy_draws: leg.legacy_draws,
                legacy_strand_tris: leg.legacy_strand_tris,
                legacy_cutoff_tris: leg.legacy_cutoff_tris,
                legacy_occ_tris: leg.legacy_occ_tris,
                legacy_detail_tris: leg.legacy_detail_tris,
                legacy_finish_tris: leg.legacy_finish_tris,
                legacy_other_tris: leg.legacy_other_tris,
            };
        }
        pass.skin_stats = super::SkinDrawStats {
            candidates: frame.tracked_candidates,
            batches: frame.tracked_batches,
            indexed: 0,
            visible: None,
            hiz: used_hiz,
        };

        let primary_vp = views
            .first()
            .filter(|v| v.build_hiz)
            .map(|v| (v.view_proj, base_origin, eye));
        let dispatch = LiveDispatch {
            slot,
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
            stream_active,
            profile_live,
            interleave_legacy,
            draw_overlay,
            matrix: view_proj,
            upload_color,
            upload_normal,
            pool_copies,
            views,
        };
        self.record_live_commands(pass, &dispatch);
        pass.bufs.prev_view_proj = primary_vp;
        Ok(())
    }

    fn filter_live_atlas(&self, bufs: &mut PersistentBuffers) -> bool {
        const SAMPLED_IMAGE_FILTER_LINEAR: u32 = 0x1000;
        let formats = self.sampled_format;
        if let Some((_, available)) = bufs.filtered_formats.filter(|(pair, _)| *pair == formats) {
            return available;
        }
        let supported = formats.into_iter()
            .all(|format| self.supports_optimal_features(format, SAMPLED_IMAGE_FILTER_LINEAR));
        if supported && bufs.filtered_sampler.is_null() {
            match self.make_atlas_sampler(true) {
                Ok(sampler) => bufs.filtered_sampler = sampler,
                Err(error) => eprintln!("Nanite uses manual atlas filtering: {error}"),
            }
        }
        let available = supported && !bufs.filtered_sampler.is_null();
        bufs.filtered_formats = Some((formats, available));
        available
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
        candidate_shift: u32,
        expanded: u32,
        group_residency_offset: u32,
        max_hw_u32: u32,
        max_sw_u32: u32,
        voxel_count: u32,
        bone_count: u32,
        bin_capacity: u32,
        filtered: bool,
        mesh_and_atlas: [u32; 4],
        atlas_grids: [i32; 4],
        atlas_bases: [u32; 4],
        pool_epoch_changed: bool,
        geometry_or_instances_changed: bool,
        hiz_enabled: bool,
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

            if relative_z != 0.0 && parallel_half <= 0.0 && !raw_vp[15].is_infinite() && !(self.monitor.is_some() && zoomed) {
                raw_vp[12] = 0.0;
                raw_vp[13] = 0.0;
                raw_vp[14] = relative_z;
                raw_vp[15] = 0.0;
            }

            let is_ortho = parallel_half > 0.0;
            let can_hiz = !pass.hiz_disabled
                && hiz_enabled
                && !zoomed
                && !is_ortho
                && !pool_epoch_changed
                && pass.bufs.hiz_populated
                && pass.bufs.hiz_dims == (width, height);
            let (hiz_w, hiz_h, two_pass_hiz, prev_vp_adj, prev_cam_in_cur) = if can_hiz {
                if let Some((prev_vp, prev_origin, prev_eye)) = pass.bufs.prev_view_proj {
                    if prev_vp == raw_vp
                        && prev_origin == base_origin
                        && !geometry_or_instances_changed
                    {
                        (width, height, false, raw_vp, cam_pos)
                    } else if pass.pipes.hw_vis.draw_indirect_count_fn.is_some() {
                        (
                            width,
                            height,
                            true,
                            reproject_prev_vp(prev_vp, prev_origin, base_origin),
                            [
                                prev_eye[0] - base_origin[0],
                                prev_eye[1] - base_origin[1],
                                prev_eye[2] - base_origin[2],
                            ],
                        )
                    } else {
                        (0, 0, false, raw_vp, cam_pos)
                    }
                } else {
                    (0, 0, false, raw_vp, cam_pos)
                }
            } else {
                (0, 0, false, raw_vp, cam_pos)
            };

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

            let curved = relative_z != 0.0 && !is_ortho;
            let cull_flags = u32::from(zoomed) | (u32::from(is_ortho) << 1) | (u32::from(curved) << 2);
            let cull_ubo = ClusterCullUniforms {
                view_proj: raw_vp,
                prev_view_proj: prev_vp_adj,
                frustum_planes: extract_normalized_frustum_planes(raw_vp),
                cam_pos_and_near: [cam_pos[0], cam_pos[1], cam_pos[2], near_plane],
                prev_cam_and_far: [
                    prev_cam_in_cur[0],
                    prev_cam_in_cur[1],
                    prev_cam_in_cur[2],
                    max_view_dist,
                ],
                viewport_and_lod: [
                    u32_to_f32(height.max(1)),
                    tan_half_fov,
                    pass.bufs.uploaded_lod_error_px.max(0.01),
                    pass.bufs.uploaded_sw_raster_tri_px.max(0.0),
                ],
                counts_and_hiz: [0, hiz_w, hiz_h, MAX_PAGE_REQUESTS],
                scale_and_capacities: [1.0, 1.0, u32_to_f32(max_hw_u32), u32_to_f32(max_sw_u32)],
                inst_and_residency: [instance_count, total_work, group_residency_offset, cull_flags],
                raster_size: [width, height, candidate_shift, expanded],
                pixel_axes: super::buffers::pixel_axes(&raw_vp, [width, height]),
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
                projection_params: [tan_half_fov, if curved { relative_z } else { 0.0 }, cam_pos[0], cam_pos[2]],
            };
            let shade_ubo = ShadeUniforms {
                view_proj: raw_vp,
                cam_pos_and_pad: [cam_pos[0], cam_pos[1], cam_pos[2], max_view_dist],
                viewport_and_bin: [width, height, u32::from(filtered), bin_capacity],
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
                two_pass_hiz,
            });
        }
        views
    }

    fn upload_compiled_frame(
        &self,
        pass: &mut NanitePass,
        frame: &NaniteFrameUpload,
        slot: usize,
    ) -> Result<CompiledUploadPlan, String> {
        let mut plan = PoolCopyPlan::new();

        let epoch_reset = pass.bufs.pool_epoch != frame.pool_epoch;
        if epoch_reset {
            pass.bufs.pool_epoch = frame.pool_epoch;
            pass.bufs.pool_cluster_bytes = 0;
            pass.bufs.pool_vertex_bytes = 0;
            pass.bufs.pool_index_bytes = 0;
            pass.bufs.pool_residency_filled_bytes = 0;
        }

        // Ensure persistent Memory::Device geometry pools exist and stage any incremental delta.
        let need_clusters = frame.pool_delta.as_ref().map_or(pass.bufs.pool_cluster_bytes, |d| {
            pool_end_bytes(d.cluster_high_water, size_of::<GpuClusterRecord>())
        });
        let need_vertices = frame.pool_delta.as_ref().map_or(pass.bufs.pool_vertex_bytes, |d| {
            pool_end_bytes(d.vertex_high_water, size_of::<NaniteClusterVertex>())
        });
        let need_indices = frame.pool_delta.as_ref().map_or(pass.bufs.pool_index_bytes, |d| {
            pool_end_bytes(d.index_high_water, size_of::<u32>())
        });

        let bufs = &mut pass.bufs;
        if epoch_reset {
            shrink_device_pool_if_oversized(
                self,
                &mut bufs.clusters,
                &mut bufs.buf_generation,
                need_clusters,
                MIN_POOL_CLUSTERS_BYTES,
            );
            shrink_device_pool_if_oversized(
                self,
                &mut bufs.vertices,
                &mut bufs.buf_generation,
                need_vertices,
                MIN_POOL_VERTICES_BYTES,
            );
            shrink_device_pool_if_oversized(
                self,
                &mut bufs.indices,
                &mut bufs.buf_generation,
                need_indices,
                MIN_POOL_INDICES_BYTES,
            );
        }
        if let Some(copy) = ensure_device_pool_buffer(
            self,
            &mut bufs.clusters,
            &mut bufs.buf_generation,
            &mut bufs.retired_pool[slot],
            bufs.pool_cluster_bytes,
            need_clusters,
            MIN_POOL_CLUSTERS_BYTES,
            USAGE_STORAGE,
        )? {
            plan.growth_copies.push(copy);
        }
        if let Some(copy) = ensure_device_pool_buffer(
            self,
            &mut bufs.vertices,
            &mut bufs.buf_generation,
            &mut bufs.retired_pool[slot],
            bufs.pool_vertex_bytes,
            need_vertices,
            MIN_POOL_VERTICES_BYTES,
            USAGE_STORAGE | USAGE_VERTEX,
        )? {
            plan.growth_copies.push(copy);
        }
        if let Some(copy) = ensure_device_pool_buffer(
            self,
            &mut bufs.indices,
            &mut bufs.buf_generation,
            &mut bufs.retired_pool[slot],
            bufs.pool_index_bytes,
            need_indices,
            MIN_POOL_INDICES_BYTES,
            USAGE_STORAGE | USAGE_INDEX,
        )? {
            plan.growth_copies.push(copy);
        }

        if let Some(delta) = frame.pool_delta.as_ref() {
            stage_pool_delta(self, bufs, delta, slot, &mut plan)?;
        }

        let group_offset = frame.total_pages.max(1);
        let residency_count = frame.residency_words.as_ref().map_or_else(
            || group_offset.saturating_add(frame.total_groups).max(1),
            |w| u32::try_from(w.len()).unwrap_or(u32::MAX).max(1),
        );
        let residency_bytes = u64::from(residency_count).saturating_mul(4).max(16);
        if bufs.residency.buffer.is_null() || bufs.residency.size < residency_bytes {
            let cap = grow_capacity(residency_bytes, MIN_POOL_RESIDENCY_BYTES);
            ensure_buffer(
                self,
                &mut bufs.residency,
                &mut bufs.buf_generation,
                cap,
                USAGE_STORAGE | USAGE_TRANSFER_DST,
                Memory::Device,
            )?;
            bufs.pool_residency_filled_bytes = 0;
        }
        if let Some(words) = frame.residency_words.as_ref() {
            stage_residency_words(self, bufs, words, slot, &mut plan)?;
        } else if residency_bytes > bufs.pool_residency_filled_bytes {
            let off = bufs.pool_residency_filled_bytes;
            plan.residency_fill = Some((off, residency_bytes - off));
            bufs.pool_residency_filled_bytes = residency_bytes;
        }

        // Write per-flight `[slot]` dynamic buffers directly (zero cross-flight stalls).
        let default_mat = [NaniteMaterialDesc::default()];
        let mats = if frame.materials.is_empty() {
            &default_mat[..]
        } else {
            &frame.materials[..]
        };
        let default_bone = [identity_pose()];
        let bones = if frame.bone_matrices.is_empty() {
            &default_bone[..]
        } else {
            &frame.bone_matrices[..]
        };
        let dummy_grass = [BoneDualQuat { real: [0.0; 4], dual: [0.0; 4] }];
        let grass = frame.grass_cover.as_deref().unwrap_or(&dummy_grass);
        let dummy_sphere = [[0.0_f32; 4]];
        let spheres = if frame.dyn_spheres.is_empty() {
            &dummy_sphere[..]
        } else {
            &frame.dyn_spheres[..]
        };

        let inst_bytes = grow_capacity(
            u64::try_from(size_of_val(frame.instances.as_slice())).unwrap_or(16),
            65_536,
        );
        let mat_bytes = grow_capacity(
            u64::try_from(size_of_val(mats)).unwrap_or(16),
            16_384,
        );
        let cand_bytes = grow_capacity(
            u64::try_from(size_of_val(frame.candidates.data.as_slice())).unwrap_or(16),
            65_536,
        );
        let voxel_bytes = grow_capacity(
            u64::try_from(size_of_val(frame.voxel_bricks.as_slice())).unwrap_or(48),
            16_384,
        );
        let bone_bytes = grow_capacity(
            u64::try_from(size_of_val(bones)).unwrap_or(64),
            16_384,
        );
        let grass_bytes = grow_capacity(
            u64::try_from(size_of_val(grass)).unwrap_or(32),
            4096,
        );
        let sphere_bytes = grow_capacity(
            u64::try_from(size_of_val(spheres)).unwrap_or(16),
            4096,
        );

        let gen = &mut bufs.buf_generation;
        ensure_buffer(self, &mut bufs.instances[slot], gen, inst_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !frame.instances.is_empty() {
            self.write_buffer(&bufs.instances[slot], pod_slice(&frame.instances))?;
        }
        ensure_buffer(self, &mut bufs.materials[slot], gen, mat_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&bufs.materials[slot], pod_slice(mats))?;
        ensure_buffer(self, &mut bufs.candidates[slot], gen, cand_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !frame.candidates.data.is_empty() {
            self.write_buffer(&bufs.candidates[slot], pod_slice(&frame.candidates.data))?;
        }
        ensure_buffer(self, &mut bufs.voxel_bricks[slot], gen, voxel_bytes, USAGE_STORAGE, Memory::Upload)?;
        if !frame.voxel_bricks.is_empty() {
            self.write_buffer(&bufs.voxel_bricks[slot], pod_slice(&frame.voxel_bricks))?;
        }
        ensure_buffer(self, &mut bufs.bone_matrices[slot], gen, bone_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&bufs.bone_matrices[slot], pod_slice(bones))?;
        let cover = frame.grass_cover.as_ref().map(std::sync::Arc::downgrade);
        let resident = bufs.uploaded_cover[slot].as_ref().zip(cover.as_ref())
            .is_some_and(|(old, new)| old.ptr_eq(new));
        if !resident {
            bufs.uploaded_cover[slot] = None;
            ensure_buffer(self, &mut bufs.grass_cover[slot], gen, grass_bytes, USAGE_STORAGE, Memory::Upload)?;
            self.write_buffer(&bufs.grass_cover[slot], pod_slice(grass))?;
            bufs.uploaded_cover[slot] = cover;
        }
        ensure_buffer(self, &mut bufs.dyn_spheres[slot], gen, sphere_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&bufs.dyn_spheres[slot], pod_slice(spheres))?;

        let (upload_color, upload_normal) = if frame.color_atlas_override.is_some()
            || !bufs.color_ready
            || !bufs.normal_ready
        {
            let color_opt = frame
                .color_atlas_override
                .as_ref()
                .map(|(bytes, w, h)| (bytes.as_slice(), *w, *h));
            let staged = stage_nanite_textures(self, bufs, color_opt)?;
            (staged.color, staged.normal)
        } else {
            (None, None)
        };

        bufs.uploaded_residency_bytes = residency_bytes;
        bufs.uploaded_group_offset = group_offset;
        bufs.uploaded_instance_count = u32::try_from(frame.instances.len()).unwrap_or(0);
        bufs.uploaded_candidate_count = u32::try_from(frame.candidates.len()).unwrap_or(0);
        bufs.uploaded_material_count = u32::try_from(mats.len()).unwrap_or(1);
        bufs.uploaded_voxel_count = u32::try_from(frame.voxel_bricks.len()).unwrap_or(0);
        bufs.uploaded_bone_count = u32::try_from(bones.len()).unwrap_or(1);
        bufs.uploaded_lod_error_px = frame.lod_error_px;
        bufs.uploaded_sw_raster_tri_px = frame.sw_raster_tri_px;
        bufs.uploaded_has_color_override = frame.has_color_override;
        bufs.uploaded_instances_hash = frame.instances_hash;

        Ok((plan, upload_color, upload_normal))
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shared 2-pass classify + prefix-sum shade args + unified indirect shade helper"
    )]
    fn record_classify_and_shade(
        &self,
        cmd: Handle,
        pipes: &super::pipelines::PersistentPipelines,
        bufs: &PersistentBuffers,
        slot: usize,
        width: u32,
        height: u32,
        material_count: u32,
        bin_capacity: u32,
        ts_pool: Handle,
        ts_after_cls: u32,
        ts_after_shade: u32,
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
        let shade_push = ShadePush { material_count };
        // SAFETY: `cmd` is recording, `vis_buffer` is readable by compute, and `bin_counts` is zeroed.
        unsafe {
            // Stage 3a: 8x8 Tile Classify (pass 0: count per material)
            bind_compute_set(self, cmd, &pipes.classify, pipes.classify.desc_sets[slot]);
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

            // Stage 3b: Prefix Sum Offsets + Unified Shade Indirect Args (single workgroup)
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

            // Stage 3c: 8x8 Tile Classify (pass 1: scatter material-sorted compact worklist)
            bind_compute_set(self, cmd, &pipes.classify, pipes.classify.desc_sets[slot]);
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
            if !ts_pool.is_null() {
                (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, ts_pool, ts_after_cls);
            }

            // Stage 5: Unified Indirect 1x1 PBR Shade directly into `self.lighting.gbuf.buffer`
            bind_compute_set(self, cmd, &pipes.shade, pipes.shade.desc_sets[slot]);
            (self.fns.cmd_push)(cmd, pipes.shade.pipe_layout, 0x20, 0, 4, pod_bytes(&shade_push).as_ptr().cast());
            (self.fns.cmd_dispatch_indirect)(cmd, bufs.shade_indirect.buffer, 0);
            if !ts_pool.is_null() {
                (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, ts_pool, ts_after_shade);
            }
        }
    }

    fn record_live_commands(&self, pass: &mut NanitePass, d: &LiveDispatch) {
        let cmd = self.cmd;
        let bufs = &mut pass.bufs;
        let pipes = &pass.pipes;
        let slot = d.slot;
        let cull_groups = d.total_work.div_ceil(64).max(1);
        let init_queue_cnt = super::initial_queues(d.max_vis_clusters);
        let init_post_dispatch: [u32; 8] = [0, 1, 1, 0, 0, 0, 0, d.max_vis_clusters];
        let bin_counts_bytes = u64::from(d.material_count).saturating_mul(4).max(4);
        let qpool = if d.profile_live { pipes.live_query_pool } else { std::ptr::null_mut() };
        let qbase = u32::try_from(slot).unwrap_or(0).saturating_mul(LIVE_QUERY_STRIDE);
        if !qpool.is_null() {
            // SAFETY: `cmd` is recording and `[qbase..qbase + LIVE_QUERY_STRIDE)` fits in `qpool`.
            unsafe {
                if d.interleave_legacy {
                    (self.fns.cmd_reset_query)(cmd, qpool, qbase, LIVE_QUERY_STRIDE);
                }
                (self.fns.cmd_write_timestamp)(cmd, TOP_OF_PIPE_STAGE, qpool, qbase);
            }
        }

        // Execute any incremental pool growth / scatter delta / residency copies on the GPU.
        record_pool_copies(self, cmd, bufs, &d.pool_copies);

        // Synchronize host uploads, pool transfers, legacy G-buffer writes, and prior-flight scratch buffers.
        cmd_buffer_barriers(
            self,
            cmd,
            HOST_STAGE | TRANSFER_STAGE | COMPUTE_STAGE | FRAGMENT_STAGE | LATE_FRAG_STAGE,
            TRANSFER_STAGE | COMPUTE_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
            HOST_WRITE | TRANSFER_WRITE | SHADER_READ | SHADER_WRITE,
            TRANSFER_READ | TRANSFER_WRITE | SHADER_READ | SHADER_WRITE | INDEX_READ | VERTEX_ATTR_READ,
            &[
                bufs.cull_ubo.buffer,
                bufs.sw_ubo.buffer,
                bufs.voxel_ubo.buffer,
                bufs.shade_ubo.buffer,
                bufs.clusters.buffer,
                bufs.vertices.buffer,
                bufs.indices.buffer,
                bufs.residency.buffer,
                bufs.instances[slot].buffer,
                bufs.materials[slot].buffer,
                bufs.candidates[slot].buffer,
                bufs.voxel_bricks[slot].buffer,
                bufs.bone_matrices[slot].buffer,
                bufs.grass_cover[slot].buffer,
                bufs.dyn_spheres[slot].buffer,
                bufs.visible_clusters.buffer,
                bufs.post_candidates.buffer,
                bufs.post_dispatch.buffer,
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
        super::execute::bake_blades(self, cmd, pipes, bufs);
        if let Some((off, w, h)) = d.upload_color {
            cmd_image_layout(self, cmd, bufs.color_image.image, 0, 7, TOP_OF_PIPE_STAGE, TRANSFER_STAGE, 0, TRANSFER_WRITE);
            cmd_copy_buffer_to_image(self, cmd, bufs.tex_staging.buffer, off, bufs.color_image.image, w, h);
            cmd_image_layout(self, cmd, bufs.color_image.image, 7, 5, TRANSFER_STAGE, FRAGMENT_STAGE | COMPUTE_STAGE, TRANSFER_WRITE, SHADER_READ);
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
                let vqpool = if view_idx == 0 { qpool } else { std::ptr::null_mut() };
                if view_idx > 0 {
                    cmd_buffer_barriers(
                        self,
                        cmd,
                        TRANSFER_STAGE | COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE | LATE_FRAG_STAGE,
                        TRANSFER_STAGE,
                        TRANSFER_READ | INDIRECT_READ | SHADER_READ | SHADER_WRITE,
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
                            bufs.post_candidates.buffer,
                            bufs.post_dispatch.buffer,
                        ],
                    );
                    if d.interleave_legacy {
                        cmd_buffer_barriers(
                            self,
                            cmd,
                            COMPUTE_STAGE,
                            FRAGMENT_STAGE,
                            SHADER_WRITE,
                            SHADER_READ | SHADER_WRITE,
                            &[self.lighting.gbuf.buffer],
                        );
                    }
                }

                // Update per-view UBOs inline on the command buffer.
                (self.fns.cmd_update_buffer)(
                    cmd,
                    bufs.cull_ubo.buffer,
                    0,
                    u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(368),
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
                    super::QUEUE_BYTES,
                    pod_bytes(&init_queue_cnt).as_ptr().cast(),
                );
                (self.fns.cmd_update_buffer)(
                    cmd,
                    bufs.post_dispatch.buffer,
                    0,
                    32,
                    pod_bytes(&init_post_dispatch).as_ptr().cast(),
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
                        bufs.post_dispatch.buffer,
                    ],
                );

                if !vqpool.is_null() {
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 1);
                }

                if d.total_work > 0 {
                    // Stage 1: Cluster Cull (heterogeneous Candidates; Pass 1 in 2-pass Hi-Z)
                    let pass1_push = CullPush {
                        pass_mode: u32::from(view.two_pass_hiz),
                    };
                    bind_compute_set(self, cmd, &pipes.cull, pipes.cull.desc_sets[slot]);
                    (self.fns.cmd_push)(
                        cmd,
                        pipes.cull.pipe_layout,
                        0x20,
                        0,
                        4,
                        pod_bytes(&pass1_push).as_ptr().cast(),
                    );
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
                            bufs.post_candidates.buffer,
                            bufs.post_dispatch.buffer,
                        ],
                    );
                    if !vqpool.is_null() {
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 2);
                    }
                    if view_idx == 0 && d.stream_active {
                        record_feedback_readback(self, cmd, bufs, slot);
                    }
                    if !view.two_pass_hiz && view_idx == 0 && d.readback_counts {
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
                        slot,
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
                    if !vqpool.is_null() {
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 3);
                    }

                    // Stage 2b: SW Compute Raster (micro-triangles via indirect dispatch)
                    raster_software(self, cmd, pipes, bufs, slot);
                    if !vqpool.is_null() {
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 4);
                    }

                    if view.two_pass_hiz {
                        // Stage 2b-Post: Build current-frame Hi-Z from Pass 1, then re-cull & raster
                        // disoccluded candidates into the same visibility buffer with zero holes.
                        cmd_buffer_barriers(
                            self,
                            cmd,
                            COMPUTE_STAGE | FRAGMENT_STAGE,
                            COMPUTE_STAGE,
                            SHADER_WRITE,
                            SHADER_READ,
                            &[bufs.vis_buffer.buffer],
                        );
                        record_hiz_build(self, cmd, pipes, bufs, d.width, d.height);
                        if !vqpool.is_null() {
                            (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 14);
                        }

                        cmd_buffer_barriers(
                            self,
                            cmd,
                            COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
                            COMPUTE_STAGE,
                            SHADER_READ | SHADER_WRITE | INDIRECT_READ,
                            SHADER_READ | SHADER_WRITE,
                            &[
                                bufs.visible_clusters.buffer,
                                bufs.hw_indirect.buffer,
                                bufs.sw_queue.buffer,
                                bufs.queue_cnt.buffer,
                                bufs.post_dispatch.buffer,
                            ],
                        );
                        bind_compute(self, cmd, &pipes.post_args);
                        (self.fns.cmd_dispatch)(cmd, 1, 1, 1);
                        cmd_buffer_barriers(
                            self,
                            cmd,
                            COMPUTE_STAGE,
                            COMPUTE_STAGE | DRAW_INDIRECT_STAGE,
                            SHADER_WRITE,
                            SHADER_READ | SHADER_WRITE | INDIRECT_READ,
                            &[bufs.queue_cnt.buffer, bufs.post_dispatch.buffer],
                        );

                        let pass2_push = CullPush { pass_mode: 2 };
                        bind_compute_set(self, cmd, &pipes.cull, pipes.cull.desc_sets[slot]);
                        (self.fns.cmd_push)(
                            cmd,
                            pipes.cull.pipe_layout,
                            0x20,
                            0,
                            4,
                            pod_bytes(&pass2_push).as_ptr().cast(),
                        );
                        (self.fns.cmd_dispatch_indirect)(cmd, bufs.post_dispatch.buffer, 0);
                        cmd_buffer_barriers(
                            self,
                            cmd,
                            COMPUTE_STAGE,
                            COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE | TRANSFER_STAGE,
                            SHADER_READ | SHADER_WRITE,
                            SHADER_READ | SHADER_WRITE | INDIRECT_READ | TRANSFER_READ,
                            &[
                                bufs.visible_clusters.buffer,
                                bufs.hw_indirect.buffer,
                                bufs.sw_queue.buffer,
                                bufs.queue_cnt.buffer,
                                bufs.vis_buffer.buffer,
                            ],
                        );
                        if !vqpool.is_null() {
                            (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 12);
                        }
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
                            slot,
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

                        raster_software(self, cmd, pipes, bufs, slot);
                        if !vqpool.is_null() {
                            (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 13);
                        }
                    } else if !vqpool.is_null() {
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 14);
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 12);
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 13);
                    }
                } else if !vqpool.is_null() {
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 2);
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 3);
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 4);
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 14);
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 12);
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 13);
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
                    bind_compute_set(self, cmd, &pipes.voxel_raster, pipes.voxel_raster.desc_sets[slot]);
                    // One group per plant. Split dense forests over two axes to
                    // stay within the Vulkan minimum group limit per dimension.
                    let rows = d.voxel_count.div_ceil(65_535);
                    let columns = d.voxel_count.div_ceil(rows);
                    (self.fns.cmd_dispatch)(cmd, columns, rows, 1);
                }
                if !vqpool.is_null() {
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 5);
                }

                cmd_buffer_barriers(
                    self,
                    cmd,
                    COMPUTE_STAGE | FRAGMENT_STAGE,
                    COMPUTE_STAGE | FRAGMENT_STAGE | TRANSFER_STAGE,
                    SHADER_WRITE,
                    SHADER_READ | TRANSFER_READ,
                    &[
                        bufs.vis_buffer.buffer,
                        bufs.visible_clusters.buffer,
                        bufs.queue_cnt.buffer,
                        bufs.post_dispatch.buffer,
                    ],
                );
                if !vqpool.is_null() {
                    cmd_copy_buffer(
                        self,
                        cmd,
                        bufs.queue_cnt.buffer,
                        0,
                        bufs.live_counts_readback[slot].buffer,
                        0,
                        32,
                    );
                    cmd_copy_buffer(
                        self,
                        cmd,
                        bufs.post_dispatch.buffer,
                        0,
                        bufs.live_post_readback[slot].buffer,
                        0,
                        32,
                    );
                    cmd_buffer_barriers(
                        self,
                        cmd,
                        TRANSFER_STAGE,
                        HOST_STAGE,
                        TRANSFER_WRITE,
                        HOST_READ,
                        &[
                            bufs.live_counts_readback[slot].buffer,
                            bufs.live_post_readback[slot].buffer,
                        ],
                    );
                }

                // Stage 2d: Depth Resolve (`vis_buffer` -> `self.depth` with COMPARE_OP_GREATER)
                record_depth_resolve_pass(self, cmd, &pipes.depth_resolve, d.depth_fb, d.width, d.height);
                if !vqpool.is_null() {
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 6);
                }

                // Stage 2e: Build Multi-Mip Reversed-Z Hi-Z Pyramid for next frame's occlusion culling
                if view.build_hiz {
                    record_hiz_build(self, cmd, pipes, bufs, d.width, d.height);
                }
                if !vqpool.is_null() {
                    (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 7);
                }

                // Stage 2f: Per-view legacy specialty raster AFTER Nanite Depth Resolve so
                // hardware Early-Z rejects occluded legacy geometry and `gbuf` is still `~0u`.
                if d.interleave_legacy {
                    if !vqpool.is_null() {
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 10);
                    }
                    let is_last_view = view_idx + 1 == d.views.len();
                    self.raster_legacy_view(
                        self.framebuffer,
                        d.width,
                        d.height,
                        &d.matrix,
                        view_idx,
                        is_last_view && d.draw_overlay,
                    );
                    cmd_buffer_barriers(
                        self,
                        cmd,
                        FRAGMENT_STAGE | LATE_FRAG_STAGE,
                        COMPUTE_STAGE,
                        SHADER_WRITE,
                        SHADER_READ | SHADER_WRITE,
                        &[self.lighting.gbuf.buffer],
                    );
                    if !vqpool.is_null() {
                        (self.fns.cmd_write_timestamp)(cmd, BOTTOM_OF_PIPE_STAGE, vqpool, qbase + 11);
                    }
                }

                // Stage 3+5: Classify & Unified Indirect PBR Shade into `self.lighting.gbuf.buffer`
                self.record_classify_and_shade(
                    cmd,
                    pipes,
                    bufs,
                    slot,
                    d.width,
                    d.height,
                    d.material_count,
                    d.bin_capacity,
                    vqpool,
                    qbase + 8,
                    qbase + 9,
                );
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
    }
}

fn pool_end_bytes(high_water: u32, stride: usize) -> u64 {
    u64::from(high_water).saturating_mul(u64::try_from(stride).unwrap_or(1))
}

fn compute_shared_desc_key(bufs: &PersistentBuffers) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    for buf in [
        &bufs.vis_buffer,
        &bufs.queue_cnt,
        &bufs.post_dispatch,
        &bufs.bin_counts,
        &bufs.bin_offsets,
        &bufs.bin_cursors,
        &bufs.shade_indirect,
    ] {
        buf.buffer.addr().hash(&mut h);
        buf.size.hash(&mut h);
    }
    bufs.hiz_image.view.addr().hash(&mut h);
    bufs.sampler.addr().hash(&mut h);
    for view in &bufs.hiz_mip_views {
        view.addr().hash(&mut h);
    }
    h.finish().max(1)
}

fn compute_flight_desc_key(
    bufs: &PersistentBuffers,
    slot: usize,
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
        &bufs.cull_ubo,
        &bufs.sw_ubo,
        &bufs.voxel_ubo,
        &bufs.shade_ubo,
        &bufs.clusters,
        &bufs.vertices,
        &bufs.indices,
        &bufs.residency,
        &bufs.req_seen,
        &bufs.requests,
        &bufs.feedback_cnt,
        &bufs.hw_indirect,
        &bufs.sw_queue,
        &bufs.queue_cnt,
        &bufs.visible_clusters,
        &bufs.post_candidates,
        &bufs.post_dispatch,
        &bufs.vis_buffer,
        &bufs.bin_counts,
        &bufs.bin_offsets,
        &bufs.bin_cursors,
        &bufs.bin_pixels,
        &bufs.instances[slot],
        &bufs.materials[slot],
        &bufs.candidates[slot],
        &bufs.voxel_bricks[slot],
        &bufs.bone_matrices[slot],
        &bufs.grass_cover[slot],
        &bufs.dyn_spheres[slot],
    ] {
        buf.buffer.addr().hash(&mut h);
        buf.size.hash(&mut h);
    }
    bufs.hiz_image.view.addr().hash(&mut h);
    bufs.sampler.addr().hash(&mut h);
    for handle in [atlas.color_view, atlas.normal_view, atlas.sampler, bufs.blade_image.view, bufs.blade_sampler] {
        handle.addr().hash(&mut h);
    }
    atlas.color_layout.hash(&mut h);
    atlas.normal_layout.hash(&mut h);
    h.finish().max(1)
}

fn reproject_prev_vp(
    mut prev_vp: [f32; 16],
    prev_origin: [f32; 3],
    cur_origin: [f32; 3],
) -> [f32; 16] {
    let dx = cur_origin[0] - prev_origin[0];
    let dy = cur_origin[1] - prev_origin[1];
    let dz = cur_origin[2] - prev_origin[2];
    if dx != 0.0 || dy != 0.0 || dz != 0.0 {
        for row in 0..4 {
            prev_vp[12 + row] +=
                prev_vp[row] * dx + prev_vp[4 + row] * dy + prev_vp[8 + row] * dz;
        }
    }
    prev_vp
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
