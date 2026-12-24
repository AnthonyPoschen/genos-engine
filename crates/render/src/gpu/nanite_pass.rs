//! Live Vulkan GPU compute pass for Phase 3 Nanite cluster culling (`cluster_cull.comp`).

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{from_mut, from_ref, null, null_mut};

use super::particle_pass::{create_pipe_layout, destroy_pipe, write_storage_bindings_from};
use super::{check, pod_bytes, pod_slice, tick_delta, Buffer, Gpu, Handle, Image, Memory, Renderer};
use crate::gpu_scene::GpuInstanceRecord;
use crate::nanite_vis::{GpuClusterRecord, GpuPageRequest, CLUSTER_CULL_SPV, INVALID_GPU_ID};
use crate::reversed_z::DEFAULT_NEAR_PLANE_M;

const COMPUTE_STAGE: u32 = 0x800;
const TRANSFER_STAGE: u32 = 0x1000;
const HOST_STAGE: u32 = 0x4000;
const SHADER_READ: u32 = 0x20;
const SHADER_WRITE: u32 = 0x40;
const USAGE_TRANSFER_DST: u32 = 0x2;
const USAGE_STORAGE: u32 = 0x20;
const MAX_PAGE_REQUESTS: u32 = 4096;
const DRAW_INDIRECT_BYTES: u64 = 20;
const BUF_UBO: usize = 0;
const BUF_CLUSTERS: usize = 1;
const BUF_RESIDENCY: usize = 2;
const BUF_REQ_SEEN: usize = 3;
const BUF_REQUESTS: usize = 4;
const BUF_FEEDBACK_CNT: usize = 5;
const BUF_HW_INDIRECT: usize = 6;
const BUF_SW_QUEUE: usize = 7;
const BUF_QUEUE_CNT: usize = 8;
const BUF_INSTANCES: usize = 9;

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

#[repr(C)]
#[derive(Clone, Copy)]
struct ClusterCullUniforms {
    view_proj: [f32; 16],
    frustum_planes: [[f32; 4]; 6],
    cam_pos_and_near: [f32; 4],
    viewport_and_lod: [f32; 4],
    counts_and_hiz: [u32; 4],
    scale_and_capacities: [f32; 4],
    inst_and_residency: [u32; 4],
}

const _: () = assert!(size_of::<ClusterCullUniforms>() == 240);

#[repr(C)]
struct CullBinding { binding: u32, kind: u32, count: u32, stages: u32, samplers: *const c_void }

struct CullResources {
    bufs: [Buffer; 10],
    hiz_image: Image,
    hiz_sampler: Handle,
    desc_layout: Handle,
    pipe_layout: Handle,
    pipeline: Handle,
    desc_pool: Handle,
    desc_set: Handle,
    cmd_pool: Handle,
    cmd: Handle,
    fence: Handle,
    query_pool: Handle,
}

impl CullResources {
    fn empty() -> Self {
        Self {
            bufs: std::array::from_fn(|_| Buffer::empty()), hiz_image: Image::empty(),
            hiz_sampler: null_mut(), desc_layout: null_mut(), pipe_layout: null_mut(),
            pipeline: null_mut(), desc_pool: null_mut(), desc_set: null_mut(),
            cmd_pool: null_mut(), cmd: null_mut(), fence: null_mut(), query_pool: null_mut(),
        }
    }

    fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: All submitted work on `self.cmd` has completed or never been submitted.
        unsafe {
            if !self.fence.is_null() { (gpu.fns.destroy_fence)(gpu.device, self.fence, null()); }
            if !self.cmd_pool.is_null() { (gpu.fns.destroy_pool)(gpu.device, self.cmd_pool, null()); }
            if !self.hiz_sampler.is_null() { (gpu.fns.destroy_sampler)(gpu.device, self.hiz_sampler, null()); }
        }
        gpu.destroy_image(&mut self.hiz_image);
        destroy_pipe(gpu, self.query_pool, self.pipeline, self.pipe_layout, self.desc_pool, self.desc_layout);
        for buf in &mut self.bufs { gpu.destroy_buffer(buf); }
        *self = Self::empty();
    }
}

impl Renderer {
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
}

impl Gpu {
    fn run_nanite_cull_gpu(
        &mut self,
        input: &NaniteGpuFrameInput<'_>,
        iterations: u32,
    ) -> Result<NaniteGpuFrameReport, String> {
        let dispatches = iterations.max(1);
        let device_name = self.physical_device_name();
        let inst_transforms = collect_instance_transforms(input.instances);
        if input.clusters.is_empty() || inst_transforms.is_empty() {
            return Ok(NaniteGpuFrameReport {
                device_name,
                cull_gpu_ms: 0.0,
                total_gpu_ms: 0.0,
                hw_draw_count: 0,
                sw_cluster_count: 0,
                page_request_count: 0,
                dispatches_run: 0,
            });
        }
        let mut res = CullResources::empty();
        let outcome =
            self.execute_nanite_cull(&mut res, input, &inst_transforms, dispatches, device_name);
        res.destroy(self);
        outcome
    }

    fn execute_nanite_cull(
        &mut self,
        res: &mut CullResources,
        input: &NaniteGpuFrameInput<'_>,
        inst_transforms: &[[f32; 4]],
        dispatches: u32,
        device_name: String,
    ) -> Result<NaniteGpuFrameReport, String> {
        let clusters_per_mesh = u32::try_from(input.clusters.len())
            .map_err(|_| "nanite cluster count overflow".to_string())?;
        let instance_count = u32::try_from(inst_transforms.len())
            .map_err(|_| "nanite instance count overflow".to_string())?;
        let total_work = instance_count
            .checked_mul(clusters_per_mesh)
            .ok_or_else(|| "nanite total work overflow".to_string())?;
        let (group_residency_offset, residency_count) = compute_residency_layout(input.clusters);
        let residency_bytes = u64::from(residency_count)
            .checked_mul(4)
            .ok_or_else(|| "nanite residency buffer size overflow".to_string())?;
        let cluster_bytes = u64::try_from(size_of_val(input.clusters))
            .map_err(|_| "nanite cluster buffer size overflow".to_string())?;
        let instance_bytes = u64::try_from(size_of_val(inst_transforms))
            .map_err(|_| "nanite instance buffer size overflow".to_string())?;
        let max_hw_cap = (u64::from(self.max_storage_range) / DRAW_INDIRECT_BYTES)
            .min(u64::from(total_work))
            .max(1);
        let max_sw_cap = (u64::from(self.max_storage_range) / 4)
            .min(u64::from(total_work))
            .max(1);
        let uniforms = ClusterCullUniforms {
            view_proj: input.view_proj,
            frustum_planes: extract_normalized_frustum_planes(input.view_proj),
            cam_pos_and_near: [input.eye[0], input.eye[1], input.eye[2], DEFAULT_NEAR_PLANE_M],
            viewport_and_lod: [
                u32_to_f32(input.height.max(1)),
                (60.0_f32.to_radians() * 0.5).tan(),
                input.lod_error_px.max(0.01),
                input.sw_raster_tri_px.max(0.0),
            ],
            counts_and_hiz: [clusters_per_mesh, 0, 0, MAX_PAGE_REQUESTS],
            scale_and_capacities: [
                1.0,
                1.0,
                u32_to_f32(u32::try_from(max_hw_cap).unwrap_or(u32::MAX)),
                u32_to_f32(u32::try_from(max_sw_cap).unwrap_or(u32::MAX)),
            ],
            inst_and_residency: [instance_count, total_work, group_residency_offset, 0],
        };

        let ubo_bytes = u64::try_from(size_of::<ClusterCullUniforms>()).unwrap_or(240);
        res.bufs[BUF_UBO] = self.make_buffer(ubo_bytes, 0x10, Memory::Upload)?;
        self.write_buffer(&res.bufs[BUF_UBO], pod_bytes(&uniforms))?;
        res.bufs[BUF_CLUSTERS] = self.make_buffer(cluster_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&res.bufs[BUF_CLUSTERS], pod_slice(input.clusters))?;
        let residency = vec![1_u32; usize::try_from(residency_count).unwrap_or(1)];
        res.bufs[BUF_RESIDENCY] = self.make_buffer(residency_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&res.bufs[BUF_RESIDENCY], pod_slice(&residency))?;
        res.bufs[BUF_REQ_SEEN] =
            self.make_buffer(residency_bytes, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Device)?;
        let req_bytes = u64::from(MAX_PAGE_REQUESTS) * u64::try_from(size_of::<GpuPageRequest>()).unwrap_or(16);
        res.bufs[BUF_REQUESTS] = self.make_buffer(req_bytes, USAGE_STORAGE, Memory::Device)?;
        res.bufs[BUF_FEEDBACK_CNT] = self.make_buffer(16, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Readback)?;
        res.bufs[BUF_HW_INDIRECT] =
            self.make_buffer(max_hw_cap * DRAW_INDIRECT_BYTES, USAGE_STORAGE | 0x100, Memory::Device)?;
        res.bufs[BUF_SW_QUEUE] = self.make_buffer(max_sw_cap * 4, USAGE_STORAGE, Memory::Device)?;
        res.bufs[BUF_QUEUE_CNT] = self.make_buffer(16, USAGE_STORAGE | USAGE_TRANSFER_DST, Memory::Readback)?;
        res.bufs[BUF_INSTANCES] = self.make_buffer(instance_bytes, USAGE_STORAGE, Memory::Upload)?;
        self.write_buffer(&res.bufs[BUF_INSTANCES], pod_slice(inst_transforms))?;
        res.hiz_image = self.make_image(100, 0x4, 1, 1, 1)?;
        res.hiz_sampler = self.make_sampler()?;

        self.build_nanite_pipeline(res, dispatches)?;
        self.record_and_submit_nanite_cull(res, total_work, residency_bytes, dispatches)?;

        let (cull_gpu_ms, total_gpu_ms) = self.read_nanite_timestamps(res.query_pool, dispatches);
        let counts = read_u32s(self, &res.bufs[BUF_QUEUE_CNT], 2)?;
        let feedback = read_u32s(self, &res.bufs[BUF_FEEDBACK_CNT], 1)?;
        Ok(NaniteGpuFrameReport {
            device_name,
            cull_gpu_ms,
            total_gpu_ms,
            hw_draw_count: counts[0],
            sw_cluster_count: counts[1],
            page_request_count: feedback[0],
            dispatches_run: dispatches,
        })
    }

    fn build_nanite_pipeline(&mut self, res: &mut CullResources, dispatches: u32) -> Result<(), String> {
        let bindings = [
            cull_binding(0, 6), cull_binding(1, 7), cull_binding(2, 7), cull_binding(3, 7),
            cull_binding(4, 7), cull_binding(5, 7), cull_binding(6, 7), cull_binding(7, 7),
            cull_binding(8, 7), cull_binding(9, 1), cull_binding(10, 7),
        ];
        #[repr(C)]
        struct SetLayoutInfo { s_type: i32, next: *const c_void, flags: u32, count: u32, bindings: *const CullBinding }
        #[repr(C)]
        struct PoolSize { kind: u32, count: u32 }
        #[repr(C)]
        struct PoolInfo { s_type: i32, next: *const c_void, flags: u32, max_sets: u32, size_count: u32, sizes: *const PoolSize }
        #[repr(C)]
        struct AllocInfo { s_type: i32, next: *const c_void, pool: Handle, count: u32, layouts: *const Handle }
        #[repr(C)]
        struct CmdPoolInfo { s_type: i32, next: *const c_void, flags: u32, queue_family: u32 }
        #[repr(C)]
        struct CmdAllocInfo { s_type: i32, next: *const c_void, pool: Handle, level: u32, count: u32 }
        #[repr(C)]
        struct FenceInfo { s_type: i32, next: *const c_void, flags: u32 }

        let layout_info = SetLayoutInfo { s_type: 32, next: null(), flags: 0, count: 11, bindings: bindings.as_ptr() };
        // SAFETY: `layout_info` is a valid `VkDescriptorSetLayoutCreateInfo` referencing `bindings`.
        unsafe {
            check((self.fns.create_desc_layout)(self.device, from_ref(&layout_info).cast(), null(), &mut res.desc_layout), "nanite descriptor layout")?;
        }
        res.pipe_layout = create_pipe_layout(self, res.desc_layout, 0, 0)?;
        res.pipeline = self.make_compute_pipe(CLUSTER_CULL_SPV, res.pipe_layout, "nanite cluster cull")?;

        let sizes = [PoolSize { kind: 6, count: 1 }, PoolSize { kind: 7, count: 9 }, PoolSize { kind: 1, count: 1 }];
        let pool_info = PoolInfo { s_type: 33, next: null(), flags: 0, max_sets: 1, size_count: 3, sizes: sizes.as_ptr() };
        let cmd_pool_info = CmdPoolInfo { s_type: 39, next: null(), flags: 0x2, queue_family: self.queue_family };
        let fence_info = FenceInfo { s_type: 8, next: null(), flags: 0 };
        // SAFETY: Descriptor pool/set, command pool/buffer, and fence creation follow Vulkan 1.0 ABI.
        unsafe {
            check((self.fns.create_desc_pool)(self.device, from_ref(&pool_info).cast(), null(), &mut res.desc_pool), "nanite descriptor pool")?;
            let alloc_info = AllocInfo { s_type: 34, next: null(), pool: res.desc_pool, count: 1, layouts: from_ref(&res.desc_layout) };
            check((self.fns.alloc_desc)(self.device, from_ref(&alloc_info).cast(), &mut res.desc_set), "nanite descriptor set")?;
            check((self.fns.create_pool)(self.device, from_ref(&cmd_pool_info).cast(), null(), &mut res.cmd_pool), "nanite command pool")?;
            let cmd_alloc = CmdAllocInfo { s_type: 40, next: null(), pool: res.cmd_pool, level: 0, count: 1 };
            check((self.fns.alloc_cmd)(self.device, from_ref(&cmd_alloc).cast(), &mut res.cmd), "nanite command buffer")?;
            check((self.fns.create_fence)(self.device, from_ref(&fence_info).cast(), null(), &mut res.fence), "nanite fence")?;
        }
        if self.timestamp_period > 0.0 {
            res.query_pool = self.make_query_pool_n(dispatches.saturating_mul(2))?;
        }
        write_uniform_and_sampler(self, res);
        let storage_handles: [Handle; 8] = std::array::from_fn(|i| res.bufs[i + 1].buffer);
        write_storage_bindings_from(self, res.desc_set, 1, &storage_handles)?;
        write_storage_bindings_from(self, res.desc_set, 10, &[res.bufs[BUF_INSTANCES].buffer])
    }

    fn record_and_submit_nanite_cull(
        &mut self,
        res: &CullResources,
        cluster_count: u32,
        page_bytes: u64,
        dispatches: u32,
    ) -> Result<(), String> {
        let cmd = res.cmd;
        let groups = cluster_count.div_ceil(64).max(1);
        self.begin_reused(cmd)?;
        transition_hiz_image(self, cmd, res.hiz_image.image);
        cmd_memory_barrier(self, cmd, HOST_STAGE, COMPUTE_STAGE, 0x4000, SHADER_READ);

        // SAFETY: `cmd` is recording, `res.query_pool` (when non-null) has `2 * dispatches`
        // queries, and every bound handle stays alive until after `wait_fence`.
        unsafe {
            if !res.query_pool.is_null() { (self.fns.cmd_reset_query)(cmd, res.query_pool, 0, dispatches.saturating_mul(2)); }
            (self.fns.cmd_bind_pipe)(cmd, 1, res.pipeline);
            (self.fns.cmd_bind_set)(cmd, 1, res.pipe_layout, 0, 1, from_ref(&res.desc_set), 0, null());
            for iter in 0..dispatches {
                (self.fns.cmd_fill_buffer)(cmd, res.bufs[BUF_REQ_SEEN].buffer, 0, page_bytes, 0);
                (self.fns.cmd_fill_buffer)(cmd, res.bufs[BUF_FEEDBACK_CNT].buffer, 0, 16, 0);
                (self.fns.cmd_fill_buffer)(cmd, res.bufs[BUF_QUEUE_CNT].buffer, 0, 16, 0);
                cmd_memory_barrier(self, cmd, TRANSFER_STAGE | COMPUTE_STAGE, COMPUTE_STAGE, 0x1000 | SHADER_WRITE, SHADER_READ | SHADER_WRITE);
                if !res.query_pool.is_null() { (self.fns.cmd_write_timestamp)(cmd, 0x1, res.query_pool, iter * 2); }
                (self.fns.cmd_dispatch)(cmd, groups, 1, 1);
                if !res.query_pool.is_null() { (self.fns.cmd_write_timestamp)(cmd, 0x2000, res.query_pool, iter * 2 + 1); }
                cmd_memory_barrier(self, cmd, COMPUTE_STAGE, TRANSFER_STAGE | COMPUTE_STAGE, SHADER_WRITE, 0x1000 | SHADER_READ | SHADER_WRITE);
            }
            cmd_memory_barrier(self, cmd, COMPUTE_STAGE, HOST_STAGE, SHADER_WRITE, 0x2000);
            check((self.fns.end_cmd)(cmd), "nanite end cmd")?;

            #[repr(C)]
            struct SubmitInfo {
                s_type: i32, next: *const c_void, wait_count: u32, waits: *const Handle,
                stages: *const u32, cmd_count: u32, cmds: *const Handle, signal_count: u32, signals: *const Handle,
            }
            let cmds = [cmd];
            let submit = SubmitInfo {
                s_type: 4, next: null(), wait_count: 0, waits: null(), stages: null(),
                cmd_count: 1, cmds: cmds.as_ptr(), signal_count: 0, signals: null(),
            };
            check((self.fns.queue_submit)(self.queue, 1, from_ref(&submit).cast(), res.fence), "nanite queue submit")?;
        }
        self.wait_fence(res.fence, "nanite fence wait")
    }

    fn read_nanite_timestamps(&self, query_pool: Handle, dispatches: u32) -> (f64, f64) {
        if query_pool.is_null() || self.timestamp_period <= 0.0 || dispatches == 0 {
            return (0.0, 0.0);
        }
        let count = usize::try_from(dispatches.saturating_mul(2)).unwrap_or(0);
        if count == 0 {
            return (0.0, 0.0);
        }
        let mut raw = vec![0_u64; count];
        // SAFETY: `raw` holds `count` `u64` entries and the fence for `query_pool` has completed.
        let status = unsafe {
            (self.fns.get_query_results)(
                self.device, query_pool, 0, dispatches.saturating_mul(2),
                size_of_val(raw.as_slice()), raw.as_mut_ptr().cast(), 8, 0x1 | 0x2,
            )
        };
        if status != 0 {
            return (0.0, 0.0);
        }
        let period_ns = f64::from(self.timestamp_period);
        let (mut sum_ms, mut valid) = (0.0_f64, 0_u32);
        for pair in raw.chunks_exact(2) {
            let ms = u64_to_f64(tick_delta(pair[0], pair[1], self.timestamp_bits)) * period_ns / 1_000_000.0;
            if ms.is_finite() && ms >= 0.0 {
                sum_ms += ms;
                valid = valid.saturating_add(1);
            }
        }
        let cull_ms = if valid > 0 { sum_ms / f64::from(valid) } else { 0.0 };
        let total_delta = raw.first().zip(raw.last()).map_or(0, |(&a, &b)| tick_delta(a, b, self.timestamp_bits));
        let total_ms = u64_to_f64(total_delta) * period_ns / 1_000_000.0;
        (cull_ms, if total_ms.is_finite() && total_ms >= 0.0 { total_ms } else { sum_ms })
    }

    fn physical_device_name(&self) -> String {
        type FnGetProps = unsafe extern "system" fn(Handle, *mut u8);
        // SAFETY: `vkGetPhysicalDeviceProperties` is a Vulkan 1.0 instance command.
        let proc = unsafe { (self.get_instance)(self.instance, c"vkGetPhysicalDeviceProperties".as_ptr()) };
        if proc.is_null() {
            return format!("{:?}", self.gpu_kind);
        }
        let mut props = [0_u8; 1024];
        // SAFETY: `proc` is `vkGetPhysicalDeviceProperties` and `props` exceeds `sizeof(VkPhysicalDeviceProperties)`.
        unsafe {
            let get_props: FnGetProps = std::mem::transmute(proc);
            get_props(self.physical, props.as_mut_ptr());
        }
        let raw_name = props.get(20..276).and_then(|s| s.split(|&b| b == 0).next()).unwrap_or_default();
        let name = String::from_utf8_lossy(raw_name).trim().to_string();
        if name.is_empty() { format!("{:?}", self.gpu_kind) } else { name }
    }
}

fn cull_binding(binding: u32, kind: u32) -> CullBinding {
    CullBinding { binding, kind, count: 1, stages: 0x20, samplers: null() }
}

fn write_uniform_and_sampler(gpu: &Gpu, res: &CullResources) {
    #[repr(C)]
    struct BufInfo { buffer: Handle, offset: u64, range: u64 }
    #[repr(C)]
    struct ImgInfo { sampler: Handle, view: Handle, layout: u32 }
    #[repr(C)]
    struct Write {
        s_type: i32, next: *const c_void, set: Handle, binding: u32, element: u32,
        count: u32, kind: u32, image: *const ImgInfo, buffer: *const BufInfo, texel: *const c_void,
    }
    let ubo_info = BufInfo { buffer: res.bufs[BUF_UBO].buffer, offset: 0, range: u64::MAX };
    let img_info = ImgInfo { sampler: res.hiz_sampler, view: res.hiz_image.view, layout: 5 };
    let writes = [
        Write { s_type: 35, next: null(), set: res.desc_set, binding: 0, element: 0, count: 1, kind: 6, image: null(), buffer: from_ref(&ubo_info), texel: null() },
        Write { s_type: 35, next: null(), set: res.desc_set, binding: 9, element: 0, count: 1, kind: 1, image: from_ref(&img_info), buffer: null(), texel: null() },
    ];
    // SAFETY: `writes` points to live `ubo_info` and `img_info` for binding 0 and binding 9.
    unsafe { (gpu.fns.update_desc)(gpu.device, 2, writes.as_ptr().cast(), 0, null()); }
}

fn transition_hiz_image(gpu: &Gpu, cmd: Handle, image: Handle) {
    #[repr(C)]
    struct Range { aspect_mask: u32, base_mip: u32, level_count: u32, base_layer: u32, layer_count: u32 }
    #[repr(C)]
    struct ImgBarrier {
        s_type: i32, next: *const c_void, src_access: u32, dst_access: u32, old_layout: u32,
        new_layout: u32, src_family: u32, dst_family: u32, image: Handle, range: Range,
    }
    let barrier = ImgBarrier {
        s_type: 45, next: null(), src_access: 0, dst_access: SHADER_READ, old_layout: 0, new_layout: 5,
        src_family: u32::MAX, dst_family: u32::MAX, image,
        range: Range { aspect_mask: 1, base_mip: 0, level_count: 1, base_layer: 0, layer_count: 1 },
    };
    // SAFETY: `cmd` is recording and `barrier` is a valid `VkImageMemoryBarrier`.
    unsafe { (gpu.fns.cmd_barrier)(cmd, 0x1, COMPUTE_STAGE, 0, 0, null(), 0, null(), 1, from_ref(&barrier).cast()); }
}

fn cmd_memory_barrier(gpu: &Gpu, cmd: Handle, src_stage: u32, dst_stage: u32, src_access: u32, dst_access: u32) {
    #[repr(C)]
    struct MemBarrier { s_type: i32, next: *const c_void, src_access: u32, dst_access: u32 }
    let barrier = MemBarrier { s_type: 46, next: null(), src_access, dst_access };
    // SAFETY: `cmd` is recording and `barrier` is a valid `VkMemoryBarrier`.
    unsafe { (gpu.fns.cmd_barrier)(cmd, src_stage, dst_stage, 0, 1, from_ref(&barrier).cast(), 0, null(), 0, null()); }
}

fn read_u32s(gpu: &Gpu, buffer: &Buffer, count: usize) -> Result<Vec<u32>, String> {
    let byte_len = count.checked_mul(4).ok_or_else(|| "nanite readback size overflow".to_string())?;
    let byte_len_u64 = u64::try_from(byte_len).map_err(|_| "nanite readback u64 overflow".to_string())?;
    if byte_len_u64 > buffer.size {
        return Err("nanite readback buffer too small".to_string());
    }
    let mut raw = vec![0_u8; byte_len];
    let mut mapped: *mut c_void = null_mut();
    // SAFETY: `buffer` is a host-visible `Memory::Readback` buffer whose writes have finished.
    unsafe {
        check((gpu.fns.map_mem)(gpu.device, buffer.memory, 0, byte_len_u64, 0, from_mut(&mut mapped)), "map nanite readback")?;
        std::ptr::copy_nonoverlapping(mapped.cast::<u8>(), raw.as_mut_ptr(), byte_len);
        (gpu.fns.unmap_mem)(gpu.device, buffer.memory);
    }
    Ok(raw.chunks_exact(4).map(|c| u32::from_ne_bytes(<[u8; 4]>::try_from(c).unwrap_or([0; 4]))).collect())
}

fn collect_instance_transforms(instances: &[GpuInstanceRecord]) -> Vec<[f32; 4]> {
    if instances.is_empty() {
        return vec![[0.0, 0.0, 0.0, 1.0]];
    }
    let cell_size = f64::from(crate::gpu_scene::WORLD_CELL_SIZE_M);
    instances
        .iter()
        .filter(|inst| inst.is_visible())
        .map(|inst| {
            let s = inst.scale().abs().max(1.0e-4);
            let wx = genos_math::f32_from_f64(f64::from(inst.cell[0]) * cell_size + f64::from(inst.offset[0]));
            let wz = genos_math::f32_from_f64(f64::from(inst.cell[1]) * cell_size + f64::from(inst.offset[2]));
            [wx, inst.offset[1], wz, s]
        })
        .collect()
}

fn extract_normalized_frustum_planes(m: [f32; 16]) -> [[f32; 4]; 6] {
    let rx = [m[0], m[4], m[8], m[12]];
    let ry = [m[1], m[5], m[9], m[13]];
    let rz = [m[2], m[6], m[10], m[14]];
    let rw = [m[3], m[7], m[11], m[15]];
    let raw = [
        [rw[0] + rx[0], rw[1] + rx[1], rw[2] + rx[2], rw[3] + rx[3]],
        [rw[0] - rx[0], rw[1] - rx[1], rw[2] - rx[2], rw[3] - rx[3]],
        [rw[0] + ry[0], rw[1] + ry[1], rw[2] + ry[2], rw[3] + ry[3]],
        [rw[0] - ry[0], rw[1] - ry[1], rw[2] - ry[2], rw[3] - ry[3]],
        [rw[0] - rz[0], rw[1] - rz[1], rw[2] - rz[2], rw[3] - rz[3]],
        rz,
    ];
    let mut out = [[0.0_f32; 4]; 6];
    for (dst, p) in out.iter_mut().zip(raw) {
        let norm = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        *dst = if norm > 1.0e-12 {
            [p[0] / norm, p[1] / norm, p[2] / norm, p[3] / norm]
        } else {
            [0.0, 0.0, 0.0, 1.0]
        };
    }
    out
}

fn compute_residency_layout(clusters: &[GpuClusterRecord]) -> (u32, u32) {
    let mut max_page = 0_u32;
    let mut max_group = 0_u32;
    for c in clusters {
        max_page = max_page.max(c.page_id);
        if c.child_group_id != INVALID_GPU_ID {
            max_group = max_group.max(c.child_group_id);
        }
    }
    let page_count = max_page.saturating_add(1);
    let group_count = max_group.saturating_add(1);
    (page_count, page_count.saturating_add(group_count))
}

fn u64_to_f64(value: u64) -> f64 {
    let hi = u32::try_from(value >> 32).unwrap_or(0);
    let lo = u32::try_from(value & 0xFFFF_FFFF).unwrap_or(0);
    f64::from(hi) * 4_294_967_296.0 + f64::from(lo)
}

fn u32_to_f32(value: u32) -> f32 {
    let hi = u16::try_from(value >> 16).unwrap_or(0);
    let lo = u16::try_from(value & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}
