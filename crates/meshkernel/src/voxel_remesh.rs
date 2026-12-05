//! Uniform remesh through a voxel grid: an even, watertight surface at a
//! target edge length, for sculpting. A sculpt needs vertices spread evenly
//! so a brush behaves the same everywhere; a box-modelled mesh has slivers,
//! poles and stretched patches that a brush tears or pinches.
//!
//! The chosen faces (open boundaries capped with a fan first) are sampled
//! as inside or outside at every grid point by ray parity along each axis,
//! with the majority of the three axes deciding, so one stray crossing does
//! not punch a hole. A surface-nets pass puts one vertex in every cell the
//! surface crosses and one quad across every grid edge with a sign change;
//! the vertices are then projected onto the original surface and relaxed
//! along it. The result replaces the chosen faces.

#![allow(clippy::many_single_char_names, reason = "grid and geometry formulas: i, j, k, h, p")]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::deform_ops::closest_on_triangle;
use crate::reference::{cell, count};
use crate::vec3::{add, centroid, length, scale, sub, V3};
use crate::Mesh;

/// The most grid points one remesh may sample.
const MOST_POINTS: usize = 40_000_000;

/// What to remesh and how.
#[derive(Clone, Debug)]
pub struct VoxelAsk {
    /// Grid spacing: about the edge length of the result.
    pub edge: f64,
    /// Faces to remesh (every face when empty).
    pub faces: BTreeSet<u64>,
    /// Fill open boundaries with a fan before sampling; without it an open
    /// boundary is an error.
    pub cap: bool,
    /// Relax-and-project rounds after the first projection.
    pub relax: usize,
    /// A part to put the new vertices in (made if missing).
    pub part: Option<String>,
    /// Treat each connected piece as its own solid and keep the space
    /// inside any of them (a blockout of overlapping primitives). Without
    /// it, inside is decided over all the faces at once, so where two
    /// solids overlap the overlap counts as outside.
    pub union: bool,
}

/// What a remesh did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VoxelDone {
    pub vertices: usize,
    pub faces: usize,
    pub capped_loops: usize,
    pub grid: [usize; 3],
    /// Edges held by more than two faces (thin walls under a cell wide).
    pub non_manifold_edges: usize,
    /// Mean and largest distance from a new vertex to the old surface.
    pub mean_gap: f64,
    pub max_gap: f64,
    pub mean_edge: f64,
}

type Tri = [V3; 3];

/// Triangles binned in a uniform grid for nearest-point queries. Cells are
/// whole-valued floats (each coordinate's floor in cell units), keyed by
/// their bits.
struct TriGrid {
    tris: Vec<Tri>,
    cell: f64,
    bins: HashMap<[u64; 3], Vec<usize>>,
}

fn floors(p: V3, c: f64) -> [f64; 3] {
    [(p[0] / c).floor() + 0.0, (p[1] / c).floor() + 0.0, (p[2] / c).floor() + 0.0]
}

fn bits(f: [f64; 3]) -> [u64; 3] {
    [f[0].to_bits(), f[1].to_bits(), f[2].to_bits()]
}

/// Whole values from `lo` to `hi` inclusive.
fn steps(lo: f64, hi: f64) -> impl Iterator<Item = f64> {
    let mut at = lo;
    std::iter::from_fn(move || {
        (at <= hi).then(|| {
            at += 1.0;
            at - 1.0
        })
    })
}

impl TriGrid {
    fn new(tris: Vec<Tri>, cell_size: f64) -> Self {
        let mut bins: HashMap<[u64; 3], Vec<usize>> = HashMap::new();
        for (n, t) in tris.iter().enumerate() {
            let lo = floors([0, 1, 2].map(|k| t[0][k].min(t[1][k]).min(t[2][k])), cell_size);
            let hi = floors([0, 1, 2].map(|k| t[0][k].max(t[1][k]).max(t[2][k])), cell_size);
            for x in steps(lo[0], hi[0]) {
                for y in steps(lo[1], hi[1]) {
                    for z in steps(lo[2], hi[2]) {
                        bins.entry(bits([x, y, z])).or_default().push(n);
                    }
                }
            }
        }
        Self { tris, cell: cell_size, bins }
    }

    /// The nearest surface point within a few cells, if any.
    fn nearest(&self, p: V3) -> Option<V3> {
        let c = floors(p, self.cell);
        let mut best: Option<(f64, V3)> = None;
        for reach in [1.0, 2.0, 3.0, 4.0] {
            for x in steps(c[0] - reach, c[0] + reach) {
                for y in steps(c[1] - reach, c[1] + reach) {
                    for z in steps(c[2] - reach, c[2] + reach) {
                        let shell = (x - c[0]).abs().max((y - c[1]).abs()).max((z - c[2]).abs());
                        if reach > 1.0 && shell < reach {
                            continue;
                        }
                        for n in self.bins.get(&bits([x, y, z])).into_iter().flatten() {
                            let q = closest_on_triangle(p, self.tris[*n]);
                            let d = length(sub(q, p));
                            if best.is_none_or(|(b, _)| d < b) {
                                best = Some((d, q));
                            }
                        }
                    }
                }
            }
            // Anything not yet searched is at least `reach` cells away.
            if let Some((d, q)) = best {
                if d <= self.cell * reach {
                    return Some(q);
                }
            }
        }
        best.map(|(_, q)| q)
    }
}

/// Directed boundary loops of `faces`: chains of half-edges with no twin.
fn boundary_loops(faces: &[Vec<u64>]) -> Vec<Vec<u64>> {
    let mut half: BTreeSet<(u64, u64)> = BTreeSet::new();
    for f in faces {
        for i in 0..f.len() {
            half.insert((f[i], f[(i + 1) % f.len()]));
        }
    }
    let mut next: BTreeMap<u64, u64> = BTreeMap::new();
    for (a, b) in &half {
        if !half.contains(&(*b, *a)) {
            next.insert(*a, *b);
        }
    }
    let mut loops = Vec::new();
    while let Some((&start, _)) = next.iter().next() {
        let mut chain = vec![start];
        let mut at = next.remove(&start);
        while let Some(v) = at {
            if v == start {
                break;
            }
            chain.push(v);
            at = next.remove(&v);
        }
        if chain.len() >= 3 {
            loops.push(chain);
        }
    }
    loops
}

/// Where a ray along `axis` through `(s, t)` on the other two axes crosses
/// each triangle in `candidates`, as positions along the axis.
fn crossings(tris: &[Tri], candidates: &[usize], axis: usize, s: f64, t: f64) -> Vec<f64> {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut out = Vec::new();
    for n in candidates {
        let [a, b, c] = tris[*n];
        let d = (b[u] - a[u]) * (c[v] - a[v]) - (c[u] - a[u]) * (b[v] - a[v]);
        if d.abs() < 1e-30 {
            continue;
        }
        let l1 = ((s - a[u]) * (c[v] - a[v]) - (c[u] - a[u]) * (t - a[v])) / d;
        let l2 = ((b[u] - a[u]) * (t - a[v]) - (s - a[u]) * (b[v] - a[v])) / d;
        if l1 < 0.0 || l2 < 0.0 || l1 + l2 > 1.0 {
            continue;
        }
        out.push(a[axis] + l1 * (b[axis] - a[axis]) + l2 * (c[axis] - a[axis]));
    }
    out.sort_by(f64::total_cmp);
    out
}

struct Grid {
    origin: V3,
    h: f64,
    n: [usize; 3],
}

impl Grid {
    fn index(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.n[1] + j) * self.n[0] + i
    }
    fn point(&self, at: [usize; 3]) -> V3 {
        [0, 1, 2].map(|a| self.origin[a] + self.h * count(at[a]))
    }
    fn len(&self) -> usize {
        self.n[0] * self.n[1] * self.n[2]
    }
}

/// The faces' connected pieces (sharing a vertex), each as triangles with
/// its open loops capped by a fan.
fn solids(faces: &[Vec<u64>], at: &impl Fn(&u64) -> V3) -> Vec<Vec<Tri>> {
    fn find(root: &mut BTreeMap<u64, u64>, v: u64) -> u64 {
        let mut r = v;
        while let Some(&up) = root.get(&r) {
            if up == r {
                break;
            }
            r = up;
        }
        root.insert(v, r);
        r
    }
    let mut root: BTreeMap<u64, u64> = BTreeMap::new();
    for f in faces {
        for v in f {
            root.entry(*v).or_insert(*v);
        }
        let first = find(&mut root, f[0]);
        for v in &f[1..] {
            let other = find(&mut root, *v);
            if other != first {
                root.insert(other, first);
            }
        }
    }
    let mut groups: BTreeMap<u64, Vec<Vec<u64>>> = BTreeMap::new();
    for f in faces {
        let r = find(&mut root, f[0]);
        groups.entry(r).or_default().push(f.clone());
    }
    groups
        .into_values()
        .map(|group| {
            let mut tris: Vec<Tri> = Vec::new();
            for f in &group {
                for k in 1..f.len().saturating_sub(1) {
                    tris.push([at(&f[0]), at(&f[k]), at(&f[k + 1])]);
                }
            }
            for l in boundary_loops(&group) {
                let pts: Vec<V3> = l.iter().map(at).collect();
                let c = centroid(&pts);
                for i in 0..pts.len() {
                    tris.push([pts[(i + 1) % pts.len()], pts[i], c]);
                }
            }
            tris
        })
        .collect()
}

/// Inside or outside at every grid point, by ray parity along `axis`.
fn parity(grid: &Grid, tris: &[Tri], axis: usize) -> Vec<bool> {
    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut columns: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (n, t) in tris.iter().enumerate() {
        let lo = |k: usize| t[0][k].min(t[1][k]).min(t[2][k]);
        let hi = |k: usize| t[0][k].max(t[1][k]).max(t[2][k]);
        let range = |k: usize| {
            let a = ((lo(k) - grid.origin[k]) / grid.h).floor().max(0.0);
            let b = ((hi(k) - grid.origin[k]) / grid.h).ceil();
            (cell(a, grid.n[k]).unwrap_or(0), cell(b, grid.n[k]).unwrap_or(grid.n[k].saturating_sub(1)))
        };
        let (ru, rv) = (range(u), range(v));
        for a in ru.0..=ru.1 {
            for b in rv.0..=rv.1 {
                columns.entry((a, b)).or_default().push(n);
            }
        }
    }
    let mut inside = vec![false; grid.len()];
    // A tiny irrational offset keeps rays off shared edges and vertices.
    let nudge = grid.h * 1.234_567e-6;
    for ((a, b), list) in &columns {
        let s = grid.origin[u] + grid.h * count(*a) + nudge;
        let t = grid.origin[v] + grid.h * count(*b) + nudge * 0.618;
        let hits = crossings(tris, list, axis, s, t);
        if hits.len() < 2 {
            continue;
        }
        let mut seen = 0;
        for c in 0..grid.n[axis] {
            let x = grid.origin[axis] + grid.h * count(c);
            while seen < hits.len() && hits[seen] < x {
                seen += 1;
            }
            if seen % 2 == 1 {
                let mut at = [0; 3];
                at[axis] = c;
                at[u] = *a;
                at[v] = *b;
                inside[grid.index(at[0], at[1], at[2])] = true;
            }
        }
    }
    inside
}

impl Mesh {
    /// Replace the chosen faces with a uniform voxel remesh of them.
    ///
    /// # Errors
    /// An edge that is not positive, an open boundary without `cap`, a grid
    /// too large, or nothing to remesh.
    #[expect(clippy::too_many_lines, reason = "one pass: cap, sample, surface nets, project, relax, write back")]
    pub fn voxel_remesh(&mut self, ask: &VoxelAsk) -> Result<VoxelDone, String> {
        let h = ask.edge;
        if !(h.is_finite() && h > 0.0) {
            return Err("edge is above zero".into());
        }
        let chosen: Vec<u64> = if ask.faces.is_empty() { self.model.faces.keys().copied().collect() } else { ask.faces.iter().copied().collect() };
        let faces: Vec<Vec<u64>> = chosen.iter().filter_map(|f| self.model.faces.get(f).cloned()).collect();
        if faces.is_empty() {
            return Err("no faces to remesh".into());
        }
        let at = |v: &u64| self.model.vertices.get(v).copied().unwrap_or([0.0; 3]);
        let mut source: Vec<Tri> = Vec::new();
        for f in &faces {
            for k in 1..f.len().saturating_sub(1) {
                source.push([at(&f[0]), at(&f[k]), at(&f[k + 1])]);
            }
        }
        let loops = boundary_loops(&faces);
        if !loops.is_empty() && !ask.cap {
            return Err(format!("the faces have {} open boundary loops: cap them (cap true) or choose closed faces", loops.len()));
        }
        let mut closed = source.clone();
        for l in &loops {
            let pts: Vec<V3> = l.iter().map(at).collect();
            let c = centroid(&pts);
            for i in 0..pts.len() {
                closed.push([pts[(i + 1) % pts.len()], pts[i], c]);
            }
        }
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for t in &closed {
            for p in t {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let origin = [0, 1, 2].map(|k| lo[k] - 2.0 * h);
        let mut n = [0_usize; 3];
        for k in 0..3 {
            let span = ((hi[k] - lo[k]) / h).ceil() + 5.0;
            n[k] = cell(span, MOST_POINTS).ok_or("the grid is too large: raise edge")? + 1;
        }
        let grid = Grid { origin, h, n };
        if grid.len() > MOST_POINTS {
            return Err(format!("the grid would sample {} points (most {MOST_POINTS}): raise edge", grid.len()));
        }
        let pieces: Vec<Vec<Tri>> = if ask.union { solids(&faces, &at) } else { vec![closed] };
        let mut inside = vec![false; grid.len()];
        for piece in &pieces {
            let votes: Vec<Vec<bool>> = (0..3).map(|axis| parity(&grid, piece, axis)).collect();
            for (i, slot) in inside.iter_mut().enumerate() {
                *slot |= usize::from(votes[0][i]) + usize::from(votes[1][i]) + usize::from(votes[2][i]) >= 2;
            }
        }
        let ins = |i: usize, j: usize, k: usize| inside[grid.index(i, j, k)];
        // One vertex per cell with mixed corners, at the mean of its sign
        // changes' edge midpoints.
        let mut cell_vertex: HashMap<[usize; 3], usize> = HashMap::new();
        let mut points: Vec<V3> = Vec::new();
        for k in 0..n[2] - 1 {
            for j in 0..n[1] - 1 {
                for i in 0..n[0] - 1 {
                    let corners: Vec<([usize; 3], bool)> = (0..8_usize)
                        .map(|c| {
                            let p = [i + (c & 1), j + ((c >> 1) & 1), k + ((c >> 2) & 1)];
                            (p, ins(p[0], p[1], p[2]))
                        })
                        .collect();
                    let any_in = corners.iter().any(|c| c.1);
                    let any_out = corners.iter().any(|c| !c.1);
                    if !(any_in && any_out) {
                        continue;
                    }
                    let mut mids = Vec::new();
                    for a in 0..8_usize {
                        for b in [a | 1, a | 2, a | 4] {
                            if b != a && corners[a].1 != corners[b].1 {
                                mids.push(scale(add(grid.point(corners[a].0), grid.point(corners[b].0)), 0.5));
                            }
                        }
                    }
                    cell_vertex.insert([i, j, k], points.len());
                    points.push(centroid(&mids));
                }
            }
        }
        let mut quads: Vec<[usize; 4]> = Vec::new();
        for k in 1..n[2] - 1 {
            for j in 1..n[1] - 1 {
                for i in 1..n[0] - 1 {
                    let p = [i, j, k];
                    for axis in 0..3 {
                        let mut q = p;
                        q[axis] += 1;
                        if q[axis] >= n[axis] {
                            continue;
                        }
                        let (a, b) = (ins(p[0], p[1], p[2]), ins(q[0], q[1], q[2]));
                        if a == b {
                            continue;
                        }
                        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                        let around = [(0, 0), (1, 0), (1, 1), (0, 1)].map(|(du, dv): (usize, usize)| {
                            let mut c = p;
                            c[u] -= du;
                            c[v] -= dv;
                            cell_vertex.get(&c).copied()
                        });
                        let [Some(w), Some(x), Some(y), Some(z)] = around else { continue };
                        // Counter-clockwise about +axis; reversed when the
                        // inside is the far end.
                        quads.push(if a { [w, x, y, z] } else { [z, y, x, w] });
                    }
                }
            }
        }
        let index = TriGrid::new(source, h * 2.0);
        for p in &mut points {
            if let Some(q) = index.nearest(*p) {
                *p = q;
            }
        }
        let mut neighbours: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); points.len()];
        let mut edge_count: HashMap<(usize, usize), usize> = HashMap::new();
        for q in &quads {
            for e in 0..4 {
                let (a, b) = (q[e], q[(e + 1) % 4]);
                neighbours[a].insert(b);
                neighbours[b].insert(a);
                *edge_count.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        for _ in 0..ask.relax {
            let before = points.clone();
            for (v, near) in neighbours.iter().enumerate() {
                if near.is_empty() {
                    continue;
                }
                let mean = centroid(&near.iter().map(|o| before[*o]).collect::<Vec<_>>());
                let moved = add(before[v], scale(sub(mean, before[v]), 0.5));
                points[v] = index.nearest(moved).unwrap_or(moved);
            }
        }
        // How far the old surface is from the new: each old vertex to the
        // nearest point on the new faces (the new points sit on the old
        // surface by construction, so the other way round is always 0).
        // A vertex more than four cells from any new face counts as four.
        let fresh_tris: Vec<Tri> = quads.iter().flat_map(|q| [[points[q[0]], points[q[1]], points[q[2]]], [points[q[0]], points[q[2]], points[q[3]]]]).collect();
        let fresh_index = TriGrid::new(fresh_tris, h);
        let old_points: BTreeSet<u64> = faces.iter().flatten().copied().collect();
        let gaps: Vec<f64> = old_points.iter().map(|v| {
            let p = at(v);
            fresh_index.nearest(p).map_or(4.0 * h, |q| length(sub(q, p)))
        }).collect();
        // Landmark marks on replaced vertices move to the nearest new one.
        let moved_marks: Vec<(String, String, V3)> = self
            .regions
            .iter()
            .flat_map(|(r, region)| region.marks.iter().filter(|(_, v)| old_points.contains(*v)).map(move |(n, v)| (r.clone(), n.clone(), *v)))
            .filter_map(|(r, n, v)| self.model.vertices.get(&v).map(|p| (r, n, *p)))
            .collect();
        let edges: Vec<f64> = edge_count.keys().map(|(a, b)| length(sub(points[*a], points[*b]))).collect();
        let mut fresh = Mesh::new();
        let used: BTreeSet<usize> = quads.iter().flatten().copied().collect();
        let mut ids: HashMap<usize, u64> = HashMap::new();
        for v in &used {
            ids.insert(*v, fresh.add_vertex(points[*v]));
        }
        for q in &quads {
            let corners: Vec<u64> = q.iter().filter_map(|v| ids.get(v).copied()).collect();
            // A quad folded onto itself (a cell-wide sliver) is skipped.
            fresh.add_face(corners).ok();
        }
        let removed = self.delete_faces(&chosen)?;
        let _ = removed;
        let change = self.append(&fresh);
        for (r, n, p) in moved_marks {
            let nearest = change.added_vertices.iter().copied().min_by(|a, b| {
                let d = |v: &u64| self.model.vertices.get(v).map_or(f64::INFINITY, |q| length(sub(*q, p)));
                d(a).total_cmp(&d(b))
            });
            if let (Some(region), Some(v)) = (self.regions.get_mut(&r), nearest) {
                region.marks.insert(n, v);
            }
        }
        if let Some(name) = &ask.part {
            if self.parts.contains_key(name) {
                self.part_add_vertices(name, &change.added_vertices)?;
            } else {
                self.add_part(name, None, &change.added_vertices, &[])?;
            }
        }
        let mean = |xs: &[f64]| if xs.is_empty() { 0.0 } else { xs.iter().sum::<f64>() / count(xs.len()) };
        Ok(VoxelDone {
            vertices: change.added_vertices.len(),
            faces: change.added_faces.len(),
            capped_loops: loops.len(),
            grid: n,
            non_manifold_edges: edge_count.values().filter(|c| **c > 2).count(),
            mean_gap: mean(&gaps),
            max_gap: gaps.iter().copied().fold(0.0, f64::max),
            mean_edge: mean(&edges),
        })
    }
}
