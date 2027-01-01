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

/// 64 vertices / 64 triangles per cluster.
pub const LIMITS_64_64: ClusterLimits = ClusterLimits {
    max_vertices: 64,
    max_triangles: 64,
};

/// 64 vertices / 128 triangles per cluster.
pub const LIMITS_64_128: ClusterLimits = ClusterLimits {
    max_vertices: 64,
    max_triangles: 128,
};

/// 128 vertices / 128 triangles per cluster (benchmarked default).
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
    /// Returns [`LIMITS_128_128`], the benchmarked default cluster cap (128 vertices / 128 triangles).
    fn default() -> Self {
        LIMITS_128_128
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
    pub self_group_bounds: BoundingSphere,
    pub cone: BackfaceCone,
    pub self_error: f32,
    pub parent_error: f32,
    pub parent_bounds: BoundingSphere,
    pub quant_base: [i32; 3],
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
    pub page_count: u16,
}

/// 4-wide BVH node over [`ClusterGroup`]s for GPU/CPU hierarchical culling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterBvhNode {
    pub bounds: BoundingSphere,
    pub max_parent_error: f32,
    pub child_offset: u32,
    pub child_count: u16,
    pub is_leaf_group: bool,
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
    /// Compact wire/VRAM byte stream for all clusters stored in this page.
    pub encoded: Vec<u8>,
}

const POS_MODE_U16_DELTA: u8 = 0;
const POS_MODE_I32_RAW: u8 = 1;
const IDX_MODE_U8: u8 = 0;
const IDX_MODE_U16: u8 = 1;

impl ClusterPage {
    /// After validation, keep only the wire representation of a sidecar page.
    fn release_decoded(&mut self) {
        self.positions_q = Vec::new();
        self.normals = Vec::new();
        self.uvs = Vec::new();
        self.indices = Vec::new();
    }

    /// Borrow a resident page or expand its compact sidecar data for one upload.
    pub fn decoded(&self) -> Result<std::borrow::Cow<'_, Self>, CookedError> {
        if !self.positions_q.is_empty() || self.encoded.is_empty() {
            return Ok(std::borrow::Cow::Borrowed(self));
        }
        Self::decode_from_encoded(
            self.page_id, self.is_root, self.sha256, self.quant_origin,
            self.quant_step, self.encoded.clone(),
        ).map(std::borrow::Cow::Owned)
    }

    /// Dequantize a grid coordinate back into object-space metres.
    #[must_use]
    pub fn dequantize(&self, q: [i32; 3]) -> [f32; 3] {
        [
            self.quant_origin[0] + i32_to_f32(q[0]) * self.quant_step,
            self.quant_origin[1] + i32_to_f32(q[1]) * self.quant_step,
            self.quant_origin[2] + i32_to_f32(q[2]) * self.quant_step,
        ]
    }

    /// Compact encoded byte size of this page's geometry stream.
    #[must_use]
    pub fn encoded_byte_size(&self) -> usize {
        self.encoded.len()
    }

    /// Append one cluster's quantized geometry into both the compact `encoded`
    /// stream and the decoded CPU-accessible vectors, returning its `quant_base`.
    pub fn append_compact_cluster(
        &mut self,
        positions_q: &[[i32; 3]],
        normals: &[[f32; 3]],
        uvs: &[[f32; 2]],
        indices: &[u32],
    ) -> [i32; 3] {
        let quant_base = if positions_q.is_empty() {
            [0; 3]
        } else {
            let mut base = [i32::MAX; 3];
            for p in positions_q {
                for axis in 0..3 {
                    base[axis] = base[axis].min(p[axis]);
                }
            }
            base
        };

        let fits_u16 = positions_q.iter().all(|p| {
            (0..3).all(|axis| {
                p[axis]
                    .checked_sub(quant_base[axis])
                    .and_then(|d| u16::try_from(d).ok())
                    .is_some()
            })
        });
        let pos_mode = if fits_u16 {
            POS_MODE_U16_DELTA
        } else {
            POS_MODE_I32_RAW
        };
        let idx_mode = if positions_q.len() <= 256 && indices.iter().all(|&i| i <= 255) {
            IDX_MODE_U8
        } else {
            IDX_MODE_U16
        };

        let vertex_count = u16::try_from(positions_q.len()).unwrap_or(u16::MAX);
        let index_count = u16::try_from(indices.len()).unwrap_or(u16::MAX);

        self.encoded.push(pos_mode);
        self.encoded.push(idx_mode);
        self.encoded.extend_from_slice(&vertex_count.to_le_bytes());
        self.encoded.extend_from_slice(&index_count.to_le_bytes());

        if pos_mode == POS_MODE_U16_DELTA {
            for axis in quant_base {
                self.encoded.extend_from_slice(&axis.to_le_bytes());
            }
            for p in positions_q {
                for axis in 0..3 {
                    let delta = u16::try_from(p[axis] - quant_base[axis]).unwrap_or(0);
                    self.encoded.extend_from_slice(&delta.to_le_bytes());
                }
            }
        } else {
            for p in positions_q {
                for &coord in p {
                    self.encoded.extend_from_slice(&coord.to_le_bytes());
                }
            }
        }
        self.positions_q.extend_from_slice(positions_q);

        for &n in normals {
            let oct = oct_encode_i16(n);
            self.encoded.extend_from_slice(&oct[0].to_le_bytes());
            self.encoded.extend_from_slice(&oct[1].to_le_bytes());
            self.normals.push(oct_decode_i16(oct));
        }

        for &uv in uvs {
            let u_h = f32_to_f16(uv[0]);
            let v_h = f32_to_f16(uv[1]);
            self.encoded.extend_from_slice(&u_h.to_le_bytes());
            self.encoded.extend_from_slice(&v_h.to_le_bytes());
            self.uvs.push([f16_to_f32(u_h), f16_to_f32(v_h)]);
        }

        if idx_mode == IDX_MODE_U8 {
            for &idx in indices {
                let b = u8::try_from(idx).unwrap_or(0);
                self.encoded.push(b);
                self.indices.push(u32::from(b));
            }
        } else {
            for &idx in indices {
                let w = u16::try_from(idx).unwrap_or(0);
                self.encoded.extend_from_slice(&w.to_le_bytes());
                self.indices.push(u32::from(w));
            }
        }

        quant_base
    }

    /// Decode a [`ClusterPage`] from its compact wire/VRAM byte stream and verify its SHA-256.
    pub fn decode_from_encoded(
        page_id: u32,
        is_root: bool,
        sha256: [u8; 32],
        quant_origin: [f32; 3],
        quant_step: f32,
        encoded: Vec<u8>,
    ) -> Result<Self, CookedError> {
        let mut positions_q = Vec::new();
        let mut normals = Vec::new();
        let mut uvs = Vec::new();
        let mut indices = Vec::new();

        let mut at = 0usize;
        while at < encoded.len() {
            let pos_mode = take_u8(&encoded, &mut at)?;
            let idx_mode = take_u8(&encoded, &mut at)?;
            let vertex_count = usize::from(take_u16(&encoded, &mut at)?);
            let index_count = usize::from(take_u16(&encoded, &mut at)?);

            match pos_mode {
                POS_MODE_U16_DELTA => {
                    let base = [
                        take_i32(&encoded, &mut at)?,
                        take_i32(&encoded, &mut at)?,
                        take_i32(&encoded, &mut at)?,
                    ];
                    for _ in 0..vertex_count {
                        let dx = i32::from(take_u16(&encoded, &mut at)?);
                        let dy = i32::from(take_u16(&encoded, &mut at)?);
                        let dz = i32::from(take_u16(&encoded, &mut at)?);
                        positions_q.push([
                            base[0].wrapping_add(dx),
                            base[1].wrapping_add(dy),
                            base[2].wrapping_add(dz),
                        ]);
                    }
                }
                POS_MODE_I32_RAW => {
                    for _ in 0..vertex_count {
                        positions_q.push([
                            take_i32(&encoded, &mut at)?,
                            take_i32(&encoded, &mut at)?,
                            take_i32(&encoded, &mut at)?,
                        ]);
                    }
                }
                _ => return Err(CookedError::Corrupt("cluster page pos_mode")),
            }

            for _ in 0..vertex_count {
                let ox = take_i16(&encoded, &mut at)?;
                let oy = take_i16(&encoded, &mut at)?;
                normals.push(oct_decode_i16([ox, oy]));
            }

            for _ in 0..vertex_count {
                let u_h = take_u16(&encoded, &mut at)?;
                let v_h = take_u16(&encoded, &mut at)?;
                uvs.push([f16_to_f32(u_h), f16_to_f32(v_h)]);
            }

            match idx_mode {
                IDX_MODE_U8 => {
                    for _ in 0..index_count {
                        indices.push(u32::from(take_u8(&encoded, &mut at)?));
                    }
                }
                IDX_MODE_U16 => {
                    for _ in 0..index_count {
                        indices.push(u32::from(take_u16(&encoded, &mut at)?));
                    }
                }
                _ => return Err(CookedError::Corrupt("cluster page idx_mode")),
            }
        }

        let page = Self {
            page_id,
            is_root,
            sha256,
            quant_origin,
            quant_step,
            positions_q,
            normals,
            uvs,
            indices,
            encoded,
        };
        if page.content_hash() != page.sha256 {
            return Err(CookedError::Corrupt("cluster page hash mismatch"));
        }
        Ok(page)
    }

    /// Deterministic SHA-256 over the page's identity, quantization grid, and compact stream.
    #[must_use]
    pub fn content_hash(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(&self.page_id.to_le_bytes());
        h.update(&[u8::from(self.is_root)]);
        for v in self.quant_origin {
            h.update(&v.to_bits().to_le_bytes());
        }
        h.update(&self.quant_step.to_bits().to_le_bytes());
        h.update(&(u64::try_from(self.encoded.len()).unwrap_or(u64::MAX)).to_le_bytes());
        h.update(&self.encoded);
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
    pub bvh_nodes: Vec<ClusterBvhNode>,
    /// Sidecar pages retain compact bytes only. Call [`ClusterPage::decoded`] for vertex data.
    pub root_page: ClusterPage,
    /// Detail pages use the same storage policy as the root.
    pub stream_pages: Vec<ClusterPage>,
    pub assemblies: Vec<AssemblyPartRef>,
    pub wind_bones: Vec<CookedWindBone>,
}

impl ClusterDag {
    /// Construct a [`ClusterBvhNode`] value (used by codecs without naming the type).
    #[must_use]
    pub const fn make_bvh_node(
        bounds: BoundingSphere,
        max_parent_error: f32,
        child_offset: u32,
        child_count: u16,
        is_leaf_group: bool,
    ) -> ClusterBvhNode {
        ClusterBvhNode {
            bounds,
            max_parent_error,
            child_offset,
            child_count,
            is_leaf_group,
        }
    }

    /// Build a 4-wide bottom-up BVH over `groups` ordered by 3D Morton code.
    ///
    /// Index `0` is always the root node when `groups` is non-empty.
    #[must_use]
    pub fn build_bvh_nodes(groups: &[ClusterGroup]) -> Vec<ClusterBvhNode> {
        if groups.is_empty() {
            return Vec::new();
        }

        let mut min_p = [f32::INFINITY; 3];
        let mut max_p = [f32::NEG_INFINITY; 3];
        for g in groups {
            for axis in 0..3 {
                min_p[axis] = min_p[axis].min(g.bounds.center[axis]);
                max_p[axis] = max_p[axis].max(g.bounds.center[axis]);
            }
        }

        let mut ordered: Vec<(u32, usize)> = groups
            .iter()
            .enumerate()
            .map(|(idx, g)| (morton3d_10bit(g.bounds.center, min_p, max_p), idx))
            .collect();
        ordered.sort_unstable_by_key(|&(code, idx)| (code, groups[idx].id, idx));

        let mut levels: Vec<Vec<ClusterBvhNode>> = Vec::new();
        let leaves: Vec<ClusterBvhNode> = ordered
            .iter()
            .map(|&(_, idx)| {
                let g = &groups[idx];
                ClusterBvhNode {
                    bounds: g.bounds,
                    max_parent_error: g.parent_error,
                    child_offset: u32::try_from(idx).unwrap_or(u32::MAX),
                    child_count: 1,
                    is_leaf_group: true,
                }
            })
            .collect();
        levels.push(leaves);

        while let Some(prev) = levels.last() {
            if prev.len() <= 1 {
                break;
            }
            let mut parents = Vec::with_capacity(prev.len().div_ceil(4));
            for (chunk_idx, chunk) in prev.chunks(4).enumerate() {
                let mut merged = chunk[0].bounds;
                let mut max_err = chunk[0].max_parent_error;
                for node in &chunk[1..] {
                    merged = merge_spheres(merged, node.bounds);
                    max_err = max_err.max(node.max_parent_error);
                }
                parents.push(ClusterBvhNode {
                    bounds: merged,
                    max_parent_error: max_err,
                    child_offset: u32::try_from(chunk_idx * 4).unwrap_or(u32::MAX),
                    child_count: u16::try_from(chunk.len()).unwrap_or(u16::MAX),
                    is_leaf_group: false,
                });
            }
            levels.push(parents);
        }

        // Flatten top-down so index 0 is the root and each internal node points
        // directly to its contiguous slice of children in the next level.
        levels.reverse();
        let total_nodes: usize = levels.iter().map(Vec::len).sum();
        let mut flat = Vec::with_capacity(total_nodes);
        let mut level_starts = Vec::with_capacity(levels.len());
        let mut cursor = 0usize;
        for level in &levels {
            level_starts.push(cursor);
            cursor += level.len();
        }
        for (lvl_idx, level) in levels.iter().enumerate() {
            let next_start = level_starts.get(lvl_idx + 1).copied().unwrap_or(0);
            for node in level {
                let mut out = *node;
                if !out.is_leaf_group {
                    let local_off = usize::try_from(out.child_offset).unwrap_or(0);
                    out.child_offset = u32::try_from(next_start + local_off).unwrap_or(u32::MAX);
                }
                flat.push(out);
            }
        }
        flat
    }
    /// Look up a stored page. Use [`ClusterPage::decoded`] before reading geometry arrays.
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
                    cluster.self_group_bounds,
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

fn take_u8(buf: &[u8], at: &mut usize) -> Result<u8, CookedError> {
    let b = *buf.get(*at).ok_or(CookedError::Corrupt("cluster page short"))?;
    *at += 1;
    Ok(b)
}

fn take_u16(buf: &[u8], at: &mut usize) -> Result<u16, CookedError> {
    let end = at
        .checked_add(2)
        .ok_or(CookedError::Corrupt("cluster page short"))?;
    let s = buf
        .get(*at..end)
        .ok_or(CookedError::Corrupt("cluster page short"))?;
    *at = end;
    Ok(u16::from_le_bytes(
        s.try_into()
            .map_err(|_| CookedError::Corrupt("cluster page short"))?,
    ))
}

fn take_i16(buf: &[u8], at: &mut usize) -> Result<i16, CookedError> {
    let end = at
        .checked_add(2)
        .ok_or(CookedError::Corrupt("cluster page short"))?;
    let s = buf
        .get(*at..end)
        .ok_or(CookedError::Corrupt("cluster page short"))?;
    *at = end;
    Ok(i16::from_le_bytes(
        s.try_into()
            .map_err(|_| CookedError::Corrupt("cluster page short"))?,
    ))
}

fn take_i32(buf: &[u8], at: &mut usize) -> Result<i32, CookedError> {
    let end = at
        .checked_add(4)
        .ok_or(CookedError::Corrupt("cluster page short"))?;
    let s = buf
        .get(*at..end)
        .ok_or(CookedError::Corrupt("cluster page short"))?;
    *at = end;
    Ok(i32::from_le_bytes(
        s.try_into()
            .map_err(|_| CookedError::Corrupt("cluster page short"))?,
    ))
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len_sq = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if !len_sq.is_finite() || len_sq <= 1.0e-12 {
        return [0.0, 1.0, 0.0];
    }
    let inv = 1.0 / len_sq.sqrt();
    [v[0] * inv, v[1] * inv, v[2] * inv]
}

fn oct_wrap(v: [f32; 2]) -> [f32; 2] {
    let sx = if v[0] >= 0.0 { 1.0 } else { -1.0 };
    let sy = if v[1] >= 0.0 { 1.0 } else { -1.0 };
    [(1.0 - v[1].abs()) * sx, (1.0 - v[0].abs()) * sy]
}

fn oct_encode_i16(n: [f32; 3]) -> [i16; 2] {
    let n = normalize3(n);
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();
    let inv = if l1 > 1.0e-8 { 1.0 / l1 } else { 1.0 };
    let nx = n[0] * inv;
    let ny = n[1] * inv;
    let nz = n[2] * inv;
    let e = if nz >= 0.0 {
        [nx, ny]
    } else {
        oct_wrap([nx, ny])
    };
    [pack_snorm_i16(e[0]), pack_snorm_i16(e[1])]
}

fn oct_decode_i16(oct: [i16; 2]) -> [f32; 3] {
    let ex = (f32::from(oct[0]) / 32_767.0).clamp(-1.0, 1.0);
    let ey = (f32::from(oct[1]) / 32_767.0).clamp(-1.0, 1.0);
    let nz = 1.0 - ex.abs() - ey.abs();
    let xy = if nz < 0.0 {
        oct_wrap([ex, ey])
    } else {
        [ex, ey]
    };
    normalize3([xy[0], xy[1], nz])
}

fn pack_snorm_i16(v: f32) -> i16 {
    let scaled = (v.clamp(-1.0, 1.0) * 32_767.0).round();
    let q = round_f32_to_i32(scaled).clamp(-32_767, 32_767);
    i16::try_from(q).unwrap_or(0)
}

fn round_f32_to_i32(value: f32) -> i32 {
    if !value.is_finite() {
        return 0;
    }
    let clamped = value.round().clamp(-8_388_608.0, 8_388_608.0);
    if clamped == 0.0 {
        return 0;
    }
    let bits = clamped.to_bits();
    let neg = (bits >> 31) != 0;
    let exp = i32::try_from((bits >> 23) & 0xFF).unwrap_or(0) - 127;
    if exp < 0 {
        return 0;
    }
    let mantissa = (bits & 0x007F_FFFF) | 0x0080_0000;
    let shift = 23 - exp;
    let mag_u32 = if shift >= 0 {
        mantissa >> u32::try_from(shift).unwrap_or(0)
    } else {
        mantissa << u32::try_from(-shift).unwrap_or(0)
    };
    let mag = i32::try_from(mag_u32).unwrap_or(8_388_608);
    if neg {
        -mag
    } else {
        mag
    }
}

fn f32_to_f16(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = u16::try_from((bits >> 16) & 0x8000).unwrap_or(0);
    let exp = (bits >> 23) & 0xFF;
    let frac = bits & 0x007F_FFFF;

    if exp == 0xFF {
        if frac == 0 {
            return sign | 0x7C00;
        }
        let nan_frac = u16::try_from((frac >> 13).max(1)).unwrap_or(1);
        return sign | 0x7C00 | nan_frac;
    }

    if exp <= 112 {
        if exp < 102 {
            return sign;
        }
        let mant = frac | 0x0080_0000;
        let shift = 126 - exp;
        let half_bit = 1_u32 << (shift - 1);
        let shifted = mant >> shift;
        let round_up = (mant & half_bit) != 0
            && ((mant & (half_bit - 1)) != 0 || (shifted & 1) != 0);
        return sign | u16::try_from(shifted + u32::from(round_up)).unwrap_or(0);
    }

    let h_exp = exp - 112;
    if h_exp >= 31 {
        return sign | 0x7C00;
    }

    let half_bit = 1_u32 << 12;
    let shifted = frac >> 13;
    let round_up = (frac & half_bit) != 0 && ((frac & (half_bit - 1)) != 0 || (shifted & 1) != 0);
    let h_frac = shifted + u32::from(round_up);
    if h_frac >= 0x0400 {
        let next_exp = h_exp + 1;
        if next_exp >= 31 {
            return sign | 0x7C00;
        }
        return sign | u16::try_from(next_exp << 10).unwrap_or(0x7C00);
    }
    sign | u16::try_from((h_exp << 10) | h_frac).unwrap_or(0)
}

fn f16_to_f32(bits: u16) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exp = u32::from((bits >> 10) & 0x1F);
    let frac = u32::from(bits & 0x03FF);

    if exp == 0 {
        if frac == 0 {
            return f32::from_bits(sign);
        }
        let mut f = frac;
        let mut e = 113_u32;
        while (f & 0x0400) == 0 {
            f <<= 1;
            e -= 1;
        }
        let f_norm = (f & 0x03FF) << 13;
        return f32::from_bits(sign | (e << 23) | f_norm);
    }
    if exp == 31 {
        if frac == 0 {
            return f32::from_bits(sign | 0x7F80_0000);
        }
        return f32::from_bits(sign | 0x7FC0_0000 | (frac << 13));
    }
    let f_exp = (exp + 112) << 23;
    let f_frac = frac << 13;
    f32::from_bits(sign | f_exp | f_frac)
}

fn merge_spheres(a: BoundingSphere, b: BoundingSphere) -> BoundingSphere {
    let dx = b.center[0] - a.center[0];
    let dy = b.center[1] - a.center[1];
    let dz = b.center[2] - a.center[2];
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist + b.radius <= a.radius {
        return a;
    }
    if dist + a.radius <= b.radius {
        return b;
    }
    let new_radius = 0.5 * (dist + a.radius + b.radius);
    let t = if dist > 1.0e-12 {
        (new_radius - a.radius) / dist
    } else {
        0.5
    };
    BoundingSphere {
        center: [
            a.center[0] + dx * t,
            a.center[1] + dy * t,
            a.center[2] + dz * t,
        ],
        radius: new_radius,
    }
}

fn expand_bits_10(v: u32) -> u32 {
    let mut x = v & 0x03FF;
    x = (x | (x << 16)) & 0x0300_00FF;
    x = (x | (x << 8)) & 0x0300_F00F;
    x = (x | (x << 4)) & 0x030C_30C3;
    x = (x | (x << 2)) & 0x0924_9249;
    x
}

fn quantize_axis_10bit(v: f32, lo: f32, hi: f32) -> u32 {
    let span = hi - lo;
    if !span.is_finite() || span <= 1.0e-8 {
        return 0;
    }
    let norm = ((v - lo) / span).clamp(0.0, 1.0);
    let scaled = (norm * 1023.0).round();
    u32::try_from(round_f32_to_i32(scaled).clamp(0, 1023)).unwrap_or(0)
}

fn morton3d_10bit(p: [f32; 3], min_p: [f32; 3], max_p: [f32; 3]) -> u32 {
    let x = quantize_axis_10bit(p[0], min_p[0], max_p[0]);
    let y = quantize_axis_10bit(p[1], min_p[1], max_p[1]);
    let z = quantize_axis_10bit(p[2], min_p[2], max_p[2]);
    expand_bits_10(x) | (expand_bits_10(y) << 1) | (expand_bits_10(z) << 2)
}

pub(crate) fn decode_cluster_dag(r: &mut R<'_>, compact: bool) -> Result<ClusterDag, CookedError> {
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
    let bvh_count = r.len()?;
    let mut bvh_nodes = Vec::with_capacity(bvh_count);
    for _ in 0..bvh_count {
        bvh_nodes.push(decode_bvh_node(r)?);
    }
    let root_page = decode_cluster_page(r, compact)?;
    let stream_count = r.len()?;
    let mut stream_pages = Vec::with_capacity(stream_count);
    for _ in 0..stream_count {
        stream_pages.push(decode_cluster_page(r, compact)?);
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
        bvh_nodes,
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
    let self_group_bounds = decode_sphere(r)?;
    let cone = decode_cone(r)?;
    let self_error = r.f32()?;
    let parent_error = r.f32()?;
    let parent_bounds = decode_sphere(r)?;
    let quant_base = [r.i32()?, r.i32()?, r.i32()?];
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
        self_group_bounds,
        cone,
        self_error,
        parent_error,
        parent_bounds,
        quant_base,
        is_leaf,
    })
}

fn decode_cluster_group(r: &mut R<'_>) -> Result<ClusterGroup, CookedError> {
    let id = r.u32()?;
    let page_id = r.u32()?;
    let page_count = r.u16()?;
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
        page_count,
    })
}

fn decode_bvh_node(r: &mut R<'_>) -> Result<ClusterBvhNode, CookedError> {
    let bounds = decode_sphere(r)?;
    let max_parent_error = r.f32()?;
    let child_offset = r.u32()?;
    let child_count = r.u16()?;
    let is_leaf_group = r.u8()? != 0;
    Ok(ClusterBvhNode {
        bounds,
        max_parent_error,
        child_offset,
        child_count,
        is_leaf_group,
    })
}

fn decode_cluster_page(r: &mut R<'_>, compact: bool) -> Result<ClusterPage, CookedError> {
    let page_id = r.u32()?;
    let is_root = r.u8()? != 0;
    let sha256 = r.array::<32>()?;
    let quant_origin = [r.f32()?, r.f32()?, r.f32()?];
    let quant_step = r.f32()?;
    let encoded_len = r.len()?;
    let encoded = r.take(encoded_len)?.to_vec();
    let mut page = ClusterPage::decode_from_encoded(
        page_id, is_root, sha256, quant_origin, quant_step, encoded,
    )?;
    if compact {
        page.release_decoded();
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
