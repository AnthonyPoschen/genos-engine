//! High-to-low BVH-accelerated ray-cast map baker.
//!
//! Bakes tangent-space normal maps (MikkTSpace-compatible frame), hemisphere
//! ambient occlusion maps, and signed mean curvature maps from a high-poly
//! sculpt onto a UV-mapped low-poly mesh, with UV island edge dilation and an
//! optional ray-miss heatmap.
//!
//! Completely deterministic: uses fixed Fibonacci cosine-weighted hemisphere
//! directions, sorted face/vertex traversal, and tie-broken BVH intersection.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use crate::vec3::{add, cross, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

const BINS: usize = 16;
const LEAF: usize = 4;
const RAY_EPS: f64 = 1.0e-7;
const NEUTRAL_NORMAL: [u8; 3] = [128, 128, 255];
const WHITE_AO: [u8; 3] = [255, 255, 255];
const FLAT_CURVATURE: [u8; 3] = [128, 128, 128];
const MISS_BG: [u8; 3] = [24, 24, 28];
const MISS_HIT: [u8; 3] = [40, 180, 80];
const MISS_RED: [u8; 3] = [255, 32, 32];

/// Configuration for [`bake_maps`].
#[derive(Clone, Debug)]
pub struct BakeOptions {
    /// Square texture resolution in pixels (e.g. 512, 1024, 2048).
    pub size: usize,
    /// Outward ray start offset along the interpolated low-poly normal.
    /// `None` uses 5% of the high-poly bounding-box diagonal.
    pub cage_offset: Option<f64>,
    /// Maximum ray / closest-point projection distance from the low-poly surface.
    /// `None` uses 15% of the high-poly bounding-box diagonal.
    pub max_distance: Option<f64>,
    /// Number of deterministic cosine-weighted hemisphere samples for AO (0 skips AO rays).
    pub ao_samples: usize,
    /// Maximum occlusion ray distance for AO. `None` uses 25% of the high-poly diagonal.
    pub ao_radius: Option<f64>,
    /// UV island border edge dilation radius in pixels.
    pub padding: usize,
    /// When true, also produce a ray-miss heatmap RGB buffer.
    pub write_miss_map: bool,
}

impl Default for BakeOptions {
    fn default() -> Self {
        Self {
            size: 512,
            cage_offset: None,
            max_distance: None,
            ao_samples: 16,
            ao_radius: None,
            padding: 8,
            write_miss_map: false,
        }
    }
}

/// Output images and observability metrics from [`bake_maps`].
#[derive(Clone, Debug)]
pub struct BakeResult {
    pub size: usize,
    pub texels_baked: usize,
    pub ray_misses: usize,
    pub max_distance_hit: f64,
    pub elapsed_ms: u64,
    pub normal_rgb: Vec<u8>,
    pub ao_rgb: Vec<u8>,
    pub curvature_rgb: Vec<u8>,
    pub miss_rgb: Option<Vec<u8>>,
    /// Which texels were covered by a low-poly UV triangle before edge padding.
    pub filled: Vec<bool>,
}

/// Bake tangent-space normal, ambient occlusion, and curvature maps from `high`
/// onto the UV-mapped `low` mesh.
///
/// # Errors
/// Returns an error if `size` is zero, either mesh has no triangles, `low` has
/// no UVs, or numeric options are invalid.
pub fn bake_maps(low: &Mesh, high: &Mesh, opts: &BakeOptions) -> Result<BakeResult, String> {
    bake_internal(low, high, opts, None).map(|done| done.result)
}

/// A texel or face with no material index.
pub(crate) const NO_MATERIAL: u16 = u16::MAX;

/// Material index per face id, for [`bake_internal`]. A texel takes its high
/// face's index, or its low face's when the high face has none.
#[derive(Clone, Copy)]
pub(crate) struct FaceMaterials<'a> {
    pub high: &'a BTreeMap<u64, u16>,
    pub low: &'a BTreeMap<u64, u16>,
}

/// What [`bake_internal`] keeps for the material pass.
pub(crate) struct Baked {
    pub result: BakeResult,
    /// The low surface point under each texel, before padding.
    pub samples: Vec<Option<LowSample>>,
    /// The material index of each texel ([`NO_MATERIAL`] where no UV
    /// triangle covers it); empty when no materials were given.
    pub ids: Vec<u16>,
    /// The high surface point each texel's ray found (the low point on a
    /// miss); empty when no materials were given.
    pub hits: Vec<V3>,
}

/// [`bake_maps`], and with `materials` the material index each ray hit.
pub(crate) fn bake_internal(low: &Mesh, high: &Mesh, opts: &BakeOptions, materials: Option<FaceMaterials<'_>>) -> Result<Baked, String> {
    let start = Instant::now();
    if opts.size == 0 || opts.size > 8192 {
        return Err("bake size must be between 1 and 8192".into());
    }
    if opts.cage_offset.is_some_and(|v| !v.is_finite() || v < 0.0) {
        return Err("cage_offset must be a finite number >= 0".into());
    }
    if opts.max_distance.is_some_and(|v| !v.is_finite() || v <= 0.0) {
        return Err("max_distance must be a finite number > 0".into());
    }
    if opts.ao_radius.is_some_and(|v| !v.is_finite() || v <= 0.0) {
        return Err("ao_radius must be a finite number > 0".into());
    }

    let high_data = HighMesh::build(high, materials.map(|m| m.high))?;
    let low_tris = build_low_triangles(low, materials.map(|m| m.low))?;
    if low_tris.is_empty() {
        return Err("low-poly mesh has no UV-mapped triangles; unwrap and pack UVs first".into());
    }

    let diag = high_data.diag.max(1.0e-4);
    let cage_offset = opts.cage_offset.unwrap_or(diag * 0.05);
    let max_distance = opts.max_distance.unwrap_or(diag * 0.15);
    let ao_radius = opts.ao_radius.unwrap_or(diag * 0.25);
    let curv_scale = 0.25 * (diag * 0.5);

    let size = opts.size;
    let samples = rasterize_low_uvs(&low_tris, size);
    let filled: Vec<bool> = samples.iter().map(Option::is_some).collect();
    let hemi_dirs = fibonacci_hemisphere(opts.ao_samples);

    let pixel_count = size * size;
    let mut normal_rgb = vec![0_u8; pixel_count * 3];
    let mut ao_rgb = vec![0_u8; pixel_count * 3];
    let mut curvature_rgb = vec![0_u8; pixel_count * 3];
    let mut miss_rgb = opts.write_miss_map.then(|| vec![0_u8; pixel_count * 3]);
    let mut ids = if materials.is_some() { vec![NO_MATERIAL; pixel_count] } else { Vec::new() };
    let mut hits = if materials.is_some() { vec![[0.0; 3]; pixel_count] } else { Vec::new() };

    for px in normal_rgb.as_chunks_mut::<3>().0 {
        *px = NEUTRAL_NORMAL;
    }
    for px in ao_rgb.as_chunks_mut::<3>().0 {
        *px = WHITE_AO;
    }
    for px in curvature_rgb.as_chunks_mut::<3>().0 {
        *px = FLAT_CURVATURE;
    }
    if let Some(miss) = &mut miss_rgb {
        for px in miss.as_chunks_mut::<3>().0 {
            *px = MISS_BG;
        }
    }

    let params = RayParams {
        cage_offset,
        max_distance,
        ao_radius,
        curv_scale,
    };
    let stats = bake_rows_parallel(
        size,
        &samples,
        &high_data,
        &hemi_dirs,
        params,
        &mut normal_rgb,
        &mut ao_rgb,
        &mut curvature_rgb,
        miss_rgb.as_deref_mut(),
        (!ids.is_empty()).then_some(ids.as_mut_slice()),
        (!hits.is_empty()).then_some(hits.as_mut_slice()),
    );

    if opts.padding > 0 {
        dilate_edges(
            size,
            &filled,
            opts.padding,
            &mut normal_rgb,
            &mut ao_rgb,
            &mut curvature_rgb,
        );
    }

    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    let result = BakeResult {
        size,
        texels_baked: stats.texels_baked,
        ray_misses: stats.ray_misses,
        max_distance_hit: stats.max_distance_hit,
        elapsed_ms,
        normal_rgb,
        ao_rgb,
        curvature_rgb,
        miss_rgb,
        filled,
    };
    Ok(Baked { result, samples, ids, hits })
}

#[derive(Clone, Copy)]
struct RayParams {
    cage_offset: f64,
    max_distance: f64,
    ao_radius: f64,
    curv_scale: f64,
}

#[derive(Clone, Copy, Default)]
struct RowStats {
    texels_baked: usize,
    ray_misses: usize,
    max_distance_hit: f64,
}

#[expect(
    clippy::too_many_arguments,
    reason = "parallel row worker writes disjoint slices of the four map buffers"
)]
fn bake_rows_parallel(
    size: usize,
    samples: &[Option<LowSample>],
    high: &HighMesh,
    hemi_dirs: &[V3],
    params: RayParams,
    normal_rgb: &mut [u8],
    ao_rgb: &mut [u8],
    curvature_rgb: &mut [u8],
    miss_rgb: Option<&mut [u8]>,
    ids: Option<&mut [u16]>,
    hits: Option<&mut [V3]>,
) -> RowStats {
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(8)
        .min(size.max(1));
    let rows_per_chunk = size.div_ceil(threads).max(1);
    let bytes_per_row = size * 3;
    let chunk_bytes = rows_per_chunk * bytes_per_row;
    let chunk_samples = rows_per_chunk * size;

    let mut chunk_stats = vec![RowStats::default(); size.div_ceil(rows_per_chunk)];

    std::thread::scope(|scope| {
        let mut norm_chunks = normal_rgb.chunks_mut(chunk_bytes);
        let mut ao_chunks = ao_rgb.chunks_mut(chunk_bytes);
        let mut curv_chunks = curvature_rgb.chunks_mut(chunk_bytes);
        let mut sample_chunks = samples.chunks(chunk_samples);
        let mut miss_iter = miss_rgb.map(|buf| buf.chunks_mut(chunk_bytes));
        let mut id_iter = ids.map(|buf| buf.chunks_mut(chunk_samples));
        let mut hit_iter = hits.map(|buf| buf.chunks_mut(chunk_samples));

        for stat_slot in &mut chunk_stats {
            let (Some(n_out), Some(a_out), Some(c_out), Some(s_in)) = (
                norm_chunks.next(),
                ao_chunks.next(),
                curv_chunks.next(),
                sample_chunks.next(),
            ) else {
                break;
            };
            let m_out = miss_iter.as_mut().and_then(Iterator::next);
            let i_out = id_iter.as_mut().and_then(Iterator::next);
            let h_out = hit_iter.as_mut().and_then(Iterator::next);
            scope.spawn(move || {
                *stat_slot = bake_chunk(s_in, high, hemi_dirs, params, Outputs { normal_rgb: n_out, ao_rgb: a_out, curvature_rgb: c_out, miss_rgb: m_out, ids: i_out, hits: h_out });
            });
        }
    });

    let mut total = RowStats::default();
    for s in chunk_stats {
        total.texels_baked += s.texels_baked;
        total.ray_misses += s.ray_misses;
        total.max_distance_hit = total.max_distance_hit.max(s.max_distance_hit);
    }
    total
}

/// One chunk's disjoint slices of the output buffers.
struct Outputs<'a> {
    normal_rgb: &'a mut [u8],
    ao_rgb: &'a mut [u8],
    curvature_rgb: &'a mut [u8],
    miss_rgb: Option<&'a mut [u8]>,
    ids: Option<&'a mut [u16]>,
    hits: Option<&'a mut [V3]>,
}

fn bake_chunk(samples: &[Option<LowSample>], high: &HighMesh, hemi_dirs: &[V3], params: RayParams, out: Outputs<'_>) -> RowStats {
    let Outputs { normal_rgb, ao_rgb, curvature_rgb, mut miss_rgb, mut ids, mut hits } = out;
    let mut stats = RowStats::default();
    for (idx, sample) in samples.iter().enumerate() {
        let Some(s) = sample else {
            continue;
        };
        stats.texels_baked += 1;
        let px = idx * 3;
        let hit = project_onto_high(high, s.pos, s.normal, params.cage_offset, params.max_distance);
        if let Some(texel_ids) = ids.as_deref_mut() {
            let from_high = hit.as_ref().map_or(NO_MATERIAL, |h| high.tris[h.tri].mat);
            texel_ids[idx] = if from_high == NO_MATERIAL { s.mat } else { from_high };
        }
        if let Some(texel_hits) = hits.as_deref_mut() {
            texel_hits[idx] = hit.as_ref().map_or(s.pos, |h| h.pos);
        }
        let Some(hit) = hit else {
            stats.ray_misses += 1;
            normal_rgb[px..px + 3].copy_from_slice(&NEUTRAL_NORMAL);
            ao_rgb[px..px + 3].copy_from_slice(&WHITE_AO);
            curvature_rgb[px..px + 3].copy_from_slice(&FLAT_CURVATURE);
            if let Some(m) = miss_rgb.as_deref_mut() {
                m[px..px + 3].copy_from_slice(&MISS_RED);
            }
            continue;
        };

        stats.max_distance_hit = stats.max_distance_hit.max(hit.distance);
        let tri = &high.tris[hit.tri];
        let w0 = (1.0 - hit.u - hit.v).clamp(0.0, 1.0);
        let hi_n = unit(add(
            add(scale(tri.n[0], w0), scale(tri.n[1], hit.u)),
            scale(tri.n[2], hit.v),
        ))
        .unwrap_or(tri.face_n);

        // Tangent-space normal encoding: (0, 0, 1) -> (128, 128, 255).
        let ts = unit([dot(hi_n, s.tangent), dot(hi_n, s.bitangent), dot(hi_n, s.normal)])
            .unwrap_or([0.0, 0.0, 1.0]);
        normal_rgb[px] = to_u8((ts[0] * 0.5 + 0.5) * 255.0);
        normal_rgb[px + 1] = to_u8((ts[1] * 0.5 + 0.5) * 255.0);
        normal_rgb[px + 2] = to_u8((ts[2] * 0.5 + 0.5) * 255.0);

        // Curvature: 128 = flat, >128 = convex, <128 = concave.
        let curv = w0 * tri.c[0] + hit.u * tri.c[1] + hit.v * tri.c[2];
        let scaled = curv * params.curv_scale;
        let norm_c = scaled / (1.0 + scaled.abs());
        let c_byte = to_u8(128.0 + norm_c * 127.0);
        curvature_rgb[px..px + 3].copy_from_slice(&[c_byte, c_byte, c_byte]);

        // Hemisphere ambient occlusion.
        let ao_val = compute_ao(high, hit.tri, hit.pos, hi_n, tri.face_n, hemi_dirs, params.ao_radius);
        let ao_byte = to_u8(ao_val * 255.0);
        ao_rgb[px..px + 3].copy_from_slice(&[ao_byte, ao_byte, ao_byte]);

        if let Some(m) = miss_rgb.as_deref_mut() {
            m[px..px + 3].copy_from_slice(&MISS_HIT);
        }
    }
    stats
}

struct SurfaceHit {
    tri: usize,
    pos: V3,
    u: f64,
    v: f64,
    distance: f64,
}

fn project_onto_high(
    high: &HighMesh,
    pos: V3,
    normal: V3,
    cage_offset: f64,
    max_distance: f64,
) -> Option<SurfaceHit> {
    // The high surface nearest the low point along its normal: one ray
    // outward up to the cage and one inward up to max_distance, each taking
    // only faces that look along the low normal. A ray that started at the
    // cage took the first such face from there, which on a mesh of separate
    // parts (the swatch row, a rifle) was often another part's face.
    let eps = (cage_offset * 1.0e-4).max(1.0e-12);
    let inward = scale(normal, -1.0);
    let found_in = high.bvh.intersect(
        &high.tris,
        RayQuery {
            origin: add(pos, scale(normal, eps)),
            dir: inward,
            t_min: 0.0,
            t_max: max_distance + eps,
            cull: Cull::Back,
            skip_tri: None,
        },
    );
    let found_out = high.bvh.intersect(
        &high.tris,
        RayQuery {
            origin: add(pos, scale(inward, eps)),
            dir: normal,
            t_min: 0.0,
            t_max: cage_offset + eps,
            cull: Cull::Front,
            skip_tri: None,
        },
    );
    let as_surface = |hit: RayHit, origin: V3, dir: V3| {
        let hit_pos = add(origin, scale(dir, hit.t));
        SurfaceHit { tri: hit.tri, pos: hit_pos, u: hit.u, v: hit.v, distance: length(sub(hit_pos, pos)) }
    };
    let inside = found_in.map(|h| as_surface(h, add(pos, scale(normal, eps)), inward));
    let outside = found_out.map(|h| as_surface(h, add(pos, scale(inward, eps)), normal));
    match (inside, outside) {
        (Some(a), Some(b)) => Some(if b.distance < a.distance { b } else { a }),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        // Fallback to closest point on high-poly surface within max_distance.
        (None, None) => high.bvh.closest(&high.tris, pos, max_distance),
    }
}

fn compute_ao(
    high: &HighMesh,
    hit_tri: usize,
    hit_pos: V3,
    smooth_n: V3,
    face_n: V3,
    hemi_dirs: &[V3],
    ao_radius: f64,
) -> f64 {
    if hemi_dirs.is_empty() {
        return 1.0;
    }
    let offset_n = if dot(smooth_n, face_n) >= 0.0 {
        unit(add(smooth_n, face_n)).unwrap_or(smooth_n)
    } else {
        smooth_n
    };
    let eps = (ao_radius * 1.0e-3).max(1.0e-5);
    let origin = add(hit_pos, scale(offset_n, eps));
    let u_axis = fallback_tangent(smooth_n);
    let v_axis = cross(smooth_n, u_axis);
    let mut visible = 0_usize;
    let mut counted = 0_usize;
    for local in hemi_dirs {
        let dir = add(
            add(scale(u_axis, local[0]), scale(v_axis, local[1])),
            scale(smooth_n, local[2]),
        );
        if dot(dir, face_n) <= 0.02 {
            continue;
        }
        counted += 1;
        if !high
            .bvh
            .occluded(&high.tris, origin, dir, RAY_EPS, ao_radius, Some(hit_tri))
        {
            visible += 1;
        }
    }
    if counted == 0 {
        return 1.0;
    }
    usize_to_f64(visible) / usize_to_f64(counted)
}

fn fibonacci_hemisphere(samples: usize) -> Vec<V3> {
    if samples == 0 {
        return Vec::new();
    }
    let golden_angle = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    let total = usize_to_f64(samples);
    (0..samples)
        .map(|idx| {
            let fi = usize_to_f64(idx);
            let r_sq = ((fi + 0.5) / total).clamp(0.0, 0.999);
            let radius = r_sq.sqrt();
            let height = (1.0 - r_sq).sqrt();
            let theta = fi * golden_angle;
            let (sin_t, cos_t) = theta.sin_cos();
            [radius * cos_t, radius * sin_t, height]
        })
        .collect()
}

fn dilate_edges(
    size: usize,
    initial_filled: &[bool],
    passes: usize,
    normal_rgb: &mut [u8],
    ao_rgb: &mut [u8],
    curvature_rgb: &mut [u8],
) {
    let mut filled = initial_filled.to_vec();
    let mut next_filled = filled.clone();
    let mut next_norm = normal_rgb.to_vec();
    let mut next_ao = ao_rgb.to_vec();
    let mut next_curv = curvature_rgb.to_vec();

    for _ in 0..passes {
        let mut changed = false;
        next_filled.copy_from_slice(&filled);
        next_norm.copy_from_slice(normal_rgb);
        next_ao.copy_from_slice(ao_rgb);
        next_curv.copy_from_slice(curvature_rgb);

        for y in 0..size {
            let y_lo = y.saturating_sub(1);
            let y_hi = (y + 1).min(size - 1);
            for x in 0..size {
                let idx = y * size + x;
                if filled[idx] {
                    continue;
                }
                let x_lo = x.saturating_sub(1);
                let x_hi = (x + 1).min(size - 1);
                let (mut nr, mut ng, mut nb) = (0_u32, 0_u32, 0_u32);
                let (mut ao_sum, mut curv_sum, mut count) = (0_u32, 0_u32, 0_u32);
                for ny in y_lo..=y_hi {
                    for nx in x_lo..=x_hi {
                        let n_idx = ny * size + nx;
                        if filled[n_idx] {
                            let p = n_idx * 3;
                            nr += u32::from(normal_rgb[p]);
                            ng += u32::from(normal_rgb[p + 1]);
                            nb += u32::from(normal_rgb[p + 2]);
                            ao_sum += u32::from(ao_rgb[p]);
                            curv_sum += u32::from(curvature_rgb[p]);
                            count += 1;
                        }
                    }
                }
                if let Some(half) = count.checked_div(2).filter(|_| count > 0) {
                    let avg = |sum: u32, fallback: u8| -> u8 {
                        sum.saturating_add(half)
                            .checked_div(count)
                            .and_then(|v| u8::try_from(v).ok())
                            .unwrap_or(fallback)
                    };
                    let p = idx * 3;
                    next_norm[p] = avg(nr, 128);
                    next_norm[p + 1] = avg(ng, 128);
                    next_norm[p + 2] = avg(nb, 255);
                    let ao_v = avg(ao_sum, 255);
                    next_ao[p..p + 3].copy_from_slice(&[ao_v, ao_v, ao_v]);
                    let curv_v = avg(curv_sum, 128);
                    next_curv[p..p + 3].copy_from_slice(&[curv_v, curv_v, curv_v]);
                    next_filled[idx] = true;
                    changed = true;
                }
            }
        }

        filled.copy_from_slice(&next_filled);
        normal_rgb.copy_from_slice(&next_norm);
        ao_rgb.copy_from_slice(&next_ao);
        curvature_rgb.copy_from_slice(&next_curv);
        if !changed {
            break;
        }
    }
}

#[derive(Clone, Copy)]
struct LowTri {
    pos: [V3; 3],
    normal: [V3; 3],
    tangent: [V3; 3],
    sign: [f64; 3],
    uv: [[f64; 2]; 3],
    face_n: V3,
    mat: u16,
}

/// The low surface under one texel.
#[derive(Clone, Copy)]
pub(crate) struct LowSample {
    pub pos: V3,
    pub normal: V3,
    pub tangent: V3,
    pub bitangent: V3,
    /// The low face's material index, or [`NO_MATERIAL`].
    pub mat: u16,
    /// The width of one texel on the surface, in mesh units.
    pub texel: f64,
}

struct RawLowTri {
    face: u64,
    v: [u64; 3],
    pos: [V3; 3],
    uv: [[f64; 2]; 3],
    face_n: V3,
    handedness: i8,
}

type TangentAcc = BTreeMap<(u64, u64, u64, i8), (V3, V3)>;

fn collect_raw_low_triangles(low: &Mesh) -> (Vec<RawLowTri>, TangentAcc) {
    let mut raw_tris = Vec::with_capacity(low.model.faces.len() * 2);
    let mut acc: TangentAcc = BTreeMap::new();

    for (&face_id, corners) in &low.model.faces {
        let Some(face_uvs) = low.model.uvs.get(&face_id) else {
            continue;
        };
        if corners.len() < 3 {
            continue;
        }
        for k in 1..corners.len() - 1 {
            let v = [corners[0], corners[k], corners[k + 1]];
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                low.model.vertices.get(&v[0]),
                low.model.vertices.get(&v[1]),
                low.model.vertices.get(&v[2]),
            ) else {
                continue;
            };
            let (Some(&uv0), Some(&uv1), Some(&uv2)) = (
                face_uvs.get(&v[0]),
                face_uvs.get(&v[1]),
                face_uvs.get(&v[2]),
            ) else {
                continue;
            };
            let e1 = sub(p1, p0);
            let e2 = sub(p2, p0);
            let face_n = unit(cross(e1, e2)).unwrap_or([0.0, 1.0, 0.0]);
            let du1 = uv1[0] - uv0[0];
            let dv1 = uv1[1] - uv0[1];
            let du2 = uv2[0] - uv0[0];
            let dv2 = uv2[1] - uv0[1];
            let det = du1 * dv2 - du2 * dv1;
            let (t_tri, b_tri, handedness) = if det.abs() > 1.0e-18 {
                let inv = 1.0 / det;
                let t = unit(scale(sub(scale(e1, dv2), scale(e2, dv1)), inv))
                    .unwrap_or_else(|| fallback_tangent(face_n));
                let b = unit(scale(sub(scale(e2, du1), scale(e1, du2)), inv))
                    .unwrap_or_else(|| cross(face_n, t));
                let h = if dot(cross(face_n, t), b) < 0.0 {
                    -1_i8
                } else {
                    1_i8
                };
                (t, b, h)
            } else {
                let t = fallback_tangent(face_n);
                (t, cross(face_n, t), 1_i8)
            };

            let pts = [p0, p1, p2];
            let uvs = [uv0, uv1, uv2];
            for ci in 0..3 {
                let prev = pts[(ci + 2) % 3];
                let curr = pts[ci];
                let next = pts[(ci + 1) % 3];
                let d_a = unit(sub(prev, curr)).unwrap_or([1.0, 0.0, 0.0]);
                let d_b = unit(sub(next, curr)).unwrap_or([0.0, 1.0, 0.0]);
                let angle = dot(d_a, d_b).clamp(-1.0, 1.0).acos().max(1.0e-4);
                let key = (v[ci], uvs[ci][0].to_bits(), uvs[ci][1].to_bits(), handedness);
                let entry = acc.entry(key).or_insert(([0.0; 3], [0.0; 3]));
                entry.0 = add(entry.0, scale(t_tri, angle));
                entry.1 = add(entry.1, scale(b_tri, angle));
            }
            raw_tris.push(RawLowTri {
                face: face_id,
                v,
                pos: pts,
                uv: uvs,
                face_n,
                handedness,
            });
        }
    }
    (raw_tris, acc)
}

fn build_low_triangles(low: &Mesh, materials: Option<&BTreeMap<u64, u16>>) -> Result<Vec<LowTri>, String> {
    if low.model.faces.is_empty() {
        return Err("low-poly mesh has no faces".into());
    }
    // The low normals follow the renderers' rule: smooth across gentle edges,
    // split at edges sharper than HARD_EDGE_DEGREES. A map baked against
    // fully smoothed normals lit wrong at every hard corner.
    let corner_normals = low.corner_normals(crate::shade::HARD_EDGE_DEGREES);
    let (raw_tris, acc) = collect_raw_low_triangles(low);

    let mut out = Vec::with_capacity(raw_tris.len());
    for tri in raw_tris {
        let mut normals = [[0.0; 3]; 3];
        let mut tangents = [[0.0; 3]; 3];
        let mut signs = [1.0; 3];
        for ci in 0..3 {
            let n = corner_normals.get(&(tri.face, tri.v[ci])).copied().unwrap_or(tri.face_n);
            normals[ci] = n;
            let key = (
                tri.v[ci],
                tri.uv[ci][0].to_bits(),
                tri.uv[ci][1].to_bits(),
                tri.handedness,
            );
            let (t_acc, b_acc) = acc.get(&key).copied().unwrap_or(([0.0; 3], [0.0; 3]));
            let t_ortho = unit(sub(t_acc, scale(n, dot(n, t_acc))))
                .unwrap_or_else(|| fallback_tangent(n));
            tangents[ci] = t_ortho;
            signs[ci] = if dot(cross(n, t_ortho), b_acc) < 0.0 {
                -1.0
            } else {
                1.0
            };
        }
        out.push(LowTri {
            pos: tri.pos,
            normal: normals,
            tangent: tangents,
            sign: signs,
            uv: tri.uv,
            face_n: tri.face_n,
            mat: materials.and_then(|m| m.get(&tri.face)).copied().unwrap_or(NO_MATERIAL),
        });
    }
    Ok(out)
}

fn rasterize_low_uvs(low_tris: &[LowTri], size: usize) -> Vec<Option<LowSample>> {
    let mut grid = vec![None; size * size];
    let size_f = usize_to_f64(size);
    let max_idx = size - 1;

    for tri in low_tris {
        let p0 = [tri.uv[0][0] * size_f, tri.uv[0][1] * size_f];
        let p1 = [tri.uv[1][0] * size_f, tri.uv[1][1] * size_f];
        let p2 = [tri.uv[2][0] * size_f, tri.uv[2][1] * size_f];
        let area = (p1[0] - p0[0]) * (p2[1] - p0[1]) - (p2[0] - p0[0]) * (p1[1] - p0[1]);
        if area.abs() < 1.0e-12 {
            continue;
        }
        let inv_area = 1.0 / area;
        let world_area = length(cross(sub(tri.pos[1], tri.pos[0]), sub(tri.pos[2], tri.pos[0])));
        let texel = (world_area / area.abs()).sqrt();

        let min_x = p0[0].min(p1[0]).min(p2[0]);
        let max_x = p0[0].max(p1[0]).max(p2[0]);
        let min_y = p0[1].min(p1[1]).min(p2[1]);
        let max_y = p0[1].max(p1[1]).max(p2[1]);
        if max_x < 0.0 || max_y < 0.0 || min_x >= size_f || min_y >= size_f {
            continue;
        }

        let x0 = floor_clamped(min_x, max_idx);
        let x1 = floor_clamped(max_x, max_idx);
        let y0 = floor_clamped(min_y, max_idx);
        let y1 = floor_clamped(max_y, max_idx);

        for y in y0..=y1 {
            let cy = usize_to_f64(y) + 0.5;
            for x in x0..=x1 {
                let idx = y * size + x;
                if grid[idx].is_some() {
                    continue;
                }
                let cx = usize_to_f64(x) + 0.5;
                let w0 = ((p1[0] - cx) * (p2[1] - cy) - (p2[0] - cx) * (p1[1] - cy)) * inv_area;
                let w1 = ((p2[0] - cx) * (p0[1] - cy) - (p0[0] - cx) * (p2[1] - cy)) * inv_area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1.0e-6 || w1 < -1.0e-6 || w2 < -1.0e-6 {
                    continue;
                }
                let c0 = w0.max(0.0);
                let c1 = w1.max(0.0);
                let c2 = w2.max(0.0);
                let sum = c0 + c1 + c2;
                let (b0, b1, b2) = if sum > 0.0 {
                    (c0 / sum, c1 / sum, c2 / sum)
                } else {
                    (1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)
                };

                let pos = add(
                    add(scale(tri.pos[0], b0), scale(tri.pos[1], b1)),
                    scale(tri.pos[2], b2),
                );
                let normal = unit(add(
                    add(scale(tri.normal[0], b0), scale(tri.normal[1], b1)),
                    scale(tri.normal[2], b2),
                ))
                .unwrap_or(tri.face_n);
                let t_raw = add(
                    add(scale(tri.tangent[0], b0), scale(tri.tangent[1], b1)),
                    scale(tri.tangent[2], b2),
                );
                let tangent = unit(sub(t_raw, scale(normal, dot(normal, t_raw))))
                    .unwrap_or_else(|| fallback_tangent(normal));
                let sign = if b0 * tri.sign[0] + b1 * tri.sign[1] + b2 * tri.sign[2] < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                let bitangent = scale(cross(normal, tangent), sign);
                grid[idx] = Some(LowSample {
                    pos,
                    normal,
                    tangent,
                    bitangent,
                    mat: tri.mat,
                    texel,
                });
            }
        }
    }
    grid
}

fn smooth_vertex_normals(mesh: &Mesh) -> BTreeMap<u64, V3> {
    let mut sums: BTreeMap<u64, V3> = mesh.model.vertices.keys().map(|&v| (v, [0.0; 3])).collect();
    for corners in mesh.model.faces.values() {
        let pts: Vec<V3> = corners
            .iter()
            .filter_map(|v| mesh.model.vertices.get(v).copied())
            .collect();
        if pts.len() < 3 {
            continue;
        }
        let n = newell(&pts);
        for v in corners {
            if let Some(acc) = sums.get_mut(v) {
                *acc = add(*acc, n);
            }
        }
    }
    sums.into_iter()
        .map(|(v, n)| (v, unit(n).unwrap_or([0.0, 1.0, 0.0])))
        .collect()
}

/// Signed per-vertex mean curvature: positive on convex crests, negative in
/// concave pits, zero on flat surfaces. Uses the exact circular-arc estimator
/// `mean_j(-2 * dot(p_j - p_i, n_i) / |p_j - p_i|^2)`.
fn vertex_curvatures(mesh: &Mesh, normals: &BTreeMap<u64, V3>) -> BTreeMap<u64, f64> {
    let mut neighbours: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        let len = corners.len();
        if len < 3 {
            continue;
        }
        for i in 0..len {
            let a = corners[i];
            let b = corners[(i + 1) % len];
            if a != b {
                neighbours.entry(a).or_default().insert(b);
                neighbours.entry(b).or_default().insert(a);
            }
        }
    }
    let mut out = BTreeMap::new();
    for (&v, &p) in &mesh.model.vertices {
        let n = normals.get(&v).copied().unwrap_or([0.0, 1.0, 0.0]);
        let Some(ring) = neighbours.get(&v) else {
            out.insert(v, 0.0);
            continue;
        };
        let mut sum = 0.0;
        let mut count = 0_usize;
        for &nb in ring {
            let Some(&q) = mesh.model.vertices.get(&nb) else {
                continue;
            };
            let d = sub(q, p);
            let d2 = dot(d, d);
            if d2 > 1.0e-18 {
                sum += -2.0 * dot(d, n) / d2;
                count += 1;
            }
        }
        out.insert(
            v,
            if count > 0 {
                sum / usize_to_f64(count)
            } else {
                0.0
            },
        );
    }
    out
}

#[derive(Clone, Copy)]
struct HighTri {
    p: [V3; 3],
    n: [V3; 3],
    c: [f64; 3],
    face_n: V3,
    mat: u16,
}

impl HighTri {
    fn bounds(&self) -> Aabb {
        let mut b = Aabb::EMPTY;
        for pt in self.p {
            b.grow(pt);
        }
        b
    }
}

struct HighMesh {
    tris: Vec<HighTri>,
    bvh: Bvh,
    diag: f64,
}

impl HighMesh {
    fn build(high: &Mesh, materials: Option<&BTreeMap<u64, u16>>) -> Result<Self, String> {
        if high.model.faces.is_empty() {
            return Err("high-poly mesh has no faces".into());
        }
        let normals = smooth_vertex_normals(high);
        let curvatures = vertex_curvatures(high, &normals);
        // The shading normal of the high surface: smooth across gentle edges,
        // split at hard ones, by the same rule as the low (a hard 90 degree
        // corner of a master is a corner, not a curve to blend across).
        let corner_normals = high.corner_normals(crate::shade::HARD_EDGE_DEGREES);
        let mut tris = Vec::with_capacity(high.model.faces.len() * 2);
        let mut all_bounds = Aabb::EMPTY;

        for (face, corners) in &high.model.faces {
            if corners.len() < 3 {
                continue;
            }
            let mat = materials.and_then(|m| m.get(face)).copied().unwrap_or(NO_MATERIAL);
            for k in 1..corners.len() - 1 {
                let ids = [corners[0], corners[k], corners[k + 1]];
                let (Some(&p0), Some(&p1), Some(&p2)) = (
                    high.model.vertices.get(&ids[0]),
                    high.model.vertices.get(&ids[1]),
                    high.model.vertices.get(&ids[2]),
                ) else {
                    continue;
                };
                let Some(face_n) = unit(cross(sub(p1, p0), sub(p2, p0))) else {
                    continue;
                };
                let n = ids.map(|v| corner_normals.get(&(*face, v)).copied().unwrap_or(face_n));
                let c = [
                    curvatures.get(&ids[0]).copied().unwrap_or(0.0),
                    curvatures.get(&ids[1]).copied().unwrap_or(0.0),
                    curvatures.get(&ids[2]).copied().unwrap_or(0.0),
                ];
                all_bounds.grow(p0);
                all_bounds.grow(p1);
                all_bounds.grow(p2);
                tris.push(HighTri {
                    p: [p0, p1, p2],
                    n,
                    c,
                    face_n,
                    mat,
                });
            }
        }
        if tris.is_empty() {
            return Err("high-poly mesh has no non-degenerate triangles".into());
        }
        let diag = length(sub(all_bounds.max, all_bounds.min));
        let bvh = Bvh::build(&tris);
        Ok(Self { tris, bvh, diag })
    }
}

#[derive(Clone, Copy, Debug)]
struct Aabb {
    min: V3,
    max: V3,
}

impl Aabb {
    const EMPTY: Self = Self {
        min: [f64::INFINITY; 3],
        max: [f64::NEG_INFINITY; 3],
    };

    fn grow(&mut self, p: V3) {
        for k in 0..3 {
            self.min[k] = self.min[k].min(p[k]);
            self.max[k] = self.max[k].max(p[k]);
        }
    }

    fn union(mut self, other: &Self) -> Self {
        self.grow(other.min);
        self.grow(other.max);
        self
    }

    fn centre(&self) -> V3 {
        [
            f64::midpoint(self.min[0], self.max[0]),
            f64::midpoint(self.min[1], self.max[1]),
            f64::midpoint(self.min[2], self.max[2]),
        ]
    }

    fn is_empty(&self) -> bool {
        self.min[0] > self.max[0] || self.min[1] > self.max[1] || self.min[2] > self.max[2]
    }

    fn half_area(&self) -> f64 {
        if self.is_empty() {
            return 0.0;
        }
        let dx = self.max[0] - self.min[0];
        let dy = self.max[1] - self.min[1];
        let dz = self.max[2] - self.min[2];
        dx * dy + dy * dz + dz * dx
    }

    fn distance2(&self, p: V3) -> f64 {
        let mut d2 = 0.0;
        for k in 0..3 {
            let d = (self.min[k] - p[k]).max(p[k] - self.max[k]).max(0.0);
            d2 += d * d;
        }
        d2
    }
}

#[derive(Clone, Copy)]
struct Node {
    bounds: Aabb,
    /// Leaf: start index into `order`. Inner: index of right child (left is `me + 1`).
    first: usize,
    /// Non-zero for leaf, 0 for inner node.
    count: usize,
}

struct Bvh {
    nodes: Vec<Node>,
    order: Vec<usize>,
}

#[derive(Clone, Copy)]
struct RayQuery {
    origin: V3,
    dir: V3,
    t_min: f64,
    t_max: f64,
    cull: Cull,
    skip_tri: Option<usize>,
}

/// Which side of a triangle a ray does not hit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cull {
    /// Faces whose front looks along the ray.
    Back,
    /// Faces whose front looks against the ray.
    Front,
    None,
}

#[derive(Clone, Copy)]
struct RayHit {
    tri: usize,
    t: f64,
    u: f64,
    v: f64,
}

impl Bvh {
    fn build(tris: &[HighTri]) -> Self {
        let bounds: Vec<Aabb> = tris.iter().map(HighTri::bounds).collect();
        let centres: Vec<V3> = bounds.iter().map(Aabb::centre).collect();
        let mut order: Vec<usize> = (0..tris.len()).collect();
        let mut nodes = Vec::with_capacity(tris.len().max(1) * 2);
        if !tris.is_empty() {
            build_node(&mut nodes, &mut order, 0, tris.len(), &bounds, &centres);
        }
        Self { nodes, order }
    }

    fn intersect(&self, tris: &[HighTri], query: RayQuery) -> Option<RayHit> {
        let mut best: Option<RayHit> = None;
        let mut limit = query.t_max;
        self.walk(query.origin, query.dir, &mut limit, &mut |idx, lim| {
            if query.skip_tri == Some(idx) {
                return false;
            }
            let reach = if best.is_some() { lim.next_up() } else { *lim };
            if let Some(hit) = hit_triangle(
                &tris[idx],
                idx,
                RayQuery {
                    t_max: reach,
                    ..query
                },
            ) {
                let better = best.is_none_or(|b| match hit.t.total_cmp(&b.t) {
                    std::cmp::Ordering::Less => true,
                    std::cmp::Ordering::Equal => idx < b.tri,
                    std::cmp::Ordering::Greater => false,
                });
                if better {
                    *lim = hit.t;
                    best = Some(hit);
                }
            }
            false
        });
        best
    }

    fn occluded(
        &self,
        tris: &[HighTri],
        origin: V3,
        dir: V3,
        t_min: f64,
        t_max: f64,
        skip_tri: Option<usize>,
    ) -> bool {
        let mut limit = t_max;
        let mut found = false;
        self.walk(origin, dir, &mut limit, &mut |idx, lim| {
            if skip_tri == Some(idx) {
                return false;
            }
            let query = RayQuery {
                origin,
                dir,
                t_min,
                t_max: *lim,
                cull: Cull::None,
                skip_tri,
            };
            found = hit_triangle(&tris[idx], idx, query).is_some();
            found
        });
        found
    }

    fn closest(&self, tris: &[HighTri], point: V3, max_dist: f64) -> Option<SurfaceHit> {
        if self.nodes.is_empty() {
            return None;
        }
        let mut best: Option<SurfaceHit> = None;
        let mut best_d2 = max_dist * max_dist;
        let mut stack = Vec::with_capacity(64);
        stack.push(0_usize);
        while let Some(node_idx) = stack.pop() {
            let node = &self.nodes[node_idx];
            if node.bounds.distance2(point) > best_d2 {
                continue;
            }
            if node.count > 0 {
                for &idx in &self.order[node.first..node.first + node.count] {
                    let (near_pt, bary_u, bary_v) =
                        closest_on_triangle_bary(point, tris[idx].p);
                    let delta = sub(near_pt, point);
                    let dist2 = dot(delta, delta);
                    let closer = match dist2.total_cmp(&best_d2) {
                        std::cmp::Ordering::Less => true,
                        std::cmp::Ordering::Equal => best.as_ref().is_none_or(|b| idx < b.tri),
                        std::cmp::Ordering::Greater => false,
                    };
                    if closer {
                        best_d2 = dist2;
                        best = Some(SurfaceHit {
                            tri: idx,
                            pos: near_pt,
                            u: bary_u,
                            v: bary_v,
                            distance: dist2.sqrt(),
                        });
                    }
                }
            } else {
                let left = node_idx + 1;
                let right = node.first;
                let dl = self.nodes[left].bounds.distance2(point);
                let dr = self.nodes[right].bounds.distance2(point);
                if dl < dr {
                    stack.push(right);
                    stack.push(left);
                } else {
                    stack.push(left);
                    stack.push(right);
                }
            }
        }
        best
    }

    fn walk(
        &self,
        origin: V3,
        dir: V3,
        limit: &mut f64,
        visit: &mut dyn FnMut(usize, &mut f64) -> bool,
    ) {
        if self.nodes.is_empty() {
            return;
        }
        let inv = [1.0 / dir[0], 1.0 / dir[1], 1.0 / dir[2]];
        let mut stack = [0_usize; 128];
        let mut top = 1_usize;
        while top > 0 {
            top -= 1;
            let n = stack[top];
            let node = &self.nodes[n];
            if slab(&node.bounds, origin, inv, *limit).is_none() {
                continue;
            }
            if node.count > 0 {
                for &idx in &self.order[node.first..node.first + node.count] {
                    if visit(idx, limit) {
                        return;
                    }
                }
                continue;
            }
            let left = n + 1;
            let right = node.first;
            let tl = slab(&self.nodes[left].bounds, origin, inv, *limit);
            let tr = slab(&self.nodes[right].bounds, origin, inv, *limit);
            let (near, far) = match (tl, tr) {
                (Some(a), Some(b)) if b < a => (Some(right), Some(left)),
                (Some(_), Some(_)) => (Some(left), Some(right)),
                (Some(_), None) => (Some(left), None),
                (None, Some(_)) => (Some(right), None),
                (None, None) => (None, None),
            };
            for child in [far, near].into_iter().flatten() {
                if top < stack.len() {
                    stack[top] = child;
                    top += 1;
                }
            }
        }
    }
}

fn slab(b: &Aabb, origin: V3, inv: V3, limit: f64) -> Option<f64> {
    let mut t0 = 0.0_f64;
    let mut t1 = limit;
    for k in 0..3 {
        let mut ta = (b.min[k] - origin[k]) * inv[k];
        let mut tb = (b.max[k] - origin[k]) * inv[k];
        if ta > tb {
            std::mem::swap(&mut ta, &mut tb);
        }
        if ta.is_nan() || tb.is_nan() {
            continue;
        }
        t0 = t0.max(ta);
        t1 = t1.min(tb);
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

fn hit_triangle(tri: &HighTri, index: usize, query: RayQuery) -> Option<RayHit> {
    let [v0, v1, v2] = tri.p;
    let edge1 = sub(v1, v0);
    let edge2 = sub(v2, v0);
    let pvec = cross(query.dir, edge2);
    let det = dot(edge1, pvec);
    let back = det < 0.0;
    let culled = match query.cull {
        Cull::Back => back,
        Cull::Front => !back,
        Cull::None => false,
    };
    if det.abs() < 1.0e-15 || culled {
        return None;
    }
    let inv = 1.0 / det;
    let tvec = sub(query.origin, v0);
    let bary_u = dot(tvec, pvec) * inv;
    if !(0.0..=1.0).contains(&bary_u) {
        return None;
    }
    let qvec = cross(tvec, edge1);
    let bary_v = dot(query.dir, qvec) * inv;
    if bary_v < 0.0 || bary_u + bary_v > 1.0 {
        return None;
    }
    let dist = dot(edge2, qvec) * inv;
    if dist < query.t_min || dist > query.t_max {
        return None;
    }
    Some(RayHit {
        tri: index,
        t: dist,
        u: bary_u,
        v: bary_v,
    })
}

/// Closest point on triangle `[v0, v1, v2]` with barycentric weights `(u, v)` of
/// corners `v1` and `v2` (Ericson, Real-Time Collision Detection 5.1.5).
fn closest_on_triangle_bary(point: V3, tri: [V3; 3]) -> (V3, f64, f64) {
    let [v0, v1, v2] = tri;
    let ab = sub(v1, v0);
    let ac = sub(v2, v0);
    let ap = sub(point, v0);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (v0, 0.0, 0.0);
    }
    let bp = sub(point, v1);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (v1, 1.0, 0.0);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let frac = d1 / (d1 - d3);
        return (add(v0, scale(ab, frac)), frac, 0.0);
    }
    let cp = sub(point, v2);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (v2, 0.0, 1.0);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let frac = d2 / (d2 - d6);
        return (add(v0, scale(ac, frac)), 0.0, frac);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let frac = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(v1, scale(sub(v2, v1), frac)), 1.0 - frac, frac);
    }
    let denom = 1.0 / (va + vb + vc);
    let bary_u = vb * denom;
    let bary_v = vc * denom;
    (add(v0, add(scale(ab, bary_u), scale(ac, bary_v))), bary_u, bary_v)
}

fn build_node(
    nodes: &mut Vec<Node>,
    order: &mut [usize],
    start: usize,
    end: usize,
    bounds: &[Aabb],
    centres: &[V3],
) -> usize {
    let me = nodes.len();
    let mut box_all = Aabb::EMPTY;
    let mut box_c = Aabb::EMPTY;
    for &i in &order[start..end] {
        box_all = box_all.union(&bounds[i]);
        box_c.grow(centres[i]);
    }
    let count = end - start;
    nodes.push(Node {
        bounds: box_all,
        first: start,
        count,
    });
    if count <= LEAF {
        return me;
    }

    let mut best: Option<(f64, usize, f64)> = None;
    for axis in 0..3 {
        let lo = box_c.min[axis];
        let hi = box_c.max[axis];
        let extent = hi - lo;
        if extent <= 1.0e-15 {
            continue;
        }
        let mut bin_box = [Aabb::EMPTY; BINS];
        let mut bin_n = [0_usize; BINS];
        let k = usize_to_f64(BINS) / extent;
        for &i in &order[start..end] {
            let b = floor_clamped((centres[i][axis] - lo) * k, BINS - 1);
            bin_box[b] = bin_box[b].union(&bounds[i]);
            bin_n[b] += 1;
        }
        let mut right_area = [0.0_f64; BINS];
        let mut right_n = [0_usize; BINS];
        let (mut acc, mut n) = (Aabb::EMPTY, 0_usize);
        for b in (1..BINS).rev() {
            if bin_n[b] > 0 {
                acc = acc.union(&bin_box[b]);
            }
            n += bin_n[b];
            right_area[b] = acc.half_area();
            right_n[b] = n;
        }
        let (mut acc, mut n) = (Aabb::EMPTY, 0_usize);
        for b in 0..BINS - 1 {
            if bin_n[b] > 0 {
                acc = acc.union(&bin_box[b]);
            }
            n += bin_n[b];
            if n == 0 || right_n[b + 1] == 0 {
                continue;
            }
            let cost = acc.half_area() * usize_to_f64(n)
                + right_area[b + 1] * usize_to_f64(right_n[b + 1]);
            if best.is_none_or(|(c, _, _)| cost < c) {
                best = Some((cost, axis, lo + usize_to_f64(b + 1) / k));
            }
        }
    }

    let leaf_cost = box_all.half_area() * usize_to_f64(count);
    let split = match best {
        Some((cost, axis, at)) if cost < leaf_cost || count > 16 => {
            let slice = &mut order[start..end];
            let mut left = 0_usize;
            for j in 0..slice.len() {
                if centres[slice[j]][axis] < at {
                    slice.swap(left, j);
                    left += 1;
                }
            }
            if left == 0 || left == slice.len() {
                count / 2
            } else {
                left
            }
        }
        _ if count > 16 => count / 2,
        _ => return me,
    };

    nodes[me].count = 0;
    build_node(nodes, order, start, start + split, bounds, centres);
    let right = build_node(nodes, order, start + split, end, bounds, centres);
    nodes[me].first = right;
    me
}

fn fallback_tangent(n: V3) -> V3 {
    let up = if n[1].abs() < 0.9 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    unit(cross(up, n)).unwrap_or([1.0, 0.0, 0.0])
}

pub(crate) fn usize_to_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

pub(crate) fn floor_clamped(v: f64, limit: usize) -> usize {
    if v <= 0.0 || !v.is_finite() {
        return 0;
    }
    if v >= usize_to_f64(limit) {
        return limit;
    }
    let mut lo = 0_usize;
    let mut hi = limit;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if usize_to_f64(mid) <= v {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}

pub(crate) fn to_u8(v: f64) -> u8 {
    let x = v.round().clamp(0.0, 255.0);
    let mut lo = 0_u8;
    let mut hi = 255_u8;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if f64::from(mid) < x {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}
