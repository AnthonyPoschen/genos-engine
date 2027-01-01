//! Hardware Visibility Buffer graphics pipeline (`vis_hw`), live Depth Resolve graphics
//! pipeline (`nanite_depth_resolve`), and multi-mip Reversed-Z Hi-Z pyramid builder.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{from_ref, null, null_mut};

use super::super::particle_pass::{destroy_pipe, write_storage_bindings_from};
use super::super::{check, pod_bytes, Gpu, Handle, Image, Memory};
use super::buffers::{
    u32_to_f32, DepthResolvePush, HizReducePush, PersistentBuffers, VisHwFragPush, VisToHizPush,
};
use super::execute::bind_compute;
use super::pipelines::{AtlasBinding, PersistentPipelines};
use super::vk_ops::{
    cmd_image_layout_range, cmd_memory_barrier, write_sampler_binding, write_sampler_binding_layout,
    write_storage_image_binding, write_ubo_binding, COMPUTE_STAGE, DEPTH_READ, DEPTH_WRITE,
    EARLY_FRAG_STAGE, LATE_FRAG_STAGE, SHADER_READ, SHADER_WRITE,
};
use crate::nanite_vis::{
    NANITE_DEPTH_RESOLVE_FRAG_SPV, NANITE_DEPTH_RESOLVE_VERT_SPV, VIS_HW_FRAG_SPV, VIS_HW_VERT_SPV,
};
use crate::NaniteClusterVertex;

const VERTEX_STAGE_BIT: u32 = 0x1;
const FRAGMENT_STAGE_BIT: u32 = 0x10;
const DESC_COMBINED_SAMPLER: u32 = 1;
const DESC_UNIFORM_BUFFER: u32 = 6;
const DESC_STORAGE_BUFFER: u32 = 7;

pub(super) type FnDrawIndexedIndirectCount =
    unsafe extern "system" fn(Handle, Handle, u64, Handle, u64, u32, u32);

pub(super) struct HwVisStage {
    pub(super) render_pass: Handle,
    pub(super) desc_layout: Handle,
    pub(super) pipe_layout: Handle,
    pub(super) pipeline: Handle,
    pub(super) desc_pool: Handle,
    pub(super) desc_sets: [Handle; 2],
    pub(super) fb: Handle,
    pub(super) fb_dims: (u32, u32),
    pub(super) draw_indirect_count_fn: Option<FnDrawIndexedIndirectCount>,
}

impl Default for HwVisStage {
    fn default() -> Self {
        Self {
            render_pass: null_mut(),
            desc_layout: null_mut(),
            pipe_layout: null_mut(),
            pipeline: null_mut(),
            desc_pool: null_mut(),
            desc_sets: [null_mut(); 2],
            fb: null_mut(),
            fb_dims: (0, 0),
            draw_indirect_count_fn: None,
        }
    }
}

impl HwVisStage {
    pub(super) fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: All submitted commands referencing these handles have completed.
        unsafe {
            if !self.fb.is_null() {
                (gpu.fns.destroy_framebuffer)(gpu.device, self.fb, null());
            }
        }
        destroy_pipe(
            gpu,
            null_mut(),
            self.pipeline,
            self.pipe_layout,
            self.desc_pool,
            self.desc_layout,
        );
        // SAFETY: `self.pipeline` and `self.fb` are destroyed before `self.render_pass`.
        unsafe {
            if !self.render_pass.is_null() {
                (gpu.fns.destroy_render_pass)(gpu.device, self.render_pass, null());
            }
        }
        *self = Self::default();
    }
}

pub(super) struct DepthResolveStage {
    pub(super) render_pass: Handle,
    pub(super) desc_layout: Handle,
    pub(super) pipe_layout: Handle,
    pub(super) pipeline: Handle,
    pub(super) desc_pool: Handle,
    pub(super) desc_set: Handle,
    /// Cached `(depth_view, width, height, framebuffer)` pairs for double-buffered flights.
    pub(super) fbs: [(Handle, u32, u32, Handle); 2],
    pub(super) next_fb_slot: usize,
}

impl Default for DepthResolveStage {
    fn default() -> Self {
        Self {
            render_pass: null_mut(),
            desc_layout: null_mut(),
            pipe_layout: null_mut(),
            pipeline: null_mut(),
            desc_pool: null_mut(),
            desc_set: null_mut(),
            fbs: [(null_mut(), 0, 0, null_mut()); 2],
            next_fb_slot: 0,
        }
    }
}

impl DepthResolveStage {
    pub(super) fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: All submitted commands referencing these framebuffers have completed.
        unsafe {
            for slot in &mut self.fbs {
                if !slot.3.is_null() {
                    (gpu.fns.destroy_framebuffer)(gpu.device, slot.3, null());
                }
            }
        }
        destroy_pipe(
            gpu,
            null_mut(),
            self.pipeline,
            self.pipe_layout,
            self.desc_pool,
            self.desc_layout,
        );
        // SAFETY: `self.pipeline` and all framebuffers are destroyed before `self.render_pass`.
        unsafe {
            if !self.render_pass.is_null() {
                (gpu.fns.destroy_render_pass)(gpu.device, self.render_pass, null());
            }
        }
        *self = Self::default();
    }
}

#[repr(C)]
struct BindingDesc {
    binding: u32,
    kind: u32,
    count: u32,
    stages: u32,
    samplers: *const c_void,
}

#[repr(C)]
struct PushRange {
    stages: u32,
    offset: u32,
    size: u32,
}

fn create_desc_layout_and_sets(
    gpu: &Gpu,
    bindings: &[BindingDesc],
    set_count: u32,
    label: &str,
) -> Result<(Handle, Handle, Vec<Handle>), String> {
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
    let count = u32::try_from(bindings.len()).map_err(|_| format!("{label}: binding overflow"))?;
    let layout_info = SetLayoutInfo {
        s_type: 32,
        next: null(),
        flags: 0,
        count,
        bindings: bindings.as_ptr(),
    };
    let (mut ubo_cnt, mut ssbo_cnt, mut samp_cnt) = (0_u32, 0_u32, 0_u32);
    for b in bindings {
        match b.kind {
            DESC_UNIFORM_BUFFER => ubo_cnt = ubo_cnt.saturating_add(1),
            DESC_COMBINED_SAMPLER => samp_cnt = samp_cnt.saturating_add(1),
            _ => ssbo_cnt = ssbo_cnt.saturating_add(1),
        }
    }
    let mut sizes = Vec::with_capacity(3);
    if ubo_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_UNIFORM_BUFFER, count: ubo_cnt.saturating_mul(sets_n) });
    }
    if samp_cnt > 0 {
        sizes.push(PoolSize { kind: DESC_COMBINED_SAMPLER, count: samp_cnt.saturating_mul(sets_n) });
    }
    if ssbo_cnt > 0 || sizes.is_empty() {
        sizes.push(PoolSize { kind: DESC_STORAGE_BUFFER, count: ssbo_cnt.max(1).saturating_mul(sets_n) });
    }
    let pool_info = PoolInfo {
        s_type: 33,
        next: null(),
        flags: 0,
        max_sets: sets_n,
        size_count: u32::try_from(sizes.len()).unwrap_or(1),
        sizes: sizes.as_ptr(),
    };
    let mut desc_layout = null_mut();
    let mut desc_pool = null_mut();
    let mut desc_sets = vec![null_mut(); usize::try_from(sets_n).unwrap_or(1)];
    // SAFETY: Vulkan 1.0 descriptor layout/pool/set ABI.
    unsafe {
        check(
            (gpu.fns.create_desc_layout)(gpu.device, from_ref(&layout_info).cast(), null(), &mut desc_layout),
            label,
        )?;
        check(
            (gpu.fns.create_desc_pool)(gpu.device, from_ref(&pool_info).cast(), null(), &mut desc_pool),
            label,
        )?;
        let layouts = vec![desc_layout; desc_sets.len()];
        let alloc = AllocInfo {
            s_type: 34,
            next: null(),
            pool: desc_pool,
            count: sets_n,
            layouts: layouts.as_ptr(),
        };
        check(
            (gpu.fns.alloc_desc)(gpu.device, from_ref(&alloc).cast(), desc_sets.as_mut_ptr()),
            label,
        )?;
    }
    Ok((desc_layout, desc_pool, desc_sets))
}

fn create_desc_layout_and_set(
    gpu: &Gpu,
    bindings: &[BindingDesc],
    label: &str,
) -> Result<(Handle, Handle, Handle), String> {
    let (dl, dp, sets) = create_desc_layout_and_sets(gpu, bindings, 1, label)?;
    Ok((dl, dp, sets.first().copied().unwrap_or(null_mut())))
}

fn create_pipe_layout_ranges(
    gpu: &Gpu,
    desc_layout: Handle,
    ranges: &[PushRange],
    label: &str,
) -> Result<Handle, String> {
    #[repr(C)]
    struct Info {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        set_count: u32,
        sets: *const Handle,
        push_count: u32,
        pushes: *const PushRange,
    }
    let push_count = u32::try_from(ranges.len()).unwrap_or(0);
    let info = Info {
        s_type: 30,
        next: null(),
        flags: 0,
        set_count: 1,
        sets: from_ref(&desc_layout),
        push_count,
        pushes: if push_count > 0 { ranges.as_ptr() } else { null() },
    };
    let mut layout = null_mut();
    // SAFETY: `info` is a valid `VkPipelineLayoutCreateInfo`.
    unsafe {
        check(
            (gpu.fns.create_layout)(gpu.device, from_ref(&info).cast(), null(), &mut layout),
            label,
        )?;
    }
    Ok(layout)
}

fn create_render_pass_zero_att(gpu: &Gpu) -> Result<Handle, String> {
    #[repr(C)]
    struct Subpass {
        flags: u32,
        pipeline: u32,
        input_count: u32,
        input: *const c_void,
        color_count: u32,
        color: *const c_void,
        resolve: *const c_void,
        depth: *const c_void,
        preserve_count: u32,
        preserve: *const u32,
    }
    #[repr(C)]
    struct Info {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        att_count: u32,
        atts: *const c_void,
        sub_count: u32,
        subs: *const Subpass,
        dep_count: u32,
        deps: *const c_void,
    }
    let sub = Subpass {
        flags: 0,
        pipeline: 0,
        input_count: 0,
        input: null(),
        color_count: 0,
        color: null(),
        resolve: null(),
        depth: null(),
        preserve_count: 0,
        preserve: null(),
    };
    let info = Info {
        s_type: 38,
        next: null(),
        flags: 0,
        att_count: 0,
        atts: null(),
        sub_count: 1,
        subs: from_ref(&sub),
        dep_count: 0,
        deps: null(),
    };
    let mut rp = null_mut();
    // SAFETY: `info` is a valid 0-attachment `VkRenderPassCreateInfo`.
    unsafe {
        check(
            (gpu.fns.create_render_pass)(gpu.device, from_ref(&info).cast(), null(), &mut rp),
            "nanite hw vis render pass",
        )?;
    }
    Ok(rp)
}

fn create_render_pass_depth_only(gpu: &Gpu) -> Result<Handle, String> {
    #[repr(C)]
    struct Att {
        flags: u32,
        format: i32,
        samples: u32,
        load: u32,
        store: u32,
        stencil_load: u32,
        stencil_store: u32,
        initial: u32,
        final_layout: u32,
    }
    #[repr(C)]
    struct Ref {
        attachment: u32,
        layout: u32,
    }
    #[repr(C)]
    struct Subpass {
        flags: u32,
        pipeline: u32,
        input_count: u32,
        input: *const Ref,
        color_count: u32,
        color: *const Ref,
        resolve: *const Ref,
        depth: *const Ref,
        preserve_count: u32,
        preserve: *const u32,
    }
    #[repr(C)]
    struct Info {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        att_count: u32,
        atts: *const Att,
        sub_count: u32,
        subs: *const Subpass,
        dep_count: u32,
        deps: *const c_void,
    }
    let att = Att {
        flags: 0,
        format: 126, // VK_FORMAT_D32_SFLOAT
        samples: 1,
        load: 0,  // LOAD_OP_LOAD
        store: 0, // STORE_OP_STORE
        stencil_load: 2,
        stencil_store: 1,
        initial: 3,      // DEPTH_STENCIL_ATTACHMENT_OPTIMAL
        final_layout: 3, // DEPTH_STENCIL_ATTACHMENT_OPTIMAL
    };
    let depth_ref = Ref { attachment: 0, layout: 3 };
    let sub = Subpass {
        flags: 0,
        pipeline: 0,
        input_count: 0,
        input: null(),
        color_count: 0,
        color: null(),
        resolve: null(),
        depth: from_ref(&depth_ref),
        preserve_count: 0,
        preserve: null(),
    };
    #[repr(C)]
    struct Dep {
        src_subpass: u32,
        dst_subpass: u32,
        src_stage: u32,
        dst_stage: u32,
        src_access: u32,
        dst_access: u32,
        flags: u32,
    }
    let deps = [
        Dep {
            src_subpass: u32::MAX,
            dst_subpass: 0,
            src_stage: EARLY_FRAG_STAGE | LATE_FRAG_STAGE,
            dst_stage: EARLY_FRAG_STAGE | LATE_FRAG_STAGE,
            src_access: DEPTH_WRITE,
            dst_access: DEPTH_READ | DEPTH_WRITE,
            flags: 0,
        },
        Dep {
            src_subpass: 0,
            dst_subpass: u32::MAX,
            src_stage: EARLY_FRAG_STAGE | LATE_FRAG_STAGE,
            dst_stage: EARLY_FRAG_STAGE | LATE_FRAG_STAGE,
            src_access: DEPTH_WRITE,
            dst_access: DEPTH_READ | DEPTH_WRITE,
            flags: 0,
        },
    ];
    let info = Info {
        s_type: 38,
        next: null(),
        flags: 0,
        att_count: 1,
        atts: from_ref(&att),
        sub_count: 1,
        subs: from_ref(&sub),
        dep_count: 2,
        deps: deps.as_ptr().cast(),
    };
    let mut rp = null_mut();
    // SAFETY: `info` is a valid depth-only `VkRenderPassCreateInfo`.
    unsafe {
        check(
            (gpu.fns.create_render_pass)(gpu.device, from_ref(&info).cast(), null(), &mut rp),
            "nanite depth resolve render pass",
        )?;
    }
    Ok(rp)
}

#[allow(
    clippy::too_many_arguments,
    reason = "graphics pipeline builder binds vertex/fragment SPIR-V, vertex layout, and depth mode"
)]
fn create_graphics_pipeline(
    gpu: &Gpu,
    vert_spv: &[u8],
    frag_spv: &[u8],
    pipe_layout: Handle,
    render_pass: Handle,
    with_vertex_pos: bool,
    depth_write_greater: bool,
    label: &str,
) -> Result<Handle, String> {
    #[repr(C)]
    struct Stage {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        stage: u32,
        module: Handle,
        name: *const i8,
        spec: *const c_void,
    }
    #[repr(C)]
    struct VertBinding {
        binding: u32,
        stride: u32,
        input_rate: u32,
    }
    #[repr(C)]
    struct VertAttr {
        location: u32,
        binding: u32,
        format: i32,
        offset: u32,
    }
    #[repr(C)]
    struct VertInfo {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        bind_count: u32,
        binds: *const VertBinding,
        attr_count: u32,
        attrs: *const VertAttr,
    }
    #[repr(C)]
    struct Ia {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        topo: u32,
        restart: u32,
    }
    #[repr(C)]
    struct ViewportState {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        vp_count: u32,
        vps: *const c_void,
        sc_count: u32,
        scs: *const c_void,
    }
    #[repr(C)]
    struct Raster {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        depth_clamp: u32,
        discard: u32,
        poly: u32,
        cull: u32,
        front: u32,
        depth_bias: u32,
        bias_const: f32,
        bias_clamp: f32,
        bias_slope: f32,
        line: f32,
    }
    #[repr(C)]
    struct Ms {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        samples: u32,
        sample_shading: u32,
        min_sample: f32,
        mask: *const u32,
        alpha_to_cov: u32,
        alpha_to_one: u32,
    }
    #[repr(C)]
    struct Depth {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        test: u32,
        write: u32,
        compare: u32,
        bounds: u32,
        stencil: u32,
        front_fail: u32,
        front_pass: u32,
        front_depth_fail: u32,
        front_compare: u32,
        front_cmp_mask: u32,
        front_write_mask: u32,
        front_ref: u32,
        back_fail: u32,
        back_pass: u32,
        back_depth_fail: u32,
        back_compare: u32,
        back_cmp_mask: u32,
        back_write_mask: u32,
        back_ref: u32,
        min: f32,
        max: f32,
    }
    #[repr(C)]
    struct Blend {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        logic: u32,
        logic_op: u32,
        att_count: u32,
        atts: *const c_void,
        blend: [f32; 4],
    }
    #[repr(C)]
    struct Dyn {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        count: u32,
        states: *const u32,
    }
    #[repr(C)]
    struct Pipe {
        s_type: i32,
        next: *const c_void,
        flags: u32,
        stage_count: u32,
        stages: *const Stage,
        vertex: *const VertInfo,
        ia: *const Ia,
        tess: *const c_void,
        viewport: *const ViewportState,
        raster: *const Raster,
        ms: *const Ms,
        depth: *const Depth,
        blend: *const Blend,
        dynamic: *const Dyn,
        layout: Handle,
        pass: Handle,
        subpass: u32,
        base: Handle,
        base_index: i32,
    }

    let vert_mod = gpu.shader(vert_spv)?;
    let frag_mod = match gpu.shader(frag_spv) {
        Ok(m) => m,
        Err(err) => {
            // SAFETY: `vert_mod` was just created and is unused.
            unsafe { (gpu.fns.destroy_shader)(gpu.device, vert_mod, null()); }
            return Err(err);
        }
    };

    let entry = c"main".as_ptr();
    let stages = [
        Stage { s_type: 18, next: null(), flags: 0, stage: VERTEX_STAGE_BIT, module: vert_mod, name: entry, spec: null() },
        Stage { s_type: 18, next: null(), flags: 0, stage: FRAGMENT_STAGE_BIT, module: frag_mod, name: entry, spec: null() },
    ];
    let stride = u32::try_from(size_of::<NaniteClusterVertex>()).unwrap_or(48);
    let vbind = VertBinding { binding: 0, stride, input_rate: 0 };
    let vattrs = [
        VertAttr { location: 0, binding: 0, format: 109, offset: 0 },  // R32G32B32A32_SFLOAT (pos_u)
        VertAttr { location: 1, binding: 0, format: 107, offset: 32 }, // R32G32B32A32_UINT (color_skin)
        VertAttr { location: 2, binding: 0, format: 100, offset: 28 }, // R32_SFLOAT (uv.y)
    ];
    let vert_info = VertInfo {
        s_type: 19,
        next: null(),
        flags: 0,
        bind_count: u32::from(with_vertex_pos),
        binds: if with_vertex_pos { from_ref(&vbind) } else { null() },
        attr_count: if with_vertex_pos { 3 } else { 0 },
        attrs: if with_vertex_pos { vattrs.as_ptr() } else { null() },
    };
    let ia = Ia { s_type: 20, next: null(), flags: 0, topo: 3, restart: 0 };
    let viewport = ViewportState { s_type: 22, next: null(), flags: 0, vp_count: 1, vps: null(), sc_count: 1, scs: null() };
    let raster = Raster {
        s_type: 23, next: null(), flags: 0, depth_clamp: 0, discard: 0, poly: 0,
        cull: 0, front: 0, depth_bias: 0, bias_const: 0.0, bias_clamp: 0.0, bias_slope: 0.0, line: 1.0,
    };
    let ms = Ms {
        s_type: 24, next: null(), flags: 0, samples: 1, sample_shading: 0,
        min_sample: 0.0, mask: null(), alpha_to_cov: 0, alpha_to_one: 0,
    };
    let depth = Depth {
        s_type: 25, next: null(), flags: 0,
        test: u32::from(depth_write_greater),
        write: u32::from(depth_write_greater),
        compare: 4, // VK_COMPARE_OP_GREATER (Reversed-Z)
        bounds: 0, stencil: 0,
        front_fail: 0, front_pass: 0, front_depth_fail: 0, front_compare: 0,
        front_cmp_mask: 0, front_write_mask: 0, front_ref: 0,
        back_fail: 0, back_pass: 0, back_depth_fail: 0, back_compare: 0,
        back_cmp_mask: 0, back_write_mask: 0, back_ref: 0,
        min: 0.0, max: 1.0,
    };
    let blend = Blend {
        s_type: 26, next: null(), flags: 0, logic: 0, logic_op: 0,
        att_count: 0, atts: null(), blend: [0.0; 4],
    };
    let dyn_states = [0_u32, 1];
    let dynamic = Dyn { s_type: 27, next: null(), flags: 0, count: 2, states: dyn_states.as_ptr() };
    let pipe = Pipe {
        s_type: 28, next: null(), flags: 0, stage_count: 2, stages: stages.as_ptr(),
        vertex: from_ref(&vert_info), ia: from_ref(&ia), tess: null(),
        viewport: from_ref(&viewport), raster: from_ref(&raster), ms: from_ref(&ms),
        depth: from_ref(&depth), blend: from_ref(&blend), dynamic: from_ref(&dynamic),
        layout: pipe_layout, pass: render_pass, subpass: 0, base: null_mut(), base_index: -1,
    };
    let mut pipeline = null_mut();
    // SAFETY: `pipe` follows Vulkan 1.0 `VkGraphicsPipelineCreateInfo` ABI; modules are destroyed immediately after.
    let res = unsafe {
        let status = (gpu.fns.create_pipelines)(
            gpu.device,
            gpu.pipeline_cache,
            1,
            from_ref(&pipe).cast(),
            null(),
            &mut pipeline,
        );
        (gpu.fns.destroy_shader)(gpu.device, vert_mod, null());
        (gpu.fns.destroy_shader)(gpu.device, frag_mod, null());
        check(status, label)
    };
    res?;
    Ok(pipeline)
}

fn load_draw_indexed_indirect_count(gpu: &Gpu) -> Option<FnDrawIndexedIndirectCount> {
    if !gpu.draw_indirect_count {
        return None;
    }
    // SAFETY: `vkGetDeviceProcAddr` is valid for `gpu.device` and returns either null or the matching fn ptr.
    unsafe {
        let khr = (gpu.get_device)(gpu.device, c"vkCmdDrawIndexedIndirectCountKHR".as_ptr());
        if !khr.is_null() {
            return Some(std::mem::transmute::<*const c_void, FnDrawIndexedIndirectCount>(khr));
        }
        let core = (gpu.get_device)(gpu.device, c"vkCmdDrawIndexedIndirectCount".as_ptr());
        if !core.is_null() {
            return Some(std::mem::transmute::<*const c_void, FnDrawIndexedIndirectCount>(core));
        }
    }
    None
}

pub(super) fn ensure_hw_vis_pipeline(gpu: &Gpu, hw: &mut HwVisStage) -> Result<(), String> {
    if !hw.pipeline.is_null() {
        return Ok(());
    }
    hw.render_pass = create_render_pass_zero_att(gpu)?;
    let bindings = [
        BindingDesc { binding: 0, kind: DESC_STORAGE_BUFFER, count: 1, stages: FRAGMENT_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 1, kind: DESC_STORAGE_BUFFER, count: 1, stages: VERTEX_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 2, kind: DESC_STORAGE_BUFFER, count: 1, stages: VERTEX_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 3, kind: DESC_STORAGE_BUFFER, count: 1, stages: VERTEX_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 4, kind: DESC_STORAGE_BUFFER, count: 1, stages: VERTEX_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 5, kind: DESC_STORAGE_BUFFER, count: 1, stages: VERTEX_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 6, kind: DESC_UNIFORM_BUFFER, count: 1, stages: VERTEX_STAGE_BIT | FRAGMENT_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 7, kind: DESC_STORAGE_BUFFER, count: 1, stages: VERTEX_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 8, kind: DESC_STORAGE_BUFFER, count: 1, stages: VERTEX_STAGE_BIT | FRAGMENT_STAGE_BIT, samplers: null() },
        BindingDesc { binding: 9, kind: DESC_COMBINED_SAMPLER, count: 1, stages: FRAGMENT_STAGE_BIT, samplers: null() },
    ];
    let (dl, dp, sets) = create_desc_layout_and_sets(gpu, &bindings, 2, "nanite hw vis desc")?;
    hw.desc_layout = dl;
    hw.desc_pool = dp;
    hw.desc_sets = [
        sets.first().copied().unwrap_or(null_mut()),
        sets.get(1).copied().unwrap_or(null_mut()),
    ];
    let ranges = [
        PushRange { stages: VERTEX_STAGE_BIT, offset: 0, size: 64 },
        PushRange { stages: FRAGMENT_STAGE_BIT, offset: 64, size: 32 },
    ];
    hw.pipe_layout = create_pipe_layout_ranges(gpu, hw.desc_layout, &ranges, "nanite hw vis layout")?;
    hw.pipeline = create_graphics_pipeline(
        gpu,
        VIS_HW_VERT_SPV,
        VIS_HW_FRAG_SPV,
        hw.pipe_layout,
        hw.render_pass,
        true,
        false,
        "nanite hw vis pipeline",
    )?;
    hw.draw_indirect_count_fn = load_draw_indexed_indirect_count(gpu);
    Ok(())
}

pub(super) fn ensure_hw_vis_framebuffer(
    gpu: &Gpu,
    hw: &mut HwVisStage,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let w = width.max(1);
    let h = height.max(1);
    if !hw.fb.is_null() && hw.fb_dims == (w, h) {
        return Ok(());
    }
    if !hw.fb.is_null() {
        // SAFETY: Previous flights referencing `hw.fb` have already been awaited.
        unsafe { (gpu.fns.destroy_framebuffer)(gpu.device, hw.fb, null()); }
        hw.fb = null_mut();
    }
    hw.fb = gpu.make_framebuffer_for(hw.render_pass, &[], w, h)?;
    hw.fb_dims = (w, h);
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "HW VisBuffer descriptor update binds visibility, instances, clusters, materials, atlas, and skinning buffers"
)]
pub(super) fn update_hw_vis_descriptors(
    gpu: &Gpu,
    hw: &HwVisStage,
    bufs: &PersistentBuffers,
    atlas: &AtlasBinding,
    slot: usize,
    skin_bones: Handle,
    skin_transforms: Handle,
) -> Result<(), String> {
    let flight = slot & 1;
    let set = hw.desc_sets[flight];
    if set.is_null() {
        return Ok(());
    }
    write_storage_bindings_from(
        gpu,
        set,
        0,
        &[
            bufs.vis_buffer.buffer,
            bufs.instances[flight].buffer,
            bufs.visible_clusters.buffer,
            bufs.bone_matrices[flight].buffer,
            skin_bones,
            skin_transforms,
        ],
    )?;
    write_ubo_binding(gpu, set, 6, bufs.shade_ubo.buffer);
    write_storage_bindings_from(
        gpu,
        set,
        7,
        &[bufs.clusters.buffer, bufs.materials[flight].buffer],
    )?;
    write_sampler_binding_layout(
        gpu,
        set,
        9,
        atlas.sampler,
        atlas.color_view,
        atlas.color_layout,
    );
    Ok(())
}

#[allow(
    clippy::too_many_arguments,
    reason = "HW VisBuffer pass requires viewport dims, camera matrix, buffers, flight slot, and draw cap"
)]
pub(super) fn record_hw_vis_pass(
    gpu: &Gpu,
    cmd: Handle,
    hw: &HwVisStage,
    bufs: &PersistentBuffers,
    width: u32,
    height: u32,
    view_proj: &[f32; 16],
    scissor: [i32; 4],
    circle_mask: [f32; 4],
    max_hw_draws: u32,
    slot: usize,
) {
    if hw.pipeline.is_null() || hw.fb.is_null() || max_hw_draws == 0 {
        return;
    }
    #[repr(C)]
    struct BeginRp {
        s_type: i32,
        next: *const c_void,
        pass: Handle,
        fb: Handle,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        clear_count: u32,
        clears: *const c_void,
    }
    #[repr(C)]
    struct Viewport {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        min_d: f32,
        max_d: f32,
    }
    #[repr(C)]
    struct Rect2D {
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    }
    let rp_info = BeginRp {
        s_type: 43,
        next: null(),
        pass: hw.render_pass,
        fb: hw.fb,
        x: 0,
        y: 0,
        w: width,
        h: height,
        clear_count: 0,
        clears: null(),
    };
    let vp = Viewport { x: 0.0, y: 0.0, w: u32_to_f32(width), h: u32_to_f32(height), min_d: 0.0, max_d: 1.0 };
    let sc = Rect2D {
        x: scissor[0].max(0),
        y: scissor[1].max(0),
        w: u32::try_from(scissor[2].max(0)).unwrap_or(width),
        h: u32::try_from(scissor[3].max(0)).unwrap_or(height),
    };
    let frag_push = VisHwFragPush {
        width,
        height,
        pad0: 0,
        pad1: 0,
        circle_mask,
    };
    let zero_off: u64 = 0;
    // SAFETY: `cmd` is recording, `hw.fb` matches `width x height`, and buffers are valid.
    unsafe {
        (gpu.fns.cmd_begin_rp)(cmd, from_ref(&rp_info).cast(), 0);
        (gpu.fns.cmd_bind_pipe)(cmd, 0, hw.pipeline);
        (gpu.fns.cmd_viewport)(cmd, 0, 1, from_ref(&vp).cast());
        (gpu.fns.cmd_scissor)(cmd, 0, 1, from_ref(&sc).cast());
        (gpu.fns.cmd_bind_set)(cmd, 0, hw.pipe_layout, 0, 1, from_ref(&hw.desc_sets[slot & 1]), 0, null());
        (gpu.fns.cmd_push)(cmd, hw.pipe_layout, VERTEX_STAGE_BIT, 0, 64, pod_bytes(view_proj).as_ptr().cast());
        (gpu.fns.cmd_push)(cmd, hw.pipe_layout, FRAGMENT_STAGE_BIT, 64, 32, pod_bytes(&frag_push).as_ptr().cast());
        (gpu.fns.cmd_bind_vb)(cmd, 0, 1, from_ref(&bufs.vertices.buffer), from_ref(&zero_off));
        (gpu.fns.cmd_bind_index)(cmd, bufs.indices.buffer, 0, 1); // VK_INDEX_TYPE_UINT32 = 1
        if let Some(draw_count_fn) = hw.draw_indirect_count_fn {
            draw_count_fn(cmd, bufs.hw_indirect.buffer, 0, bufs.queue_cnt.buffer, 12, max_hw_draws, 20);
        } else {
            let capped = max_hw_draws.min(65_536);
            (gpu.fns.cmd_draw_indexed_indirect)(cmd, bufs.hw_indirect.buffer, 0, capped, 20);
        }
        (gpu.fns.cmd_end_rp)(cmd);
    }
}

pub(super) fn ensure_depth_resolve_pipeline(
    gpu: &Gpu,
    dr: &mut DepthResolveStage,
) -> Result<(), String> {
    if !dr.pipeline.is_null() {
        return Ok(());
    }
    dr.render_pass = create_render_pass_depth_only(gpu)?;
    let bindings = [BindingDesc {
        binding: 0,
        kind: DESC_STORAGE_BUFFER,
        count: 1,
        stages: FRAGMENT_STAGE_BIT,
        samplers: null(),
    }];
    let (dl, dp, ds) = create_desc_layout_and_set(gpu, &bindings, "nanite depth resolve desc")?;
    dr.desc_layout = dl;
    dr.desc_pool = dp;
    dr.desc_set = ds;
    let ranges = [PushRange { stages: FRAGMENT_STAGE_BIT, offset: 0, size: 8 }];
    dr.pipe_layout =
        create_pipe_layout_ranges(gpu, dr.desc_layout, &ranges, "nanite depth resolve layout")?;
    dr.pipeline = create_graphics_pipeline(
        gpu,
        NANITE_DEPTH_RESOLVE_VERT_SPV,
        NANITE_DEPTH_RESOLVE_FRAG_SPV,
        dr.pipe_layout,
        dr.render_pass,
        false,
        true,
        "nanite depth resolve pipeline",
    )?;
    Ok(())
}

pub(super) fn ensure_depth_resolve_framebuffer(
    gpu: &Gpu,
    dr: &mut DepthResolveStage,
    depth_view: Handle,
    width: u32,
    height: u32,
) -> Result<Handle, String> {
    if depth_view.is_null() {
        return Ok(null_mut());
    }
    for &(v, w, h, fb) in &dr.fbs {
        if v == depth_view && w == width && h == height && !fb.is_null() {
            return Ok(fb);
        }
    }
    let slot = dr.next_fb_slot % dr.fbs.len();
    dr.next_fb_slot = dr.next_fb_slot.wrapping_add(1);
    if !dr.fbs[slot].3.is_null() {
        // SAFETY: Other flights have been awaited before updating framebuffers.
        unsafe { (gpu.fns.destroy_framebuffer)(gpu.device, dr.fbs[slot].3, null()); }
    }
    let fb = gpu.make_framebuffer_for(dr.render_pass, &[depth_view], width, height)?;
    dr.fbs[slot] = (depth_view, width, height, fb);
    Ok(fb)
}

pub(super) fn update_depth_resolve_descriptors(
    gpu: &Gpu,
    dr: &DepthResolveStage,
    bufs: &PersistentBuffers,
) -> Result<(), String> {
    if dr.desc_set.is_null() {
        return Ok(());
    }
    write_storage_bindings_from(gpu, dr.desc_set, 0, &[bufs.vis_buffer.buffer])
}

pub(super) fn record_depth_resolve_pass(
    gpu: &Gpu,
    cmd: Handle,
    dr: &DepthResolveStage,
    fb: Handle,
    width: u32,
    height: u32,
) {
    if dr.pipeline.is_null() || fb.is_null() {
        return;
    }
    #[repr(C)]
    struct BeginRp {
        s_type: i32,
        next: *const c_void,
        pass: Handle,
        fb: Handle,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        clear_count: u32,
        clears: *const c_void,
    }
    #[repr(C)]
    struct Viewport {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        min_d: f32,
        max_d: f32,
    }
    #[repr(C)]
    struct Rect2D {
        x: i32,
        y: i32,
        w: u32,
        h: u32,
    }
    cmd_memory_barrier(
        gpu,
        cmd,
        EARLY_FRAG_STAGE | LATE_FRAG_STAGE,
        EARLY_FRAG_STAGE | LATE_FRAG_STAGE,
        DEPTH_WRITE,
        DEPTH_READ | DEPTH_WRITE,
    );
    let rp_info = BeginRp {
        s_type: 43,
        next: null(),
        pass: dr.render_pass,
        fb,
        x: 0,
        y: 0,
        w: width,
        h: height,
        clear_count: 0,
        clears: null(),
    };
    let vp = Viewport { x: 0.0, y: 0.0, w: u32_to_f32(width), h: u32_to_f32(height), min_d: 0.0, max_d: 1.0 };
    let sc = Rect2D { x: 0, y: 0, w: width, h: height };
    let push = DepthResolvePush { width, height };
    // SAFETY: `cmd` is recording, `self.depth` is in `DEPTH_STENCIL_ATTACHMENT_OPTIMAL`, and `fb` matches `width x height`.
    unsafe {
        (gpu.fns.cmd_begin_rp)(cmd, from_ref(&rp_info).cast(), 0);
        (gpu.fns.cmd_bind_pipe)(cmd, 0, dr.pipeline);
        (gpu.fns.cmd_viewport)(cmd, 0, 1, from_ref(&vp).cast());
        (gpu.fns.cmd_scissor)(cmd, 0, 1, from_ref(&sc).cast());
        (gpu.fns.cmd_bind_set)(cmd, 0, dr.pipe_layout, 0, 1, from_ref(&dr.desc_set), 0, null());
        (gpu.fns.cmd_push)(cmd, dr.pipe_layout, FRAGMENT_STAGE_BIT, 0, 8, pod_bytes(&push).as_ptr().cast());
        (gpu.fns.cmd_draw)(cmd, 3, 1, 0, 0);
        (gpu.fns.cmd_end_rp)(cmd);
    }
    cmd_memory_barrier(
        gpu,
        cmd,
        LATE_FRAG_STAGE,
        EARLY_FRAG_STAGE | LATE_FRAG_STAGE | COMPUTE_STAGE,
        DEPTH_WRITE,
        DEPTH_READ | DEPTH_WRITE | SHADER_READ,
    );
}

fn make_mip_view(gpu: &Gpu, image: Handle, format: i32, base_mip: u32, levels: u32) -> Result<Handle, String> {
    #[repr(C)]
    struct Comp { r: u32, g: u32, b: u32, a: u32 }
    #[repr(C)]
    struct Range { aspect: u32, mip: u32, levels: u32, layer: u32, layers: u32 }
    #[repr(C)]
    struct Info {
        s_type: i32, next: *const c_void, flags: u32, image: Handle,
        view_type: u32, format: i32, comp: Comp, range: Range,
    }
    let info = Info {
        s_type: 15,
        next: null(),
        flags: 0,
        image,
        view_type: 1,
        format,
        comp: Comp { r: 0, g: 0, b: 0, a: 0 },
        range: Range { aspect: 1, mip: base_mip, levels: levels.max(1), layer: 0, layers: 1 },
    };
    let mut view = null_mut();
    // SAFETY: `info` is a valid `VkImageViewCreateInfo` for a 2D color mip slice.
    unsafe {
        check(
            (gpu.fns.create_image_view)(gpu.device, from_ref(&info).cast(), null(), &mut view),
            "nanite hiz mip view",
        )?;
    }
    Ok(view)
}

pub(super) fn ensure_hiz_pyramid(
    gpu: &Gpu,
    bufs: &mut PersistentBuffers,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let w = width.max(1);
    let h = height.max(1);
    if bufs.sampler.is_null() {
        bufs.sampler = gpu.make_sampler()?;
        bufs.buf_generation = bufs.buf_generation.wrapping_add(1);
    }
    if !bufs.hiz_image.image.is_null() && bufs.hiz_dims == (w, h) {
        return Ok(());
    }
    for view in bufs.hiz_mip_views.drain(..) {
        if !view.is_null() {
            // SAFETY: Previous flights referencing Hi-Z mip views have completed.
            unsafe { (gpu.fns.destroy_image_view)(gpu.device, view, null()); }
        }
    }
    gpu.destroy_image(&mut bufs.hiz_image);

    let max_dim = w.max(h);
    let mips = (32_u32.saturating_sub(max_dim.leading_zeros())).clamp(1, 16);

    #[repr(C)]
    struct Extent { w: u32, h: u32, d: u32 }
    #[repr(C)]
    struct ImgInfo {
        s_type: i32, next: *const c_void, flags: u32, image_type: u32, format: i32,
        extent: Extent, mips: u32, layers: u32, samples: u32, tiling: u32,
        usage: u32, sharing: u32, queue_count: u32, queues: *const u32, initial: u32,
    }
    let info = ImgInfo {
        s_type: 14, next: null(), flags: 0, image_type: 1,
        format: 100, // VK_FORMAT_R32_SFLOAT
        extent: Extent { w, h, d: 1 },
        mips, layers: 1, samples: 1, tiling: 0,
        usage: 0x4 | 0x8, // SAMPLED | STORAGE
        sharing: 0, queue_count: 0, queues: null(), initial: 0,
    };
    let mut image = null_mut();
    // SAFETY: `info` is a valid `VkImageCreateInfo` for a multi-mip R32_SFLOAT 2D image.
    let (memory, full_view) = unsafe {
        check(
            (gpu.fns.create_image)(gpu.device, from_ref(&info).cast(), null(), &mut image),
            "nanite hiz image",
        )?;
        let mut req = [0_u8; 24];
        (gpu.fns.image_reqs)(gpu.device, image, req.as_mut_ptr());
        let size = u64::from_ne_bytes(req[0..8].try_into().unwrap_or([0; 8]));
        let bits = u32::from_ne_bytes(req[16..20].try_into().unwrap_or([0; 4]));
        let mem = gpu.alloc(size, bits, Memory::Device, "nanite hiz memory")?;
        check((gpu.fns.bind_image)(gpu.device, image, mem, 0), "nanite hiz bind")?;
        let full = make_mip_view(gpu, image, 100, 0, mips)?;
        (mem, full)
    };

    let mut mip_views = Vec::with_capacity(usize::try_from(mips).unwrap_or(1));
    for m in 0..mips {
        mip_views.push(make_mip_view(gpu, image, 100, m, 1)?);
    }

    bufs.hiz_image = Image { image, view: full_view, memory };
    bufs.hiz_mip_views = mip_views;
    bufs.hiz_dims = (w, h);
    bufs.hiz_mips = mips;
    bufs.hiz_ready = false;
    bufs.hiz_populated = false;
    bufs.prev_view_proj = None;
    bufs.buf_generation = bufs.buf_generation.wrapping_add(1);
    Ok(())
}

pub(super) fn update_hiz_descriptors(
    gpu: &Gpu,
    pipes: &PersistentPipelines,
    bufs: &PersistentBuffers,
) -> Result<(), String> {
    if pipes.vis_to_hiz.desc_set.is_null() || bufs.hiz_mip_views.is_empty() {
        return Ok(());
    }
    write_storage_bindings_from(gpu, pipes.vis_to_hiz.desc_set, 0, &[bufs.vis_buffer.buffer])?;
    write_storage_image_binding(gpu, pipes.vis_to_hiz.desc_set, 1, bufs.hiz_mip_views[0]);
    for m in 1..bufs.hiz_mip_views.len() {
        if let Some(&set) = pipes.hiz_reduce_sets.get(m - 1) {
            write_sampler_binding(gpu, set, 0, bufs.sampler, bufs.hiz_mip_views[m - 1]);
            write_storage_image_binding(gpu, set, 1, bufs.hiz_mip_views[m]);
        }
    }
    Ok(())
}

pub(super) fn record_hiz_build(
    gpu: &Gpu,
    cmd: Handle,
    pipes: &PersistentPipelines,
    bufs: &mut PersistentBuffers,
    width: u32,
    height: u32,
) {
    if pipes.vis_to_hiz.pipeline.is_null()
        || pipes.hiz_reduce.pipeline.is_null()
        || bufs.hiz_image.image.is_null()
        || bufs.hiz_mips == 0
    {
        return;
    }

    let old_layout = if bufs.hiz_ready { 5 } else { 0 };
    let old_access = if bufs.hiz_ready { SHADER_READ } else { 0 };
    cmd_image_layout_range(
        gpu, cmd, bufs.hiz_image.image, old_layout, 1,
        COMPUTE_STAGE, COMPUTE_STAGE, old_access, SHADER_WRITE, 0, bufs.hiz_mips,
    );

    let push0 = VisToHizPush { width, height };
    bind_compute(gpu, cmd, &pipes.vis_to_hiz);
    // SAFETY: `cmd` is recording and mip 0 is in `GENERAL` layout.
    unsafe {
        (gpu.fns.cmd_push)(cmd, pipes.vis_to_hiz.pipe_layout, 0x20, 0, 8, pod_bytes(&push0).as_ptr().cast());
        (gpu.fns.cmd_dispatch)(cmd, width.div_ceil(8).max(1), height.div_ceil(8).max(1), 1);
    }
    cmd_image_layout_range(
        gpu, cmd, bufs.hiz_image.image, 1, 5,
        COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ, 0, 1,
    );

    let mut src_w = width;
    let mut src_h = height;
    for m in 1..bufs.hiz_mips {
        let dst_w = (src_w / 2).max(1);
        let dst_h = (src_h / 2).max(1);
        let set_idx = usize::try_from(m - 1).unwrap_or(0);
        if let Some(&set) = pipes.hiz_reduce_sets.get(set_idx) {
            let push = HizReducePush { src_w, src_h, dst_w, dst_h };
            // SAFETY: mip `m - 1` is `SHADER_READ_ONLY_OPTIMAL` and mip `m` is `GENERAL`.
            unsafe {
                (gpu.fns.cmd_bind_pipe)(cmd, 1, pipes.hiz_reduce.pipeline);
                (gpu.fns.cmd_bind_set)(cmd, 1, pipes.hiz_reduce.pipe_layout, 0, 1, from_ref(&set), 0, null());
                (gpu.fns.cmd_push)(cmd, pipes.hiz_reduce.pipe_layout, 0x20, 0, 16, pod_bytes(&push).as_ptr().cast());
                (gpu.fns.cmd_dispatch)(cmd, dst_w.div_ceil(8).max(1), dst_h.div_ceil(8).max(1), 1);
            }
        }
        cmd_image_layout_range(
            gpu, cmd, bufs.hiz_image.image, 1, 5,
            COMPUTE_STAGE, COMPUTE_STAGE, SHADER_WRITE, SHADER_READ, m, 1,
        );
        src_w = dst_w;
        src_h = dst_h;
    }

    bufs.hiz_ready = true;
    bufs.hiz_populated = true;
}
