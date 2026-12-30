use std::ffi::c_void;

use super::{check, Gpu, Handle};

pub(super) fn make_hdr_pass(gpu: &Gpu) -> Result<Handle, String> {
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
    struct Dep {
        src: u32,
        dst: u32,
        src_stage: u32,
        dst_stage: u32,
        src_access: u32,
        dst_access: u32,
        flags: u32,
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
        deps: *const Dep,
    }
    // RGBA16F. Cleared, then left in shader-read for the composite.
    let att = Att {
        flags: 0,
        format: 97,
        samples: 1,
        load: 1,
        store: 0,
        stencil_load: 1,
        stencil_store: 1,
        initial: 0,
        final_layout: 5,
    };
    let color = Ref {
        attachment: 0,
        layout: 2,
    };
    let sub = Subpass {
        flags: 0,
        pipeline: 0,
        input_count: 0,
        input: std::ptr::null(),
        color_count: 1,
        color: &color,
        resolve: std::ptr::null(),
        depth: std::ptr::null(),
        preserve_count: 0,
        preserve: std::ptr::null(),
    };
    let deps = [
        Dep {
            src: u32::MAX,
            dst: 0,
            src_stage: 0x800 | 0x400,
            dst_stage: 0x400,
            src_access: 0x20,
            dst_access: 0x100,
            flags: 0,
        },
        Dep {
            src: 0,
            dst: u32::MAX,
            src_stage: 0x400,
            dst_stage: 0x800,
            src_access: 0x100,
            dst_access: 0x20,
            flags: 0,
        },
    ];
    let info = Info {
        s_type: 38,
        next: std::ptr::null(),
        flags: 0,
        att_count: 1,
        atts: &att,
        sub_count: 1,
        subs: &sub,
        dep_count: 2,
        deps: deps.as_ptr(),
    };
    let mut pass = std::ptr::null_mut();
    unsafe {
        check(
            (gpu.fns.create_render_pass)(
                gpu.device,
                &info as *const Info as *const u8,
                std::ptr::null(),
                &mut pass,
            ),
            "particle hdr pass",
        )?;
    }
    Ok(pass)
}
