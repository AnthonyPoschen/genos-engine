//! Persistent GPU buffer, image, and uniform structs for [`super::NanitePass`].

use std::mem::size_of;
use std::ptr::{null, null_mut};

use super::super::{Buffer, Gpu, Handle, Image, Memory};
use crate::gpu_scene::GpuInstanceRecord;
use crate::nanite_vis::{GpuClusterRecord, GpuInstanceTransform, INVALID_GPU_ID};

pub(super) const USAGE_TRANSFER_SRC: u32 = 0x1;
pub(super) const USAGE_TRANSFER_DST: u32 = 0x2;
pub(super) const USAGE_UNIFORM: u32 = 0x10;
pub(super) const USAGE_STORAGE: u32 = 0x20;
pub(super) const USAGE_INDEX: u32 = 0x40;
pub(super) const USAGE_VERTEX: u32 = 0x80;
pub(super) const USAGE_INDIRECT: u32 = 0x100;

pub(super) const MAX_PAGE_REQUESTS: u32 = 4096;
pub(super) const DRAW_INDIRECT_BYTES: u64 = 20;
pub(super) const GBUF_HEADER_BYTES: u64 = 16;
pub(super) const BLADE_WIDTH: u32 = 128;
pub(super) const BLADE_HEIGHT: u32 = 256;
pub(super) const BLADE_BANDS: u32 = 9;

pub(super) fn software_queue_bytes(slots: u64, max_storage_range: u32) -> u64 {
    let visible_slots = slots.min(0x00ff_ffff);
    let plant_bytes = visible_slots * 16;
    if plant_bytes <= u64::from(max_storage_range) {
        plant_bytes
    } else {
        visible_slots.div_ceil(4) * 16
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ClusterCullUniforms {
    pub(super) view_proj: [f32; 16],
    pub(super) prev_view_proj: [f32; 16],
    pub(super) frustum_planes: [[f32; 4]; 6],
    pub(super) cam_pos_and_near: [f32; 4],
    pub(super) prev_cam_and_far: [f32; 4],
    pub(super) viewport_and_lod: [f32; 4],
    pub(super) counts_and_hiz: [u32; 4],
    pub(super) scale_and_capacities: [f32; 4],
    pub(super) inst_and_residency: [u32; 4],
    pub(super) raster_size: [u32; 4],
    pub(super) pixel_axes: [[f32; 4]; 2],
}
const _: () = assert!(size_of::<ClusterCullUniforms>() == 368);

pub(super) fn pixel_axes(vp: &[f32; 16], viewport: [u32; 2]) -> [[f32; 4]; 2] {
    let Some(extent) = crate::pack::PixelExtent::new(vp, viewport) else {
        return [[0.; 4]; 2];
    };
    // The offset stored with each instance is an L1 distance from the pivot.
    let depth_scale = vp[3].abs().max(vp[7].abs()).max(vp[11].abs());
    extent.axes.map(|[x, y, z]| [x, y, z, depth_scale])
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct CullPush {
    pub(super) pass_mode: u32,
}
const _: () = assert!(size_of::<CullPush>() == 4);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct SwRasterUniforms {
    pub(super) view_proj: [f32; 16],
    pub(super) viewport_and_count: [u32; 4],
    pub(super) scissor_rect: [u32; 4],
    pub(super) circle_mask: [f32; 4],
}
const _: () = assert!(size_of::<SwRasterUniforms>() == 112);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct VoxelRasterUniforms {
    pub(super) view_proj: [f32; 16],
    pub(super) viewport_and_count: [u32; 4],
    pub(super) projection_params: [f32; 4],
}
const _: () = assert!(size_of::<VoxelRasterUniforms>() == 96);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ShadeUniforms {
    pub(super) view_proj: [f32; 16],
    pub(super) cam_pos_and_pad: [f32; 4],
    pub(super) viewport_and_bin: [u32; 4],
    pub(super) mesh_and_atlas: [u32; 4],
    pub(super) atlas_grids: [i32; 4],
    pub(super) view_forward_and_ortho: [f32; 4],
    pub(super) atlas_bases: [u32; 4],
    pub(super) world_origin_and_pad: [f32; 4],
    pub(super) scope_portal_a: [f32; 4],
    pub(super) scope_portal_b: [f32; 4],
    pub(super) scope_portal_c: [f32; 4],
}
const _: () = assert!(size_of::<ShadeUniforms>() == 224);

type DetailLattice = [[f32; 4]; 8 * 14 * 9];
const SHADE_BYTES: usize = size_of::<ShadeUniforms>() + size_of::<DetailLattice>();
const _: () = assert!(SHADE_BYTES <= 16 * 1024);

fn detail_lattice() -> DetailLattice {
    const ROW: u32 = 0x9e37_79b9;
    const SLICE: u32 = 0x85eb_ca6b;
    std::array::from_fn(|index| {
        let index = u32::try_from(index).unwrap_or_default();
        let z = (index % 9).wrapping_sub(4);
        let x = (index / 9 % 8).wrapping_sub(4);
        let y = (index / 72).wrapping_sub(2);
        let cell = x.wrapping_add(y.wrapping_mul(ROW)).wrapping_add(z.wrapping_mul(SLICE));
        [0, 1, ROW, ROW + 1].map(|offset| {
            let h = cell.wrapping_add(offset);
            let h = (h ^ (h >> 16)).wrapping_mul(0x7feb_352d);
            let h = (h ^ (h >> 15)).wrapping_mul(0x846c_a68b);
            u32_to_f32(h ^ (h >> 16)) * (1. / 2_147_483_648.) - 1.
        })
    })
}

pub(super) fn ensure_shade_buffer(gpu: &Gpu, slot: &mut Buffer, generation: &mut u64) -> Result<(), String> {
    let previous = *generation;
    let size = u64::try_from(SHADE_BYTES).unwrap_or(16_384);
    ensure_buffer(gpu, slot, generation, size, USAGE_UNIFORM | USAGE_TRANSFER_DST, Memory::Upload)?;
    if previous != *generation {
        let offset = u64::try_from(size_of::<ShadeUniforms>()).unwrap_or(224);
        let lattice = detail_lattice();
        if let Err(error) = gpu.write_buffer_at(slot, offset, super::super::pod_slice(&lattice)) {
            gpu.destroy_buffer(slot);
            return Err(error);
        }
    }
    Ok(())
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct VisHwFragPush {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) pad0: u32,
    pub(super) pad1: u32,
    pub(super) circle_mask: [f32; 4],
}
const _: () = assert!(size_of::<VisHwFragPush>() == 32);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct DepthResolvePush {
    pub(super) width: u32,
    pub(super) height: u32,
}
const _: () = assert!(size_of::<DepthResolvePush>() == 8);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct VisToHizPush {
    pub(super) width: u32,
    pub(super) height: u32,
}
const _: () = assert!(size_of::<VisToHizPush>() == 8);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct HizReducePush {
    pub(super) src_w: u32,
    pub(super) src_h: u32,
    pub(super) dst_w: u32,
    pub(super) dst_h: u32,
}
const _: () = assert!(size_of::<HizReducePush>() == 16);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ClassifyPush {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) max_materials: u32,
    pub(super) bin_capacity: u32,
    pub(super) pass_mode: u32,
}
const _: () = assert!(size_of::<ClassifyPush>() == 20);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ShadeArgsPush {
    pub(super) material_count: u32,
    pub(super) bin_capacity: u32,
}
const _: () = assert!(size_of::<ShadeArgsPush>() == 8);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct ShadePush {
    pub(super) material_count: u32,
}
const _: () = assert!(size_of::<ShadePush>() == 4);

#[derive(Clone, Copy, Default)]
pub(super) struct LiveProfileMeta {
    pub(super) plant_work: crate::nanite_world::PlantWork,
    pub(super) proxy_work: [usize; 2],
    pub(super) frame: u64,
    pub(super) candidates: u32,
    pub(super) candidate_bytes: usize,
    pub(super) instances: u32,
    pub(super) materials: u32,
    pub(super) voxels: u32,
    pub(super) pool_clusters: u32,
    pub(super) pool_free_bytes: u64,
    pub(super) pool_evictions: u64,
    pub(super) bg_ready: u64,
    pub(super) page_reqs: u32,
    pub(super) stream_bytes: u64,
    pub(super) hiz_mode: u8,
    pub(super) legacy_draws: u32,
    pub(super) legacy_strand_tris: u64,
    pub(super) legacy_cutoff_tris: u64,
    pub(super) legacy_occ_tris: u64,
    pub(super) legacy_detail_tris: u64,
    pub(super) legacy_finish_tris: u64,
    pub(super) legacy_other_tris: u64,
}

pub(super) struct PersistentBuffers {
    pub(super) cull_ubo: Buffer,
    pub(super) sw_ubo: Buffer,
    pub(super) voxel_ubo: Buffer,
    pub(super) shade_ubo: Buffer,
    /// Persistent append-only `Memory::Device` geometry pools.
    pub(super) clusters: Buffer,
    pub(super) vertices: Buffer,
    pub(super) indices: Buffer,
    pub(super) residency: Buffer,
    /// Per-flight `[2]` `Memory::Staging` transfer buffers for incremental pool deltas.
    pub(super) stage_clusters: [Buffer; 2],
    pub(super) stage_vertices: [Buffer; 2],
    pub(super) stage_indices: [Buffer; 2],
    pub(super) stage_residency: [Buffer; 2],
    pub(super) stage_idle_frames: [u32; 2],
    /// Old `Memory::Device` pool buffers retired after geometric growth copy completes.
    pub(super) retired_pool: [Vec<Buffer>; 2],
    /// Per-flight `[2]` `Memory::Upload` dynamic frame buffers (zero cross-flight stalls).
    pub(super) instances: [Buffer; 2],
    pub(super) materials: [Buffer; 2],
    pub(super) candidates: [Buffer; 2],
    pub(super) voxel_bricks: [Buffer; 2],
    pub(super) bone_matrices: [Buffer; 2],
    pub(super) grass_cover: [Buffer; 2],
    pub(super) uploaded_cover: [Option<std::sync::Weak<[crate::world::BoneDualQuat]>>; 2],
    pub(super) dyn_spheres: [Buffer; 2],
    pub(super) dummy_skin: Buffer,
    pub(super) req_seen: Buffer,
    pub(super) requests: Buffer,
    pub(super) feedback_cnt: Buffer,
    pub(super) hw_indirect: Buffer,
    pub(super) sw_queue: Buffer,
    pub(super) queue_cnt: Buffer,
    pub(super) visible_clusters: Buffer,
    pub(super) post_candidates: Buffer,
    pub(super) post_dispatch: Buffer,
    pub(super) vis_buffer: Buffer,
    pub(super) bin_counts: Buffer,
    pub(super) bin_offsets: Buffer,
    pub(super) bin_cursors: Buffer,
    pub(super) bin_pixels: Buffer,
    pub(super) shade_indirect: Buffer,
    pub(super) gbuf: Buffer,
    pub(super) counts_readback: Buffer,
    pub(super) live_counts_readback: [Buffer; 2],
    pub(super) live_post_readback: [Buffer; 2],
    pub(super) live_feedback_cnt: [Buffer; 2],
    pub(super) live_feedback_reqs: [Buffer; 2],
    pub(super) live_feedback_pending: [bool; 2],
    pub(super) live_profile_pending: [bool; 2],
    pub(super) live_profile_meta: [LiveProfileMeta; 2],
    pub(super) next_legacy_meta: LiveProfileMeta,
    pub(super) gbuf_readback: Buffer,
    pub(super) tex_staging: Buffer,
    pub(super) hiz_image: Image,
    pub(super) hiz_mip_views: Vec<Handle>,
    pub(super) hiz_dims: (u32, u32),
    pub(super) hiz_mips: u32,
    pub(super) hiz_ready: bool,
    pub(super) hiz_populated: bool,
    pub(super) prev_view_proj: Option<([f32; 16], [f32; 3], [f32; 3])>,
    pub(super) color_image: Image,
    pub(super) color_dims: (u32, u32),
    pub(super) color_ready: bool,
    pub(super) normal_image: Image,
    pub(super) normal_ready: bool,
    pub(super) blade_image: Image,
    pub(super) blade_sampler: Handle,
    pub(super) blades_ready: bool,
    pub(super) sampler: Handle,
    pub(super) filtered_sampler: Handle,
    pub(super) filtered_formats: Option<([i32; 2], bool)>,
    pub(super) pool_epoch: u64,
    pub(super) pool_cluster_bytes: u64,
    pub(super) pool_vertex_bytes: u64,
    pub(super) pool_index_bytes: u64,
    pub(super) pool_residency_filled_bytes: u64,
    pub(super) uploaded_revision: u64,
    pub(super) uploaded_instances_hash: u64,
    pub(super) uploaded_residency_bytes: u64,
    pub(super) uploaded_group_offset: u32,
    pub(super) uploaded_instance_count: u32,
    pub(super) uploaded_candidate_count: u32,
    pub(super) uploaded_material_count: u32,
    pub(super) uploaded_voxel_count: u32,
    pub(super) uploaded_bone_count: u32,
    pub(super) uploaded_lod_error_px: f32,
    pub(super) uploaded_sw_raster_tri_px: f32,
    pub(super) uploaded_has_color_override: bool,
    pub(super) buf_generation: u64,
    pub(super) shared_desc_key: u64,
    pub(super) live_desc_key: [u64; 2],
    pub(super) last_hiz_used: bool,
    pub(super) readback_counts_ready: bool,
}

impl Default for PersistentBuffers {
    fn default() -> Self {
        Self {
            cull_ubo: Buffer::empty(), sw_ubo: Buffer::empty(), voxel_ubo: Buffer::empty(),
            shade_ubo: Buffer::empty(), clusters: Buffer::empty(), vertices: Buffer::empty(),
            indices: Buffer::empty(), residency: Buffer::empty(),
            stage_clusters: [Buffer::empty(), Buffer::empty()],
            stage_vertices: [Buffer::empty(), Buffer::empty()],
            stage_indices: [Buffer::empty(), Buffer::empty()],
            stage_residency: [Buffer::empty(), Buffer::empty()],
            stage_idle_frames: [0; 2],
            retired_pool: [Vec::new(), Vec::new()],
            instances: [Buffer::empty(), Buffer::empty()],
            materials: [Buffer::empty(), Buffer::empty()],
            candidates: [Buffer::empty(), Buffer::empty()],
            voxel_bricks: [Buffer::empty(), Buffer::empty()],
            bone_matrices: [Buffer::empty(), Buffer::empty()],
            grass_cover: [Buffer::empty(), Buffer::empty()],
            uploaded_cover: [None, None],
            dyn_spheres: [Buffer::empty(), Buffer::empty()],
            dummy_skin: Buffer::empty(),
            req_seen: Buffer::empty(), requests: Buffer::empty(), feedback_cnt: Buffer::empty(),
            hw_indirect: Buffer::empty(), sw_queue: Buffer::empty(), queue_cnt: Buffer::empty(),
            visible_clusters: Buffer::empty(),
            post_candidates: Buffer::empty(),
            post_dispatch: Buffer::empty(),
            vis_buffer: Buffer::empty(), bin_counts: Buffer::empty(), bin_offsets: Buffer::empty(),
            bin_cursors: Buffer::empty(), bin_pixels: Buffer::empty(),
            shade_indirect: Buffer::empty(), gbuf: Buffer::empty(), counts_readback: Buffer::empty(),
            live_counts_readback: [Buffer::empty(), Buffer::empty()],
            live_post_readback: [Buffer::empty(), Buffer::empty()],
            live_feedback_cnt: [Buffer::empty(), Buffer::empty()],
            live_feedback_reqs: [Buffer::empty(), Buffer::empty()],
            live_feedback_pending: [false; 2],
            live_profile_pending: [false; 2],
            live_profile_meta: [LiveProfileMeta::default(); 2],
            next_legacy_meta: LiveProfileMeta::default(),
            gbuf_readback: Buffer::empty(), tex_staging: Buffer::empty(),
            hiz_image: Image::empty(), hiz_mip_views: Vec::new(), hiz_dims: (0, 0), hiz_mips: 0,
            hiz_ready: false, hiz_populated: false, prev_view_proj: None,
            color_image: Image::empty(), color_dims: (0, 0), color_ready: false,
            normal_image: Image::empty(), normal_ready: false, sampler: null_mut(),
            blade_image: Image::empty(), blade_sampler: null_mut(), blades_ready: false,
            filtered_sampler: null_mut(), filtered_formats: None,
            pool_epoch: 0, pool_cluster_bytes: 0, pool_vertex_bytes: 0, pool_index_bytes: 0,
            pool_residency_filled_bytes: 0,
            uploaded_revision: 0, uploaded_instances_hash: 0,
            uploaded_residency_bytes: 0, uploaded_group_offset: 0,
            uploaded_instance_count: 0, uploaded_candidate_count: 0, uploaded_material_count: 0,
            uploaded_voxel_count: 0, uploaded_bone_count: 0, uploaded_lod_error_px: 1.0,
            uploaded_sw_raster_tri_px: 1.0e9, uploaded_has_color_override: false,
            buf_generation: 0, shared_desc_key: 0, live_desc_key: [0; 2],
            last_hiz_used: false, readback_counts_ready: false,
        }
    }
}

impl PersistentBuffers {
    pub(super) fn destroy(&mut self, gpu: &Gpu) {
        // SAFETY: `gpu` is idle or all work referencing `self.sampler` and mip views has completed.
        unsafe {
            if !self.sampler.is_null() {
                (gpu.fns.destroy_sampler)(gpu.device, self.sampler, null());
            }
            if !self.filtered_sampler.is_null() {
                (gpu.fns.destroy_sampler)(gpu.device, self.filtered_sampler, null());
            }
            if !self.blade_sampler.is_null() {
                (gpu.fns.destroy_sampler)(gpu.device, self.blade_sampler, null());
            }
            for view in self.hiz_mip_views.drain(..) {
                if !view.is_null() {
                    (gpu.fns.destroy_image_view)(gpu.device, view, null());
                }
            }
        }
        gpu.destroy_image(&mut self.hiz_image);
        gpu.destroy_image(&mut self.color_image);
        gpu.destroy_image(&mut self.normal_image);
        gpu.destroy_image(&mut self.blade_image);
        for slot in &mut self.retired_pool {
            for mut buf in slot.drain(..) {
                gpu.destroy_buffer(&mut buf);
            }
        }
        for pair in [
            &mut self.stage_clusters,
            &mut self.stage_vertices,
            &mut self.stage_indices,
            &mut self.stage_residency,
            &mut self.instances,
            &mut self.materials,
            &mut self.candidates,
            &mut self.voxel_bricks,
            &mut self.bone_matrices,
            &mut self.grass_cover,
            &mut self.dyn_spheres,
            &mut self.live_counts_readback,
            &mut self.live_post_readback,
            &mut self.live_feedback_cnt,
            &mut self.live_feedback_reqs,
        ] {
            for buf in pair {
                gpu.destroy_buffer(buf);
            }
        }
        for buf in [
            &mut self.cull_ubo, &mut self.sw_ubo, &mut self.voxel_ubo, &mut self.shade_ubo,
            &mut self.clusters, &mut self.vertices, &mut self.indices, &mut self.residency,
            &mut self.dummy_skin, &mut self.req_seen, &mut self.requests,
            &mut self.feedback_cnt, &mut self.hw_indirect, &mut self.sw_queue, &mut self.queue_cnt,
            &mut self.visible_clusters, &mut self.post_candidates, &mut self.post_dispatch,
            &mut self.vis_buffer,
            &mut self.bin_counts, &mut self.bin_offsets, &mut self.bin_cursors,
            &mut self.bin_pixels, &mut self.shade_indirect, &mut self.gbuf,
            &mut self.counts_readback, &mut self.gbuf_readback, &mut self.tex_staging,
        ] {
            gpu.destroy_buffer(buf);
        }
        *self = Self::default();
    }
}

/// Ensure a persistent `Memory::Device` pool buffer can hold `needed` bytes.
/// When reallocating with live `used_bytes > 0`, returns `(old_handle, new_handle, used_bytes)`
/// and pushes the old buffer into `retired` so the caller can GPU-copy `old -> new` safely.
#[expect(
    clippy::too_many_arguments,
    reason = "device pool growth requires gpu, slot, generation, retirement queue, sizes, and usage"
)]
pub(super) fn ensure_device_pool_buffer(
    gpu: &Gpu,
    slot: &mut Buffer,
    generation: &mut u64,
    retired: &mut Vec<Buffer>,
    used_bytes: u64,
    needed_bytes: u64,
    min_cap: u64,
    usage: u32,
) -> Result<Option<(Handle, Handle, u64)>, String> {
    let needed = needed_bytes.max(16);
    if !slot.buffer.is_null() && slot.size >= needed {
        return Ok(None);
    }
    let max_ssbo = u64::from(gpu.max_storage_range).min(MAX_POOL_SSBO_BYTES) & !63_u64;
    let cap = grow_pool_capacity(needed, min_cap).min(max_ssbo).max(needed);
    let new_buf = gpu.make_buffer(
        cap, usage | USAGE_TRANSFER_SRC | USAGE_TRANSFER_DST, Memory::GeometryPool,
    )?;
    let old_buf = std::mem::replace(slot, new_buf);
    *generation = generation.wrapping_add(1);
    if !old_buf.buffer.is_null() && used_bytes > 0 {
        let copy = (old_buf.buffer, slot.buffer, used_bytes.min(old_buf.size));
        retired.push(old_buf);
        Ok(Some(copy))
    } else {
        if !old_buf.buffer.is_null() {
            let mut dead = old_buf;
            gpu.destroy_buffer(&mut dead);
        }
        Ok(None)
    }
}

pub(super) fn grow_capacity(needed: u64, min_cap: u64) -> u64 {
    let target = needed.max(min_cap).max(16);
    target.checked_next_power_of_two().unwrap_or(target)
}

/// Maximum safe byte size for any single Vulkan SSBO geometry pool buffer
/// (`clusters`, `vertices`, `indices`). Staying strictly below 2 GiB (`0x8000_0000`)
/// prevents signed 32-bit `OpArrayLength` (`.length()`) wraparound on Vulkan drivers
/// (observed on NVIDIA RTX 4070 when `vertices` hit exactly 2048 MiB).
pub(super) const MAX_POOL_SSBO_BYTES: u64 = 1984 << 20;

/// Coarser bounded growth for large geometry pool buffers: power-of-2 up to 256 MiB,
/// 1.5x rounded to 64 MiB up to 1 GiB, then 1.33x rounded to 64 MiB above 1 GiB,
/// clamped to [`MAX_POOL_SSBO_BYTES`] so padding never pushes an SSBO to 2 GiB.
pub(super) fn grow_pool_capacity(needed: u64, min_cap: u64) -> u64 {
    const POW2_THRESHOLD: u64 = 256 << 20;
    const MID_THRESHOLD: u64 = 1024 << 20;
    const ALIGN_STEP: u64 = 64 << 20;
    let target = needed.max(min_cap).max(16);
    if target <= POW2_THRESHOLD {
        target.checked_next_power_of_two().unwrap_or(target)
    } else {
        let padded = if target <= MID_THRESHOLD {
            target.saturating_add(target / 2)
        } else {
            target.saturating_add(target / 3)
        };
        let rem = padded % ALIGN_STEP;
        let rounded = if rem == 0 {
            padded
        } else {
            padded.saturating_add(ALIGN_STEP - rem)
        };
        if target <= MAX_POOL_SSBO_BYTES {
            rounded.min(MAX_POOL_SSBO_BYTES)
        } else {
            rounded
        }
    }
}

/// Host-RAM staging buffers (`Memory::Staging`) consume zero VRAM. Keep up to 128 MiB
/// retained per flight so burst turns do not thrash `vkAllocateMemory` / `vkFreeMemory`
/// or Linux zero-page faults; trim only truly huge bursts (> 128 MiB) after 4 flights below cap.
pub(super) const MAX_RETAINED_STAGE_BYTES: u64 = 128 << 20;
pub(super) const STAGE_IDLE_RELEASE_FRAMES: u32 = 4;

pub(super) fn ensure_buffer(
    gpu: &Gpu,
    slot: &mut Buffer,
    generation: &mut u64,
    needed: u64,
    usage: u32,
    memory: Memory,
) -> Result<(), String> {
    let size = needed.max(16);
    if !slot.buffer.is_null() && slot.size >= size {
        return Ok(());
    }
    gpu.destroy_buffer(slot);
    *slot = gpu.make_buffer(size, usage, memory)?;
    *generation = generation.wrapping_add(1);
    Ok(())
}

/// Ensure a host-RAM `Memory::Staging` transfer-source buffer can hold `needed` bytes
/// without thrashing allocations on varying per-frame delta sizes during active turns.
pub(super) fn ensure_staging_buffer(
    gpu: &Gpu,
    slot: &mut Buffer,
    needed: u64,
) -> Result<(), String> {
    let size = needed.max(16);
    if !slot.buffer.is_null() && slot.size >= size {
        return Ok(());
    }
    gpu.destroy_buffer(slot);
    *slot = gpu.make_buffer(size, USAGE_TRANSFER_SRC, Memory::Staging)?;
    Ok(())
}

/// Release large host-RAM transfer staging buffers for an idle flight slot once streaming settles.
pub(super) fn release_oversized_staging(gpu: &Gpu, bufs: &mut PersistentBuffers, slot: usize) {
    for buf in [
        &mut bufs.stage_clusters[slot],
        &mut bufs.stage_vertices[slot],
        &mut bufs.stage_indices[slot],
        &mut bufs.stage_residency[slot],
    ] {
        if !buf.buffer.is_null() && buf.size > MAX_RETAINED_STAGE_BYTES {
            gpu.destroy_buffer(buf);
        }
    }
}

/// Free a device geometry pool buffer on a pool-epoch reset before reallocating so world switches
/// and pool compactions never hold old and new device buffers simultaneously.
pub(super) fn shrink_device_pool_if_oversized(
    gpu: &Gpu,
    slot: &mut Buffer,
    generation: &mut u64,
    needed_bytes: u64,
    min_cap: u64,
) {
    const SHRINK_THRESHOLD: u64 = 64 << 20;
    if slot.buffer.is_null() {
        return;
    }
    let needed = needed_bytes.max(16);
    let want = grow_pool_capacity(needed, min_cap);
    let too_small = slot.size < needed;
    let oversized = slot.size > SHRINK_THRESHOLD && slot.size > want.saturating_add(want / 2);
    if too_small || oversized {
        gpu.destroy_buffer(slot);
        *generation = generation.wrapping_add(1);
    }
}

pub(super) fn ensure_sampler_and_hiz(gpu: &Gpu, bufs: &mut PersistentBuffers) -> Result<(), String> {
    if bufs.sampler.is_null() {
        bufs.sampler = gpu.make_sampler()?;
        bufs.buf_generation = bufs.buf_generation.wrapping_add(1);
    }
    if bufs.hiz_image.image.is_null() {
        bufs.hiz_image = gpu.make_image(100, 0x4, 1, 1, 1)?;
        bufs.hiz_dims = (1, 1);
        bufs.hiz_mips = 1;
        bufs.hiz_ready = false;
        bufs.hiz_populated = false;
        bufs.buf_generation = bufs.buf_generation.wrapping_add(1);
    }
    Ok(())
}

pub(super) fn ensure_rgba_image(
    gpu: &Gpu,
    image: &mut Image,
    dims: &mut (u32, u32),
    ready: &mut bool,
    generation: &mut u64,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let w = width.max(1);
    let h = height.max(1);
    if !image.image.is_null() && *dims == (w, h) {
        return Ok(());
    }
    gpu.destroy_image(image);
    *image = gpu.make_image(37, 0x4 | 0x2, 1, w, h)?;
    *dims = (w, h);
    *ready = false;
    *generation = generation.wrapping_add(1);
    Ok(())
}

pub(super) struct StagedTextures {
    pub(super) color: Option<(u64, u32, u32)>,
    pub(super) normal: Option<u64>,
}

pub(super) fn stage_nanite_textures(
    gpu: &Gpu,
    bufs: &mut PersistentBuffers,
    color_atlas_rgba: Option<(&[u8], u32, u32)>,
) -> Result<StagedTextures, String> {
    if bufs.blade_image.image.is_null() {
        bufs.blade_image = gpu.make_image(37, 0x4 | 0x8, 1, BLADE_WIDTH * BLADE_BANDS, BLADE_HEIGHT * 3)?;
    }
    if bufs.blade_sampler.is_null() {
        bufs.blade_sampler = gpu.make_atlas_sampler(true)?;
    }
    let white_px: [u8; 4] = [255, 255, 255, 255];
    let flat_normal: [u8; 4] = [128, 128, 255, 255];
    let (color_bytes, cw, ch, force_color) = match color_atlas_rgba {
        Some((bytes, w, h))
            if w > 0
                && h > 0
                && bytes.len() >= usize::try_from(w.saturating_mul(h).saturating_mul(4)).unwrap_or(usize::MAX) =>
        {
            (bytes, w, h, true)
        }
        _ => (&white_px[..], 1_u32, 1_u32, !bufs.color_ready),
    };
    ensure_rgba_image(
        gpu,
        &mut bufs.color_image,
        &mut bufs.color_dims,
        &mut bufs.color_ready,
        &mut bufs.buf_generation,
        cw,
        ch,
    )?;
    let mut normal_dims = if bufs.normal_image.image.is_null() { (0, 0) } else { (1, 1) };
    ensure_rgba_image(
        gpu,
        &mut bufs.normal_image,
        &mut normal_dims,
        &mut bufs.normal_ready,
        &mut bufs.buf_generation,
        1,
        1,
    )?;

    let need_color = force_color || !bufs.color_ready;
    let need_normal = !bufs.normal_ready;
    if !need_color && !need_normal {
        return Ok(StagedTextures { color: None, normal: None });
    }
    let color_len = if need_color { usize::try_from(cw.saturating_mul(ch).saturating_mul(4)).unwrap_or(4) } else { 0 };
    let mut staged = Vec::with_capacity(color_len.saturating_add(16));
    let color = if need_color {
        staged.extend_from_slice(&color_bytes[..color_len]);
        Some((0_u64, cw, ch))
    } else {
        None
    };
    while staged.len() % 16 != 0 {
        staged.push(0);
    }
    let normal = if need_normal {
        let off = u64::try_from(staged.len()).unwrap_or(0);
        staged.extend_from_slice(&flat_normal);
        Some(off)
    } else {
        None
    };
    let staged_u64 = u64::try_from(staged.len()).unwrap_or(16);
    ensure_staging_buffer(gpu, &mut bufs.tex_staging, staged_u64)?;
    gpu.write_buffer(&bufs.tex_staging, &staged)?;
    Ok(StagedTextures { color, normal })
}

pub(super) fn collect_instance_transforms(instances: &[GpuInstanceRecord]) -> Vec<GpuInstanceTransform> {
    if instances.is_empty() {
        return vec![GpuInstanceTransform::default()];
    }
    instances.iter().filter(|inst| inst.is_visible()).map(GpuInstanceTransform::from_instance_record).collect()
}

pub(super) fn extract_view_forward_and_ortho(m: &[f32; 16]) -> [f32; 4] {
    let r3 = [m[3], m[7], m[11]];
    let r3_len2 = r3[0] * r3[0] + r3[1] * r3[1] + r3[2] * r3[2];
    if r3_len2 < 1.0e-6 {
        let f = [-m[2], -m[6], -m[10]];
        let len = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2]).sqrt();
        if len > 1.0e-8 {
            [f[0] / len, f[1] / len, f[2] / len, 1.0]
        } else {
            [0.0, 0.0, -1.0, 1.0]
        }
    } else {
        let len = r3_len2.sqrt();
        [r3[0] / len, r3[1] / len, r3[2] / len, 0.0]
    }
}

pub(super) fn extract_normalized_frustum_planes(m: [f32; 16]) -> [[f32; 4]; 6] {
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
        *dst = if norm > 1.0e-12 { [p[0] / norm, p[1] / norm, p[2] / norm, p[3] / norm] } else { [0.0, 0.0, 0.0, 1.0] };
    }
    out
}

pub(super) fn compute_residency_layout(clusters: &[GpuClusterRecord]) -> (u32, u32) {
    let (mut max_page, mut max_group) = (0_u32, 0_u32);
    for c in clusters {
        max_page = max_page.max(c.page_id);
        if c.child_group_id != INVALID_GPU_ID {
            max_group = max_group.max(c.child_group_id);
        }
    }
    let page_count = max_page.saturating_add(1);
    (page_count, page_count.saturating_add(max_group.saturating_add(1)))
}

pub(super) fn u64_to_f64(value: u64) -> f64 {
    let hi = u32::try_from(value >> 32).unwrap_or(0);
    let lo = u32::try_from(value & 0xFFFF_FFFF).unwrap_or(0);
    f64::from(hi) * 4_294_967_296.0 + f64::from(lo)
}

pub(super) fn u32_to_f32(value: u32) -> f32 {
    let hi = u16::try_from(value >> 16).unwrap_or(0);
    let lo = u16::try_from(value & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}

pub(super) fn physical_device_name(gpu: &Gpu) -> String {
    type FnGetProps = unsafe extern "system" fn(Handle, *mut u8);
    // SAFETY: `vkGetPhysicalDeviceProperties` is a Vulkan 1.0 instance command.
    let proc = unsafe { (gpu.get_instance)(gpu.instance, c"vkGetPhysicalDeviceProperties".as_ptr()) };
    if proc.is_null() {
        return format!("{:?}", gpu.gpu_kind);
    }
    let mut props = [0_u8; 1024];
    // SAFETY: `proc` is `vkGetPhysicalDeviceProperties` and `props` exceeds `sizeof(VkPhysicalDeviceProperties)`.
    unsafe {
        let get_props: FnGetProps = std::mem::transmute(proc);
        get_props(gpu.physical, props.as_mut_ptr());
    }
    let raw_name = props.get(20..276).and_then(|s| s.split(|&b| b == 0).next()).unwrap_or_default();
    let name = String::from_utf8_lossy(raw_name).trim().to_string();
    if name.is_empty() { format!("{:?}", gpu.gpu_kind) } else { name }
}

#[cfg(test)]
mod tests {
    use super::{grow_pool_capacity, MAX_POOL_SSBO_BYTES};

    #[test]
    fn local_detail_matches_shader_corners_at_the_edges_and_origin() {
        let values = super::detail_lattice();
        // nanite_terrain_corners at (-4,-2,-4), (0,0,0), (0,0,1) and (3,11,4).
        for (plane, expected) in [
            (0, [0xbdc7_d700, 0x3e90_d614, 0xbe55_cb44, 0x3e6b_e600]),
            (184, [0xbf80_0000, 0xbe3b_b378, 0xbf7c_0635, 0x3e7a_82b0]),
            (185, [0xbf42_022f, 0xbec7_cba2, 0x3f4a_efe8, 0x3f15_1ff6]),
            (1007, [0x3f68_0c18, 0x3eb4_2ea8, 0x3f59_0412, 0xbf55_2a2b]),
        ] {
            assert_eq!(values[plane].map(f32::to_bits), expected, "detail plane {plane}");
        }
    }

    #[test]
    fn grow_pool_capacity_never_pads_ssbo_to_two_gib() {
        const TWO_GIB: u64 = 2048 << 20;
        const { assert!(MAX_POOL_SSBO_BYTES < TWO_GIB) }
        for mb in [256_u64, 512, 1024, 1408, 1472, 1536, 1792, 1920, 1984] {
            let needed = mb << 20;
            let cap = grow_pool_capacity(needed, 4 << 20);
            assert!(cap >= needed, "cap {cap} < needed {needed}");
            assert!(
                cap <= MAX_POOL_SSBO_BYTES,
                "cap {cap} for {mb} MiB reached or exceeded 2 GiB signed SSBO boundary"
            );
        }
    }
}
