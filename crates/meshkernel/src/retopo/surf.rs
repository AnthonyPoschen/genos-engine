//! The source surface the fields are solved on: positions, normals, a
//! triangle copy for projection, and the boundary.

use std::collections::{BTreeMap, BTreeSet};

use crate::deform_ops::closest_on_triangle;
use crate::vec3::{add, cross, length, newell, scale, sub, unit, V3};
use crate::Mesh;

use super::geom::{ifloor, iround};

pub(super) struct Surface {
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    pub nbr: Vec<Vec<usize>>,
    pub tris: Vec<[usize; 3]>,
    /// Original polygons. Cleared after subdivision, which replaces them with
    /// the triangle fan.
    pub polys: Vec<Vec<usize>>,
    /// Polygon edges that have a single face, as ordered pairs (lo, hi).
    pub boundary_edges: BTreeSet<(usize, usize)>,
    pub boundary: Vec<bool>,
    /// Original vertex id for each index, so a seam ring survives subdivision
    /// (new midpoints are appended and old indices stay put).
    pub ids: Vec<u64>,
}

impl Surface {
    pub(super) fn from_mesh(mesh: &Mesh) -> Result<Self, String> {
        if mesh.model.faces.is_empty() || mesh.model.vertices.len() < 3 {
            return Err("retopo needs a mesh with faces".into());
        }
        let ids: Vec<u64> = mesh.model.vertices.keys().copied().collect();
        let mut index: BTreeMap<u64, usize> = BTreeMap::new();
        let mut pos = Vec::with_capacity(ids.len());
        for (i, id) in ids.iter().enumerate() {
            index.insert(*id, i);
            pos.push(mesh.model.vertices[id]);
        }
        let mut polys = Vec::new();
        for face in mesh.model.faces.values() {
            let poly: Vec<usize> = face.iter().filter_map(|id| index.get(id).copied()).collect();
            if poly.len() >= 3 && poly.iter().collect::<BTreeSet<_>>().len() == poly.len() {
                polys.push(poly);
            }
        }
        if polys.is_empty() {
            return Err("retopo needs a mesh with faces".into());
        }
        Ok(Self::from_polys(pos, &polys, ids))
    }

    fn from_polys(pos: Vec<V3>, polys: &[Vec<usize>], ids: Vec<u64>) -> Self {
        let kept_polys = polys.to_vec();
        let n = pos.len();
        let mut edge_count: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut nbr_set: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
        let mut tris = Vec::new();
        let mut nrm = vec![[0.0; 3]; n];
        for poly in polys {
            let pts: Vec<V3> = poly.iter().map(|&i| pos[i]).collect();
            let face_n = newell(&pts);
            for &i in poly {
                nrm[i] = add(nrm[i], face_n);
            }
            for i in 0..poly.len() {
                let a = poly[i];
                let b = poly[(i + 1) % poly.len()];
                *edge_count.entry((a.min(b), a.max(b))).or_default() += 1;
                nbr_set[a].insert(b);
                nbr_set[b].insert(a);
            }
            for k in 1..poly.len().saturating_sub(1) {
                let tri = [poly[0], poly[k], poly[k + 1]];
                if length(cross(sub(pos[tri[1]], pos[tri[0]]), sub(pos[tri[2]], pos[tri[0]]))) > 1e-14 {
                    tris.push(tri);
                }
            }
        }
        for n in &mut nrm {
            *n = unit(*n).unwrap_or([0.0, 1.0, 0.0]);
        }
        let boundary_edges: BTreeSet<(usize, usize)> = edge_count.into_iter().filter(|(_, c)| *c == 1).map(|(e, _)| e).collect();
        let mut boundary = vec![false; n];
        for &(a, b) in &boundary_edges {
            boundary[a] = true;
            boundary[b] = true;
        }
        let nbr = nbr_set.into_iter().map(|s| s.into_iter().collect()).collect();
        Self { pos, nrm, nbr, tris, polys: kept_polys, boundary_edges, boundary, ids }
    }

    pub(super) fn mean_edge(&self) -> f64 {
        let mut sum = 0.0;
        let mut n = 0.0;
        for (i, nbrs) in self.nbr.iter().enumerate() {
            for &j in nbrs {
                if j > i {
                    sum += length(sub(self.pos[j], self.pos[i]));
                    n += 1.0;
                }
            }
        }
        if n == 0.0 { 1.0 } else { sum / n }
    }

    pub(super) fn area(&self) -> f64 {
        self.tris.iter().map(|t| {
            0.5 * length(cross(sub(self.pos[t[1]], self.pos[t[0]]), sub(self.pos[t[2]], self.pos[t[0]])))
        }).sum()
    }

    /// Midpoint subdivision. Existing vertex indices stay valid. The map
    /// sends each split edge to its new midpoint.
    pub(super) fn subdivide_once(&mut self) -> BTreeMap<(usize, usize), usize> {
        let mut mid: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut edge_of = |a: usize, b: usize, pos: &mut Vec<V3>, boundary: &mut Vec<bool>, boundary_edges: &BTreeSet<(usize, usize)>| {
            let key = (a.min(b), a.max(b));
            if let Some(&id) = mid.get(&key) {
                return id;
            }
            let id = pos.len();
            pos.push(scale(add(pos[a], pos[b]), 0.5));
            boundary.push(boundary_edges.contains(&key));
            mid.insert(key, id);
            id
        };
        let old_tris = std::mem::take(&mut self.tris);
        let mut pos = std::mem::take(&mut self.pos);
        let mut boundary = std::mem::take(&mut self.boundary);
        let boundary_edges = self.boundary_edges.clone();
        let mut new_tris = Vec::with_capacity(old_tris.len() * 4);
        for t in old_tris {
            let m01 = edge_of(t[0], t[1], &mut pos, &mut boundary, &boundary_edges);
            let m12 = edge_of(t[1], t[2], &mut pos, &mut boundary, &boundary_edges);
            let m20 = edge_of(t[2], t[0], &mut pos, &mut boundary, &boundary_edges);
            new_tris.push([t[0], m01, m20]);
            new_tris.push([t[1], m12, m01]);
            new_tris.push([t[2], m20, m12]);
            new_tris.push([m01, m12, m20]);
        }
        self.ids.resize(pos.len(), 0);
        self.polys.clear();
        self.pos = pos;
        self.boundary = boundary;
        self.tris = new_tris;
        self.rebuild_links();
        mid
    }

    fn rebuild_links(&mut self) {
        let n = self.pos.len();
        let mut edge_count: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut nbr_set: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
        let mut nrm = vec![[0.0; 3]; n];
        for t in &self.tris {
            let face_n = cross(sub(self.pos[t[1]], self.pos[t[0]]), sub(self.pos[t[2]], self.pos[t[0]]));
            for &i in t {
                nrm[i] = add(nrm[i], face_n);
            }
            for k in 0..3 {
                let a = t[k];
                let b = t[(k + 1) % 3];
                *edge_count.entry((a.min(b), a.max(b))).or_default() += 1;
                nbr_set[a].insert(b);
                nbr_set[b].insert(a);
            }
        }
        for (i, nrm_i) in nrm.iter_mut().enumerate() {
            *nrm_i = unit(*nrm_i).unwrap_or(self.nrm.get(i).copied().unwrap_or([0.0, 1.0, 0.0]));
        }
        self.nrm = nrm;
        self.boundary_edges = edge_count.into_iter().filter(|(_, c)| *c == 1).map(|(e, _)| e).collect();
        self.boundary = vec![false; n];
        for &(a, b) in &self.boundary_edges {
            if a < n && b < n {
                self.boundary[a] = true;
                self.boundary[b] = true;
            }
        }
        self.nbr = nbr_set.into_iter().map(|s| s.into_iter().collect()).collect();
    }

}

/// `ids[i]` keeps the source id; midpoints are 0. Look up by scanning is
/// fine because seam rings are short. A zero id is never a source vertex.
pub(super) fn index_of_id(surf: &Surface, id: u64) -> Option<usize> {
    surf.ids.iter().position(|&v| v == id)
}

pub(super) struct Projector {
    origin: V3,
    cell: f64,
    bins: BTreeMap<(i32, i32, i32), Vec<usize>>,
    big: Vec<usize>,
}

impl Projector {
    pub(super) fn new(surf: &Surface) -> Self {
        let cell = surf.mean_edge().max(1e-6) * 2.0;
        let origin = surf.pos.iter().copied().fold([f64::MAX; 3], |a, p| [a[0].min(p[0]), a[1].min(p[1]), a[2].min(p[2])]);
        let mut bins: BTreeMap<(i32, i32, i32), Vec<usize>> = BTreeMap::new();
        let mut big = Vec::new();
        for (ti, t) in surf.tris.iter().enumerate() {
            let pts = [surf.pos[t[0]], surf.pos[t[1]], surf.pos[t[2]]];
            let lo = [0, 1, 2].map(|k| ifloor((pts.iter().map(|p| p[k]).fold(f64::MAX, f64::min) - origin[k]) / cell));
            let hi = [0, 1, 2].map(|k| ifloor((pts.iter().map(|p| p[k]).fold(f64::MIN, f64::max) - origin[k]) / cell));
            let span = (0..3).map(|k| hi[k].saturating_sub(lo[k])).fold(0, i32::max);
            if span > 8 {
                big.push(ti);
                continue;
            }
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        bins.entry((x, y, z)).or_default().push(ti);
                    }
                }
            }
        }
        Self { origin, cell, bins, big }
    }

    fn key(&self, p: V3) -> (i32, i32, i32) {
        (
            ifloor((p[0] - self.origin[0]) / self.cell),
            ifloor((p[1] - self.origin[1]) / self.cell),
            ifloor((p[2] - self.origin[2]) / self.cell),
        )
    }

    /// Closest point and the face normal (unnormalized area vector's direction).
    pub(super) fn project(&self, surf: &Surface, p: V3) -> (V3, V3) {
        let (cx, cy, cz) = self.key(p);
        let mut best = p;
        let mut best_n = [0.0, 1.0, 0.0];
        let mut best_d = f64::INFINITY;
        for rad in 0..4 {
            let r = iround(f64::from(rad));
            for x in (cx - r)..=(cx + r) {
                for y in (cy - r)..=(cy + r) {
                    for z in (cz - r)..=(cz + r) {
                        if rad > 0 && (x - cx).abs() < r && (y - cy).abs() < r && (z - cz).abs() < r {
                            continue;
                        }
                        if let Some(list) = self.bins.get(&(x, y, z)) {
                            for &ti in list {
                                note_hit(surf, p, ti, &mut best, &mut best_n, &mut best_d);
                            }
                        }
                    }
                }
            }
            if best_d < self.cell * f64::from(rad + 1) {
                break;
            }
        }
        for &ti in &self.big {
            note_hit(surf, p, ti, &mut best, &mut best_n, &mut best_d);
        }
        if best_d.is_infinite() {
            // Nothing indexed; scan. Keeps a sparse or degenerate source honest.
            for ti in 0..surf.tris.len() {
                note_hit(surf, p, ti, &mut best, &mut best_n, &mut best_d);
            }
        }
        (best, best_n)
    }

    pub(super) fn nearest_vertex(&self, surf: &Surface, p: V3, skip: &BTreeSet<usize>) -> Option<usize> {
        let (cx, cy, cz) = self.key(p);
        let mut best: Option<usize> = None;
        let mut best_d = f64::MAX;
        for rad in 0..6 {
            let r = iround(f64::from(rad));
            for x in (cx - r)..=(cx + r) {
                for y in (cy - r)..=(cy + r) {
                    for z in (cz - r)..=(cz + r) {
                        let Some(list) = self.bins.get(&(x, y, z)) else { continue };
                        for &ti in list {
                            for &v in &surf.tris[ti] {
                                if skip.contains(&v) {
                                    continue;
                                }
                                let d = length(sub(surf.pos[v], p));
                                if d < best_d {
                                    best_d = d;
                                    best = Some(v);
                                }
                            }
                        }
                    }
                }
            }
            if best.is_some() && best_d < self.cell * f64::from(rad + 1) {
                break;
            }
        }
        best.or_else(|| {
            surf.pos.iter().enumerate().filter(|(i, _)| !skip.contains(i)).min_by(|(_, a), (_, b)| {
                length(sub(**a, p)).total_cmp(&length(sub(**b, p)))
            }).map(|(i, _)| i)
        })
    }
}

fn note_hit(surf: &Surface, p: V3, ti: usize, best: &mut V3, best_n: &mut V3, best_d: &mut f64) {
    let Some(t) = surf.tris.get(ti) else { return };
    let tri = [surf.pos[t[0]], surf.pos[t[1]], surf.pos[t[2]]];
    let q = closest_on_triangle(p, tri);
    let d = length(sub(p, q));
    if d < *best_d {
        *best_d = d;
        *best = q;
        if let Some(n) = unit(cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]))) {
            *best_n = n;
        }
    }
}

/// Shortest vertex path that stays on `edges`, used to walk a split seam.
pub(super) fn path_on_edges(surf: &Surface, edges: &BTreeSet<(usize, usize)>, from: usize, to: usize) -> Vec<usize> {
    if from == to {
        return vec![from];
    }
    let mut nbr: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &(a, b) in edges {
        nbr.entry(a).or_default().push(b);
        nbr.entry(b).or_default().push(a);
    }
    let mut prev: BTreeMap<usize, usize> = BTreeMap::new();
    let mut q = std::collections::VecDeque::new();
    q.push_back(from);
    prev.insert(from, from);
    while let Some(v) = q.pop_front() {
        if v == to {
            break;
        }
        for &n in nbr.get(&v).into_iter().flatten() {
            if prev.contains_key(&n) {
                continue;
            }
            prev.insert(n, v);
            q.push_back(n);
        }
    }
    if !prev.contains_key(&to) {
        // Fall back to a direct pair; the caller treats a missing edge gently.
        return vec![from, to];
    }
    let mut chain = vec![to];
    let mut at = to;
    while at != from {
        let Some(&p) = prev.get(&at) else { break };
        if p == at { break; }
        at = p;
        chain.push(at);
        if chain.len() > surf.pos.len() { break; }
    }
    chain.reverse();
    chain
}
