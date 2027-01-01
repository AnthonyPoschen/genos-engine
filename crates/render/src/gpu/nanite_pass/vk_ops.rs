//! Low-level Vulkan barrier, copy, descriptor-write, and readback helpers for [`super::NanitePass`].

use std::ffi::c_void;
use std::ptr::{from_mut, from_ref, null, null_mut};

use super::super::{check, Buffer, Gpu, Handle};

pub(super) const TOP_OF_PIPE_STAGE: u32 = 0x1;
pub(super) const DRAW_INDIRECT_STAGE: u32 = 0x2;
pub(super) const VERTEX_INPUT_STAGE: u32 = 0x4;
pub(super) const VERTEX_SHADER_STAGE: u32 = 0x8;
pub(super) const FRAGMENT_STAGE: u32 = 0x80;
pub(super) const EARLY_FRAG_STAGE: u32 = 0x100;
pub(super) const LATE_FRAG_STAGE: u32 = 0x200;
pub(super) const COMPUTE_STAGE: u32 = 0x800;
pub(super) const TRANSFER_STAGE: u32 = 0x1000;
pub(super) const BOTTOM_OF_PIPE_STAGE: u32 = 0x2000;
pub(super) const HOST_STAGE: u32 = 0x4000;

pub(super) const INDIRECT_READ: u32 = 0x1;
pub(super) const INDEX_READ: u32 = 0x2;
pub(super) const VERTEX_ATTR_READ: u32 = 0x4;
pub(super) const UNIFORM_READ: u32 = 0x8;
pub(super) const SHADER_READ: u32 = 0x20;
pub(super) const SHADER_WRITE: u32 = 0x40;
pub(super) const DEPTH_READ: u32 = 0x200;
pub(super) const DEPTH_WRITE: u32 = 0x400;
pub(super) const TRANSFER_READ: u32 = 0x800;
pub(super) const TRANSFER_WRITE: u32 = 0x1000;
pub(super) const HOST_READ: u32 = 0x2000;
pub(super) const HOST_WRITE: u32 = 0x4000;

pub(super) fn cmd_memory_barrier(
    gpu: &Gpu,
    cmd: Handle,
    src_stage: u32,
    dst_stage: u32,
    src_access: u32,
    dst_access: u32,
) {
    #[repr(C)]
    struct MemBarrier { s_type: i32, next: *const c_void, src_access: u32, dst_access: u32 }
    let barrier = MemBarrier { s_type: 46, next: null(), src_access, dst_access };
    // SAFETY: `cmd` is recording and `barrier` is a valid `VkMemoryBarrier`.
    unsafe {
        (gpu.fns.cmd_barrier)(cmd, src_stage, dst_stage, 0, 1, from_ref(&barrier).cast(), 0, null(), 0, null());
    }
}

pub(super) fn cmd_buffer_barriers(
    gpu: &Gpu,
    cmd: Handle,
    src_stage: u32,
    dst_stage: u32,
    src_access: u32,
    dst_access: u32,
    buffers: &[Handle],
) {
    #[repr(C)]
    struct BufBarrier {
        s_type: i32,
        next: *const c_void,
        src_access: u32,
        dst_access: u32,
        src_family: u32,
        dst_family: u32,
        buffer: Handle,
        offset: u64,
        size: u64,
    }
    if buffers.is_empty() {
        return;
    }
    let mut list = Vec::with_capacity(buffers.len());
    for &buffer in buffers {
        if !buffer.is_null() {
            list.push(BufBarrier {
                s_type: 44, // VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER
                next: null(),
                src_access,
                dst_access,
                src_family: u32::MAX,
                dst_family: u32::MAX,
                buffer,
                offset: 0,
                size: u64::MAX,
            });
        }
    }
    let count = u32::try_from(list.len()).unwrap_or(0);
    if count == 0 {
        return;
    }
    // SAFETY: `cmd` is recording and `list` holds `count` valid `VkBufferMemoryBarrier`s.
    unsafe {
        (gpu.fns.cmd_barrier)(
            cmd,
            src_stage,
            dst_stage,
            0,
            0,
            null(),
            count,
            list.as_ptr().cast(),
            0,
            null(),
        );
    }
}

pub(super) fn cmd_image_layout(
    gpu: &Gpu,
    cmd: Handle,
    image: Handle,
    old_layout: u32,
    new_layout: u32,
    src_stage: u32,
    dst_stage: u32,
    src_access: u32,
    dst_access: u32,
) {
    cmd_image_layout_range(
        gpu, cmd, image, old_layout, new_layout, src_stage, dst_stage, src_access, dst_access, 0, 1,
    );
}

#[allow(
    clippy::too_many_arguments,
    reason = "mirrors VkImageMemoryBarrier fields directly for mip-range transitions"
)]
pub(super) fn cmd_image_layout_range(
    gpu: &Gpu,
    cmd: Handle,
    image: Handle,
    old_layout: u32,
    new_layout: u32,
    src_stage: u32,
    dst_stage: u32,
    src_access: u32,
    dst_access: u32,
    base_mip: u32,
    level_count: u32,
) {
    #[repr(C)]
    struct Range { aspect_mask: u32, base_mip: u32, level_count: u32, base_layer: u32, layer_count: u32 }
    #[repr(C)]
    struct ImgBarrier {
        s_type: i32, next: *const c_void, src_access: u32, dst_access: u32,
        old_layout: u32, new_layout: u32, src_family: u32, dst_family: u32,
        image: Handle, range: Range,
    }
    let barrier = ImgBarrier {
        s_type: 45, next: null(), src_access, dst_access, old_layout, new_layout,
        src_family: u32::MAX, dst_family: u32::MAX, image,
        range: Range { aspect_mask: 1, base_mip, level_count: level_count.max(1), base_layer: 0, layer_count: 1 },
    };
    // SAFETY: `cmd` is recording and `barrier` is a valid `VkImageMemoryBarrier`.
    unsafe {
        (gpu.fns.cmd_barrier)(cmd, src_stage, dst_stage, 0, 0, null(), 0, null(), 1, from_ref(&barrier).cast());
    }
}

pub(super) fn cmd_copy_buffer_to_image(
    gpu: &Gpu,
    cmd: Handle,
    src_buf: Handle,
    src_offset: u64,
    dst_image: Handle,
    width: u32,
    height: u32,
) {
    #[repr(C)]
    struct Layers { aspect_mask: u32, mip_level: u32, base_layer: u32, layer_count: u32 }
    #[repr(C)]
    struct Region {
        buffer_offset: u64, row_length: u32, image_height: u32,
        layers: Layers, offset: [i32; 3], extent: [u32; 3],
    }
    let region = Region {
        buffer_offset: src_offset, row_length: 0, image_height: 0,
        layers: Layers { aspect_mask: 1, mip_level: 0, base_layer: 0, layer_count: 1 },
        offset: [0, 0, 0], extent: [width, height, 1],
    };
    // SAFETY: `cmd` is recording, `dst_image` is in `TRANSFER_DST_OPTIMAL` (7), and `src_buf` fits.
    unsafe { (gpu.fns.cmd_copy_to_image)(cmd, src_buf, dst_image, 7, 1, from_ref(&region).cast()); }
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(super) struct BufferCopyRegion {
    pub(super) src_offset: u64,
    pub(super) dst_offset: u64,
    pub(super) size: u64,
}

pub(super) fn cmd_copy_buffer(
    gpu: &Gpu,
    cmd: Handle,
    src: Handle,
    src_offset: u64,
    dst: Handle,
    dst_offset: u64,
    size: u64,
) {
    let region = BufferCopyRegion { src_offset, dst_offset, size };
    // SAFETY: `cmd` is recording and `region` stays within both `src` and `dst`.
    unsafe { (gpu.fns.cmd_copy_buffer)(cmd, src, dst, 1, from_ref(&region).cast()); }
}

pub(super) fn cmd_copy_buffer_regions(
    gpu: &Gpu,
    cmd: Handle,
    src: Handle,
    dst: Handle,
    regions: &[BufferCopyRegion],
) {
    let count = u32::try_from(regions.len()).unwrap_or(0);
    if count == 0 {
        return;
    }
    // SAFETY: `cmd` is recording and every region stays within `src` and `dst` with non-overlapping dst ranges.
    unsafe { (gpu.fns.cmd_copy_buffer)(cmd, src, dst, count, regions.as_ptr().cast()); }
}

pub(super) fn read_u32s(gpu: &Gpu, buffer: &Buffer, byte_offset: u64, count: usize) -> Result<Vec<u32>, String> {
    let byte_len = count.checked_mul(4).ok_or_else(|| "nanite readback size overflow".to_string())?;
    let byte_len_u64 = u64::try_from(byte_len).map_err(|_| "nanite readback u64 overflow".to_string())?;
    let end = byte_offset.checked_add(byte_len_u64).ok_or_else(|| "nanite readback offset overflow".to_string())?;
    if end > buffer.size {
        return Err("nanite readback buffer too small".to_string());
    }
    let mut raw = vec![0_u8; byte_len];
    let mut mapped: *mut c_void = null_mut();
    // SAFETY: `buffer` is a host-visible `Memory::Readback` buffer whose GPU writes completed.
    unsafe {
        check((gpu.fns.map_mem)(gpu.device, buffer.memory, 0, end, 0, from_mut(&mut mapped)), "map nanite readback")?;
        let off = usize::try_from(byte_offset).unwrap_or(0);
        std::ptr::copy_nonoverlapping(mapped.cast::<u8>().add(off), raw.as_mut_ptr(), byte_len);
        (gpu.fns.unmap_mem)(gpu.device, buffer.memory);
    }
    Ok(raw.chunks_exact(4).map(|c| u32::from_ne_bytes(<[u8; 4]>::try_from(c).unwrap_or([0; 4]))).collect())
}

pub(super) fn write_ubo_binding(gpu: &Gpu, set: Handle, binding_idx: u32, buffer: Handle) {
    #[repr(C)]
    struct BufInfo { buffer: Handle, offset: u64, range: u64 }
    #[repr(C)]
    struct Write {
        s_type: i32, next: *const c_void, set: Handle, binding: u32, element: u32,
        count: u32, kind: u32, image: *const c_void, buffer: *const BufInfo, texel: *const c_void,
    }
    let info = BufInfo { buffer, offset: 0, range: u64::MAX };
    let write = Write {
        s_type: 35, next: null(), set, binding: binding_idx, element: 0, count: 1,
        kind: 6, image: null(), buffer: from_ref(&info), texel: null(),
    };
    // SAFETY: `write` points to live `info` for `set`.
    unsafe { (gpu.fns.update_desc)(gpu.device, 1, from_ref(&write).cast(), 0, null()); }
}

pub(super) fn write_sampler_binding(gpu: &Gpu, set: Handle, binding_idx: u32, sampler: Handle, view: Handle) {
    write_sampler_binding_layout(gpu, set, binding_idx, sampler, view, 5);
}

pub(super) fn write_sampler_binding_layout(
    gpu: &Gpu,
    set: Handle,
    binding_idx: u32,
    sampler: Handle,
    view: Handle,
    layout: u32,
) {
    #[repr(C)]
    struct ImgInfo { sampler: Handle, view: Handle, layout: u32 }
    #[repr(C)]
    struct Write {
        s_type: i32, next: *const c_void, set: Handle, binding: u32, element: u32,
        count: u32, kind: u32, image: *const ImgInfo, buffer: *const c_void, texel: *const c_void,
    }
    let info = ImgInfo { sampler, view, layout };
    let write = Write {
        s_type: 35, next: null(), set, binding: binding_idx, element: 0, count: 1,
        kind: 1, image: from_ref(&info), buffer: null(), texel: null(),
    };
    // SAFETY: `write` points to live `info` for `set`.
    unsafe { (gpu.fns.update_desc)(gpu.device, 1, from_ref(&write).cast(), 0, null()); }
}

pub(super) fn write_storage_image_binding(gpu: &Gpu, set: Handle, binding_idx: u32, view: Handle) {
    #[repr(C)]
    struct ImgInfo { sampler: Handle, view: Handle, layout: u32 }
    #[repr(C)]
    struct Write {
        s_type: i32, next: *const c_void, set: Handle, binding: u32, element: u32,
        count: u32, kind: u32, image: *const ImgInfo, buffer: *const c_void, texel: *const c_void,
    }
    let info = ImgInfo { sampler: null_mut(), view, layout: 1 };
    let write = Write {
        s_type: 35, next: null(), set, binding: binding_idx, element: 0, count: 1,
        kind: 3, image: from_ref(&info), buffer: null(), texel: null(),
    };
    // SAFETY: `write` points to live `info` for `set`.
    unsafe { (gpu.fns.update_desc)(gpu.device, 1, from_ref(&write).cast(), 0, null()); }
}
