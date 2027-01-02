//! Offline Nanite Cluster DAG builder using `meshopt`.
//!
//! For each mesh primitive:
//! 1. Optimizes vertex cache and overdraw.
//! 2. Partitions into leaf clusters (`meshopt::build_meshlets`).
//! 3. Bottom-up groups 4–8 spatially adjacent clusters, locks group-external
//!    boundary vertices, simplifies by ~50% with attribute preservation
//!    (`meshopt::simplify_with_attributes_and_locks_decoder` or bounded
//!    contractions at rigid hard edges when meshopt stalls), enforces
//!    monotonic parent error (`parent_error = max(child_errors) + group_error`),
//!    and re-partitions into parent clusters until a root remains.
//! 4. Quantizes all vertex positions on one mesh-wide uniform grid so shared
//!    borders across mixed DAG levels match bit-for-bit.
//! 5. Packs root clusters into `root_page` and finer clusters into streamable
//!    [`ClusterPage`]s with SHA-256 content hashes.

mod caps;
mod hard_surface;
mod thin_boxes;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use genos_load::{
    BackfaceCone, BoundingSphere, ClusterDag, ClusterGroup, ClusterHeader, ClusterLimits,
    ClusterPage, GltfMesh, Primitive, Sha256,
};

/// Target byte budget per streamable cluster page (64 KiB).
pub const STREAM_PAGE_TARGET_BYTES: usize = 64 * 1024;

const CLUSTER_DAG_ALGO_VERSION: u32 = 8;
const GROUP_MIN: usize = 4;
const GROUP_MAX: usize = 8;
const MAX_MIP_LEVELS: u16 = 32;
const CONE_WEIGHT: f32 = 0.25;
const SIMPLIFY_MAX_ERROR_RADIUS_RATIO: f32 = 0.25;
const OVERDRAW_THRESHOLD: f32 = 1.05;
const ATTR_WEIGHTS: [f32; 5] = [0.5, 0.5, 0.5, 1.0, 1.0];
const NONE_INDEX: u32 = u32::MAX;

pub(crate) fn stamp_settings(hasher: &mut Sha256) {
    let default_limits = ClusterLimits::default();
    hasher.update(&CLUSTER_DAG_ALGO_VERSION.to_le_bytes());
    hasher.update(&default_limits.max_vertices.to_le_bytes());
    hasher.update(&default_limits.max_triangles.to_le_bytes());
    hasher.update(&(u32::try_from(GROUP_MIN).unwrap_or(4)).to_le_bytes());
    hasher.update(&(u32::try_from(GROUP_MAX).unwrap_or(8)).to_le_bytes());
    hasher.update(&(u32::try_from(STREAM_PAGE_TARGET_BYTES).unwrap_or(65_536)).to_le_bytes());
}

struct BuildCluster {
    id: u32,
    group_id: u32,
    mip_level: u16,
    material_index: u32,
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
    bounds: BoundingSphere,
    self_group_bounds: BoundingSphere,
    cone: BackfaceCone,
    self_error: f32,
    parent_error: f32,
    parent_bounds: BoundingSphere,
    is_leaf: bool,
    child_group_id: Option<u32>,
}

/// Build an offline Nanite Cluster DAG for `mesh` under the given `limits`.
#[must_use]
pub fn build_cluster_dag(mesh: &GltfMesh, limits: ClusterLimits) -> ClusterDag {
    let (quant_origin, quant_step) = compute_quant_grid(mesh);
    let max_verts = usize::try_from(limits.max_vertices)
        .unwrap_or(64)
        .clamp(3, 256);
    let max_tris = (usize::try_from(limits.max_triangles)
        .unwrap_or(64)
        .clamp(4, 512))
        & !3;

    let mut all_clusters: Vec<BuildCluster> = Vec::new();
    let mut material_buckets: BTreeMap<u32, Vec<usize>> = BTreeMap::new();

    for prim in &mesh.primitives {
        let mat_idx = prim
            .material
            .and_then(|m| u32::try_from(m).ok())
            .unwrap_or(NONE_INDEX);
        let leaves = build_leaf_clusters(prim, mat_idx, max_verts, max_tris);
        let bucket = material_buckets.entry(mat_idx).or_default();
        for mut cluster in leaves {
            let idx = all_clusters.len();
            cluster.id = u32::try_from(idx).unwrap_or(u32::MAX);
            all_clusters.push(cluster);
            bucket.push(idx);
        }
    }

    let mut groups: Vec<ClusterGroup> = Vec::new();
    let rigid = mesh
        .primitives
        .iter()
        .all(|p| p.joints.is_empty() && p.weights.is_empty());
    for (&mat_idx, leaf_indices) in &material_buckets {
        build_dag_levels(
            leaf_indices,
            rigid,
            mat_idx,
            quant_origin,
            quant_step,
            max_verts,
            max_tris,
            &mut all_clusters,
            &mut groups,
        );
    }

    pack_pages(
        limits,
        quant_origin,
        quant_step,
        &all_clusters,
        &mut groups,
    )
}

/// Build an offline Nanite Cluster DAG for a single [`Primitive`] with
/// local `material_index = 0` so per-primitive sidecar `.gcook` v3 DAGs bind
/// 1:1 to `World::objects` draws.
#[must_use]
pub fn build_primitive_cluster_dag(prim: &Primitive, limits: ClusterLimits) -> ClusterDag {
    let mut one = prim.clone();
    one.material = Some(0);
    let mesh = GltfMesh {
        name: None,
        primitives: vec![one],
    };
    build_cluster_dag(&mesh, limits)
}

fn compute_quant_grid(mesh: &GltfMesh) -> ([f32; 3], f32) {
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for prim in &mesh.primitives {
        for p in &prim.positions {
            if p.iter().all(|v| v.is_finite()) {
                any = true;
                for axis in 0..3 {
                    min_p[axis] = min_p[axis].min(p[axis]);
                    max_p[axis] = max_p[axis].max(p[axis]);
                }
            }
        }
    }
    if !any {
        return ([0.0; 3], 1.0 / 65_536.0);
    }
    let extent = (max_p[0] - min_p[0])
        .max(max_p[1] - min_p[1])
        .max(max_p[2] - min_p[2])
        .max(1.0e-4);
    // Cap quantization step at <= 1 mm so multi-kilometre world primitives stay crisp,
    // while keeping grid coordinates inside exact f32 integer range (< 2^24).
    let step = (extent / 65_536.0)
        .min(1.0 / 1024.0)
        .max(extent / 16_777_216.0)
        .max(1.0 / 65_536.0);
    (min_p, step)
}

fn build_leaf_clusters(
    prim: &Primitive,
    material_index: u32,
    max_verts: usize,
    max_tris: usize,
) -> Vec<BuildCluster> {
    if prim.positions.is_empty() || prim.indices.len() < 3 {
        return Vec::new();
    }
    let vert_count = prim.positions.len();
    let mut raw_indices = Vec::with_capacity(prim.indices.len());
    for tri in prim.indices.as_chunks::<3>().0 {
        let a = usize::try_from(tri[0]).unwrap_or(usize::MAX);
        let b = usize::try_from(tri[1]).unwrap_or(usize::MAX);
        let c = usize::try_from(tri[2]).unwrap_or(usize::MAX);
        if a < vert_count && b < vert_count && c < vert_count {
            raw_indices.extend_from_slice(tri);
        }
    }
    if raw_indices.len() < 3 {
        return Vec::new();
    }

    let normals_raw = padded_normals(prim, &raw_indices, vert_count);
    let uvs_raw = padded_uvs(prim, vert_count);

    // Weld identical `(position, normal, uv)` vertices before meshlet packing so
    // un-indexed triangle-soup glTFs reach full 128-triangle cluster density (~3x fewer clusters).
    let (positions, normals, uvs, welded_indices) =
        weld_primitive(&prim.positions, &normals_raw, &uvs_raw, &raw_indices);

    let mut indices = meshopt::optimize_vertex_cache(&welded_indices, positions.len());
    meshopt::optimize_overdraw_in_place_decoder(&mut indices, &positions, OVERDRAW_THRESHOLD);

    partition_into_clusters(
        &positions,
        &normals,
        &uvs,
        &indices,
        material_index,
        0,
        0.0,
        true,
        None,
        max_verts,
        max_tris,
    )
}

#[inline]
fn f32_weld_bits(v: f32) -> u32 {
    if v == 0.0 { 0 } else { v.to_bits() }
}

type WeldedPrim = (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>);

fn weld_primitive(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
) -> WeldedPrim {
    let mut map: HashMap<[u32; 8], u32> = HashMap::with_capacity(positions.len().min(indices.len()) / 2 + 16);
    let mut out_pos = Vec::with_capacity(positions.len().min(indices.len()));
    let mut out_nrm = Vec::with_capacity(positions.len().min(indices.len()));
    let mut out_uv = Vec::with_capacity(positions.len().min(indices.len()));
    let mut out_idx = Vec::with_capacity(indices.len());
    for &raw_i in indices {
        let i = usize::try_from(raw_i).unwrap_or(0);
        let p = positions[i];
        let n = normals[i];
        let uv = uvs[i];
        let key = [
            f32_weld_bits(p[0]),
            f32_weld_bits(p[1]),
            f32_weld_bits(p[2]),
            f32_weld_bits(n[0]),
            f32_weld_bits(n[1]),
            f32_weld_bits(n[2]),
            f32_weld_bits(uv[0]),
            f32_weld_bits(uv[1]),
        ];
        let mapped = *map.entry(key).or_insert_with(|| {
            let next = u32::try_from(out_pos.len()).unwrap_or(u32::MAX);
            out_pos.push(p);
            out_nrm.push(n);
            out_uv.push(uv);
            next
        });
        out_idx.push(mapped);
    }
    (out_pos, out_nrm, out_uv, out_idx)
}

fn padded_normals(prim: &Primitive, indices: &[u32], vert_count: usize) -> Vec<[f32; 3]> {
    if prim.normals.len() >= vert_count {
        return prim.normals[..vert_count].to_vec();
    }
    let mut acc = vec![[0.0_f32; 3]; vert_count];
    for tri in indices.as_chunks::<3>().0 {
        let a = usize::try_from(tri[0]).unwrap_or(0);
        let b = usize::try_from(tri[1]).unwrap_or(0);
        let c = usize::try_from(tri[2]).unwrap_or(0);
        let pa = prim.positions[a];
        let pb = prim.positions[b];
        let pc = prim.positions[c];
        let ab = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
        let ac = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
        let n = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        for idx in [a, b, c] {
            acc[idx][0] += n[0];
            acc[idx][1] += n[1];
            acc[idx][2] += n[2];
        }
    }
    let mut out = Vec::with_capacity(vert_count);
    for (i, sum) in acc.into_iter().enumerate() {
        if let Some(&n) = prim.normals.get(i) {
            out.push(n);
            continue;
        }
        let len = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt();
        if len > 1.0e-8 {
            out.push([sum[0] / len, sum[1] / len, sum[2] / len]);
        } else {
            out.push([0.0, 1.0, 0.0]);
        }
    }
    out
}

fn padded_uvs(prim: &Primitive, vert_count: usize) -> Vec<[f32; 2]> {
    let mut out = Vec::with_capacity(vert_count);
    for i in 0..vert_count {
        out.push(prim.texcoords.get(i).copied().unwrap_or([-1.0, -1.0]));
    }
    out
}

const MESHLET_CHUNK_TRIS: usize = 32_768;

#[allow(clippy::too_many_arguments)]
fn partition_into_clusters(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
    material_index: u32,
    mip_level: u16,
    self_error: f32,
    is_leaf: bool,
    child_group_id: Option<u32>,
    max_verts: usize,
    max_tris: usize,
) -> Vec<BuildCluster> {
    let tri_count = indices.len() / 3;
    if positions.is_empty() || tri_count == 0 {
        return Vec::new();
    }
    if tri_count <= MESHLET_CHUNK_TRIS * 2 {
        return partition_chunk(
            positions,
            normals,
            uvs,
            indices,
            material_index,
            mip_level,
            self_error,
            is_leaf,
            child_group_id,
            max_verts,
            max_tris,
        );
    }

    // Spatially sort giant primitives (>65K triangles, e.g. multi-km forest canopies)
    // into 32K-triangle Morton chunks so `meshopt::build_meshlets` stays O(N) with
    // small working buffers while preserving spatial cluster locality.
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for p in positions {
        for axis in 0..3 {
            min_p[axis] = min_p[axis].min(p[axis]);
            max_p[axis] = max_p[axis].max(p[axis]);
        }
    }
    let mut sorted_tris: Vec<(u32, u32, [u32; 3])> = Vec::with_capacity(tri_count);
    for (ti, tri) in indices.as_chunks::<3>().0.iter().enumerate() {
        let a = positions[usize::try_from(tri[0]).unwrap_or(0)];
        let b = positions[usize::try_from(tri[1]).unwrap_or(0)];
        let c = positions[usize::try_from(tri[2]).unwrap_or(0)];
        let centroid = [
            (a[0] + b[0] + c[0]) * (1.0 / 3.0),
            (a[1] + b[1] + c[1]) * (1.0 / 3.0),
            (a[2] + b[2] + c[2]) * (1.0 / 3.0),
        ];
        let code = morton3d_10bit(centroid, min_p, max_p);
        sorted_tris.push((code, u32::try_from(ti).unwrap_or(0), *tri));
    }
    sorted_tris.sort_unstable_by_key(|&(code, ti, _)| (code, ti));

    let mut out = Vec::with_capacity(tri_count / max_tris.max(1) + 16);
    let mut remap: HashMap<u32, u32> = HashMap::with_capacity(MESHLET_CHUNK_TRIS * 2);
    let mut c_pos: Vec<[f32; 3]> = Vec::with_capacity(MESHLET_CHUNK_TRIS * 2);
    let mut c_nrm: Vec<[f32; 3]> = Vec::with_capacity(MESHLET_CHUNK_TRIS * 2);
    let mut c_uv: Vec<[f32; 2]> = Vec::with_capacity(MESHLET_CHUNK_TRIS * 2);
    let mut c_idx: Vec<u32> = Vec::with_capacity(MESHLET_CHUNK_TRIS * 3);

    for chunk in sorted_tris.chunks(MESHLET_CHUNK_TRIS) {
        remap.clear();
        c_pos.clear();
        c_nrm.clear();
        c_uv.clear();
        c_idx.clear();
        for &(_, _, tri) in chunk {
            for vi in tri {
                let local = *remap.entry(vi).or_insert_with(|| {
                    let next = u32::try_from(c_pos.len()).unwrap_or(u32::MAX);
                    let src = usize::try_from(vi).unwrap_or(0);
                    c_pos.push(positions[src]);
                    c_nrm.push(normals.get(src).copied().unwrap_or([0.0, 1.0, 0.0]));
                    c_uv.push(uvs.get(src).copied().unwrap_or([-1.0, -1.0]));
                    next
                });
                c_idx.push(local);
            }
        }
        out.extend(partition_chunk(
            &c_pos,
            &c_nrm,
            &c_uv,
            &c_idx,
            material_index,
            mip_level,
            self_error,
            is_leaf,
            child_group_id,
            max_verts,
            max_tris,
        ));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn partition_chunk(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    uvs: &[[f32; 2]],
    indices: &[u32],
    material_index: u32,
    mip_level: u16,
    self_error: f32,
    is_leaf: bool,
    child_group_id: Option<u32>,
    max_verts: usize,
    max_tris: usize,
) -> Vec<BuildCluster> {
    if positions.is_empty() || indices.len() < 3 {
        return Vec::new();
    }
    let Ok(adapter) = meshopt::VertexDataAdapter::new(
        meshopt::typed_to_bytes(positions),
        std::mem::size_of::<[f32; 3]>(),
        0,
    ) else {
        return Vec::new();
    };
    let meshlets = meshopt::build_meshlets(indices, &adapter, max_verts, max_tris, CONE_WEIGHT);
    let mut out = Vec::with_capacity(meshlets.len());
    for meshlet in meshlets.iter() {
        let mb = meshopt::compute_meshlet_bounds_decoder(meshlet, positions);
        let bounds = BoundingSphere {
            center: mb.center,
            radius: mb.radius.max(0.0),
        };
        let cone = BackfaceCone {
            apex: mb.cone_apex,
            axis: mb.cone_axis,
            cutoff: mb.cone_cutoff,
        };
        let mut c_pos = Vec::with_capacity(meshlet.vertices.len());
        let mut c_norm = Vec::with_capacity(meshlet.vertices.len());
        let mut c_uv = Vec::with_capacity(meshlet.vertices.len());
        for &vi in meshlet.vertices {
            let idx = usize::try_from(vi).unwrap_or(0);
            c_pos.push(positions.get(idx).copied().unwrap_or([0.0; 3]));
            c_norm.push(normals.get(idx).copied().unwrap_or([0.0, 1.0, 0.0]));
            c_uv.push(uvs.get(idx).copied().unwrap_or([0.0, 0.0]));
        }
        let c_idx: Vec<u32> = meshlet.triangles.iter().copied().map(u32::from).collect();
        out.push(BuildCluster {
            id: 0,
            group_id: NONE_INDEX,
            mip_level,
            material_index,
            positions: c_pos,
            normals: c_norm,
            uvs: c_uv,
            indices: c_idx,
            bounds,
            self_group_bounds: bounds,
            cone,
            self_error,
            parent_error: f32::INFINITY,
            parent_bounds: bounds,
            is_leaf,
            child_group_id,
        });
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_dag_levels(
    leaf_indices: &[usize],
    rigid: bool,
    material_index: u32,
    quant_origin: [f32; 3],
    quant_step: f32,
    max_verts: usize,
    max_tris: usize,
    all_clusters: &mut Vec<BuildCluster>,
    groups: &mut Vec<ClusterGroup>,
) {
    let mut active = leaf_indices.to_vec();
    let mut terminal = Vec::new();
    let mut force_single_group = false;

    for mip_level in 1..=MAX_MIP_LEVELS {
        if active.is_empty() || (active.len() == 1 && (!rigid || mip_level > 1)) {
            break;
        }
        let pos_map = build_position_map(&active, &terminal, all_clusters, quant_origin, quant_step);
        let partitions = if force_single_group || active.len() <= GROUP_MAX {
            vec![active.clone()]
        } else {
            partition_adjacent_groups(&active, &pos_map, all_clusters)
        };

        let mut next_active = Vec::new();
        for g_clusters in partitions {
            let simplified = simplify_group(
                &g_clusters,
                rigid,
                &pos_map,
                material_index,
                mip_level,
                quant_origin,
                quant_step,
                max_verts,
                max_tris,
                force_single_group,
                all_clusters,
                groups,
            );
            match simplified {
                Some((ParentCut::Root, ids)) => terminal.extend(ids),
                Some((ParentCut::Refinable, ids)) => next_active.extend(ids),
                None => next_active.extend(g_clusters),
            }
        }

        if next_active.len() >= active.len() {
            if !force_single_group && active.len() > 1 && active.len() <= GROUP_MAX * 2 {
                force_single_group = true;
                active = next_active;
                continue;
            }
            break;
        }
        force_single_group = false;
        active = next_active;
    }
}

const MAX_POS_OWNERS: usize = 65;

fn build_position_map(
    active: &[usize],
    terminal: &[usize],
    all_clusters: &[BuildCluster],
    quant_origin: [f32; 3],
    quant_step: f32,
) -> HashMap<[i32; 3], Vec<usize>> {
    let mut pos_map: HashMap<[i32; 3], Vec<usize>> = HashMap::with_capacity(active.len().saturating_mul(16));
    let mut seen: HashSet<[i32; 3]> = HashSet::with_capacity(128);
    for &ci in active.iter().chain(terminal) {
        seen.clear();
        for &p in &all_clusters[ci].positions {
            let q = quantize_pos(p, quant_origin, quant_step);
            if seen.insert(q) {
                let owners = pos_map.entry(q).or_default();
                if owners.len() < MAX_POS_OWNERS {
                    owners.push(ci);
                }
            }
        }
    }
    pos_map
}

fn partition_adjacent_groups(
    active: &[usize],
    pos_map: &HashMap<[i32; 3], Vec<usize>>,
    all_clusters: &[BuildCluster],
) -> Vec<Vec<usize>> {
    let mut adj: BTreeMap<usize, BTreeMap<usize, usize>> = BTreeMap::new();
    for &ci in active {
        adj.entry(ci).or_default();
    }
    for shared in pos_map.values() {
        if shared.len() < 2 || shared.len() >= MAX_POS_OWNERS {
            continue;
        }
        for i in 0..shared.len() {
            for j in (i + 1)..shared.len() {
                let a = shared[i];
                let b = shared[j];
                *adj.entry(a).or_default().entry(b).or_insert(0) += 1;
                *adj.entry(b).or_default().entry(a).or_insert(0) += 1;
            }
        }
    }

    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for &ci in active {
        let c = all_clusters[ci].bounds.center;
        for axis in 0..3 {
            min_p[axis] = min_p[axis].min(c[axis]);
            max_p[axis] = max_p[axis].max(c[axis]);
        }
    }

    let mut morton_of: BTreeMap<usize, u32> = BTreeMap::new();
    let mut unassigned: BTreeSet<(u32, usize)> = BTreeSet::new();
    for &ci in active {
        let code = morton3d_10bit(all_clusters[ci].bounds.center, min_p, max_p);
        morton_of.insert(ci, code);
        unassigned.insert((code, ci));
    }

    let mut groups: Vec<Vec<usize>> = Vec::new();

    while let Some((seed_morton, seed)) = unassigned.pop_first() {
        let mut group = Vec::with_capacity(GROUP_MAX);
        let mut frontier: BTreeMap<usize, usize> = BTreeMap::new();
        let mut sum_center = [0.0_f32; 3];
        let mut last_key = (seed_morton, seed);

        add_member_to_group(
            seed,
            &mut group,
            &mut sum_center,
            &unassigned,
            &mut frontier,
            &adj,
            &morton_of,
            all_clusters,
        );

        while group.len() < GROUP_MAX && !unassigned.is_empty() {
            let inv_len = 1.0 / f32::from(u16::try_from(group.len()).unwrap_or(1));
            let group_center = [
                sum_center[0] * inv_len,
                sum_center[1] * inv_len,
                sum_center[2] * inv_len,
            ];

            let chosen = if let Some((best_id, _)) = pick_best_from_frontier(
                &frontier,
                group_center,
                all_clusters,
            ) {
                Some(best_id)
            } else if group.len() < GROUP_MIN {
                pick_morton_neighbor(&unassigned, last_key, group_center, all_clusters)
            } else {
                None
            };

            let Some(best_id) = chosen else {
                break;
            };
            let best_morton = morton_of.get(&best_id).copied().unwrap_or(0);
            unassigned.remove(&(best_morton, best_id));
            frontier.remove(&best_id);
            last_key = (best_morton, best_id);

            add_member_to_group(
                best_id,
                &mut group,
                &mut sum_center,
                &unassigned,
                &mut frontier,
                &adj,
                &morton_of,
                all_clusters,
            );
        }
        groups.push(group);
    }

    merge_small_groups(&mut groups, all_clusters);
    groups
}

#[allow(clippy::too_many_arguments)]
fn add_member_to_group(
    member: usize,
    group: &mut Vec<usize>,
    sum_center: &mut [f32; 3],
    unassigned: &BTreeSet<(u32, usize)>,
    frontier: &mut BTreeMap<usize, usize>,
    adj: &BTreeMap<usize, BTreeMap<usize, usize>>,
    morton_of: &BTreeMap<usize, u32>,
    all_clusters: &[BuildCluster],
) {
    group.push(member);
    let c = all_clusters[member].bounds.center;
    sum_center[0] += c[0];
    sum_center[1] += c[1];
    sum_center[2] += c[2];
    if let Some(neighbors) = adj.get(&member) {
        for (&nbr, &w) in neighbors {
            let nbr_morton = morton_of.get(&nbr).copied().unwrap_or(0);
            if unassigned.contains(&(nbr_morton, nbr)) {
                *frontier.entry(nbr).or_insert(0) += w;
            }
        }
    }
}

fn pick_best_from_frontier(
    frontier: &BTreeMap<usize, usize>,
    group_center: [f32; 3],
    all_clusters: &[BuildCluster],
) -> Option<(usize, usize)> {
    let mut best: Option<(usize, f32, usize)> = None;
    for (&cand, &weight) in frontier {
        let dist = dist_sq(all_clusters[cand].bounds.center, group_center);
        let better = match best {
            None => true,
            Some((bw, bd, bi)) => {
                weight > bw
                    || (weight == bw && dist < bd)
                    || (weight == bw && (dist - bd).abs() <= f32::EPSILON && cand < bi)
            }
        };
        if better {
            best = Some((weight, dist, cand));
        }
    }
    best.map(|(w, _, id)| (id, w))
}

fn pick_morton_neighbor(
    unassigned: &BTreeSet<(u32, usize)>,
    anchor: (u32, usize),
    group_center: [f32; 3],
    all_clusters: &[BuildCluster],
) -> Option<usize> {
    let next = unassigned.range(anchor..).next().copied();
    let prev = unassigned.range(..anchor).next_back().copied();
    match (prev, next) {
        (Some((_, p)), Some((_, n))) => {
            let dp = dist_sq(all_clusters[p].bounds.center, group_center);
            let dn = dist_sq(all_clusters[n].bounds.center, group_center);
            if dp < dn || ((dp - dn).abs() <= f32::EPSILON && p < n) {
                Some(p)
            } else {
                Some(n)
            }
        }
        (Some((_, p)), None) => Some(p),
        (None, Some((_, n))) => Some(n),
        (None, None) => None,
    }
}

fn merge_small_groups(groups: &mut Vec<Vec<usize>>, all_clusters: &[BuildCluster]) {
    while groups.len() > 1 {
        let Some(small_idx) = groups.iter().position(|g| g.len() < GROUP_MIN) else {
            break;
        };
        let small = groups.remove(small_idx);
        let small_center = average_center(&small, all_clusters);
        let mut best_target = 0usize;
        let mut best_dist = f32::INFINITY;
        for (idx, candidate) in groups.iter().enumerate() {
            let d = dist_sq(average_center(candidate, all_clusters), small_center);
            if d < best_dist {
                best_dist = d;
                best_target = idx;
            }
        }
        groups[best_target].extend(small);
    }
}

enum ParentCut {
    Refinable,
    Root,
}

#[allow(clippy::too_many_arguments)]
fn simplify_group(
    g_clusters: &[usize],
    rigid: bool,
    pos_map: &HashMap<[i32; 3], Vec<usize>>,
    material_index: u32,
    mip_level: u16,
    quant_origin: [f32; 3],
    quant_step: f32,
    max_verts: usize,
    max_tris: usize,
    target_single_root: bool,
    all_clusters: &mut Vec<BuildCluster>,
    groups: &mut Vec<ClusterGroup>,
) -> Option<(ParentCut, Vec<usize>)> {
    let external_q = collect_external_positions(g_clusters, pos_map, all_clusters, quant_origin, quant_step);
    let merged = merge_group_geometry(g_clusters, &external_q, all_clusters, quant_origin, quant_step);
    if merged.indices.len() < 3 {
        return None;
    }

    let geom_bounds = compute_group_bounds(&merged.positions);
    let max_target_error = (geom_bounds.radius * SIMPLIFY_MAX_ERROR_RADIUS_RATIO).max(quant_step);
    let mut group_bounds = geom_bounds;
    let mut max_child_error = 0.0_f32;
    for &ci in g_clusters {
        group_bounds = merge_spheres(group_bounds, all_clusters[ci].self_group_bounds);
        max_child_error = max_child_error.max(all_clusters[ci].self_error);
    }

    let lone_leaf = rigid && g_clusters.len() == 1 && mip_level == 1;
    let (simplified, raw_error) = if lone_leaf {
        (caps::simplify(&merged, quant_origin, quant_step), 2.0 * quant_step)
    } else {
        merged.simplify(target_single_root, max_tris, max_target_error)
    };
    let group_id = u32::try_from(groups.len()).unwrap_or(u32::MAX);
    let partition = |positions: &[[f32; 3]], indices: &[u32], error: f32, guarded: bool| {
        if indices.len() < 3
            || !indices.len().is_multiple_of(3)
            || indices.len() >= merged.indices.len()
            || !error.is_finite()
            || error > max_target_error
        {
            return None;
        }
        let parent_error = max_child_error + error.max(quant_step);
        let clusters = partition_into_clusters(
            positions,
            &merged.normals,
            &merged.uvs,
            indices,
            material_index,
            mip_level,
            parent_error,
            false,
            Some(group_id),
            max_verts,
            max_tris,
        );
        if guarded && increases_residency(&clusters, g_clusters, all_clusters, quant_origin, quant_step) {
            return None;
        }
        let cheaper_root = guarded && (lone_leaf || target_single_root)
            && clusters.len() == g_clusters.len()
            && indices.len() * 4 <= merged.indices.len() * 3
            && indices.len() + 6 * 3 <= merged.indices.len();
        (!clusters.is_empty() && (clusters.len() < g_clusters.len() || cheaper_root))
            .then_some((clusters, parent_error))
    };
    let (cut, (parent_clusters, parent_error)) = partition(&merged.positions, &simplified, raw_error, lone_leaf)
        .map(|result| (ParentCut::Refinable, result))
        .or_else(|| {
            if !rigid {
                return None;
            }
            let (cut, coarse) = merged.contract(quant_origin, quant_step, max_target_error)?;
            Some((cut, partition(&coarse.positions, &coarse.indices, coarse.error, true)?))
        })?;

    let mut child_group_ids: Vec<u32> = Vec::new();
    let mut cluster_indices: Vec<u32> = Vec::with_capacity(g_clusters.len());
    for &ci in g_clusters {
        let c = &mut all_clusters[ci];
        c.group_id = group_id;
        c.parent_error = parent_error;
        c.parent_bounds = group_bounds;
        cluster_indices.push(c.id);
        if let Some(cg) = c.child_group_id {
            if !child_group_ids.contains(&cg) {
                child_group_ids.push(cg);
            }
        }
    }
    child_group_ids.sort_unstable();

    groups.push(ClusterGroup {
        id: group_id,
        mip_level: mip_level.saturating_sub(1),
        parent_error,
        bounds: group_bounds,
        cluster_indices,
        child_group_ids,
        page_id: 0,
        page_count: 1,
    });

    let mut new_indices = Vec::with_capacity(parent_clusters.len());
    for mut pc in parent_clusters {
        let idx = all_clusters.len();
        pc.id = u32::try_from(idx).unwrap_or(u32::MAX);
        pc.self_group_bounds = group_bounds;
        pc.self_error = parent_error;
        all_clusters.push(pc);
        new_indices.push(idx);
    }
    Some((cut, new_indices))
}

fn collect_external_positions(
    g_clusters: &[usize],
    pos_map: &HashMap<[i32; 3], Vec<usize>>,
    all_clusters: &[BuildCluster],
    quant_origin: [f32; 3],
    quant_step: f32,
) -> HashSet<[i32; 3]> {
    let mut external_q: HashSet<[i32; 3]> = HashSet::new();
    for &ci in g_clusters {
        for &p in &all_clusters[ci].positions {
            let q = quantize_pos(p, quant_origin, quant_step);
            if let Some(owners) = pos_map.get(&q) {
                if owners.len() >= MAX_POS_OWNERS
                    || owners.iter().any(|owner| !g_clusters.contains(owner))
                {
                    external_q.insert(q);
                }
            }
        }
    }
    external_q
}

struct MergedGroup {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    attributes: Vec<f32>,
    locks: Vec<bool>,
    indices: Vec<u32>,
}

impl MergedGroup {
    fn contract(
        &self,
        origin: [f32; 3],
        step: f32,
        max_error: f32,
    ) -> Option<(ParentCut, hard_surface::Reduction)> {
        if let Some(coarse) = hard_surface::contract(self, origin, step, max_error) {
            return Some((ParentCut::Refinable, coarse));
        }
        let root = thin_boxes::contract(self, origin, step, max_error)?;
        Some((ParentCut::Root, root))
    }

    fn simplify(
        &self,
        target_single_root: bool,
        max_tris: usize,
        max_target_error: f32,
    ) -> (Vec<u32>, f32) {
        let mut target_tris = (self.indices.len() / 6).max(1);
        if target_single_root {
            target_tris = target_tris.min(max_tris);
        }
        let mut raw_error = 0.0_f32;
        let simplified = meshopt::simplify_with_attributes_and_locks_decoder(
            &self.indices,
            &self.positions,
            &self.attributes,
            &ATTR_WEIGHTS,
            5 * std::mem::size_of::<f32>(),
            &self.locks,
            target_tris * 3,
            max_target_error,
            meshopt::SimplifyOptions::ErrorAbsolute,
            Some(&mut raw_error),
        );
        (simplified, raw_error)
    }
}

type VertexKey = ([i32; 3], [u32; 3], [u32; 2]);

fn merge_group_geometry(
    g_clusters: &[usize],
    external_q: &HashSet<[i32; 3]>,
    all_clusters: &[BuildCluster],
    quant_origin: [f32; 3],
    quant_step: f32,
) -> MergedGroup {
    let mut vert_map: HashMap<VertexKey, u32> = HashMap::new();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut attributes = Vec::new();
    let mut locks = Vec::new();
    let mut indices = Vec::new();

    for &ci in g_clusters {
        let c = &all_clusters[ci];
        let mut local_remap = Vec::with_capacity(c.positions.len());
        for vi in 0..c.positions.len() {
            let p = c.positions[vi];
            let n = c.normals[vi];
            let uv = c.uvs[vi];
            let q = quantize_pos(p, quant_origin, quant_step);
            let key: VertexKey = (
                q,
                [n[0].to_bits(), n[1].to_bits(), n[2].to_bits()],
                [uv[0].to_bits(), uv[1].to_bits()],
            );
            let new_vi = if let Some(&existing) = vert_map.get(&key) {
                existing
            } else {
                let idx = u32::try_from(positions.len()).unwrap_or(u32::MAX);
                vert_map.insert(key, idx);
                positions.push(p);
                normals.push(n);
                uvs.push(uv);
                attributes.extend_from_slice(&[n[0], n[1], n[2], uv[0], uv[1]]);
                locks.push(external_q.contains(&q));
                idx
            };
            local_remap.push(new_vi);
        }
        for &li in &c.indices {
            let idx = usize::try_from(li).unwrap_or(0);
            if let Some(&mapped) = local_remap.get(idx) {
                indices.push(mapped);
            }
        }
    }

    MergedGroup {
        positions,
        normals,
        uvs,
        attributes,
        locks,
        indices,
    }
}

fn ensure_stream_page_capacity(
    stream_pages: &mut Vec<ClusterPage>,
    needed_bytes: usize,
    quant_origin: [f32; 3],
    quant_step: f32,
) {
    let need_new = stream_pages.last().is_none_or(|page| {
        !page.positions_q.is_empty()
            && page.encoded_byte_size().saturating_add(needed_bytes) > STREAM_PAGE_TARGET_BYTES
    });
    if need_new {
        let next_id = u32::try_from(stream_pages.len().saturating_add(1)).unwrap_or(u32::MAX);
        stream_pages.push(empty_page(next_id, false, quant_origin, quant_step));
    }
}

fn pack_pages(
    limits: ClusterLimits,
    quant_origin: [f32; 3],
    quant_step: f32,
    all_clusters: &[BuildCluster],
    groups: &mut [ClusterGroup],
) -> ClusterDag {
    let mut root_page = empty_page(0, true, quant_origin, quant_step);
    let mut stream_pages: Vec<ClusterPage> = Vec::new();
    let mut headers: Vec<Option<ClusterHeader>> = vec![None; all_clusters.len()];

    for (idx, c) in all_clusters.iter().enumerate() {
        if !c.parent_error.is_finite() {
            headers[idx] = Some(append_cluster_to_page(
                c,
                &mut root_page,
                quant_origin,
                quant_step,
            ));
        }
    }

    let mut group_order: Vec<usize> = (0..groups.len()).collect();
    group_order.sort_by_key(|&gi| (Reverse(groups[gi].mip_level), groups[gi].id));

    for gi in group_order {
        let member_indices: Vec<usize> = groups[gi]
            .cluster_indices
            .iter()
            .filter_map(|&cid| {
                let idx = usize::try_from(cid).ok()?;
                let c = all_clusters.get(idx)?;
                (headers.get(idx).is_some_and(Option::is_none) && c.parent_error.is_finite())
                    .then_some(idx)
            })
            .collect();
        if member_indices.is_empty() {
            continue;
        }

        let group_bytes: usize = member_indices
            .iter()
            .map(|&idx| estimate_cluster_bytes(&all_clusters[idx], quant_origin, quant_step))
            .sum();
        ensure_stream_page_capacity(&mut stream_pages, group_bytes, quant_origin, quant_step);

        let first_page_id = stream_pages.last().map_or(0, |p| p.page_id);
        let mut last_page_id = first_page_id;

        for idx in member_indices {
            let c = &all_clusters[idx];
            let cluster_bytes = estimate_cluster_bytes(c, quant_origin, quant_step);
            ensure_stream_page_capacity(&mut stream_pages, cluster_bytes, quant_origin, quant_step);
            if let Some(page) = stream_pages.last_mut() {
                last_page_id = page.page_id;
                headers[idx] = Some(append_cluster_to_page(c, page, quant_origin, quant_step));
            }
        }

        groups[gi].page_id = first_page_id;
        groups[gi].page_count =
            u16::try_from(last_page_id.saturating_sub(first_page_id).saturating_add(1))
                .unwrap_or(1);
    }

    for (idx, c) in all_clusters.iter().enumerate() {
        if headers[idx].is_none() {
            let cluster_bytes = estimate_cluster_bytes(c, quant_origin, quant_step);
            ensure_stream_page_capacity(&mut stream_pages, cluster_bytes, quant_origin, quant_step);
            if let Some(page) = stream_pages.last_mut() {
                headers[idx] = Some(append_cluster_to_page(c, page, quant_origin, quant_step));
            }
        }
    }

    root_page.sha256 = root_page.content_hash();
    for page in &mut stream_pages {
        page.sha256 = page.content_hash();
    }

    let clusters: Vec<ClusterHeader> = headers.into_iter().flatten().collect();
    let bvh_nodes = ClusterDag::build_bvh_nodes(groups);

    ClusterDag {
        limits,
        quant_step,
        clusters,
        groups: groups.to_vec(),
        bvh_nodes,
        root_page,
        stream_pages,
        assemblies: Vec::new(),
        wind_bones: Vec::new(),
    }
}

fn empty_page(page_id: u32, is_root: bool, quant_origin: [f32; 3], quant_step: f32) -> ClusterPage {
    ClusterPage {
        page_id,
        is_root,
        sha256: [0; 32],
        quant_origin,
        quant_step,
        positions_q: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        indices: Vec::new(),
        encoded: Vec::new(),
    }
}

fn append_cluster_to_page(
    c: &BuildCluster,
    page: &mut ClusterPage,
    quant_origin: [f32; 3],
    quant_step: f32,
) -> ClusterHeader {
    let vertex_offset = u32::try_from(page.positions_q.len()).unwrap_or(u32::MAX);
    let vertex_count = u16::try_from(c.positions.len()).unwrap_or(u16::MAX);
    let triangle_offset = u32::try_from(page.indices.len() / 3).unwrap_or(u32::MAX);
    let triangle_count = u16::try_from(c.indices.len() / 3).unwrap_or(u16::MAX);

    let positions_q: Vec<[i32; 3]> = c
        .positions
        .iter()
        .map(|&p| quantize_pos(p, quant_origin, quant_step))
        .collect();
    let quant_base = page.append_compact_cluster(&positions_q, &c.normals, &c.uvs, &c.indices);

    ClusterHeader {
        id: c.id,
        group_id: c.group_id,
        mip_level: c.mip_level,
        page_id: page.page_id,
        material_index: c.material_index,
        vertex_offset,
        vertex_count,
        triangle_offset,
        triangle_count,
        bounds: c.bounds,
        self_group_bounds: c.self_group_bounds,
        cone: c.cone,
        self_error: c.self_error,
        parent_error: c.parent_error,
        parent_bounds: c.parent_bounds,
        quant_base,
        is_leaf: c.is_leaf,
    }
}

fn increases_residency(
    parents: &[BuildCluster],
    children: &[usize],
    clusters: &[BuildCluster],
    origin: [f32; 3],
    step: f32,
) -> bool {
    let size = |c: &BuildCluster| estimate_cluster_bytes(c, origin, step);
    parents.iter().map(size).sum::<usize>()
        > children.iter().map(|&i| size(&clusters[i])).sum::<usize>()
}

fn estimate_cluster_bytes(c: &BuildCluster, quant_origin: [f32; 3], quant_step: f32) -> usize {
    let mut base = [i32::MAX; 3];
    let mut max_q = [i32::MIN; 3];
    for &p in &c.positions {
        let q = quantize_pos(p, quant_origin, quant_step);
        for axis in 0..3 {
            base[axis] = base[axis].min(q[axis]);
            max_q[axis] = max_q[axis].max(q[axis]);
        }
    }
    let fits_u16 = c.positions.is_empty()
        || (0..3).all(|axis| {
            max_q[axis]
                .checked_sub(base[axis])
                .and_then(|d| u16::try_from(d).ok())
                .is_some()
        });
    let pos_bytes = if fits_u16 {
        12 + c.positions.len() * 6
    } else {
        c.positions.len() * 12
    };
    let norm_bytes = c.normals.len() * 4;
    let uv_bytes = c.uvs.len() * 4;
    let idx_bytes = if c.positions.len() <= 256 && c.indices.iter().all(|&i| i <= 255) {
        c.indices.len()
    } else {
        c.indices.len() * 2
    };
    6 + pos_bytes + norm_bytes + uv_bytes + idx_bytes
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

fn compute_group_bounds(positions: &[[f32; 3]]) -> BoundingSphere {
    if positions.is_empty() {
        return BoundingSphere::default();
    }
    let mut min_p = [f32::INFINITY; 3];
    let mut max_p = [f32::NEG_INFINITY; 3];
    for p in positions {
        for axis in 0..3 {
            min_p[axis] = min_p[axis].min(p[axis]);
            max_p[axis] = max_p[axis].max(p[axis]);
        }
    }
    let center = [
        f32::midpoint(min_p[0], max_p[0]),
        f32::midpoint(min_p[1], max_p[1]),
        f32::midpoint(min_p[2], max_p[2]),
    ];
    let mut radius_sq = 0.0_f32;
    for p in positions {
        radius_sq = radius_sq.max(dist_sq(*p, center));
    }
    BoundingSphere {
        center,
        radius: radius_sq.sqrt(),
    }
}

fn average_center(indices: &[usize], clusters: &[BuildCluster]) -> [f32; 3] {
    if indices.is_empty() {
        return [0.0; 3];
    }
    let mut sum = [0.0_f32; 3];
    for &ci in indices {
        let c = clusters[ci].bounds.center;
        sum[0] += c[0];
        sum[1] += c[1];
        sum[2] += c[2];
    }
    let count = f32::from(u16::try_from(indices.len()).unwrap_or(u16::MAX)).max(1.0);
    [sum[0] / count, sum[1] / count, sum[2] / count]
}

fn dist_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn morton3d_10bit(p: [f32; 3], min_p: [f32; 3], max_p: [f32; 3]) -> u32 {
    let x = quantize_axis_10bit(p[0], min_p[0], max_p[0]);
    let y = quantize_axis_10bit(p[1], min_p[1], max_p[1]);
    let z = quantize_axis_10bit(p[2], min_p[2], max_p[2]);
    expand_bits_10(x) | (expand_bits_10(y) << 1) | (expand_bits_10(z) << 2)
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

fn quantize_pos(pos: [f32; 3], origin: [f32; 3], step: f32) -> [i32; 3] {
    let inv = if step > 0.0 && step.is_finite() {
        1.0 / step
    } else {
        1.0
    };
    [
        round_f32_to_i32((pos[0] - origin[0]) * inv),
        round_f32_to_i32((pos[1] - origin[1]) * inv),
        round_f32_to_i32((pos[2] - origin[2]) * inv),
    ]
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

#[cfg(test)]
mod tests;
