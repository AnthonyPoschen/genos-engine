//! Vertex groups, as Blender's: named, overlapping, nestable sets of vertices,
//! each vertex with a weight from 0 to 1 (1 unless softened). They are
//! ad hoc and task-driven: make whatever the current edit needs, rename or
//! delete it freely. A document keeps an *active set* of one or more groups;
//! the union (the largest weight per vertex) is what an edit may touch.
//! Every vertex with weight 0 in the active set is locked: a command that
//! would move one puts it back bit-identical (and reports it held), and a
//! command that would delete one, or add or remove a face of locked vertices
//! only, is refused with the document left as it was. A weight between 0 and
//! 1 scales the move, so a soft border fades an edit out.

use std::collections::{BTreeMap, BTreeSet, BinaryHeap, VecDeque};

use genos_json::{array, float, int, object, string, Value};

use crate::vec3::{add, cross, dot, length, scale, sub, V3};
use crate::Mesh;

/// Vertex to its edge neighbours.
/// Distance along `dir` to where a ray from `origin` crosses a triangle.
fn ray_triangle(origin: V3, dir: V3, tri: &[V3; 3]) -> Option<f64> {
    let (edge_a, edge_b) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    let pivot = cross(dir, edge_b);
    let det = dot(edge_a, pivot);
    if det.abs() < 1e-18 {
        return None;
    }
    let offset = sub(origin, tri[0]);
    let across = dot(offset, pivot) / det;
    let spun = cross(offset, edge_a);
    let up = dot(dir, spun) / det;
    let along = dot(edge_b, spun) / det;
    ((0.0..=1.0).contains(&across) && up >= 0.0 && across + up <= 1.0 && along > 1e-9).then_some(along)
}

pub type Adjacency = BTreeMap<u64, BTreeSet<u64>>;

/// What a lock did to one command.
#[derive(Clone, Debug, Default)]
pub struct Held {
    /// Locked vertices put back.
    pub vertices: usize,
    /// The largest distance any of them had been moved.
    pub max_distance: f64,
}

fn int_of(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn point(p: V3) -> Value {
    array(p.iter().map(|c| float(*c)).collect())
}

fn mean_of(points: &[V3]) -> V3 {
    let sum = points.iter().fold([0.0; 3], |a, p| add(a, *p));
    scale(sum, 1.0 / f64::from(u32::try_from(points.len().max(1)).unwrap_or(u32::MAX)))
}

fn area_vector(p: &[V3]) -> V3 {
    let mut n = [0.0; 3];
    for i in 0..p.len() {
        n = add(n, cross(p[i], p[(i + 1) % p.len()]));
    }
    n
}


struct ShapeStats {
    aspect_p50: f64,
    aspect_p95: f64,
    skew_p50_deg: f64,
    skew_p95_deg: f64,
    skew_max_deg: f64,
    inside_offset_p95: f64,
    inside_offset_max: f64,
}

struct QuadricFit {
    origin: V3,
    axis_x: V3,
    axis_y: V3,
    axis_z: V3,
    coeff: [f64; 6],
}

fn ranked(values: &[f64], percent: u32) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut ordered = values.to_vec();
    ordered.sort_by(f64::total_cmp);
    let rank = (ordered.len().saturating_sub(1) * usize::try_from(percent).unwrap_or(0) + 50) / 100;
    ordered.get(rank).copied().unwrap_or(0.0)
}

/// Origin plus an orthonormal frame (the last axis is the surface normal).
fn local_frame(points: &[V3]) -> Option<(V3, V3, V3, V3)> {
    if points.len() < 3 {
        return None;
    }
    let origin = mean_of(points);
    let mut cov = [[0.0; 3]; 3];
    for point in points {
        let delta = sub(*point, origin);
        for (row, cov_row) in cov.iter_mut().enumerate() {
            for (col, slot) in cov_row.iter_mut().enumerate() {
                *slot += delta[row] * delta[col];
            }
        }
    }
    let (axis_x, axis_y, axis_z) = principal_axes(cov)?;
    Some((origin, axis_x, axis_y, axis_z))
}

fn principal_axes(mut cov: [[f64; 3]; 3]) -> Option<(V3, V3, V3)> {
    // Jacobi rotations on a 3x3 symmetric covariance.
    let mut axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..24 {
        let mut peak = 0.0;
        let mut peak_row = 0;
        let mut peak_col = 1;
        for (row, cov_row) in cov.iter().enumerate() {
            for (col, value) in cov_row.iter().enumerate().skip(row + 1) {
                if value.abs() > peak {
                    peak = value.abs();
                    peak_row = row;
                    peak_col = col;
                }
            }
        }
        if peak < 1e-18 {
            break;
        }
        let off = cov[peak_row][peak_col];
        let split = cov[peak_col][peak_col] - cov[peak_row][peak_row];
        let tan_phi = if split.abs() < 1e-18 {
            off.signum()
        } else {
            let tau = split / (2.0 * off);
            tau.signum() / (tau.abs() + (1.0 + tau * tau).sqrt())
        };
        let cos_phi = 1.0 / (1.0 + tan_phi * tan_phi).sqrt();
        let sin_phi = tan_phi * cos_phi;
        let diag_row = cov[peak_row][peak_row];
        let diag_col = cov[peak_col][peak_col];
        cov[peak_row][peak_row] =
            cos_phi * cos_phi * diag_row - 2.0 * sin_phi * cos_phi * off + sin_phi * sin_phi * diag_col;
        cov[peak_col][peak_col] =
            sin_phi * sin_phi * diag_row + 2.0 * sin_phi * cos_phi * off + cos_phi * cos_phi * diag_col;
        cov[peak_row][peak_col] = 0.0;
        cov[peak_col][peak_row] = 0.0;
        for other in 0..3 {
            if other != peak_row && other != peak_col {
                let row_off = cov[peak_row][other];
                let col_off = cov[peak_col][other];
                cov[peak_row][other] = cos_phi * row_off - sin_phi * col_off;
                cov[other][peak_row] = cov[peak_row][other];
                cov[peak_col][other] = sin_phi * row_off + cos_phi * col_off;
                cov[other][peak_col] = cov[peak_col][other];
            }
            let axis_row = axes[other][peak_row];
            let axis_col = axes[other][peak_col];
            axes[other][peak_row] = cos_phi * axis_row - sin_phi * axis_col;
            axes[other][peak_col] = sin_phi * axis_row + cos_phi * axis_col;
        }
    }
    let mut ev: Vec<(f64, V3)> = (0..3)
        .map(|index| (cov[index][index], [axes[0][index], axes[1][index], axes[2][index]]))
        .collect();
    ev.sort_by(|left, right| right.0.total_cmp(&left.0));
    let mut axis_x = ev[0].1;
    let mut axis_y = ev[1].1;
    let mut axis_z = ev[2].1;
    if length(axis_x) < 1e-18 || length(axis_y) < 1e-18 || length(axis_z) < 1e-18 {
        return None;
    }
    axis_x = scale(axis_x, 1.0 / length(axis_x));
    axis_y = scale(axis_y, 1.0 / length(axis_y));
    let crossed = cross(axis_x, axis_y);
    if dot(crossed, axis_z) < 0.0 {
        axis_z = scale(crossed, -1.0 / length(crossed).max(1e-18));
        axis_y = scale(axis_y, -1.0);
    } else {
        axis_z = scale(crossed, 1.0 / length(crossed).max(1e-18));
    }
    Some((axis_x, axis_y, axis_z))
}

fn fit_quadratic(points: &[V3]) -> Option<QuadricFit> {
    let (origin, axis_x, axis_y, axis_z) = local_frame(points)?;
    if points.len() < 6 {
        return None;
    }
    let mut ata = [[0.0; 6]; 6];
    let mut atb = [0.0; 6];
    for point in points {
        let delta = sub(*point, origin);
        let local_x = dot(delta, axis_x);
        let local_y = dot(delta, axis_y);
        let local_z = dot(delta, axis_z);
        let terms = [local_x * local_x, local_x * local_y, local_y * local_y, local_x, local_y, 1.0];
        for ((ata_row, atb_slot), term) in ata.iter_mut().zip(atb.iter_mut()).zip(terms) {
            *atb_slot += term * local_z;
            for (slot, other) in ata_row.iter_mut().zip(terms) {
                *slot += term * other;
            }
        }
    }
    let coeff = solve6(ata, atb)?;
    Some(QuadricFit {
        origin,
        axis_x,
        axis_y,
        axis_z,
        coeff,
    })
}

fn solve6(mut matrix: [[f64; 6]; 6], mut rhs: [f64; 6]) -> Option<[f64; 6]> {
    for pivot in 0..6 {
        let mut best = pivot;
        for row in (pivot + 1)..6 {
            if matrix[row][pivot].abs() > matrix[best][pivot].abs() {
                best = row;
            }
        }
        if matrix[best][pivot].abs() < 1e-14 {
            return None;
        }
        if best != pivot {
            matrix.swap(best, pivot);
            rhs.swap(best, pivot);
        }
        let diag = matrix[pivot][pivot];
        for entry in matrix[pivot].iter_mut().skip(pivot) {
            *entry /= diag;
        }
        rhs[pivot] /= diag;
        let pivot_row = matrix[pivot];
        for (row, matrix_row) in matrix.iter_mut().enumerate() {
            if row == pivot {
                continue;
            }
            let factor = matrix_row[pivot];
            for (col, entry) in matrix_row.iter_mut().enumerate().skip(pivot) {
                *entry -= factor * pivot_row[col];
            }
            rhs[row] -= factor * rhs[pivot];
        }
    }
    Some(rhs)
}

impl Mesh {
    /// Vertex neighbours over every face edge.
    #[must_use]
    pub fn vertex_adjacency(&self) -> Adjacency {
        let mut adj = Adjacency::new();
        for corners in self.model.faces.values() {
            for (i, a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                adj.entry(*a).or_default().insert(b);
                adj.entry(b).or_default().insert(*a);
            }
        }
        adj
    }

    /// The union of the named groups: each vertex's largest weight.
    ///
    /// # Errors
    /// A name that is not a group.
    pub fn group_union(&self, names: &[String]) -> Result<BTreeMap<u64, f64>, String> {
        let mut out: BTreeMap<u64, f64> = BTreeMap::new();
        for name in names {
            let group = self.groups.get(name).ok_or_else(|| format!("{name} is not a group"))?;
            let both = self.group_mirror.get(name).map(|m| (self.mirror_partners(m.axis, m.tolerance), m));
            for (v, w) in group {
                for each in std::iter::once(v).chain(both.as_ref().and_then(|(partners, _)| partners.get(v))) {
                    let slot = out.entry(*each).or_insert(0.0);
                    if *w > *slot {
                        *slot = *w;
                    }
                }
            }
        }
        Ok(out)
    }

    /// Drop group entries for vertices that no longer exist.
    pub fn prune_groups(&mut self) {
        let alive = &self.model.vertices;
        for group in self.groups.values_mut() {
            group.retain(|v, _| alive.contains_key(v));
        }
    }

    /// Vertices within `distance` of a seed, walking edges (geodesic).
    #[must_use]
    pub fn geodesic_ball(&self, seed: u64, distance: f64) -> BTreeSet<u64> {
        let adj = self.vertex_adjacency();
        let mut best: BTreeMap<u64, f64> = BTreeMap::new();
        let mut heap: BinaryHeap<(std::cmp::Reverse<u64>, u64)> = BinaryHeap::new();
        best.insert(seed, 0.0);
        heap.push((std::cmp::Reverse(0), seed));
        while let Some((std::cmp::Reverse(bits), v)) = heap.pop() {
            let d = f64::from_bits(bits);
            if best.get(&v).is_some_and(|b| *b < d) {
                continue;
            }
            let Some(p) = self.model.vertices.get(&v) else { continue };
            for n in adj.get(&v).into_iter().flatten() {
                let Some(q) = self.model.vertices.get(n) else { continue };
                let nd = d + length(sub(*q, *p));
                if nd <= distance && best.get(n).is_none_or(|b| nd < *b) {
                    best.insert(*n, nd);
                    heap.push((std::cmp::Reverse(nd.to_bits()), *n));
                }
            }
        }
        best.into_keys().collect()
    }

    /// The vertices inside a closed loop: everything reachable from `seed`
    /// without crossing `loop_vertices`, plus the loop.
    ///
    /// # Errors
    /// A seed on the loop or off the mesh, or a loop that does not separate
    /// (the fill would take more than 90% of the mesh).
    pub fn inside_loop(&self, loop_vertices: &BTreeSet<u64>, seed: u64) -> Result<BTreeSet<u64>, String> {
        if !self.model.vertices.contains_key(&seed) || loop_vertices.contains(&seed) {
            return Err("the inside seed is a vertex off the loop".into());
        }
        let adj = self.vertex_adjacency();
        let mut filled: BTreeSet<u64> = BTreeSet::from([seed]);
        let mut queue = VecDeque::from([seed]);
        while let Some(v) = queue.pop_front() {
            for n in adj.get(&v).into_iter().flatten() {
                if !loop_vertices.contains(n) && filled.insert(*n) {
                    queue.push_back(*n);
                }
            }
        }
        if filled.len() * 10 > self.model.vertices.len() * 9 {
            return Err("that loop does not enclose the seed (the fill reached almost the whole mesh)".into());
        }
        filled.extend(loop_vertices.iter().copied());
        Ok(filled)
    }

    /// Grow (`rings` > 0) or shrink (`rings` < 0) a vertex set along edges.
    #[must_use]
    pub fn grow_set(&self, set: &BTreeSet<u64>, rings: i32) -> BTreeSet<u64> {
        let adj = self.vertex_adjacency();
        let mut now = set.clone();
        for _ in 0..rings.unsigned_abs() {
            if rings > 0 {
                let more: Vec<u64> = now.iter().flat_map(|v| adj.get(v).into_iter().flatten().copied()).collect();
                now.extend(more);
            } else {
                now = now
                    .iter()
                    .copied()
                    .filter(|v| adj.get(v).into_iter().flatten().all(|n| now.contains(n)))
                    .collect();
            }
        }
        now
    }

    /// Soften a group's border: members `rings` deep fade from a small weight
    /// at the border up to 1 at the core; with `outward`, `rings` more
    /// vertices beyond the border join with weights fading toward 0.
    ///
    /// # Errors
    /// Not a group.
    pub fn group_soften(&mut self, name: &str, rings: u32, outward: bool) -> Result<(), String> {
        let hard = self.group_members(name)?;
        let adj = self.vertex_adjacency();
        let mut out: BTreeMap<u64, f64> = BTreeMap::new();
        let steps = f64::from(rings) + 1.0;
        let mut depth: BTreeMap<u64, u32> = BTreeMap::new();
        let mut queue: VecDeque<u64> = VecDeque::new();
        for v in &hard {
            if adj.get(v).into_iter().flatten().any(|n| !hard.contains(n)) {
                depth.insert(*v, 0);
                queue.push_back(*v);
            }
        }
        while let Some(v) = queue.pop_front() {
            let d = depth[&v];
            for n in adj.get(&v).into_iter().flatten() {
                if hard.contains(n) && !depth.contains_key(n) {
                    depth.insert(*n, d + 1);
                    queue.push_back(*n);
                }
            }
        }
        for v in &hard {
            let d = f64::from(depth.get(v).copied().unwrap_or(u32::MAX).min(rings));
            out.insert(*v, ((d + 1.0) / steps).min(1.0));
        }
        if outward {
            let mut frontier: BTreeSet<u64> = hard.clone();
            for k in 1..=rings {
                let next: BTreeSet<u64> = frontier
                    .iter()
                    .flat_map(|v| adj.get(v).into_iter().flatten().copied())
                    .filter(|n| !out.contains_key(n))
                    .collect();
                for n in &next {
                    out.insert(*n, (1.0 - f64::from(k) / steps).max(0.0));
                }
                frontier = next;
            }
        }
        self.groups.insert(name.to_owned(), out);
        Ok(())
    }

    /// The vertices of a group with a weight above 0.
    ///
    /// # Errors
    /// Not a group.
    pub fn group_members(&self, name: &str) -> Result<BTreeSet<u64>, String> {
        Ok(self
            .groups
            .get(name)
            .ok_or_else(|| format!("{name} is not a group"))?
            .iter()
            .filter(|(_, w)| **w > 0.0)
            .map(|(v, _)| *v)
            .collect())
    }

    /// Connected pieces of a vertex set (over edges whose ends are both in
    /// it), largest first.
    #[must_use]
    pub fn vertex_components(&self, set: &BTreeSet<u64>) -> Vec<BTreeSet<u64>> {
        let adj = self.vertex_adjacency();
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let mut out = Vec::new();
        for start in set {
            if seen.contains(start) {
                continue;
            }
            let mut piece = BTreeSet::from([*start]);
            let mut queue = VecDeque::from([*start]);
            while let Some(v) = queue.pop_front() {
                for n in adj.get(&v).into_iter().flatten() {
                    if set.contains(n) && piece.insert(*n) {
                        queue.push_back(*n);
                    }
                }
            }
            seen.extend(piece.iter().copied());
            out.push(piece);
        }
        out.sort_by_key(|p| std::cmp::Reverse(p.len()));
        out
    }

    /// Drop every island smaller than `min_vertices` from a group (the
    /// largest piece always stays). Returns how many vertices went.
    ///
    /// # Errors
    /// Not a group.
    pub fn group_drop_islands(&mut self, name: &str, min_vertices: usize) -> Result<usize, String> {
        let pieces = self.vertex_components(&self.group_members(name)?);
        let mut dropped = 0;
        if let Some(group) = self.groups.get_mut(name) {
            for piece in pieces.iter().skip(1).filter(|p| p.len() < min_vertices) {
                for v in piece {
                    group.remove(v);
                }
                dropped += piece.len();
            }
        }
        Ok(dropped)
    }

    /// The summary of one group: size, bbox, area, border length and
    /// jaggedness, connected components with every island's size, centroid and
    /// distance from the main piece, and overlaps with other groups. Islands
    /// are flagged, never refused.
    ///
    /// # Errors
    /// Not a group.
    pub fn group_summary(&self, name: &str) -> Result<Value, String> {
        let set = self.group_members(name)?;
        let pos = |v: &u64| self.model.vertices.get(v).copied();
        let adj = self.vertex_adjacency();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in set.iter().filter_map(pos) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let (mut faces, mut area) = (0_usize, 0.0);
        for corners in self.model.faces.values().filter(|c| c.iter().all(|v| set.contains(v))) {
            faces += 1;
            let p: Vec<V3> = corners.iter().filter_map(pos).collect();
            area += length(area_vector(&p)) / 2.0;
        }
        let (mut border_edges, mut border_length) = (0_usize, 0.0);
        let mut border: BTreeSet<u64> = BTreeSet::new();
        for v in &set {
            for n in adj.get(v).into_iter().flatten().filter(|n| !set.contains(n)) {
                border_edges += 1;
                border.insert(*v);
                if let (Some(a), Some(b)) = (pos(v), pos(n)) {
                    border_length += length(sub(a, b));
                }
            }
        }
        let (jag_p95, jag_max) = self.border_jag(&border, &adj);
        let pieces = self.vertex_components(&set);
        let main = pieces.first().cloned().unwrap_or_default();
        let main_points: Vec<V3> = main.iter().filter_map(pos).collect();
        let step = (main_points.len() / 2000).max(1);
        let islands: Vec<Value> = pieces
            .iter()
            .skip(1)
            .map(|piece| {
                let pts: Vec<V3> = piece.iter().filter_map(pos).collect();
                let gap = pts
                    .iter()
                    .flat_map(|p| main_points.iter().step_by(step).map(move |q| length(sub(*p, *q))))
                    .fold(f64::INFINITY, f64::min);
                let faces = self.model.faces.values().filter(|c| c.iter().all(|v| piece.contains(v))).count();
                let first = piece.iter().next().copied().unwrap_or(0);
                object([
                    ("vertices", int_of(piece.len())),
                    ("faces", int_of(faces)),
                    ("centroid", point(mean_of(&pts))),
                    ("distance_from_main", float(gap)),
                    ("vertex", int(i64::try_from(first).unwrap_or(0))),
                ])
            })
            .collect();
        let overlaps: Vec<Value> = self
            .groups
            .iter()
            .filter(|(other, _)| other.as_str() != name)
            .filter_map(|(other, g)| {
                let shared = g.iter().filter(|(v, w)| **w > 0.0 && set.contains(v)).count();
                (shared > 0).then(|| object([("group", string(other.clone())), ("shared_vertices", int_of(shared))]))
            })
            .collect();
        let soft = self.groups.get(name).map_or(0, |g| g.values().filter(|w| **w > 0.0 && **w < 1.0).count());
        let shape = self.group_shape_stats(&set, &adj);
        Ok(object([
            ("name", string(name)),
            ("vertices", int_of(set.len())),
            ("faces", int_of(faces)),
            ("area", float(area)),
            ("bbox", array(vec![point(lo), point(hi)])),
            ("soft_vertices", int_of(soft)),
            ("border_edges", int_of(border_edges)),
            ("border_length", float(border_length)),
            ("border_jag_p95_deg", float(jag_p95)),
            ("border_jag_max_deg", float(jag_max)),
            ("aspect_p50", float(shape.aspect_p50)),
            ("aspect_p95", float(shape.aspect_p95)),
            ("skew_p50_deg", float(shape.skew_p50_deg)),
            ("skew_p95_deg", float(shape.skew_p95_deg)),
            ("skew_max_deg", float(shape.skew_max_deg)),
            ("inside_offset_p95", float(shape.inside_offset_p95)),
            ("inside_offset_max", float(shape.inside_offset_max)),
            ("components", int_of(pieces.len())),
            ("main_vertices", int_of(main.len())),
            ("islands", array(if self.group_mirror.contains_key(name) { Vec::new() } else { islands })),
            ("overlaps", array(overlaps)),
            ("mirror", self.group_mirror.get(name).map_or(Value::Null, |m| {
                let found = self.pair_match(&set, m.axis, m.tolerance);
                object([
                    ("axis", string(["x", "y", "z"][m.axis])),
                    ("pairs", int_of(found.pairs)),
                    ("on_plane", int_of(found.on_plane)),
                    ("unmatched", int_of(found.unmatched.len())),
                    ("pair_match_max", float(found.max)),
                    ("pair_match_p95", float(found.p95)),
                ])
            })),
        ]))
    }


    /// Face aspect (longest/shortest edge) and quad-corner deviation from
    /// 90°, plus how far interior vertices sit inside a smooth quadratic
    /// fit of the border and a 1-ring of neighbouring surface (outliers
    /// off the border plane, such as a sticking-out part, are dropped).
    fn group_shape_stats(&self, set: &BTreeSet<u64>, adj: &Adjacency) -> ShapeStats {
        let mut aspects: Vec<f64> = Vec::new();
        let mut skews: Vec<f64> = Vec::new();
        for corners in self.model.faces.values().filter(|c| c.iter().all(|v| set.contains(v))) {
            let pts: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
            if pts.len() < 3 {
                continue;
            }
            let mut edges: Vec<f64> = (0..pts.len())
                .map(|index| length(sub(pts[(index + 1) % pts.len()], pts[index])))
                .collect();
            edges.sort_by(f64::total_cmp);
            if let (Some(&short), Some(&long)) = (edges.first(), edges.last()) {
                if short > 1e-18 {
                    aspects.push(long / short);
                }
            }
            if pts.len() == 4 {
                for corner in 0..4 {
                    let incoming = sub(pts[corner], pts[(corner + 3) % 4]);
                    let outgoing = sub(pts[(corner + 1) % 4], pts[corner]);
                    let denom = length(incoming) * length(outgoing);
                    if denom > 1e-18 {
                        let deg = (dot(incoming, outgoing) / denom).clamp(-1.0, 1.0).acos().to_degrees();
                        skews.push((deg - 90.0).abs());
                    }
                }
            }
        }
        let (border, samples) = self.group_fit_samples(set, adj);
        let (inside_p95, inside_max) = self.fit_inside_offset(set, &border, &samples);
        ShapeStats {
            aspect_p50: ranked(&aspects, 50),
            aspect_p95: ranked(&aspects, 95),
            skew_p50_deg: ranked(&skews, 50),
            skew_p95_deg: ranked(&skews, 95),
            skew_max_deg: skews.iter().copied().fold(0.0, f64::max),
            inside_offset_p95: inside_p95,
            inside_offset_max: inside_max,
        }
    }

    /// Border vertices plus a 1-ring of outside neighbours that stay near
    /// the border's tangent plane.
    fn group_fit_samples(&self, set: &BTreeSet<u64>, adj: &Adjacency) -> (BTreeSet<u64>, Vec<V3>) {
        let mut border: BTreeSet<u64> = BTreeSet::new();
        let mut outside: BTreeSet<u64> = BTreeSet::new();
        for v in set {
            for n in adj.get(v).into_iter().flatten() {
                if !set.contains(n) {
                    border.insert(*v);
                    outside.insert(*n);
                }
            }
        }
        let rim: Vec<V3> = border.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
        let Some((_, _, _, normal)) = local_frame(&rim) else {
            return (border, rim);
        };
        let origin = mean_of(&rim);
        let span = rim.iter().map(|point| length(sub(*point, origin))).fold(0.0, f64::max).max(1e-6);
        let mut samples = rim;
        for point in outside.iter().filter_map(|v| self.model.vertices.get(v).copied()) {
            if dot(sub(point, origin), normal).abs() <= 0.35 * span {
                samples.push(point);
            }
        }
        (border, samples)
    }

    fn group_mean_normal(&self, set: &BTreeSet<u64>) -> V3 {
        let mut accumulated = [0.0; 3];
        for corners in self.model.faces.values().filter(|c| c.iter().all(|v| set.contains(v))) {
            let pts: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
            accumulated = add(accumulated, area_vector(&pts));
        }
        accumulated
    }

    fn fit_inside_offset(&self, set: &BTreeSet<u64>, border: &BTreeSet<u64>, samples: &[V3]) -> (f64, f64) {
        let Some(mut fit) = fit_quadratic(samples) else {
            return (0.0, 0.0);
        };
        // +z is outward, so a vertex inward of the fit has z_fit - z > 0.
        if dot(fit.axis_z, self.group_mean_normal(set)) < 0.0 {
            fit.axis_z = scale(fit.axis_z, -1.0);
            for term in &mut fit.coeff {
                *term = -*term;
            }
        }
        let mut inward: Vec<f64> = Vec::new();
        for vert in set {
            if border.contains(vert) {
                continue;
            }
            let Some(point) = self.model.vertices.get(vert).copied() else { continue };
            let delta = sub(point, fit.origin);
            let local_x = dot(delta, fit.axis_x);
            let local_y = dot(delta, fit.axis_y);
            let local_z = dot(delta, fit.axis_z);
            let z_fit = fit.coeff[0] * local_x * local_x
                + fit.coeff[1] * local_x * local_y
                + fit.coeff[2] * local_y * local_y
                + fit.coeff[3] * local_x
                + fit.coeff[4] * local_y
                + fit.coeff[5];
            let inside = z_fit - local_z;
            if inside > 0.0 {
                inward.push(inside);
            }
        }
        (ranked(&inward, 95), inward.iter().copied().fold(0.0, f64::max))
    }

    /// How jagged a group's border is: at each border vertex with two border
    /// neighbours, how far its turn is from the mean of its neighbours' turns.
    fn border_jag(&self, border: &BTreeSet<u64>, adj: &Adjacency) -> (f64, f64) {
        let pos = |v: &u64| self.model.vertices.get(v).copied();
        let turn_at = |v: u64| -> Option<(f64, [u64; 2])> {
            let nb: Vec<u64> = adj.get(&v)?.iter().copied().filter(|n| border.contains(n)).collect();
            let [first, second] = nb[..] else { return None };
            let (here, back, ahead) = (pos(&v)?, pos(&first)?, pos(&second)?);
            let (incoming, outgoing) = (sub(here, back), sub(ahead, here));
            let denom = length(incoming) * length(outgoing);
            (denom > 1e-18).then(|| ((dot(incoming, outgoing) / denom).clamp(-1.0, 1.0).acos().to_degrees(), [first, second]))
        };
        let turns: BTreeMap<u64, (f64, [u64; 2])> = border.iter().filter_map(|v| turn_at(*v).map(|t| (*v, t))).collect();
        let mut jags: Vec<f64> = turns
            .values()
            .filter_map(|(turn, [first, second])| Some((turn - f64::midpoint(turns.get(first)?.0, turns.get(second)?.0)).abs()))
            .collect();
        jags.sort_by(f64::total_cmp);
        let max = jags.last().copied().unwrap_or(0.0);
        let rank = (jags.len().saturating_sub(1) * 95 + 50) / 100;
        (jags.get(rank).copied().unwrap_or(0.0), max)
    }

    /// Faces outside a closed part that it hides: face centres inside it (ray
    /// parity) or, with `reach` above 0, behind it along the face normal.
    ///
    /// # Errors
    /// Not a part.
    pub fn faces_hidden_by(&self, part: &str, reach: f64) -> Result<BTreeSet<u64>, String> {
        let inside = self.part_vertices(part, true)?;
        let tris: Vec<[V3; 3]> = self
            .model
            .faces
            .values()
            .filter(|corners| corners.iter().all(|v| inside.contains(v)))
            .flat_map(|corners| {
                let p: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
                (1..p.len().saturating_sub(1)).map(|i| [p[0], p[i], p[i + 1]]).collect::<Vec<_>>()
            })
            .collect();
        let ray = |origin: V3, dir: V3| -> (usize, f64) {
            let (mut hits, mut near) = (0, f64::INFINITY);
            for tri in &tris {
                if let Some(along) = ray_triangle(origin, dir, tri) {
                    hits += 1;
                    near = near.min(along);
                }
            }
            (hits, near)
        };
        let skew = [0.267_261, 0.534_522, 0.801_784];
        let mut out = BTreeSet::new();
        for (f, corners) in &self.model.faces {
            if corners.iter().any(|v| inside.contains(v)) {
                continue;
            }
            let p: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
            let n = area_vector(&p);
            let len = length(n);
            let behind = reach > 0.0 && len > 1e-18 && ray(mean_of(&p), scale(n, 1.0 / len)).1 <= reach;
            if ray(mean_of(&p), skew).0 % 2 == 1 || behind {
                out.insert(*f);
            }
        }
        Ok(out)
    }

    /// Tangential relax: each vertex slides toward the mean of its
    /// neighbours with the normal part of the move removed, so spacing evens
    /// out and the shape holds. `factor` is the step (0 to 1).
    pub fn tangential_relax(&mut self, set: &BTreeSet<u64>, factor: f64, repeat: u32) {
        let adj = self.vertex_adjacency();
        let mut uses: BTreeMap<[u64; 2], usize> = BTreeMap::new();
        for corners in self.model.faces.values() {
            for (at, first) in corners.iter().enumerate() {
                let second = corners[(at + 1) % corners.len()];
                *uses.entry([*first.min(&second), *first.max(&second)]).or_insert(0) += 1;
            }
        }
        let open: BTreeSet<u64> = uses.iter().filter(|(_, n)| **n == 1).flat_map(|(edge, _)| *edge).collect();
        let set: BTreeSet<u64> = set.difference(&open).copied().collect();
        let set = &set;
        for _ in 0..repeat {
            let mut normals: BTreeMap<u64, V3> = BTreeMap::new();
            for corners in self.model.faces.values() {
                let p: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
                let n = area_vector(&p);
                for v in corners {
                    let slot = normals.entry(*v).or_insert([0.0; 3]);
                    *slot = add(*slot, n);
                }
            }
            let mut moves: Vec<(u64, V3)> = Vec::new();
            for v in set {
                let (Some(p), Some(nb)) = (self.model.vertices.get(v), adj.get(v)) else { continue };
                let pts: Vec<V3> = nb.iter().filter_map(|n| self.model.vertices.get(n).copied()).collect();
                if pts.is_empty() {
                    continue;
                }
                let mut delta = sub(mean_of(&pts), *p);
                if let Some(n) = normals.get(v) {
                    let len = length(*n);
                    if len > 1e-18 {
                        let n = scale(*n, 1.0 / len);
                        delta = sub(delta, scale(n, dot(delta, n)));
                    }
                }
                moves.push((*v, add(*p, scale(delta, factor))));
            }
            for (v, p) in moves {
                self.model.vertices.insert(v, p);
            }
        }
    }

    /// After a command ran on `self` (a copy of `before`), make the lock
    /// hold: put every weight-0 vertex back bit-identical, scale the moves of
    /// soft vertices by weight, and refuse what would delete a locked vertex
    /// or add, delete or rewire a face whose vertices are all locked.
    ///
    /// # Errors
    /// An edit that touches locked topology; the caller restores `before`.
    pub fn enforce_lock(&mut self, before: &Mesh, weights: &BTreeMap<u64, f64>) -> Result<Held, String> {
        // Vertices created by this command are part of the edit, not locked.
        // (A missing weight on a *pre-existing* vertex is still 0 / locked.)
        let w = |v: &u64| {
            if before.model.vertices.contains_key(v) {
                weights.get(v).copied().unwrap_or(0.0)
            } else {
                1.0
            }
        };
        let gone = before.model.vertices.keys().filter(|v| !self.model.vertices.contains_key(v) && w(v) <= 0.0).count();
        if gone > 0 {
            return Err(format!("refused: the command would delete {gone} locked vertices; edit inside the active groups or unlock first (group op unlock)"));
        }
        for (f, corners) in &before.model.faces {
            if corners.iter().all(|v| w(v) <= 0.0) && self.model.faces.get(f) != Some(corners) {
                return Err("refused: the command would delete or rewire a face that is entirely locked; edit inside the active groups or unlock first (group op unlock)".into());
            }
        }
        for (f, corners) in &self.model.faces {
            if !before.model.faces.contains_key(f)
                && corners.iter().all(|v| before.model.vertices.contains_key(v) && w(v) <= 0.0)
            {
                return Err("refused: the command would add a face of only locked vertices; edit inside the active groups or unlock first (group op unlock)".into());
            }
        }
        let mut held = Held::default();
        for (v, old) in &before.model.vertices {
            let Some(new) = self.model.vertices.get(v).copied() else { continue };
            let weight = w(v);
            if new.iter().zip(old).all(|(now, was)| now.to_bits() == was.to_bits()) || weight >= 1.0 {
                continue;
            }
            if weight <= 0.0 {
                held.vertices += 1;
                held.max_distance = held.max_distance.max(length(sub(new, *old)));
                self.model.vertices.insert(*v, *old);
            } else {
                self.model.vertices.insert(*v, add(*old, scale(sub(new, *old), weight)));
            }
        }
        Ok(held)
    }

    /// The refusal for an edit whose every move was held by the lock: the
    /// command ran, but nothing it changed is outside the locked vertices, so
    /// a reply of `ok` would read as an edit that was made.
    #[must_use]
    pub fn fully_held_refusal(&self, named: &[String], held: usize) -> String {
        let by = if named.is_empty() {
            "the live mirror (its derived half is not editable)".to_owned()
        } else {
            format!("the group lock ({})", named.join(", "))
        };
        format!(
            "refused: every vertex this edit moves is locked ({held} vertices held by {by}) and nothing was changed; \
             select vertices inside the active groups, name them with in_groups, or unlock first (group op unlock)"
        )
    }

    /// Put vertices created since `before` into each named group at weight 1,
    /// so a remesh or subdivide inside a lock does not freeze its own new verts.
    pub fn admit_new_vertices(&mut self, before: &Mesh, names: &[String]) {
        let fresh: Vec<u64> = self
            .model
            .vertices
            .keys()
            .copied()
            .filter(|v| !before.model.vertices.contains_key(v))
            .collect();
        if fresh.is_empty() || names.is_empty() {
            return;
        }
        for name in names {
            let group = self.groups.entry(name.clone()).or_default();
            for v in &fresh {
                group.entry(*v).or_insert(1.0);
            }
        }
    }

    /// Tint `rgb` (a rendered view) with up to any number of groups, three per
    /// raster pass, each in its own colour scaled by vertex weight. Returns
    /// the legend, name to hex colour.
    ///
    /// # Errors
    /// A name that is not a group.
    pub fn groups_overlay(
        &self,
        camera: &crate::shade::Camera,
        size: usize,
        names: &[String],
        clay: &crate::shade::Shaded,
        rgb: &mut [u8],
    ) -> Result<Vec<(String, String)>, String> {
        const PALETTE: [[f64; 3]; 8] = [
            [230.0, 60.0, 50.0],
            [60.0, 140.0, 235.0],
            [70.0, 200.0, 90.0],
            [245.0, 200.0, 40.0],
            [190.0, 80.0, 220.0],
            [40.0, 210.0, 210.0],
            [250.0, 130.0, 30.0],
            [240.0, 120.0, 190.0],
        ];
        let (right, up, toward) = camera.axes();
        let half = crate::reference::count(size) / 2.0;
        let mut tint = vec![[0.0_f64; 3]; size * size];
        let mut total = vec![0.0_f64; size * size];
        for (pass, chunk) in names.chunks(3).enumerate() {
            let weights: Vec<&BTreeMap<u64, f64>> = chunk
                .iter()
                .map(|name| self.groups.get(name).ok_or_else(|| format!("{name} is not a group")))
                .collect::<Result<_, _>>()?;
            let mut layer = crate::shade::Shaded {
                width: size,
                height: size,
                covered: vec![false; size * size],
                shade: vec![0.0; size * size],
                normal: vec![[0.0; 3]; size * size],
                depth: vec![f64::NEG_INFINITY; size * size],
                backfacing: 0,
            };
            let mut facing = vec![true; size * size];
            for corners in self.model.faces.values() {
                let projected: Vec<([f64; 3], V3)> = corners
                    .iter()
                    .filter_map(|v| {
                        let offset = sub(*self.model.vertices.get(v)?, camera.center);
                        let carry = |k: usize| weights.get(k).and_then(|g| g.get(v)).copied().unwrap_or(0.0);
                        Some((
                            [half + dot(offset, right) / camera.extent * half, half - dot(offset, up) / camera.extent * half, dot(offset, toward)],
                            [carry(0), carry(1), carry(2)],
                        ))
                    })
                    .collect();
                for k in 1..projected.len().saturating_sub(1) {
                    crate::shade::raster(&mut layer, &mut facing, [projected[0], projected[k], projected[k + 1]]);
                }
            }
            for pixel in 0..size * size {
                for (k, weight) in layer.normal[pixel].iter().enumerate().take(chunk.len()) {
                    let colour = PALETTE[(pass * 3 + k) % PALETTE.len()];
                    let w = weight.clamp(0.0, 1.0);
                    total[pixel] += w;
                    for channel in 0..3 {
                        tint[pixel][channel] += w * colour[channel];
                    }
                }
            }
        }
        for pixel in 0..size * size {
            if !clay.covered[pixel] || total[pixel] <= 1e-9 {
                continue;
            }
            let mix = total[pixel].min(1.0) * 0.8;
            for channel in 0..3 {
                let group_colour = tint[pixel][channel] / total[pixel];
                let base = f64::from(rgb[pixel * 3 + channel]);
                rgb[pixel * 3 + channel] = crate::shade::byte(base + (group_colour * (0.4 + 0.6 * clay.shade[pixel]) - base) * mix);
            }
        }
        Ok(names
            .iter()
            .enumerate()
            .map(|(k, name)| {
                let [red, green, blue] = PALETTE[k % PALETTE.len()].map(crate::shade::byte);
                (name.clone(), format!("#{red:02x}{green:02x}{blue:02x}"))
            })
            .collect())
    }
}
