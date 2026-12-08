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

use std::collections::BTreeSet;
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
    /// Every vertex's current position, kept as the brush moves it: a hash
    /// lookup here is several times quicker than one in the mesh's large
    /// ordered vertex map.
    pos: HashMap<u64, V3>,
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
    /// How many face filings each coarse cell ([`COARSE`] cells a side)
    /// holds: a nearest-surface query far from the mesh walks these, not
    /// the empty fine cells between.
    coarse: HashMap<[u64; 3], u32>,
    /// Faces spanning more than [`MOST_CELLS`] cells, filed under every
    /// coarse cell their box touches (at most [`MOST_CELLS`] of those).
    big_grid: HashMap<[u64; 3], Vec<u64>>,
    /// Faces spanning more than [`MOST_CELLS`] coarse cells: kept out of
    /// both grids and offered to every query instead.
    big: BTreeSet<u64>,
    /// Lazily built, refittable triangle BVH used for nearest-surface
    /// queries when more than 4096 faces are too big for the grid.
    tri_bvh: Option<TriBvh>,
    /// Range `(start, count)` of each face's fan triangles in `tri_bvh`.
    face_tris: HashMap<u64, (usize, usize)>,
    /// Every face's corners, one after another, and where each face's run
    /// starts and how long it is: read in place of the mesh's large face map.
    corners: Vec<u64>,
    spans: HashMap<u64, (usize, usize)>,
    /// Moved vertices whose faces may file under other cells now (or whose
    /// triangles the BVH must refit): [`SculptIndex::refile_moved`] takes them.
    dirty: Vec<u64>,
}

/// The index kept from one stroke to the next. A stroke builds the index
/// once (about 0.2 s at 192k vertices, 6 s at 2.5 million); the next stroke
/// reuses it when the mesh is bit-for-bit what the last stroke left (same
/// vertices, positions, faces) and its brush radius suits the index's cell
/// ([`REUSE_BELOW`], [`REUSE_ABOVE`]), and builds afresh otherwise. A new
/// or switched sculpt level builds it before the first stroke
/// (`Mesh::prime_sculpt_index`).
///
/// The check that the mesh is what the last stroke left is either of two:
///
/// - Trusted: the document store ran the stroke as a light edit. The mesh
///   holds the token of the index it left. After any other edit the store
///   calls `Editable::settle`, which clears the token when the vertices or
///   faces changed, so a matching token means the mesh is what the index
///   was left on. Undo of a light edit moves the index with the vertices; a
///   whole-copy undo puts back a copy, and a copy holds no token. This costs
///   nothing per stroke.
/// - Stamped: a direct call. A fingerprint of every vertex and face is kept
///   with the index and compared; this walks the whole mesh.
///
/// The kept index is shared between clones (undo copies). A clone holds no
/// token, and the cache is equal always, so it never shows in comparisons.
#[derive(Default)]
pub(crate) struct IndexCache {
    shared: std::sync::Arc<std::sync::Mutex<Option<Kept>>>,
    /// The token of the kept index this mesh is exactly what it left on.
    trust: Option<u64>,
}

struct Kept {
    /// The fingerprint of the mesh it was left on; `None` when it was left
    /// trusted.
    stamp: Option<u64>,
    token: u64,
    index: SculptIndex,
}

impl Clone for IndexCache {
    fn clone(&self) -> Self {
        Self { shared: self.shared.clone(), trust: None }
    }
}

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

/// A kept index serves a brush radius from an eighth of its cell to 64
/// cells. Queries filter on exact distances, so any cell gives the same
/// result; only the number of cells a query walks changes. A small cell
/// keeps the nearest-surface query to the faces right by the dab; a radius
/// of many cells walks more (mostly empty) cells.
const REUSE_BELOW: f64 = 8.0;
const REUSE_ABOVE: f64 = 64.0;

/// The cell of an index built before any stroke (a new sculpt level), in
/// short edge lengths (the tenth percentile): a cell of the densest region
/// holds a few dozen vertices, and a brush radius up to 256 such edges
/// reuses it.
const PRIMED_CELL_EDGES: f64 = 8.0;

/// A fingerprint of the mesh's geometry and topology.
fn stamp(mesh: &Mesh) -> u64 {
    let mut h = IdHasher::default();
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

fn next_token() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl IndexCache {
    /// The kept index if it was left on exactly this mesh and suits `cell`.
    pub(crate) fn take(&self, mesh: &Mesh, cell: f64) -> Option<SculptIndex> {
        let mut kept = self.shared.lock().ok()?;
        let held = kept.as_ref()?;
        let cell = cell.max(1e-6);
        let suits = cell >= held.index.cell / REUSE_BELOW && cell <= held.index.cell * REUSE_ABOVE;
        let same = self.trust == Some(held.token) || held.stamp.is_some_and(|s| s == stamp(mesh));
        if !(suits && same) {
            *kept = None;
            return None;
        }
        kept.take().map(|k| k.index)
    }

    /// Keep `index`, as it stands on `mesh` after a stroke. `trusted` (the
    /// store is recording a light edit) skips the fingerprint.
    pub(crate) fn keep(&mut self, mesh: &Mesh, index: Option<SculptIndex>, trusted: bool) {
        self.trust = None;
        let (Ok(mut kept), Some(index)) = (self.shared.lock(), index) else {
            return;
        };
        let token = next_token();
        let stamp = (!trusted).then(|| stamp(mesh));
        *kept = Some(Kept { stamp, token, index });
        if trusted {
            self.trust = Some(token);
        }
    }

    /// Forget that this mesh is what the kept index was left on: an edit
    /// the index does not follow changed it.
    pub(crate) fn distrust(&mut self) {
        self.trust = None;
    }

    pub(crate) fn trusted(&self) -> bool {
        self.trust.is_some()
    }

    /// Vertices moved `(id, from, to)` outside a stroke (an undo of one): a
    /// trusted index moves them too and stays trusted. An untrusted index is
    /// left for its fingerprint to refuse.
    pub(crate) fn follow(&self, mesh: &Mesh, moved: &[(u64, V3, V3)]) {
        let Ok(mut kept) = self.shared.lock() else { return };
        let Some(held) = kept.as_mut().filter(|k| self.trust == Some(k.token)) else {
            return;
        };
        for (id, from, to) in moved {
            held.index.moved(*id, *from, *to);
        }
        held.index.refile_moved(mesh);
    }
}

/// The largest Taubin shrink step a dab takes. Above it the pair of steps
/// grows the shortest waves instead of damping them ((1 - 2λ)(1 - 2μ) > 1
/// in size at λ = 1), and dense dabs build lumps along the stroke; at 0.5
/// the shortest wave is removed outright.
const TAUBIN_MOST: f64 = 0.5;

/// The most cells one face is filed under before it counts as big.
const MOST_CELLS: f64 = 512.0;

/// Grid cells a nearest-surface query walks ring by ring (8 cells each way)
/// before it walks the coarse cells instead. Empty cells cost one hash
/// lookup each. Before, the query went on to 2.2 million cells and then
/// built a triangle BVH of the whole level (about 1.6 GiB and 3 to 6 s at 5
/// million faces) for a dab off a thin limb.
const MAX_NEAREST_CELLS: f64 = 4913.0;

/// Fine cells a side of one coarse cell.
const COARSE: f64 = 8.0;

/// The coarse cell that holds fine cell `c`.
fn coarse_of(c: [u64; 3]) -> [u64; 3] {
    key(c.map(|b| (f64::from_bits(b) / COARSE).floor() + 0.0))
}

/// The coarse cells a range of fine cells lies in.
fn coarse_range(r: ([f64; 3], [f64; 3])) -> ([f64; 3], [f64; 3]) {
    (r.0.map(|v| (v / COARSE).floor() + 0.0), r.1.map(|v| (v / COARSE).floor() + 0.0))
}

/// Where a face spanning fine cells `r` is filed.
#[derive(PartialEq)]
enum Filing {
    /// Under each fine cell: `face_grid`.
    Fine,
    /// Under each coarse cell: `big_grid`.
    Coarse,
    /// In `big`, offered to every query.
    Every,
}

fn filing(r: ([f64; 3], [f64; 3])) -> Filing {
    if count(r) <= MOST_CELLS {
        Filing::Fine
    } else if count(coarse_range(r)) <= MOST_CELLS {
        Filing::Coarse
    } else {
        Filing::Every
    }
}

/// The distance from `point` to the box of cell `at` (in units of `size`).
fn gap_to_cell(point: V3, at: [f64; 3], size: f64) -> f64 {
    (0..3)
        .map(|k| {
            let (a, b) = (at[k] * size, (at[k] + 1.0) * size);
            (a - point[k]).max(point[k] - b).max(0.0)
        })
        .fold(0.0, |acc, g| acc + g * g)
        .sqrt()
}

/// The best point so far: distance, face, fan triangle, point.
type Nearest = Option<(f64, u64, usize, V3)>;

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
        let mut pos: HashMap<u64, V3> = HashMap::with_capacity_and_hasher(mesh.model.vertices.len(), BuildHasherDefault::default());
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for (id, p) in &mesh.model.vertices {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
            grid.entry(cell_of(*p, cell)).or_default().push(*id);
            pos.insert(*id, *p);
        }
        let mut vertex_faces: HashMap<u64, Vec<u64>> = HashMap::with_capacity_and_hasher(mesh.model.vertices.len(), BuildHasherDefault::default());
        let mut neighbours: HashMap<u64, Vec<u64>> = HashMap::with_capacity_and_hasher(mesh.model.vertices.len(), BuildHasherDefault::default());
        let mut face_grid: HashMap<[u64; 3], Vec<u64>> = HashMap::default();
        let mut face_cells = HashMap::with_capacity_and_hasher(mesh.model.faces.len(), BuildHasherDefault::default());
        let mut all_corners: Vec<u64> = Vec::with_capacity(mesh.model.faces.len() * 4);
        let mut spans = HashMap::with_capacity_and_hasher(mesh.model.faces.len(), BuildHasherDefault::default());
        let mut big = BTreeSet::new();
        let mut big_grid: HashMap<[u64; 3], Vec<u64>> = HashMap::default();
        for (&face, corners) in &mesh.model.faces {
            spans.insert(face, (all_corners.len(), corners.len()));
            all_corners.extend_from_slice(corners);
            let range = face_box(mesh, corners, cell);
            match filing(range) {
                Filing::Fine => {
                    for c in cells(range.0, range.1) {
                        face_grid.entry(c).or_default().push(face);
                    }
                }
                Filing::Coarse => {
                    let up = coarse_range(range);
                    for c in cells(up.0, up.1) {
                        big_grid.entry(c).or_default().push(face);
                    }
                }
                Filing::Every => {
                    big.insert(face);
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
        let mut coarse: HashMap<[u64; 3], u32> = HashMap::default();
        for (c, faces) in &face_grid {
            *coarse.entry(coarse_of(*c)).or_default() += u32::try_from(faces.len()).unwrap_or(u32::MAX);
        }
        Self {
            cell,
            grid,
            pos,
            vertex_faces,
            neighbours,
            lo,
            hi,
            face_grid,
            face_cells,
            coarse,
            big_grid,
            big,
            tri_bvh: None,
            face_tris: HashMap::default(),
            corners: all_corners,
            spans,
            dirty: Vec::new(),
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
    pub(crate) fn within(&self, p: V3, r: f64) -> Vec<u64> {
        self.within_points(p, r).into_iter().map(|(id, _)| id).collect()
    }

    /// [`SculptIndex::within`] with each vertex's position.
    fn within_points(&self, p: V3, r: f64) -> Vec<(u64, V3)> {
        let (lo, hi) = (
            floors(sub(p, [r; 3]), self.cell),
            floors(add(p, [r; 3]), self.cell),
        );
        let mut out = Vec::new();
        for x in steps(lo[0], hi[0]) {
            for y in steps(lo[1], hi[1]) {
                for z in steps(lo[2], hi[2]) {
                    if let Some(ids) = self.grid.get(&key([x, y, z])) {
                        out.extend(ids.iter().filter_map(|id| {
                            let q = *self.pos.get(id)?;
                            (length(sub(q, p)) <= r).then_some((*id, q))
                        }));
                    }
                }
            }
        }
        out.sort_unstable_by_key(|(id, _)| *id);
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
        let mut seen_coarse = std::collections::HashSet::new();
        let mut found = self.big.clone();
        let mut t = enter;
        loop {
            let at = floors(add(origin, scale(dir, t.min(leave))), self.cell);
            for c in cells(sub(at, [1.0; 3]), add(at, [1.0; 3])) {
                if seen.insert(c) {
                    if let Some(faces) = self.face_grid.get(&c) {
                        found.extend(faces.iter().copied());
                    }
                    if self.big_grid.is_empty() {
                        continue;
                    }
                    let up = coarse_of(c);
                    if seen_coarse.insert(up) {
                        if let Some(faces) = self.big_grid.get(&up) {
                            found.extend(faces.iter().copied());
                        }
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
            let Some(corners) = self.corners_of(face) else {
                continue;
            };
            let now = face_box(mesh, corners, self.cell);
            let Some(was) = self.face_cells.insert(face, now) else {
                continue;
            };
            if was == now {
                continue;
            }
            match filing(was) {
                Filing::Every => {
                    self.big.remove(&face);
                }
                Filing::Coarse => {
                    let up = coarse_range(was);
                    for c in cells(up.0, up.1) {
                        if let Some(ids) = self.big_grid.get_mut(&c) {
                            ids.retain(|f| *f != face);
                            if ids.is_empty() {
                                self.big_grid.remove(&c);
                            }
                        }
                    }
                }
                Filing::Fine => self.unfile_fine(was, face),
            }
            match filing(now) {
                Filing::Every => {
                    self.big.insert(face);
                }
                Filing::Coarse => {
                    let up = coarse_range(now);
                    for c in cells(up.0, up.1) {
                        self.big_grid.entry(c).or_default().push(face);
                    }
                }
                Filing::Fine => {
                    for c in cells(now.0, now.1) {
                        self.face_grid.entry(c).or_default().push(face);
                        *self.coarse.entry(coarse_of(c)).or_default() += 1;
                    }
                }
            }
        }
        self.refit_bvh(mesh, faces);
    }

    /// Take `face` out of the fine cells of `was`.
    fn unfile_fine(&mut self, was: ([f64; 3], [f64; 3]), face: u64) {
        for c in cells(was.0, was.1) {
            if let Some(ids) = self.face_grid.get_mut(&c) {
                let before = ids.len();
                ids.retain(|f| *f != face);
                let gone = u32::try_from(before - ids.len()).unwrap_or(u32::MAX);
                let up = coarse_of(c);
                if let Some(n) = self.coarse.get_mut(&up) {
                    *n = n.saturating_sub(gone);
                    if *n == 0 {
                        self.coarse.remove(&up);
                    }
                }
            }
        }
    }

    /// Follow moved faces in the triangle BVH, when one was built.
    fn refit_bvh(&mut self, mesh: &Mesh, faces: &BTreeSet<u64>) {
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
        // A face's cells are the floors of its corners less and plus the pad
        // (the floors of the least and greatest corner, as floors keep
        // order). While a corner's two padded floors stay, its faces keep
        // their cells, unless a BVH has to follow the triangles.
        let pad = self.cell * 1e-6;
        let padded = |p: V3| (floors(sub(p, [pad; 3]), self.cell), floors(add(p, [pad; 3]), self.cell));
        if self.tri_bvh.is_some() || padded(from) != padded(to) {
            self.dirty.push(id);
        }
        let (a, b) = (cell_of(from, self.cell), cell_of(to, self.cell));
        self.pos.insert(id, to);
        if a == b {
            return;
        }
        if let Some(ids) = self.grid.get_mut(&a) {
            ids.retain(|v| *v != id);
        }
        self.grid.entry(b).or_default().push(id);
    }

    /// A face's corners, as the mesh had them when the index was built (a
    /// stroke changes no face).
    fn corners_of(&self, face: u64) -> Option<&[u64]> {
        let &(start, len) = self.spans.get(&face)?;
        self.corners.get(start..start + len)
    }

    /// Refile the faces of the vertices [`SculptIndex::moved`] marked.
    fn refile_moved(&mut self, mesh: &Mesh) {
        if self.dirty.is_empty() {
            return;
        }
        let dirty = std::mem::take(&mut self.dirty);
        let faces = self.faces_of(&dirty);
        self.refile(mesh, &faces);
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

/// The positions one dab reads: the vertices under it, as the index found
/// them, in a small map that stays in cache, and any other vertex through
/// the index's map of every position.
struct Near<'m> {
    all: &'m HashMap<u64, V3>,
    pos: HashMap<u64, V3>,
}

impl<'m> Near<'m> {
    fn new(ix: &'m SculptIndex, points: &[(u64, V3)]) -> Self {
        let mut pos = HashMap::with_capacity_and_hasher(points.len(), BuildHasherDefault::default());
        pos.extend(points.iter().copied());
        Self { all: &ix.pos, pos }
    }

    fn get(&self, id: u64) -> Option<V3> {
        self.pos.get(&id).or_else(|| self.all.get(&id)).copied()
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
            .within(centre, radius)
            .into_iter()
            .filter(|v| selected.is_empty() || selected.contains(v))
            .collect();
        return Some(crate::sculpt_brushes::mask_dab(mesh, &ids, centre, radius, strength, tip, value));
    }
    if matches!(kind, Brush::Clay | Brush::ClayStrips) {
        let strips = kind == Brush::ClayStrips;
        let points: Vec<(u64, V3)> = ix
            .within_points(centre, radius * crate::sculpt_brushes::reach(strips))
            .into_iter()
            .filter(|(v, _)| selected.is_empty() || selected.contains(v))
            .collect();
        let near = Near::new(ix, &points);
        let ids: Vec<u64> = points.iter().map(|(v, _)| *v).collect();
        let normals = indexed_normals(&near, ix, &ids);
        let keep = near_side(&points, &normals, centre);
        let cands: Vec<crate::sculpt_brushes::Candidate> = points
            .iter()
            .zip(&normals)
            .zip(&keep)
            .filter(|(_, keep)| **keep)
            .map(|(((v, p), n), _)| crate::sculpt_brushes::Candidate {
                id: *v,
                at: *p,
                normal: n.unwrap_or([0.0; 3]),
                free: mesh.freedom(*v),
            })
            .collect();
        let steps = crate::sculpt_brushes::clay_steps(&cands, centre, radius, strength, delta, strips, tip);
        let steps: Vec<(u64, V3, V3)> = steps.into_iter().map(|(v, step)| (v, near.pos[&v], step)).collect();
        for &(v, p, step) in &steps {
            let to = add(p, step);
            ix.moved(v, p, to);
            mesh.put_vertex(v, to);
        }
        ix.refile_moved(mesh);
        return Some(steps.len());
    }
    None
}

/// How far a vertex's normal may turn from the surface at the dab centre
/// and still be brushed: past a right angle (a box edge) but not the far
/// side of a thin part (an ear's back, a lid's inside), which faces away.
const SIDE: f64 = -0.25;

/// Which of `points` are on the dab's own side of the surface: those with
/// a normal within [`SIDE`] of the normal of the vertex nearest the centre
/// (the first such vertex, in id order, at a tie). A brush on a thin rim
/// otherwise pulls both faces toward one plane and tears the rim into fins.
/// A vertex with no normal is not kept.
fn near_side(points: &[(u64, V3)], normals: &[Option<V3>], centre: V3) -> Vec<bool> {
    let nearest = points
        .iter()
        .zip(normals)
        .filter_map(|((_, p), n)| n.map(|n| (n, length(sub(*p, centre)))))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    let Some((n0, _)) = nearest else {
        return vec![false; points.len()];
    };
    normals.iter().map(|n| n.is_some_and(|n| dot(n, n0) > SIDE)).collect()
}

/// Vertex normals of `ids` (ascending), summed over faces in ascending order
/// as `normals_at` does; `None` where the sum is zero.
fn indexed_normals(near: &Near<'_>, ix: &SculptIndex, ids: &[u64]) -> Vec<Option<V3>> {
    let mut slot: HashMap<u64, usize> = HashMap::with_capacity_and_hasher(ids.len(), BuildHasherDefault::default());
    slot.extend(ids.iter().enumerate().map(|(i, v)| (*v, i)));
    let mut sums = vec![[0.0; 3]; ids.len()];
    let mut faces: Vec<u64> = ids.iter().filter_map(|v| ix.vertex_faces.get(v)).flatten().copied().collect();
    faces.sort_unstable();
    faces.dedup();
    let face_normals: Vec<V3> = par_map(&faces, |face| {
        let points: Vec<V3> = ix.corners_of(*face).unwrap_or(&[]).iter().filter_map(|c| near.get(*c)).collect();
        newell(&points)
    });
    for (face, n) in faces.iter().zip(face_normals) {
        for c in ix.corners_of(*face).unwrap_or(&[]) {
            if let Some(&i) = slot.get(c) {
                sums[i] = add(sums[i], n);
            }
        }
    }
    sums.into_iter().map(unit).collect()
}

/// `f` over `items`, in order. A long list is split across up to 8
/// threads; each item's result is the same as on one thread, so the
/// output is too.
fn par_map<T: Sync, U: Send>(items: &[T], f: impl Fn(&T) -> U + Sync) -> Vec<U> {
    const SHORT: usize = 16_384;
    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZero::get).min(8);
    if items.len() < SHORT || threads < 2 {
        return items.iter().map(f).collect();
    }
    let size = items.len().div_ceil(threads);
    let f = &f;
    std::thread::scope(|scope| {
        let parts: Vec<_> = items.chunks(size).map(|part| scope.spawn(move || part.iter().map(f).collect::<Vec<U>>())).collect();
        parts
            .into_iter()
            .flat_map(|part| part.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    })
}

/// Taubin's back step over the vertices under a dab, through the index.
fn taubin_back(mesh: &mut Mesh, ix: &mut SculptIndex, under: &[(u64, f64)], strength: f64) {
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
        mesh.put_vertex(v, to);
    }
}

impl Mesh {
    /// Build the brush index before the first stroke and keep it trusted.
    /// Only the document store calls this (`Editable::settle`): it clears
    /// the trust when an edit it does not record changes the mesh.
    pub(crate) fn prime_sculpt_index(&mut self) {
        // The edge length that a tenth of the edges are shorter than, from
        // about 50,000 faces spread over the mesh: the densest regions (a
        // face, the hands) set the cell, so no cell holds thousands.
        let every = (self.model.faces.len() / 50_000).max(1);
        let mut lengths: Vec<f64> = Vec::new();
        for corners in self.model.faces.values().step_by(every) {
            for (i, a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                if let (Some(p), Some(q)) = (self.model.vertices.get(a), self.model.vertices.get(&b)) {
                    let d = length(sub(*p, *q));
                    if d > 0.0 {
                        lengths.push(d);
                    }
                }
            }
        }
        if lengths.is_empty() {
            return;
        }
        lengths.sort_by(f64::total_cmp);
        let short = lengths[lengths.len() / 10];
        let index = SculptIndex::new(self, PRIMED_CELL_EDGES * short);
        let mut cache = std::mem::take(&mut self.sculpt_index);
        cache.keep(self, Some(index), true);
        self.sculpt_index = cache;
    }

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
        let found: Vec<(u64, V3)> = ix.within_points(centre, radius);
        let near = Near::new(ix, &found);
        let under: Vec<(u64, V3)> = found
            .iter()
            .copied()
            .filter(|(v, _)| selected.is_empty() || selected.contains(v))
            .collect();
        let weights: Vec<Option<f64>> = under
            .iter()
            .map(|(v, p)| tip.weight(length(sub(*p, centre)), radius).map(|w| w * self.freedom(*v)).filter(|w| *w > 0.0))
            .collect();
        let under: Vec<((u64, V3), f64)> = under.into_iter().zip(weights).filter_map(|(at, w)| w.map(|w| (at, w))).collect();
        if under.is_empty() {
            return Ok(0);
        }
        let ids: Vec<u64> = under.iter().map(|((v, _), _)| *v).collect();
        let at: Vec<(u64, V3)> = under.iter().map(|(at, _)| *at).collect();
        let normals = indexed_normals(&near, ix, &ids);
        let keep = near_side(&at, &normals, centre);
        let mean_normal =
            unit(normals.iter().flatten().fold([0.0; 3], |a, n| add(a, *n))).unwrap_or([0.0, 1.0, 0.0]);
        // Each kept vertex: id, position, weight and normal.
        let kept: Vec<(u64, V3, f64, V3)> = under
            .iter()
            .zip(&normals)
            .zip(&keep)
            .filter(|(_, keep)| **keep)
            .map(|((((v, p), w), n), _)| (*v, *p, *w, n.unwrap_or([0.0; 3])))
            .collect();
        if kept.is_empty() {
            return Ok(0);
        }
        let points: Vec<V3> = kept.iter().map(|(_, p, _, _)| *p).collect();
        let mid = centroid(&points);
        let flat_toward = |p: V3| {
            let to = sub(centre, p);
            sub(to, scale(mean_normal, dot(to, mean_normal)))
        };
        let steps: Vec<(u64, V3, V3)> = par_map(&kept, |&(v, p, w, normal)| {
                let step = match kind {
                    Brush::Inflate => scale(normal, strength * w),
                    Brush::Draw => scale(mean_normal, strength * w),
                    Brush::Flatten => scale(
                        mean_normal,
                        -dot(sub(p, mid), mean_normal) * (strength / radius).min(1.0) * w,
                    ),
                    Brush::Pinch => scale(flat_toward(p), (strength / radius).min(1.0) * w),
                    Brush::Grab => scale(delta, w),
                    Brush::Clay | Brush::ClayStrips | Brush::Mask => [0.0; 3],
                    Brush::Crease => add(
                        scale(flat_toward(p), 0.5 * (strength / radius).min(1.0) * w),
                        scale(mean_normal, -strength * w),
                    ),
                    Brush::Smooth | Brush::Relax | Brush::Taubin => {
                        let near: Vec<V3> = ix
                            .neighbours
                            .get(&v)
                            .into_iter()
                            .flatten()
                            .filter_map(|n| near.get(*n))
                            .collect();
                        let most = if kind == Brush::Taubin { TAUBIN_MOST } else { 1.0 };
                        let step = toward_mean(p, &near, strength.clamp(0.0, most) * w);
                        if kind == Brush::Relax {
                            along_surface(step, normal)
                        } else {
                            step
                        }
                    }
                };
                (v, p, step)
            });
        for (v, p, step) in steps {
            let to = add(p, step);
            ix.moved(v, p, to);
            self.put_vertex(v, to);
        }
        if kind == Brush::Taubin {
            let back: Vec<(u64, f64)> = kept.iter().map(|(v, _, w, _)| (*v, *w)).collect();
            taubin_back(self, ix, &back, strength);
        }
        ix.refile_moved(self);
        Ok(kept.len())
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
        if ix.tri_bvh.is_some() || ix.big.len() > 4096 {
            return ix.nearest_via_bvh(self, point);
        }
        // Walk rings of cells outward from the point's cell. A face is filed
        // under every cell its box touches, so the nearest point on it lies
        // in a cell the face is filed under. A cell farther from the point
        // than the best distance found can hold nothing nearer, and ring k is
        // at least (k - 1) cells away, so the walk stops once that passes the
        // best. Ties go to the lowest face id, then the first triangle, as
        // the plain scan's walk in id order gives. A point far off the mesh
        // walks the coarse cells after `MAX_NEAREST_CELLS` fine cells.
        let size = ix.cell;
        let centre = floors(point, size);
        let mut best: Nearest = None;
        let consider = |face: u64, best: &mut Nearest| self.consider_face(ix, point, face, best);
        for &face in &ix.big {
            consider(face, &mut best);
        }
        let mut visited = 0.0;
        let mut ring = 0.0_f64;
        loop {
            if best.is_some_and(|(d, ..)| (ring - 1.0) * size > d) {
                break;
            }
            let width = 2.0 * ring + 1.0;
            visited += width * width * width;
            if visited > MAX_NEAREST_CELLS {
                best = self.nearest_far(ix, point, best);
                break;
            }
            let lo = sub(centre, [ring; 3]);
            let hi = add(centre, [ring; 3]);
            for x in steps(lo[0], hi[0]) {
                for y in steps(lo[1], hi[1]) {
                    for z in steps(lo[2], hi[2]) {
                        let at = [x, y, z];
                        let on_ring = (0..3).any(|k| (at[k] - centre[k]).abs().total_cmp(&ring).is_eq());
                        if !on_ring {
                            continue;
                        }
                        let Some(faces) = ix.face_grid.get(&key(at)) else { continue };
                        let gap = gap_to_cell(point, at, size);
                        if best.is_some_and(|(d, ..)| gap > d) {
                            continue;
                        }
                        for &face in faces {
                            consider(face, &mut best);
                        }
                    }
                }
            }
            ring += 1.0;
        }
        self.nearest_big(ix, point, best).map_or(point, |(.., q)| q)
    }

    /// Offer the faces filed under coarse cells to `best`: those in the
    /// coarse cells no farther than the best so far, nearest cell first.
    fn nearest_big(&self, ix: &SculptIndex, point: V3, mut best: Nearest) -> Nearest {
        let size = ix.cell * COARSE;
        let mut order: Vec<(f64, [u64; 3])> = ix
            .big_grid
            .keys()
            .map(|c| (gap_to_cell(point, c.map(f64::from_bits), size), *c))
            .filter(|(gap, _)| best.is_none_or(|(d, ..)| *gap <= d))
            .collect();
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (gap, c) in order {
            if best.is_some_and(|(d, ..)| gap > d) {
                break;
            }
            for &face in ix.big_grid.get(&c).map_or(&[][..], Vec::as_slice) {
                self.consider_face(ix, point, face, &mut best);
            }
        }
        best
    }

    /// Offer `face`'s fan triangles to `best`: nearer wins; a tie goes to
    /// the lower face id, then the first triangle.
    fn consider_face(&self, ix: &SculptIndex, point: V3, face: u64, best: &mut Nearest) {
        let Some(corners) = ix.corners_of(face) else { return };
        let pts: Vec<V3> = corners.iter().filter_map(|v| self.model.vertices.get(v).copied()).collect();
        for k in 1..pts.len().saturating_sub(1) {
            let q = closest_on_triangle(point, [pts[0], pts[k], pts[k + 1]]);
            let d = length(sub(q, point));
            let better = best.is_none_or(|(bd, bf, bk, _)| d.total_cmp(&bd).then((face, k).cmp(&(bf, bk))).is_lt());
            if better {
                *best = Some((d, face, k, q));
            }
        }
    }

    /// The nearest surface point for a point the ring walk did not reach:
    /// the occupied coarse cells nearest first, and in each the fine cells,
    /// skipping any cell farther than the best so far. A face nearer than
    /// the best lies in a fine cell, and a coarse cell, no farther than the
    /// best, so the result is the ring walk's. It reads only the index.
    fn nearest_far(&self, ix: &SculptIndex, point: V3, mut best: Nearest) -> Nearest {
        let size = ix.cell * COARSE;
        let mut order: Vec<(f64, [u64; 3])> = ix.coarse.keys().map(|c| (gap_to_cell(point, c.map(f64::from_bits), size), *c)).collect();
        order.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for (gap, c) in order {
            if best.is_some_and(|(d, ..)| gap > d) {
                break;
            }
            let lo = c.map(|b| f64::from_bits(b) * COARSE);
            for x in steps(lo[0], lo[0] + COARSE - 1.0) {
                for y in steps(lo[1], lo[1] + COARSE - 1.0) {
                    for z in steps(lo[2], lo[2] + COARSE - 1.0) {
                        let at = [x, y, z];
                        let Some(faces) = ix.face_grid.get(&key(at)) else { continue };
                        if best.is_some_and(|(d, ..)| gap_to_cell(point, at, ix.cell) > d) {
                            continue;
                        }
                        for &face in faces {
                            self.consider_face(ix, point, face, &mut best);
                        }
                    }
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

    /// Points far off the mesh (hundreds of cells away), between grabs that
    /// refile faces: the same nearest point as the plain scan, found from
    /// the grid alone, with no triangle BVH built.
    #[test]
    fn a_point_far_off_the_mesh_finds_the_plain_scans_point_without_a_bvh() {
        let (mut fast, mut plain) = (dense(), dense());
        let mut index: Option<SculptIndex> = None;
        let mut seed = 23;
        for round in 0..60 {
            let r = [splitmix(&mut seed), splitmix(&mut seed), splitmix(&mut seed)];
            // 1.5 to 5 radii from the centre, cells of 0.01.
            let reach = 1.5 + 3.5 * (r[0] * 0.5 + 0.5);
            let dir = [r[1], r[2], r[0] - 0.3];
            let n = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt().max(1e-9);
            let point = dir.map(|c| c / n * reach);
            let near = plain.nearest_surface(point);
            assert_eq!(fast.nearest_surface_indexed(&mut index, point, 0.01), near, "nearest, round {round}");
            if round % 3 == 0 {
                let dab = (Brush::Grab, near, 0.3, 1.0, [r[2] * 0.1, 0.05, r[1] * 0.1]);
                let a = fast.brush_indexed(&mut index, dab, &crate::tip::Tip::default(), None);
                let b = plain.brush(dab.0, dab.1, dab.2, dab.3, dab.4);
                assert_eq!(a, b, "touched, round {round}");
            }
        }
        assert_eq!(fast.model.vertices, plain.model.vertices);
        assert!(index.is_some_and(|ix| ix.tri_bvh.is_none()), "no triangle BVH was built");
    }

    /// More than 4096 faces too wide for the fine grid (a 96 by 48 sphere,
    /// cells a thirtieth of a face), near and far points, rays, and grabs:
    /// the plain scans' answers, from the coarse cells, with no BVH.
    #[test]
    fn thousands_of_faces_wider_than_a_cell_are_found_from_the_coarse_cells() {
        let mut fast = primitives::uv_sphere(1.0, 96, 48).unwrap_or_default();
        let mut plain = fast.clone();
        let mut index: Option<SculptIndex> = None;
        let mut seed = 31;
        for round in 0..60 {
            let r = [splitmix(&mut seed), splitmix(&mut seed), splitmix(&mut seed)];
            let point = [r[0] * 2.5, r[1] * 2.5, r[2] * 2.5];
            let near = plain.nearest_surface(point);
            assert_eq!(fast.nearest_surface_indexed(&mut index, point, 0.002), near, "nearest, round {round}");
            let toward = [r[1] - 0.1, r[2], r[0] + 0.4];
            assert_eq!(fast.cast_toward_indexed(&mut index, point, toward, 0.002), plain.cast_toward(point, toward), "ray, round {round}");
            if round % 4 == 0 {
                let dab = (Brush::Grab, near, 0.06, 1.0, [r[2] * 0.05, 0.03, r[0] * 0.05]);
                let a = fast.brush_indexed(&mut index, dab, &crate::tip::Tip::default(), None);
                let b = plain.brush(dab.0, dab.1, dab.2, dab.3, dab.4);
                assert_eq!(a, b, "touched, round {round}");
            }
        }
        assert_eq!(fast.model.vertices, plain.model.vertices);
        assert!(index.as_ref().is_some_and(|ix| ix.big_grid.len() > 100 && ix.tri_bvh.is_none()), "the faces are on the coarse cells and no triangle BVH was built");
    }
}
