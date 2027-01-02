//! Phase 5: Dual Rasterization (Compute SW Rasterizer + Mesh Shaders), Nanite Voxels,
//! and ADR 0050 hardware tier selection.

use std::mem::size_of;

use genos_math::floor_i32;
use genos_scene::RasterPath;

use crate::nanite_vis::VisBuffer;

/// Compiled SPIR-V bytecode for `shaders/cluster_sw_raster.comp` (Tier 3 SW rasterizer).
pub static CLUSTER_SW_RASTER_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cluster_sw_raster.comp.spv"));

/// Compiled SPIR-V bytecode for `shaders/cluster_voxel_raster.comp` (Tier 3 Nanite Voxels).
pub static CLUSTER_VOXEL_RASTER_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cluster_voxel_raster.comp.spv"));

/// Compiled SPIR-V bytecode for `shaders/cluster_task.task` (Tier 2 mesh-shader task stage).
pub static CLUSTER_TASK_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cluster_task.task.spv"));

/// Compiled SPIR-V bytecode for `shaders/cluster_mesh.mesh` (Tier 2 mesh-shader mesh stage).
pub static CLUSTER_MESH_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cluster_mesh.mesh.spv"));

/// Bit flag in the 8-bit visibility primitive ID distinguishing voxel cells from triangles.
pub const VOXEL_PRIM_FLAG: u32 = 0x80;

/// Device capability flags controlling ADR 0050 rasterization tier selection.
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors discrete Vulkan device capability feature booleans"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceRasterCaps {
    pub vulkan_1_3: bool,
    pub mesh_shader: bool,
    pub shader_int64: bool,
    pub atomic_int64_buffer: bool,
    pub atomic_int64_image: bool,
    pub subgroup_size: u32,
}

impl DeviceRasterCaps {
    /// Hardware floor preset: GTX 1060 / RX 580 (Vulkan 1.1/1.2, no mesh shaders, no 64-bit atomics).
    #[must_use]
    pub const fn gtx_1060() -> Self {
        Self {
            vulkan_1_3: false,
            mesh_shader: false,
            shader_int64: true,
            atomic_int64_buffer: false,
            atomic_int64_image: false,
            subgroup_size: 32,
        }
    }

    /// Software Vulkan CI preset: Mesa lavapipe (no mesh shaders, no 64-bit buffer atomics).
    #[must_use]
    pub const fn lavapipe() -> Self {
        Self {
            vulkan_1_3: true,
            mesh_shader: false,
            shader_int64: true,
            atomic_int64_buffer: false,
            atomic_int64_image: false,
            subgroup_size: 8,
        }
    }

    /// Modern target preset: RTX 4070 (Vulkan 1.3, mesh shaders, 64-bit buffer & image atomics).
    #[must_use]
    pub const fn rtx_4070() -> Self {
        Self {
            vulkan_1_3: true,
            mesh_shader: true,
            shader_int64: true,
            atomic_int64_buffer: true,
            atomic_int64_image: true,
            subgroup_size: 32,
        }
    }

    /// Returns true when the device satisfies the Vulkan requirements for `tier`.
    #[must_use]
    pub const fn supports_tier(self, tier: ActiveRasterTier) -> bool {
        match tier {
            ActiveRasterTier::Tier0DiscreteIndirect | ActiveRasterTier::Tier1ClusterIndirect => {
                true
            }
            ActiveRasterTier::Tier2MeshShader => self.vulkan_1_3 && self.mesh_shader,
            ActiveRasterTier::Tier3SwComputeAndVoxels => {
                self.vulkan_1_3 && self.shader_int64 && self.atomic_int64_buffer
            }
        }
    }
}

/// Active ADR 0050 rasterization tier selected for the current device and parity gate state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ActiveRasterTier {
    Tier0DiscreteIndirect,
    Tier1ClusterIndirect,
    Tier2MeshShader,
    Tier3SwComputeAndVoxels,
}

impl ActiveRasterTier {
    /// Zero-based tier index (`0..=3`) matching `tier_gate_passed`.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Tier0DiscreteIndirect => 0,
            Self::Tier1ClusterIndirect => 1,
            Self::Tier2MeshShader => 2,
            Self::Tier3SwComputeAndVoxels => 3,
        }
    }

    /// Human-readable label for telemetry and debug HUD output.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Tier0DiscreteIndirect => "tier0_discrete_indirect",
            Self::Tier1ClusterIndirect => "tier1_cluster_indirect",
            Self::Tier2MeshShader => "tier2_mesh_shader",
            Self::Tier3SwComputeAndVoxels => "tier3_sw_compute_and_voxels",
        }
    }
}

/// Result of ADR 0050 tier selection including the diagnostic reason when falling back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierSelection {
    pub tier: ActiveRasterTier,
    pub fallback_reason: Option<&'static str>,
}

impl TierSelection {
    const fn ok(tier: ActiveRasterTier) -> Self {
        Self { tier, fallback_reason: None }
    }

    const fn fallback(tier: ActiveRasterTier, reason: &'static str) -> Self {
        Self { tier, fallback_reason: Some(reason) }
    }
}

/// Select the active rasterization tier with an optional fallback reason (ADR 0050).
#[must_use]
pub const fn select_raster_tier_diagnosed(
    requested: RasterPath,
    caps: DeviceRasterCaps,
    tier_gate_passed: [bool; 4],
) -> TierSelection {
    let highest_auto = highest_supported_passing_tier(caps, tier_gate_passed);

    match requested {
        RasterPath::Auto => TierSelection::ok(highest_auto),
        RasterPath::Indirect => {
            if tier_gate_passed[1] {
                TierSelection::ok(ActiveRasterTier::Tier1ClusterIndirect)
            } else {
                TierSelection::fallback(
                    ActiveRasterTier::Tier0DiscreteIndirect,
                    "tier 1 parity gate failed; fell back to tier 0",
                )
            }
        }
        RasterPath::Mesh => {
            if !caps.supports_tier(ActiveRasterTier::Tier2MeshShader) {
                TierSelection::fallback(
                    highest_non_sw_tier(tier_gate_passed),
                    "device lacks VK_EXT_mesh_shader or Vulkan 1.3; fell back from tier 2",
                )
            } else if !tier_gate_passed[2] {
                TierSelection::fallback(
                    highest_non_sw_tier(tier_gate_passed),
                    "tier 2 parity gate failed; fell back from tier 2",
                )
            } else {
                TierSelection::ok(ActiveRasterTier::Tier2MeshShader)
            }
        }
        RasterPath::Software => {
            if !caps.supports_tier(ActiveRasterTier::Tier3SwComputeAndVoxels) {
                TierSelection::fallback(
                    highest_auto,
                    "device lacks 64-bit buffer atomics or Vulkan 1.3; fell back from tier 3",
                )
            } else if !tier_gate_passed[3] {
                TierSelection::fallback(
                    highest_auto,
                    "tier 3 parity gate failed; fell back from tier 3",
                )
            } else {
                TierSelection::ok(ActiveRasterTier::Tier3SwComputeAndVoxels)
            }
        }
    }
}

/// Select the active ADR 0050 rasterization tier for `requested`, `caps`, and `tier_gate_passed`.
///
/// - `GTX 1060` and `lavapipe` fall back cleanly to Tier 1 or Tier 0.
/// - `RasterPath::Auto` never selects a tier whose parity gate failed.
/// - Explicit requests fall back to the highest supported passing tier when the device lacks
///   required extensions or when the tier's parity gate failed.
#[must_use]
pub const fn select_raster_tier(
    requested: RasterPath,
    caps: DeviceRasterCaps,
    tier_gate_passed: [bool; 4],
) -> ActiveRasterTier {
    select_raster_tier_diagnosed(requested, caps, tier_gate_passed).tier
}

const fn highest_non_sw_tier(tier_gate_passed: [bool; 4]) -> ActiveRasterTier {
    if tier_gate_passed[1] {
        ActiveRasterTier::Tier1ClusterIndirect
    } else {
        ActiveRasterTier::Tier0DiscreteIndirect
    }
}

const fn highest_supported_passing_tier(
    caps: DeviceRasterCaps,
    tier_gate_passed: [bool; 4],
) -> ActiveRasterTier {
    if caps.supports_tier(ActiveRasterTier::Tier3SwComputeAndVoxels) && tier_gate_passed[3] {
        ActiveRasterTier::Tier3SwComputeAndVoxels
    } else if caps.supports_tier(ActiveRasterTier::Tier2MeshShader) && tier_gate_passed[2] {
        ActiveRasterTier::Tier2MeshShader
    } else if tier_gate_passed[1] {
        ActiveRasterTier::Tier1ClusterIndirect
    } else {
        ActiveRasterTier::Tier0DiscreteIndirect
    }
}

/// 4x4x4 volumetric Nanite Voxel brick for distant porous foliage DAG nodes.
///
/// Bit `x + y * 4 + z * 16` in `mask` marks occupancy of cell `(x, y, z)`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoxelBrick {
    pub mask: u64,
    pub min: [f32; 3],
    pub extent: f32,
    pub normal_packed: [i8; 3],
    pub flags: u8,
    pub material_id: u32,
    pub bone_index: u16,
    pub cluster_slot: u16,
    pub reserved: u32,
}

const _: () = assert!(size_of::<VoxelBrick>() == 40);

impl VoxelBrick {
    /// Number of occupied cells in this 4x4x4 brick (`0..=64`).
    #[must_use]
    pub const fn occupied_count(&self) -> u32 {
        self.mask.count_ones()
    }

    /// Returns true if cell `(x, y, z)` (`0..4`) is occupied.
    #[must_use]
    pub const fn is_occupied(&self, x: u32, y: u32, z: u32) -> bool {
        if x >= 4 || y >= 4 || z >= 4 {
            return false;
        }
        let bit = x + y * 4 + z * 16;
        (self.mask & (1_u64 << bit)) != 0
    }

    /// Local-space center of cell `(x, y, z)`.
    #[must_use]
    pub fn cell_center(&self, x: u32, y: u32, z: u32) -> [f32; 3] {
        let cell = self.extent * 0.25;
        [
            self.min[0] + (u32_to_f32(x) + 0.5) * cell,
            self.min[1] + (u32_to_f32(y) + 0.5) * cell,
            self.min[2] + (u32_to_f32(z) + 0.5) * cell,
        ]
    }

    /// Decode the packed signed-byte normal back to an approximate unit vector.
    #[must_use]
    pub fn decoded_normal(&self) -> [f32; 3] {
        let raw = [
            f32::from(self.normal_packed[0]) / 127.0,
            f32::from(self.normal_packed[1]) / 127.0,
            f32::from(self.normal_packed[2]) / 127.0,
        ];
        normalize3(raw)
    }
}

/// Voxelize a triangle soup into a 4x4x4 [`VoxelBrick`], preserving canopy occupancy and gaps.
#[must_use]
pub fn voxelize_triangles(
    positions: &[[f32; 3]],
    indices: &[u32],
    material_id: u32,
    bone_index: u16,
) -> VoxelBrick {
    voxelize_with_samples(positions, indices, material_id, bone_index, |_, _, _| {})
}

/// Reuse the occupancy walk to bake a small colour volume. Report each
/// triangle once, with its touched cells and twice its area.
pub(crate) fn voxelize_with_samples(
    positions: &[[f32; 3]],
    indices: &[u32],
    material_id: u32,
    bone_index: u16,
    mut sample: impl FnMut([u32; 3], u64, f32),
) -> VoxelBrick {
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut any_vertex = false;

    for &idx in indices {
        if let Some(&p) = positions.get(usize::try_from(idx).unwrap_or(usize::MAX)) {
            any_vertex = true;
            for axis in 0..3 {
                bmin[axis] = bmin[axis].min(p[axis]);
                bmax[axis] = bmax[axis].max(p[axis]);
            }
        }
    }

    if !any_vertex {
        return VoxelBrick {
            mask: 0,
            min: [0.0; 3],
            extent: 0.0,
            normal_packed: [0, 127, 0],
            flags: 0,
            material_id,
            bone_index,
            cluster_slot: 0,
            reserved: 0,
        };
    }

    let extent = (bmax[0] - bmin[0])
        .max(bmax[1] - bmin[1])
        .max(bmax[2] - bmin[2])
        .max(1.0e-4);
    let inv_cell = 4.0 / extent;

    let mut mask = 0_u64;
    let mut normal_acc = [0.0_f32; 3];

    for tri in indices.as_chunks::<3>().0 {
        let (Some(&p0), Some(&p1), Some(&p2)) = (
            positions.get(usize::try_from(tri[0]).unwrap_or(usize::MAX)),
            positions.get(usize::try_from(tri[1]).unwrap_or(usize::MAX)),
            positions.get(usize::try_from(tri[2]).unwrap_or(usize::MAX)),
        ) else {
            continue;
        };

        let e1 = sub3(p1, p0);
        let e2 = sub3(p2, p0);
        let n = cross3(e1, e2);
        normal_acc[0] += n[0];
        normal_acc[1] += n[1];
        normal_acc[2] += n[2];

        let mut cells = 0_u64;
        // Sample triangle surface on a 5x5 barycentric lattice to mark intersected cells
        // without filling empty sky gaps between separate leaves.
        for iu in 0..=4_u8 {
            let u = f32::from(iu) * 0.25;
            for iv in 0..=(4 - iu) {
                let v = f32::from(iv) * 0.25;
                let w = 1.0 - u - v;
                let pt = [
                    p0[0] * w + p1[0] * u + p2[0] * v,
                    p0[1] * w + p1[1] * u + p2[1] * v,
                    p0[2] * w + p1[2] * u + p2[2] * v,
                ];
                let cx = floor_i32(f64::from((pt[0] - bmin[0]) * inv_cell)).clamp(0, 3);
                let cy = floor_i32(f64::from((pt[1] - bmin[1]) * inv_cell)).clamp(0, 3);
                let cz = floor_i32(f64::from((pt[2] - bmin[2]) * inv_cell)).clamp(0, 3);
                let bit = u32::try_from(cx).unwrap_or(0)
                    + u32::try_from(cy).unwrap_or(0) * 4
                    + u32::try_from(cz).unwrap_or(0) * 16;
                cells |= 1_u64 << bit;
            }
        }
        mask |= cells;
        sample(*tri, cells, (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt());
    }

    let unit_n = normalize3(normal_acc);
    let normal_packed = [
        pack_snorm_i8(unit_n[0]),
        pack_snorm_i8(unit_n[1]),
        pack_snorm_i8(unit_n[2]),
    ];

    VoxelBrick {
        mask,
        min: bmin,
        extent,
        normal_packed,
        flags: 0,
        material_id,
        bone_index,
        cluster_slot: 0,
        reserved: 0,
    }
}

/// CPU reference implementation of `shaders/cluster_sw_raster.comp`.
///
/// Rasterizes triangles into `vis_buffer` using half-space edge functions, the top-left fill
/// rule, optional backface culling, and reversed-Z `atomicMax` writes. Returns the number of
/// winning pixel writes.
pub fn rasterize_sw_cluster_cpu(
    positions: &[[f32; 3]],
    indices: &[u32],
    cluster_slot: u32,
    view_proj: &[f32; 16],
    instance_scale: f32,
    cull_backface: bool,
    vis_buffer: &mut VisBuffer,
) -> usize {
    let width = vis_buffer.width();
    let height = vis_buffer.height();
    if width == 0 || height == 0 {
        return 0;
    }

    let wf = u32_to_f32(width);
    let hf = u32_to_f32(height);
    let bound_x = i32::try_from(width.saturating_sub(1)).unwrap_or(0);
    let bound_y = i32::try_from(height.saturating_sub(1)).unwrap_or(0);
    let scale = instance_scale.abs().max(1.0e-4);
    let mut written = 0_usize;

    for (tri_idx, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
        let (Some(&p0), Some(&p1), Some(&p2)) = (
            positions.get(usize::try_from(tri[0]).unwrap_or(usize::MAX)),
            positions.get(usize::try_from(tri[1]).unwrap_or(usize::MAX)),
            positions.get(usize::try_from(tri[2]).unwrap_or(usize::MAX)),
        ) else {
            continue;
        };

        let c0 = mul_mat4_point(view_proj, scale3(p0, scale));
        let c1 = mul_mat4_point(view_proj, scale3(p1, scale));
        let c2 = mul_mat4_point(view_proj, scale3(p2, scale));
        if c0[3] <= 1.0e-6 || c1[3] <= 1.0e-6 || c2[3] <= 1.0e-6 {
            continue;
        }

        let s0 = ndc_to_screen([c0[0] / c0[3], c0[1] / c0[3]], wf, hf);
        let s1 = ndc_to_screen([c1[0] / c1[3], c1[1] / c1[3]], wf, hf);
        let s2 = ndc_to_screen([c2[0] / c2[3], c2[1] / c2[3]], wf, hf);

        let area = edge_fn(s0, s1, s2);
        if area.abs() <= 1.0e-8 {
            continue;
        }
        if cull_backface && area < 0.0 {
            continue;
        }

        let (v0, v1, v2, z0, z1, z2) = if area > 0.0 {
            (s0, s1, s2, c0[2] / c0[3], c1[2] / c1[3], c2[2] / c2[3])
        } else {
            (s0, s2, s1, c0[2] / c0[3], c2[2] / c2[3], c1[2] / c1[3])
        };
        let inv_area = 1.0 / area.abs();

        let x_lo = floor_i32(f64::from(v0[0].min(v1[0]).min(v2[0]))).clamp(0, bound_x);
        let x_hi = floor_i32(f64::from(v0[0].max(v1[0]).max(v2[0]))).clamp(0, bound_x);
        let y_lo = floor_i32(f64::from(v0[1].min(v1[1]).min(v2[1]))).clamp(0, bound_y);
        let y_hi = floor_i32(f64::from(v0[1].max(v1[1]).max(v2[1]))).clamp(0, bound_y);

        let tl0 = is_top_left(v1, v2);
        let tl1 = is_top_left(v2, v0);
        let tl2 = is_top_left(v0, v1);
        let tri_id = u32::try_from(tri_idx).unwrap_or(0) & 0xFF;

        for py in y_lo..=y_hi {
            let fy = i32_to_f32(py) + 0.5;
            for px in x_lo..=x_hi {
                let fx = i32_to_f32(px) + 0.5;
                let e0 = edge_fn(v1, v2, [fx, fy]);
                let e1 = edge_fn(v2, v0, [fx, fy]);
                let e2 = edge_fn(v0, v1, [fx, fy]);

                let in0 = if tl0 { e0 >= 0.0 } else { e0 > 0.0 };
                let in1 = if tl1 { e1 >= 0.0 } else { e1 > 0.0 };
                let in2 = if tl2 { e2 >= 0.0 } else { e2 > 0.0 };
                if !in0 || !in1 || !in2 {
                    continue;
                }

                let w0 = e0 * inv_area;
                let w1 = e1 * inv_area;
                let w2 = 1.0 - w0 - w1;
                let z = w0 * z0 + w1 * z1 + w2 * z2;
                let ux = u32::try_from(px).unwrap_or(0);
                let uy = u32::try_from(py).unwrap_or(0);
                if vis_buffer.write_atomic_max(ux, uy, z, cluster_slot, tri_id) {
                    written = written.saturating_add(1);
                }
            }
        }
    }

    written
}

/// CPU reference implementation of `shaders/cluster_voxel_raster.comp`.
///
/// Transforms each occupied cell of `brick` by `bone_transform`, projects into `vis_buffer`,
/// and writes `(depth_bits << 32) | ((cluster_slot << 8) | VOXEL_PRIM_FLAG | cell_idx)` via
/// reversed-Z `atomicMax`. Returns the number of winning pixel writes.
pub fn rasterize_voxel_brick_cpu(
    brick: &VoxelBrick,
    cluster_slot: u32,
    bone_transform: &[f32; 16],
    view_proj: &[f32; 16],
    tan_half_fov_y: f32,
    vis_buffer: &mut VisBuffer,
) -> usize {
    let width = vis_buffer.width();
    let height = vis_buffer.height();
    if width == 0 || height == 0 || brick.mask == 0 || brick.extent <= 0.0 {
        return 0;
    }

    let wf = u32_to_f32(width);
    let hf = u32_to_f32(height);
    let bound_x = i32::try_from(width.saturating_sub(1)).unwrap_or(0);
    let bound_y = i32::try_from(height.saturating_sub(1)).unwrap_or(0);
    let cell_size = brick.extent * 0.25;
    let mut written = 0_usize;

    for cell_idx in 0_u32..64 {
        if (brick.mask & (1_u64 << cell_idx)) == 0 {
            continue;
        }
        let cx = cell_idx & 3;
        let cy = (cell_idx >> 2) & 3;
        let cz = (cell_idx >> 4) & 3;

        let local_center = brick.cell_center(cx, cy, cz);
        let world_h = mul_mat4_point(bone_transform, local_center);
        let world_pos = [world_h[0], world_h[1], world_h[2]];
        let clip = mul_mat4_point(view_proj, world_pos);
        if clip[3] <= 1.0e-6 {
            continue;
        }

        let z = clip[2] / clip[3];
        if !z.is_finite() || z <= 0.0 || z > 1.0 {
            continue;
        }

        let screen = ndc_to_screen([clip[0] / clip[3], clip[1] / clip[3]], wf, hf);
        let radius_px = ((cell_size * 0.5 * hf)
            / (2.0 * clip[3] * tan_half_fov_y.max(1.0e-5)).max(1.0e-4))
        .clamp(0.5, 8.0);

        if screen[0] + radius_px < 0.0
            || screen[0] - radius_px >= wf
            || screen[1] + radius_px < 0.0
            || screen[1] - radius_px >= hf
        {
            continue;
        }

        let x_lo = floor_i32(f64::from(screen[0] - radius_px)).clamp(0, bound_x);
        let x_hi = floor_i32(f64::from(screen[0] + radius_px)).clamp(0, bound_x);
        let y_lo = floor_i32(f64::from(screen[1] - radius_px)).clamp(0, bound_y);
        let y_hi = floor_i32(f64::from(screen[1] + radius_px)).clamp(0, bound_y);
        let voxel_prim = VOXEL_PRIM_FLAG | (cell_idx & 0x3F);

        for py in y_lo..=y_hi {
            for px in x_lo..=x_hi {
                let ux = u32::try_from(px).unwrap_or(0);
                let uy = u32::try_from(py).unwrap_or(0);
                if vis_buffer.write_atomic_max(ux, uy, z, cluster_slot, voxel_prim) {
                    written = written.saturating_add(1);
                }
            }
        }
    }

    written
}

fn edge_fn(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

fn is_top_left(a: [f32; 2], b: [f32; 2]) -> bool {
    let ex = b[0] - a[0];
    let ey = b[1] - a[1];
    (ey < 0.0) || (ey == 0.0 && ex > 0.0)
}

fn ndc_to_screen(ndc: [f32; 2], width: f32, height: f32) -> [f32; 2] {
    [(ndc[0] * 0.5 + 0.5) * width, (ndc[1] * 0.5 + 0.5) * height]
}

fn mul_mat4_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
        m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
    ]
}

fn scale3(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1.0e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn pack_snorm_i8(v: f32) -> i8 {
    let clamped = (v.clamp(-1.0, 1.0) * 127.0).round();
    let quantized = floor_i32(f64::from(clamped)).clamp(-127, 127);
    i8::try_from(quantized).unwrap_or(0)
}

fn u32_to_f32(v: u32) -> f32 {
    let hi = u16::try_from(v >> 16).unwrap_or(0);
    let lo = u16::try_from(v & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}

fn i32_to_f32(v: i32) -> f32 {
    let hi = i16::try_from(v >> 16).unwrap_or(0);
    let lo = u16::try_from(v & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}
