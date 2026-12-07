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

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasherDefault, Hasher};

use crate::bvh::{Tri, TriBvh};
use crate::deform_ops::{along_surface, closest_on_triangle, taubin_mu, toward_mean, Brush};
use crate::vec3::{add, centroid, cross, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

/// A multiply-rotate hasher for whole-number keys (vertex and face ids,
/// cell coordinates). Only lookup speed matters here: no key comes from
/// outside, and every walk that must be ordered sorts first.
#[derive(Default)]
pub(crate) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(5) ^ n).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}

type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<IdHasher>>;

pub(crate) struct SculptIndex {
    cell: f64,
    grid: HashMap<[u64; 3], Vec<u64>>,
    vertex_faces: HashMap<u64, Vec<u64>>,
    /// Each vertex's edge neighbours, ascending.
    neighbours: HashMap<u64, Vec<u64>>,
    /// A box holding every vertex (grown as vertices move).
    lo: V3,
    hi: V3,
    /// Each face filed under every cell its bounding box touches, so a
    /// point on a face always finds it in the point's own cell.
    face_grid: HashMap<[u64; 3], Vec<u64>>,
    /// The cell range each face is filed under.
    face_cells: HashMap<u64, ([f64; 3], [f64; 3])>,
    /// Faces spanning more than [`MOST_CELLS`] cells: kept out of the grid
    /// and offered to every query instead.
    big: BTreeSet<u64>,
    /// Lazily built, refittable triangle BVH used when a nearest-surface
    /// query would expand past [`MAX_NEAREST_CELLS`] grid cells.
    tri_bvh: Option<TriBvh>,
    /// Range `(start, count)` of each face's fan triangles in `tri_bvh`.
    face_tris: HashMap<u64, (usize, usize)>,
}

/// The index kept from one stroke to the next. A stroke builds the index
/// once (about 0.2 s at 192k vertices); the next stroke reuses it when the
/// mesh is bit-for-bit what the last stroke left (same vertices, positions,
/// faces) and the cell matches, and builds afresh otherwise. Shared between
/// clones (undo copies), equal always, so it never shows in comparisons.
#[derive(Clone, Default)]
pub(crate) struct IndexCache(std::sync::Arc<std::sync::Mutex<Option<(u64, SculptIndex)>>>);

impl std::fmt::Debug for IndexCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("IndexCache")
    }
}

impl PartialEq for IndexCache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A fingerprint of the mesh's geometry and topology and the cell.
fn stamp(mesh: &Mesh, cell: f64) -> u64 {
    let mut h = IdHasher::default();
    h.write_u64(cell.to_bits());
    for (id, p) in &mesh.model.vertices {
        h.write_u64(*id);
        for c in p {
            h.write_u64(c.to_bits());
        }
    }
    for (id, corners) in &mesh.model.faces {
        h.write_u64(!*id);
        for c in corners {
            h.write_u64(*c);
        }
    }
    h.finish()
}

impl IndexCache {
    /// The kept index if it was left on exactly this mesh with this cell.
    pub(crate) fn take(&self, mesh: &Mesh, cell: f64) -> Option<SculptIndex> {
        let mut kept = self.0.lock().ok()?;
        let (at, _) = kept.as_ref()?;
        if *at != stamp(mesh, cell.max(1e-6)) {
            *kept = None;
            return None;
        }
        kept.take().map(|(_, ix)| ix)
    }

    /// Keep `index`, as it stands on `mesh` after a stroke.
    pub(crate) fn keep(&self, mesh: &Mesh, index: Option<SculptIndex>) {
        if let (Ok(mut kept), Some(ix)) = (self.0.lock(), index) {
            *kept = Some((stamp(mesh, ix.cell), ix));
        }
    }
}

/// The largest Taubin shrink step a dab takes. Above it the pair of steps
/// grows the shortest waves instead of damping them ((1 - 2λ)(1 - 2μ) > 1
/// in size at λ = 1), and dense dabs build lumps along the stroke; at 0.5
/// the shortest wave is removed outright.
const TAUBIN_MOST: f64 = 0.5;

/// The most cells one face is filed under before it counts as big.
const MOST_CELLS: f64 = 64.0;

/// Maximum grid cells a nearest-surface query scans before switching to the BVH.
const MAX_NEAREST_CELLS: f64 = 1000.0;

fn count(range: ([f64; 3], [f64; 3])) -> f64 {
    (0..3).map(|k| range.1[k] - range.0[k] + 1.0).product()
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

/// The range of cells a face's bounding box touches, padded a hair so a
/// point on a cell wall lands on both sides.
fn face_box(mesh: &Mesh, corners: &[u64], cell: f64) -> ([f64; 3], [f64; 3]) {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in corners.iter().filter_map(|c| mesh.model.vertices.get(c)) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let pad = cell * 1e-6;
    (
        floors(sub(lo, [pad; 3]), cell),
        floors(add(hi, [pad; 3]), cell),
    )
}

/// Every cell key from `lo` to `hi`.
fn cells(lo: [f64; 3], hi: [f64; 3]) -> impl Iterator<Item = [u64; 3]> {
    steps(lo[0], hi[0]).flat_map(move |x| {
        steps(lo[1], hi[1]).flat_map(move |y| steps(lo[2], hi[2]).map(move |z| key([x, y, z])))
    })
}

impl SculptIndex {
    pub(crate) fn new(mesh: &Mesh, cell: f64) -> Self {
        let cell = cell.max(1e-6);
        let mut grid: HashMap<[u64; 3], Vec<u64>> = HashMap::default();
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (id, p) in &mesh.model.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            grid.entry(cell_of(*p, cell)).or_default().push(*id);
        }
        let mut vertex_faces: HashMap<u64, Vec<u64>> = HashMap::with_capacity_and_hasher(mesh.model.vertices.len(), BuildHasherDefault::default());
        let mut neighbours: HashMap<u64, Vec<u64>> = HashMap::with_capacity_and_hasher(mesh.model.vertices.len(), BuildHasherDefault::default());
        let mut face_grid: HashMap<[u64; 3], Vec<u64>> = HashMap::default();
        let mut face_cells = HashMap::with_capacity_and_hasher(mesh.model.faces.len(), BuildHasherDefault::default());
        let mut big = BTreeSet::new();
        for (&face, corners) in &mesh.model.faces {
            let range = face_box(mesh, corners, cell);
            if count(range) > MOST_CELLS {
                big.insert(face);
            } else {
                for c in cells(range.0, range.1) {
                    face_grid.entry(c).or_default().push(face);
                }
            }
            face_cells.insert(face, range);
            for (i, &a) in corners.iter().enumerate() {
                vertex_faces.entry(a).or_default().push(face);
                let b = corners[(i + 1) % corners.len()];
                neighbours.entry(a).or_default().push(b);
                neighbours.entry(b).or_default().push(a);
            }
        }
        for list in vertex_faces.values_mut().chain(neighbours.values_mut()) {
            list.sort_unstable();
            list.dedup();
        }
        Self {
            cell,
            grid,
            vertex_faces,
            neighbours,
            lo,
            hi,
            face_grid,
            face_cells,
            big,
            tri_bvh: None,
            face_tris: HashMap::default(),
        }
    }

    fn ensure_bvh(&mut self, mesh: &Mesh) {
        if self.tri_bvh.is_some() {
            return;
        }
        let mut tris = Vec::with_capacity(mesh.model.faces.len() * 2);
        let mut face_tris = HashMap::with_capacity_and_hasher(
            mesh.model.faces.len(),
            BuildHasherDefault::default(),
        );
        let mut seq = 0_u64;
        for (&face, corners) in &mesh.model.faces {
            let pts: Vec<V3> = corners
                .iter()
                .filter_map(|v| mesh.model.vertices.get(v).copied())
                .collect();
            if pts.len() < 3 {
                continue;
            }
            let start = tris.len();
            let face_n = unit(newell(&pts)).unwrap_or([0.0; 3]);
            for k in 1..pts.len().saturating_sub(1) {
                let verts = [pts[0], pts[k], pts[k + 1]];
                let tri_n = unit(cross(sub(verts[1], verts[0]), sub(verts[2], verts[0]))).unwrap_or(face_n);
                tris.push(Tri { verts, normal: tri_n, id: seq });
                seq += 1;
            }
            face_tris.insert(face, (start, tris.len() - start));
        }
        self.face_tris = face_tris;
        self.tri_bvh = Some(TriBvh::build(tris));
    }

    fn nearest_via_bvh(&mut self, mesh: &Mesh, point: V3) -> V3 {
        self.ensure_bvh(mesh);
        self.tri_bvh
            .as_ref()
            .and_then(|bvh| bvh.closest_point(point, f64::INFINITY))
            .map_or(point, |hit| hit.point)
    }

    /// Vertex ids within `r` of `p` at their current positions, ascending.
    pub(crate) fn within(&self, mesh: &Mesh, p: V3, r: f64) -> Vec<u64> {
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

    /// Faces filed in any cell within `r` of `p` (a cube), ascending.
    fn faces_around(&self, p: V3, r: f64) -> BTreeSet<u64> {
        let (lo, hi) = (
            floors(sub(p, [r; 3]), self.cell),
            floors(add(p, [r; 3]), self.cell),
        );
        let mut out: BTreeSet<u64> = cells(lo, hi)
            .filter_map(|c| self.face_grid.get(&c))
            .flatten()
            .copied()
            .collect();
        out.extend(self.big.iter().copied());
        out
    }

    /// Faces a ray from `origin` along unit `dir` could meet. A hit lies on
    /// the line inside the mesh's bounds, and its face is filed in the hit's
    /// cell. The line is sampled every half cell, so each point of it is
    /// within a quarter cell of a sample, inside the sample's cell or a
    /// neighbour; each sample gathers its cell and the 26 around it.
    fn faces_near_ray(&self, origin: V3, dir: V3) -> BTreeSet<u64> {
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
        let mut seen = std::collections::HashSet::new();
        let mut found = self.big.clone();
        let mut t = enter;
        loop {
            let at = floors(add(origin, scale(dir, t.min(leave))), self.cell);
            for c in cells(sub(at, [1.0; 3]), add(at, [1.0; 3])) {
                if seen.insert(c) {
                    if let Some(faces) = self.face_grid.get(&c) {
                        found.extend(faces.iter().copied());
                    }
                }
            }
            if t >= leave {
                break;
            }
            t += step;
        }
        found
    }

    /// Refile faces whose corners moved.
    fn refile(&mut self, mesh: &Mesh, faces: &BTreeSet<u64>) {
        for &face in faces {
            let Some(corners) = mesh.model.faces.get(&face) else {
                continue;
            };
            let now = face_box(mesh, corners, self.cell);
            let Some(was) = self.face_cells.insert(face, now) else {
                continue;
            };
            if was == now {
                continue;
            }
            if !self.big.remove(&face) {
                for c in cells(was.0, was.1) {
                    if let Some(ids) = self.face_grid.get_mut(&c) {
                        ids.retain(|f| *f != face);
                    }
                }
            }
            if count(now) > MOST_CELLS {
                self.big.insert(face);
            } else {
                for c in cells(now.0, now.1) {
                    self.face_grid.entry(c).or_default().push(face);
                }
            }
        }
        if let Some(bvh) = self.tri_bvh.as_mut() {
            let mut dirty = Vec::new();
            for &face in faces {
                let Some(&(start, tri_count)) = self.face_tris.get(&face) else { continue };
                let Some(corners) = mesh.model.faces.get(&face) else { continue };
                let pts: Vec<V3> = corners
                    .iter()
                    .filter_map(|v| mesh.model.vertices.get(v).copied())
                    .collect();
                let face_n = unit(newell(&pts)).unwrap_or([0.0; 3]);
                for offset in 0..tri_count {
                    let k = offset + 1;
                    if k + 1 >= pts.len() {
                        break;
                    }
                    let verts = [pts[0], pts[k], pts[k + 1]];
                    let tri_n = unit(cross(sub(verts[1], verts[0]), sub(verts[2], verts[0]))).unwrap_or(face_n);
                    if let Some(leaf) = bvh.update_triangle(start + offset, verts, tri_n) {
                        dirty.push(leaf);
                    }
                }
            }
            dirty.sort_unstable();
            dirty.dedup();
            bvh.refit_leaves(&dirty);
        }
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

/// A clay, clay strips or mask dab through the index. `None` for other
/// brushes.
fn check_mask_value(kind: Brush, value: Option<f64>) -> Result<(), String> {
    let Some(v) = value else {
        return Ok(());
    };
    if kind != Brush::Mask {
        return Err("value is a mask target; it applies only to kind mask".into());
    }
    if !(0.0..=1.0).contains(&v) {
        return Err("value is 0 to 1".into());
    }
    Ok(())
}

fn clay_or_mask_indexed(
    mesh: &mut Mesh,
    ix: &mut SculptIndex,
    dab: (Brush, V3, f64, f64, V3),
    tip: &crate::tip::Tip,
    value: Option<f64>,
) -> Option<usize> {
    let (kind, centre, radius, strength, delta) = dab;
    let selected = mesh.selection.vertices.clone();
    if kind == Brush::Mask {
        let ids: Vec<u64> = ix
            .within(mesh, centre, radius)
            .into_iter()
            .filter(|v| selected.is_empty() || selected.contains(v))
            .collect();
        return Some(crate::sculpt_brushes::mask_dab(mesh, &ids, centre, radius, strength, tip, value));
    }
    if matches!(kind, Brush::Clay | Brush::ClayStrips) {
        let strips = kind == Brush::ClayStrips;
        let ids: BTreeSet<u64> = ix
            .within(mesh, centre, radius * crate::sculpt_brushes::reach(strips))
            .into_iter()
            .filter(|v| selected.is_empty() || selected.contains(v))
            .collect();
        let normals = indexed_normals(mesh, ix, &ids);
        let ids = near_side(mesh, &normals, centre);
        let cands: Vec<crate::sculpt_brushes::Candidate> = ids
            .iter()
            .map(|v| crate::sculpt_brushes::Candidate {
                id: *v,
                at: mesh.model.vertices[v],
                normal: normals.get(v).copied().unwrap_or([0.0; 3]),
                free: mesh.freedom(*v),
            })
            .collect();
        let steps = crate::sculpt_brushes::clay_steps(&cands, centre, radius, strength, delta, strips, tip);
        for (v, step) in &steps {
            let p = mesh.model.vertices[v];
            let to = add(p, *step);
            ix.moved(*v, p, to);
            mesh.model.vertices.insert(*v, to);
        }
        let touched = ix.faces_of(steps.iter().map(|(v, _)| v));
        ix.refile(mesh, &touched);
        return Some(steps.len());
    }
    None
}

/// How far a vertex's normal may turn from the surface at the dab centre
/// and still be brushed: past a right angle (a box edge) but not the far
/// side of a thin part (an ear's back, a lid's inside), which faces away.
const SIDE: f64 = -0.25;

/// The vertices of `normals` on the dab's own side of the surface: those
/// whose normal is within [`SIDE`] of the normal of the vertex nearest the
/// centre. A brush on a thin rim otherwise pulls both faces toward one
/// plane and tears the rim into fins.
fn near_side(mesh: &Mesh, normals: &BTreeMap<u64, V3>, centre: V3) -> BTreeSet<u64> {
    let nearest = normals
        .keys()
        .filter_map(|v| mesh.model.vertices.get(v).map(|p| (*v, length(sub(*p, centre)))))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some(n0) = nearest.and_then(|(v, _)| normals.get(&v).copied()) else {
        return normals.keys().copied().collect();
    };
    normals.iter().filter(|(_, n)| dot(**n, n0) > SIDE).map(|(v, _)| *v).collect()
}

/// Vertex normals of `ids`, summed over faces in ascending order as
/// `normals_at` does.
fn indexed_normals(mesh: &Mesh, ix: &SculptIndex, ids: &BTreeSet<u64>) -> BTreeMap<u64, V3> {
    let mut sums: BTreeMap<u64, V3> = ids.iter().map(|v| (*v, [0.0; 3])).collect();
    for face in ix.faces_of(ids) {
        let corners = &mesh.model.faces[&face];
        let points: Vec<V3> = corners
            .iter()
            .filter_map(|c| mesh.model.vertices.get(c).copied())
            .collect();
        let n = newell(&points);
        for c in corners {
            if let Some(s) = sums.get_mut(c) {
                *s = add(*s, n);
            }
        }
    }
    sums.into_iter()
        .filter_map(|(v, n)| unit(n).map(|u| (v, u)))
        .collect()
}

/// Taubin's back step over the vertices under a dab, through the index.
fn taubin_back(mesh: &mut Mesh, ix: &mut SculptIndex, under: &BTreeMap<u64, f64>, strength: f64) {
    let back: Vec<(u64, V3, V3)> = under
        .iter()
        .map(|(v, w)| {
            let p = mesh.model.vertices[v];
            let near: Vec<V3> = ix
                .neighbours
                .get(v)
                .into_iter()
                .flatten()
                .filter_map(|n| mesh.model.vertices.get(n).copied())
                .collect();
            let mu = taubin_mu(strength.clamp(0.0, TAUBIN_MOST) * w);
            (*v, p, toward_mean(p, &near, mu))
        })
        .collect();
    for (v, p, step) in back {
        let to = add(p, step);
        ix.moved(v, p, to);
        mesh.model.vertices.insert(v, to);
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
        tip: &crate::tip::Tip,
        value: Option<f64>,
    ) -> Result<usize, String> {
        let (kind, centre, radius, strength, delta) = dab;
        if !(radius.is_finite() && radius > 0.0) {
            return Err("the brush radius is above zero".into());
        }
        check_mask_value(kind, value)?;
        if matches!(kind, Brush::Smooth | Brush::Relax | Brush::Taubin) && strength > 1.0 && strength.is_finite() {
            return self.smooth_passes(index, dab, tip);
        }
        self.index_for(index, radius);
        let Some(ix) = index.as_mut() else {
            return Ok(0);
        };
        if let Some(moved) = clay_or_mask_indexed(self, ix, (kind, centre, radius, strength, delta), tip, value) {
            return Ok(moved);
        }
        let selected = &self.selection.vertices;
        let under: BTreeMap<u64, f64> = ix
            .within(self, centre, radius)
            .into_iter()
            .filter(|v| selected.is_empty() || selected.contains(v))
            .filter_map(|v| {
                let d = length(sub(self.model.vertices[&v], centre));
                tip.weight(d, radius)
                    .map(|w| (v, w * self.freedom(v)))
                    .filter(|(_, w)| *w > 0.0)
            })
            .collect();
        if under.is_empty() {
            return Ok(0);
        }
        let normals = indexed_normals(self, ix, &under.keys().copied().collect());
        let side = near_side(self, &normals, centre);
        let under: BTreeMap<u64, f64> = under.into_iter().filter(|(v, _)| side.contains(v)).collect();
        if under.is_empty() {
            return Ok(0);
        }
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
                    Brush::Clay | Brush::ClayStrips | Brush::Mask => [0.0; 3],
                    Brush::Crease => add(
                        scale(flat_toward(p), 0.5 * (strength / radius).min(1.0) * w),
                        scale(mean_normal, -strength * w),
                    ),
                    Brush::Smooth | Brush::Relax | Brush::Taubin => {
                        let near: Vec<V3> = ix
                            .neighbours
                            .get(v)
                            .into_iter()
                            .flatten()
                            .filter_map(|n| self.model.vertices.get(n).copied())
                            .collect();
                        let most = if kind == Brush::Taubin { TAUBIN_MOST } else { 1.0 };
                        let step = toward_mean(p, &near, strength.clamp(0.0, most) * w);
                        if kind == Brush::Relax {
                            along_surface(step, normals.get(v).copied().unwrap_or([0.0; 3]))
                        } else {
                            step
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
        if kind == Brush::Taubin {
            taubin_back(self, ix, &under, strength);
        }
        let touched = ix.faces_of(under.keys());
        ix.refile(self, &touched);
        Ok(under.len())
    }

    /// Smoothing strength above 1 is that many full passes per dab (one
    /// neighbour-average step barely moves a form wider than a few edges).
    fn smooth_passes(&mut self, index: &mut Option<SculptIndex>, dab: (Brush, V3, f64, f64, V3), tip: &crate::tip::Tip) -> Result<usize, String> {
        let (kind, centre, radius, strength, delta) = dab;
        let passes = strength.ceil().min(64.0);
        let mut most = 0;
        let mut done = 0.0;
        while done < passes {
            most = most.max(self.brush_indexed(index, (kind, centre, radius, strength / passes, delta), tip, None)?);
            done += 1.0;
        }
        Ok(most)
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
        self.raycast_faces(origin, dir, ix.faces_near_ray(origin, dir))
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
        let Some(ix) = index.as_mut() else {
            return point;
        };
        if ix.tri_bvh.is_some() || ix.big.len() > 64 {
            return ix.nearest_via_bvh(self, point);
        }
        // Any face with a point within r of `point` has its box in the cube
        // of half-size r, so once the best found is within r it is the best.
        // Cap grid ring expansion to `MAX_NEAREST_CELLS` so small radii or
        // off-surface points never stall in unbounded cell BFS.
        let mut reach = ix.cell;
        loop {
            let range = (
                floors(sub(point, [reach; 3]), ix.cell),
                floors(add(point, [reach; 3]), ix.cell),
            );
            if count(range) > MAX_NEAREST_CELLS {
                return ix.nearest_via_bvh(self, point);
            }
            let (mut best, mut best_d) = (point, f64::INFINITY);
            for face in ix.faces_around(point, reach) {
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
            if best_d <= reach {
                return best;
            }
            reach = if best_d.is_finite() {
                best_d
            } else {
                reach * 2.0
            };
        }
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
            Brush::Relax,
            Brush::Taubin,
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
            let strength = if matches!(kind, Brush::Smooth | Brush::Relax | Brush::Taubin) {
                0.5
            } else {
                0.03
            };
            let dab = (kind, near_plain, 0.2, strength, [0.0, 0.02, 0.01]);
            let a = fast.brush_indexed(&mut index, dab, &crate::tip::Tip::default(), None);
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
            &crate::tip::Tip::default(),
            None,
        );
        let b = plain.brush(Brush::Draw, [0.0, 0.0, 1.0], 0.5, 0.05, [0.0; 3]);
        assert_eq!(a, b);
        assert_eq!(fast.model.vertices, plain.model.vertices);
    }

    /// Faces far wider than a cell (a coarse sphere, cells a twentieth of a
    /// face), moved about by grabs: rays and nearest points still match the
    /// plain scans.
    #[test]
    fn faces_wider_than_a_cell_are_still_found() {
        let mut fast = primitives::uv_sphere(1.0, 16, 12).unwrap_or_default();
        let mut plain = fast.clone();
        let mut index: Option<SculptIndex> = None;
        let mut seed = 5;
        for round in 0..80 {
            let r = [
                splitmix(&mut seed),
                splitmix(&mut seed),
                splitmix(&mut seed),
            ];
            let point = [r[0] * 1.5, r[1] * 1.5, r[2] * 1.5];
            let toward = [r[1] - 0.1, r[2], r[0] + 0.4];
            assert_eq!(
                fast.cast_toward_indexed(&mut index, point, toward, 0.02),
                plain.cast_toward(point, toward),
                "ray, round {round}"
            );
            let near = plain.nearest_surface(point);
            assert_eq!(
                fast.nearest_surface_indexed(&mut index, point, 0.02),
                near,
                "nearest, round {round}"
            );
            if round % 4 == 0 {
                let dab = (Brush::Grab, near, 0.5, 1.0, [r[2] * 0.2, 0.1, r[0] * 0.2]);
                let a = fast.brush_indexed(&mut index, dab, &crate::tip::Tip::default(), None);
                let b = plain.brush(dab.0, dab.1, dab.2, dab.3, dab.4);
                assert_eq!(a, b, "touched, round {round}");
            }
        }
        assert_eq!(fast.model.vertices, plain.model.vertices);
    }
}
