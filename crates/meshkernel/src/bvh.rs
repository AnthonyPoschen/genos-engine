//! Deterministic AABB BVH over triangles for ray-casting and closest-point queries.

use std::collections::BTreeMap;

use crate::deform_ops::closest_on_triangle;
use crate::vec3::{add, cross, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

const LEAF_SIZE: usize = 8;
const NO_PARENT: usize = usize::MAX;
const BOX_PAD: f64 = 1e-12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aabb {
    pub(crate) min: V3,
    pub(crate) max: V3,
}

impl Aabb {
    pub(crate) fn empty() -> Self {
        Self { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] }
    }

    pub(crate) fn from_tri(v: [V3; 3]) -> Self {
        let mut min = v[0];
        let mut max = v[0];
        for p in &v[1..] {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        Self { min, max }
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            min: [self.min[0].min(other.min[0]), self.min[1].min(other.min[1]), self.min[2].min(other.min[2])],
            max: [self.max[0].max(other.max[0]), self.max[1].max(other.max[1]), self.max[2].max(other.max[2])],
        }
    }

    pub(crate) fn expand_point(&mut self, p: V3) {
        for k in 0..3 {
            self.min[k] = self.min[k].min(p[k]);
            self.max[k] = self.max[k].max(p[k]);
        }
    }

    pub(crate) fn centroid(self) -> V3 {
        [
            f64::midpoint(self.min[0], self.max[0]),
            f64::midpoint(self.min[1], self.max[1]),
            f64::midpoint(self.min[2], self.max[2]),
        ]
    }

    fn longest_axis(self) -> usize {
        let dx = self.max[0] - self.min[0];
        let dy = self.max[1] - self.min[1];
        let dz = self.max[2] - self.min[2];
        if dx >= dy && dx >= dz {
            0
        } else if dy >= dz {
            1
        } else {
            2
        }
    }

    fn dist_sq_to_point(self, p: V3) -> f64 {
        let mut d2 = 0.0;
        for k in 0..3 {
            if p[k] < self.min[k] {
                let d = self.min[k] - p[k];
                d2 += d * d;
            } else if p[k] > self.max[k] {
                let d = p[k] - self.max[k];
                d2 += d * d;
            }
        }
        d2
    }

    /// Distance to box entry along ray `(origin, dir)` within `[0, max_t]`, or `None`.
    fn ray_slab(self, origin: V3, dir: V3, max_t: f64) -> Option<f64> {
        let mut enter = 0.0_f64;
        let mut leave = max_t;
        for k in 0..3 {
            let lo = self.min[k] - BOX_PAD;
            let hi = self.max[k] + BOX_PAD;
            if dir[k].abs() < 1e-15 {
                if origin[k] < lo || origin[k] > hi {
                    return None;
                }
                continue;
            }
            let inv = 1.0 / dir[k];
            let t0 = (lo - origin[k]) * inv;
            let t1 = (hi - origin[k]) * inv;
            enter = enter.max(t0.min(t1));
            leave = leave.min(t0.max(t1));
            if enter > leave {
                return None;
            }
        }
        Some(enter)
    }
}

/// One triangle stored in a [`TriBvh`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tri {
    pub(crate) verts: [V3; 3],
    pub(crate) normal: V3,
    /// Monotonic caller-chosen identifier used for deterministic tie-breaking.
    pub(crate) id: u64,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Aabb,
    parent: usize,
    left: usize,
    right: usize,
    is_leaf: bool,
}

/// Nearest ray intersection returned by [`TriBvh::ray_hit`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct RayHit {
    pub(crate) t: f64,
    pub(crate) point: V3,
    pub(crate) normal: V3,
    pub(crate) id: u64,
}

/// Nearest surface point returned by [`TriBvh::closest_point`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ClosestHit {
    pub(crate) point: V3,
    pub(crate) dist: f64,
    pub(crate) id: u64,
}

/// Deterministic AABB BVH with optional incremental leaf refitting.
#[derive(Clone, Debug)]
pub(crate) struct TriBvh {
    tris: Vec<Tri>,
    order: Vec<usize>,
    tri_leaf: Vec<usize>,
    nodes: Vec<Node>,
}

/// Moller-Trumbore ray-triangle intersection, returning `t > 1e-9`.
pub(crate) fn ray_triangle(origin: V3, dir: V3, tri: [V3; 3]) -> Option<f64> {
    let edge_a = sub(tri[1], tri[0]);
    let edge_b = sub(tri[2], tri[0]);
    let across = cross(dir, edge_b);
    let det = dot(edge_a, across);
    if det.abs() < 1e-14 {
        return None;
    }
    let inv_det = 1.0 / det;
    let to = sub(origin, tri[0]);
    let u = dot(to, across) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let up = cross(to, edge_a);
    let v = dot(dir, up) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let distance = dot(edge_b, up) * inv_det;
    (distance > 1e-9).then_some(distance)
}

impl TriBvh {
    pub(crate) fn build(tris: Vec<Tri>) -> Self {
        let count = tris.len();
        if count == 0 {
            return Self { tris, order: Vec::new(), tri_leaf: Vec::new(), nodes: Vec::new() };
        }
        let mut order: Vec<usize> = (0..count).collect();
        let boxes: Vec<Aabb> = tris.iter().map(|t| Aabb::from_tri(t.verts)).collect();
        let centroids: Vec<V3> = boxes.iter().map(|b| b.centroid()).collect();
        let mut nodes = Vec::with_capacity((count / LEAF_SIZE + 1) * 2);
        let mut tri_leaf = vec![0_usize; count];
        build_node(
            &boxes,
            &centroids,
            &mut order,
            0,
            count,
            NO_PARENT,
            &mut nodes,
            &mut tri_leaf,
        );
        Self { tris, order, tri_leaf, nodes }
    }

    /// Update one triangle's geometry and return its leaf node index for [`Self::refit_leaves`].
    pub(crate) fn update_triangle(&mut self, tri_idx: usize, verts: [V3; 3], normal: V3) -> Option<usize> {
        let tri = self.tris.get_mut(tri_idx)?;
        tri.verts = verts;
        tri.normal = normal;
        self.tri_leaf.get(tri_idx).copied()
    }

    /// Recompute AABBs for `dirty_leaves` and propagate changes up to the root.
    pub(crate) fn refit_leaves(&mut self, dirty_leaves: &[usize]) {
        for &leaf_idx in dirty_leaves {
            let Some(leaf) = self.nodes.get(leaf_idx) else { continue };
            if !leaf.is_leaf {
                continue;
            }
            let start = leaf.left;
            let count = leaf.right;
            let mut bounds = Aabb::empty();
            for &ti in &self.order[start..start + count] {
                bounds = bounds.union(Aabb::from_tri(self.tris[ti].verts));
            }
            if self.nodes[leaf_idx].bounds == bounds {
                continue;
            }
            self.nodes[leaf_idx].bounds = bounds;
            let mut parent = self.nodes[leaf_idx].parent;
            while parent != NO_PARENT {
                let left = self.nodes[self.nodes[parent].left].bounds;
                let right = self.nodes[self.nodes[parent].right].bounds;
                let merged = left.union(right);
                if self.nodes[parent].bounds == merged {
                    break;
                }
                self.nodes[parent].bounds = merged;
                parent = self.nodes[parent].parent;
            }
        }
    }

    /// Nearest ray hit in `(1e-9, max_t]`, breaking exact distance ties by smallest `tri.id`.
    pub(crate) fn ray_hit(&self, origin: V3, dir: V3, max_t: f64) -> Option<RayHit> {
        if self.nodes.is_empty() || max_t.is_nan() || max_t <= 0.0 {
            return None;
        }
        let mut best_t = max_t;
        let mut best: Option<RayHit> = None;
        let mut stack = [0_usize; 64];
        let mut top = 0_usize;
        self.nodes[0].bounds.ray_slab(origin, dir, best_t)?;
        stack[top] = 0;
        top += 1;
        while top > 0 {
            top -= 1;
            let node = self.nodes[stack[top]];
            if node.is_leaf {
                let start = node.left;
                let count = node.right;
                for &ti in &self.order[start..start + count] {
                    let tri = self.tris[ti];
                    let Some(t) = ray_triangle(origin, dir, tri.verts) else { continue };
                    let better = match best {
                        None => t <= best_t,
                        Some(prev) => t
                            .total_cmp(&prev.t)
                            .then_with(|| tri.id.cmp(&prev.id))
                            .is_lt(),
                    };
                    if better {
                        best_t = t;
                        best = Some(RayHit {
                            t,
                            point: add(origin, scale(dir, t)),
                            normal: tri.normal,
                            id: tri.id,
                        });
                    }
                }
            } else {
                let l_idx = node.left;
                let r_idx = node.right;
                let tl = self.nodes[l_idx].bounds.ray_slab(origin, dir, best_t);
                let tr = self.nodes[r_idx].bounds.ray_slab(origin, dir, best_t);
                match (tl, tr) {
                    (Some(a), Some(b)) => {
                        let (first, second) = if a <= b { (l_idx, r_idx) } else { (r_idx, l_idx) };
                        if top + 2 <= stack.len() {
                            stack[top] = second;
                            stack[top + 1] = first;
                            top += 2;
                        }
                    }
                    (Some(_), None) => {
                        if top < stack.len() {
                            stack[top] = l_idx;
                            top += 1;
                        }
                    }
                    (None, Some(_)) => {
                        if top < stack.len() {
                            stack[top] = r_idx;
                            top += 1;
                        }
                    }
                    (None, None) => {}
                }
            }
        }
        best
    }

    /// Nearest point on any triangle within `max_dist`, breaking ties by smallest `tri.id`.
    pub(crate) fn closest_point(&self, point: V3, max_dist: f64) -> Option<ClosestHit> {
        if self.nodes.is_empty() || max_dist < 0.0 || max_dist.is_nan() {
            return None;
        }
        let mut best_d = max_dist;
        let mut best_limit_sq = if max_dist.is_finite() {
            let padded = max_dist * (1.0 + 1e-12) + 1e-15;
            padded * padded
        } else {
            f64::INFINITY
        };
        let mut best: Option<ClosestHit> = None;
        let mut stack = [(0_usize, 0.0_f64); 64];
        let mut top = 0_usize;
        let root_d2 = self.nodes[0].bounds.dist_sq_to_point(point);
        if root_d2 > best_limit_sq {
            return None;
        }
        stack[top] = (0, root_d2);
        top += 1;
        while top > 0 {
            top -= 1;
            let (idx, d2) = stack[top];
            if d2 > best_limit_sq {
                continue;
            }
            let node = self.nodes[idx];
            if node.is_leaf {
                let start = node.left;
                let count = node.right;
                for &ti in &self.order[start..start + count] {
                    let tri = self.tris[ti];
                    let q = closest_on_triangle(point, tri.verts);
                    let d = length(sub(q, point));
                    let better = match best {
                        None => d <= best_d,
                        Some(prev) => d
                            .total_cmp(&prev.dist)
                            .then_with(|| tri.id.cmp(&prev.id))
                            .is_lt(),
                    };
                    if better {
                        best_d = d;
                        let padded = d * (1.0 + 1e-12) + 1e-15;
                        best_limit_sq = padded * padded;
                        best = Some(ClosestHit { point: q, dist: d, id: tri.id });
                    }
                }
            } else {
                let l_idx = node.left;
                let r_idx = node.right;
                let dl = self.nodes[l_idx].bounds.dist_sq_to_point(point);
                let dr = self.nodes[r_idx].bounds.dist_sq_to_point(point);
                let use_l = dl <= best_limit_sq;
                let use_r = dr <= best_limit_sq;
                match (use_l, use_r) {
                    (true, true) => {
                        let (first, second) = if dl <= dr { ((l_idx, dl), (r_idx, dr)) } else { ((r_idx, dr), (l_idx, dl)) };
                        if top + 2 <= stack.len() {
                            stack[top] = second;
                            stack[top + 1] = first;
                            top += 2;
                        }
                    }
                    (true, false) => {
                        if top < stack.len() {
                            stack[top] = (l_idx, dl);
                            top += 1;
                        }
                    }
                    (false, true) => {
                        if top < stack.len() {
                            stack[top] = (r_idx, dr);
                            top += 1;
                        }
                    }
                    (false, false) => {}
                }
            }
        }
        best
    }
}

#[allow(clippy::too_many_arguments, reason = "internal recursive BVH builder")]
fn build_node(
    boxes: &[Aabb],
    centroids: &[V3],
    order: &mut [usize],
    start: usize,
    end: usize,
    parent: usize,
    nodes: &mut Vec<Node>,
    tri_leaf: &mut [usize],
) -> usize {
    let mut bounds = Aabb::empty();
    let mut cent_bounds = Aabb::empty();
    for &ti in &order[start..end] {
        bounds = bounds.union(boxes[ti]);
        cent_bounds.expand_point(centroids[ti]);
    }
    let node_idx = nodes.len();
    let count = end - start;
    if count <= LEAF_SIZE {
        nodes.push(Node { bounds, parent, left: start, right: count, is_leaf: true });
        for &ti in &order[start..end] {
            tri_leaf[ti] = node_idx;
        }
        return node_idx;
    }
    let axis = cent_bounds.longest_axis();
    let mid = start + count / 2;
    order[start..end].select_nth_unstable_by(mid - start, |&a, &b| {
        centroids[a][axis]
            .total_cmp(&centroids[b][axis])
            .then_with(|| a.cmp(&b))
    });
    nodes.push(Node { bounds, parent, left: 0, right: 0, is_leaf: false });
    let left = build_node(boxes, centroids, order, start, mid, node_idx, nodes, tri_leaf);
    let right = build_node(boxes, centroids, order, mid, end, node_idx, nodes, tri_leaf);
    nodes[node_idx].left = left;
    nodes[node_idx].right = right;
    node_idx
}

/// Fan-triangulate `faces` using `positions`, preserving ascending order in `Tri::id`.
pub(crate) fn triangles_from_faces(
    mesh: &Mesh,
    faces: &[u64],
    positions: &BTreeMap<u64, V3>,
) -> Vec<Tri> {
    let mut out = Vec::with_capacity(faces.len() * 2);
    let mut seq = 0_u64;
    for face in faces {
        let Some(corners) = mesh.model.faces.get(face) else { continue };
        let pts: Vec<V3> = corners.iter().filter_map(|v| positions.get(v).copied()).collect();
        if pts.len() < 3 {
            continue;
        }
        let face_n = unit(newell(&pts)).unwrap_or([0.0; 3]);
        for k in 1..pts.len().saturating_sub(1) {
            let verts = [pts[0], pts[k], pts[k + 1]];
            let tri_n = unit(cross(sub(verts[1], verts[0]), sub(verts[2], verts[0]))).unwrap_or(face_n);
            out.push(Tri { verts, normal: tri_n, id: seq });
            seq += 1;
        }
    }
    out
}
