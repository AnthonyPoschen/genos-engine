//! Command-buffer recording, GPU timestamp readback, and execution for [`super::NanitePass`].

use std::ffi::c_void;
use std::ptr::{from_ref, null};

use super::super::{check, pod_bytes, tick_delta, Gpu, Handle};
use super::buffers::{
    u64_to_f64, ClassifyPush, CullPush, PersistentBuffers, ShadeArgsPush, ShadePush,
    GBUF_HEADER_BYTES,
};
use super::graphics::record_hw_vis_pass;
use super::pipelines::PersistentPipelines;
use super::vk_ops::{
    cmd_copy_buffer, cmd_copy_buffer_to_image, cmd_image_layout, cmd_image_layout_range,
    cmd_buffer_barriers, cmd_memory_barrier, BOTTOM_OF_PIPE_STAGE, COMPUTE_STAGE, DRAW_INDIRECT_STAGE, FRAGMENT_STAGE,
    HOST_READ, HOST_STAGE, HOST_WRITE, INDEX_READ, INDIRECT_READ, SHADER_READ, SHADER_WRITE,
    TOP_OF_PIPE_STAGE, TRANSFER_READ, TRANSFER_STAGE, TRANSFER_WRITE, UNIFORM_READ,
    VERTEX_ATTR_READ, VERTEX_INPUT_STAGE, VERTEX_SHADER_STAGE,
};

pub(super) struct FullDispatchParams {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) view_proj: [f32; 16],
    pub(super) total_work: u32,
    pub(super) max_hw_draws: u32,
    pub(super) max_vis_clusters: u32,
    pub(super) material_count: u32,
    pub(super) bin_capacity: u32,
    pub(super) residency_bytes: u64,
    pub(super) cluster_bytes: u64,
    pub(super) vertex_bytes: u64,
    pub(super) index_bytes: u64,
    pub(super) vis_bytes: u64,
    pub(super) gbuf_bytes: u64,
    pub(super) dispatches: u32,
    pub(super) readback_gbuf: bool,
    pub(super) upload_color: Option<(u64, u32, u32)>,
    pub(super) upload_normal: Option<u64>,
}

pub(super) struct FullTimings {
    pub(super) cull_ms: f64,
    pub(super) sw_raster_ms: f64,
    pub(super) classify_ms: f64,
    pub(super) shade_ms: f64,
    pub(super) total_gpu_ms: f64,
}

fn submit_and_wait(gpu: &Gpu, cmd: Handle, fence: Handle) -> Result<(), String> {
    #[repr(C)]
    struct SubmitInfo {
        s_type: i32, next: *const c_void, wait_count: u32, waits: *const Handle,
        stages: *const u32, cmd_count: u32, cmds: *const Handle,
        signal_count: u32, signals: *const Handle,
    }
    let cmds = [cmd];
    let submit = SubmitInfo {
        s_type: 4, next: null(), wait_count: 0, waits: null(), stages: null(),
        cmd_count: 1, cmds: cmds.as_ptr(), signal_count: 0, signals: null(),
    };
    // SAFETY: `cmd` is ended, `fence` is valid and unsignaled after reset, and `submit` is valid.
    unsafe {
        check((gpu.fns.reset_fences)(gpu.device, 1, from_ref(&fence)), "nanite reset fence")?;
        check((gpu.fns.queue_submit)(gpu.queue, 1, from_ref(&submit).cast(), fence), "nanite queue submit")?;
    }
    gpu.wait_fence(fence, "nanite fence wait")
}

pub(super) fn bind_compute_set(
    gpu: &Gpu,
    cmd: Handle,
    stage: &super::pipelines::ComputeStage,
    set: Handle,
) {
    // SAFETY: `cmd` is recording and `stage` holds valid pipeline/layout and `set` is valid.
    unsafe {
        (gpu.fns.cmd_bind_pipe)(cmd, 1, stage.pipeline);
        (gpu.fns.cmd_bind_set)(cmd, 1, stage.pipe_layout, 0, 1, from_ref(&set), 0, null());
    }
}

pub(super) fn bind_compute(gpu: &Gpu, cmd: Handle, stage: &super::pipelines::ComputeStage) {
    bind_compute_set(gpu, cmd, stage, stage.desc_set);
}

pub(super) fn bake_blades(gpu: &Gpu, cmd: Handle, pipes: &PersistentPipelines, bufs: &mut PersistentBuffers) {
    use super::buffers::{BLADE_BANDS, BLADE_HEIGHT, BLADE_WIDTH};
    if bufs.blades_ready {
        return;
    }
    let bake = &pipes.blade_bake;
    let image = bufs.blade_image.image;
    super::vk_ops::write_storage_image_binding(gpu, bake.desc_set, 0, bufs.blade_image.view);
    let access = SHADER_READ | SHADER_WRITE;
    cmd_image_layout(gpu, cmd, image, 0, 1, TOP_OF_PIPE_STAGE, COMPUTE_STAGE, 0, access);
    bind_compute(gpu, cmd, bake);
    for level in 0..=BLADE_WIDTH.ilog2() {
        if level > 0 {
            cmd_image_layout(gpu, cmd, image, 1, 1, COMPUTE_STAGE, COMPUTE_STAGE, access, access);
        }
        let groups_x = (BLADE_WIDTH >> level).div_ceil(8);
        let groups_y = (BLADE_HEIGHT >> level).div_ceil(8);
        // SAFETY: The pipeline takes one u32. Each dispatch reads only the preceding mip.
        unsafe {
            (gpu.fns.cmd_push)(cmd, bake.pipe_layout, 0x20, 0, 4, from_ref(&level).cast());
            (gpu.fns.cmd_dispatch)(cmd, groups_x, groups_y, BLADE_BANDS);
        }
    }
    cmd_image_layout(gpu, cmd, image, 1, 5, COMPUTE_STAGE, COMPUTE_STAGE, access, SHADER_READ);
    bufs.blades_ready = true;
}

pub(super) fn raster_software(
    gpu: &Gpu,
    cmd: Handle,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
    slot: usize,
) {
    bind_compute_set(gpu, cmd, &pipes.sw_raster, pipes.sw_raster.desc_sets[slot]);
    // SAFETY: Both pipelines use the same layout. Culling writes dispatches at offsets 0 and 28.
    unsafe {
        (gpu.fns.cmd_dispatch_indirect)(cmd, bufs.queue_cnt.buffer, 0);
        cmd_buffer_barriers(
            gpu, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE,
            SHADER_READ | SHADER_WRITE, &[bufs.vis_buffer.buffer],
        );
        (gpu.fns.cmd_bind_pipe)(cmd, 1, pipes.plant_depth);
        (gpu.fns.cmd_dispatch_indirect)(cmd, bufs.queue_cnt.buffer, super::PLANT_DISPATCH);
    }
}

fn write_ts(gpu: &Gpu, cmd: Handle, pool: Handle, stage: u32, query: u32) {
    if !pool.is_null() {
        // SAFETY: `cmd` is recording and `query` is within `pool` capacity.
        unsafe { (gpu.fns.cmd_write_timestamp)(cmd, stage, pool, query); }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "standalone cull benchmark records staging uploads and timed dispatches"
)]
pub(super) fn record_and_submit_cull(
    gpu: &mut Gpu,
    pipes: &PersistentPipelines,
    bufs: &mut PersistentBuffers,
    total_work: u32,
    max_vis_clusters: u32,
    residency_bytes: u64,
    cluster_bytes: u64,
    dispatches: u32,
) -> Result<(), String> {
    let cmd = pipes.cmd;
    let groups = total_work.div_ceil(64).max(1);
    let init_queue_cnt = super::initial_queues(max_vis_clusters);
    gpu.begin_reused(cmd)?;

    if !bufs.hiz_ready {
        cmd_image_layout_range(gpu, cmd, bufs.hiz_image.image, 0, 5, TOP_OF_PIPE_STAGE, COMPUTE_STAGE, 0, SHADER_READ, 0, bufs.hiz_mips.max(1));
        bufs.hiz_ready = true;
    }
    cmd_memory_barrier(gpu, cmd, HOST_STAGE, TRANSFER_STAGE | COMPUTE_STAGE, HOST_WRITE, TRANSFER_READ | SHADER_READ);

    // SAFETY: `cmd` is recording, `query_pool` has `2 * dispatches` slots when non-null,
    // and every bound buffer/image lives until after `wait_fence`.
    unsafe {
        if cluster_bytes > 0 {
            cmd_copy_buffer(gpu, cmd, bufs.stage_clusters[0].buffer, 0, bufs.clusters.buffer, 0, cluster_bytes);
        }
        if residency_bytes > 0 {
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.residency.buffer, 0, residency_bytes, 1);
        }
        cmd_memory_barrier(gpu, cmd, TRANSFER_STAGE, COMPUTE_STAGE, TRANSFER_WRITE, SHADER_READ);
        if !pipes.query_pool.is_null() {
            (gpu.fns.cmd_reset_query)(cmd, pipes.query_pool, 0, dispatches.saturating_mul(2));
        }
        let cull_push = CullPush { pass_mode: 0 };
        bind_compute_set(gpu, cmd, &pipes.cull, pipes.cull.desc_sets[0]);
        (gpu.fns.cmd_push)(cmd, pipes.cull.pipe_layout, 0x20, 0, 4, pod_bytes(&cull_push).as_ptr().cast());
        for iter in 0..dispatches {
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.req_seen.buffer, 0, residency_bytes, 0);
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.feedback_cnt.buffer, 0, 16, 0);
            (gpu.fns.cmd_update_buffer)(cmd, bufs.queue_cnt.buffer, 0, super::QUEUE_BYTES, pod_bytes(&init_queue_cnt).as_ptr().cast());
            cmd_memory_barrier(gpu, cmd, TRANSFER_STAGE | COMPUTE_STAGE, COMPUTE_STAGE, TRANSFER_WRITE | SHADER_WRITE, SHADER_READ | SHADER_WRITE);
            write_ts(gpu, cmd, pipes.query_pool, TOP_OF_PIPE_STAGE, iter * 2);
            (gpu.fns.cmd_dispatch)(cmd, groups, 1, 1);
            write_ts(gpu, cmd, pipes.query_pool, BOTTOM_OF_PIPE_STAGE, iter * 2 + 1);
            cmd_memory_barrier(gpu, cmd, COMPUTE_STAGE, TRANSFER_STAGE | COMPUTE_STAGE, SHADER_WRITE, TRANSFER_READ | TRANSFER_WRITE | SHADER_READ | SHADER_WRITE);
        }
        cmd_copy_buffer(gpu, cmd, bufs.queue_cnt.buffer, 0, bufs.counts_readback.buffer, 0, 16);
        cmd_copy_buffer(gpu, cmd, bufs.feedback_cnt.buffer, 0, bufs.counts_readback.buffer, 16, 12);
        cmd_copy_buffer(gpu, cmd, bufs.queue_cnt.buffer, super::PLANT_DISPATCH, bufs.counts_readback.buffer, 28, 4);
        cmd_memory_barrier(gpu, cmd, TRANSFER_STAGE, HOST_STAGE, TRANSFER_WRITE, HOST_READ);
        check((gpu.fns.end_cmd)(cmd), "nanite cull end cmd")?;
    }
    submit_and_wait(gpu, cmd, pipes.fence)
}

pub(super) fn record_and_submit_full(
    gpu: &mut Gpu,
    pipes: &PersistentPipelines,
    bufs: &mut PersistentBuffers,
    p: &FullDispatchParams,
) -> Result<(), String> {
    let cmd = pipes.cmd;
    let cull_groups = p.total_work.div_ceil(64).max(1);
    let classify_x = p.width.div_ceil(8).max(1);
    let classify_y = p.height.div_ceil(8).max(1);
    let init_queue_cnt = super::initial_queues(p.max_vis_clusters);
    let gbuf_header: [u32; 4] = [p.width, p.height, 0, 0];
    let bin_counts_bytes = u64::from(p.material_count).saturating_mul(4).max(4);
    let classify_count_push = ClassifyPush {
        width: p.width,
        height: p.height,
        max_materials: p.material_count,
        bin_capacity: p.bin_capacity,
        pass_mode: 0,
    };
    let classify_scatter_push = ClassifyPush {
        width: p.width,
        height: p.height,
        max_materials: p.material_count,
        bin_capacity: p.bin_capacity,
        pass_mode: 1,
    };
    let args_push = ShadeArgsPush {
        material_count: p.material_count,
        bin_capacity: p.bin_capacity,
    };

    gpu.begin_reused(cmd)?;
    cmd_memory_barrier(
        gpu,
        cmd,
        HOST_STAGE,
        TRANSFER_STAGE | COMPUTE_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
        HOST_WRITE,
        TRANSFER_READ | UNIFORM_READ | SHADER_READ | INDEX_READ | VERTEX_ATTR_READ,
    );

    if !bufs.hiz_ready {
        cmd_image_layout_range(gpu, cmd, bufs.hiz_image.image, 0, 5, TOP_OF_PIPE_STAGE, COMPUTE_STAGE, 0, SHADER_READ, 0, bufs.hiz_mips.max(1));
        bufs.hiz_ready = true;
    }
    bake_blades(gpu, cmd, pipes, bufs);
    if let Some((off, w, h)) = p.upload_color {
        cmd_image_layout(gpu, cmd, bufs.color_image.image, 0, 7, TOP_OF_PIPE_STAGE, TRANSFER_STAGE, 0, TRANSFER_WRITE);
        cmd_copy_buffer_to_image(gpu, cmd, bufs.tex_staging.buffer, off, bufs.color_image.image, w, h);
        cmd_image_layout(gpu, cmd, bufs.color_image.image, 7, 5, TRANSFER_STAGE, FRAGMENT_STAGE | COMPUTE_STAGE, TRANSFER_WRITE, SHADER_READ);
        bufs.color_ready = true;
    }
    if let Some(off) = p.upload_normal {
        cmd_image_layout(gpu, cmd, bufs.normal_image.image, 0, 7, TOP_OF_PIPE_STAGE, TRANSFER_STAGE, 0, TRANSFER_WRITE);
        cmd_copy_buffer_to_image(gpu, cmd, bufs.tex_staging.buffer, off, bufs.normal_image.image, 1, 1);
        cmd_image_layout(gpu, cmd, bufs.normal_image.image, 7, 5, TRANSFER_STAGE, COMPUTE_STAGE, TRANSFER_WRITE, SHADER_READ);
        bufs.normal_ready = true;
    }

    // SAFETY: `cmd` is recording, `query_pool` has `5 * dispatches` slots when non-null,
    // and every bound buffer/image lives until after `wait_fence`.
    unsafe {
        if p.cluster_bytes > 0 {
            cmd_copy_buffer(gpu, cmd, bufs.stage_clusters[0].buffer, 0, bufs.clusters.buffer, 0, p.cluster_bytes);
        }
        if p.vertex_bytes > 0 {
            cmd_copy_buffer(gpu, cmd, bufs.stage_vertices[0].buffer, 0, bufs.vertices.buffer, 0, p.vertex_bytes);
        }
        if p.index_bytes > 0 {
            cmd_copy_buffer(gpu, cmd, bufs.stage_indices[0].buffer, 0, bufs.indices.buffer, 0, p.index_bytes);
        }
        if p.residency_bytes > 0 {
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.residency.buffer, 0, p.residency_bytes, 1);
        }
        cmd_memory_barrier(
            gpu,
            cmd,
            TRANSFER_STAGE,
            COMPUTE_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
            TRANSFER_WRITE,
            SHADER_READ | INDEX_READ | VERTEX_ATTR_READ,
        );
        if !pipes.query_pool.is_null() {
            (gpu.fns.cmd_reset_query)(cmd, pipes.query_pool, 0, p.dispatches.saturating_mul(5));
        }
        for iter in 0..p.dispatches {
            let qbase = iter.saturating_mul(5);
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.vis_buffer.buffer, 0, p.vis_bytes, 0);
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.bin_counts.buffer, 0, bin_counts_bytes, 0);
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.req_seen.buffer, 0, p.residency_bytes, 0);
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.feedback_cnt.buffer, 0, 16, 0);
            if pipes.hw_vis.draw_indirect_count_fn.is_none() {
                let clear_hw = u64::from(p.max_hw_draws.min(65_536)).saturating_mul(20);
                if clear_hw > 0 {
                    (gpu.fns.cmd_fill_buffer)(cmd, bufs.hw_indirect.buffer, 0, clear_hw, 0);
                }
            }
            (gpu.fns.cmd_fill_buffer)(cmd, bufs.gbuf.buffer, GBUF_HEADER_BYTES, p.gbuf_bytes.saturating_sub(GBUF_HEADER_BYTES), u32::MAX);
            (gpu.fns.cmd_update_buffer)(cmd, bufs.gbuf.buffer, 0, GBUF_HEADER_BYTES, pod_bytes(&gbuf_header).as_ptr().cast());
            (gpu.fns.cmd_update_buffer)(cmd, bufs.queue_cnt.buffer, 0, super::QUEUE_BYTES, pod_bytes(&init_queue_cnt).as_ptr().cast());
            cmd_memory_barrier(gpu, cmd, TRANSFER_STAGE | COMPUTE_STAGE, COMPUTE_STAGE | DRAW_INDIRECT_STAGE, TRANSFER_WRITE | SHADER_WRITE, SHADER_READ | SHADER_WRITE | INDIRECT_READ);

            // Stage 1: Cluster Cull
            let cull_push = CullPush { pass_mode: 0 };
            write_ts(gpu, cmd, pipes.query_pool, TOP_OF_PIPE_STAGE, qbase);
            bind_compute_set(gpu, cmd, &pipes.cull, pipes.cull.desc_sets[0]);
            (gpu.fns.cmd_push)(cmd, pipes.cull.pipe_layout, 0x20, 0, 4, pod_bytes(&cull_push).as_ptr().cast());
            (gpu.fns.cmd_dispatch)(cmd, cull_groups, 1, 1);
            cmd_memory_barrier(
                gpu,
                cmd,
                COMPUTE_STAGE,
                COMPUTE_STAGE | DRAW_INDIRECT_STAGE | VERTEX_INPUT_STAGE | VERTEX_SHADER_STAGE | FRAGMENT_STAGE,
                SHADER_WRITE,
                SHADER_READ | SHADER_WRITE | INDIRECT_READ | INDEX_READ | VERTEX_ATTR_READ,
            );
            write_ts(gpu, cmd, pipes.query_pool, BOTTOM_OF_PIPE_STAGE, qbase + 1);

            // Stage 2a: HW VisBuffer Graphics Raster (large triangles & near-plane clips)
            let full_sc = [
                0_i32,
                0,
                i32::try_from(p.width).unwrap_or(i32::MAX),
                i32::try_from(p.height).unwrap_or(i32::MAX),
            ];
            record_hw_vis_pass(
                gpu,
                cmd,
                &pipes.hw_vis,
                bufs,
                p.width,
                p.height,
                &p.view_proj,
                full_sc,
                [0.0; 4],
                p.max_hw_draws,
                0,
            );
            cmd_memory_barrier(gpu, cmd, FRAGMENT_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ | SHADER_WRITE);

            raster_software(gpu, cmd, pipes, bufs, 0);
            cmd_memory_barrier(gpu, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ);
            write_ts(gpu, cmd, pipes.query_pool, BOTTOM_OF_PIPE_STAGE, qbase + 2);

            // Stage 3a: 8x8 Tile Classify (pass 0: count per material)
            bind_compute_set(gpu, cmd, &pipes.classify, pipes.classify.desc_sets[0]);
            (gpu.fns.cmd_push)(cmd, pipes.classify.pipe_layout, 0x20, 0, 20, pod_bytes(&classify_count_push).as_ptr().cast());
            (gpu.fns.cmd_dispatch)(cmd, classify_x, classify_y, 1);
            cmd_memory_barrier(gpu, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ);

            // Stage 3b: Prefix Sum Offsets + Shade Indirect Args (single workgroup)
            bind_compute(gpu, cmd, &pipes.shade_args);
            (gpu.fns.cmd_push)(cmd, pipes.shade_args.pipe_layout, 0x20, 0, 8, pod_bytes(&args_push).as_ptr().cast());
            (gpu.fns.cmd_dispatch)(cmd, 1, 1, 1);
            cmd_memory_barrier(
                gpu,
                cmd,
                COMPUTE_STAGE,
                COMPUTE_STAGE | DRAW_INDIRECT_STAGE,
                SHADER_WRITE,
                SHADER_READ | SHADER_WRITE | INDIRECT_READ,
            );

            // Stage 3c: 8x8 Tile Classify (pass 1: scatter compact worklist)
            bind_compute_set(gpu, cmd, &pipes.classify, pipes.classify.desc_sets[0]);
            (gpu.fns.cmd_push)(cmd, pipes.classify.pipe_layout, 0x20, 0, 20, pod_bytes(&classify_scatter_push).as_ptr().cast());
            (gpu.fns.cmd_dispatch)(cmd, classify_x, classify_y, 1);
            cmd_memory_barrier(gpu, cmd, COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ);
            write_ts(gpu, cmd, pipes.query_pool, BOTTOM_OF_PIPE_STAGE, qbase + 3);

            // Stage 5: Unified Indirect 1x1 PBR Shade (material-sorted compact worklist)
            bind_compute_set(gpu, cmd, &pipes.shade, pipes.shade.desc_sets[0]);
            let push = ShadePush { material_count: p.material_count };
            (gpu.fns.cmd_push)(cmd, pipes.shade.pipe_layout, 0x20, 0, 4, pod_bytes(&push).as_ptr().cast());
            (gpu.fns.cmd_dispatch_indirect)(cmd, bufs.shade_indirect.buffer, 0);
            cmd_memory_barrier(gpu, cmd, COMPUTE_STAGE, TRANSFER_STAGE | COMPUTE_STAGE, SHADER_WRITE, TRANSFER_READ | TRANSFER_WRITE | SHADER_READ | SHADER_WRITE);
            write_ts(gpu, cmd, pipes.query_pool, BOTTOM_OF_PIPE_STAGE, qbase + 4);
        }

        cmd_copy_buffer(gpu, cmd, bufs.queue_cnt.buffer, 0, bufs.counts_readback.buffer, 0, 16);
        cmd_copy_buffer(gpu, cmd, bufs.feedback_cnt.buffer, 0, bufs.counts_readback.buffer, 16, 12);
        cmd_copy_buffer(gpu, cmd, bufs.queue_cnt.buffer, super::PLANT_DISPATCH, bufs.counts_readback.buffer, 28, 4);
        cmd_copy_buffer(gpu, cmd, bufs.bin_counts.buffer, 0, bufs.counts_readback.buffer, 32, bin_counts_bytes);
        if p.readback_gbuf {
            cmd_copy_buffer(gpu, cmd, bufs.gbuf.buffer, 0, bufs.gbuf_readback.buffer, 0, p.gbuf_bytes);
        }
        cmd_memory_barrier(gpu, cmd, TRANSFER_STAGE, HOST_STAGE, TRANSFER_WRITE, HOST_READ);
        check((gpu.fns.end_cmd)(cmd), "nanite full end cmd")?;
    }
    submit_and_wait(gpu, cmd, pipes.fence)
}

pub(super) fn read_cull_timestamps(gpu: &Gpu, query_pool: Handle, dispatches: u32) -> (f64, f64) {
    let raw = fetch_queries(gpu, query_pool, dispatches.saturating_mul(2));
    if raw.is_empty() {
        return (0.0, 0.0);
    }
    let period_ns = f64::from(gpu.timestamp_period);
    let (mut sum_ms, mut valid) = (0.0_f64, 0_u32);
    for pair in raw.chunks_exact(2) {
        let ms = u64_to_f64(tick_delta(pair[0], pair[1], gpu.timestamp_bits)) * period_ns / 1_000_000.0;
        if ms.is_finite() && ms >= 0.0 {
            sum_ms += ms;
            valid = valid.saturating_add(1);
        }
    }
    let cull_ms = if valid > 0 { sum_ms / f64::from(valid) } else { 0.0 };
    let total_delta = raw
        .first()
        .zip(raw.last())
        .map_or(0, |(&a, &b)| tick_delta(a, b, gpu.timestamp_bits));
    let total_ms = u64_to_f64(total_delta) * period_ns / 1_000_000.0;
    (cull_ms, if total_ms.is_finite() && total_ms >= 0.0 { total_ms } else { sum_ms })
}

pub(super) fn read_full_timestamps(gpu: &Gpu, query_pool: Handle, dispatches: u32) -> FullTimings {
    let raw = fetch_queries(gpu, query_pool, dispatches.saturating_mul(5));
    if raw.is_empty() {
        return FullTimings {
            cull_ms: 0.0,
            sw_raster_ms: 0.0,
            classify_ms: 0.0,
            shade_ms: 0.0,
            total_gpu_ms: 0.0,
        };
    }
    let period_ns = f64::from(gpu.timestamp_period);
    let to_ms = |a: u64, b: u64| -> f64 {
        let ms = u64_to_f64(tick_delta(a, b, gpu.timestamp_bits)) * period_ns / 1_000_000.0;
        if ms.is_finite() && ms >= 0.0 { ms } else { 0.0 }
    };
    let mut sums = [0.0_f64; 5];
    let mut valid = 0_u32;
    for chunk in raw.chunks_exact(5) {
        sums[0] += to_ms(chunk[0], chunk[1]);
        sums[1] += to_ms(chunk[1], chunk[2]);
        sums[2] += to_ms(chunk[2], chunk[3]);
        sums[3] += to_ms(chunk[3], chunk[4]);
        sums[4] += to_ms(chunk[0], chunk[4]);
        valid = valid.saturating_add(1);
    }
    let denom = if valid > 0 { f64::from(valid) } else { 1.0 };
    FullTimings {
        cull_ms: sums[0] / denom,
        sw_raster_ms: sums[1] / denom,
        classify_ms: sums[2] / denom,
        shade_ms: sums[3] / denom,
        total_gpu_ms: sums[4] / denom,
    }
}

fn fetch_queries(gpu: &Gpu, query_pool: Handle, count: u32) -> Vec<u64> {
    if query_pool.is_null() || gpu.timestamp_period <= 0.0 || count == 0 {
        return Vec::new();
    }
    let len = usize::try_from(count).unwrap_or(0);
    if len == 0 {
        return Vec::new();
    }
    let mut raw = vec![0_u64; len];
    // SAFETY: `raw` holds `len` `u64` entries and the fence for `query_pool` has completed.
    let status = unsafe {
        (gpu.fns.get_query_results)(
            gpu.device,
            query_pool,
            0,
            count,
            size_of_val(raw.as_slice()),
            raw.as_mut_ptr().cast(),
            8,
            0x1 | 0x2,
        )
    };
    if status == 0 { raw } else { Vec::new() }
}
