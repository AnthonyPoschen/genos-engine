//! A spatial index for brush strokes on dense meshes. A stroke on a 50k
//! vertex sculpt level used to scan every vertex and every face for every dab
//! (to find the vertices under the brush, their normals, their neighbours and
//! the nearest surface point). The index buckets vertices in a grid and keeps
//! each vertex's faces and neighbours, so a dab touches only what is near it.
//!
//! It gives exactly the same result as the plain scans: a vertex moves to its
//! new grid cell as the brush moves it, queries filter on the current
//! positions, and faces are walked in ascending id order as the scans walk
//! them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::deform_ops::{closest_on_triangle, Brush};
use crate::vec3::{add, centroid, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

pub(crate) struct SculptIndex {
    cell: f64,
    grid: HashMap<[u64; 3], Vec<u64>>,
    vertex_faces: BTreeMap<u64, Vec<u64>>,
    neighbours: BTreeMap<u64, BTreeSet<u64>>,
    /// A box holding every vertex (grown as vertices move).
    lo: V3,
    hi: V3,
    /// At least the widest face (largest distance between two of its
    /// corners): measured when built, and raised by each dab's faces.
    widest: f64,
}

/// A grid cell: each coordinate's floor in cell units, as whole-valued
/// floats (exact far beyond any mesh), keyed by their bits; `+ 0.0` folds
/// −0 into 0.
fn floors(p: V3, cell: f64) -> [f64; 3] {
    [
        (p[0] / cell).floor() + 0.0,
        (p[1] / cell).floor() + 0.0,
        (p[2] / cell).floor() + 0.0,
    ]
}

fn key(f: [f64; 3]) -> [u64; 3] {
    [f[0].to_bits(), f[1].to_bits(), f[2].to_bits()]
}

fn cell_of(p: V3, cell: f64) -> [u64; 3] {
    key(floors(p, cell))
}

/// Whole numbers from `lo` to `hi`.
fn steps(lo: f64, hi: f64) -> impl Iterator<Item = f64> {
    std::iter::successors(Some(lo), move |x| (x + 1.0 <= hi).then_some(x + 1.0))
        .filter(move |x| *x <= hi)
}

/// The largest distance between two corners of a face.
fn diameter(mesh: &Mesh, corners: &[u64]) -> f64 {
    let points: Vec<V3> = corners
        .iter()
        .filter_map(|c| mesh.model.vertices.get(c).copied())
        .collect();
    let mut out: f64 = 0.0;
    for (i, p) in points.iter().enumerate() {
        for q in &points[i + 1..] {
            out = out.max(length(sub(*p, *q)));
        }
    }
    out
}

impl SculptIndex {
    pub(crate) fn new(mesh: &Mesh, cell: f64) -> Self {
        let cell = cell.max(1e-6);
        let mut grid: HashMap<[u64; 3], Vec<u64>> = HashMap::new();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (id, p) in &mesh.model.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            grid.entry(cell_of(*p, cell)).or_default().push(*id);
        }
        let mut vertex_faces: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut neighbours: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut widest: f64 = 0.0;
        for (&face, corners) in &mesh.model.faces {
            widest = widest.max(diameter(mesh, corners));
            for (i, &a) in corners.iter().enumerate() {
                vertex_faces.entry(a).or_default().push(face);
                let b = corners[(i + 1) % corners.len()];
                neighbours.entry(a).or_default().insert(b);
                neighbours.entry(b).or_default().insert(a);
            }
        }
        for faces in vertex_faces.values_mut() {
            faces.sort_unstable();
            faces.dedup();
        }
        Self {
            cell,
            grid,
            vertex_faces,
            neighbours,
            lo,
            hi,
            widest,
        }
    }

    /// Vertex ids within `r` of `p` at their current positions, ascending.
    fn within(&self, mesh: &Mesh, p: V3, r: f64) -> Vec<u64> {
        let (lo, hi) = (
            floors(sub(p, [r; 3]), self.cell),
            floors(add(p, [r; 3]), self.cell),
        );
        let mut out = Vec::new();
        for x in steps(lo[0], hi[0]) {
            for y in steps(lo[1], hi[1]) {
                for z in steps(lo[2], hi[2]) {
                    if let Some(ids) = self.grid.get(&key([x, y, z])) {
                        out.extend(ids.iter().copied().filter(|id| {
                            mesh.model
                                .vertices
                                .get(id)
                                .is_some_and(|q| length(sub(*q, p)) <= r)
                        }));
                    }
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Faces a ray from `origin` along unit `dir` could meet: those with a
    /// corner within the widest face of the line. The line is sampled every
    /// half cell across the mesh's bounds, and each sample gathers vertices
    /// within the widest face plus a quarter cell, which covers every point
    /// of the line in between.
    fn faces_near_ray(&self, mesh: &Mesh, origin: V3, dir: V3) -> BTreeSet<u64> {
        let (lo, hi) = (self.lo, self.hi);
        // Where the line crosses the bounding box (slab test).
        let (mut enter, mut leave) = (0.0f64, f64::INFINITY);
        for k in 0..3 {
            if dir[k].abs() < 1e-15 {
                if origin[k] < lo[k] || origin[k] > hi[k] {
                    return BTreeSet::new();
                }
                continue;
            }
            let (a, b) = ((lo[k] - origin[k]) / dir[k], (hi[k] - origin[k]) / dir[k]);
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
        }
        if enter > leave {
            return BTreeSet::new();
        }
        let step = self.cell * 0.5;
        let reach = self.widest + step * 0.5;
        let mut found = BTreeSet::new();
        let mut t = enter;
        loop {
            let at = add(origin, scale(dir, t.min(leave)));
            found.extend(self.within(mesh, at, reach));
            if t >= leave {
                break;
            }
            t += step;
        }
        self.faces_of(found.iter())
    }

    /// Keep a moved vertex in the right cell.
    fn moved(&mut self, id: u64, from: V3, to: V3) {
        for k in 0..3 {
            self.lo[k] = self.lo[k].min(to[k]);
            self.hi[k] = self.hi[k].max(to[k]);
        }
        let (a, b) = (cell_of(from, self.cell), cell_of(to, self.cell));
        if a == b {
            return;
        }
        if let Some(ids) = self.grid.get_mut(&a) {
            ids.retain(|v| *v != id);
        }
        self.grid.entry(b).or_default().push(id);
    }

    /// Faces touching any of `vertices`, ascending.
    fn faces_of<'a>(&self, vertices: impl IntoIterator<Item = &'a u64>) -> BTreeSet<u64> {
        vertices
            .into_iter()
            .filter_map(|v| self.vertex_faces.get(v))
            .flatten()
            .copied()
            .collect()
    }
}

impl Mesh {
    fn index_for(&self, index: &mut Option<SculptIndex>, cell: f64) {
        if index.is_none() {
            *index = Some(SculptIndex::new(self, cell));
        }
    }

    /// [`Mesh::brush`] through an index that lives for a whole stroke. The
    /// index must have been built on this mesh, with no edits since but its
    /// own dabs.
    pub(crate) fn brush_indexed(
        &mut self,
        index: &mut Option<SculptIndex>,
        dab: (Brush, V3, f64, f64, V3),
    ) -> Result<usize, String> {
        let (kind, centre, radius, strength, delta) = dab;
        if !(radius.is_finite() && radius > 0.0) {
            return Err("the brush radius is above zero".into());
        }
        self.index_for(index, radius);
        let Some(ix) = index.as_mut() else {
            return Ok(0);
        };
        let selected = &self.selection.vertices;
        let under: BTreeMap<u64, f64> = ix
            .within(self, centre, radius)
            .into_iter()
            .filter(|v| selected.is_empty() || selected.contains(v))
            .filter_map(|v| {
                let d = length(sub(self.model.vertices[&v], centre));
                (d < radius).then(|| {
                    let u = 1.0 - d / radius;
                    (v, u * u * (3.0 - 2.0 * u))
                })
            })
            .collect();
        if under.is_empty() {
            return Ok(0);
        }
        // Vertex normals, summed over faces in ascending order as
        // `normals_at` does.
        let mut sums: BTreeMap<u64, V3> = under.keys().map(|v| (*v, [0.0; 3])).collect();
        for face in ix.faces_of(under.keys()) {
            let corners = &self.model.faces[&face];
            let points: Vec<V3> = corners
                .iter()
                .filter_map(|c| self.model.vertices.get(c).copied())
                .collect();
            let n = newell(&points);
            for c in corners {
                if let Some(s) = sums.get_mut(c) {
                    *s = add(*s, n);
                }
            }
        }
        let normals: BTreeMap<u64, V3> = sums
            .into_iter()
            .filter_map(|(v, n)| unit(n).map(|u| (v, u)))
            .collect();
        let points: Vec<V3> = under.keys().map(|v| self.model.vertices[v]).collect();
        let mid = centroid(&points);
        let mean_normal =
            unit(normals.values().fold([0.0; 3], |a, n| add(a, *n))).unwrap_or([0.0, 1.0, 0.0]);
        let flat_toward = |p: V3| {
            let to = sub(centre, p);
            sub(to, scale(mean_normal, dot(to, mean_normal)))
        };
        let steps: Vec<(u64, V3, V3)> = under
            .iter()
            .map(|(v, w)| {
                let p = self.model.vertices[v];
                let step = match kind {
                    Brush::Inflate => {
                        scale(normals.get(v).copied().unwrap_or([0.0; 3]), strength * w)
                    }
                    Brush::Draw => scale(mean_normal, strength * w),
                    Brush::Flatten => scale(
                        mean_normal,
                        -dot(sub(p, mid), mean_normal) * (strength / radius).min(1.0) * w,
                    ),
                    Brush::Pinch => scale(flat_toward(p), (strength / radius).min(1.0) * w),
                    Brush::Grab => scale(delta, *w),
                    Brush::Crease => add(
                        scale(flat_toward(p), 0.5 * (strength / radius).min(1.0) * w),
                        scale(mean_normal, -strength * w),
                    ),
                    Brush::Smooth => {
                        let near: Vec<V3> = ix
                            .neighbours
                            .get(v)
                            .into_iter()
                            .flatten()
                            .filter_map(|n| self.model.vertices.get(n).copied())
                            .collect();
                        if near.is_empty() {
                            [0.0; 3]
                        } else {
                            scale(sub(centroid(&near), p), strength.clamp(0.0, 1.0) * w)
                        }
                    }
                };
                (*v, p, step)
            })
            .collect();
        for (v, p, step) in steps {
            let to = add(p, step);
            ix.moved(v, p, to);
            self.model.vertices.insert(v, to);
        }
        for face in ix.faces_of(under.keys()) {
            ix.widest = ix.widest.max(diameter(self, &self.model.faces[&face]));
        }
        Ok(under.len())
    }

    /// [`Mesh::cast_toward`] through the index: the same hit.
    pub(crate) fn cast_toward_indexed(
        &self,
        index: &mut Option<SculptIndex>,
        point: V3,
        toward: V3,
        cell: f64,
    ) -> Option<crate::probe::Hit> {
        self.index_for(index, cell);
        let ix = index.as_ref()?;
        let (origin, dir) = self.ray_toward(point, toward)?;
        self.raycast_faces(origin, dir, ix.faces_near_ray(self, origin, dir))
    }

    /// The nearest surface point, through the index; the same point the plain
    /// scan over every face finds.
    pub(crate) fn nearest_surface_indexed(
        &self,
        index: &mut Option<SculptIndex>,
        point: V3,
        cell: f64,
    ) -> V3 {
        self.index_for(index, cell);
        let Some(ix) = index.as_ref() else {
            return point;
        };
        // The nearest vertex bounds the nearest surface point.
        let mut reach = ix.cell;
        let span = self
            .model
            .vertices
            .values()
            .next()
            .map_or(0.0, |p| length(sub(*p, point)));
        let nearest_vertex = loop {
            let found = ix.within(self, point, reach);
            if let Some(d) = found
                .iter()
                .filter_map(|v| self.model.vertices.get(v))
                .map(|q| length(sub(*q, point)))
                .min_by(f64::total_cmp)
            {
                break Some(d);
            }
            if reach > span {
                break None;
            }
            reach *= 2.0;
        };
        let Some(d) = nearest_vertex else {
            return self.nearest_surface(point);
        };
        // A triangle with a point within d has a corner within d plus the
        // widest face.
        let candidates = ix.within(self, point, d + ix.widest);
        let mut best = point;
        let mut best_d = f64::INFINITY;
        for face in ix.faces_of(candidates.iter()) {
            let pts: Vec<V3> = self.model.faces[&face]
                .iter()
                .filter_map(|v| self.model.vertices.get(v).copied())
                .collect();
            for k in 1..pts.len().saturating_sub(1) {
                let q = closest_on_triangle(point, [pts[0], pts[k], pts[k + 1]]);
                let dq = length(sub(q, point));
                if dq < best_d {
                    best_d = dq;
                    best = q;
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::SculptIndex;
    use crate::deform_ops::{splitmix, Brush};
    use crate::{primitives, Mesh};

    fn dense() -> Mesh {
        let mut mesh = primitives::uv_sphere(1.0, 16, 12).unwrap_or_default();
        let _ = mesh.subdivide(2, &[]);
        mesh
    }

    /// Every brush kind, at seeded spots, through the index and through the
    /// plain scans: the same vertices, bit for bit, and the same nearest
    /// surface points.
    #[test]
    fn the_index_matches_the_plain_scans() {
        let (mut fast, mut plain) = (dense(), dense());
        let mut index: Option<SculptIndex> = None;
        let mut seed = 11;
        let kinds = [
            Brush::Inflate,
            Brush::Draw,
            Brush::Flatten,
            Brush::Pinch,
            Brush::Grab,
            Brush::Crease,
            Brush::Smooth,
        ];
        for round in 0..140 {
            let r = [
                splitmix(&mut seed),
                splitmix(&mut seed),
                splitmix(&mut seed),
            ];
            let off = [r[0] * 1.6, r[1] * 1.6, r[2] * 1.6];
            let near_fast = fast.nearest_surface_indexed(&mut index, off, 0.2);
            let near_plain = plain.nearest_surface(off);
            assert_eq!(near_fast, near_plain, "nearest point, round {round}");
            let kind = kinds[round % kinds.len()];
            let strength = if kind == Brush::Smooth { 0.5 } else { 0.03 };
            let dab = (kind, near_plain, 0.2, strength, [0.0, 0.02, 0.01]);
            let a = fast.brush_indexed(&mut index, dab);
            let b = plain.brush(dab.0, dab.1, dab.2, dab.3, dab.4);
            assert_eq!(a, b, "touched, round {round}");
            assert!(
                fast.model.vertices == plain.model.vertices,
                "vertices, round {round}"
            );
        }
        // Rays from many directions, some missing: the same hit as the full
        // cast against every face.
        for round in 0..60 {
            let r = [
                splitmix(&mut seed),
                splitmix(&mut seed),
                splitmix(&mut seed),
            ];
            let point = [r[0] * 1.2, r[1] * 1.2, r[2] * 1.2];
            let toward = [r[2] + 0.3, r[0], r[1] - 0.2];
            assert_eq!(
                fast.cast_toward_indexed(&mut index, point, toward, 0.2),
                plain.cast_toward(point, toward),
                "ray, round {round}"
            );
        }
        // A selection limits both the same way.
        let some: Vec<u64> = plain.model.vertices.keys().copied().step_by(3).collect();
        fast.selection.vertices = some.iter().copied().collect();
        plain.selection.vertices = some.into_iter().collect();
        let a = fast.brush_indexed(
            &mut index,
            (Brush::Draw, [0.0, 0.0, 1.0], 0.5, 0.05, [0.0; 3]),
        );
        let b = plain.brush(Brush::Draw, [0.0, 0.0, 1.0], 0.5, 0.05, [0.0; 3]);
        assert_eq!(a, b);
        assert_eq!(fast.model.vertices, plain.model.vertices);
    }
}
