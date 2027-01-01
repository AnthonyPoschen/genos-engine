//! Persistent GPU scene table, 48-byte instance records, delta ring, and
//! Tier 0 CPU reference culling (two-pass Hi-Z + projected-error LOD, ADR 0050).

use core::f32::consts::SQRT_2;
use core::mem::size_of;
use genos_math::floor_i32;

use crate::reversed_z::{depth_at_distance, REVERSED_Z_CLEAR};

/// Compiled SPIR-V bytecode for `shaders/scene_cull.comp`.
pub static SCENE_CULL_SPV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/scene_cull.comp.spv"));
/// Compiled SPIR-V bytecode for `shaders/scene_hiz.comp`.
pub static SCENE_HIZ_SPV: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/scene_hiz.comp.spv"));

pub const MAX_GPU_INSTANCES: usize = 1_048_576;
pub const WORLD_CELL_SIZE_M: f32 = 256.0;
pub const PIPELINE_BIN_COUNT: usize = 4;
pub const FLAG_VISIBLE: u16 = 1 << 0;
pub const FLAG_AFFECTS_LIGHT: u16 = 1 << 1;
const FLAG_BIN_SHIFT: u16 = 2;
const FLAG_BIN_MASK: u16 = 0b11 << FLAG_BIN_SHIFT;

/// Pipeline bin for `vkCmdDrawIndexedIndirectCount` compaction.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PipelineBin {
    Opaque = 0,
    AlphaTested = 1,
    Skinned = 2,
    Foliage = 3,
}

impl PipelineBin {
    pub const ALL: [Self; PIPELINE_BIN_COUNT] =
        [Self::Opaque, Self::AlphaTested, Self::Skinned, Self::Foliage];

    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Opaque => 0,
            Self::AlphaTested => 1,
            Self::Skinned => 2,
            Self::Foliage => 3,
        }
    }

    #[must_use]
    pub const fn to_flag_bits(self) -> u16 {
        let raw: u16 = match self {
            Self::Opaque => 0,
            Self::AlphaTested => 1,
            Self::Skinned => 2,
            Self::Foliage => 3,
        };
        raw << FLAG_BIN_SHIFT
    }

    #[must_use]
    pub const fn from_flags(flags: u16) -> Self {
        match (flags & FLAG_BIN_MASK) >> FLAG_BIN_SHIFT {
            1 => Self::AlphaTested,
            2 => Self::Skinned,
            3 => Self::Foliage,
            _ => Self::Opaque,
        }
    }
}

/// Stable handle to an instance in [`GpuScene`] across moves, hides, and edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct InstanceHandle {
    pub index: u32,
    pub generation: u32,
}

/// Compact 48-byte GPU instance record matching `scene_cull.comp` std430 layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuInstanceRecord {
    pub cell: [i32; 2],
    pub offset: [f32; 3],
    pub rot_packed: [i16; 3],
    pub rot_meta: u16,
    pub scale_f16: u16,
    pub flags: u16,
    pub mesh_id: u32,
    pub material_id: u32,
    pub bounds_radius: f32,
    pub lod_count_and_bias: u32,
}

const _: () = assert!(size_of::<GpuInstanceRecord>() == 48);

impl Default for GpuInstanceRecord {
    fn default() -> Self {
        let (rot_packed, rot_meta) = pack_quat([0.0, 0.0, 0.0, 1.0]);
        Self {
            cell: [0, 0],
            offset: [0.0; 3],
            rot_packed,
            rot_meta,
            scale_f16: f32_to_f16(1.0),
            flags: 0,
            mesh_id: 0,
            material_id: 0,
            bounds_radius: 0.0,
            lod_count_and_bias: pack_lod_meta(1, 0),
        }
    }
}

impl GpuInstanceRecord {
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        cell: [i32; 2],
        offset: [f32; 3],
        rotation: [f32; 4],
        scale: f32,
        bin: PipelineBin,
        visible: bool,
        affects_light: bool,
        mesh_id: u32,
        material_id: u32,
        bounds_radius: f32,
        lod_count: u8,
        lod_bias: i8,
    ) -> Self {
        let (rot_packed, rot_meta) = pack_quat(rotation);
        let mut flags = bin.to_flag_bits();
        if visible {
            flags |= FLAG_VISIBLE;
        }
        if affects_light {
            flags |= FLAG_AFFECTS_LIGHT;
        }
        Self {
            cell,
            offset,
            rot_packed,
            rot_meta,
            scale_f16: f32_to_f16(scale),
            flags,
            mesh_id,
            material_id,
            bounds_radius,
            lod_count_and_bias: pack_lod_meta(lod_count, lod_bias),
        }
    }

    #[must_use]
    pub const fn is_visible(&self) -> bool {
        (self.flags & FLAG_VISIBLE) != 0
    }

    #[must_use]
    pub const fn bin(&self) -> PipelineBin {
        PipelineBin::from_flags(self.flags)
    }

    #[must_use]
    pub fn scale(&self) -> f32 {
        f16_to_f32(self.scale_f16)
    }
}

#[must_use]
pub const fn pack_lod_meta(lod_count: u8, lod_bias: i8) -> u32 {
    u32::from_le_bytes([lod_count, lod_bias.to_ne_bytes()[0], 0, 0])
}

#[must_use]
pub const fn unpack_lod_count(meta: u32) -> u32 {
    let count = meta & 0xFF;
    if count == 0 { 1 } else { count }
}

#[must_use]
pub fn unpack_lod_bias(meta: u32) -> i32 {
    i32::from(i8::from_ne_bytes([meta.to_le_bytes()[1]]))
}

/// Smallest-three quaternion compression (`[x, y, z, w]`) into `([i16; 3], u16)`.
#[must_use]
pub fn pack_quat(quat: [f32; 4]) -> ([i16; 3], u16) {
    let len_sq = quat[0] * quat[0] + quat[1] * quat[1] + quat[2] * quat[2] + quat[3] * quat[3];
    let mut q = if len_sq > 1e-12 {
        let inv = 1.0 / len_sq.sqrt();
        [quat[0] * inv, quat[1] * inv, quat[2] * inv, quat[3] * inv]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let mut largest_idx = 0_usize;
    let mut largest_abs = q[0].abs();
    for (idx, val) in q.iter().enumerate().skip(1) {
        if val.abs() > largest_abs {
            largest_abs = val.abs();
            largest_idx = idx;
        }
    }
    if q[largest_idx] < 0.0 {
        for val in &mut q {
            *val = -*val;
        }
    }
    let scale = SQRT_2 * 32_767.0;
    let mut packed = [0_i16; 3];
    let mut out = 0;
    for (idx, &val) in q.iter().enumerate() {
        if idx == largest_idx {
            continue;
        }
        let clamped = (val * scale).round().clamp(-32_767.0, 32_767.0);
        let quantized = floor_i32(f64::from(clamped)).clamp(-32_767, 32_767);
        packed[out] = i16::try_from(quantized).unwrap_or(0);
        out += 1;
    }
    (packed, u16::try_from(largest_idx).unwrap_or(3))
}

/// Reconstruct a unit quaternion `[x, y, z, w]` from smallest-three packing.
#[must_use]
pub fn unpack_quat(packed: [i16; 3], rot_meta: u16) -> [f32; 4] {
    let largest_idx = usize::from(rot_meta & 0b11);
    let inv_scale = 1.0 / (SQRT_2 * 32_767.0);
    let mut q = [0.0_f32; 4];
    let mut sum_sq = 0.0_f32;
    let mut src = 0;
    for (idx, dst) in q.iter_mut().enumerate() {
        if idx == largest_idx {
            continue;
        }
        let val = f32::from(packed[src]) * inv_scale;
        *dst = val;
        sum_sq += val * val;
        src += 1;
    }
    q[largest_idx] = (1.0 - sum_sq).max(0.0).sqrt();
    q
}

/// Convert IEEE 754 `f32` to IEEE 754 binary16 (`u16`) with round-to-nearest-even.
#[must_use]
pub fn f32_to_f16(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = (bits >> 16) & 0x8000;
    let exp = (bits >> 23) & 0xFF;
    let frac = bits & 0x007F_FFFF;
    if exp == 0xFF {
        let payload = if frac == 0 { 0x7C00 } else { 0x7E00 | ((frac >> 13) & 0x03FF) };
        return u16::try_from(sign | payload).unwrap_or(0);
    }
    let half_exp = i32::try_from(exp).unwrap_or(0) - 112;
    if half_exp >= 31 {
        return u16::try_from(sign | 0x7C00).unwrap_or(0);
    }
    if half_exp <= 0 {
        if half_exp < -10 {
            return u16::try_from(sign).unwrap_or(0);
        }
        let mantissa = frac | 0x0080_0000;
        let shift = u32::try_from(14 - half_exp).unwrap_or(24);
        let round_bit = 1_u32 << (shift - 1);
        let sticky = (mantissa & (round_bit - 1)) != 0;
        let mut sub = mantissa >> shift;
        if (mantissa & round_bit) != 0 && (sticky || (sub & 1) != 0) {
            sub += 1;
        }
        return u16::try_from(sign | sub).unwrap_or(0);
    }
    let mut h_exp = u32::try_from(half_exp).unwrap_or(0);
    let mut h_frac = frac >> 13;
    let rem = frac & 0x1FFF;
    if rem > 0x1000 || (rem == 0x1000 && (h_frac & 1) != 0) {
        h_frac += 1;
        if h_frac == 0x0400 {
            h_frac = 0;
            h_exp += 1;
            if h_exp >= 31 {
                return u16::try_from(sign | 0x7C00).unwrap_or(0);
            }
        }
    }
    u16::try_from(sign | (h_exp << 10) | h_frac).unwrap_or(0)
}

/// Convert IEEE 754 binary16 (`u16`) back to `f32`.
#[must_use]
pub fn f16_to_f32(bits: u16) -> f32 {
    let b = u32::from(bits);
    let sign = (b & 0x8000) << 16;
    let exp = (b >> 10) & 0x1F;
    let frac = b & 0x03FF;
    if exp == 0 {
        if frac == 0 {
            return f32::from_bits(sign);
        }
        let (mut m, mut e) = (frac, 113_u32);
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        return f32::from_bits(sign | (e << 23) | ((m & 0x03FF) << 13));
    }
    if exp == 31 {
        return f32::from_bits(sign | 0x7F80_0000 | (frac << 13));
    }
    f32::from_bits(sign | ((exp + 112) << 23) | (frac << 13))
}

/// Vulkan `VkDrawIndexedIndirectCommand` layout (20 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawIndexedIndirectCommand {
    pub index_count: u32,
    pub instance_count: u32,
    pub first_index: u32,
    pub vertex_offset: i32,
    pub first_instance: u32,
}

const _: () = assert!(size_of::<DrawIndexedIndirectCommand>() == 20);

/// Dirty-slot upload delta for the persistent GPU instance buffer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InstanceDelta {
    pub slot: u32,
    pub record: GpuInstanceRecord,
}

/// Persistent CPU-side mirror and dirty-slot delta tracker for the GPU scene.
#[derive(Clone, Debug)]
pub struct GpuScene {
    records: Vec<GpuInstanceRecord>,
    generations: Vec<u32>,
    alive: Vec<bool>,
    free_list: Vec<u32>,
    dirty_slots: Vec<u32>,
    dirty_mark: Vec<bool>,
    live_count: usize,
    capacity_limit: usize,
}

impl GpuScene {
    #[must_use]
    pub fn new(capacity_limit: usize) -> Self {
        Self {
            records: Vec::new(),
            generations: Vec::new(),
            alive: Vec::new(),
            free_list: Vec::new(),
            dirty_slots: Vec::new(),
            dirty_mark: Vec::new(),
            live_count: 0,
            capacity_limit: capacity_limit.clamp(1, MAX_GPU_INSTANCES),
        }
    }

    #[must_use]
    pub fn with_default_capacity() -> Self {
        Self::new(MAX_GPU_INSTANCES)
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.live_count
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.live_count == 0
    }

    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity_limit
    }

    #[must_use]
    pub fn records(&self) -> &[GpuInstanceRecord] {
        &self.records
    }

    pub fn add(&mut self, record: GpuInstanceRecord) -> Option<InstanceHandle> {
        let slot = if let Some(reused) = self.free_list.pop() {
            let idx = usize::try_from(reused).ok()?;
            self.records[idx] = record;
            self.alive[idx] = true;
            reused
        } else {
            if self.records.len() >= self.capacity_limit {
                return None;
            }
            let slot = u32::try_from(self.records.len()).ok()?;
            self.records.push(record);
            self.generations.push(1);
            self.alive.push(true);
            self.dirty_mark.push(false);
            slot
        };
        let idx = usize::try_from(slot).ok()?;
        self.live_count += 1;
        self.mark_dirty(slot);
        Some(InstanceHandle { index: slot, generation: self.generations[idx] })
    }

    pub fn update_transform(
        &mut self,
        handle: InstanceHandle,
        cell: [i32; 2],
        offset: [f32; 3],
        rotation: [f32; 4],
        scale: f32,
    ) -> bool {
        let Some(idx) = self.resolve_index(handle) else { return false };
        let (rot_packed, rot_meta) = pack_quat(rotation);
        let rec = &mut self.records[idx];
        rec.cell = cell;
        rec.offset = offset;
        rec.rot_packed = rot_packed;
        rec.rot_meta = rot_meta;
        rec.scale_f16 = f32_to_f16(scale);
        self.mark_dirty(handle.index);
        true
    }

    pub fn set_visible(&mut self, handle: InstanceHandle, visible: bool) -> bool {
        let Some(idx) = self.resolve_index(handle) else { return false };
        if visible {
            self.records[idx].flags |= FLAG_VISIBLE;
        } else {
            self.records[idx].flags &= !FLAG_VISIBLE;
        }
        self.mark_dirty(handle.index);
        true
    }

    pub fn remove(&mut self, handle: InstanceHandle) -> bool {
        let Some(idx) = self.resolve_index(handle) else { return false };
        self.alive[idx] = false;
        self.generations[idx] = self.generations[idx].wrapping_add(1).max(1);
        self.records[idx] = GpuInstanceRecord::default();
        self.live_count -= 1;
        self.free_list.push(handle.index);
        self.mark_dirty(handle.index);
        true
    }

    #[must_use]
    pub fn get(&self, handle: InstanceHandle) -> Option<&GpuInstanceRecord> {
        self.records.get(self.resolve_index(handle)?)
    }

    pub fn take_deltas(&mut self) -> Vec<InstanceDelta> {
        let mut out = Vec::with_capacity(self.dirty_slots.len());
        for slot in self.dirty_slots.drain(..) {
            if let Ok(idx) = usize::try_from(slot) {
                if let Some(mark) = self.dirty_mark.get_mut(idx) {
                    *mark = false;
                }
                if let Some(&record) = self.records.get(idx) {
                    out.push(InstanceDelta { slot, record });
                }
            }
        }
        out
    }

    fn resolve_index(&self, handle: InstanceHandle) -> Option<usize> {
        let idx = usize::try_from(handle.index).ok()?;
        (*self.alive.get(idx)? && *self.generations.get(idx)? == handle.generation).then_some(idx)
    }

    fn mark_dirty(&mut self, slot: u32) {
        if let Ok(idx) = usize::try_from(slot) {
            if let Some(mark) = self.dirty_mark.get_mut(idx) {
                if !*mark {
                    *mark = true;
                    self.dirty_slots.push(slot);
                }
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshLodEntry {
    pub index_count: u32,
    pub first_index: u32,
    pub vertex_offset: i32,
    pub geometric_error: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct CullCamera {
    pub cell: [i32; 2],
    pub offset: [f32; 3],
    pub view_proj: [f32; 16],
    pub viewport_height: f32,
    pub tan_half_fov_y: f32,
    pub near: f32,
    pub view_distance_m: f32,
    pub lod_error_px: f32,
}

/// Reversed-Z min-depth Hi-Z pyramid (matches `scene_hiz.comp`).
#[derive(Clone, Debug)]
pub struct HiZPyramid {
    width: u32,
    height: u32,
    levels: Vec<Vec<f32>>,
}

impl HiZPyramid {
    #[must_use]
    pub fn empty(width: u32, height: u32) -> Self {
        let (w, h) = (width.max(1), height.max(1));
        let count = usize::try_from(w).unwrap_or(1).saturating_mul(usize::try_from(h).unwrap_or(1));
        Self::from_depth_buffer(w, h, &vec![REVERSED_Z_CLEAR; count])
    }

    #[must_use]
    pub fn from_depth_buffer(width: u32, height: u32, base_depth: &[f32]) -> Self {
        let (mut w, mut h) = (width.max(1), height.max(1));
        let mut levels = vec![base_depth.to_vec()];
        while w > 1 || h > 1 {
            let (next_w, next_h) = ((w / 2).max(1), (h / 2).max(1));
            let prev = &levels[levels.len() - 1];
            let (nw, nh) = (usize::try_from(next_w).unwrap_or(1), usize::try_from(next_h).unwrap_or(1));
            let (pw, ph) = (usize::try_from(w).unwrap_or(1), usize::try_from(h).unwrap_or(1));
            let mut next = vec![REVERSED_Z_CLEAR; nw * nh];
            for y in 0..nh {
                for x in 0..nw {
                    let (sx, sy) = ((x * 2).min(pw - 1), (y * 2).min(ph - 1));
                    let (sx1, sy1) = ((sx + 1).min(pw - 1), (sy + 1).min(ph - 1));
                    let mut d = prev[sy * pw + sx]
                        .min(prev[sy * pw + sx1])
                        .min(prev[sy1 * pw + sx])
                        .min(prev[sy1 * pw + sx1]);
                    if w % 2 == 1 && x + 1 == nw && sx + 2 < pw {
                        d = d.min(prev[sy * pw + sx + 2]).min(prev[sy1 * pw + sx + 2]);
                    }
                    if h % 2 == 1 && y + 1 == nh && sy + 2 < ph {
                        d = d.min(prev[(sy + 2) * pw + sx]).min(prev[(sy + 2) * pw + sx1]);
                    }
                    next[y * nw + x] = d;
                }
            }
            levels.push(next);
            w = next_w;
            h = next_h;
        }
        Self { width: width.max(1), height: height.max(1), levels }
    }

    #[must_use]
    pub fn sample_min(&self, ndc_min: [f32; 2], ndc_max: [f32; 2]) -> f32 {
        let u0 = ((ndc_min[0] * 0.5) + 0.5).clamp(0.0, 1.0);
        let u1 = ((ndc_max[0] * 0.5) + 0.5).clamp(0.0, 1.0);
        let v0 = ((ndc_min[1] * 0.5) + 0.5).clamp(0.0, 1.0);
        let v1 = ((ndc_max[1] * 0.5) + 0.5).clamp(0.0, 1.0);
        let dim_f = |v: u32| f32::from(u16::try_from(v.min(u32::from(u16::MAX))).unwrap_or(1));
        let span = ((u1 - u0) * dim_f(self.width)).max((v1 - v0) * dim_f(self.height)).max(1.0);
        let mip = usize::try_from(floor_i32(f64::from(span.log2().ceil().max(0.0))).max(0))
            .unwrap_or(0)
            .min(self.levels.len() - 1);
        let mw = (self.width >> u32::try_from(mip).unwrap_or(0)).max(1);
        let mh = (self.height >> u32::try_from(mip).unwrap_or(0)).max(1);
        let to_tex = |u: f32, m: u32| {
            usize::try_from(floor_i32(f64::from(u * dim_f(m))).max(0))
                .unwrap_or(0)
                .min(usize::try_from(m - 1).unwrap_or(0))
        };
        let (x0, x1, y0, y1) = (to_tex(u0, mw), to_tex(u1, mw), to_tex(v0, mh), to_tex(v1, mh));
        let level = &self.levels[mip];
        let stride = usize::try_from(mw).unwrap_or(1);
        let mut min_depth = 1.0_f32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                if let Some(&d) = level.get(y * stride + x) {
                    min_depth = min_depth.min(d);
                }
            }
        }
        min_depth
    }
}

#[derive(Clone, Debug, Default)]
pub struct CullState {
    pub prev_visible: Vec<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct CullOutput {
    pub bins: [Vec<DrawIndexedIndirectCommand>; PIPELINE_BIN_COUNT],
    pub visible_slots: Vec<u32>,
    pub pass0_count: usize,
    pub pass1_count: usize,
}

impl CullOutput {
    #[must_use]
    pub fn active_bin_count(&self) -> usize {
        self.bins.iter().filter(|bin| !bin.is_empty()).count()
    }
}

#[must_use]
pub fn instance_relative_pos(record: &GpuInstanceRecord, cam_cell: [i32; 2]) -> [f32; 3] {
    let dx = f64::from(record.cell[0].wrapping_sub(cam_cell[0])) * f64::from(WORLD_CELL_SIZE_M);
    let dz = f64::from(record.cell[1].wrapping_sub(cam_cell[1])) * f64::from(WORLD_CELL_SIZE_M);
    [
        genos_math::f32_from_f64(dx) + record.offset[0],
        record.offset[1],
        genos_math::f32_from_f64(dz) + record.offset[2],
    ]
}

#[must_use]
pub fn sphere_in_frustum(view_proj: &[f32; 16], center: [f32; 3], radius: f32) -> bool {
    let row = |r: usize| [view_proj[r], view_proj[r + 4], view_proj[r + 8], view_proj[r + 12]];
    let (x, y, z, w) = (row(0), row(1), row(2), row(3));
    let planes = [
        [w[0] + x[0], w[1] + x[1], w[2] + x[2], w[3] + x[3]],
        [w[0] - x[0], w[1] - x[1], w[2] - x[2], w[3] - x[3]],
        [w[0] + y[0], w[1] + y[1], w[2] + y[2], w[3] + y[3]],
        [w[0] - y[0], w[1] - y[1], w[2] - y[2], w[3] - y[3]],
        [w[0] - z[0], w[1] - z[1], w[2] - z[2], w[3] - z[3]],
        z,
    ];
    for p in planes {
        let norm = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        if norm > 1e-12
            && (p[0] * center[0] + p[1] * center[1] + p[2] * center[2] + p[3]) / norm + radius < 0.0
        {
            return false;
        }
    }
    true
}

/// Select coarsest LOD whose projected error `e * s * H / (2 * d * tan(fov/2)) <= lod_error_px`.
#[must_use]
pub fn select_lod(
    lods: &[MeshLodEntry],
    scale: f32,
    distance: f32,
    camera: &CullCamera,
    lod_bias: i32,
) -> usize {
    if lods.len() <= 1 {
        return 0;
    }
    let denom = 2.0 * distance.max(camera.near) * camera.tan_half_fov_y.max(1e-5);
    let factor = scale.abs().max(1e-4) * camera.viewport_height / denom;
    let mut chosen = 0_usize;
    for (idx, entry) in lods.iter().enumerate() {
        if entry.geometric_error * factor <= camera.lod_error_px {
            chosen = idx;
        }
    }
    let biased = i32::try_from(chosen).unwrap_or(0) + lod_bias;
    let max_idx = i32::try_from(lods.len() - 1).unwrap_or(0);
    usize::try_from(biased.clamp(0, max_idx)).unwrap_or(0)
}

/// CPU reference implementation of `scene_cull.comp` (two-pass Hi-Z + projected-error LOD).
#[must_use]
pub fn cull_cpu_reference(
    scene: &GpuScene,
    mesh_lods: &[&[MeshLodEntry]],
    camera: &CullCamera,
    hiz: &HiZPyramid,
    state: &mut CullState,
) -> CullOutput {
    let records = scene.records();
    if state.prev_visible.len() < records.len() {
        state.prev_visible.resize(records.len(), false);
    }
    let mut next_visible = vec![false; records.len()];
    let mut output = CullOutput::default();
    for pass in 0_u8..2 {
        for (idx, record) in records.iter().enumerate() {
            if !record.is_visible() || (pass == 0) != state.prev_visible[idx] {
                continue;
            }
            let pos = instance_relative_pos(record, camera.cell);
            let scale = record.scale().abs().max(1e-4);
            let radius = record.bounds_radius * scale;
            let (dx, dy, dz) =
                (pos[0] - camera.offset[0], pos[1] - camera.offset[1], pos[2] - camera.offset[2]);
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist - radius > camera.view_distance_m
                || !sphere_in_frustum(&camera.view_proj, pos, radius)
            {
                continue;
            }
            if pass == 1 && dist - radius > camera.near {
                if let Some((ndc_min, ndc_max)) = project_sphere_ndc(&camera.view_proj, pos, radius)
                {
                    if depth_at_distance(camera.near, dist - radius)
                        < hiz.sample_min(ndc_min, ndc_max)
                    {
                        continue;
                    }
                }
            }
            next_visible[idx] = true;
            let slot = u32::try_from(idx).unwrap_or(0);
            output.visible_slots.push(slot);
            if pass == 0 { output.pass0_count += 1; } else { output.pass1_count += 1; }
            let lods = mesh_lods
                .get(usize::try_from(record.mesh_id).unwrap_or(0))
                .copied()
                .unwrap_or(&[]);
            let lod_idx = select_lod(
                lods,
                scale,
                (dist - radius).max(camera.near),
                camera,
                unpack_lod_bias(record.lod_count_and_bias),
            );
            let cmd = lods.get(lod_idx).map_or(
                DrawIndexedIndirectCommand { instance_count: 1, first_instance: slot, ..Default::default() },
                |lod| DrawIndexedIndirectCommand {
                    index_count: lod.index_count,
                    instance_count: 1,
                    first_index: lod.first_index,
                    vertex_offset: lod.vertex_offset,
                    first_instance: slot,
                },
            );
            output.bins[record.bin().index()].push(cmd);
        }
    }
    state.prev_visible = next_visible;
    output
}

fn project_sphere_ndc(vp: &[f32; 16], c: [f32; 3], r: f32) -> Option<([f32; 2], [f32; 2])> {
    let (mut min_xy, mut max_xy) = ([1.0_f32; 2], [-1.0_f32; 2]);
    for ox in [-r, r] {
        for oy in [-r, r] {
            for oz in [-r, r] {
                let (px, py, pz) = (c[0] + ox, c[1] + oy, c[2] + oz);
                let cx = vp[0] * px + vp[4] * py + vp[8] * pz + vp[12];
                let cy = vp[1] * px + vp[5] * py + vp[9] * pz + vp[13];
                let cw = vp[3] * px + vp[7] * py + vp[11] * pz + vp[15];
                if cw <= 1e-4 {
                    return None;
                }
                let (nx, ny) = ((cx / cw).clamp(-1.0, 1.0), (cy / cw).clamp(-1.0, 1.0));
                min_xy = [min_xy[0].min(nx), min_xy[1].min(ny)];
                max_xy = [max_xy[0].max(nx), max_xy[1].max(ny)];
            }
        }
    }
    Some((min_xy, max_xy))
}
