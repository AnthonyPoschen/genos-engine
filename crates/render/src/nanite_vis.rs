//! Phase 3: GPU Cluster DAG traversal, Visibility Buffer, and 1x1 compute shade binning.
//!
//! Embeds the five Phase 3 SPIR-V shader modules (`cluster_cull.comp`, `vis_hw.vert`,
//! `vis_hw.frag`, `vis_classify.comp`, `vis_shade.comp`), defines the GPU buffer
//! layouts (`GpuClusterRecord`, `GpuPageRequest`), provides the 64-bit reversed-Z
//! [`VisBuffer`], a deterministic CPU reference implementation
//! ([`render_vis_cpu_reference`]), and [`ClusterSizeBenchmark`] for comparing
//! `64v/64t`, `64v/128t`, and `128v/128t` cluster limits.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::mem::size_of;

use genos_load::{BackfaceCone, BoundingSphere, ClusterDag, ClusterHeader, ClusterPage};
use genos_math::{f32_from_f64, floor_i32};

use crate::gpu_scene::{
    sphere_in_frustum, unpack_quat, GpuInstanceRecord, HiZPyramid, WORLD_CELL_SIZE_M,
};
use crate::reversed_z::depth_at_distance;

/// Compiled SPIR-V bytecode for `shaders/cluster_cull.comp`.
pub static CLUSTER_CULL_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/cluster_cull.comp.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_hw.vert`.
pub static VIS_HW_VERT_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_hw.vert.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_hw.frag`.
pub static VIS_HW_FRAG_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_hw.frag.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_classify.comp`.
pub static VIS_CLASSIFY_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_classify.comp.spv"));
/// Compiled SPIR-V bytecode for `shaders/vis_shade.comp`.
pub static VIS_SHADE_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/vis_shade.comp.spv"));
/// Compiled SPIR-V bytecode for `shaders/nanite_vis_to_hiz.comp`.
pub static NANITE_VIS_TO_HIZ_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/nanite_vis_to_hiz.comp.spv"));
/// Compiled SPIR-V bytecode for `shaders/nanite_depth_resolve.vert`.
pub static NANITE_DEPTH_RESOLVE_VERT_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/nanite_depth_resolve.vert.spv"));
/// Compiled SPIR-V bytecode for `shaders/nanite_depth_resolve.frag`.
pub static NANITE_DEPTH_RESOLVE_FRAG_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/nanite_depth_resolve.frag.spv"));
/// Compiled SPIR-V bytecode for `shaders/scene_hiz.comp`.
pub static SCENE_HIZ_SPV: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/scene_hiz.comp.spv"));

/// Sentinel visibility ID for an empty pixel in a 32-bit `R32_UINT` visibility target.
pub const VIS_EMPTY: u32 = u32::MAX;

/// Sentinel ID for absent parent/child references in GPU records.
pub const INVALID_GPU_ID: u32 = u32::MAX;

/// Stride in `u32` words per pixel in Genos Engine's G-buffer (`gbuffer_layout.glsl`).
pub const GBUF_STRIDE: usize = 6;

const GBUF_FLAG_BASE: u32 = 1;
const GBUF_FLAG_PBR: u32 = 2;

/// 6-word G-buffer pixel record matching `gbuffer_layout.glsl` and `lighting_pack.glsl`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GbufferPixelWords(pub [u32; 6]);

impl GbufferPixelWords {
    /// Unpack linear eye-to-surface distance in metres from word 0.
    #[must_use]
    pub const fn distance_m(self) -> f32 {
        f32::from_bits(self.0[0])
    }

    /// Unpack octahedral shading normal from word 1 (`lighting_unpack_normal`).
    #[must_use]
    pub fn normal(self) -> [f32; 3] {
        oct_decode(unpack_snorm2x16(self.0[1]))
    }

    /// Unpack geometric surface normal from word 4 (`lighting_surface_normal`).
    #[must_use]
    pub fn surface_normal(self) -> [f32; 3] {
        unpack_surface_normal(self.0[4], self.normal())
    }

    /// Unpack RGB base albedo from word 2.
    #[must_use]
    pub fn albedo(self) -> [f32; 3] {
        let rgba = unpack_unorm4x8(self.0[2]);
        [rgba[0], rgba[1], rgba[2]]
    }

    /// Unpack RGB9E5 emission from word 3 (`lighting_unpack_rgb9e5`).
    #[must_use]
    pub fn emission(self) -> [f32; 3] {
        unpack_rgb9e5(self.0[3])
    }

    /// Unpack `(roughness, metallic)` from word 4, respecting `GBUF_FLAG_BASE`.
    #[must_use]
    pub fn roughness_metallic(self) -> (f32, f32) {
        let mr = unpack_unorm4x8(self.0[4]);
        let flags = (self.0[4] >> 24) & 3;
        let metallic = if (flags & GBUF_FLAG_BASE) != 0 {
            mr[1]
        } else {
            0.0
        };
        (mr[0], metallic)
    }

    /// Return the packed object / transform ID from word 5 (`0` = none).
    #[must_use]
    pub const fn object_id(self) -> u32 {
        self.0[5]
    }
}

/// Pack a surface sample into Genos Engine's exact 6-word G-buffer layout
/// (`gbuffer_layout.glsl` + `lighting_pack.glsl`).
#[expect(
    clippy::too_many_arguments,
    reason = "mirrors the 6-word G-buffer surface fields directly"
)]
#[must_use]
pub fn pack_gbuffer_words(
    distance_m: f32,
    normal: [f32; 3],
    geo_normal: [f32; 3],
    albedo: [f32; 3],
    emission: [f32; 3],
    roughness: f32,
    metallic: f32,
    object_id: u32,
) -> GbufferPixelWords {
    let w0 = distance_m.max(1.0e-6).to_bits();
    let w1 = pack_snorm2x16(oct_encode(normal));
    let w2 = pack_unorm4x8([albedo[0], albedo[1], albedo[2], 0.0]);
    let w3 = pack_rgb9e5(emission);
    let w4 = pack_unorm4x8([roughness, metallic, 0.0, 0.0])
        | ((GBUF_FLAG_BASE | GBUF_FLAG_PBR) << 24)
        | pack_surface_normal(geo_normal);
    let w5 = object_id;
    GbufferPixelWords([w0, w1, w2, w3, w4, w5])
}

/// Debug visualization modes for the Visibility Buffer pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VisViewMode {
    Lit,
    Cluster,
    DagLevel,
    Overdraw,
    HiZ,
    VisBins,
}

impl VisViewMode {
    /// Human-readable CLI/HUD label for this view mode.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lit => "lit",
            Self::Cluster => "cluster",
            Self::DagLevel => "dag_level",
            Self::Overdraw => "overdraw",
            Self::HiZ => "hiz",
            Self::VisBins => "vis_bins",
        }
    }
}

/// 112-byte std430 cluster descriptor matching `nanite_common.glsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuClusterRecord {
    pub bounds_center_radius: [f32; 4],
    pub self_group_bounds_center_radius: [f32; 4],
    pub parent_bounds_center_radius: [f32; 4],
    pub cone_apex_self_error: [f32; 4],
    pub cone_axis_cutoff: [f32; 4],
    pub parent_error: f32,
    pub page_id: u32,
    pub child_group_id: u32,
    pub material_id: u32,
    pub vertex_offset: u32,
    pub index_offset: u32,
    pub tri_and_vert_count: u32,
    pub asset_and_mip: u32,
}

const _: () = assert!(size_of::<GpuClusterRecord>() == 112);

impl GpuClusterRecord {
    /// Pack `(tri_count, vert_count)` into `tri_and_vert_count` (low 16 = triangles, high 16 = vertices).
    #[must_use]
    pub const fn pack_tri_vert_count(tri_count: u16, vert_count: u16) -> u32 {
        let lo = tri_count.to_le_bytes();
        let hi = vert_count.to_le_bytes();
        u32::from_le_bytes([lo[0], lo[1], hi[0], hi[1]])
    }

    /// Unpack the triangle count from the low 16 bits of `tri_and_vert_count`.
    #[must_use]
    pub const fn triangle_count(&self) -> u32 {
        self.tri_and_vert_count & 0xFFFF
    }

    /// Unpack the vertex count from the high 16 bits of `tri_and_vert_count`.
    #[must_use]
    pub const fn vertex_count(&self) -> u32 {
        let v = self.tri_and_vert_count >> 16;
        if v == 0 {
            64
        } else {
            v
        }
    }

    /// Pack a [`ClusterHeader`] into its GPU std430 representation.
    #[must_use]
    pub fn from_header(header: &ClusterHeader, asset_id: u16, child_group_id: u32) -> Self {
        let parent_error = if header.parent_error.is_finite() {
            header.parent_error
        } else {
            1.0e32
        };
        Self {
            bounds_center_radius: [
                header.bounds.center[0],
                header.bounds.center[1],
                header.bounds.center[2],
                header.bounds.radius,
            ],
            self_group_bounds_center_radius: [
                header.self_group_bounds.center[0],
                header.self_group_bounds.center[1],
                header.self_group_bounds.center[2],
                header.self_group_bounds.radius,
            ],
            parent_bounds_center_radius: [
                header.parent_bounds.center[0],
                header.parent_bounds.center[1],
                header.parent_bounds.center[2],
                header.parent_bounds.radius,
            ],
            cone_apex_self_error: [
                header.cone.apex[0],
                header.cone.apex[1],
                header.cone.apex[2],
                header.self_error,
            ],
            cone_axis_cutoff: [
                header.cone.axis[0],
                header.cone.axis[1],
                header.cone.axis[2],
                header.cone.cutoff,
            ],
            parent_error,
            page_id: header.page_id,
            child_group_id,
            material_id: header.material_index,
            vertex_offset: header.vertex_offset,
            index_offset: header.triangle_offset.saturating_mul(3),
            tri_and_vert_count: Self::pack_tri_vert_count(
                header.triangle_count,
                header.vertex_count,
            ),
            asset_and_mip: (u32::from(asset_id) << 16) | u32::from(header.mip_level),
        }
    }
}

/// 16-byte deduplicated streaming page request emitted by `cluster_cull.comp`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuPageRequest {
    pub asset_id: u32,
    pub page_id: u32,
    pub priority: f32,
    pub flags: u32,
}

const _: () = assert!(size_of::<GpuPageRequest>() == 16);

/// 8-byte visible cluster indirection record matching `VisibleClusters` in Nanite shaders.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuVisibleCluster {
    pub instance_id: u32,
    pub cluster_id: u32,
}

const _: () = assert!(size_of::<GpuVisibleCluster>() == 8);

/// 80-byte std430 full-affine per-instance transform matching `nanite_common.glsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuInstanceTransform {
    /// `xyz` = basis X column. `w` holds the skin offset bits or a flagged rigid LOD scale.
    pub col0: [f32; 4],
    /// `xyz` = basis Y column, `w` = `f32::from_bits((flags << 16) | skin_count)`.
    pub col1: [f32; 4],
    /// `xyz` = basis Z column, `w` = `f32::from_bits(object_id)` (`INVALID_GPU_ID` = fallback `inst_idx + 1`).
    pub col2: [f32; 4],
    /// `xyz` = world translation in metres, `w` = conservative max axis scale (`> 0`).
    pub col3: [f32; 4],
    /// `[material_base, material_max_local, dyn_sphere_base, skin_cluster_base]`.
    /// Wind-bounded plants use the last two words for rotation and shift bounds.
    pub meta: [u32; 4],
}

const _: () = assert!(size_of::<GpuInstanceTransform>() == 80);
const NANITE_INST_FLAG_LOD_SCALE: u32 = 256;

impl Default for GpuInstanceTransform {
    fn default() -> Self {
        Self {
            col0: [1.0, 0.0, 0.0, 0.0],
            col1: [0.0, 1.0, 0.0, 0.0],
            col2: [0.0, 0.0, 1.0, f32::from_bits(INVALID_GPU_ID)],
            col3: [0.0, 0.0, 0.0, 1.0],
            meta: [0, INVALID_GPU_ID, INVALID_GPU_ID, 0],
        }
    }
}

impl GpuInstanceTransform {
    /// Build a full-affine 80-byte instance transform from a column-major 4x4 matrix.
    #[must_use]
    pub fn from_matrix(cols: [f32; 16], object_id: u32, two_sided: bool) -> Self {
        let c0 = [cols[0], cols[1], cols[2]];
        let c1 = [cols[4], cols[5], cols[6]];
        let c2 = [cols[8], cols[9], cols[10]];
        let sx = (c0[0] * c0[0] + c0[1] * c0[1] + c0[2] * c0[2]).sqrt();
        let sy = (c1[0] * c1[0] + c1[1] * c1[1] + c1[2] * c1[2]).sqrt();
        let sz = (c2[0] * c2[0] + c2[1] * c2[1] + c2[2] * c2[2]).sqrt();
        let max_scale = sx.max(sy).max(sz).max(1.0e-4);
        let flags = u32::from(two_sided);
        Self {
            col0: [c0[0], c0[1], c0[2], f32::from_bits(0)],
            col1: [c1[0], c1[1], c1[2], f32::from_bits(flags << 16)],
            col2: [c2[0], c2[1], c2[2], f32::from_bits(object_id)],
            col3: [cols[12], cols[13], cols[14], max_scale],
            meta: [0, INVALID_GPU_ID, INVALID_GPU_ID, 0],
        }
    }

    /// Convert a 48-byte [`GpuInstanceRecord`] into its unpacked 80-byte shader transform.
    #[must_use]
    pub fn from_instance_record(rec: &GpuInstanceRecord) -> Self {
        let wx =
            f32_from_f64(f64::from(rec.cell[0]) * f64::from(WORLD_CELL_SIZE_M)) + rec.offset[0];
        let wy = rec.offset[1];
        let wz =
            f32_from_f64(f64::from(rec.cell[1]) * f64::from(WORLD_CELL_SIZE_M)) + rec.offset[2];
        let scale = rec.scale();
        let q = unpack_quat(rec.rot_packed, rec.rot_meta);
        let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
        let xx = qx * qx;
        let yy = qy * qy;
        let zz = qz * qz;
        let xy = qx * qy;
        let xz = qx * qz;
        let yz = qy * qz;
        let qwx = qw * qx;
        let qwy = qw * qy;
        let qwz = qw * qz;
        Self {
            col0: [
                (1.0 - 2.0 * (yy + zz)) * scale,
                2.0 * (xy + qwz) * scale,
                2.0 * (xz - qwy) * scale,
                f32::from_bits(0),
            ],
            col1: [
                2.0 * (xy - qwz) * scale,
                (1.0 - 2.0 * (xx + zz)) * scale,
                2.0 * (yz + qwx) * scale,
                f32::from_bits(0),
            ],
            col2: [
                2.0 * (xz + qwy) * scale,
                2.0 * (yz - qwx) * scale,
                (1.0 - 2.0 * (xx + yy)) * scale,
                f32::from_bits(INVALID_GPU_ID),
            ],
            col3: [wx, wy, wz, scale.abs().max(1.0e-4)],
            meta: [0, INVALID_GPU_ID, INVALID_GPU_ID, 0],
        }
    }

    pub(crate) fn with_rigid_lod_scale(mut self, scale: f32) -> Self {
        if scale.to_bits() != 1_f32.to_bits() {
            self.col0[3] = scale;
            self.col1[3] = f32::from_bits(self.col1[3].to_bits() | (NANITE_INST_FLAG_LOD_SCALE << 16));
        }
        self
    }

    /// Return the detail scale supplied to the cluster culler for this rigid instance.
    #[must_use]
    pub const fn lod_scale(&self) -> f32 {
        if self.col1[3].to_bits() & (NANITE_INST_FLAG_LOD_SCALE << 16) != 0 {
            self.col0[3]
        } else {
            1.
        }
    }

    /// Attach a skinning palette range (`skin_base`, `skin_count`) to this instance transform.
    #[must_use]
    pub const fn with_skin(mut self, skin_base: u32, skin_count: u16) -> Self {
        self.col0[3] = f32::from_bits(skin_base);
        let flags = self.col1[3].to_bits() & 0xFFFF_0000 & !(NANITE_INST_FLAG_LOD_SCALE << 16);
        let lo = skin_count.to_le_bytes();
        let count_u32 = u32::from_le_bytes([lo[0], lo[1], 0, 0]);
        self.col1[3] = f32::from_bits(flags | count_u32);
        self
    }

    /// Attach a per-instance material base and local primitive clamp (`base + min(rec.material_id, max_local)`).
    #[must_use]
    pub const fn with_material(mut self, base: u32, max_local: u32) -> Self {
        self.meta[0] = base;
        self.meta[1] = max_local;
        self
    }

    /// Attach per-frame dynamic cluster bounding spheres for a skinned instance.
    #[must_use]
    pub const fn with_dyn_spheres(mut self, sphere_base: u32, cluster_base: u32) -> Self {
        self.meta[2] = sphere_base;
        self.meta[3] = cluster_base;
        self
    }

    /// Transform a local-space point into world space, matching `nanite_transform_point`.
    #[must_use]
    pub fn transform_point(&self, p: [f32; 3]) -> [f32; 3] {
        [
            self.col0[0] * p[0] + self.col1[0] * p[1] + self.col2[0] * p[2] + self.col3[0],
            self.col0[1] * p[0] + self.col1[1] * p[1] + self.col2[1] * p[2] + self.col3[1],
            self.col0[2] * p[0] + self.col1[2] * p[1] + self.col2[2] * p[2] + self.col3[2],
        ]
    }

    /// Transform a local-space normal via the sign-corrected cofactor matrix, matching
    /// `nanite_transform_normal` in `nanite_common.glsl`.
    #[must_use]
    pub fn transform_normal(&self, n: [f32; 3]) -> [f32; 3] {
        let a = [self.col0[0], self.col0[1], self.col0[2]];
        let b = [self.col1[0], self.col1[1], self.col1[2]];
        let c = [self.col2[0], self.col2[1], self.col2[2]];
        let c0 = [
            b[1] * c[2] - b[2] * c[1],
            b[2] * c[0] - b[0] * c[2],
            b[0] * c[1] - b[1] * c[0],
        ];
        let c1 = [
            c[1] * a[2] - c[2] * a[1],
            c[2] * a[0] - c[0] * a[2],
            c[0] * a[1] - c[1] * a[0],
        ];
        let c2 = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let det = a[0] * c0[0] + a[1] * c0[1] + a[2] * c0[2];
        let mut wn = [
            c0[0] * n[0] + c1[0] * n[1] + c2[0] * n[2],
            c0[1] * n[0] + c1[1] * n[1] + c2[1] * n[2],
            c0[2] * n[0] + c1[2] * n[1] + c2[2] * n[2],
        ];
        if det < 0.0 {
            wn = [-wn[0], -wn[1], -wn[2]];
        }
        let len2 = wn[0] * wn[0] + wn[1] * wn[1] + wn[2] * wn[2];
        if len2 > 1.0e-20 {
            let inv = len2.sqrt().recip();
            [wn[0] * inv, wn[1] * inv, wn[2] * inv]
        } else {
            [0.0, 1.0, 0.0]
        }
    }

    /// Return the conservative max axis scale (`> 0`).
    #[must_use]
    pub fn max_scale(&self) -> f32 {
        self.col3[3].abs().max(1.0e-4)
    }

    /// Return the unpacked `object_id`, falling back to `inst_idx + 1` when `INVALID_GPU_ID`.
    #[must_use]
    pub const fn object_id(&self, inst_idx: u32) -> u32 {
        let oid = self.col2[3].to_bits();
        if oid == INVALID_GPU_ID {
            inst_idx.saturating_add(1)
        } else {
            oid
        }
    }

    /// Return the unpacked skin palette base index.
    #[must_use]
    pub const fn skin_base(&self) -> u32 {
        if self.col1[3].to_bits() & (NANITE_INST_FLAG_LOD_SCALE << 16) == 0 {
            self.col0[3].to_bits()
        } else {
            0
        }
    }

    /// Return the unpacked skin bone count.
    #[must_use]
    pub const fn skin_count(&self) -> u32 {
        self.col1[3].to_bits() & 0xFFFF
    }

    /// Return whether bit 0 (two-sided) is set in the instance flags.
    #[must_use]
    pub const fn is_two_sided(&self) -> bool {
        ((self.col1[3].to_bits() >> 16) & 1) != 0
    }
}

/// 96-byte std430 PBR material descriptor matching `nanite_common.glsl` and `material_atlas.glsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NaniteMaterialDesc {
    /// `rgb` = linear base colour factor, `a` = alpha cutoff (`> 0` = masked).
    pub base_color_factor: [f32; 4],
    /// `rgb` = linear emissive, `w` = bit-packed roughness (low 8) + metallic (bits 8..15) + flags (bits 16..23) + high flags (bits 24..31).
    pub emissive_rm: [f32; 4],
    /// `xy` = origin px, `zw` = size px (`<= 0` means untextured factor).
    pub color_atlas_rect: [f32; 4],
    /// `xy` = origin px, `zw` = size px (`<= 0` means flat vertex normal).
    pub normal_atlas_rect: [f32; 4],
    /// `xy` = occlusion atlas origin px, `zw` = size px (`<= 0` means no baked AO map).
    pub occlusion_atlas_rect: [f32; 4],
    /// `x` = full 32-bit `world_mat_flags` (carries `MAT_OCCLUSION` strength, `MAT_DETAIL_HEIGHT` span mm, `MAT_TERRAIN`), `yzw` = reserved.
    pub extra_flags: [u32; 4],
}

const _: () = assert!(size_of::<NaniteMaterialDesc>() == 96);

impl Default for NaniteMaterialDesc {
    fn default() -> Self {
        let default_flags = crate::world::MAT_BASE | crate::world::MAT_PBR;
        Self {
            base_color_factor: [1.0, 1.0, 1.0, 0.0],
            emissive_rm: [
                0.0,
                0.0,
                0.0,
                Self::pack_rm_flags(0.5, 0.0, default_flags, false),
            ],
            color_atlas_rect: [0.0; 4],
            normal_atlas_rect: [0.0; 4],
            occlusion_atlas_rect: [0.0; 4],
            extra_flags: [default_flags, 0, 0, 0],
        }
    }
}

impl NaniteMaterialDesc {
    /// Pack `(roughness, metallic, mat_flags_32, two_sided)` into the `f32` bit pattern
    /// stored in `emissive_rm[3]`:
    /// - bits `0..8`: roughness byte
    /// - bits `8..16`: metallic byte
    /// - bits `16..24`: low `world_mat_flags` bits `0..=6` + `two_sided` at bit 7
    /// - bits `24..32`: bit 24 = `MAT_TERRAIN`, bit 25 = `MAT_DETAIL_HEIGHT`
    #[must_use]
    pub fn pack_rm_flags(roughness: f32, metallic: f32, mat_flags_32: u32, two_sided: bool) -> f32 {
        let r = pack_unorm_u8(roughness);
        let m = pack_unorm_u8(metallic);
        let low_flags = (mat_flags_32 & 0x7F) | if two_sided { 0x80 } else { 0 };
        let high_flags = u32::from((mat_flags_32 & crate::world::MAT_TERRAIN) != 0)
            | (u32::from((mat_flags_32 & crate::world::MAT_DETAIL_HEIGHT) != 0) << 1);
        let packed = r | (m << 8) | (low_flags << 16) | (high_flags << 24);
        f32::from_bits(packed)
    }

    /// Build a [`NaniteMaterialDesc`] matching `gbuffer.vert` / `gbuffer.frag` surface rules.
    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors World::Surface fields directly for G-buffer parity"
    )]
    #[must_use]
    pub fn from_world_surface(
        color: [f32; 3],
        emission: [f32; 3],
        color_rect: [f32; 4],
        normal_rect: [f32; 4],
        roughness: f32,
        metallic: f32,
        world_mat_flags: u32,
        two_sided: bool,
        cutoff: f32,
    ) -> Self {
        let rough = if roughness == 0.0 {
            1.0
        } else if roughness < 0.0 {
            0.0
        } else {
            roughness.clamp(0.0, 1.0)
        };
        Self {
            base_color_factor: [color[0], color[1], color[2], cutoff],
            emissive_rm: [
                emission[0],
                emission[1],
                emission[2],
                Self::pack_rm_flags(rough, metallic, world_mat_flags, two_sided),
            ],
            color_atlas_rect: color_rect,
            normal_atlas_rect: normal_rect,
            occlusion_atlas_rect: [0.0; 4],
            extra_flags: [world_mat_flags, 0, 0, 0],
        }
    }

    /// Attach a baked ambient-occlusion atlas rectangle (`xy` = origin px, `zw` = size px).
    #[must_use]
    pub const fn with_occlusion_rect(mut self, rect: [f32; 4]) -> Self {
        self.occlusion_atlas_rect = rect;
        self
    }

    /// Unpack `(roughness, metallic, world_mat_flags, two_sided)` from `emissive_rm[3]`.
    #[must_use]
    pub fn unpack_rm_flags(&self) -> (f32, f32, u32, bool) {
        let bits = self.emissive_rm[3].to_bits();
        let r = u8::try_from(bits & 0xFF).unwrap_or(0);
        let m = u8::try_from((bits >> 8) & 0xFF).unwrap_or(0);
        let low_flags = (bits >> 16) & 0xFF;
        let high_flags = (bits >> 24) & 0xFF;
        let two_sided = (low_flags & 0x80) != 0;
        let mut world_flags = low_flags & 0x7F;
        if (high_flags & 1) != 0 {
            world_flags |= crate::world::MAT_TERRAIN;
        }
        if (high_flags & 2) != 0 {
            world_flags |= crate::world::MAT_DETAIL_HEIGHT;
        }
        (f32::from(r) / 255.0, f32::from(m) / 255.0, world_flags, two_sided)
    }
}

/// Split of visible clusters into hardware-raster and software-raster queues.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RasterQueueSplit {
    pub hw_clusters: Vec<u32>,
    pub sw_clusters: Vec<u32>,
}

/// Pack reversed-Z depth and `(cluster_slot, tri_id)` into a 64-bit Visibility Buffer word.
#[must_use]
pub fn pack_vis(depth: f32, cluster_slot: u32, tri_id: u32) -> u64 {
    let vis_id = (cluster_slot << 8) | (tri_id & 0xFF);
    (u64::from(depth.to_bits()) << 32) | u64::from(vis_id)
}

/// Unpack a 64-bit Visibility Buffer word into `(depth, cluster_slot, tri_id)`.
/// Returns `None` for an empty (`0`) background pixel.
#[must_use]
pub fn unpack_vis(packed: u64) -> Option<(f32, u32, u32)> {
    if packed == 0 {
        return None;
    }
    let depth_bits = u32::try_from(packed >> 32).unwrap_or(0);
    let vis_id = u32::try_from(packed & 0xFFFF_FFFF).unwrap_or(0);
    let depth = f32::from_bits(depth_bits);
    Some((depth, vis_id >> 8, vis_id & 0xFF))
}

/// 64-bit reversed-Z Visibility Buffer storing `(depth_bits << 32) | vis_id`.
#[derive(Clone, Debug)]
pub struct VisBuffer {
    width: u32,
    height: u32,
    pixels: Vec<u64>,
    overdraw: Vec<u32>,
}

impl VisBuffer {
    /// Allocate a cleared Visibility Buffer (`0` = background at reversed-Z infinity).
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        let len = usize::try_from(width)
            .unwrap_or(0)
            .saturating_mul(usize::try_from(height).unwrap_or(0));
        Self {
            width,
            height,
            pixels: vec![0; len],
            overdraw: vec![0; len],
        }
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Clear all visibility and overdraw entries to zero.
    pub fn clear(&mut self) {
        self.pixels.fill(0);
        self.overdraw.fill(0);
    }

    /// Reversed-Z atomic-max-equivalent depth test and write.
    ///
    /// Positive `f32` values preserve ordering as `u32` bit patterns, so `u64` max
    /// resolves the closest fragment (largest reversed-Z depth) in one comparison.
    pub fn write_atomic_max(
        &mut self,
        x: u32,
        y: u32,
        depth: f32,
        cluster_slot: u32,
        tri_id: u32,
    ) -> bool {
        if x >= self.width || y >= self.height || !depth.is_finite() || depth <= 0.0 || depth > 1.0
        {
            return false;
        }
        let idx = self.pixel_index(x, y);
        if let Some(ov) = self.overdraw.get_mut(idx) {
            *ov = ov.saturating_add(1);
        }
        let candidate = pack_vis(depth, cluster_slot, tri_id);
        if let Some(slot) = self.pixels.get_mut(idx) {
            if candidate > *slot {
                *slot = candidate;
                return true;
            }
        }
        false
    }

    #[must_use]
    pub fn get(&self, x: u32, y: u32) -> u64 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.pixels.get(self.pixel_index(x, y)).copied().unwrap_or(0)
    }

    #[must_use]
    pub fn decode(&self, x: u32, y: u32) -> Option<(f32, u32, u32)> {
        unpack_vis(self.get(x, y))
    }

    #[must_use]
    pub fn overdraw_at(&self, x: u32, y: u32) -> u32 {
        if x >= self.width || y >= self.height {
            return 0;
        }
        self.overdraw
            .get(self.pixel_index(x, y))
            .copied()
            .unwrap_or(0)
    }

    #[must_use]
    pub fn visible_pixel_count(&self) -> usize {
        self.pixels.iter().filter(|&&v| v != 0).count()
    }

    fn pixel_index(&self, x: u32, y: u32) -> usize {
        let w = usize::try_from(self.width).unwrap_or(0);
        let ux = usize::try_from(x).unwrap_or(0);
        let uy = usize::try_from(y).unwrap_or(0);
        uy.saturating_mul(w).saturating_add(ux)
    }
}

/// Camera and LOD parameters for [`render_vis_cpu_reference`].
#[derive(Clone, Copy, Debug)]
pub struct VisCamera {
    pub view_proj: [f32; 16],
    pub cam_pos: [f32; 3],
    pub width: u32,
    pub height: u32,
    pub tan_half_fov_y: f32,
    pub near: f32,
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
    pub instance_scale: f32,
    pub scope_ppd: f32,
}

/// Culling, residency, and mutation-testing controls for [`render_vis_cpu_reference`].
#[derive(Clone, Copy, Debug)]
pub struct VisCullOptions<'a> {
    pub asset_id: u32,
    pub resident_pages: Option<&'a HashSet<u32>>,
    pub hiz: Option<&'a HiZPyramid>,
    pub enable_backface_cone_cull: bool,
    pub reverse_error_mutation: bool,
}

impl Default for VisCullOptions<'_> {
    fn default() -> Self {
        Self {
            asset_id: 0,
            resident_pages: None,
            hiz: None,
            enable_backface_cone_cull: true,
            reverse_error_mutation: false,
        }
    }
}

/// Reconstructed attributes and analytic screen-space derivatives for one 1x1 shaded pixel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadedPixel {
    pub x: u32,
    pub y: u32,
    pub material_id: u32,
    pub cluster_id: u32,
    pub tri_id: u32,
    pub bary: [f32; 3],
    pub world_pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub ddx_uv: [f32; 2],
    pub ddy_uv: [f32; 2],
    pub color: [f32; 3],
}

/// Complete output of [`render_vis_cpu_reference`].
#[derive(Clone, Debug)]
pub struct VisRenderOutput {
    pub vis_buffer: VisBuffer,
    pub queues: RasterQueueSplit,
    pub page_requests: Vec<GpuPageRequest>,
    pub material_bins: BTreeMap<u32, Vec<(u32, u32)>>,
    pub shaded_pixels: Vec<ShadedPixel>,
    pub helper_lane_invocations: usize,
}

/// Evaluate projected screen-space error `e * s * H / (2 * d * tan(fov/2))`.
#[must_use]
pub fn projected_error_px(sphere: BoundingSphere, error_m: f32, cam: &VisCamera) -> f32 {
    if error_m <= 0.0 {
        return 0.0;
    }
    if !error_m.is_finite() {
        return f32::INFINITY;
    }
    let scale = cam.instance_scale.abs().max(1.0e-4);
    let cx = sphere.center[0] * scale - cam.cam_pos[0];
    let cy = sphere.center[1] * scale - cam.cam_pos[1];
    let cz = sphere.center[2] * scale - cam.cam_pos[2];
    let dist_center = (cx * cx + cy * cy + cz * cz).sqrt();
    let d = (dist_center - sphere.radius * scale).max(cam.near.max(1.0e-4));
    let denom = 2.0 * d * cam.tan_half_fov_y.max(1.0e-5);
    let height = u32_to_f32(cam.height);
    (error_m * scale * height * cam.scope_ppd.max(1.0e-4)) / denom
}

/// Meshopt-convention cluster backface cone cull test.
#[must_use]
pub fn is_cone_backfacing(cone: BackfaceCone, cam_pos: [f32; 3], scale: f32) -> bool {
    if !cone.cutoff.is_finite() || cone.cutoff >= 0.9999 {
        return false;
    }
    let vx = cone.apex[0] * scale - cam_pos[0];
    let vy = cone.apex[1] * scale - cam_pos[1];
    let vz = cone.apex[2] * scale - cam_pos[2];
    let len = (vx * vx + vy * vy + vz * vz).sqrt();
    if len <= 1.0e-5 {
        return false;
    }
    let dot = (vx * cone.axis[0] + vy * cone.axis[1] + vz * cone.axis[2]) / len;
    dot >= cone.cutoff
}

/// Perspective-correct barycentric coordinates for an NDC point on a clip-space triangle.
#[must_use]
pub fn perspective_barycentrics(
    c0: [f32; 4],
    c1: [f32; 4],
    c2: [f32; 4],
    ndc: [f32; 2],
) -> Option<[f32; 3]> {
    if c0[3] <= 1.0e-6 || c1[3] <= 1.0e-6 || c2[3] <= 1.0e-6 {
        return None;
    }
    let inv_w0 = 1.0 / c0[3];
    let inv_w1 = 1.0 / c1[3];
    let inv_w2 = 1.0 / c2[3];
    let p0 = [c0[0] * inv_w0, c0[1] * inv_w0];
    let p1 = [c1[0] * inv_w1, c1[1] * inv_w1];
    let p2 = [c2[0] * inv_w2, c2[1] * inv_w2];

    let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]);
    if area.abs() <= 1.0e-12 {
        return None;
    }
    let inv_area = 1.0 / area;
    let s0 = ((p1[0] - ndc[0]) * (p2[1] - ndc[1]) - (p2[0] - ndc[0]) * (p1[1] - ndc[1])) * inv_area;
    let s1 = ((p2[0] - ndc[0]) * (p0[1] - ndc[1]) - (p0[0] - ndc[0]) * (p2[1] - ndc[1])) * inv_area;
    let s2 = 1.0 - s0 - s1;

    let q0 = s0 * inv_w0;
    let q1 = s1 * inv_w1;
    let q2 = s2 * inv_w2;
    let q_sum = q0 + q1 + q2;
    if q_sum.abs() <= 1.0e-12 {
        return None;
    }
    Some([q0 / q_sum, q1 / q_sum, q2 / q_sum])
}

/// CPU reference implementation of Phase 3: DAG traversal with residency fallback &
/// deduplicated page feedback, frustum/Hi-Z/backface-cone culling, HW/SW queue split,
/// reversed-Z Visibility Buffer rasterization, and 1x1 compute material shade binning.
#[must_use]
pub fn render_vis_cpu_reference(
    dag: &ClusterDag,
    cam: &VisCamera,
    opts: &VisCullOptions<'_>,
) -> VisRenderOutput {
    let mut vis_buffer = VisBuffer::new(cam.width, cam.height);
    let mut queues = RasterQueueSplit::default();
    let mut page_requests = Vec::new();

    let (cut_clusters, requests) = select_resident_cut(dag, cam, opts);
    page_requests.extend(requests);

    let scale = cam.instance_scale.abs().max(1.0e-4);
    let mut visible_clusters = Vec::new();
    for cluster_idx in cut_clusters {
        let Some(cluster) = dag.clusters.get(cluster_idx) else {
            continue;
        };
        let center = [
            cluster.bounds.center[0] * scale,
            cluster.bounds.center[1] * scale,
            cluster.bounds.center[2] * scale,
        ];
        let radius = cluster.bounds.radius * scale;
        if !sphere_in_frustum(&cam.view_proj, center, radius) {
            continue;
        }
        if opts.enable_backface_cone_cull && is_cone_backfacing(cluster.cone, cam.cam_pos, scale) {
            continue;
        }
        let dx = center[0] - cam.cam_pos[0];
        let dy = center[1] - cam.cam_pos[1];
        let dz = center[2] - cam.cam_pos[2];
        let dist_center = (dx * dx + dy * dy + dz * dz).sqrt();
        if let Some(hiz) = opts.hiz {
            if hiz_sphere_occluded(hiz, &cam.view_proj, center, radius, dist_center, cam.near) {
                continue;
            }
        }

        let near_clip = (dist_center - radius) <= cam.near * 1.5;
        let d = (dist_center - radius).max(cam.near.max(1.0e-4));
        let proj_r_px =
            (radius * u32_to_f32(cam.height)) / (2.0 * d * cam.tan_half_fov_y.max(1.0e-5));
        let tri_area_px = (core::f32::consts::PI * proj_r_px * proj_r_px)
            / f32::from(cluster.triangle_count.max(1));

        if !near_clip && tri_area_px <= cam.sw_raster_tri_px {
            queues.sw_clusters.push(cluster.id);
        } else {
            queues.hw_clusters.push(cluster.id);
        }
        visible_clusters.push(cluster_idx);
    }

    let mut pages = HashMap::new();
    for &cluster_idx in &visible_clusters {
        if let Some(cluster) = dag.clusters.get(cluster_idx) {
            let slot = pages.entry(cluster.page_id).or_insert_with(|| {
                dag.page(cluster.page_id)?.decoded().ok()
            });
            if let Some(page) = slot.as_deref() {
                rasterize_cluster(cluster, cluster_idx, page, cam, &mut vis_buffer);
            }
        }
    }

    // 1x1 material classification pass (0 helper-lane waste).
    let mut material_bins: BTreeMap<u32, Vec<(u32, u32)>> = BTreeMap::new();
    for y in 0..cam.height {
        for x in 0..cam.width {
            if let Some((_, cluster_slot, _)) = vis_buffer.decode(x, y) {
                let idx = usize::try_from(cluster_slot).unwrap_or(0);
                if let Some(cluster) = dag.clusters.get(idx) {
                    material_bins
                        .entry(cluster.material_index)
                        .or_default()
                        .push((x, y));
                }
            }
        }
    }

    // 1x1 compute shade pass per material bin.
    let mut shaded_pixels = Vec::with_capacity(vis_buffer.visible_pixel_count());
    for (&material_id, coords) in &material_bins {
        for &(x, y) in coords {
            if let Some(shaded) = shade_vis_pixel(dag, &pages, cam, &vis_buffer, x, y, material_id) {
                shaded_pixels.push(shaded);
            }
        }
    }

    VisRenderOutput {
        vis_buffer,
        queues,
        page_requests,
        material_bins,
        shaded_pixels,
        helper_lane_invocations: 0,
    }
}

fn build_group_parents(dag: &ClusterDag) -> HashMap<u32, Vec<usize>> {
    let mut group_parents: HashMap<u32, Vec<usize>> = HashMap::new();
    for group in &dag.groups {
        let child_mat = group
            .cluster_indices
            .first()
            .and_then(|&id| dag.clusters.get(usize::try_from(id).unwrap_or(0)))
            .map(|c| c.material_index);
        let mut parents = Vec::new();
        for (idx, c) in dag.clusters.iter().enumerate() {
            let same_mat = child_mat.is_none_or(|m| c.material_index == m);
            if same_mat
                && c.mip_level == group.mip_level.saturating_add(1)
                && c.self_error.to_bits() == group.parent_error.to_bits()
            {
                parents.push(idx);
            }
        }
        group_parents.insert(group.id, parents);
    }
    group_parents
}

fn select_resident_cut(
    dag: &ClusterDag,
    cam: &VisCamera,
    opts: &VisCullOptions<'_>,
) -> (Vec<usize>, Vec<GpuPageRequest>) {
    let mut requested_pages: HashSet<u32> = HashSet::new();
    let mut requests: Vec<GpuPageRequest> = Vec::new();

    let is_resident = |page_id: u32| -> bool {
        if page_id == dag.root_page.page_id {
            return true;
        }
        opts.resident_pages
            .is_none_or(|resident| resident.contains(&page_id))
    };

    let group_parents = build_group_parents(dag);

    let mut chosen: HashSet<usize> = HashSet::new();
    let mut replaced_groups: HashSet<u32> = HashSet::new();

    for (idx, cluster) in dag.clusters.iter().enumerate() {
        let self_px = projected_error_px(cluster.self_group_bounds, cluster.self_error, cam);
        let parent_px = projected_error_px(cluster.parent_bounds, cluster.parent_error, cam);
        let in_cut = if opts.reverse_error_mutation {
            self_px > cam.lod_error_px && cam.lod_error_px >= parent_px
        } else {
            self_px <= cam.lod_error_px && cam.lod_error_px < parent_px
        };
        if !in_cut {
            continue;
        }

        if is_resident(cluster.page_id) {
            chosen.insert(idx);
        } else {
            if requested_pages.insert(cluster.page_id) {
                requests.push(GpuPageRequest {
                    asset_id: opts.asset_id,
                    page_id: cluster.page_id,
                    priority: parent_px.min(1.0e6),
                    flags: 0,
                });
            }
            // Walk up to the nearest resident ancestor clusters so there are 0 holes.
            let mut work_groups = vec![cluster.group_id];
            let mut seen_groups: HashSet<u32> = HashSet::new();
            let mut fell_back_to_root = false;
            while let Some(cur_group) = work_groups.pop() {
                if cur_group == INVALID_GPU_ID || !seen_groups.insert(cur_group) {
                    continue;
                }
                replaced_groups.insert(cur_group);
                let Some(parents) = group_parents.get(&cur_group) else {
                    fell_back_to_root = true;
                    continue;
                };
                if parents.is_empty() {
                    fell_back_to_root = true;
                    continue;
                }
                for &pi in parents {
                    let Some(p) = dag.clusters.get(pi) else {
                        continue;
                    };
                    if is_resident(p.page_id) {
                        chosen.insert(pi);
                    } else {
                        if requested_pages.insert(p.page_id) {
                            requests.push(GpuPageRequest {
                                asset_id: opts.asset_id,
                                page_id: p.page_id,
                                priority: self_px.min(1.0e6),
                                flags: 0,
                            });
                        }
                        if p.group_id == INVALID_GPU_ID {
                            fell_back_to_root = true;
                        } else {
                            work_groups.push(p.group_id);
                        }
                    }
                }
            }
            if fell_back_to_root {
                for (ri, rc) in dag.clusters.iter().enumerate() {
                    if !rc.parent_error.is_finite() && is_resident(rc.page_id) {
                        chosen.insert(ri);
                    }
                }
            }
        }
    }

    // Remove any child clusters whose group was replaced by a resident ancestor fallback.
    if !replaced_groups.is_empty() {
        chosen.retain(|&idx| {
            dag.clusters
                .get(idx)
                .is_none_or(|c| !replaced_groups.contains(&c.group_id))
        });
    }

    let mut out: Vec<usize> = chosen.into_iter().collect();
    out.sort_unstable();
    (out, requests)
}

fn rasterize_cluster(
    cluster: &ClusterHeader,
    cluster_slot_idx: usize,
    page: &ClusterPage,
    cam: &VisCamera,
    vis_buffer: &mut VisBuffer,
) {
    let cluster_slot = u32::try_from(cluster_slot_idx).unwrap_or(0);
    let scale = cam.instance_scale.abs().max(1.0e-4);
    let vert_base = usize::try_from(cluster.vertex_offset).unwrap_or(0);
    let tri_base = usize::try_from(cluster.triangle_offset).unwrap_or(0);
    let tri_count = usize::from(cluster.triangle_count);
    let w_f = u32_to_f32(cam.width);
    let h_f = u32_to_f32(cam.height);
    let bound_x = i32::try_from(cam.width.saturating_sub(1)).unwrap_or(0);
    let bound_y = i32::try_from(cam.height.saturating_sub(1)).unwrap_or(0);

    for tri in 0..tri_count {
        let i_base = (tri_base + tri) * 3;
        let (Some(&i0), Some(&i1), Some(&i2)) = (
            page.indices.get(i_base),
            page.indices.get(i_base + 1),
            page.indices.get(i_base + 2),
        ) else {
            continue;
        };
        let (Some(&q0), Some(&q1), Some(&q2)) = (
            page.positions_q.get(vert_base + usize::try_from(i0).unwrap_or(0)),
            page.positions_q.get(vert_base + usize::try_from(i1).unwrap_or(0)),
            page.positions_q.get(vert_base + usize::try_from(i2).unwrap_or(0)),
        ) else {
            continue;
        };
        let p0 = scale_vec3(page.dequantize(q0), scale);
        let p1 = scale_vec3(page.dequantize(q1), scale);
        let p2 = scale_vec3(page.dequantize(q2), scale);

        let c0 = mul_mat4_point(&cam.view_proj, p0);
        let c1 = mul_mat4_point(&cam.view_proj, p1);
        let c2 = mul_mat4_point(&cam.view_proj, p2);
        if c0[3] <= 1.0e-6 || c1[3] <= 1.0e-6 || c2[3] <= 1.0e-6 {
            continue;
        }
        let s0 = ndc_to_screen([c0[0] / c0[3], c0[1] / c0[3]], w_f, h_f);
        let s1 = ndc_to_screen([c1[0] / c1[3], c1[1] / c1[3]], w_f, h_f);
        let s2 = ndc_to_screen([c2[0] / c2[3], c2[1] / c2[3]], w_f, h_f);
        let area = (s1[0] - s0[0]) * (s2[1] - s0[1]) - (s2[0] - s0[0]) * (s1[1] - s0[1]);
        if area.abs() <= 1.0e-8 {
            continue;
        }
        let inv_area = 1.0 / area;

        let x_lo = floor_i32(f64::from(s0[0].min(s1[0]).min(s2[0]))).clamp(0, bound_x);
        let x_hi = floor_i32(f64::from(s0[0].max(s1[0]).max(s2[0]))).clamp(0, bound_x);
        let y_lo = floor_i32(f64::from(s0[1].min(s1[1]).min(s2[1]))).clamp(0, bound_y);
        let y_hi = floor_i32(f64::from(s0[1].max(s1[1]).max(s2[1]))).clamp(0, bound_y);
        let tri_id = u32::try_from(tri).unwrap_or(0);

        let z0 = c0[2] / c0[3];
        let z1 = c1[2] / c1[3];
        let z2 = c2[2] / c2[3];

        for py in y_lo..=y_hi {
            let fy = i32_to_f32(py) + 0.5;
            for px in x_lo..=x_hi {
                let fx = i32_to_f32(px) + 0.5;
                let w0 = ((s1[0] - fx) * (s2[1] - fy) - (s2[0] - fx) * (s1[1] - fy)) * inv_area;
                let w1 = ((s2[0] - fx) * (s0[1] - fy) - (s0[0] - fx) * (s2[1] - fy)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 >= -1.0e-5 && w1 >= -1.0e-5 && w2 >= -1.0e-5 {
                    let depth = w0 * z0 + w1 * z1 + w2 * z2;
                    let ux = u32::try_from(px).unwrap_or(0);
                    let uy = u32::try_from(py).unwrap_or(0);
                    let _ = vis_buffer.write_atomic_max(ux, uy, depth, cluster_slot, tri_id);
                }
            }
        }
    }
}

fn shade_vis_pixel(
    dag: &ClusterDag,
    pages: &HashMap<u32, Option<std::borrow::Cow<'_, ClusterPage>>>,
    cam: &VisCamera,
    vis_buffer: &VisBuffer,
    x: u32,
    y: u32,
    material_id: u32,
) -> Option<ShadedPixel> {
    let (_, cluster_slot, tri_id) = vis_buffer.decode(x, y)?;
    let cluster = dag.clusters.get(usize::try_from(cluster_slot).unwrap_or(0))?;
    let page = pages.get(&cluster.page_id)?.as_deref()?;
    let scale = cam.instance_scale.abs().max(1.0e-4);

    let vert_base = usize::try_from(cluster.vertex_offset).unwrap_or(0);
    let i_base = (usize::try_from(cluster.triangle_offset).unwrap_or(0)
        + usize::try_from(tri_id).unwrap_or(0))
        * 3;
    let i0 = vert_base + usize::try_from(*page.indices.get(i_base)?).unwrap_or(0);
    let i1 = vert_base + usize::try_from(*page.indices.get(i_base + 1)?).unwrap_or(0);
    let i2 = vert_base + usize::try_from(*page.indices.get(i_base + 2)?).unwrap_or(0);

    let p0 = scale_vec3(page.dequantize(*page.positions_q.get(i0)?), scale);
    let p1 = scale_vec3(page.dequantize(*page.positions_q.get(i1)?), scale);
    let p2 = scale_vec3(page.dequantize(*page.positions_q.get(i2)?), scale);
    let n0 = *page.normals.get(i0)?;
    let n1 = *page.normals.get(i1)?;
    let n2 = *page.normals.get(i2)?;
    let uv0 = *page.uvs.get(i0)?;
    let uv1 = *page.uvs.get(i1)?;
    let uv2 = *page.uvs.get(i2)?;

    let c0 = mul_mat4_point(&cam.view_proj, p0);
    let c1 = mul_mat4_point(&cam.view_proj, p1);
    let c2 = mul_mat4_point(&cam.view_proj, p2);
    let w_f = u32_to_f32(cam.width);
    let h_f = u32_to_f32(cam.height);
    let fx = u32_to_f32(x) + 0.5;
    let fy = u32_to_f32(y) + 0.5;

    let bary = perspective_barycentrics(c0, c1, c2, screen_to_ndc([fx, fy], w_f, h_f))?;
    let bary_right =
        perspective_barycentrics(c0, c1, c2, screen_to_ndc([fx + 1.0, fy], w_f, h_f))
            .unwrap_or(bary);
    let bary_down =
        perspective_barycentrics(c0, c1, c2, screen_to_ndc([fx, fy + 1.0], w_f, h_f))
            .unwrap_or(bary);

    let world_pos = interp3(p0, p1, p2, bary);
    let normal = normalize3(interp3(n0, n1, n2, bary));
    let uv = interp2(uv0, uv1, uv2, bary);
    let uv_right = interp2(uv0, uv1, uv2, bary_right);
    let uv_down = interp2(uv0, uv1, uv2, bary_down);
    let duv_x = [uv_right[0] - uv[0], uv_right[1] - uv[1]];
    let duv_y = [uv_down[0] - uv[0], uv_down[1] - uv[1]];

    let light_dir = normalize3([0.4, 0.8, 0.5]);
    let ndotl = (normal[0] * light_dir[0] + normal[1] * light_dir[1] + normal[2] * light_dir[2])
        .max(0.0);
    let lit = 0.2 + 0.8 * ndotl;
    let color = [lit, lit, lit];

    Some(ShadedPixel {
        x,
        y,
        material_id,
        cluster_id: cluster.id,
        tri_id,
        bary,
        world_pos,
        normal,
        uv,
        ddx_uv: duv_x,
        ddy_uv: duv_y,
        color,
    })
}

/// Metrics for one cluster size configuration (`64v/64t`, `64v/128t`, or `128v/128t`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterSizeMetrics {
    pub max_vertices: u32,
    pub max_triangles: u32,
    pub total_clusters: usize,
    pub leaf_clusters: usize,
    pub total_vertices: usize,
    pub total_triangles: usize,
    pub vertex_reuse_ratio: f32,
    pub bytes_per_triangle: f32,
    pub compact_bytes_per_triangle: f32,
}

impl ClusterSizeMetrics {
    /// Measure cluster count, vertex reuse ratio (`indices / vertices`), and bytes/triangle.
    #[must_use]
    pub fn from_dag(dag: &ClusterDag) -> Self {
        let mut total_vertices = 0usize;
        let mut total_indices = 0usize;
        let mut total_bytes = 0usize;
        let mut total_compact_bytes = 0usize;
        for page in std::iter::once(&dag.root_page).chain(&dag.stream_pages) {
            let Ok(page) = page.decoded() else { continue };
            total_vertices = total_vertices.saturating_add(page.positions_q.len());
            total_indices = total_indices.saturating_add(page.indices.len());
            total_bytes = total_bytes.saturating_add(page_geometry_bytes(&page));
            total_compact_bytes = total_compact_bytes.saturating_add(page.encoded_byte_size());
        }
        let total_triangles = total_indices / 3;
        let vertex_reuse_ratio = if total_vertices > 0 {
            usize_to_f32(total_indices) / usize_to_f32(total_vertices)
        } else {
            0.0
        };
        let bytes_per_triangle = if total_triangles > 0 {
            usize_to_f32(total_bytes) / usize_to_f32(total_triangles)
        } else {
            0.0
        };
        let compact_bytes_per_triangle = if total_triangles > 0 {
            usize_to_f32(total_compact_bytes) / usize_to_f32(total_triangles)
        } else {
            0.0
        };
        Self {
            max_vertices: dag.limits.max_vertices,
            max_triangles: dag.limits.max_triangles,
            total_clusters: dag.clusters.len(),
            leaf_clusters: dag.clusters.iter().filter(|c| c.is_leaf).count(),
            total_vertices,
            total_triangles,
            vertex_reuse_ratio,
            bytes_per_triangle,
            compact_bytes_per_triangle,
        }
    }
}

/// Side-by-side comparison of `LIMITS_64_64`, `LIMITS_64_128`, and `LIMITS_128_128`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterSizeBenchmark {
    pub limits_64_64: ClusterSizeMetrics,
    pub limits_64_128: ClusterSizeMetrics,
    pub limits_128_128: ClusterSizeMetrics,
}

impl ClusterSizeBenchmark {
    #[must_use]
    pub fn compare(
        dag_64_64: &ClusterDag,
        dag_64_128: &ClusterDag,
        dag_128_128: &ClusterDag,
    ) -> Self {
        Self {
            limits_64_64: ClusterSizeMetrics::from_dag(dag_64_64),
            limits_64_128: ClusterSizeMetrics::from_dag(dag_64_128),
            limits_128_128: ClusterSizeMetrics::from_dag(dag_128_128),
        }
    }
}

fn page_geometry_bytes(page: &ClusterPage) -> usize {
    page.positions_q.len().saturating_mul(12)
        + page.normals.len().saturating_mul(12)
        + page.uvs.len().saturating_mul(8)
        + page.indices.len().saturating_mul(4)
}

fn hiz_sphere_occluded(
    hiz: &HiZPyramid,
    vp: &[f32; 16],
    center: [f32; 3],
    radius: f32,
    dist: f32,
    near: f32,
) -> bool {
    if dist - radius <= near {
        return false;
    }
    let mut min_x = 1.0_f32;
    let mut min_y = 1.0_f32;
    let mut max_x = -1.0_f32;
    let mut max_y = -1.0_f32;
    for sx in [-1.0_f32, 1.0] {
        for sy in [-1.0_f32, 1.0] {
            for sz in [-1.0_f32, 1.0] {
                let corner = [
                    center[0] + sx * radius,
                    center[1] + sy * radius,
                    center[2] + sz * radius,
                ];
                let clip = mul_mat4_point(vp, corner);
                if clip[3] <= 1.0e-4 {
                    return false;
                }
                let nx = (clip[0] / clip[3]).clamp(-1.0, 1.0);
                let ny = (clip[1] / clip[3]).clamp(-1.0, 1.0);
                min_x = min_x.min(nx);
                min_y = min_y.min(ny);
                max_x = max_x.max(nx);
                max_y = max_y.max(ny);
            }
        }
    }
    let hiz_min = hiz.sample_min([min_x, min_y], [max_x, max_y]);
    let z_near = depth_at_distance(near, dist - radius);
    z_near < hiz_min
}

fn mul_mat4_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 4] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
        m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15],
    ]
}

fn ndc_to_screen(ndc: [f32; 2], width: f32, height: f32) -> [f32; 2] {
    [(ndc[0] * 0.5 + 0.5) * width, (ndc[1] * 0.5 + 0.5) * height]
}

fn screen_to_ndc(px: [f32; 2], width: f32, height: f32) -> [f32; 2] {
    [(px[0] / width) * 2.0 - 1.0, (px[1] / height) * 2.0 - 1.0]
}

fn scale_vec3(v: [f32; 3], s: f32) -> [f32; 3] {
    [v[0] * s, v[1] * s, v[2] * s]
}

fn interp3(a: [f32; 3], b: [f32; 3], c: [f32; 3], w: [f32; 3]) -> [f32; 3] {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2],
        a[2] * w[0] + b[2] * w[1] + c[2] * w[2],
    ]
}

fn interp2(a: [f32; 2], b: [f32; 2], c: [f32; 2], w: [f32; 3]) -> [f32; 2] {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2],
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

fn usize_to_f32(v: usize) -> f32 {
    u32_to_f32(u32::try_from(v).unwrap_or(u32::MAX))
}

fn oct_wrap(v: [f32; 2]) -> [f32; 2] {
    let sx = if v[0] >= 0.0 { 1.0 } else { -1.0 };
    let sy = if v[1] >= 0.0 { 1.0 } else { -1.0 };
    [(1.0 - v[1].abs()) * sx, (1.0 - v[0].abs()) * sy]
}

fn oct_encode(n: [f32; 3]) -> [f32; 2] {
    let n = normalize3(n);
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();
    let inv = if l1 > 1.0e-8 { 1.0 / l1 } else { 1.0 };
    let nx = n[0] * inv;
    let ny = n[1] * inv;
    let nz = n[2] * inv;
    if nz >= 0.0 {
        [nx, ny]
    } else {
        oct_wrap([nx, ny])
    }
}

fn oct_decode(e: [f32; 2]) -> [f32; 3] {
    let nz = 1.0 - e[0].abs() - e[1].abs();
    let xy = if nz < 0.0 { oct_wrap(e) } else { e };
    normalize3([xy[0], xy[1], nz])
}

fn pack_snorm_i16(v: f32) -> u16 {
    let clamped = (v.clamp(-1.0, 1.0) * 32_767.0).round();
    let q = floor_i32(f64::from(clamped)).clamp(-32_767, 32_767);
    let signed = i16::try_from(q).unwrap_or(0);
    u16::from_ne_bytes(signed.to_ne_bytes())
}

fn pack_snorm2x16(v: [f32; 2]) -> u32 {
    u32::from(pack_snorm_i16(v[0])) | (u32::from(pack_snorm_i16(v[1])) << 16)
}

fn unpack_snorm_i16(bits: u16) -> f32 {
    let signed = i16::from_ne_bytes(bits.to_ne_bytes());
    (f32::from(signed) / 32_767.0).clamp(-1.0, 1.0)
}

fn unpack_snorm2x16(w: u32) -> [f32; 2] {
    let lo = u16::try_from(w & 0xFFFF).unwrap_or(0);
    let hi = u16::try_from(w >> 16).unwrap_or(0);
    [unpack_snorm_i16(lo), unpack_snorm_i16(hi)]
}

fn pack_unorm_u8(v: f32) -> u32 {
    let scaled = (v.clamp(0.0, 1.0) * 255.0).round();
    let q = floor_i32(f64::from(scaled)).clamp(0, 255);
    u32::try_from(q).unwrap_or(0)
}

fn pack_unorm4x8(v: [f32; 4]) -> u32 {
    pack_unorm_u8(v[0])
        | (pack_unorm_u8(v[1]) << 8)
        | (pack_unorm_u8(v[2]) << 16)
        | (pack_unorm_u8(v[3]) << 24)
}

fn unpack_unorm4x8(w: u32) -> [f32; 4] {
    let b0 = u8::try_from(w & 0xFF).unwrap_or(0);
    let b1 = u8::try_from((w >> 8) & 0xFF).unwrap_or(0);
    let b2 = u8::try_from((w >> 16) & 0xFF).unwrap_or(0);
    let b3 = u8::try_from((w >> 24) & 0xFF).unwrap_or(0);
    [
        f32::from(b0) / 255.0,
        f32::from(b1) / 255.0,
        f32::from(b2) / 255.0,
        f32::from(b3) / 255.0,
    ]
}

fn pack_surface_normal(n: [f32; 3]) -> u32 {
    const RANGE: f32 = 63.0;
    const ZERO: f32 = 64.0;
    let e = oct_encode(n);
    let ox = u32::try_from(floor_i32(f64::from((e[0] * RANGE).round() + ZERO)).clamp(1, 127))
        .unwrap_or(64);
    let oy = u32::try_from(floor_i32(f64::from((e[1] * RANGE).round() + ZERO)).clamp(1, 127))
        .unwrap_or(64);
    let pair = ox | (oy << 7);
    ((pair & 255) << 16) | ((pair >> 8) << 26)
}

fn unpack_surface_normal(material: u32, fallback: [f32; 3]) -> [f32; 3] {
    const RANGE: f32 = 63.0;
    const ZERO: f32 = 64.0;
    let pair = ((material >> 16) & 255) | ((material >> 26) << 8);
    if pair.trailing_zeros() >= 7 {
        return fallback;
    }
    let ox = u32_to_f32(pair & 127);
    let oy = u32_to_f32(pair >> 7);
    oct_decode([(ox - ZERO) / RANGE, (oy - ZERO) / RANGE])
}

fn pack_rgb9e5(rgb: [f32; 3]) -> u32 {
    const MAX: f32 = 65_408.0;
    let c = [
        rgb[0].clamp(0.0, MAX),
        rgb[1].clamp(0.0, MAX),
        rgb[2].clamp(0.0, MAX),
    ];
    let m = c[0].max(c[1]).max(c[2]);
    let mut e = floor_i32(f64::from(m.max(1.0e-30).log2())).max(-16) + 1;
    let mut scale = i32_to_f32(9 - e).exp2();
    if (m * scale + 0.5).floor() >= 512.0 {
        e += 1;
        scale *= 0.5;
    }
    let qr = u32::try_from(floor_i32(f64::from((c[0] * scale + 0.5).floor().min(511.0))).clamp(0, 511))
        .unwrap_or(0);
    let qg = u32::try_from(floor_i32(f64::from((c[1] * scale + 0.5).floor().min(511.0))).clamp(0, 511))
        .unwrap_or(0);
    let qb = u32::try_from(floor_i32(f64::from((c[2] * scale + 0.5).floor().min(511.0))).clamp(0, 511))
        .unwrap_or(0);
    let exp_bits = u32::try_from((e + 15).clamp(0, 31)).unwrap_or(0);
    qr | (qg << 9) | (qb << 18) | (exp_bits << 27)
}

fn unpack_rgb9e5(w: u32) -> [f32; 3] {
    let exp_raw = i32::try_from(w >> 27).unwrap_or(0);
    let scale = i32_to_f32(exp_raw - 15 - 9).exp2();
    [
        u32_to_f32(w & 511) * scale,
        u32_to_f32((w >> 9) & 511) * scale,
        u32_to_f32((w >> 18) & 511) * scale,
    ]
}
