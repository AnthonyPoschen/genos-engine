//! Persistent Vulkan compute pipelines and descriptor sets for [`super::NanitePass`].

use std::ffi::c_void;
use std::ptr::{from_ref, null, null_mut};

use super::super::particle_pass::{create_pipe_layout, destroy_pipe, write_storage_bindings_from};
use super::super::{check, Gpu, Handle};
use super::buffers::PersistentBuffers;
use super::vk_ops::{write_sampler_binding, write_ubo_binding};
use crate::nanite_raster::CLUSTER_SW_RASTER_SPV;
use crate::nanite_vis::{CLUSTER_CULL_SPV, VIS_CLASSIFY_SPV, VIS_SHADE_SPV};

static NANITE_SHADE_ARGS_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/nanite_shade_args.comp.spv"));

const COMPUTE_SHADER_STAGE: u32 = 0x20;
const DESC_COMBINED_SAMPLER: u32 = 1;
const DESC_UNIFORM_BUFFER: u32 = 6;
const DESC_STORAGE_BUFFER: u32 = 7;

#[repr(C)]
struct BindingDesc {
    binding: u32,
    kind: u32,
    count: u32,
    stages: u32,
    samplers: *const c_void,
}

pub(super) struct ComputeStage {
    pub(super) desc_layout: Handle,
    pub(super) pipe_layout: Handle,
    pub(super) pipeline: Handle,
    pub(super) desc_pool: Handle,
    pub(super) desc_set: Handle,
}

impl Default for ComputeStage {
    fn default() -> Self {
        Self {
            desc_layout: null_mut(),
            pipe_layout: null_mut(),
            pipeline: null_mut(),
            desc_pool: null_mut(),
            desc_set: null_mut(),
        }
    }
}

impl ComputeStage {
    pub(super) fn destroy(&mut self, gpu: &Gpu) {
        destroy_pipe(
            gpu,
            null_mut(),
            self.pipeline,
            self.pipe_layout,
            self.desc_pool,
            self.desc_layout,
        );
        *self = Self::default();
    }
}

pub(super) struct PersistentPipelines {
    pub(super) cull: ComputeStage,
    pub(super) sw_raster: ComputeStage,
    pub(super) classify: ComputeStage,
    pub(super) shade_args: ComputeStage,
    pub(super) shade: ComputeStage,
    pub(super) cmd_pool: Handle,
    pub(super) cmd: Handle,
    pub(super) fence: Handle,
    pub(super) query_pool: Handle,
    pub(super) query_capacity: u32,
}

impl Default for PersistentPipelines {
    fn default() -> Self {
        Self {
            cull: ComputeStage::default(),
            sw_raster: ComputeStage::default(),
            classify: ComputeStage::default(),
            shade_args: ComputeStage::default(),
            shade: ComputeStage::default(),
            cmd_pool: null_mut(),
            cmd: null_mut(),
            fence: null_mut(),
            query_pool: null_mut(),
            query_capacity: 0,
        }
    }
}

impl PersistentPipelines {
    pub(super) fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: All submitted commands on `self.cmd` completed before teardown.
        unsafe {
            if !self.query_pool.is_null() {
                (gpu.fns.destroy_query_pool)(gpu.device, self.query_pool, null());
            }
            if !self.fence.is_null() {
                (gpu.fns.destroy_fence)(gpu.device, self.fence, null());
            }
            if !self.cmd_pool.is_null() {
                (gpu.fns.destroy_pool)(gpu.device, self.cmd_pool, null());
            }
        }
        self.cull.destroy(gpu);
        self.sw_raster.destroy(gpu);
        self.classify.destroy(gpu);
        self.shade_args.destroy(gpu);
        self.shade.destroy(gpu);
        *self = Self::default();
    }
}

fn binding(idx: u32, kind: u32) -> BindingDesc {
    BindingDesc {
        binding: idx,
        kind,
        count: 1,
        stages: COMPUTE_SHADER_STAGE,
        samplers: null(),
    }
}

fn build_stage(
    gpu: &Gpu,
    bindings: &[BindingDesc],
    push_bytes: u32,
    spv: &[u8],
    label: &str,
) -> Result<ComputeStage, String> {
    #[repr(C)]
    struct SetLayoutInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        count: u32,
        bindings: *const BindingDesc,
    }
    #[repr(C)]
    struct PoolSize {
        kind: u32,
        count: u32,
    }
    #[repr(C)]
    struct PoolInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        max_sets: u32,
        size_count: u32,
        sizes: *const PoolSize,
    }
    #[repr(C)]
    struct AllocInfo {
        s_type: i32,
        next: *const c_void,
        pool: Handle,
        count: u32,
        layouts: *const Handle,
    }

    let mut stage = ComputeStage::default();
    let count = u32::try_from(bindings.len()).map_err(|_| format!("{label}: binding overflow"))?;
    let layout_info = SetLayoutInfo {
        s_type: 32,
        next: null(),
        flags: 0,
        count,
        bindings: bindings.as_ptr(),
    };
    // SAFETY: `layout_info` is a valid `VkDescriptorSetLayoutCreateInfo` referencing `bindings`.
    unsafe {
        check(
            (gpu.fns.create_desc_layout)(
                gpu.device,
                from_ref(&layout_info).cast(),
                null(),
                &mut stage.desc_layout,
            ),
            label,
        )?;
    }

    let push_stages = if push_bytes > 0 { COMPUTE_SHADER_STAGE } else { 0 };
    stage.pipe_layout = create_pipe_layout(gpu, stage.desc_layout, push_bytes, push_stages)?;
    stage.pipeline = gpu.make_compute_pipe(spv, stage.pipe_layout, label)?;

    let mut ubo_cnt = 0_u32;
    let mut ssbo_cnt = 0_u32;
    let mut samp_cnt = 0_u32;
    for b in bindings {
        match b.kind {
            DESC_UNIFORM_BUFFER => ubo_cnt = ubo_cnt.saturating_add(1),
            DESC_STORAGE_BUFFER => ssbo_cnt = ssbo_cnt.saturating_add(1),
            DESC_COMBINED_SAMPLER => samp_cnt = samp_cnt.saturating_add(1),
            _ => {}
        }
    }
    let mut sizes = Vec::with_capacity(3);
    if ubo_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_UNIFORM_BUFFER, count: ubo_cnt });
    }
    if ssbo_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_STORAGE_BUFFER, count: ssbo_cnt });
    }
    if samp_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_COMBINED_SAMPLER, count: samp_cnt });
    }
    let size_count = u32::try_from(sizes.len()).unwrap_or(0);
    let pool_info = PoolInfo {
        s_type: 33,
        next: null(),
        flags: 0,
        max_sets: 1,
        size_count,
        sizes: sizes.as_ptr(),
    };
    // SAFETY: `pool_info` and `alloc_info` follow Vulkan 1.0 descriptor pool/set ABI.
    unsafe {
        check(
            (gpu.fns.create_desc_pool)(
                gpu.device,
                from_ref(&pool_info).cast(),
                null(),
                &mut stage.desc_pool,
            ),
            label,
        )?;
        let alloc_info = AllocInfo {
            s_type: 34,
            next: null(),
            pool: stage.desc_pool,
            count: 1,
            layouts: from_ref(&stage.desc_layout),
        };
        check(
            (gpu.fns.alloc_desc)(gpu.device, from_ref(&alloc_info).cast(), &mut stage.desc_set),
            label,
        )?;
    }
    Ok(stage)
}

pub(super) fn ensure_cmd_and_cull(
    gpu: &Gpu,
    pipes: &mut PersistentPipelines,
) -> Result<(), String> {
    if pipes.cmd_pool.is_null() {
        #[repr(C)]
        struct CmdPoolInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
            queue_family: u32,
        }
        #[repr(C)]
        struct CmdAllocInfo {
            s_type: i32,
            next: *const c_void,
            pool: Handle,
            level: u32,
            count: u32,
        }
        #[repr(C)]
        struct FenceInfo {
            s_type: i32,
            next: *const c_void,
            flags: u32,
        }
        let pool_info = CmdPoolInfo {
            s_type: 39,
            next: null(),
            flags: 0x2,
            queue_family: gpu.queue_family,
        };
        let fence_info = FenceInfo { s_type: 8, next: null(), flags: 0 };
        // SAFETY: Command pool, buffer, and fence creation follow Vulkan 1.0 ABI.
        unsafe {
            check(
                (gpu.fns.create_pool)(gpu.device, from_ref(&pool_info).cast(), null(), &mut pipes.cmd_pool),
                "nanite cmd pool",
            )?;
            let alloc = CmdAllocInfo {
                s_type: 40,
                next: null(),
                pool: pipes.cmd_pool,
                level: 0,
                count: 1,
            };
            check(
                (gpu.fns.alloc_cmd)(gpu.device, from_ref(&alloc).cast(), &mut pipes.cmd),
                "nanite cmd buffer",
            )?;
            check(
                (gpu.fns.create_fence)(gpu.device, from_ref(&fence_info).cast(), null(), &mut pipes.fence),
                "nanite fence",
            )?;
        }
    }

    if pipes.cull.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_UNIFORM_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
            binding(2, DESC_STORAGE_BUFFER),
            binding(3, DESC_STORAGE_BUFFER),
            binding(4, DESC_STORAGE_BUFFER),
            binding(5, DESC_STORAGE_BUFFER),
            binding(6, DESC_STORAGE_BUFFER),
            binding(7, DESC_STORAGE_BUFFER),
            binding(8, DESC_STORAGE_BUFFER),
            binding(9, DESC_COMBINED_SAMPLER),
            binding(10, DESC_STORAGE_BUFFER),
        ];
        pipes.cull = build_stage(gpu, &bindings, 0, CLUSTER_CULL_SPV, "nanite cluster cull")?;
    }
    Ok(())
}

pub(super) fn ensure_full_pipelines(
    gpu: &Gpu,
    pipes: &mut PersistentPipelines,
) -> Result<(), String> {
    ensure_cmd_and_cull(gpu, pipes)?;
    if pipes.sw_raster.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_UNIFORM_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
            binding(2, DESC_STORAGE_BUFFER),
            binding(3, DESC_STORAGE_BUFFER),
            binding(4, DESC_STORAGE_BUFFER),
            binding(5, DESC_STORAGE_BUFFER),
            binding(6, DESC_STORAGE_BUFFER),
        ];
        pipes.sw_raster = build_stage(gpu, &bindings, 0, CLUSTER_SW_RASTER_SPV, "nanite sw raster")?;
    }
    if pipes.classify.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_STORAGE_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
            binding(2, DESC_STORAGE_BUFFER),
            binding(3, DESC_STORAGE_BUFFER),
        ];
        pipes.classify = build_stage(gpu, &bindings, 20, VIS_CLASSIFY_SPV, "nanite vis classify")?;
    }
    if pipes.shade_args.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_STORAGE_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
        ];
        pipes.shade_args =
            build_stage(gpu, &bindings, 8, NANITE_SHADE_ARGS_SPV, "nanite shade args")?;
    }
    if pipes.shade.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_STORAGE_BUFFER),
            binding(1, DESC_UNIFORM_BUFFER),
            binding(2, DESC_STORAGE_BUFFER),
            binding(3, DESC_STORAGE_BUFFER),
            binding(4, DESC_STORAGE_BUFFER),
            binding(5, DESC_STORAGE_BUFFER),
            binding(6, DESC_STORAGE_BUFFER),
            binding(7, DESC_STORAGE_BUFFER),
            binding(8, DESC_STORAGE_BUFFER),
            binding(9, DESC_STORAGE_BUFFER),
            binding(10, DESC_COMBINED_SAMPLER),
            binding(11, DESC_COMBINED_SAMPLER),
        ];
        pipes.shade = build_stage(gpu, &bindings, 4, VIS_SHADE_SPV, "nanite vis shade")?;
    }
    Ok(())
}

pub(super) fn ensure_query_pool(
    gpu: &mut Gpu,
    pipes: &mut PersistentPipelines,
    needed: u32,
) -> Result<(), String> {
    if gpu.timestamp_period <= 0.0 || needed == 0 {
        return Ok(());
    }
    if !pipes.query_pool.is_null() && pipes.query_capacity >= needed {
        return Ok(());
    }
    if !pipes.query_pool.is_null() {
        // SAFETY: Previous GPU submission has completed via `wait_fence`.
        unsafe {
            (gpu.fns.destroy_query_pool)(gpu.device, pipes.query_pool, null());
        }
        pipes.query_pool = null_mut();
        pipes.query_capacity = 0;
    }
    pipes.query_pool = gpu.make_query_pool_n(needed)?;
    pipes.query_capacity = needed;
    Ok(())
}

pub(super) fn update_cull_descriptors(
    gpu: &Gpu,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
) -> Result<(), String> {
    write_ubo_binding(gpu, pipes.cull.desc_set, 0, bufs.cull_ubo.buffer);
    write_storage_bindings_from(
        gpu,
        pipes.cull.desc_set,
        1,
        &[
            bufs.clusters.buffer,
            bufs.residency.buffer,
            bufs.req_seen.buffer,
            bufs.requests.buffer,
            bufs.feedback_cnt.buffer,
            bufs.hw_indirect.buffer,
            bufs.sw_queue.buffer,
            bufs.queue_cnt.buffer,
        ],
    )?;
    write_sampler_binding(gpu, pipes.cull.desc_set, 9, bufs.sampler, bufs.hiz_image.view);
    write_storage_bindings_from(gpu, pipes.cull.desc_set, 10, &[bufs.instances.buffer])
}

pub(super) fn update_full_descriptors(
    gpu: &Gpu,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
) -> Result<(), String> {
    update_full_descriptors_with_gbuf(gpu, pipes, bufs, bufs.gbuf.buffer)
}

pub(super) fn update_full_descriptors_with_gbuf(
    gpu: &Gpu,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
    gbuf_buffer: Handle,
) -> Result<(), String> {
    update_cull_descriptors(gpu, pipes, bufs)?;

    write_ubo_binding(gpu, pipes.sw_raster.desc_set, 0, bufs.sw_ubo.buffer);
    write_storage_bindings_from(
        gpu,
        pipes.sw_raster.desc_set,
        1,
        &[
            bufs.clusters.buffer,
            bufs.sw_queue.buffer,
            bufs.vertices.buffer,
            bufs.indices.buffer,
            bufs.vis_buffer.buffer,
            bufs.instances.buffer,
        ],
    )?;

    write_storage_bindings_from(
        gpu,
        pipes.classify.desc_set,
        0,
        &[
            bufs.vis_buffer.buffer,
            bufs.clusters.buffer,
            bufs.bin_counts.buffer,
            bufs.bin_pixels.buffer,
        ],
    )?;

    write_storage_bindings_from(
        gpu,
        pipes.shade_args.desc_set,
        0,
        &[bufs.bin_counts.buffer, bufs.shade_indirect.buffer],
    )?;

    write_storage_bindings_from(gpu, pipes.shade.desc_set, 0, &[bufs.vis_buffer.buffer])?;
    write_ubo_binding(gpu, pipes.shade.desc_set, 1, bufs.shade_ubo.buffer);
    write_storage_bindings_from(
        gpu,
        pipes.shade.desc_set,
        2,
        &[
            bufs.clusters.buffer,
            bufs.vertices.buffer,
            bufs.indices.buffer,
            bufs.bin_counts.buffer,
            bufs.bin_pixels.buffer,
            gbuf_buffer,
            bufs.instances.buffer,
            bufs.materials.buffer,
        ],
    )?;
    write_sampler_binding(gpu, pipes.shade.desc_set, 10, bufs.sampler, bufs.color_image.view);
    write_sampler_binding(gpu, pipes.shade.desc_set, 11, bufs.sampler, bufs.normal_image.view);
    Ok(())
}
