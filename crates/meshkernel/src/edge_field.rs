//! How much a surface turns near a point: the measure edge wear and cavity
//! dirt read in the material bake ([`crate::material_bake`]).
//!
//! Each mesh edge between two faces turns the surface by its dihedral angle,
//! convex or concave. [`EdgeField::turning`] sums, for every edge near `p`,
//! that angle times the share of a `2 r` span the edge has inside the ball of
//! radius `r` around `p`. A long sharp 90 degree edge through `p` gives
//! `pi / 2`; a bevel of many small steps gives about the same; a flat face
//! gives 0, however its triangles lie. The value does not depend on how
//! finely an edge is cut along its length. It is the integral of the normal
//! curvature across the ball, a curvature at the scale `r`, and it does not
//! spread a corner's curvature over the faces next to it, as a per-vertex
//! curvature does when the bake interpolates it across a large flat face.

use std::collections::BTreeMap;

use crate::bake_maps::usize_to_f64;
use crate::vec3::{add, dot, length, newell, scale, sub, V3};
use crate::Mesh;

/// An edge that turns less than this (radians) is flat and is not stored.
const FLAT_EDGE: f64 = 0.0175;
/// The most cells one axis of the grid has.
const MAX_CELLS: usize = 2048;

#[derive(Clone, Copy, Debug)]
struct Edge {
    a: V3,
    b: V3,
    /// The dihedral turn in radians: above 0 convex, below 0 concave.
    turn: f64,
}

/// The turning edges of one mesh, in a uniform grid.
#[derive(Clone, Debug)]
pub struct EdgeField {
    edges: Vec<Edge>,
    min: V3,
    cell: f64,
    dims: [usize; 3],
    /// `(cell key, edge index)`, sorted by key.
    cells: Vec<(usize, u32)>,
}

/// The convex and the concave turning near a point, each 0 or more, radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turning {
    pub convex: f64,
    pub concave: f64,
}

impl EdgeField {
    /// The turning edges of `mesh`, on a grid of `cell` (the radius most
    /// queries use; a larger radius reads more cells).
    #[must_use]
    pub fn build(mesh: &Mesh, cell: f64) -> Self {
        Self::build_filtered(mesh, cell, |_| true)
    }

    /// [`EdgeField::build`] with only the faces `keep` accepts. A face left
    /// out adds no edge, and an edge it shared with a kept face has one face
    /// and does not turn.
    #[must_use]
    pub fn build_filtered(mesh: &Mesh, cell: f64, keep: impl Fn(u64) -> bool) -> Self {
        let mut normals: BTreeMap<u64, (V3, V3)> = BTreeMap::new();
        for (&face, corners) in &mesh.model.faces {
            if !keep(face) {
                continue;
            }
            let pts: Vec<V3> = corners.iter().filter_map(|v| mesh.model.vertices.get(v).copied()).collect();
            if pts.len() < 3 || pts.len() != corners.len() {
                continue;
            }
            let n = newell(&pts);
            let len = length(n);
            if len <= 0.0 {
                continue;
            }
            let centre = scale(pts.iter().fold([0.0; 3], |acc, p| add(acc, *p)), 1.0 / usize_to_f64(pts.len()));
            normals.insert(face, (scale(n, 1.0 / len), centre));
        }
        let mut sides: BTreeMap<(u64, u64), Vec<u64>> = BTreeMap::new();
        for (&face, corners) in &mesh.model.faces {
            if !normals.contains_key(&face) {
                continue;
            }
            for i in 0..corners.len() {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                if a != b {
                    sides.entry((a.min(b), a.max(b))).or_default().push(face);
                }
            }
        }
        let mut edges = Vec::new();
        let mut min = [f64::INFINITY; 3];
        let mut max = [f64::NEG_INFINITY; 3];
        for ((a, b), faces) in &sides {
            let [f, g] = faces.as_slice() else {
                continue;
            };
            let (Some(&(n1, _)), Some(&(n2, c2))) = (normals.get(f), normals.get(g)) else {
                continue;
            };
            let (Some(&pa), Some(&pb)) = (mesh.model.vertices.get(a), mesh.model.vertices.get(b)) else {
                continue;
            };
            let angle = dot(n1, n2).clamp(-1.0, 1.0).acos();
            if angle < FLAT_EDGE {
                continue;
            }
            // Convex when the second face falls away below the first face's plane.
            let mid = scale(add(pa, pb), 0.5);
            let turn = if dot(n1, sub(c2, mid)) <= 0.0 { angle } else { -angle };
            for k in 0..3 {
                min[k] = min[k].min(pa[k]).min(pb[k]);
                max[k] = max[k].max(pa[k]).max(pb[k]);
            }
            edges.push(Edge { a: pa, b: pb, turn });
        }
        if edges.is_empty() {
            return Self { edges, min: [0.0; 3], cell: 1.0, dims: [1; 3], cells: Vec::new() };
        }
        let extent = (0..3).map(|k| max[k] - min[k]).fold(0.0, f64::max);
        let cell = cell.max(extent / usize_to_f64(MAX_CELLS)).max(1.0e-9);
        let dims = [0, 1, 2].map(|k| floor_index((max[k] - min[k]) / cell, MAX_CELLS) + 1);
        let mut field = Self { edges, min, cell, dims, cells: Vec::new() };
        let mut cells = Vec::new();
        for (index, edge) in field.edges.iter().enumerate() {
            let Ok(id) = u32::try_from(index) else {
                break;
            };
            // Points every half cell along the edge: every point of the edge
            // is within a quarter cell of a stored cell.
            let steps = floor_index(length(sub(edge.b, edge.a)) / (cell * 0.5), usize::MAX / 2) + 1;
            let mut last = usize::MAX;
            for s in 0..=steps {
                let t = usize_to_f64(s) / usize_to_f64(steps);
                let key = field.key(add(edge.a, scale(sub(edge.b, edge.a), t)));
                if key != last {
                    cells.push((key, id));
                    last = key;
                }
            }
        }
        cells.sort_unstable();
        cells.dedup();
        field.cells = cells;
        field
    }

    fn index(&self, p: V3) -> [usize; 3] {
        [0, 1, 2].map(|k| floor_index((p[k] - self.min[k]) / self.cell, self.dims[k] - 1))
    }

    fn key(&self, p: V3) -> usize {
        let [x, y, z] = self.index(p);
        (x * self.dims[1] + y) * self.dims[2] + z
    }

    /// The turning of the surface in the ball of radius `r` around `p`.
    #[must_use]
    pub fn turning(&self, p: V3, r: f64) -> Turning {
        let mut out = Turning::default();
        if self.cells.is_empty() || r <= 0.0 {
            return out;
        }
        let reach = r + self.cell * 0.25;
        let lo = self.index(sub(p, [reach; 3]));
        let hi = self.index(add(p, [reach; 3]));
        let mut near: Vec<u32> = Vec::new();
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                let row = (x * self.dims[1] + y) * self.dims[2];
                let (first, last) = (row + lo[2], row + hi[2]);
                let start = self.cells.partition_point(|c| c.0 < first);
                for &(key, id) in &self.cells[start..] {
                    if key > last {
                        break;
                    }
                    near.push(id);
                }
            }
        }
        near.sort_unstable();
        near.dedup();
        for id in near {
            let Some(edge) = usize::try_from(id).ok().and_then(|i| self.edges.get(i)) else {
                continue;
            };
            let inside = length_in_ball(edge.a, edge.b, p, r);
            if inside <= 0.0 {
                continue;
            }
            let share = edge.turn * inside / (2.0 * r);
            if share > 0.0 {
                out.convex += share;
            } else {
                out.concave -= share;
            }
        }
        out
    }
}

/// The length of the segment `from`-`to` inside the ball of `radius` around `centre`.
fn length_in_ball(from: V3, to: V3, centre: V3, radius: f64) -> f64 {
    let along = sub(to, from);
    let len2 = dot(along, along);
    if len2 <= 0.0 {
        return 0.0;
    }
    let t0 = dot(sub(centre, from), along) / len2;
    let closest = add(from, scale(along, t0));
    let gap2 = dot(sub(closest, centre), sub(closest, centre));
    if gap2 >= radius * radius {
        return 0.0;
    }
    let half = ((radius * radius - gap2) / len2).sqrt();
    let (enter, leave) = ((t0 - half).max(0.0), (t0 + half).min(1.0));
    (leave - enter).max(0.0) * len2.sqrt()
}

/// `floor(v)` clamped to `0..=limit`, with no float to integer cast.
fn floor_index(v: f64, limit: usize) -> usize {
    if v <= 0.0 || !v.is_finite() {
        return 0;
    }
    let (mut lo, mut hi) = (0_usize, limit);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;

    #[test]
    fn a_box_edge_turns_a_quarter_turn_and_a_face_centre_none() {
        let Ok(cube) = primitives::cuboid([1.0, 1.0, 1.0]) else {
            unreachable!("a unit cuboid builds");
        };
        let field = EdgeField::build(&cube, 0.05);
        let half = std::f64::consts::FRAC_PI_2;
        // The middle of the edge where the +x and +y faces meet.
        let on_edge = field.turning([0.5, 0.5, 0.0], 0.05);
        assert!((on_edge.convex - half).abs() < 1.0e-6 && on_edge.concave == 0.0, "{on_edge:?}");
        let face = field.turning([0.5, 0.0, 0.0], 0.05);
        assert_eq!(face, Turning::default());
        // Halfway into the ball the edge holds sqrt(1 - 0.25) of its span.
        let off = field.turning([0.5, 0.475, 0.0], 0.05);
        assert!((off.convex - half * 0.75_f64.sqrt()).abs() < 1.0e-3, "{off:?}");
    }
}
