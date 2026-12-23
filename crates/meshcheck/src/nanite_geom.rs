//! Geometry measurement helpers for UE5 Nanite readiness checks.

use std::collections::{BTreeMap, BTreeSet};

use crate::model::{count, cross, dot, length, newell, sub, Model};
use crate::nanite::{
    FoliageReport, OversizedPart, SliverFace, ALPHA_CARD_MIN_AREA_M2, OVERLAP_CENTROID_TOL_M,
    OVERLAP_NORMAL_DOT_MIN, SLIVER_ASPECT_LIMIT, SLIVER_MIN_ANGLE_DEG, ZERO_AREA_EPS,
};
use crate::uv;

pub(crate) struct GeometrySplit {
    pub(crate) render_faces: Vec<u64>,
    pub(crate) render_vertices: BTreeSet<u64>,
    pub(crate) render_triangles: usize,
    pub(crate) has_collision_faces: bool,
    pub(crate) collision_shapes: usize,
    pub(crate) collision_proxy_triangles: usize,
}

pub(crate) fn is_collision_object(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("ucx_")
        || lower.starts_with("ubx_")
        || lower.starts_with("usp_")
        || lower.starts_with("ucp_")
        || lower.starts_with("col_")
        || lower == "collision"
        || lower.ends_with("_col")
        || lower.ends_with("_collision")
        || lower.ends_with("_collider")
        || lower.ends_with("_proxy")
}

pub(crate) fn partition_geometry(model: &Model) -> GeometrySplit {
    let mut collision_verts = BTreeSet::new();
    let mut collision_object_count = 0_usize;
    for obj in model.objects.values() {
        if is_collision_object(&obj.name) {
            collision_object_count += 1;
            collision_verts.extend(obj.vertices.iter().copied());
        }
    }
    let mut render_faces = Vec::new();
    let mut render_vertices = BTreeSet::new();
    let mut render_triangles = 0_usize;
    let mut collision_face_triangles = 0_usize;
    let mut has_collision_faces = false;
    for (&id, corners) in &model.faces {
        let tris = corners.len().saturating_sub(2);
        let is_col_face = !corners.is_empty()
            && !collision_verts.is_empty()
            && corners.iter().all(|v| collision_verts.contains(v));
        if is_col_face {
            has_collision_faces = true;
            collision_face_triangles += tris;
        } else {
            render_faces.push(id);
            render_vertices.extend(corners.iter().copied());
            render_triangles += tris;
        }
    }
    let meta = model.collision.as_ref();
    let collision_shapes = collision_object_count + meta.map_or(0, |m| m.shapes);
    let collision_proxy_triangles = collision_face_triangles + meta.map_or(0, |m| m.triangles);
    GeometrySplit {
        render_faces,
        render_vertices,
        render_triangles,
        has_collision_faces,
        collision_shapes,
        collision_proxy_triangles,
    }
}

fn triangle_metrics(p0: [f64; 3], p1: [f64; 3], p2: [f64; 3]) -> (f64, f64, f64) {
    let e0 = sub(p1, p0);
    let e1 = sub(p2, p1);
    let e2 = sub(p0, p2);
    let l0 = length(e0);
    let l1 = length(e1);
    let l2 = length(e2);
    let area = 0.5 * length(cross(e0, sub(p2, p0)));
    let max_edge = l0.max(l1).max(l2);
    let aspect = if max_edge > 1e-15 && area > 1e-15 {
        (max_edge * max_edge) / (2.0 * area)
    } else {
        f64::INFINITY
    };
    let angle = |u: [f64; 3], v: [f64; 3]| -> f64 {
        let denom = length(u) * length(v);
        if denom <= 1e-15 {
            0.0
        } else {
            (dot(u, v) / denom).clamp(-1.0, 1.0).acos().to_degrees()
        }
    };
    let a0 = angle(sub(p1, p0), sub(p2, p0));
    let a1 = angle(sub(p0, p1), sub(p2, p1));
    let a2 = angle(sub(p0, p2), sub(p1, p2));
    (area, aspect, a0.min(a1).min(a2))
}

pub(crate) fn measure_triangles(
    model: &Model,
    render_faces: &[u64],
) -> (f64, f64, f64, Vec<SliverFace>) {
    let mut area_sum = 0.0_f64;
    let mut worst_aspect = 0.0_f64;
    let mut global_min_angle = 180.0_f64;
    let mut slivers = Vec::new();
    for &id in render_faces {
        let Some(corners) = model.faces.get(&id) else {
            continue;
        };
        let Some(points) = model.corners(corners) else {
            continue;
        };
        if points.len() < 3 {
            continue;
        }
        let mut face_worst_aspect = 0.0_f64;
        let mut face_min_angle = 180.0_f64;
        for i in 1..points.len() - 1 {
            let (area, aspect, min_angle) = triangle_metrics(points[0], points[i], points[i + 1]);
            if area.is_finite() {
                area_sum += area;
            }
            face_worst_aspect = face_worst_aspect.max(aspect);
            face_min_angle = face_min_angle.min(min_angle);
        }
        worst_aspect = worst_aspect.max(face_worst_aspect);
        global_min_angle = global_min_angle.min(face_min_angle);
        if face_worst_aspect > SLIVER_ASPECT_LIMIT || face_min_angle < SLIVER_MIN_ANGLE_DEG {
            slivers.push(SliverFace {
                face: id,
                aspect_ratio: face_worst_aspect,
                min_angle_deg: face_min_angle,
            });
        }
    }
    if render_faces.is_empty() {
        global_min_angle = 0.0;
    }
    slivers.sort_by(|a, b| {
        b.aspect_ratio
            .total_cmp(&a.aspect_ratio)
            .then_with(|| a.face.cmp(&b.face))
    });
    (area_sum, worst_aspect, global_min_angle, slivers)
}

struct FacePlane {
    id: u64,
    centroid: [f64; 3],
    normal: [f64; 3],
}

fn quantize_mm(v: f64) -> Option<i64> {
    if !v.is_finite() {
        return None;
    }
    let scaled = (v * 1000.0).round();
    let normalized = if scaled.abs() < 0.5 { 0.0 } else { scaled };
    format!("{normalized:.0}").parse::<i64>().ok()
}

pub(crate) fn find_overlapping_faces(model: &Model, render_faces: &[u64]) -> Vec<[u64; 2]> {
    let mut grid: BTreeMap<(i64, i64, i64), Vec<FacePlane>> = BTreeMap::new();
    let mut planes = Vec::new();
    for &id in render_faces {
        let Some(corners) = model.faces.get(&id) else {
            continue;
        };
        let Some(points) = model.corners(corners) else {
            continue;
        };
        if points.len() < 3 {
            continue;
        }
        let n_raw = newell(&points);
        let n_len = length(n_raw);
        if n_len * 0.5 <= ZERO_AREA_EPS || !n_len.is_finite() {
            continue;
        }
        let normal = [n_raw[0] / n_len, n_raw[1] / n_len, n_raw[2] / n_len];
        let inv_n = 1.0 / count(points.len());
        let sum = points
            .iter()
            .fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
        let centroid = [sum[0] * inv_n, sum[1] * inv_n, sum[2] * inv_n];
        let (Some(qx), Some(qy), Some(qz)) = (
            quantize_mm(centroid[0]),
            quantize_mm(centroid[1]),
            quantize_mm(centroid[2]),
        ) else {
            continue;
        };
        grid.entry((qx, qy, qz)).or_default().push(FacePlane {
            id,
            centroid,
            normal,
        });
        planes.push((
            (qx, qy, qz),
            FacePlane {
                id,
                centroid,
                normal,
            },
        ));
    }
    let mut overlaps = Vec::new();
    for ((qx, qy, qz), a) in &planes {
        for dx in -1_i64..=1 {
            for dy in -1_i64..=1 {
                for dz in -1_i64..=1 {
                    let key = (
                        qx.saturating_add(dx),
                        qy.saturating_add(dy),
                        qz.saturating_add(dz),
                    );
                    let Some(bucket) = grid.get(&key) else {
                        continue;
                    };
                    for b in bucket {
                        if b.id <= a.id {
                            continue;
                        }
                        if length(sub(a.centroid, b.centroid)) <= OVERLAP_CENTROID_TOL_M
                            && dot(a.normal, b.normal).abs() >= OVERLAP_NORMAL_DOT_MIN
                        {
                            overlaps.push([a.id, b.id]);
                        }
                    }
                }
            }
        }
    }
    overlaps.sort_unstable();
    overlaps.dedup();
    overlaps
}

fn bounds_of_points<'a>(points: impl Iterator<Item = &'a [f64; 3]>) -> (f64, bool) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut any = false;
    for p in points {
        if !p.iter().all(|c| c.is_finite()) {
            return (f64::NAN, true);
        }
        any = true;
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    if !any {
        return (0.0, false);
    }
    (length(sub(max, min)), false)
}

pub(crate) fn measure_bounds(model: &Model, render_vertices: &BTreeSet<u64>) -> (f64, bool) {
    if render_vertices.is_empty() {
        bounds_of_points(model.vertices.values())
    } else {
        bounds_of_points(render_vertices.iter().filter_map(|id| model.vertices.get(id)))
    }
}

pub(crate) fn check_part_extents(
    model: &Model,
    whole_diagonal: f64,
    limit: f64,
) -> (f64, Vec<OversizedPart>) {
    let mut max_diag = 0.0_f64;
    let mut oversized = Vec::new();
    let mut saw_render_object = false;
    for obj in model.objects.values() {
        if is_collision_object(&obj.name) || obj.vertices.is_empty() {
            continue;
        }
        saw_render_object = true;
        let (diag, non_finite) =
            bounds_of_points(obj.vertices.iter().filter_map(|v| model.vertices.get(v)));
        if non_finite {
            continue;
        }
        max_diag = max_diag.max(diag);
        if diag > limit {
            oversized.push(OversizedPart {
                name: obj.name.clone(),
                diagonal_m: diag,
            });
        }
    }
    if !saw_render_object && whole_diagonal.is_finite() {
        max_diag = whole_diagonal;
        if whole_diagonal > limit {
            oversized.push(OversizedPart {
                name: "<mesh>".into(),
                diagonal_m: whole_diagonal,
            });
        }
    }
    oversized.sort_by(|a, b| {
        b.diagonal_m
            .total_cmp(&a.diagonal_m)
            .then_with(|| a.name.cmp(&b.name))
    });
    (max_diag, oversized)
}

pub(crate) fn check_render_uvs(
    model: &Model,
    render_faces: &[u64],
    has_collision_faces: bool,
) -> uv::Uv {
    if !has_collision_faces {
        return uv::check(model, None);
    }
    let render_model = Model {
        vertices: model.vertices.clone(),
        faces: render_faces
            .iter()
            .filter_map(|id| model.faces.get(id).map(|c| (*id, c.clone())))
            .collect(),
        uvs: render_faces
            .iter()
            .filter_map(|id| model.uvs.get(id).map(|u| (*id, u.clone())))
            .collect(),
        ..Model::default()
    };
    uv::check(&render_model, None)
}

fn uf_find(parent: &mut BTreeMap<u64, u64>, id: u64) -> u64 {
    let mut at = id;
    while let Some(&up) = parent.get(&at) {
        if up == at {
            break;
        }
        at = up;
    }
    parent.insert(id, at);
    at
}

fn face_is_flat_normal(points: &[[f64; 3]]) -> Option<[f64; 3]> {
    if points.len() < 3 {
        return None;
    }
    let n0 = cross(sub(points[1], points[0]), sub(points[2], points[0]));
    let l0 = length(n0);
    if l0 <= ZERO_AREA_EPS {
        return None;
    }
    let unit0 = [n0[0] / l0, n0[1] / l0, n0[2] / l0];
    for i in 2..points.len() - 1 {
        let ni = cross(sub(points[i], points[0]), sub(points[i + 1], points[0]));
        let li = length(ni);
        if li <= ZERO_AREA_EPS {
            continue;
        }
        let unit_i = [ni[0] / li, ni[1] / li, ni[2] / li];
        if dot(unit0, unit_i).abs() < OVERLAP_NORMAL_DOT_MIN {
            return None;
        }
    }
    Some(unit0)
}

pub(crate) fn check_foliage(
    model: &Model,
    render_faces: &[u64],
    render_triangles: usize,
) -> FoliageReport {
    let mut parent: BTreeMap<u64, u64> = render_faces.iter().map(|&id| (id, id)).collect();
    let mut vert_owner: BTreeMap<u64, u64> = BTreeMap::new();
    for &id in render_faces {
        let Some(corners) = model.faces.get(&id) else {
            continue;
        };
        for &v in corners {
            if let Some(&other) = vert_owner.get(&v) {
                let ra = uf_find(&mut parent, id);
                let rb = uf_find(&mut parent, other);
                parent.insert(ra, rb);
            } else {
                vert_owner.insert(v, id);
            }
        }
    }
    let mut components: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &id in render_faces {
        let root = uf_find(&mut parent, id);
        components.entry(root).or_default().push(id);
    }
    let mut alpha_card_faces = Vec::new();
    for faces in components.values() {
        let mut tris = 0_usize;
        let mut area = 0.0_f64;
        let mut ref_normal: Option<[f64; 3]> = None;
        let mut flat = true;
        for &fid in faces {
            let Some(corners) = model.faces.get(&fid) else {
                flat = false;
                break;
            };
            tris += corners.len().saturating_sub(2);
            let Some(points) = model.corners(corners) else {
                flat = false;
                break;
            };
            area += 0.5 * length(newell(&points));
            let Some(normal) = face_is_flat_normal(&points) else {
                flat = false;
                break;
            };
            if let Some(prev) = ref_normal {
                if dot(prev, normal).abs() < OVERLAP_NORMAL_DOT_MIN {
                    flat = false;
                    break;
                }
            } else {
                ref_normal = Some(normal);
            }
        }
        if flat && tris <= 2 && area >= ALPHA_CARD_MIN_AREA_M2 {
            alpha_card_faces.extend(faces.iter().copied());
        }
    }
    alpha_card_faces.sort_unstable();
    let render_objects = model
        .objects
        .values()
        .filter(|o| !is_collision_object(&o.name) && !o.vertices.is_empty())
        .count();
    let assembly_parts = if render_objects > 0 {
        render_objects
    } else {
        usize::from(render_triangles > 0)
    };
    FoliageReport {
        alpha_card_faces,
        assembly_parts,
        has_skeleton: !model.bones.is_empty(),
        assembly_ready: assembly_parts >= 2,
    }
}
