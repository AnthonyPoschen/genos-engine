//! Laplacian bone-heat automatic skin weights (Baran & Popović, 2007).
//!
//! Computes symmetric positive-definite cotangent Laplacian diffusion over
//! mesh connected components with ray-visibility bone association so weights
//! follow mesh topology and do not bleed across air gaps.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::model::Influence;

use crate::sparse::{dissect, Factor};
use crate::vec3::{cross, dot, length, sub, V3};
use crate::Mesh;

const HEAT_CONDUCTANCE: f64 = 1.0;
const LEAF_TRIS: usize = 8;
// Three mutually orthogonal, non-axis-aligned unit directions to avoid grazing creases.
const ENCLOSE_AXES: [V3; 3] = [
    [0.819_152_044_288_992, 0.422_618_261_740_699, 0.387_514_828_234_644],
    [-0.487_123_298_443_698, 0.869_104_124_595_639, 0.085_831_420_023_061],
    [-0.300_501_726_383_275, -0.258_819_045_102_521, 0.918_003_901_358_356],
];

#[derive(Clone, Copy)]
struct Tri {
    verts: [u64; 3],
    p: [V3; 3],
    normal: V3,
    min: V3,
    max: V3,
    centroid: V3,
}

enum BvhNode {
    Leaf {
        min: V3,
        max: V3,
        start: usize,
        end: usize,
    },
    Branch {
        min: V3,
        max: V3,
        left: usize,
        right: usize,
    },
}

struct TriBvh {
    tris: Vec<Tri>,
    nodes: Vec<BvhNode>,
}

impl TriBvh {
    fn build(mut tris: Vec<Tri>) -> Self {
        let mut nodes = Vec::new();
        if !tris.is_empty() {
            let len = tris.len();
            Self::build_node(&mut tris, &mut nodes, 0, len);
        }
        Self { tris, nodes }
    }

    fn build_node(tris: &mut [Tri], nodes: &mut Vec<BvhNode>, start: usize, end: usize) -> usize {
        let (min, max) = bounds_of(&tris[start..end]);
        let idx = nodes.len();
        if end - start <= LEAF_TRIS {
            nodes.push(BvhNode::Leaf { min, max, start, end });
            return idx;
        }
        let (mut cmin, mut cmax) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for t in &tris[start..end] {
            for k in 0..3 {
                cmin[k] = cmin[k].min(t.centroid[k]);
                cmax[k] = cmax[k].max(t.centroid[k]);
            }
        }
        let axis = (0..3)
            .max_by(|&a, &b| (cmax[a] - cmin[a]).total_cmp(&(cmax[b] - cmin[b])))
            .unwrap_or(0);
        let mid = start + (end - start) / 2;
        tris[start..end].sort_by(|a, b| {
            a.centroid[axis]
                .total_cmp(&b.centroid[axis])
                .then(a.verts.cmp(&b.verts))
        });
        nodes.push(BvhNode::Leaf { min, max, start, end });
        let left = Self::build_node(tris, nodes, start, mid);
        let right = Self::build_node(tris, nodes, mid, end);
        nodes[idx] = BvhNode::Branch { min, max, left, right };
        idx
    }

    /// True when the open segment `(origin, target)` enters a front-facing triangle
    /// (not incident to `vid`), i.e. crosses from outside into a surface across an air gap.
    /// Back-face hits (such as traversing the thin inner wall of a solidified garment
    /// straight inward toward its enclosed bone) are not treated as occluders.
    fn is_occluded(&self, vid: u64, origin: V3, target: V3) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let dir = sub(target, origin);
        if dot(dir, dir) <= 1e-18 {
            return false;
        }
        let mut stack = vec![0usize];
        while let Some(idx) = stack.pop() {
            match self.nodes[idx] {
                BvhNode::Leaf { min, max, start, end } => {
                    if !segment_hits_aabb(origin, dir, min, max) {
                        continue;
                    }
                    for tri in &self.tris[start..end] {
                        if tri.verts[0] == vid || tri.verts[1] == vid || tri.verts[2] == vid {
                            continue;
                        }
                        if dot(dir, tri.normal) >= 0.0 {
                            continue;
                        }
                        if segment_hits_tri(origin, dir, tri.p) {
                            return true;
                        }
                    }
                }
                BvhNode::Branch { min, max, left, right } => {
                    if !segment_hits_aabb(origin, dir, min, max) {
                        continue;
                    }
                    stack.push(left);
                    stack.push(right);
                }
            }
        }
        false
    }

    fn root_bounds(&self) -> Option<(V3, V3)> {
        self.nodes.first().map(|node| match *node {
            BvhNode::Leaf { min, max, .. } | BvhNode::Branch { min, max, .. } => (min, max),
        })
    }

    fn ray_hit_count(&self, origin: V3, dir: V3) -> usize {
        if self.nodes.is_empty() {
            return 0;
        }
        let mut hits = 0usize;
        let mut stack = vec![0usize];
        while let Some(idx) = stack.pop() {
            match self.nodes[idx] {
                BvhNode::Leaf { min, max, start, end } => {
                    if !ray_hits_aabb(origin, dir, min, max) {
                        continue;
                    }
                    for tri in &self.tris[start..end] {
                        if ray_hits_tri(origin, dir, tri.p) {
                            hits += 1;
                        }
                    }
                }
                BvhNode::Branch { min, max, left, right } => {
                    if !ray_hits_aabb(origin, dir, min, max) {
                        continue;
                    }
                    stack.push(left);
                    stack.push(right);
                }
            }
        }
        hits
    }

    /// True when `point` lies inside this component's closed volume or hollow cavity
    /// (supports single-walled closed shells, open-ended tubes, and solidified double-walled shells).
    fn encloses_point(&self, point: V3) -> bool {
        let Some((min, max)) = self.root_bounds() else {
            return false;
        };
        for k in 0..3 {
            if point[k] < min[k] - 1e-6 || point[k] > max[k] + 1e-6 {
                return false;
            }
        }
        let mut odd_rays = 0usize;
        let mut enclosed_axes = 0usize;
        for axis in ENCLOSE_AXES {
            let neg = [-axis[0], -axis[1], -axis[2]];
            let pos_hits = self.ray_hit_count(point, axis);
            let neg_hits = self.ray_hit_count(point, neg);
            if pos_hits % 2 == 1 {
                odd_rays += 1;
            }
            if neg_hits % 2 == 1 {
                odd_rays += 1;
            }
            if pos_hits > 0 && neg_hits > 0 {
                enclosed_axes += 1;
            }
        }
        odd_rays >= 4 || enclosed_axes >= 2
    }
}

fn bounds_of(tris: &[Tri]) -> (V3, V3) {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    for t in tris {
        for k in 0..3 {
            min[k] = min[k].min(t.min[k]);
            max[k] = max[k].max(t.max[k]);
        }
    }
    (min, max)
}

fn segment_hits_aabb(origin: V3, dir: V3, min: V3, max: V3) -> bool {
    let mut tmin = 1e-5_f64;
    let mut tmax = 1.0 - 1e-5_f64;
    for k in 0..3 {
        if dir[k].abs() < 1e-18 {
            if origin[k] < min[k] - 1e-9 || origin[k] > max[k] + 1e-9 {
                return false;
            }
        } else {
            let inv = 1.0 / dir[k];
            let a = (min[k] - origin[k]) * inv;
            let b = (max[k] - origin[k]) * inv;
            tmin = tmin.max(a.min(b));
            tmax = tmax.min(a.max(b));
            if tmax < tmin {
                return false;
            }
        }
    }
    true
}

fn segment_hits_tri(origin: V3, dir: V3, tri: [V3; 3]) -> bool {
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let pvec = cross(dir, e2);
    let det = dot(e1, pvec);
    if det.abs() < 1e-12 {
        return false;
    }
    let inv_det = 1.0 / det;
    let tvec = sub(origin, tri[0]);
    let bary_u = inv_det * dot(tvec, pvec);
    if !(-1e-7..=1.0 + 1e-7).contains(&bary_u) {
        return false;
    }
    let qvec = cross(tvec, e1);
    let bary_v = inv_det * dot(dir, qvec);
    if bary_v < -1e-7 || bary_u + bary_v > 1.0 + 1e-7 {
        return false;
    }
    let hit_t = inv_det * dot(e2, qvec);
    hit_t > 1e-5 && hit_t < 1.0 - 1e-5
}

fn ray_hits_aabb(origin: V3, dir: V3, min: V3, max: V3) -> bool {
    let mut tmin = 1e-6_f64;
    let mut tmax = f64::INFINITY;
    for k in 0..3 {
        if dir[k].abs() < 1e-18 {
            if origin[k] < min[k] - 1e-9 || origin[k] > max[k] + 1e-9 {
                return false;
            }
        } else {
            let inv = 1.0 / dir[k];
            let a = (min[k] - origin[k]) * inv;
            let b = (max[k] - origin[k]) * inv;
            tmin = tmin.max(a.min(b));
            tmax = tmax.min(a.max(b));
            if tmax < tmin {
                return false;
            }
        }
    }
    true
}

fn ray_hits_tri(origin: V3, dir: V3, tri: [V3; 3]) -> bool {
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let pvec = cross(dir, e2);
    let det = dot(e1, pvec);
    if det.abs() < 1e-12 {
        return false;
    }
    let inv_det = 1.0 / det;
    let tvec = sub(origin, tri[0]);
    let bary_u = inv_det * dot(tvec, pvec);
    if !(-1e-7..=1.0 + 1e-7).contains(&bary_u) {
        return false;
    }
    let qvec = cross(tvec, e1);
    let bary_v = inv_det * dot(dir, qvec);
    if bary_v < -1e-7 || bary_u + bary_v > 1.0 + 1e-7 {
        return false;
    }
    inv_det * dot(e2, qvec) > 1e-6
}

fn closest_on_segment(point: V3, start: V3, end: V3) -> (f64, V3) {
    let ab = sub(end, start);
    let len2 = dot(ab, ab);
    let ap = sub(point, start);
    let frac = if len2 < 1e-18 {
        0.0
    } else {
        (dot(ap, ab) / len2).clamp(0.0, 1.0)
    };
    let nearest = [
        start[0] + ab[0] * frac,
        start[1] + ab[1] * frac,
        start[2] + ab[2] * frac,
    ];
    (length(sub(point, nearest)), nearest)
}

fn closest_on_bone(p: V3, segs: &[(V3, V3)]) -> (f64, V3) {
    let mut best_d = f64::INFINITY;
    let mut best_q = p;
    for &(a, b) in segs {
        let (d, q) = closest_on_segment(p, a, b);
        if d < best_d {
            best_d = d;
            best_q = q;
        }
    }
    (best_d, best_q)
}

/// A mirror-invariant key for a point: |x|, then y, then z.
fn mirror_key(p: V3) -> (f64, f64, f64) {
    (p[0].abs(), p[1], p[2])
}

/// The corner triples a face is cut into, in its own winding. A quad is cut
/// along its shorter diagonal (a tie goes to the diagonal whose end has the
/// smaller `mirror_key`), so the cut depends on the geometry, not on the
/// corner the face starts at: a face and its mirror image are cut alike, and
/// a mirrored mesh gets mirrored weights. A fan from corner 0 cut the two
/// sides of the soldier body along different diagonals (every mirrored face
/// starts at another corner after `symmetrize`), and the left elbow kept 2 %
/// less volume than the right. Other faces fan from corner 0.
fn face_triangles(corners: &[u64], at: impl Fn(u64) -> Option<V3>) -> Vec<[usize; 3]> {
    if corners.len() == 4 {
        if let (Some(a), Some(b), Some(c), Some(d)) = (at(corners[0]), at(corners[1]), at(corners[2]), at(corners[3])) {
            let (l02, l13) = (length(sub(c, a)), length(sub(d, b)));
            let tol = 1e-12 * (l02 + l13);
            let use_13 = if (l02 - l13).abs() > tol {
                l13 < l02
            } else {
                let k02 = if mirror_key(a) < mirror_key(c) { mirror_key(a) } else { mirror_key(c) };
                let k13 = if mirror_key(b) < mirror_key(d) { mirror_key(b) } else { mirror_key(d) };
                k13 < k02
            };
            return if use_13 { vec![[1, 2, 3], [1, 3, 0]] } else { vec![[0, 1, 2], [0, 2, 3]] };
        }
    }
    (1..corners.len().saturating_sub(1)).map(|k| [0, k, k + 1]).collect()
}

fn collect_component_triangles(mesh: &Mesh, comp_set: &BTreeSet<u64>) -> Vec<Tri> {
    let mut tris = Vec::new();
    for corners in mesh.model.faces.values() {
        if corners.len() < 3 || !corners.iter().all(|v| comp_set.contains(v)) {
            continue;
        }
        for [i0, i1, i2] in face_triangles(corners, |v| mesh.model.vertices.get(&v).copied()) {
            let (Some(&p0), Some(&p1), Some(&p2)) = (
                mesh.model.vertices.get(&corners[i0]),
                mesh.model.vertices.get(&corners[i1]),
                mesh.model.vertices.get(&corners[i2]),
            ) else {
                continue;
            };
            let min = [
                p0[0].min(p1[0]).min(p2[0]),
                p0[1].min(p1[1]).min(p2[1]),
                p0[2].min(p1[2]).min(p2[2]),
            ];
            let max = [
                p0[0].max(p1[0]).max(p2[0]),
                p0[1].max(p1[1]).max(p2[1]),
                p0[2].max(p1[2]).max(p2[2]),
            ];
            let centroid = [
                (p0[0] + p1[0] + p2[0]) / 3.0,
                (p0[1] + p1[1] + p2[1]) / 3.0,
                (p0[2] + p1[2] + p2[2]) / 3.0,
            ];
            let raw_n = cross(sub(p1, p0), sub(p2, p0));
            let n_len = length(raw_n);
            let normal = if n_len > 1e-15 {
                [raw_n[0] / n_len, raw_n[1] / n_len, raw_n[2] / n_len]
            } else {
                [0.0; 3]
            };
            tris.push(Tri {
                verts: [corners[i0], corners[i1], corners[i2]],
                p: [p0, p1, p2],
                normal,
                min,
                max,
                centroid,
            });
        }
    }
    tris
}

fn bone_enclosed_by(segs: &[(V3, V3)], bvh: &TriBvh) -> bool {
    const SAMPLES: [f64; 5] = [0.1, 0.3, 0.5, 0.7, 0.9];
    for &(a, b) in segs {
        for t in SAMPLES {
            let p = [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ];
            if bvh.encloses_point(p) {
                return true;
            }
        }
    }
    false
}

fn connected_components(mesh: &Mesh, extra: &[u64]) -> Vec<Vec<u64>> {
    let mut adj: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &id in extra {
        adj.entry(id).or_default();
    }
    for corners in mesh.model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            if a == b || !mesh.model.vertices.contains_key(&a) || !mesh.model.vertices.contains_key(&b) {
                continue;
            }
            adj.entry(a).or_default().push(b);
            adj.entry(b).or_default().push(a);
        }
    }
    let mut visited: BTreeSet<u64> = BTreeSet::new();
    let mut components = Vec::new();
    for &start in adj.keys() {
        if !visited.insert(start) {
            continue;
        }
        let mut comp = Vec::new();
        let mut stack = vec![start];
        while let Some(u) = stack.pop() {
            comp.push(u);
            if let Some(nbs) = adj.get(&u) {
                for &v in nbs {
                    if visited.insert(v) {
                        stack.push(v);
                    }
                }
            }
        }
        comp.sort_unstable();
        components.push(comp);
    }
    components
}

fn half_cotangent(opposite: V3, a: V3, b: V3) -> f64 {
    let u = sub(a, opposite);
    let v = sub(b, opposite);
    let sin_area = length(cross(u, v));
    if sin_area <= 1e-15 {
        1e-4
    } else {
        (0.5 * dot(u, v) / sin_area).max(1e-4)
    }
}

struct ComponentLaplacian {
    positions: Vec<V3>,
    adjacent: Vec<Vec<usize>>,
    area: Vec<f64>,
    edge_weights: BTreeMap<(usize, usize), f64>,
}

fn build_component_laplacian(mesh: &Mesh, comp: &[u64]) -> ComponentLaplacian {
    let n = comp.len();
    let index: BTreeMap<u64, usize> = comp.iter().enumerate().map(|(i, &id)| (id, i)).collect();
    let positions: Vec<V3> = comp
        .iter()
        .map(|id| mesh.model.vertices.get(id).copied().unwrap_or([0.0; 3]))
        .collect();
    let mut area = vec![0.0_f64; n];
    let mut edge_weights: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for corners in mesh.model.faces.values() {
        if corners.len() < 3 {
            continue;
        }
        let at = |v: u64| index.get(&v).map(|&i| positions[i]);
        for [c0, c1, c2] in face_triangles(corners, at) {
            let (Some(&i0), Some(&i1), Some(&i2)) = (index.get(&corners[c0]), index.get(&corners[c1]), index.get(&corners[c2])) else {
                continue;
            };
            let (p0, p1, p2) = (positions[i0], positions[i1], positions[i2]);
            let tri_area = 0.5 * length(cross(sub(p1, p0), sub(p2, p0)));
            let share = tri_area / 3.0;
            area[i0] += share;
            area[i1] += share;
            area[i2] += share;
            let pairs = [
                (i0, i1, half_cotangent(p2, p0, p1)),
                (i1, i2, half_cotangent(p0, p1, p2)),
                (i2, i0, half_cotangent(p1, p2, p0)),
            ];
            for (u, v, w) in pairs {
                if u != v {
                    *edge_weights.entry((u.min(v), u.max(v))).or_insert(0.0) += w;
                }
            }
        }
    }
    let mut adjacent: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(u, v) in edge_weights.keys() {
        adjacent[u].push(v);
        adjacent[v].push(u);
    }
    ComponentLaplacian {
        positions,
        adjacent,
        area,
        edge_weights,
    }
}

fn euclidean_weights(
    pos: V3,
    segments: &[(String, Vec<(V3, V3)>)],
    count: usize,
) -> Vec<Influence> {
    let mut near: Vec<(f64, &str)> = segments
        .iter()
        .map(|(name, list)| (closest_on_bone(pos, list).0, name.as_str()))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
    near.truncate(count);
    let raw: Vec<f64> = near.iter().map(|(d, _)| 1.0 / (d * d + 1e-9)).collect();
    let total: f64 = raw.iter().sum();
    near.iter()
        .zip(&raw)
        .map(|((_, bone), r)| Influence {
            bone: (*bone).to_owned(),
            weight: r / total,
        })
        .collect()
}

fn finalize_vertex_weights(
    raw: &[(f64, &str)],
    count: usize,
) -> Vec<Influence> {
    let mut kept: Vec<(f64, &str)> = raw
        .iter()
        .copied()
        .filter(|(w, _)| *w > 1e-6)
        .collect();
    if kept.is_empty() {
        if let Some(&best) = raw.iter().max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(a.1))) {
            kept.push((best.0.max(1.0), best.1));
        }
    }
    kept.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
    if kept.len() > count && count > 0 {
        // Bones tied at the cut (a centre-line vertex between `arm_l` and
        // `arm_r`) all go: keeping one by name would weight a centre-line
        // vertex to one side, and the mirrored rig would not match.
        let edge = kept[count].0;
        let tol = edge.abs() * 1e-9 + 1e-15;
        let strictly_above = kept.iter().take_while(|(w, _)| *w > edge + tol).count();
        kept.truncate(if (kept[count - 1].0 - edge).abs() <= tol && strictly_above > 0 { strictly_above } else { count });
    }
    let total: f64 = kept.iter().map(|(w, _)| *w).sum();
    let denom = if total > 1e-18 { total } else { 1.0 };
    kept.into_iter()
        .map(|(w, bone)| Influence {
            bone: bone.to_owned(),
            weight: w / denom,
        })
        .collect()
}

/// Solve Laplacian bone-heat weights for `ids` and write them into `mesh.model.weights`.
pub(crate) fn solve_bone_heat(
    mesh: &mut Mesh,
    ids: &[u64],
    segments: &[(String, Vec<(V3, V3)>)],
    count: usize,
) -> usize {
    let target_set: BTreeSet<u64> = ids.iter().copied().collect();
    let components = connected_components(mesh, ids);
    let mut solved_weights: BTreeMap<u64, Vec<Influence>> = BTreeMap::new();
    for comp in &components {
        if !comp.iter().any(|id| target_set.contains(id)) {
            continue;
        }
        solve_component(mesh, comp, &target_set, segments, count, &mut solved_weights);
    }
    let mut done = 0;
    for &id in ids {
        if let Some(list) = solved_weights.remove(&id) {
            mesh.model.weights.insert(id, list);
            done += 1;
        }
    }
    done
}

struct VertexVisibility {
    nearest_dist: f64,
    shares: Vec<(usize, f64)>,
}

fn compute_visibility(
    comp: &[u64],
    positions: &[V3],
    segments: &[(String, Vec<(V3, V3)>)],
    bvh: &TriBvh,
) -> (Vec<Option<VertexVisibility>>, BTreeSet<usize>) {
    let n = comp.len();
    let mut visible: Vec<Option<VertexVisibility>> = (0..n).map(|_| None).collect();
    let enclosed_bones: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter(|(_, (_, segs))| bone_enclosed_by(segs, bvh))
        .map(|(bi, _)| bi)
        .collect();
    if enclosed_bones.is_empty() {
        return (visible, BTreeSet::new());
    }
    let mut bone_best_vis: BTreeMap<usize, (f64, Vec<usize>)> = BTreeMap::new();
    let mut active_bones: BTreeSet<usize> = BTreeSet::new();
    for (i, (&vid, &pos)) in comp.iter().zip(positions).enumerate() {
        let mut best_d = f64::INFINITY;
        let mut cand: Vec<(f64, usize)> = Vec::new();
        for &bi in &enclosed_bones {
            let (d, q) = closest_on_bone(pos, &segments[bi].1);
            if !bvh.is_occluded(vid, pos, q) {
                if d < best_d {
                    best_d = d;
                }
                cand.push((d, bi));
                let entry = bone_best_vis
                    .entry(bi)
                    .or_insert((f64::INFINITY, Vec::new()));
                if entry.0.is_finite() {
                    let tol = entry.0 * 1e-4 + 1e-9;
                    if d + tol < entry.0 {
                        entry.0 = d;
                        entry.1.clear();
                        entry.1.push(i);
                    } else if (d - entry.0).abs() <= tol {
                        entry.1.push(i);
                    }
                } else {
                    entry.0 = d;
                    entry.1.push(i);
                }
            }
        }
        if !cand.is_empty() {
            let tol = best_d * 1e-4 + 1e-9;
            let shares: Vec<(usize, f64)> = cand
                .into_iter()
                .filter(|(d, _)| *d <= best_d + tol)
                .map(|(d, bi)| {
                    active_bones.insert(bi);
                    (bi, 1.0 / (d * d + 1e-9))
                })
                .collect();
            visible[i] = Some(VertexVisibility {
                nearest_dist: best_d,
                shares,
            });
        }
    }
    // If a bone is unoccluded from vertices in this component (e.g. a short bone
    // between sparse rings) but was never the strict #1 nearest bone, give it a
    // distance-weighted equilibrium share on its closest visible vertices.
    for (bi, (min_d, verts)) in bone_best_vis {
        if active_bones.contains(&bi) {
            continue;
        }
        let share = 1.0 / (min_d * min_d + 1e-9);
        for i in verts {
            if let Some(vis) = &mut visible[i] {
                vis.shares.push((bi, share));
                active_bones.insert(bi);
            }
        }
    }
    (visible, active_bones)
}

fn solve_component(
    mesh: &Mesh,
    comp: &[u64],
    target_set: &BTreeSet<u64>,
    segments: &[(String, Vec<(V3, V3)>)],
    count: usize,
    out: &mut BTreeMap<u64, Vec<Influence>>,
) {
    let n = comp.len();
    let comp_set: BTreeSet<u64> = comp.iter().copied().collect();
    let comp_tris = collect_component_triangles(mesh, &comp_set);
    let bvh = TriBvh::build(comp_tris);
    let ComponentLaplacian {
        positions,
        adjacent,
        area,
        edge_weights,
    } = build_component_laplacian(mesh, comp);
    let (visible, active_bones) = compute_visibility(comp, &positions, segments, &bvh);
    if active_bones.is_empty() {
        for (&vid, &pos) in comp.iter().zip(&positions) {
            if target_set.contains(&vid) {
                out.insert(vid, euclidean_weights(pos, segments, count));
            }
        }
        return;
    }
    let mut diag = vec![0.0_f64; n];
    let mut entries: Vec<(usize, usize, f64)> = Vec::with_capacity(edge_weights.len() + n);
    for (&(u, v), &w) in &edge_weights {
        entries.push((u, v, -w));
        diag[u] += w;
        diag[v] += w;
    }
    let mut conductance = vec![0.0_f64; n];
    for (i, vis) in visible.iter().enumerate() {
        if let Some(vis) = vis {
            let a = area[i].max(1e-12);
            let d = vis.nearest_dist;
            let h = a * HEAT_CONDUCTANCE / (d * d + 1e-12 * a);
            conductance[i] = h;
            diag[i] += h;
        }
        if diag[i] <= 1e-18 {
            diag[i] = 1e-12;
        }
        entries.push((i, i, diag[i]));
    }
    let order = dissect(&positions, &adjacent);
    let Some(factor) = Factor::new(n, &entries, order) else {
        for (&vid, &pos) in comp.iter().zip(&positions) {
            if target_set.contains(&vid) {
                out.insert(vid, euclidean_weights(pos, segments, count));
            }
        }
        return;
    };
    let mut solved_per_bone: Vec<(usize, Vec<f64>)> = Vec::with_capacity(active_bones.len());
    for bi in active_bones {
        let mut rhs = vec![0.0_f64; n];
        for (i, vis) in visible.iter().enumerate() {
            if let Some(vis) = vis {
                if let Some(&(_, w_b)) = vis.shares.iter().find(|(b, _)| *b == bi) {
                    let total_w: f64 = vis.shares.iter().map(|(_, w)| *w).sum();
                    if total_w > 1e-18 {
                        rhs[i] = conductance[i] * (w_b / total_w);
                    }
                }
            }
        }
        solved_per_bone.push((bi, factor.solve(&rhs)));
    }
    for (i, &vid) in comp.iter().enumerate() {
        if !target_set.contains(&vid) {
            continue;
        }
        let raw: Vec<(f64, &str)> = solved_per_bone
            .iter()
            .map(|(bi, sol)| (sol[i].max(0.0), segments[*bi].0.as_str()))
            .collect();
        out.insert(vid, finalize_vertex_weights(&raw, count));
    }
}
