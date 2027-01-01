//! Multi-batch Nanite scene packing, fast runtime `128v/128t` clustering, and
//! [`genos_load::ClusterStreamPool`] residency/feedback bridging.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::mem::size_of;

#[derive(Default)]
struct FastVertexHasher(u64);

impl Hasher for FastVertexHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0;
        let (chunks, rem) = bytes.as_chunks::<4>();
        for chunk in chunks {
            let w = u32::from_ne_bytes(*chunk);
            h = (h.rotate_left(5) ^ u64::from(w)).wrapping_mul(0x517C_C1B7_2722_0A95);
        }
        for &b in rem {
            h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517C_C1B7_2722_0A95);
        }
        self.0 = h;
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.0 = (self.0.rotate_left(5) ^ u64::from(i)).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
}

#[inline]
fn f32_weld_bits(v: f32) -> u32 {
    if v == 0.0 { 0 } else { v.to_bits() }
}

use genos_load::{ClusterStreamPool, PageKey, PageRequest};
use genos_math::floor_i32;

use crate::nanite_raster::VoxelBrick;
use crate::nanite_skin::SkinnedClusterBounds;
use crate::nanite_vis::{
    GpuClusterRecord, GpuInstanceTransform, GpuPageRequest, NaniteMaterialDesc, INVALID_GPU_ID,
};
use crate::world::NaniteBatch;
use crate::NaniteClusterVertex;

const MAX_CLUSTER_VERTS: usize = 128;
const MAX_CLUSTER_TRIS: usize = 128;
const DEFAULT_STREAM_PAGE_BYTES: u64 = 64 * 1024;

/// 48-byte std430 `VoxelBrick` record matching `VoxelBrick` in `cluster_voxel_raster.comp`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GpuVoxelBrick {
    /// `x = mask_lo`, `y = mask_hi`, `z = inst_idx`, `w = cluster_idx`.
    pub mask_and_ids: [u32; 4],
    /// `xyz` = local brick min corner, `w` = brick cubic extent.
    pub bounds: [f32; 4],
    /// `x` = packed normal (3x i8 + flags), `y` = `material_id`,
    /// `z` = `bone_index` or `INVALID_GPU_ID` for the instance's wind palette,
    /// `w` = packed RGBA8 brick color (`0xFFFF_FFFF` = white).
    pub meta: [u32; 4],
}

const _: () = assert!(size_of::<GpuVoxelBrick>() == 48);

impl GpuVoxelBrick {
    /// Convert a CPU [`VoxelBrick`] into its 48-byte std430 GPU representation.
    #[must_use]
    pub fn from_voxel_brick(brick: &VoxelBrick) -> Self {
        let mask_lo = u32::try_from(brick.mask & 0xFFFF_FFFF).unwrap_or(0);
        let mask_hi = u32::try_from(brick.mask >> 32).unwrap_or(0);
        let packed_normal = u32::from_le_bytes([
            brick.normal_packed[0].to_le_bytes()[0],
            brick.normal_packed[1].to_le_bytes()[0],
            brick.normal_packed[2].to_le_bytes()[0],
            brick.flags,
        ]);
        Self {
            mask_and_ids: [mask_lo, mask_hi, 0, u32::from(brick.cluster_slot)],
            bounds: [brick.min[0], brick.min[1], brick.min[2], brick.extent],
            meta: [
                packed_normal,
                brick.material_id,
                u32::from(brick.bone_index),
                0xFFFF_FFFF,
            ],
        }
    }
}

/// Merged multi-batch Nanite scene ready for heterogeneous GPU culling and rasterization.
#[derive(Clone, Debug)]
pub struct NaniteScenePack {
    pub clusters: Vec<GpuClusterRecord>,
    pub vertices: Vec<NaniteClusterVertex>,
    pub indices: Vec<u32>,
    pub instances: Vec<GpuInstanceTransform>,
    /// Heterogeneous `(instance_index, cluster_index)` pairs fed to `cluster_cull.comp` binding 11.
    pub candidates: Vec<[u32; 2]>,
    pub materials: Vec<NaniteMaterialDesc>,
    pub voxel_bricks: Vec<GpuVoxelBrick>,
    pub bone_matrices: Vec<[f32; 16]>,
    pub color_atlas_rgba: Option<(Vec<u8>, u32, u32)>,
    pub lod_error_px: f32,
    pub sw_raster_tri_px: f32,
}

impl Default for NaniteScenePack {
    fn default() -> Self {
        Self {
            clusters: Vec::new(),
            vertices: Vec::new(),
            indices: Vec::new(),
            instances: Vec::new(),
            candidates: Vec::new(),
            materials: Vec::new(),
            voxel_bricks: Vec::new(),
            bone_matrices: Vec::new(),
            color_atlas_rgba: None,
            lod_error_px: 1.0,
            sw_raster_tri_px: 1.0e9,
        }
    }
}

impl NaniteScenePack {
    /// Merge all non-empty [`NaniteBatch`] entries into one unified GPU scene pack,
    /// rebasing vertex, index, material, page, group, cluster, and bone offsets.
    #[must_use]
    #[expect(clippy::too_many_lines, reason = "merges heterogeneous batch buffers into one GPU scene pack")]
    pub fn from_batches(batches: &[NaniteBatch]) -> Self {
        let mut out = Self::default();
        let mut any_batch = false;
        let mut page_base = 0_u32;
        let mut group_base = 0_u32;

        for batch in batches {
            let has_tris =
                !batch.clusters.is_empty() && !batch.vertices.is_empty() && !batch.indices.is_empty();
            let has_voxels = !batch.voxel_bricks.is_empty();
            if !has_tris && !has_voxels {
                continue;
            }

            let mut batch_transforms: Vec<GpuInstanceTransform> = if !batch.transforms.is_empty() {
                batch.transforms.clone()
            } else if !batch.instances.is_empty() {
                batch
                    .instances
                    .iter()
                    .filter(|inst| inst.is_visible())
                    .map(GpuInstanceTransform::from_instance_record)
                    .collect()
            } else if has_tris || has_voxels {
                vec![GpuInstanceTransform::default()]
            } else {
                Vec::new()
            };

            if batch_transforms.is_empty() && !has_voxels {
                continue;
            }

            let cluster_base = u32::try_from(out.clusters.len()).unwrap_or(0);
            let vert_base = u32::try_from(out.vertices.len()).unwrap_or(0);
            let idx_base = u32::try_from(out.indices.len()).unwrap_or(0);
            let inst_base = u32::try_from(out.instances.len()).unwrap_or(0);
            let mat_base = u32::try_from(out.materials.len()).unwrap_or(0);
            let bone_base = u32::try_from(out.bone_matrices.len()).unwrap_or(0);

            if batch.materials.is_empty() {
                out.materials.push(NaniteMaterialDesc::default());
            } else {
                out.materials.extend_from_slice(&batch.materials);
            }

            if !batch.clusters.is_empty() {
                let mut max_page = 0_u32;
                let mut max_group = 0_u32;
                let mut any_group = false;

                for &orig in &batch.clusters {
                    max_page = max_page.max(orig.page_id);
                    let mut rec = orig;
                    rec.vertex_offset = rec.vertex_offset.saturating_add(vert_base);
                    rec.index_offset = rec.index_offset.saturating_add(idx_base);
                    rec.material_id = rec.material_id.saturating_add(mat_base);
                    rec.page_id = rec.page_id.saturating_add(page_base);
                    if rec.child_group_id != INVALID_GPU_ID {
                        max_group = max_group.max(orig.child_group_id);
                        any_group = true;
                        rec.child_group_id = rec.child_group_id.saturating_add(group_base);
                    }
                    out.clusters.push(rec);
                }

                page_base = page_base.saturating_add(max_page.saturating_add(1));
                if any_group {
                    group_base = group_base.saturating_add(max_group.saturating_add(1));
                }
            }

            if !batch_transforms.is_empty() {
                if bone_base > 0 {
                    for xform in &mut batch_transforms {
                        let skin_count = xform.col1[3].to_bits() & 0xFFFF;
                        if skin_count > 0 {
                            let skin_base = xform.col0[3].to_bits().saturating_add(bone_base);
                            xform.col0[3] = f32::from_bits(skin_base);
                        }
                    }
                }
                out.instances.extend_from_slice(&batch_transforms);
            }

            if has_tris && !batch_transforms.is_empty() {
                out.vertices.extend_from_slice(&batch.vertices);
                out.indices.extend_from_slice(&batch.indices);

                let inst_count = u32::try_from(batch_transforms.len()).unwrap_or(0);
                let cluster_count = u32::try_from(batch.clusters.len()).unwrap_or(0);
                out.candidates.reserve(
                    usize::try_from(inst_count)
                        .unwrap_or(0)
                        .saturating_mul(usize::try_from(cluster_count).unwrap_or(0)),
                );
                for li in 0..inst_count {
                    let gi = inst_base.saturating_add(li);
                    for lc in 0..cluster_count {
                        let gc = cluster_base.saturating_add(lc);
                        out.candidates.push([gi, gc]);
                    }
                }
            }

            if has_voxels {
                for &brick in &batch.voxel_bricks {
                    let mut b = brick;
                    b.mask_and_ids[2] = b.mask_and_ids[2].saturating_add(inst_base);
                    b.mask_and_ids[3] = b.mask_and_ids[3].saturating_add(cluster_base);
                    b.meta[1] = b.meta[1].saturating_add(mat_base);
                    b.meta[2] = b.meta[2].saturating_add(bone_base);
                    out.voxel_bricks.push(b);
                }
            }
            if !batch.bone_matrices.is_empty() {
                out.bone_matrices.extend_from_slice(&batch.bone_matrices);
            }

            if out.color_atlas_rgba.is_none() && batch.color_atlas_rgba.is_some() {
                out.color_atlas_rgba.clone_from(&batch.color_atlas_rgba);
            }

            let batch_lod = batch.lod_error_px.max(0.01);
            let batch_sw = batch.sw_raster_tri_px.max(0.0);
            if any_batch {
                out.lod_error_px = out.lod_error_px.min(batch_lod);
                out.sw_raster_tri_px = out.sw_raster_tri_px.min(batch_sw);
            } else {
                out.lod_error_px = batch_lod;
                out.sw_raster_tri_px = batch_sw;
                any_batch = true;
            }
        }

        out
    }

    /// Returns true when the pack contains no triangle candidates and no voxel bricks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.candidates.is_empty() && self.voxel_bricks.is_empty()
    }
}

#[derive(Clone, Copy)]
enum ExtraVertexAttr<'a> {
    None,
    Occlusion(&'a [[u32; 2]]),
    Skinned {
        joints: &'a [[u16; 4]],
        weights_u16: &'a [[u16; 4]],
    },
    TerrainMorph {
        joints: &'a [[u16; 4]],
        weights_u16: &'a [[u16; 4]],
    },
}

/// Fast `O(T log T)` runtime cluster builder obeying `LIMITS_128_128` (`<= 128` unique
/// vertices and `<= 128` triangles per cluster) using 30-bit Morton centroid sorting.
#[must_use]
pub fn build_runtime_clusters(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[f32; 3]],
    indices: &[u32],
    material_id: u32,
    page_id: u32,
) -> (Vec<GpuClusterRecord>, Vec<NaniteClusterVertex>, Vec<u32>) {
    let (clusters, vertices, out_indices, _) = build_runtime_clusters_inner(
        positions,
        normals,
        uvs,
        colors,
        ExtraVertexAttr::None,
        indices,
        material_id,
        page_id,
    );
    (clusters, vertices, out_indices)
}

/// Fast `O(T log T)` runtime cluster builder carrying per-vertex baked ambient-occlusion
/// UV bit pairs (`[u.to_bits(), v.to_bits()]`) packed into `NaniteClusterVertex::color_skin[1..3]`.
#[must_use]
#[allow(
    clippy::too_many_arguments,
    reason = "occlusion runtime cluster builder takes mesh attributes plus per-vertex AO UV bits"
)]
pub fn build_runtime_clusters_with_occ(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[f32; 3]],
    occ_uv_bits: &[[u32; 2]],
    indices: &[u32],
    material_id: u32,
    page_id: u32,
) -> (Vec<GpuClusterRecord>, Vec<NaniteClusterVertex>, Vec<u32>) {
    let (clusters, vertices, out_indices, _) = build_runtime_clusters_inner(
        positions,
        normals,
        uvs,
        colors,
        ExtraVertexAttr::Occlusion(occ_uv_bits),
        indices,
        material_id,
        page_id,
    );
    (clusters, vertices, out_indices)
}

/// Fast `O(T log T)` runtime cluster builder for GPU-morphed terrain patches obeying `LIMITS_128_128`.
/// Packs coarse normal (`u16x3`) and coarse albedo (`unorm4x8`) into `color_skin[1..4]`, keeps
/// `uv.y = coarse_height`, and expands cluster bounding spheres and backface cones to stay
/// conservative across every morph `blend` in `[0.0, 1.0]`.
#[must_use]
#[allow(
    clippy::too_many_arguments,
    reason = "terrain runtime cluster builder takes fine attributes plus coarse normal and albedo slices"
)]
pub fn build_runtime_clusters_terrain(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[f32; 3]],
    coarse_normals_u16: &[[u16; 4]],
    coarse_colors_u16: &[[u16; 4]],
    indices: &[u32],
    material_id: u32,
    page_id: u32,
) -> (Vec<GpuClusterRecord>, Vec<NaniteClusterVertex>, Vec<u32>) {
    let (clusters, vertices, out_indices, _) = build_runtime_clusters_inner(
        positions,
        normals,
        uvs,
        colors,
        ExtraVertexAttr::TerrainMorph {
            joints: coarse_normals_u16,
            weights_u16: coarse_colors_u16,
        },
        indices,
        material_id,
        page_id,
    );
    (clusters, vertices, out_indices)
}

/// Fast `O(T log T)` runtime cluster builder for GPU-skinned meshes obeying `LIMITS_128_128`.
/// Packs per-vertex 4-bone `joints` (`u16 x 4`) and `weights_u16` (`unorm16 x 4` quantized to
/// `unorm4x8`) into `NaniteClusterVertex::color_skin[1..4]` while keeping vertex color in `[0]`,
/// and returns matching per-cluster [`SkinnedClusterBounds`].
#[must_use]
#[allow(
    clippy::too_many_arguments,
    reason = "skinned cluster builder accepts per-vertex attribute slices plus joints and weights"
)]
pub fn build_runtime_clusters_skinned(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[f32; 3]],
    joints: &[[u16; 4]],
    weights_u16: &[[u16; 4]],
    indices: &[u32],
    material_id: u32,
    page_id: u32,
) -> (
    Vec<GpuClusterRecord>,
    Vec<NaniteClusterVertex>,
    Vec<u32>,
    Vec<SkinnedClusterBounds>,
) {
    let extra = if !joints.is_empty() && !weights_u16.is_empty() {
        ExtraVertexAttr::Skinned { joints, weights_u16 }
    } else {
        ExtraVertexAttr::None
    };
    build_runtime_clusters_inner(
        positions,
        normals,
        uvs,
        colors,
        extra,
        indices,
        material_id,
        page_id,
    )
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "shared runtime cluster builder takes mesh attributes plus optional skinning, terrain morph, or occlusion data"
)]
fn build_runtime_clusters_inner(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[f32; 3]],
    extra: ExtraVertexAttr<'_>,
    indices: &[u32],
    material_id: u32,
    page_id: u32,
) -> (
    Vec<GpuClusterRecord>,
    Vec<NaniteClusterVertex>,
    Vec<u32>,
    Vec<SkinnedClusterBounds>,
) {
    if positions.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    }

    let pos_len = positions.len();

    // Derive smooth fallback normals if caller passed an empty normal slice.
    let raw_tris: Vec<[u32; 3]> = if indices.is_empty() {
        let count = pos_len / 3;
        if count >= 2 {
            // Fast O(V) deterministic vertex welding on unindexed triangle soup:
            // restores full 128-triangle cluster density (~3x fewer clusters & ~4x fewer vertices).
            let mut weld_map: HashMap<[u32; 12], u32, BuildHasherDefault<FastVertexHasher>> =
                HashMap::with_capacity_and_hasher(pos_len / 2, BuildHasherDefault::default());
            let mut out = Vec::with_capacity(count);
            for t in 0..count {
                let mut tri = [0_u32; 3];
                for (corner, slot) in tri.iter_mut().enumerate() {
                    let idx = t * 3 + corner;
                    let pos = positions[idx];
                    let nrm = normals.get(idx).copied().unwrap_or([0.0, 1.0, 0.0]);
                    let uv = uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
                    let rgba = colors.get(idx).map_or(0xFFFF_FFFF, |&rgb| pack_rgb_u8(rgb));
                    let (e0, e1, e2) = match extra {
                        ExtraVertexAttr::Skinned { joints, weights_u16 }
                        | ExtraVertexAttr::TerrainMorph { joints, weights_u16 } => {
                            let j = joints.get(idx).copied().unwrap_or([0; 4]);
                            let w = weights_u16.get(idx).copied().unwrap_or([65_535, 0, 0, 0]);
                            (
                                u32::from(j[0]) | (u32::from(j[1]) << 16),
                                u32::from(j[2]) | (u32::from(j[3]) << 16),
                                quantize_unorm16_to_unorm4x8(w),
                            )
                        }
                        ExtraVertexAttr::Occlusion(occ_uv_bits) => {
                            let bits = occ_uv_bits.get(idx).copied().unwrap_or([0, 0]);
                            (bits[0], bits[1], 0)
                        }
                        ExtraVertexAttr::None => (0, 0, 0),
                    };
                    let key = [
                        f32_weld_bits(pos[0]),
                        f32_weld_bits(pos[1]),
                        f32_weld_bits(pos[2]),
                        f32_weld_bits(nrm[0]),
                        f32_weld_bits(nrm[1]),
                        f32_weld_bits(nrm[2]),
                        f32_weld_bits(uv[0]),
                        f32_weld_bits(uv[1]),
                        rgba,
                        e0,
                        e1,
                        e2,
                    ];
                    let gi = *weld_map
                        .entry(key)
                        .or_insert_with(|| u32::try_from(idx).unwrap_or(0));
                    *slot = gi;
                }
                out.push(tri);
            }
            out
        } else {
            (0..count)
                .map(|t| {
                    let b = u32::try_from(t * 3).unwrap_or(0);
                    [b, b + 1, b + 2]
                })
                .collect()
        }
    } else {
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .copied()
            .filter(|tri| {
                usize::try_from(tri[0]).is_ok_and(|i| i < pos_len)
                    && usize::try_from(tri[1]).is_ok_and(|i| i < pos_len)
                    && usize::try_from(tri[2]).is_ok_and(|i| i < pos_len)
            })
            .collect()
    };
    let tris = raw_tris;

    if tris.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    }

    let fallback_normals: Vec<[f32; 3]> = if normals.is_empty() {
        let mut acc = vec![[0.0_f32; 3]; pos_len];
        for &[i0, i1, i2] in &tris {
            let (u0, u1, u2) = (
                usize::try_from(i0).unwrap_or(0),
                usize::try_from(i1).unwrap_or(0),
                usize::try_from(i2).unwrap_or(0),
            );
            let fnrm = cross3(sub3(positions[u1], positions[u0]), sub3(positions[u2], positions[u0]));
            for u in [u0, u1, u2] {
                acc[u][0] += fnrm[0];
                acc[u][1] += fnrm[1];
                acc[u][2] += fnrm[2];
            }
        }
        acc.into_iter().map(normalize3).collect()
    } else {
        Vec::new()
    };
    let active_normals = if normals.is_empty() {
        fallback_normals.as_slice()
    } else {
        normals
    };

    // Compute centroid AABB for 30-bit Morton sorting.
    let mut cmin = [f32::INFINITY; 3];
    let mut cmax = [f32::NEG_INFINITY; 3];
    let mut centroids: Vec<[f32; 3]> = Vec::with_capacity(tris.len());
    for &[i0, i1, i2] in &tris {
        let p0 = positions[usize::try_from(i0).unwrap_or(0)];
        let p1 = positions[usize::try_from(i1).unwrap_or(0)];
        let p2 = positions[usize::try_from(i2).unwrap_or(0)];
        let c = [
            (p0[0] + p1[0] + p2[0]) / 3.0,
            (p0[1] + p1[1] + p2[1]) / 3.0,
            (p0[2] + p1[2] + p2[2]) / 3.0,
        ];
        for axis in 0..3 {
            cmin[axis] = cmin[axis].min(c[axis]);
            cmax[axis] = cmax[axis].max(c[axis]);
        }
        centroids.push(c);
    }

    let extent = [
        (cmax[0] - cmin[0]).max(1.0e-6),
        (cmax[1] - cmin[1]).max(1.0e-6),
        (cmax[2] - cmin[2]).max(1.0e-6),
    ];

    let mut order: Vec<(u32, usize)> = centroids
        .iter()
        .enumerate()
        .map(|(ti, c)| {
            let nx = ((c[0] - cmin[0]) / extent[0]).clamp(0.0, 1.0);
            let ny = ((c[1] - cmin[1]) / extent[1]).clamp(0.0, 1.0);
            let nz = ((c[2] - cmin[2]) / extent[2]).clamp(0.0, 1.0);
            (morton30(nx, ny, nz), ti)
        })
        .collect();
    order.sort_unstable_by_key(|&(code, ti)| (code, ti));

    let est_clusters = tris.len().div_ceil(MAX_CLUSTER_TRIS).max(1);
    let mut out_clusters = Vec::with_capacity(est_clusters);
    let mut out_vertices = Vec::with_capacity(tris.len().min(pos_len));
    let mut out_indices = Vec::with_capacity(tris.len().saturating_mul(3));
    let mut out_skin_bounds = if matches!(extra, ExtraVertexAttr::Skinned { .. }) {
        Vec::with_capacity(est_clusters)
    } else {
        Vec::new()
    };

    // O(1) generation-stamped vertex remapping table: eliminates per-corner HashMap
    // lookups inside the cluster-packing inner loop.
    let mut local_id: Vec<u32> = vec![0; pos_len];
    let mut local_stamp: Vec<u32> = vec![0; pos_len];
    let mut stamp: u32 = 1;
    let mut local_verts: Vec<u32> = Vec::with_capacity(MAX_CLUSTER_VERTS);
    let mut local_tris: Vec<[u32; 3]> = Vec::with_capacity(MAX_CLUSTER_TRIS);

    for &(_, ti) in &order {
        let tri = tris[ti];
        let u0 = usize::try_from(tri[0]).unwrap_or(0);
        let u1 = usize::try_from(tri[1]).unwrap_or(0);
        let u2 = usize::try_from(tri[2]).unwrap_or(0);
        let mut new_verts = 0_usize;
        if local_stamp[u0] != stamp {
            new_verts += 1;
        }
        if tri[1] != tri[0] && local_stamp[u1] != stamp {
            new_verts += 1;
        }
        if tri[2] != tri[0] && tri[2] != tri[1] && local_stamp[u2] != stamp {
            new_verts += 1;
        }

        if local_tris.len() >= MAX_CLUSTER_TRIS
            || local_verts.len().saturating_add(new_verts) > MAX_CLUSTER_VERTS
        {
            flush_runtime_cluster(
                &local_verts,
                &local_tris,
                positions,
                active_normals,
                uvs,
                colors,
                extra,
                material_id,
                page_id,
                &mut out_clusters,
                &mut out_vertices,
                &mut out_indices,
                &mut out_skin_bounds,
            );
            stamp = stamp.wrapping_add(1);
            if stamp == 0 {
                local_stamp.fill(0);
                stamp = 1;
            }
            local_verts.clear();
            local_tris.clear();
        }

        let mut mapped = [0_u32; 3];
        for (slot, &gi) in mapped.iter_mut().zip(&tri) {
            let ui = usize::try_from(gi).unwrap_or(0);
            let li = if local_stamp[ui] == stamp {
                local_id[ui]
            } else {
                let id = u32::try_from(local_verts.len()).unwrap_or(0);
                local_verts.push(gi);
                local_id[ui] = id;
                local_stamp[ui] = stamp;
                id
            };
            *slot = li;
        }
        local_tris.push(mapped);
    }

    if !local_tris.is_empty() {
        flush_runtime_cluster(
            &local_verts,
            &local_tris,
            positions,
            active_normals,
            uvs,
            colors,
            extra,
            material_id,
            page_id,
            &mut out_clusters,
            &mut out_vertices,
            &mut out_indices,
            &mut out_skin_bounds,
        );
    }

    (out_clusters, out_vertices, out_indices, out_skin_bounds)
}

fn quantize_unorm16_to_unorm4x8(w: [u16; 4]) -> u32 {
    let q = |v: u16| ((u32::from(v) * 255 + 32_767) / 65_535).min(255);
    q(w[0]) | (q(w[1]) << 8) | (q(w[2]) << 16) | (q(w[3]) << 24)
}

#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "internal cluster flush takes mesh attribute slices and output accumulators"
)]
fn flush_runtime_cluster(
    local_verts: &[u32],
    local_tris: &[[u32; 3]],
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    colors: &[[f32; 3]],
    extra: ExtraVertexAttr<'_>,
    material_id: u32,
    page_id: u32,
    out_clusters: &mut Vec<GpuClusterRecord>,
    out_vertices: &mut Vec<NaniteClusterVertex>,
    out_indices: &mut Vec<u32>,
    out_skin_bounds: &mut Vec<SkinnedClusterBounds>,
) {
    const INV_U16: f32 = 1.0 / 65_535.0;
    let vert_offset = u32::try_from(out_vertices.len()).unwrap_or(0);
    let idx_offset = u32::try_from(out_indices.len()).unwrap_or(0);
    let collect_skin = matches!(extra, ExtraVertexAttr::Skinned { .. });
    let is_terrain_morph = matches!(extra, ExtraVertexAttr::TerrainMorph { .. });

    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    let mut skin_pos = if collect_skin { Vec::with_capacity(local_verts.len()) } else { Vec::new() };
    let mut skin_j = if collect_skin { Vec::with_capacity(local_verts.len()) } else { Vec::new() };
    let mut skin_w = if collect_skin { Vec::with_capacity(local_verts.len()) } else { Vec::new() };
    for &gi in local_verts {
        let idx = usize::try_from(gi).unwrap_or(0);
        let pos = positions.get(idx).copied().unwrap_or([0.0; 3]);
        let uv = uvs.get(idx).copied().unwrap_or([0.0, 0.0]);
        for axis in 0..3 {
            bmin[axis] = bmin[axis].min(pos[axis]);
            bmax[axis] = bmax[axis].max(pos[axis]);
        }
        if is_terrain_morph {
            bmin[1] = bmin[1].min(uv[1]);
            bmax[1] = bmax[1].max(uv[1]);
        }
        let nrm = normals.get(idx).copied().unwrap_or([0.0, 1.0, 0.0]);
        let rgba8 = colors
            .get(idx)
            .map_or(0xFFFF_FFFF, |&rgb| pack_rgb_u8(rgb));
        let (j01, j23, packed_w) = match extra {
            ExtraVertexAttr::Skinned { joints, weights_u16 } => {
                let j = joints.get(idx).copied().unwrap_or([0; 4]);
                let w = weights_u16.get(idx).copied().unwrap_or([65_535, 0, 0, 0]);
                skin_pos.push(pos);
                skin_j.push(j);
                skin_w.push([
                    f32::from(w[0]) * INV_U16,
                    f32::from(w[1]) * INV_U16,
                    f32::from(w[2]) * INV_U16,
                    f32::from(w[3]) * INV_U16,
                ]);
                (
                    u32::from(j[0]) | (u32::from(j[1]) << 16),
                    u32::from(j[2]) | (u32::from(j[3]) << 16),
                    quantize_unorm16_to_unorm4x8(w),
                )
            }
            ExtraVertexAttr::TerrainMorph { joints, weights_u16 } => {
                let j = joints.get(idx).copied().unwrap_or([32_768, 65_535, 32_768, 0]);
                let w = weights_u16.get(idx).copied().unwrap_or([65_535, 65_535, 65_535, 0]);
                (
                    u32::from(j[0]) | (u32::from(j[1]) << 16),
                    u32::from(j[2]) | (u32::from(j[3]) << 16),
                    quantize_unorm16_to_unorm4x8(w),
                )
            }
            ExtraVertexAttr::Occlusion(occ_uv_bits) => {
                if let Some(&[ou, ov]) = occ_uv_bits.get(idx) {
                    (ou, ov, 0)
                } else {
                    (0, 0, 0)
                }
            }
            ExtraVertexAttr::None => (0, 0, 0),
        };
        out_vertices.push(NaniteClusterVertex {
            pos_u: [pos[0], pos[1], pos[2], uv[0]],
            normal_v: [nrm[0], nrm[1], nrm[2], uv[1]],
            color_skin: [rgba8, j01, j23, packed_w],
        });
    }
    if collect_skin {
        out_skin_bounds.push(SkinnedClusterBounds::from_cluster_vertices(
            &skin_pos, &skin_j, &skin_w,
        ));
    }

    let center = [
        f32::midpoint(bmin[0], bmax[0]),
        f32::midpoint(bmin[1], bmax[1]),
        f32::midpoint(bmin[2], bmax[2]),
    ];
    let mut radius_sq = 0.0_f32;
    for &gi in local_verts {
        let idx = usize::try_from(gi).unwrap_or(0);
        let p = positions.get(idx).copied().unwrap_or(center);
        let d = sub3(p, center);
        radius_sq = radius_sq.max(dot3(d, d));
        if is_terrain_morph {
            let cy = uvs.get(idx).map_or(p[1], |u| u[1]);
            let dc = sub3([p[0], cy, p[2]], center);
            radius_sq = radius_sq.max(dot3(dc, dc));
        }
    }
    let radius = radius_sq.sqrt().max(1.0e-4);

    // Conservative backface cone (meshopt convention).
    let mut face_normals: Vec<([f32; 3], [f32; 3])> = Vec::with_capacity(
        local_tris.len().saturating_mul(if is_terrain_morph { 2 } else { 1 }),
    );
    let mut axis_sum = [0.0_f32; 3];
    for &[li0, li1, li2] in local_tris {
        out_indices.extend_from_slice(&[li0, li1, li2]);
        let g0 = usize::try_from(local_verts[usize::try_from(li0).unwrap_or(0)]).unwrap_or(0);
        let g1 = usize::try_from(local_verts[usize::try_from(li1).unwrap_or(0)]).unwrap_or(0);
        let g2 = usize::try_from(local_verts[usize::try_from(li2).unwrap_or(0)]).unwrap_or(0);
        let p0 = positions[g0];
        let p1 = positions[g1];
        let p2 = positions[g2];
        let raw_n = cross3(sub3(p1, p0), sub3(p2, p0));
        let len = dot3(raw_n, raw_n).sqrt();
        if len > 1.0e-12 {
            let n = [raw_n[0] / len, raw_n[1] / len, raw_n[2] / len];
            axis_sum[0] += n[0];
            axis_sum[1] += n[1];
            axis_sum[2] += n[2];
            face_normals.push((n, p0));
        }
        if is_terrain_morph {
            let c0 = [p0[0], uvs.get(g0).map_or(p0[1], |u| u[1]), p0[2]];
            let c1 = [p1[0], uvs.get(g1).map_or(p1[1], |u| u[1]), p1[2]];
            let c2 = [p2[0], uvs.get(g2).map_or(p2[1], |u| u[1]), p2[2]];
            let raw_c = cross3(sub3(c1, c0), sub3(c2, c0));
            let clen = dot3(raw_c, raw_c).sqrt();
            if clen > 1.0e-12 {
                let nc = [raw_c[0] / clen, raw_c[1] / clen, raw_c[2] / clen];
                axis_sum[0] += nc[0];
                axis_sum[1] += nc[1];
                axis_sum[2] += nc[2];
                face_normals.push((nc, c0));
            }
        }
    }

    let axis_len = dot3(axis_sum, axis_sum).sqrt();
    let (cone_apex, cone_axis, cone_cutoff) = if axis_len > 1.0e-6 && !face_normals.is_empty() {
        let axis = [
            axis_sum[0] / axis_len,
            axis_sum[1] / axis_len,
            axis_sum[2] / axis_len,
        ];
        let mut min_dot = 1.0_f32;
        for &(n, _) in &face_normals {
            min_dot = min_dot.min(dot3(n, axis));
        }
        if min_dot <= 0.1 {
            (center, [0.0; 3], 1.0)
        } else {
            let mut max_apex_off = 0.0_f32;
            for &(n, p0) in &face_normals {
                let d_axis = dot3(n, axis).max(0.1);
                let off = dot3(sub3(center, p0), n) / d_axis;
                if off > max_apex_off {
                    max_apex_off = off;
                }
            }
            let apex = [
                center[0] - axis[0] * max_apex_off,
                center[1] - axis[1] * max_apex_off,
                center[2] - axis[2] * max_apex_off,
            ];
            let cutoff = (1.0 - min_dot * min_dot).max(0.0).sqrt().min(0.9999);
            (apex, axis, cutoff)
        }
    } else {
        (center, [0.0; 3], 1.0)
    };

    let tri_count = u16::try_from(local_tris.len()).unwrap_or(u16::MAX);
    let vert_count = u16::try_from(local_verts.len()).unwrap_or(u16::MAX);
    let sphere = [center[0], center[1], center[2], radius];

    out_clusters.push(GpuClusterRecord {
        bounds_center_radius: sphere,
        self_group_bounds_center_radius: sphere,
        parent_bounds_center_radius: sphere,
        cone_apex_self_error: [cone_apex[0], cone_apex[1], cone_apex[2], 0.0],
        cone_axis_cutoff: [cone_axis[0], cone_axis[1], cone_axis[2], cone_cutoff],
        parent_error: 1.0e32,
        page_id,
        child_group_id: INVALID_GPU_ID,
        material_id,
        vertex_offset: vert_offset,
        index_offset: idx_offset,
        tri_and_vert_count: GpuClusterRecord::pack_tri_vert_count(tri_count, vert_count),
        asset_and_mip: 0,
    });
}

/// Bridge between [`ClusterStreamPool`] and GPU Nanite residency / page-request buffers.
#[derive(Clone, Debug)]
pub struct NaniteStreamBridge {
    pool: ClusterStreamPool,
    assets: BTreeMap<u16, [u8; 32]>,
    default_page_bytes: u64,
}

impl NaniteStreamBridge {
    /// Wrap an existing [`ClusterStreamPool`].
    #[must_use]
    pub const fn new(pool: ClusterStreamPool) -> Self {
        Self {
            pool,
            assets: BTreeMap::new(),
            default_page_bytes: DEFAULT_STREAM_PAGE_BYTES,
        }
    }

    /// Map a 16-bit GPU `asset_id` (packed in `GpuClusterRecord::asset_and_mip >> 16`)
    /// to its 32-byte content hash in [`ClusterStreamPool`].
    pub fn register_asset(&mut self, gpu_asset_id: u16, asset_hash: [u8; 32]) {
        self.assets.insert(gpu_asset_id, asset_hash);
    }

    /// Borrow the underlying [`ClusterStreamPool`].
    #[must_use]
    pub const fn pool(&self) -> &ClusterStreamPool {
        &self.pool
    }

    /// Mutably borrow the underlying [`ClusterStreamPool`].
    pub fn pool_mut(&mut self) -> &mut ClusterStreamPool {
        &mut self.pool
    }

    /// Build the `(group_residency_offset, residency_words)` buffer for `cluster_cull.comp`
    /// binding 2. Unregistered assets default to resident (`1`) so static/runtime batches draw.
    #[must_use]
    pub fn build_residency_words(&self, clusters: &[GpuClusterRecord]) -> (u32, Vec<u32>) {
        let mut max_page = 0_u32;
        let mut max_group = 0_u32;
        for c in clusters {
            max_page = max_page.max(c.page_id);
            if c.child_group_id != INVALID_GPU_ID {
                max_group = max_group.max(c.child_group_id);
            }
        }
        let group_offset = max_page.saturating_add(1);
        let total = group_offset.saturating_add(max_group.saturating_add(1));
        let mut words = vec![1_u32; usize::try_from(total).unwrap_or(1)];

        for c in clusters {
            let gpu_asset_id = u16::try_from(c.asset_and_mip >> 16).unwrap_or(0);
            let Some(&asset_id) = self.assets.get(&gpu_asset_id) else {
                continue;
            };
            if let Some(slot) = words.get_mut(usize::try_from(c.page_id).unwrap_or(usize::MAX)) {
                *slot = u32::from(self.pool.is_page_resident(PageKey {
                    asset_id,
                    page_id: c.page_id,
                }));
            }
            if c.child_group_id != INVALID_GPU_ID {
                let g_idx = group_offset.saturating_add(c.child_group_id);
                if let Some(slot) = words.get_mut(usize::try_from(g_idx).unwrap_or(usize::MAX)) {
                    *slot = u32::from(self.pool.is_group_ready(asset_id, c.child_group_id));
                }
            }
        }

        (group_offset, words)
    }

    /// Forward post-fence GPU [`GpuPageRequest`] feedback into [`ClusterStreamPool::submit_feedback`].
    pub fn apply_gpu_requests(&mut self, frame: u64, requests: &[GpuPageRequest]) {
        if requests.is_empty() {
            return;
        }
        let mut converted = Vec::with_capacity(requests.len());
        for req in requests {
            let gpu_asset_id = u16::try_from(req.asset_id & 0xFFFF).unwrap_or(0);
            let Some(&asset_id) = self.assets.get(&gpu_asset_id) else {
                continue;
            };
            converted.push(PageRequest {
                key: PageKey {
                    asset_id,
                    page_id: req.page_id,
                },
                group_id: req.page_id,
                priority: req.priority,
                byte_size: self.default_page_bytes,
            });
        }
        if !converted.is_empty() {
            self.pool.submit_feedback(frame, &converted);
        }
    }
}

fn expand_bits10(v: u32) -> u32 {
    let mut x = v & 0x3FF;
    x = (x | (x << 16)) & 0x0300_00FF;
    x = (x | (x << 8)) & 0x0300_F00F;
    x = (x | (x << 4)) & 0x030C_30C3;
    x = (x | (x << 2)) & 0x0924_9249;
    x
}

fn morton30(nx: f32, ny: f32, nz: f32) -> u32 {
    let q = |v: f32| -> u32 {
        let i = floor_i32(f64::from(v.clamp(0.0, 1.0) * 1023.0)).clamp(0, 1023);
        u32::try_from(i).unwrap_or(0)
    };
    expand_bits10(q(nx)) | (expand_bits10(q(ny)) << 1) | (expand_bits10(q(nz)) << 2)
}

fn pack_rgb_u8(rgb: [f32; 3]) -> u32 {
    let ch = |v: f32| -> u32 {
        let i = floor_i32(f64::from(v.clamp(0.0, 1.0) * 255.0 + 0.5)).clamp(0, 255);
        u32::try_from(i).unwrap_or(0)
    };
    ch(rgb[0]) | (ch(rgb[1]) << 8) | (ch(rgb[2]) << 16) | (255 << 24)
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3]) -> [f32; 3] {
    let len = dot3(v, v).sqrt();
    if len > 1.0e-8 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu_scene::{GpuInstanceRecord, PipelineBin};
    use genos_load::{ClusterStreamBudget, GroupDeps};

    fn make_grid(nx: u32, nz: u32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
        let mut pos = Vec::new();
        let mut nrm = Vec::new();
        let mut uvs = Vec::new();
        let mut idx = Vec::new();
        let sx = f32::from(u16::try_from(nx).unwrap_or(1));
        let sz = f32::from(u16::try_from(nz).unwrap_or(1));
        for z in 0..=nz {
            for x in 0..=nx {
                let fx = f32::from(u16::try_from(x).unwrap_or(0));
                let fz = f32::from(u16::try_from(z).unwrap_or(0));
                pos.push([fx * 0.25, 0.0, fz * 0.25]);
                nrm.push([0.0, 1.0, 0.0]);
                uvs.push([fx / sx, fz / sz]);
            }
        }
        let stride = nx + 1;
        for z in 0..nz {
            for x in 0..nx {
                let i0 = z * stride + x;
                let i1 = i0 + 1;
                let i2 = (z + 1) * stride + x;
                let i3 = i2 + 1;
                idx.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
            }
        }
        (pos, nrm, uvs, idx)
    }

    #[test]
    fn runtime_clusters_conserve_thousand_triangles_and_obey_limits() {
        // 25 x 20 quads = 1,000 triangles.
        let (pos, nrm, uvs, idx) = make_grid(25, 20);
        let expected_tris = idx.len() / 3;
        assert_eq!(expected_tris, 1000);

        let (clusters, verts, out_idx) =
            build_runtime_clusters(&pos, &nrm, &uvs, &[], &idx, 3, 2);
        assert!(clusters.len() >= 8, "expected at least 8 clusters for 1000 tris");

        let mut total_tris = 0_u32;
        for rec in &clusters {
            let tc = rec.triangle_count();
            let vc = rec.vertex_count();
            assert!(tc > 0 && tc <= 128, "triangle count {tc} out of 1..=128");
            assert!(vc > 0 && vc <= 128, "vertex count {vc} out of 1..=128");
            assert_eq!(rec.material_id, 3);
            assert_eq!(rec.page_id, 2);
            assert_eq!(rec.child_group_id, INVALID_GPU_ID);
            assert!(
                rec.bounds_center_radius.iter().all(|v| v.is_finite())
                    && rec.bounds_center_radius[3] > 0.0,
                "invalid bounding sphere: {:?}",
                rec.bounds_center_radius
            );

            let v_off = usize::try_from(rec.vertex_offset).unwrap_or(usize::MAX);
            let i_off = usize::try_from(rec.index_offset).unwrap_or(usize::MAX);
            let i_len = usize::try_from(tc * 3).unwrap_or(0);
            assert!(v_off + usize::try_from(vc).unwrap_or(0) <= verts.len());
            assert!(i_off + i_len <= out_idx.len());
            for &li in &out_idx[i_off..i_off + i_len] {
                assert!(li < vc, "local index {li} >= vertex_count {vc}");
            }
            total_tris = total_tris.saturating_add(tc);
        }
        assert_eq!(usize::try_from(total_tris).unwrap_or(0), expected_tris);
    }

    #[test]
    fn runtime_clusters_weld_unindexed_soup_to_full_density() {
        // Unindexed 16x16 quad grid = 512 tris = 1536 unwelded corners.
        // Without welding, 128v/3 = 42 tris/cluster -> 13 clusters & 1536 verts.
        // With welding, shared corners reuse indices -> <= 5 clusters & <= 420 verts.
        let (pos, nrm, uvs, idx) = make_grid(16, 16);
        let mut soup_pos = Vec::with_capacity(idx.len());
        let mut soup_nrm = Vec::with_capacity(idx.len());
        let mut soup_uvs = Vec::with_capacity(idx.len());
        for &i in &idx {
            let u = usize::try_from(i).unwrap_or(0);
            soup_pos.push(pos[u]);
            soup_nrm.push(nrm[u]);
            soup_uvs.push(uvs[u]);
        }
        let (clusters, verts, out_idx) =
            build_runtime_clusters(&soup_pos, &soup_nrm, &soup_uvs, &[], &[], 0, 0);
        assert!(clusters.len() <= 5, "expected welded <= 5 clusters, got {}", clusters.len());
        assert!(verts.len() <= 420, "expected welded <= 420 verts, got {}", verts.len());
        assert_eq!(out_idx.len(), idx.len());
    }

    #[test]
    fn scene_pack_merges_multiple_heterogeneous_batches_with_rebased_offsets() {
        let (p0, n0, u0, i0) = make_grid(4, 4);
        let (c0, v0, idx0) = build_runtime_clusters(&p0, &n0, &u0, &[], &i0, 0, 0);
        let (p1, n1, u1, i1) = make_grid(6, 6);
        let (c1, v1, idx1) = build_runtime_clusters(&p1, &n1, &u1, &[], &i1, 0, 0);

        let inst0 = vec![
            GpuInstanceRecord::new(
                [0, 0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0,
                PipelineBin::Opaque, true, false, 0, 0, 1.0, 1, 0,
            ),
            GpuInstanceRecord::new(
                [0, 0], [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0,
                PipelineBin::Opaque, true, false, 0, 0, 1.0, 1, 0,
            ),
        ];
        let mat0 = NaniteMaterialDesc {
            base_color_factor: [1.0, 0.2, 0.2, 0.0],
            ..NaniteMaterialDesc::default()
        };
        let mat1 = NaniteMaterialDesc {
            base_color_factor: [0.2, 0.4, 1.0, 0.0],
            ..NaniteMaterialDesc::default()
        };

        let batch0 = NaniteBatch {
            clusters: c0.clone(),
            vertices: v0.clone(),
            indices: idx0.clone(),
            materials: vec![mat0],
            instances: inst0,
            lod_error_px: 1.5,
            sw_raster_tri_px: 1.0e9,
            ..NaniteBatch::default()
        };
        let batch1 = NaniteBatch {
            clusters: c1.clone(),
            vertices: v1.clone(),
            indices: idx1.clone(),
            materials: vec![mat1],
            transforms: vec![GpuInstanceTransform::from_matrix(
                [
                    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -3.0, 1.0, -4.0,
                    1.0,
                ],
                77,
                true,
            )],
            lod_error_px: 0.5,
            sw_raster_tri_px: 16.0,
            ..NaniteBatch::default()
        };

        let pack = NaniteScenePack::from_batches(&[batch0, batch1]);
        assert_eq!(pack.clusters.len(), c0.len() + c1.len());
        assert_eq!(pack.vertices.len(), v0.len() + v1.len());
        assert_eq!(pack.indices.len(), idx0.len() + idx1.len());
        assert_eq!(pack.instances.len(), 3);
        assert_eq!(pack.materials.len(), 2);
        assert_eq!(pack.candidates.len(), 2 * c0.len() + c1.len());
        assert!((pack.lod_error_px - 0.5).abs() < 1.0e-6);
        assert!((pack.sw_raster_tri_px - 16.0).abs() < 1.0e-6);

        let second_cluster = &pack.clusters[c0.len()];
        assert_eq!(second_cluster.vertex_offset, u32::try_from(v0.len()).unwrap_or(0));
        assert_eq!(second_cluster.index_offset, u32::try_from(idx0.len()).unwrap_or(0));
        assert_eq!(second_cluster.material_id, 1);
        assert_eq!(second_cluster.page_id, 1);
    }

    #[test]
    fn stream_bridge_maps_residency_and_feedback() {
        let mut pool = ClusterStreamPool::new(ClusterStreamBudget::default());
        let hash = [0x5A_u8; 32];
        let _gen = pool.admit_asset(
            hash,
            0,
            1024,
            vec![GroupDeps {
                group_id: 1,
                parent_group_id: Some(0),
                required_pages: vec![1],
            }],
        );
        let mut bridge = NaniteStreamBridge::new(pool);
        bridge.register_asset(0, hash);

        let (mut c0, _, _) = build_runtime_clusters(
            &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            &[],
            &[],
            &[],
            &[0, 1, 2],
            0,
            0,
        );
        let mut c1 = c0[0];
        c1.page_id = 1;
        c0[0].child_group_id = 1;
        c0.push(c1);

        let (group_off, words) = bridge.build_residency_words(&c0);
        assert_eq!(group_off, 2);
        assert_eq!(words[0], 1, "root page 0 must be resident");
        assert_eq!(words[1], 0, "unloaded stream page 1 must not be resident");
        assert_eq!(words[usize::try_from(group_off + 1).unwrap_or(0)], 0, "child group 1 not ready");

        bridge.apply_gpu_requests(
            1,
            &[GpuPageRequest {
                asset_id: 0,
                page_id: 1,
                priority: 12.0,
                flags: 0,
            }],
        );
        let tasks = bridge.pool_mut().schedule_uploads(1);
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].key.page_id, 1);
    }
}
