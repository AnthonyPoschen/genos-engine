//! Runtime-decodable Nanite Cluster DAG, streaming page, assembly, and wind-bone types.
//!
//! Cooked offline by `genos-cook` into `.gcook` v3. This module only decodes,
//! validates page hashes, dequantizes positions, and provides the CPU reference
//! DAG cut selector ([`ClusterDag::select_cut`]). It never simplifies or links
//! `meshopt`.

use crate::cooked::{CookedError, R};
use crate::Sha256;

/// Per-cluster vertex and triangle caps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClusterLimits {
    pub max_vertices: u32,
    pub max_triangles: u32,
}

/// 64 vertices / 64 triangles per cluster (default until Phase 3 GPU benchmark).
pub const LIMITS_64_64: ClusterLimits = ClusterLimits {
    max_vertices: 64,
    max_triangles: 64,
};

/// 64 vertices / 128 triangles per cluster.
pub const LIMITS_64_128: ClusterLimits = ClusterLimits {
    max_vertices: 64,
    max_triangles: 128,
};

/// 128 vertices / 128 triangles per cluster.
pub const LIMITS_128_128: ClusterLimits = ClusterLimits {
    max_vertices: 128,
    max_triangles: 128,
};

impl ClusterLimits {
    pub const LIMITS_64_64: Self = LIMITS_64_64;
    pub const LIMITS_64_128: Self = LIMITS_64_128;
    pub const LIMITS_128_128: Self = LIMITS_128_128;
}

impl Default for ClusterLimits {
    fn default() -> Self {
        LIMITS_64_64
    }
}

/// Object-space bounding sphere for frustum, occlusion, and error projection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoundingSphere {
    pub center: [f32; 3],
    pub radius: f32,
}

/// Normal cone for cluster backface culling.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BackfaceCone {
    pub apex: [f32; 3],
    pub axis: [f32; 3],
    pub cutoff: f32,
}

/// Metadata for one micro-mesh cluster in the DAG.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterHeader {
    pub id: u32,
    pub group_id: u32,
    pub mip_level: u16,
    pub page_id: u32,
    pub material_index: u32,
    /// Starting vertex index inside the owning [`ClusterPage`].
    pub vertex_offset: u32,
    pub vertex_count: u16,
    /// Starting triangle index inside the owning [`ClusterPage`] (`indices[triangle_offset * 3..]`).
    pub triangle_offset: u32,
    pub triangle_count: u16,
    pub bounds: BoundingSphere,
    pub cone: BackfaceCone,
    pub self_error: f32,
    pub parent_error: f32,
    pub parent_bounds: BoundingSphere,
    pub is_leaf: bool,
}

/// A group of spatially adjacent clusters simplified together into parent clusters.
#[derive(Clone, Debug, PartialEq)]
pub struct ClusterGroup {
    pub id: u32,
    pub mip_level: u16,
    pub parent_error: f32,
    pub bounds: BoundingSphere,
    pub cluster_indices: Vec<u32>,
    pub child_group_ids: Vec<u32>,
    pub page_id: u32,
}

/// One packed cluster page (either the always-resident root page or a streamable page).
#[derive(Clone, Debug, PartialEq)]
pub struct ClusterPage {
    pub page_id: u32,
    pub is_root: bool,
    pub sha256: [u8; 32],
    pub quant_origin: [f32; 3],
    pub quant_step: f32,
    /// Positions quantized on the mesh-wide uniform grid so shared borders match bit-for-bit.
    pub positions_q: Vec<[i32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Cluster-local vertex indices (3 per triangle), relative to `ClusterHeader::vertex_offset`.
    pub indices: Vec<u32>,
}

impl ClusterPage {
    /// Dequantize a grid coordinate back into object-space metres.
    #[must_use]
    pub fn dequantize(&self, q: [i32; 3]) -> [f32; 3] {
        [
            self.quant_origin[0] + i32_to_f32(q[0]) * self.quant_step,
            self.quant_origin[1] + i32_to_f32(q[1]) * self.quant_step,
            self.quant_origin[2] + i32_to_f32(q[2]) * self.quant_step,
        ]
    }

    /// Deterministic SHA-256 over the page's identity, quantization grid, and vertex/index streams.
    #[must_use]
    pub fn content_hash(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(&self.page_id.to_le_bytes());
        h.update(&[u8::from(self.is_root)]);
        for v in self.quant_origin {
            h.update(&v.to_bits().to_le_bytes());
        }
        h.update(&self.quant_step.to_bits().to_le_bytes());
        h.update(&(u64::try_from(self.positions_q.len()).unwrap_or(u64::MAX)).to_le_bytes());
        for p in &self.positions_q {
            for c in p {
                h.update(&c.to_le_bytes());
            }
        }
        h.update(&(u64::try_from(self.normals.len()).unwrap_or(u64::MAX)).to_le_bytes());
        for n in &self.normals {
            for c in n {
                h.update(&c.to_bits().to_le_bytes());
            }
        }
        h.update(&(u64::try_from(self.uvs.len()).unwrap_or(u64::MAX)).to_le_bytes());
        for uv in &self.uvs {
            for c in uv {
                h.update(&c.to_bits().to_le_bytes());
            }
        }
        h.update(&(u64::try_from(self.indices.len()).unwrap_or(u64::MAX)).to_le_bytes());
        for i in &self.indices {
            h.update(&i.to_le_bytes());
        }
        h.finish()
    }
}

/// Optional instanced part reference for Nanite Assemblies (modular foliage / props).
#[derive(Clone, Debug, PartialEq)]
pub struct AssemblyPartRef {
    pub part_mesh_index: u32,
    pub transform: [f32; 16],
    pub bone_index: u32,
    pub density_tag: u8,
}

/// Optional cook-time per-bone wind metadata for skeletal Nanite foliage.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CookedWindBone {
    pub bone_index: u32,
    pub parent_bone: u32,
    pub mass: f32,
    pub center_of_mass: [f32; 3],
    pub center_of_pressure: [f32; 3],
    pub wind_area: f32,
}

/// Complete offline-cooked Cluster DAG for one mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct ClusterDag {
    pub limits: ClusterLimits,
    pub quant_step: f32,
    pub clusters: Vec<ClusterHeader>,
    pub groups: Vec<ClusterGroup>,
    pub root_page: ClusterPage,
    pub stream_pages: Vec<ClusterPage>,
    pub assemblies: Vec<AssemblyPartRef>,
    pub wind_bones: Vec<CookedWindBone>,
}

impl ClusterDag {
    /// Look up a page by `page_id` (root page or a streamable page).
    #[must_use]
    pub fn page(&self, page_id: u32) -> Option<&ClusterPage> {
        if self.root_page.page_id == page_id {
            return Some(&self.root_page);
        }
        self.stream_pages.iter().find(|p| p.page_id == page_id)
    }

    /// CPU reference DAG cut selector.
    ///
    /// Returns cluster IDs where `self_error_px <= lod_error_px < parent_error_px`.
    /// Falls back to the root clusters if no cluster satisfies the inequality
    /// (for example, a non-positive or non-finite `lod_error_px`).
    #[must_use]
    pub fn select_cut(
        &self,
        view_pos: [f32; 3],
        scale: f32,
        proj_scale: f32,
        lod_error_px: f32,
    ) -> Vec<u32> {
        if self.clusters.is_empty() {
            return Vec::new();
        }
        let mut selected = Vec::new();
        if lod_error_px.is_finite() && lod_error_px >= 0.0 {
            for cluster in &self.clusters {
                let self_px = projected_error_px(
                    cluster.bounds,
                    cluster.self_error,
                    view_pos,
                    scale,
                    proj_scale,
                );
                let parent_px = projected_error_px(
                    cluster.parent_bounds,
                    cluster.parent_error,
                    view_pos,
                    scale,
                    proj_scale,
                );
                if self_px <= lod_error_px && lod_error_px < parent_px {
                    selected.push(cluster.id);
                }
            }
        }
        if selected.is_empty() {
            for cluster in &self.clusters {
                if !cluster.parent_error.is_finite() {
                    selected.push(cluster.id);
                }
            }
        }
        if selected.is_empty() {
            let max_mip = self
                .clusters
                .iter()
                .map(|c| c.mip_level)
                .max()
                .unwrap_or(0);
            for cluster in &self.clusters {
                if cluster.mip_level == max_mip {
                    selected.push(cluster.id);
                }
            }
        }
        selected
    }
}

fn projected_error_px(
    sphere: BoundingSphere,
    error_m: f32,
    view_pos: [f32; 3],
    scale: f32,
    proj_scale: f32,
) -> f32 {
    if error_m <= 0.0 {
        return 0.0;
    }
    if !error_m.is_finite()
        || !scale.is_finite()
        || scale <= 0.0
        || !proj_scale.is_finite()
        || proj_scale <= 0.0
    {
        return f32::INFINITY;
    }
    let dx = sphere.center[0] * scale - view_pos[0];
    let dy = sphere.center[1] * scale - view_pos[1];
    let dz = sphere.center[2] * scale - view_pos[2];
    let dist_center = (dx * dx + dy * dy + dz * dz).sqrt();
    let dist = dist_center - sphere.radius * scale;
    if !dist.is_finite() || dist <= 1.0e-4 {
        return f32::INFINITY;
    }
    error_m * scale * proj_scale / dist
}

fn i32_to_f32(v: i32) -> f32 {
    let hi = i16::try_from(v >> 16).unwrap_or(0);
    let lo = u16::try_from(v & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}

pub(crate) fn decode_cluster_dag(r: &mut R<'_>) -> Result<ClusterDag, CookedError> {
    let limits = ClusterLimits {
        max_vertices: r.u32()?,
        max_triangles: r.u32()?,
    };
    let quant_step = r.f32()?;
    let cluster_count = r.len()?;
    let mut clusters = Vec::with_capacity(cluster_count);
    for _ in 0..cluster_count {
        clusters.push(decode_cluster_header(r)?);
    }
    let group_count = r.len()?;
    let mut groups = Vec::with_capacity(group_count);
    for _ in 0..group_count {
        groups.push(decode_cluster_group(r)?);
    }
    let root_page = decode_cluster_page(r)?;
    let stream_count = r.len()?;
    let mut stream_pages = Vec::with_capacity(stream_count);
    for _ in 0..stream_count {
        stream_pages.push(decode_cluster_page(r)?);
    }
    let assembly_count = r.len()?;
    let mut assemblies = Vec::with_capacity(assembly_count);
    for _ in 0..assembly_count {
        assemblies.push(decode_assembly_part(r)?);
    }
    let bone_count = r.len()?;
    let mut wind_bones = Vec::with_capacity(bone_count);
    for _ in 0..bone_count {
        wind_bones.push(decode_wind_bone(r)?);
    }
    Ok(ClusterDag {
        limits,
        quant_step,
        clusters,
        groups,
        root_page,
        stream_pages,
        assemblies,
        wind_bones,
    })
}

fn decode_sphere(r: &mut R<'_>) -> Result<BoundingSphere, CookedError> {
    Ok(BoundingSphere {
        center: [r.f32()?, r.f32()?, r.f32()?],
        radius: r.f32()?,
    })
}

fn decode_cone(r: &mut R<'_>) -> Result<BackfaceCone, CookedError> {
    Ok(BackfaceCone {
        apex: [r.f32()?, r.f32()?, r.f32()?],
        axis: [r.f32()?, r.f32()?, r.f32()?],
        cutoff: r.f32()?,
    })
}

fn decode_cluster_header(r: &mut R<'_>) -> Result<ClusterHeader, CookedError> {
    let id = r.u32()?;
    let group_id = r.u32()?;
    let page_id = r.u32()?;
    let material_index = r.u32()?;
    let mip_level = r.u16()?;
    let vertex_count = r.u16()?;
    let triangle_count = r.u16()?;
    let is_leaf = r.u8()? != 0;
    let vertex_offset = r.u32()?;
    let triangle_offset = r.u32()?;
    let bounds = decode_sphere(r)?;
    let cone = decode_cone(r)?;
    let self_error = r.f32()?;
    let parent_error = r.f32()?;
    let parent_bounds = decode_sphere(r)?;
    Ok(ClusterHeader {
        id,
        group_id,
        mip_level,
        page_id,
        material_index,
        vertex_offset,
        vertex_count,
        triangle_offset,
        triangle_count,
        bounds,
        cone,
        self_error,
        parent_error,
        parent_bounds,
        is_leaf,
    })
}

fn decode_cluster_group(r: &mut R<'_>) -> Result<ClusterGroup, CookedError> {
    let id = r.u32()?;
    let page_id = r.u32()?;
    let mip_level = r.u16()?;
    let parent_error = r.f32()?;
    let bounds = decode_sphere(r)?;
    let cluster_count = r.len()?;
    let mut cluster_indices = Vec::with_capacity(cluster_count);
    for _ in 0..cluster_count {
        cluster_indices.push(r.u32()?);
    }
    let child_count = r.len()?;
    let mut child_group_ids = Vec::with_capacity(child_count);
    for _ in 0..child_count {
        child_group_ids.push(r.u32()?);
    }
    Ok(ClusterGroup {
        id,
        mip_level,
        parent_error,
        bounds,
        cluster_indices,
        child_group_ids,
        page_id,
    })
}

fn decode_cluster_page(r: &mut R<'_>) -> Result<ClusterPage, CookedError> {
    let page_id = r.u32()?;
    let is_root = r.u8()? != 0;
    let sha256 = r.array::<32>()?;
    let quant_origin = [r.f32()?, r.f32()?, r.f32()?];
    let quant_step = r.f32()?;
    let pos_count = r.len()?;
    let mut positions_q = Vec::with_capacity(pos_count);
    for _ in 0..pos_count {
        positions_q.push([r.i32()?, r.i32()?, r.i32()?]);
    }
    let normals = r.vecs::<3>()?;
    let uvs = r.vecs::<2>()?;
    let idx_count = r.len()?;
    let mut indices = Vec::with_capacity(idx_count);
    for _ in 0..idx_count {
        indices.push(r.u32()?);
    }
    let page = ClusterPage {
        page_id,
        is_root,
        sha256,
        quant_origin,
        quant_step,
        positions_q,
        normals,
        uvs,
        indices,
    };
    if page.content_hash() != page.sha256 {
        return Err(CookedError::Corrupt("cluster page hash mismatch"));
    }
    Ok(page)
}

fn decode_assembly_part(r: &mut R<'_>) -> Result<AssemblyPartRef, CookedError> {
    let part_mesh_index = r.u32()?;
    let bone_index = r.u32()?;
    let density_tag = r.u8()?;
    let mut transform = [0.0; 16];
    for v in &mut transform {
        *v = r.f32()?;
    }
    Ok(AssemblyPartRef {
        part_mesh_index,
        transform,
        bone_index,
        density_tag,
    })
}

fn decode_wind_bone(r: &mut R<'_>) -> Result<CookedWindBone, CookedError> {
    Ok(CookedWindBone {
        bone_index: r.u32()?,
        parent_bone: r.u32()?,
        mass: r.f32()?,
        center_of_mass: [r.f32()?, r.f32()?, r.f32()?],
        center_of_pressure: [r.f32()?, r.f32()?, r.f32()?],
        wind_area: r.f32()?,
    })
}
