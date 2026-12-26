//! Direct-slice runtime clustering, multi-threaded visible-miss preparation,
//! and persistent background scenery prefetch for [`crate::nanite_world::NaniteWorldCompiler`].

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError};
use std::sync::{Arc, Mutex};

use crate::budget::FrameMemory;
use crate::foliage::nanite_foliage::{build_foliage_clusters, CachedFoliageMesh};
use crate::nanite_scene::{
    build_runtime_clusters, build_runtime_clusters_skinned, build_runtime_clusters_terrain,
    build_runtime_clusters_with_occ,
};
use crate::nanite_world::{
    cluster_payload_bytes, fold_hidden_key, packed_shape_is_nanite_eligible, CachedClusters,
};
use crate::pack::{unorm16, CopyRanges, PackedDraw, ShapeSource};
use crate::terrain::TerrainPatch;
use crate::world::{DrawKind, MeshOcclusion, World, MAT_TERRAIN};

const MAX_PARALLEL_THREADS: usize = 6;
const MAX_BG_WORKERS: usize = 3;
const BG_REQUEST_CAPACITY: usize = 16;
const BG_RESULT_CAPACITY: usize = 32;

/// Direct-slice runtime clustering for `DrawKind::Mesh` without allocating an
/// intermediate 64-byte `Vec<GpuVertex>` array. Matches `pack::rigid_vertices`
/// attribute fallback rules bit-for-bit.
pub(crate) fn build_direct_mesh_clusters(
    kind: &DrawKind,
    shade: f32,
    occlusion: Option<&MeshOcclusion>,
    has_occlusion: bool,
) -> CachedClusters {
    if !(0.5..=1.5).contains(&shade) {
        return CachedClusters::empty();
    }
    let DrawKind::Mesh {
        vertices,
        normals,
        texcoords,
        colors,
        ..
    } = kind
    else {
        return CachedClusters::empty();
    };
    let n = (vertices.len() / 3) * 3;
    if n == 0 {
        return CachedClusters::empty();
    }
    let positions = &vertices[..n];

    let normals_cow: Cow<'_, [[f32; 3]]> = if normals.len() >= n
        && normals[..n].iter().all(|nm| {
            let l2 = nm[0] * nm[0] + nm[1] * nm[1] + nm[2] * nm[2];
            l2.is_finite() && (l2 - 1.0).abs() <= 1.0e-3
        }) {
        Cow::Borrowed(&normals[..n])
    } else {
        let mut out = Vec::with_capacity(n);
        for (tri_i, tri) in positions.as_chunks::<3>().0.iter().enumerate() {
            let flat = flat_normal(tri[0], tri[1], tri[2]);
            for k in 0..3 {
                let vi = tri_i * 3 + k;
                let nm = match normals.get(vi).copied() {
                    Some(raw) => {
                        let l2 = raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2];
                        if l2 > 1.0e-12 {
                            let inv = l2.sqrt().recip();
                            [raw[0] * inv, raw[1] * inv, raw[2] * inv]
                        } else {
                            flat
                        }
                    }
                    None => flat,
                };
                out.push(nm);
            }
        }
        Cow::Owned(out)
    };

    let uvs_cow: Cow<'_, [[f32; 2]]> = if texcoords.len() >= n {
        Cow::Borrowed(&texcoords[..n])
    } else {
        let mut out = Vec::with_capacity(n);
        out.extend_from_slice(texcoords);
        out.resize(n, [-1.0, -1.0]);
        Cow::Owned(out)
    };

    let colors_cow: Cow<'_, [[f32; 3]]> = if colors.is_empty() {
        Cow::Borrowed(&[])
    } else if colors.len() >= n {
        Cow::Borrowed(&colors[..n])
    } else {
        let mut out = Vec::with_capacity(n);
        out.extend_from_slice(colors);
        out.resize(n, [1.0, 1.0, 1.0]);
        Cow::Owned(out)
    };

    let (mut clusters, out_vertices, out_indices) = if has_occlusion {
        let mut occ_uv_bits: Vec<[u32; 2]> = Vec::with_capacity(n);
        if let Some(map) = occlusion {
            for i in 0..n {
                let uv = map.texcoords.get(i).copied().unwrap_or(uvs_cow[i]);
                occ_uv_bits.push([uv[0].to_bits(), uv[1].to_bits()]);
            }
        } else {
            occ_uv_bits.resize(n, [0, 0]);
        }
        build_runtime_clusters_with_occ(
            positions,
            &normals_cow,
            &uvs_cow,
            &colors_cow,
            &occ_uv_bits,
            &[],
            0,
            0,
        )
    } else {
        build_runtime_clusters(positions, &normals_cow, &uvs_cow, &colors_cow, &[], 0, 0)
    };

    for rec in &mut clusters {
        rec.cone_axis_cutoff[3] = 1.0;
    }
    CachedClusters {
        clusters,
        vertices: out_vertices,
        indices: out_indices,
        skin_bounds: Vec::new(),
    }
}

/// Direct indexed clustering for a `TerrainPatch` without expanding to triangle soup.
pub(crate) fn build_direct_terrain_clusters(
    patch: &TerrainPatch,
    morphed: bool,
) -> Option<CachedClusters> {
    let (unique, indices) = patch.vertices.unpacked_indexed()?;
    if unique.is_empty()
        || indices.is_empty()
        || !unique.iter().all(|v| (0.5..=1.5).contains(&v.shade))
    {
        return None;
    }
    let n = unique.len();
    let mut positions = Vec::with_capacity(n);
    let mut normals = Vec::with_capacity(n);
    let mut uvs = Vec::with_capacity(n);
    let mut colors = Vec::with_capacity(n);
    let mut joints = if morphed {
        Vec::with_capacity(n)
    } else {
        Vec::new()
    };
    let mut weights = if morphed {
        Vec::with_capacity(n)
    } else {
        Vec::new()
    };
    for v in unique {
        positions.push(v.pos);
        normals.push(v.normal);
        uvs.push(v.uv);
        colors.push(v.albedo);
        if morphed {
            joints.push(v.joints);
            weights.push(v.weights);
        }
    }
    let (clusters, vertices, out_indices) = if morphed {
        build_runtime_clusters_terrain(
            &positions, &normals, &uvs, &colors, &joints, &weights, &indices, 0, 0,
        )
    } else {
        build_runtime_clusters(&positions, &normals, &uvs, &colors, &indices, 0, 0)
    };
    Some(CachedClusters {
        clusters,
        vertices,
        indices: out_indices,
        skin_bounds: Vec::new(),
    })
}

/// Direct-slice runtime clustering for `DrawKind::SkinnedMesh` without building an
/// intermediate 64-byte `Vec<GpuVertex>` array.
pub(crate) fn build_direct_skinned_clusters(
    kind: &DrawKind,
    shade: f32,
    hidden: &[[u32; 2]],
) -> CachedClusters {
    if !(0.5..=1.5).contains(&shade) {
        return CachedClusters::empty();
    }
    let DrawKind::SkinnedMesh {
        vertices,
        morph,
        normals,
        texcoords,
        colors,
        joints,
        weights,
        ..
    } = kind
    else {
        return CachedClusters::empty();
    };
    let tri_count = vertices.len() / 3;
    if tri_count == 0 {
        return CachedClusters::empty();
    }

    let mut positions = Vec::with_capacity(tri_count * 3);
    let mut out_normals = Vec::with_capacity(tri_count * 3);
    let mut uvs = Vec::with_capacity(tri_count * 3);
    let mut out_colors = Vec::with_capacity(tri_count * 3);
    let mut out_joints = Vec::with_capacity(tri_count * 3);
    let mut out_weights = Vec::with_capacity(tri_count * 3);

    for (ti, tri) in vertices.as_chunks::<3>().0.iter().enumerate() {
        let tri_idx = u32::try_from(ti).unwrap_or(u32::MAX);
        if hidden
            .iter()
            .any(|&[start, end]| start <= tri_idx && tri_idx < end)
        {
            continue;
        }
        let worn = |k: usize| {
            let p = tri[k];
            let d = morph.get(ti * 3 + k).copied().unwrap_or([0.0; 3]);
            [p[0] + d[0], p[1] + d[1], p[2] + d[2]]
        };
        let a = worn(0);
        let b = worn(1);
        let c = worn(2);
        let flat = flat_normal(a, b, c);
        for (pos, k) in [(a, 0), (b, 1), (c, 2)] {
            let vi = ti * 3 + k;
            let nm = match normals.get(vi).copied() {
                Some(raw) => {
                    let l2 = raw[0] * raw[0] + raw[1] * raw[1] + raw[2] * raw[2];
                    if l2 > 1.0e-12 {
                        let inv = l2.sqrt().recip();
                        [raw[0] * inv, raw[1] * inv, raw[2] * inv]
                    } else {
                        flat
                    }
                }
                None => flat,
            };
            positions.push(pos);
            out_normals.push(nm);
            uvs.push(texcoords.get(vi).copied().unwrap_or([-1.0, -1.0]));
            out_colors.push(colors.get(vi).copied().unwrap_or([1.0; 3]));
            out_joints.push(joints.get(vi).copied().unwrap_or([0; 4]));
            out_weights.push(weights.get(vi).copied().unwrap_or([0.0; 4]).map(unorm16));
        }
    }
    if positions.is_empty() {
        return CachedClusters::empty();
    }
    let (mut clusters, out_vertices, out_indices, skin_bounds) = build_runtime_clusters_skinned(
        &positions,
        &out_normals,
        &uvs,
        &out_colors,
        &out_joints,
        &out_weights,
        &[],
        0,
        0,
    );
    for rec in &mut clusters {
        rec.cone_axis_cutoff[3] = 1.0;
    }
    CachedClusters {
        clusters,
        vertices: out_vertices,
        indices: out_indices,
        skin_bounds,
    }
}

#[inline]
fn flat_normal(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    let l2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
    if l2 > 1.0e-12 {
        let inv = l2.sqrt().recip();
        [n[0] * inv, n[1] * inv, n[2] * inv]
    } else {
        [0.0, 1.0, 0.0]
    }
}

enum VisibleJobKind<'a> {
    Mesh {
        kind: &'a DrawKind,
        shade: f32,
        occlusion: Option<&'a MeshOcclusion>,
        has_occlusion: bool,
    },
    Terrain {
        patch: &'a TerrainPatch,
        morphed: bool,
    },
    Skinned {
        kind: &'a DrawKind,
        shade: f32,
        hidden: &'a [[u32; 2]],
    },
    PlantSlice {
        vertices: &'a [[f32; 3]],
        normals: &'a [[f32; 3]],
        colors: &'a [[f32; 3]],
    },
}

enum VisibleJobOut {
    Shape(u64, CachedClusters),
    Skinned(u64, CachedClusters),
    Plant(u64, CachedFoliageMesh),
}

struct VisibleJob<'a> {
    key: u64,
    work_verts: usize,
    kind: VisibleJobKind<'a>,
}

/// Output of parallel visible-miss clustering for one frame.
#[derive(Default)]
pub(crate) struct PreparedVisibleClusters {
    pub(crate) shapes: HashMap<u64, CachedClusters>,
    pub(crate) skinned: HashMap<u64, CachedClusters>,
    pub(crate) plants: HashMap<u64, CachedFoliageMesh>,
}

/// Cluster newly visible Nanite misses in parallel across up to 6 worker threads
/// (largest-first work stealing) directly from borrowed `&World` geometry slices.
#[expect(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "parallel visible-miss clustering inspects packed draws, ranges, memory, and residency predicates"
)]
pub(crate) fn prepare_visible_clusters(
    world: &World,
    draws: &[PackedDraw],
    draw_objects: &[usize],
    draw_skins: &[(u32, u32)],
    ranges: &[CopyRanges],
    memory: &FrameMemory,
    has_shape: impl Fn(u64) -> bool,
    has_skinned: impl Fn(u64) -> bool,
    has_plant: impl Fn(u64) -> bool,
    threads: usize,
    deadline: Option<std::time::Instant>,
) -> PreparedVisibleClusters {
    let worker_threads = threads.clamp(1, MAX_PARALLEL_THREADS);
    if worker_threads < 2 {
        return PreparedVisibleClusters::default();
    }

    let mut seen_shapes = HashSet::new();
    let mut seen_skinned = HashSet::new();
    let mut seen_plants = HashSet::new();
    let mut jobs: Vec<VisibleJob<'_>> = Vec::new();
    let mut total_verts = 0_usize;

    for (draw_i, draw) in draws.iter().enumerate() {
        let PackedDraw::Shape {
            key,
            cutoff,
            material_flags,
            source: ShapeSource::MeshRef { object_index, shade },
            ..
        } = draw
        else {
            continue;
        };
        if !memory.contains_shape(*key) {
            continue;
        }
        let obj_index = draw_objects.get(draw_i).copied().unwrap_or(*object_index);
        let Some(object) = world.objects.get(*object_index) else {
            continue;
        };
        let skin_count = draw_skins.get(draw_i).map_or(0, |&(_, c)| c);

        // Instanced plant batches (`skin_count != 0` on `DrawKind::Mesh`) route through `push_plant_batch`.
        if skin_count != 0 {
            if let DrawKind::Mesh {
                vertices,
                normals,
                colors,
                ..
            } = &object.kind
            {
                if vertices.is_empty() {
                    continue;
                }
                let br = ranges.get(draw_i).copied().unwrap_or_default();
                let is_branched = br.head > 0 || br.tail > 0;
                if is_branched {
                    let head = usize::try_from(br.head).unwrap_or(0).min(vertices.len());
                    let tail = usize::try_from(br.tail).unwrap_or(0).min(vertices.len());
                    let orig_end = vertices.len().saturating_sub(tail);
                    let k0 = *key ^ 0x51A0_0001;
                    if orig_end > 0 && !has_plant(k0) && seen_plants.insert(k0) {
                        total_verts = total_verts.saturating_add(orig_end);
                        jobs.push(VisibleJob {
                            key: k0,
                            work_verts: orig_end,
                            kind: VisibleJobKind::PlantSlice {
                                vertices: &vertices[..orig_end],
                                normals: &normals[..orig_end.min(normals.len())],
                                colors: &colors[..orig_end.min(colors.len())],
                            },
                        });
                    }
                    let k1 = *key ^ 0x51A0_0002;
                    if head < vertices.len() && !has_plant(k1) && seen_plants.insert(k1) {
                        total_verts = total_verts.saturating_add(vertices.len() - head);
                        jobs.push(VisibleJob {
                            key: k1,
                            work_verts: vertices.len() - head,
                            kind: VisibleJobKind::PlantSlice {
                                vertices: &vertices[head..],
                                normals: &normals[head.min(normals.len())..],
                                colors: &colors[head.min(colors.len())..],
                            },
                        });
                    }
                } else if !has_plant(*key) && seen_plants.insert(*key) {
                    total_verts = total_verts.saturating_add(vertices.len());
                    jobs.push(VisibleJob {
                        key: *key,
                        work_verts: vertices.len(),
                        kind: VisibleJobKind::PlantSlice {
                            vertices,
                            normals,
                            colors,
                        },
                    });
                }
                continue;
            }
        }

        if !packed_shape_is_nanite_eligible(*material_flags, *cutoff) {
            continue;
        }
        if world.cooked_dag(obj_index).is_some() {
            continue;
        }
        match &object.kind {
            DrawKind::Mesh { vertices, .. } => {
                if vertices.is_empty() || has_shape(*key) || !seen_shapes.insert(*key) {
                    continue;
                }
                let has_occlusion = (*material_flags & (1 << 26)) != 0;
                total_verts = total_verts.saturating_add(vertices.len());
                jobs.push(VisibleJob {
                    key: *key,
                    work_verts: vertices.len(),
                    kind: VisibleJobKind::Mesh {
                        kind: &object.kind,
                        shade: *shade,
                        occlusion: world.mesh_occlusion(&object.kind),
                        has_occlusion,
                    },
                });
            }
            DrawKind::Terrain { patch, .. } => {
                if (*material_flags & MAT_TERRAIN) == 0
                    || has_shape(*key)
                    || !seen_shapes.insert(*key)
                {
                    continue;
                }
                let verts = patch.vertices.len();
                total_verts = total_verts.saturating_add(verts);
                jobs.push(VisibleJob {
                    key: *key,
                    work_verts: verts,
                    kind: VisibleJobKind::Terrain {
                        patch,
                        morphed: !patch.is_regional(),
                    },
                });
            }
            DrawKind::SkinnedMesh {
                vertices, hidden, ..
            } => {
                let skey = fold_hidden_key(*key, hidden);
                if vertices.is_empty() || has_skinned(skey) || !seen_skinned.insert(skey) {
                    continue;
                }
                total_verts = total_verts.saturating_add(vertices.len());
                jobs.push(VisibleJob {
                    key: skey,
                    work_verts: vertices.len(),
                    kind: VisibleJobKind::Skinned {
                        kind: &object.kind,
                        shade: *shade,
                        hidden,
                    },
                });
            }
            DrawKind::Fixed(_) | DrawKind::Particles { .. } | DrawKind::Shader { .. } => {}
        }
    }

    if jobs.len() < 2 || total_verts < 512 {
        return PreparedVisibleClusters::default();
    }

    // Largest-first scheduling minimizes tail latency on heterogeneous meshes.
    jobs.sort_unstable_by_key(|job| std::cmp::Reverse(job.work_verts));
    let next = AtomicUsize::new(0);
    let jobs_ref = jobs.as_slice();
    let run_worker = || {
        let mut local: Vec<VisibleJobOut> = Vec::new();
        let mut done = 0_usize;
        loop {
            if done > 0 && deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                break;
            }
            let idx = next.fetch_add(1, Ordering::Relaxed);
            let Some(job) = jobs_ref.get(idx) else {
                break;
            };
            done += 1;
            match &job.kind {
                VisibleJobKind::Mesh {
                    kind,
                    shade,
                    occlusion,
                    has_occlusion,
                } => {
                    let built = build_direct_mesh_clusters(kind, *shade, *occlusion, *has_occlusion);
                    local.push(VisibleJobOut::Shape(job.key, built));
                }
                VisibleJobKind::Terrain { patch, morphed } => {
                    if let Some(built) = build_direct_terrain_clusters(patch, *morphed) {
                        local.push(VisibleJobOut::Shape(job.key, built));
                    }
                }
                VisibleJobKind::Skinned {
                    kind,
                    shade,
                    hidden,
                } => {
                    let built = build_direct_skinned_clusters(kind, *shade, hidden);
                    local.push(VisibleJobOut::Skinned(job.key, built));
                }
                VisibleJobKind::PlantSlice {
                    vertices,
                    normals,
                    colors,
                } => {
                    let built = build_foliage_clusters(vertices, normals, colors, 0);
                    local.push(VisibleJobOut::Plant(job.key, built));
                }
            }
        }
        local
    };

    let mut out = PreparedVisibleClusters::default();
    let mut collect = |part: Vec<VisibleJobOut>| {
        for item in part {
            match item {
                VisibleJobOut::Shape(k, b) => {
                    out.shapes.insert(k, b);
                }
                VisibleJobOut::Skinned(k, b) => {
                    out.skinned.insert(k, b);
                }
                VisibleJobOut::Plant(k, b) => {
                    out.plants.insert(k, b);
                }
            }
        }
    };
    std::thread::scope(|scope| {
        let extra = worker_threads.min(jobs_ref.len()).saturating_sub(1);
        let handles: Vec<_> = (0..extra)
            .filter_map(|_| {
                std::thread::Builder::new()
                    .name("nanite-vis".into())
                    .spawn_scoped(scope, run_worker)
                    .ok()
            })
            .collect();
        collect(run_worker());
        for handle in handles {
            if let Ok(part) = handle.join() {
                collect(part);
            }
        }
    });
    out
}

#[expect(clippy::large_enum_variant, reason = "bounded 16-slot background queue holds DrawKind directly")]
pub(crate) enum BgJobKind {
    Mesh {
        kind: DrawKind,
        shade: f32,
        occlusion: Option<MeshOcclusion>,
        has_occlusion: bool,
    },
    Terrain {
        patch: TerrainPatch,
        morphed: bool,
    },
}

pub(crate) struct BgJob {
    pub(crate) world_id: u64,
    pub(crate) key: u64,
    pub(crate) object_index: usize,
    pub(crate) kind: BgJobKind,
}

pub(crate) struct BgReady {
    pub(crate) world_id: u64,
    pub(crate) key: u64,
    pub(crate) object_index: usize,
    pub(crate) bytes: u64,
    pub(crate) built: CachedClusters,
}

/// Persistent off-thread background cluster prefetch worker (`"nanite-scenery"`).
/// Pre-clusters approaching offscreen meshes and terrain patches ahead of camera turns.
#[derive(Default)]
pub(crate) struct NaniteWarmupWorker {
    queues: Option<(SyncSender<BgJob>, Receiver<BgReady>)>,
    in_flight: HashSet<u64>,
    pub(crate) previous_view: Option<([f32; 3], [f32; 3])>,
    pub(crate) scan_cursor: usize,
    pub(crate) ready_total: u64,
    threads_cached: Option<usize>,
}

impl NaniteWarmupWorker {
    pub(crate) fn threads(&mut self) -> usize {
        *self.threads_cached.get_or_insert_with(|| {
            std::thread::available_parallelism()
                .map_or(1, std::num::NonZeroUsize::get)
                .saturating_sub(1)
                .clamp(1, MAX_PARALLEL_THREADS)
        })
    }

    pub(crate) fn is_in_flight(&self, key: u64) -> bool {
        self.in_flight.contains(&key)
    }

    pub(crate) fn has_room(&self) -> bool {
        self.in_flight.len() < BG_REQUEST_CAPACITY
    }

    pub(crate) fn reset(&mut self) {
        self.in_flight.clear();
        self.previous_view = None;
        self.scan_cursor = 0;
        if let Some((_, rx)) = &self.queues {
            while rx.try_recv().is_ok() {}
        }
    }

    pub(crate) fn send(&mut self, job: BgJob) -> bool {
        if self.in_flight.len() >= BG_REQUEST_CAPACITY || self.in_flight.contains(&job.key) {
            return false;
        }
        if self.queues.is_none() {
            let (tx, requests) = sync_channel::<BgJob>(BG_REQUEST_CAPACITY);
            let (results, rx) = sync_channel::<BgReady>(BG_RESULT_CAPACITY);
            let shared_requests = Arc::new(Mutex::new(requests));
            let worker_count = (self.threads() / 2).clamp(1, MAX_BG_WORKERS);
            let mut spawned = 0_usize;
            for wid in 0..worker_count {
                let req_rx = Arc::clone(&shared_requests);
                let res_tx = results.clone();
                if std::thread::Builder::new()
                    .name(format!("nanite-bg-{wid}"))
                    .spawn(move || loop {
                        let next_job = {
                            let Ok(guard) = req_rx.lock() else {
                                break;
                            };
                            guard.recv()
                        };
                        let Ok(job) = next_job else {
                            break;
                        };
                        let built = match job.kind {
                            BgJobKind::Mesh {
                                kind,
                                shade,
                                occlusion,
                                has_occlusion,
                            } => build_direct_mesh_clusters(
                                &kind,
                                shade,
                                occlusion.as_ref(),
                                has_occlusion,
                            ),
                            BgJobKind::Terrain { patch, morphed } => {
                                build_direct_terrain_clusters(&patch, morphed)
                                    .unwrap_or_else(CachedClusters::empty)
                            }
                        };
                        let bytes = cluster_payload_bytes(
                            built.clusters.len(),
                            built.vertices.len(),
                            built.indices.len(),
                        );
                        if res_tx
                            .send(BgReady {
                                world_id: job.world_id,
                                key: job.key,
                                object_index: job.object_index,
                                bytes,
                                built,
                            })
                            .is_err()
                        {
                            break;
                        }
                    })
                    .is_ok()
                {
                    spawned += 1;
                }
            }
            if spawned == 0 {
                return false;
            }
            self.queues = Some((tx, rx));
        }
        let key = job.key;
        if let Some((tx, _)) = &self.queues {
            if tx.try_send(job).is_ok() {
                self.in_flight.insert(key);
                return true;
            }
        }
        false
    }

    /// Drain completed background-clustered items without blocking the render thread,
    /// capping speculative bytes ingested per frame to avoid staging spikes.
    pub(crate) fn drain_ready(
        &mut self,
        expected_world_id: u64,
        max_bytes: u64,
        mut accept: impl FnMut(BgReady) -> bool,
    ) -> u64 {
        let mut ingested = 0_u64;
        while let Some((_, rx)) = &self.queues {
            match rx.try_recv() {
                Ok(ready) => {
                    self.in_flight.remove(&ready.key);
                    if ready.world_id != expected_world_id {
                        continue;
                    }
                    let bytes = ready.bytes;
                    if accept(ready) {
                        self.ready_total = self.ready_total.saturating_add(1);
                        ingested = ingested.saturating_add(bytes);
                        if ingested >= max_bytes {
                            break;
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.queues = None;
                    self.in_flight.clear();
                    break;
                }
            }
        }
        ingested
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::rigid_vertices;
    use crate::world::identity_pose;

    #[test]
    fn direct_mesh_clustering_matches_rigid_vertices_path_bit_for_bit() {
        let tri = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let kind = DrawKind::Mesh {
            vertices: tri.repeat(4),
            normals: Vec::new(), // triggers flat-normal fallback
            texcoords: vec![[0.25, 0.75]; 6], // partial UVs -> [-1, -1] fallback
            colors: vec![[0.5, 0.25, 0.75]; 6], // partial colors -> [1, 1, 1] fallback
            color: [1.0; 3],
            emission: [0.0; 3],
            pose: identity_pose(),
            surface: None,
        };
        let occ = MeshOcclusion {
            rect: [1, 2, 3, 4],
            texcoords: vec![[0.1, 0.9]; 12],
            strength: 2,
            vertex_key: 42,
        };

        // Reference path through `rigid_vertices` (`Vec<GpuVertex>`).
        let gpu_verts = rigid_vertices(&kind, 1.0, Some(&occ));
        let positions: Vec<[f32; 3]> = gpu_verts.iter().map(|v| v.pos).collect();
        let normals: Vec<[f32; 3]> = gpu_verts.iter().map(|v| v.normal).collect();
        let uvs: Vec<[f32; 2]> = gpu_verts.iter().map(|v| v.uv).collect();
        let colors: Vec<[f32; 3]> = gpu_verts.iter().map(|v| v.albedo).collect();
        let occ_bits: Vec<[u32; 2]> = gpu_verts
            .iter()
            .map(|v| {
                [
                    u32::from(v.weights[0]) | (u32::from(v.weights[1]) << 16),
                    u32::from(v.weights[2]) | (u32::from(v.weights[3]) << 16),
                ]
            })
            .collect();
        let (mut ref_c, ref_v, ref_i) = build_runtime_clusters_with_occ(
            &positions, &normals, &uvs, &colors, &occ_bits, &[], 0, 0,
        );
        for c in &mut ref_c {
            c.cone_axis_cutoff[3] = 1.0;
        }

        // Direct-slice path (zero `Vec<GpuVertex>` allocation).
        let direct = build_direct_mesh_clusters(&kind, 1.0, Some(&occ), true);
        assert_eq!(direct.clusters.len(), ref_c.len());
        assert_eq!(direct.vertices, ref_v);
        assert_eq!(direct.indices, ref_i);
        assert_eq!(
            direct.clusters[0].bounds_center_radius,
            ref_c[0].bounds_center_radius
        );
        assert_eq!(
            direct.clusters[0].cone_axis_cutoff,
            ref_c[0].cone_axis_cutoff
        );
    }

    #[test]
    fn background_warmup_worker_clusters_mesh_and_drains_cleanly() {
        let mut worker = NaniteWarmupWorker::default();
        let kind = DrawKind::Mesh {
            vertices: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normals: vec![[0.0, 0.0, 1.0]; 3],
            texcoords: vec![[0.0, 0.0]; 3],
            colors: Vec::new(),
            color: [1.0; 3],
            emission: [0.0; 3],
            pose: identity_pose(),
            surface: None,
        };
        assert!(worker.send(BgJob {
            world_id: 77,
            key: 999,
            object_index: 3,
            kind: BgJobKind::Mesh {
                kind,
                shade: 1.0,
                occlusion: None,
                has_occlusion: false,
            },
        }));
        assert!(worker.is_in_flight(999));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut got = None;
        while got.is_none() {
            worker.drain_ready(77, 16 << 20, |ready| {
                got = Some((ready.key, ready.object_index, ready.built.clusters.len()));
                true
            });
            if got.is_none() {
                assert!(std::time::Instant::now() < deadline, "worker timed out");
                std::thread::yield_now();
            }
        }
        assert_eq!(got, Some((999, 3, 1)));
        assert!(!worker.is_in_flight(999));
        assert_eq!(worker.ready_total, 1);
    }

    #[test]
    fn prepare_visible_clusters_stops_after_expired_deadline_with_forward_progress() {
        use crate::budget::FrameMemory;
        use crate::pack::{pack_frame, CopyRanges};
        use crate::world::{Bounds, Object};
        use genos_scene::{Floor, Scene, Vec3};

        let mut world = World::from_scene(Scene::empty(Floor {
            position: Vec3::ZERO,
            half_x: 20.0,
            half_z: 20.0,
            color: [0.5; 3],
        }));
        world.objects.clear();
        for i in 0..12_u32 {
            let x = (i as f32 - 5.5) * 0.4;
            let mut verts = Vec::with_capacity(600);
            for t in 0..200_u32 {
                let off = t as f32 * 0.001;
                verts.push([x + off, 0.0, 0.5]);
                verts.push([x + 0.1 + off, 0.0, 0.5]);
                verts.push([x + off, 0.1, 0.5]);
            }
            world.objects.push(Object {
                hidden: false,
                affects_light: false,
                bounds: Bounds {
                    center: [x, 0.05, 0.5],
                    half: [0.2, 0.2, 0.2],
                },
                kind: DrawKind::Mesh {
                    vertices: verts,
                    normals: Vec::new(),
                    texcoords: Vec::new(),
                    colors: Vec::new(),
                    color: [0.8; 3],
                    emission: [0.0; 3],
                    pose: identity_pose(),
                    surface: None,
                },
            });
        }

        let mut memory = FrameMemory::default();
        memory.begin_frame();
        let pack = pack_frame(&world, &identity_pose(), [0.0; 3], &mut memory);
        memory.finish_frame();
        let ranges = vec![CopyRanges::default(); pack.draws.len()];
        let expired = std::time::Instant::now().checked_sub(std::time::Duration::from_millis(1));
        let prepared = prepare_visible_clusters(
            &world,
            &pack.draws,
            &pack.draw_object,
            &pack.draw_skin,
            &ranges,
            &memory,
            |_| false,
            |_| false,
            |_| false,
            2,
            expired,
        );
        assert!(
            !prepared.shapes.is_empty() && prepared.shapes.len() <= 2,
            "expired deadline must bound work to at most 1 job per worker (got {})",
            prepared.shapes.len()
        );
    }
}
