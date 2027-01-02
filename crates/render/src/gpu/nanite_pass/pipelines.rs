//! Persistent Vulkan compute & graphics pipelines and descriptor sets for [`super::NanitePass`].

use std::ffi::c_void;
use std::ptr::{from_ref, null, null_mut};

use super::super::particle_pass::{create_pipe_layout, destroy_pipe, write_storage_bindings_from};
use super::super::{check, Gpu, Handle};
use super::buffers::PersistentBuffers;
use super::graphics::{
    ensure_depth_resolve_pipeline, ensure_hw_vis_pipeline, update_depth_resolve_descriptors,
    update_hiz_descriptors, update_hw_vis_descriptors, DepthResolveStage, HwVisStage,
};
use super::vk_ops::{write_sampler_binding, write_sampler_binding_layout, write_ubo_binding};
use crate::nanite_raster::{CLUSTER_SW_RASTER_SPV, CLUSTER_VOXEL_RASTER_SPV};
use crate::nanite_vis::{
    CLUSTER_CULL_SPV, NANITE_VIS_TO_HIZ_SPV, SCENE_HIZ_SPV, VIS_CLASSIFY_SPV, VIS_SHADE_SPV,
};

static NANITE_SHADE_ARGS_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/nanite_shade_args.comp.spv"));
static NANITE_POST_ARGS_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/nanite_post_args.comp.spv"));

fn vis_shade_spv() -> &'static [u8] {
    #[cfg(feature = "knockout")]
    {
        if !crate::gate::guard(crate::gate::NORMAL_DISTANCE) {
            return include_bytes!(concat!(env!("OUT_DIR"), "/vis_shade_NORMAL_DISTANCE.comp.spv"));
        }
        if !crate::gate::guard(crate::gate::NORMAL_ORIENTATION) {
            return include_bytes!(concat!(
                env!("OUT_DIR"),
                "/vis_shade_NORMAL_ORIENTATION.comp.spv"
            ));
        }
    }
    VIS_SHADE_SPV
}

const COMPUTE_SHADER_STAGE: u32 = 0x20;
const DESC_COMBINED_SAMPLER: u32 = 1;
const DESC_STORAGE_IMAGE: u32 = 3;
const DESC_UNIFORM_BUFFER: u32 = 6;
const DESC_STORAGE_BUFFER: u32 = 7;
const MAX_HIZ_REDUCE_SETS: u32 = 16;

#[repr(C)]
struct BindingDesc {
    binding: u32,
    kind: u32,
    count: u32,
    stages: u32,
    samplers: *const c_void,
}

pub(super) struct AtlasBinding {
    pub(super) color_view: Handle,
    pub(super) color_layout: u32,
    pub(super) normal_view: Handle,
    pub(super) normal_layout: u32,
    pub(super) sampler: Handle,
}

pub(super) struct ComputeStage {
    pub(super) desc_layout: Handle,
    pub(super) pipe_layout: Handle,
    pub(super) pipeline: Handle,
    pub(super) desc_pool: Handle,
    pub(super) desc_set: Handle,
    pub(super) desc_sets: [Handle; 2],
}

impl Default for ComputeStage {
    fn default() -> Self {
        Self {
            desc_layout: null_mut(),
            pipe_layout: null_mut(),
            pipeline: null_mut(),
            desc_pool: null_mut(),
            desc_set: null_mut(),
            desc_sets: [null_mut(); 2],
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
    pub(super) post_args: ComputeStage,
    pub(super) sw_raster: ComputeStage,
    pub(super) plant_depth: Handle,
    pub(super) voxel_raster: ComputeStage,
    pub(super) classify: ComputeStage,
    pub(super) shade_args: ComputeStage,
    pub(super) shade: ComputeStage,
    pub(super) blade_bake: ComputeStage,
    pub(super) vis_to_hiz: ComputeStage,
    pub(super) hiz_reduce: ComputeStage,
    pub(super) hiz_reduce_sets: Vec<Handle>,
    pub(super) hw_vis: HwVisStage,
    pub(super) depth_resolve: DepthResolveStage,
    pub(super) cmd_pool: Handle,
    pub(super) cmd: Handle,
    pub(super) fence: Handle,
    pub(super) query_pool: Handle,
    pub(super) query_capacity: u32,
    pub(super) live_query_pool: Handle,
}

impl Default for PersistentPipelines {
    fn default() -> Self {
        Self {
            cull: ComputeStage::default(),
            post_args: ComputeStage::default(),
            sw_raster: ComputeStage::default(),
            plant_depth: null_mut(),
            voxel_raster: ComputeStage::default(),
            classify: ComputeStage::default(),
            shade_args: ComputeStage::default(),
            shade: ComputeStage::default(),
            blade_bake: ComputeStage::default(),
            vis_to_hiz: ComputeStage::default(),
            hiz_reduce: ComputeStage::default(),
            hiz_reduce_sets: Vec::new(),
            hw_vis: HwVisStage::default(),
            depth_resolve: DepthResolveStage::default(),
            cmd_pool: null_mut(),
            cmd: null_mut(),
            fence: null_mut(),
            query_pool: null_mut(),
            query_capacity: 0,
            live_query_pool: null_mut(),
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
            if !self.live_query_pool.is_null() {
                (gpu.fns.destroy_query_pool)(gpu.device, self.live_query_pool, null());
            }
            if !self.fence.is_null() {
                (gpu.fns.destroy_fence)(gpu.device, self.fence, null());
            }
            if !self.cmd_pool.is_null() {
                (gpu.fns.destroy_pool)(gpu.device, self.cmd_pool, null());
            }
        }
        self.hiz_reduce_sets.clear();
        self.hw_vis.destroy(gpu);
        self.depth_resolve.destroy(gpu);
        self.cull.destroy(gpu);
        self.post_args.destroy(gpu);
        destroy_pipe(gpu, null_mut(), self.plant_depth, null_mut(), null_mut(), null_mut());
        self.sw_raster.destroy(gpu);
        self.voxel_raster.destroy(gpu);
        self.classify.destroy(gpu);
        self.shade_args.destroy(gpu);
        self.shade.destroy(gpu);
        self.blade_bake.destroy(gpu);
        self.vis_to_hiz.destroy(gpu);
        self.hiz_reduce.destroy(gpu);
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

fn build_stage_n(
    gpu: &Gpu,
    bindings: &[BindingDesc],
    push_bytes: u32,
    spv: &[u8],
    set_count: u32,
    label: &str,
) -> Result<(ComputeStage, Vec<Handle>), String> {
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

    let sets_n = set_count.max(1);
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

    let (mut ubo_cnt, mut ssbo_cnt, mut samp_cnt, mut img_cnt) = (0_u32, 0_u32, 0_u32, 0_u32);
    for b in bindings {
        match b.kind {
            DESC_UNIFORM_BUFFER => ubo_cnt = ubo_cnt.saturating_add(1),
            DESC_STORAGE_BUFFER => ssbo_cnt = ssbo_cnt.saturating_add(1),
            DESC_COMBINED_SAMPLER => samp_cnt = samp_cnt.saturating_add(1),
            DESC_STORAGE_IMAGE => img_cnt = img_cnt.saturating_add(1),
            _ => {}
        }
    }
    let mut sizes = Vec::with_capacity(4);
    if ubo_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_UNIFORM_BUFFER, count: ubo_cnt.saturating_mul(sets_n) });
    }
    if ssbo_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_STORAGE_BUFFER, count: ssbo_cnt.saturating_mul(sets_n) });
    }
    if samp_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_COMBINED_SAMPLER, count: samp_cnt.saturating_mul(sets_n) });
    }
    if img_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_STORAGE_IMAGE, count: img_cnt.saturating_mul(sets_n) });
    }
    let size_count = u32::try_from(sizes.len()).unwrap_or(0);
    let pool_info = PoolInfo {
        s_type: 33,
        next: null(),
        flags: 0,
        max_sets: sets_n,
        size_count,
        sizes: sizes.as_ptr(),
    };
    let layouts = vec![stage.desc_layout; usize::try_from(sets_n).unwrap_or(1)];
    let mut out_sets = vec![null_mut(); layouts.len()];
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
            count: sets_n,
            layouts: layouts.as_ptr(),
        };
        check(
            (gpu.fns.alloc_desc)(gpu.device, from_ref(&alloc_info).cast(), out_sets.as_mut_ptr()),
            label,
        )?;
    }
    stage.desc_set = out_sets.first().copied().unwrap_or(null_mut());
    stage.desc_sets = [
        stage.desc_set,
        out_sets.get(1).copied().unwrap_or(stage.desc_set),
    ];
    Ok((stage, out_sets))
}

fn build_stage(
    gpu: &Gpu,
    bindings: &[BindingDesc],
    push_bytes: u32,
    spv: &[u8],
    label: &str,
) -> Result<ComputeStage, String> {
    let (stage, _) = build_stage_n(gpu, bindings, push_bytes, spv, 1, label)?;
    Ok(stage)
}

pub(super) fn ensure_cmd_and_cull(
    gpu: &Gpu,
    pipes: &mut PersistentPipelines,
) -> Result<(), String> {
    if pipes.cmd_pool.is_null() {
        #[repr(C)]
        struct CmdPoolInfo { s_type: i32, next: *const c_void, flags: u32, queue_family: u32 }
        #[repr(C)]
        struct CmdAllocInfo { s_type: i32, next: *const c_void, pool: Handle, level: u32, count: u32 }
        #[repr(C)]
        struct FenceInfo { s_type: i32, next: *const c_void, flags: u32 }
        let pool_info = CmdPoolInfo { s_type: 39, next: null(), flags: 0x2, queue_family: gpu.queue_family };
        let fence_info = FenceInfo { s_type: 8, next: null(), flags: 0 };
        // SAFETY: Command pool, buffer, and fence creation follow Vulkan 1.0 ABI.
        unsafe {
            check((gpu.fns.create_pool)(gpu.device, from_ref(&pool_info).cast(), null(), &mut pipes.cmd_pool), "nanite cmd pool")?;
            let alloc = CmdAllocInfo { s_type: 40, next: null(), pool: pipes.cmd_pool, level: 0, count: 1 };
            check((gpu.fns.alloc_cmd)(gpu.device, from_ref(&alloc).cast(), &mut pipes.cmd), "nanite cmd buffer")?;
            check((gpu.fns.create_fence)(gpu.device, from_ref(&fence_info).cast(), null(), &mut pipes.fence), "nanite fence")?;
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
            binding(11, DESC_STORAGE_BUFFER),
            binding(12, DESC_STORAGE_BUFFER),
            binding(13, DESC_STORAGE_BUFFER),
            binding(14, DESC_STORAGE_BUFFER),
            binding(15, DESC_STORAGE_BUFFER),
        ];
        let (stage, _) = build_stage_n(gpu, &bindings, 4, CLUSTER_CULL_SPV, 2, "nanite cluster cull")?;
        pipes.cull = stage;
    }
    if pipes.post_args.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_STORAGE_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
        ];
        pipes.post_args = build_stage(gpu, &bindings, 0, NANITE_POST_ARGS_SPV, "nanite post args")?;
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
            binding(7, DESC_STORAGE_BUFFER),
            binding(8, DESC_STORAGE_BUFFER),
            binding(9, DESC_STORAGE_BUFFER),
            binding(10, DESC_STORAGE_BUFFER),
            binding(11, DESC_UNIFORM_BUFFER),
            binding(12, DESC_STORAGE_BUFFER),
            binding(13, DESC_COMBINED_SAMPLER),
        ];
        let (stage, _) = build_stage_n(gpu, &bindings, 0, CLUSTER_SW_RASTER_SPV, 2, "nanite sw raster")?;
        pipes.sw_raster = stage;
    }
    if pipes.plant_depth.is_null() {
        pipes.plant_depth = gpu.make_compute_pipe(
            include_bytes!(concat!(env!("OUT_DIR"), "/cluster_plant_depth.comp.spv")),
            pipes.sw_raster.pipe_layout,
            "nanite plant depth",
        )?;
    }
    if pipes.voxel_raster.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_UNIFORM_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
            binding(2, DESC_STORAGE_BUFFER),
            binding(3, DESC_STORAGE_BUFFER),
            binding(4, DESC_STORAGE_BUFFER),
            binding(5, DESC_STORAGE_BUFFER),
            binding(6, DESC_STORAGE_BUFFER),
            binding(7, DESC_STORAGE_BUFFER),
        ];
        let (stage, _) = build_stage_n(gpu, &bindings, 0, CLUSTER_VOXEL_RASTER_SPV, 2, "nanite voxel raster")?;
        pipes.voxel_raster = stage;
    }
    if pipes.classify.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_STORAGE_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
            binding(2, DESC_STORAGE_BUFFER),
            binding(3, DESC_STORAGE_BUFFER),
            binding(4, DESC_STORAGE_BUFFER),
            binding(5, DESC_STORAGE_BUFFER),
            binding(6, DESC_STORAGE_BUFFER),
        ];
        let (stage, _) = build_stage_n(gpu, &bindings, 20, VIS_CLASSIFY_SPV, 2, "nanite vis classify")?;
        pipes.classify = stage;
    }
    if pipes.shade_args.pipeline.is_null() {
        let bindings = [
            binding(0, DESC_STORAGE_BUFFER),
            binding(1, DESC_STORAGE_BUFFER),
            binding(2, DESC_STORAGE_BUFFER),
            binding(3, DESC_STORAGE_BUFFER),
        ];
        pipes.shade_args = build_stage(gpu, &bindings, 8, NANITE_SHADE_ARGS_SPV, "nanite shade args")?;
    }
    if pipes.blade_bake.pipeline.is_null() {
        let spv = include_bytes!(concat!(env!("OUT_DIR"), "/blade_templates.comp.spv"));
        pipes.blade_bake = build_stage(gpu, &[binding(0, DESC_STORAGE_IMAGE)], 4, spv, "nanite blade templates")?;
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
            binding(12, DESC_STORAGE_BUFFER),
            binding(13, DESC_STORAGE_BUFFER),
            binding(14, DESC_STORAGE_BUFFER),
            binding(15, DESC_STORAGE_BUFFER),
            binding(16, DESC_STORAGE_BUFFER),
            binding(17, DESC_STORAGE_BUFFER),
            binding(18, DESC_STORAGE_BUFFER),
            binding(19, DESC_COMBINED_SAMPLER),
        ];
        let (stage, _) = build_stage_n(gpu, &bindings, 4, vis_shade_spv(), 2, "nanite vis shade")?;
        pipes.shade = stage;
    }
    if pipes.vis_to_hiz.pipeline.is_null() {
        let bindings = [binding(0, DESC_STORAGE_BUFFER), binding(1, DESC_STORAGE_IMAGE)];
        pipes.vis_to_hiz = build_stage(gpu, &bindings, 8, NANITE_VIS_TO_HIZ_SPV, "nanite vis to hiz")?;
    }
    if pipes.hiz_reduce.pipeline.is_null() {
        let bindings = [binding(0, DESC_COMBINED_SAMPLER), binding(1, DESC_STORAGE_IMAGE)];
        let (stage, sets) = build_stage_n(
            gpu,
            &bindings,
            16,
            SCENE_HIZ_SPV,
            MAX_HIZ_REDUCE_SETS,
            "nanite hiz reduce",
        )?;
        pipes.hiz_reduce = stage;
        pipes.hiz_reduce_sets = sets;
    }
    ensure_hw_vis_pipeline(gpu, &mut pipes.hw_vis)?;
    ensure_depth_resolve_pipeline(gpu, &mut pipes.depth_resolve)?;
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
    slot: usize,
) -> Result<(), String> {
    let flight = slot & 1;
    let set = pipes.cull.desc_sets[flight];
    write_ubo_binding(gpu, set, 0, bufs.cull_ubo.buffer);
    write_storage_bindings_from(
        gpu,
        set,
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
    write_sampler_binding(gpu, set, 9, bufs.sampler, bufs.hiz_image.view);
    write_storage_bindings_from(
        gpu,
        set,
        10,
        &[
            bufs.instances[flight].buffer,
            bufs.candidates[flight].buffer,
            bufs.visible_clusters.buffer,
            bufs.dyn_spheres[flight].buffer,
            bufs.post_candidates.buffer,
            bufs.post_dispatch.buffer,
        ],
    )
}

pub(super) fn update_full_descriptors(
    gpu: &Gpu,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
) -> Result<(), String> {
    let atlas = AtlasBinding {
        color_view: bufs.color_image.view,
        color_layout: 5,
        normal_view: bufs.normal_image.view,
        normal_layout: 5,
        sampler: bufs.sampler,
    };
    update_shared_descriptors(gpu, pipes, bufs)?;
    update_flight_skin_descriptors(
        gpu,
        pipes,
        bufs,
        bufs.gbuf.buffer,
        &atlas,
        0,
        bufs.dummy_skin.buffer,
        bufs.dummy_skin.buffer,
    )
}

pub(super) fn update_shared_descriptors(
    gpu: &Gpu,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
) -> Result<(), String> {
    update_depth_resolve_descriptors(gpu, &pipes.depth_resolve, bufs)?;
    update_hiz_descriptors(gpu, pipes, bufs)?;

    write_storage_bindings_from(
        gpu,
        pipes.post_args.desc_set,
        0,
        &[bufs.queue_cnt.buffer, bufs.post_dispatch.buffer],
    )?;

    write_storage_bindings_from(
        gpu,
        pipes.shade_args.desc_set,
        0,
        &[
            bufs.bin_counts.buffer,
            bufs.shade_indirect.buffer,
            bufs.bin_offsets.buffer,
            bufs.bin_cursors.buffer,
        ],
    )
}

#[allow(
    clippy::too_many_arguments,
    reason = "per-flight Nanite descriptor update binds G-buffer, atlas, and flight buffers"
)]
pub(super) fn update_flight_skin_descriptors(
    gpu: &Gpu,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
    gbuf_buffer: Handle,
    atlas: &AtlasBinding,
    slot: usize,
    skin_bones: Handle,
    skin_transforms: Handle,
) -> Result<(), String> {
    let flight = slot & 1;
    update_cull_descriptors(gpu, pipes, bufs, flight)?;
    update_hw_vis_descriptors(gpu, &pipes.hw_vis, bufs, atlas, flight, skin_bones, skin_transforms)?;

    if !bufs.voxel_ubo.buffer.is_null()
        && !bufs.voxel_bricks[flight].buffer.is_null()
        && !bufs.bone_matrices[flight].buffer.is_null()
    {
        let voxel_set = pipes.voxel_raster.desc_sets[flight];
        write_ubo_binding(gpu, voxel_set, 0, bufs.voxel_ubo.buffer);
        write_storage_bindings_from(
            gpu,
            voxel_set,
            1,
            &[
                bufs.voxel_bricks[flight].buffer,
                bufs.bone_matrices[flight].buffer,
                bufs.vis_buffer.buffer,
                bufs.visible_clusters.buffer,
                bufs.queue_cnt.buffer,
                bufs.instances[flight].buffer,
                bufs.indices.buffer,
            ],
        )?;
    }

    let classify_set = pipes.classify.desc_sets[flight];
    write_storage_bindings_from(
        gpu,
        classify_set,
        0,
        &[
            bufs.vis_buffer.buffer,
            bufs.clusters.buffer,
            bufs.bin_counts.buffer,
            bufs.bin_pixels.buffer,
            bufs.visible_clusters.buffer,
            bufs.bin_cursors.buffer,
            bufs.instances[flight].buffer,
        ],
    )?;

    let sw_set = pipes.sw_raster.desc_sets[flight];
    write_ubo_binding(gpu, sw_set, 0, bufs.sw_ubo.buffer);
    write_storage_bindings_from(
        gpu,
        sw_set,
        1,
        &[
            bufs.clusters.buffer,
            bufs.sw_queue.buffer,
            bufs.vertices.buffer,
            bufs.indices.buffer,
            bufs.vis_buffer.buffer,
            bufs.instances[flight].buffer,
            bufs.visible_clusters.buffer,
            bufs.bone_matrices[flight].buffer,
            skin_bones,
            skin_transforms,
        ],
    )?;
    write_ubo_binding(gpu, sw_set, 11, bufs.shade_ubo.buffer);
    write_storage_bindings_from(gpu, sw_set, 12, &[bufs.materials[flight].buffer])?;
    write_sampler_binding_layout(
        gpu,
        sw_set,
        13,
        atlas.sampler,
        atlas.color_view,
        atlas.color_layout,
    );

    let shade_set = pipes.shade.desc_sets[flight];
    write_sampler_binding(gpu, shade_set, 19, bufs.blade_sampler, bufs.blade_image.view);
    write_storage_bindings_from(gpu, shade_set, 0, &[bufs.vis_buffer.buffer])?;
    write_ubo_binding(gpu, shade_set, 1, bufs.shade_ubo.buffer);
    write_storage_bindings_from(
        gpu,
        shade_set,
        2,
        &[
            bufs.clusters.buffer,
            bufs.vertices.buffer,
            bufs.indices.buffer,
            bufs.bin_counts.buffer,
            bufs.bin_pixels.buffer,
            gbuf_buffer,
            bufs.instances[flight].buffer,
            bufs.materials[flight].buffer,
        ],
    )?;
    write_sampler_binding_layout(
        gpu,
        shade_set,
        10,
        atlas.sampler,
        atlas.color_view,
        atlas.color_layout,
    );
    write_sampler_binding_layout(
        gpu,
        shade_set,
        11,
        atlas.sampler,
        atlas.normal_view,
        atlas.normal_layout,
    );
    write_storage_bindings_from(
        gpu,
        shade_set,
        12,
        &[
            bufs.visible_clusters.buffer,
            bufs.bone_matrices[flight].buffer,
            bufs.grass_cover[flight].buffer,
            bufs.bin_offsets.buffer,
            skin_bones,
            skin_transforms,
            gpu.frame_scene[0].buffer,
        ],
    )?;
    Ok(())
}
