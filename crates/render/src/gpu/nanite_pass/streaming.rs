//! Multi-range geometry pool delta staging, residency buffer updates, and
//! post-fence `GpuPageRequest` readback helpers for [`super::NanitePass`].

use std::mem::{size_of, size_of_val};

use super::super::{pod_slice, Gpu, Handle, Memory};
use super::buffers::{
    ensure_buffer, ensure_staging_buffer, grow_capacity, PersistentBuffers, MAX_PAGE_REQUESTS,
    USAGE_TRANSFER_DST,
};
use super::vk_ops::{
    cmd_buffer_barriers, cmd_copy_buffer, cmd_copy_buffer_regions, read_u32s, BufferCopyRegion,
    COMPUTE_STAGE, FRAGMENT_STAGE, HOST_READ, HOST_STAGE, HOST_WRITE, INDEX_READ, SHADER_READ,
    SHADER_WRITE, TRANSFER_READ, TRANSFER_STAGE, TRANSFER_WRITE, VERTEX_ATTR_READ,
    VERTEX_INPUT_STAGE, VERTEX_SHADER_STAGE,
};
use crate::nanite_pool::{NanitePoolDelta, PoolWrite};
use crate::nanite_vis::{GpuClusterRecord, GpuPageRequest};
use crate::NaniteClusterVertex;

pub(super) struct DeltaCopyBatch {
    pub(super) stage_buf: Handle,
    pub(super) dst_buf: Handle,
    pub(super) min_dst_off: u64,
    pub(super) regions: Vec<BufferCopyRegion>,
}

pub(super) struct PoolCopyPlan {
    pub(super) growth_copies: Vec<(Handle, Handle, u64)>,
    pub(super) delta_batches: Vec<DeltaCopyBatch>,
    pub(super) residency_fill: Option<(u64, u64)>,
    pub(super) residency_upload: Option<(Handle, u64)>,
}

impl PoolCopyPlan {
    pub(super) fn new() -> Self {
        Self {
            growth_copies: Vec::new(),
            delta_batches: Vec::new(),
            residency_fill: None,
            residency_upload: None,
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.growth_copies.is_empty()
            && self.delta_batches.is_empty()
            && self.residency_fill.is_none()
            && self.residency_upload.is_none()
    }
}

fn build_copy_regions(writes: &[PoolWrite], stride: u64) -> (Vec<BufferCopyRegion>, u64) {
    let mut regions = Vec::with_capacity(writes.len());
    let mut min_dst = u64::MAX;
    for w in writes {
        if w.len == 0 {
            continue;
        }
        let dst_offset = u64::from(w.dst_offset).saturating_mul(stride);
        let src_offset = u64::from(w.src_offset).saturating_mul(stride);
        let size = u64::from(w.len).saturating_mul(stride);
        min_dst = min_dst.min(dst_offset);
        regions.push(BufferCopyRegion {
            src_offset,
            dst_offset,
            size,
        });
    }
    if min_dst == u64::MAX {
        min_dst = 0;
    }
    (regions, min_dst)
}

/// Stage packed scatter/append writes for `clusters`, `vertices`, and `indices`
/// into per-flight host-RAM `Memory::Staging` buffers and populate `plan`.
pub(super) fn stage_pool_delta(
    gpu: &Gpu,
    bufs: &mut PersistentBuffers,
    delta: &NanitePoolDelta,
    slot: usize,
    plan: &mut PoolCopyPlan,
) -> Result<(), String> {
    let c_stride = u64::try_from(size_of::<GpuClusterRecord>()).unwrap_or(112);
    if !delta.clusters.is_empty() && !delta.cluster_writes.is_empty() {
        let bytes = u64::try_from(size_of_val(delta.clusters.as_slice())).unwrap_or(0);
        let cap = grow_capacity(bytes, 262_144);
        ensure_staging_buffer(gpu, &mut bufs.stage_clusters[slot], cap)?;
        gpu.write_buffer(&bufs.stage_clusters[slot], pod_slice(&delta.clusters))?;
        let (regions, min_dst_off) = build_copy_regions(&delta.cluster_writes, c_stride);
        if !regions.is_empty() {
            plan.delta_batches.push(DeltaCopyBatch {
                stage_buf: bufs.stage_clusters[slot].buffer,
                dst_buf: bufs.clusters.buffer,
                min_dst_off,
                regions,
            });
        }
    }
    bufs.pool_cluster_bytes = u64::from(delta.cluster_high_water).saturating_mul(c_stride);

    let v_stride = u64::try_from(size_of::<NaniteClusterVertex>()).unwrap_or(48);
    if !delta.vertices.is_empty() && !delta.vertex_writes.is_empty() {
        let bytes = u64::try_from(size_of_val(delta.vertices.as_slice())).unwrap_or(0);
        // Align staging to 4 MiB steps (host RAM, 0 VRAM) instead of doubling 65 MiB -> 128 MiB.
        const STAGE_STEP: u64 = 4 << 20;
        let cap = bytes
            .max(STAGE_STEP)
            .div_ceil(STAGE_STEP)
            .saturating_mul(STAGE_STEP);
        ensure_staging_buffer(gpu, &mut bufs.stage_vertices[slot], cap)?;
        gpu.write_buffer(&bufs.stage_vertices[slot], pod_slice(&delta.vertices))?;
        let (regions, min_dst_off) = build_copy_regions(&delta.vertex_writes, v_stride);
        if !regions.is_empty() {
            plan.delta_batches.push(DeltaCopyBatch {
                stage_buf: bufs.stage_vertices[slot].buffer,
                dst_buf: bufs.vertices.buffer,
                min_dst_off,
                regions,
            });
        }
    }
    bufs.pool_vertex_bytes = u64::from(delta.vertex_high_water).saturating_mul(v_stride);

    if !delta.indices.is_empty() && !delta.index_writes.is_empty() {
        let bytes = u64::try_from(size_of_val(delta.indices.as_slice())).unwrap_or(0);
        let cap = grow_capacity(bytes, 1 << 20);
        ensure_staging_buffer(gpu, &mut bufs.stage_indices[slot], cap)?;
        gpu.write_buffer(&bufs.stage_indices[slot], pod_slice(&delta.indices))?;
        let (regions, min_dst_off) = build_copy_regions(&delta.index_writes, 4);
        if !regions.is_empty() {
            plan.delta_batches.push(DeltaCopyBatch {
                stage_buf: bufs.stage_indices[slot].buffer,
                dst_buf: bufs.indices.buffer,
                min_dst_off,
                regions,
            });
        }
    }
    bufs.pool_index_bytes = u64::from(delta.index_high_water).saturating_mul(4);

    Ok(())
}

/// Stage an explicit `residency_words` buffer update for streamed `.gcook` v3 DAGs.
pub(super) fn stage_residency_words(
    gpu: &Gpu,
    bufs: &mut PersistentBuffers,
    words: &[u32],
    slot: usize,
    plan: &mut PoolCopyPlan,
) -> Result<(), String> {
    if words.is_empty() {
        return Ok(());
    }
    let bytes = u64::try_from(size_of_val(words)).unwrap_or(0);
    let cap = grow_capacity(bytes, 4096);
    ensure_staging_buffer(gpu, &mut bufs.stage_residency[slot], cap)?;
    gpu.write_buffer(&bufs.stage_residency[slot], pod_slice(words))?;
    plan.residency_upload = Some((bufs.stage_residency[slot].buffer, bytes));
    bufs.pool_residency_filled_bytes = bytes;
    Ok(())
}

/// Record GPU growth copies, multi-range scatter delta copies, and residency fills/uploads.
pub(super) fn record_pool_copies(
    gpu: &Gpu,
    cmd: Handle,
    bufs: &PersistentBuffers,
    plan: &PoolCopyPlan,
) {
    if plan.is_empty() {
        return;
    }
    let mut pre_bufs: Vec<Handle> = Vec::with_capacity(12);
    for &(old_h, _, _) in &plan.growth_copies {
        pre_bufs.push(old_h);
    }
    for batch in &plan.delta_batches {
        pre_bufs.push(batch.stage_buf);
    }
    if let Some((stage_h, _)) = plan.residency_upload {
        pre_bufs.push(stage_h);
    }
    pre_bufs.extend_from_slice(&[
        bufs.clusters.buffer,
        bufs.vertices.buffer,
        bufs.indices.buffer,
        bufs.residency.buffer,
    ]);
    cmd_buffer_barriers(
        gpu,
        cmd,
        HOST_STAGE | COMPUTE_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
        TRANSFER_STAGE,
        HOST_WRITE | SHADER_READ | INDEX_READ | VERTEX_ATTR_READ,
        TRANSFER_READ | TRANSFER_WRITE,
        &pre_bufs,
    );
    if crate::gate::guard(crate::gate::SHAPE_GROWTH) {
        for &(old_h, new_h, used) in &plan.growth_copies {
            cmd_copy_buffer(gpu, cmd, old_h, 0, new_h, 0, used);
        }
    }
    if !plan.growth_copies.is_empty() && !plan.delta_batches.is_empty() {
        cmd_buffer_barriers(
            gpu,
            cmd,
            TRANSFER_STAGE,
            TRANSFER_STAGE,
            TRANSFER_WRITE,
            TRANSFER_WRITE,
            &[bufs.clusters.buffer, bufs.vertices.buffer, bufs.indices.buffer],
        );
    }
    for batch in &plan.delta_batches {
        if !crate::gate::guard(crate::gate::SHAPE_GROWTH) && batch.min_dst_off > 0 {
            // SAFETY: `cmd` is recording and `[0..min_dst_off)` is a 4-byte-aligned prefix.
            unsafe {
                (gpu.fns.cmd_fill_buffer)(cmd, batch.dst_buf, 0, batch.min_dst_off, 0);
            }
        }
        cmd_copy_buffer_regions(gpu, cmd, batch.stage_buf, batch.dst_buf, &batch.regions);
    }
    if let Some((stage_h, bytes)) = plan.residency_upload {
        cmd_copy_buffer(gpu, cmd, stage_h, 0, bufs.residency.buffer, 0, bytes);
    } else if let Some((off, bytes)) = plan.residency_fill {
        // SAFETY: `cmd` is recording and `[off..off+bytes)` fits inside `bufs.residency`.
        unsafe {
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.residency.buffer, off, bytes, 1);
        }
    }
}

/// Ensure per-flight `Memory::Readback` buffers exist for `GpuPageRequest` feedback.
pub(super) fn ensure_feedback_readback_buffers(
    gpu: &Gpu,
    bufs: &mut PersistentBuffers,
    slot: usize,
) -> Result<(), String> {
    let req_bytes = u64::from(MAX_PAGE_REQUESTS)
        .saturating_mul(u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16));
    let gen = &mut bufs.buf_generation;
    ensure_buffer(
        gpu,
        &mut bufs.live_feedback_cnt[slot],
        gen,
        16,
        USAGE_TRANSFER_DST,
        Memory::Readback,
    )?;
    ensure_buffer(
        gpu,
        &mut bufs.live_feedback_reqs[slot],
        gen,
        req_bytes,
        USAGE_TRANSFER_DST,
        Memory::Readback,
    )?;
    Ok(())
}

/// Record non-stalling GPU-to-readback copy of `feedback_cnt` and `requests` for `slot`.
pub(super) fn record_feedback_readback(
    gpu: &Gpu,
    cmd: Handle,
    bufs: &PersistentBuffers,
    slot: usize,
) {
    let req_bytes = u64::from(MAX_PAGE_REQUESTS)
        .saturating_mul(u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16));
    if bufs.live_feedback_cnt[slot].buffer.is_null()
        || bufs.live_feedback_reqs[slot].buffer.is_null()
    {
        return;
    }
    cmd_copy_buffer(
        gpu,
        cmd,
        bufs.feedback_cnt.buffer,
        0,
        bufs.live_feedback_cnt[slot].buffer,
        0,
        16,
    );
    cmd_copy_buffer(
        gpu,
        cmd,
        bufs.requests.buffer,
        0,
        bufs.live_feedback_reqs[slot].buffer,
        0,
        req_bytes,
    );
    cmd_buffer_barriers(
        gpu,
        cmd,
        TRANSFER_STAGE,
        HOST_STAGE,
        TRANSFER_WRITE,
        HOST_READ,
        &[
            bufs.live_feedback_cnt[slot].buffer,
            bufs.live_feedback_reqs[slot].buffer,
        ],
    );
    cmd_buffer_barriers(
        gpu,
        cmd,
        TRANSFER_STAGE,
        COMPUTE_STAGE,
        TRANSFER_READ,
        SHADER_READ | SHADER_WRITE,
        &[bufs.feedback_cnt.buffer, bufs.requests.buffer],
    );
}

/// Read completed post-fence `GpuPageRequest` feedback for `slot` with zero GPU stalls.
pub(super) fn collect_feedback_requests(
    gpu: &Gpu,
    bufs: &mut PersistentBuffers,
    slot: usize,
) -> Vec<GpuPageRequest> {
    let flight = slot & 1;
    if !bufs.live_feedback_pending[flight] {
        return Vec::new();
    }
    bufs.live_feedback_pending[flight] = false;
    if bufs.live_feedback_cnt[flight].buffer.is_null()
        || bufs.live_feedback_reqs[flight].buffer.is_null()
    {
        return Vec::new();
    }
    let Ok(cnt_words) = read_u32s(gpu, &bufs.live_feedback_cnt[flight], 0, 1) else {
        return Vec::new();
    };
    let count = cnt_words[0].min(MAX_PAGE_REQUESTS);
    if count == 0 {
        return Vec::new();
    }
    let word_count = usize::try_from(count).unwrap_or(0).saturating_mul(4);
    let Ok(words) = read_u32s(gpu, &bufs.live_feedback_reqs[flight], 0, word_count) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
    for chunk in words.as_chunks::<4>().0 {
        out.push(GpuPageRequest {
            asset_id: chunk[0],
            page_id: chunk[1],
            priority: f32::from_bits(chunk[2]),
            flags: chunk[3],
        });
    }
    out
}
