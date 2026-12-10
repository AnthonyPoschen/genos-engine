//! Guided quad retopology.
//!
//! A 4-RoSy orientation field and a 4-PoSy position field are smoothed on a
//! multiresolution hierarchy (Jakob, Tarini, Panozzo, Sorkine-Hornung,
//! *Instant Field-Aligned Meshes*, 2015). Guide curves, open boundaries and
//! part-seam rings are hard constraints. Vertices that fall on the same
//! lattice point collapse; unit steps become edges; faces are read off that
//! graph, projected back onto the source and relaxed along the surface.
//!
//! The sculpt is not changed. The caller writes the result into a part or a
//! new document.

mod extract;
mod field;
pub(crate) mod geom;
mod strip;
mod surf;

use std::collections::{BTreeMap, BTreeSet};

use crate::vec3::{dot, length, sub, V3};
use crate::Mesh;

pub use strip::{strip, StripAsk};

/// What to ask of a retopology.
#[derive(Clone, Debug)]
pub struct RetopoAsk {
    /// Target quad count. Used when [`Self::edge`] is unset.
    pub target_faces: Option<u32>,
    /// Target edge length. Wins over [`Self::target_faces`] when set.
    pub edge: Option<f64>,
    /// Polylines the grid lines must follow, in world space.
    pub guides: Vec<Vec<V3>>,
    /// Named closed vertex rings whose output loops keep this vertex count.
    pub keep_rings: Vec<(String, Vec<u64>)>,
    /// Lock open boundary loops to grid lines.
    pub boundary: bool,
}

impl Default for RetopoAsk {
    fn default() -> Self {
        Self { target_faces: None, edge: None, guides: Vec::new(), keep_rings: Vec::new(), boundary: true }
    }
}

/// One kept ring after extraction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptRing {
    pub name: String,
    pub requested: usize,
    pub vertices: usize,
}

/// The retopo mesh and the numbers an agent checks.
#[derive(Clone, Debug)]
pub struct RetopoDone {
    pub mesh: Mesh,
    pub faces: usize,
    pub quad_fraction: f64,
    pub poles: BTreeMap<usize, usize>,
    pub max_distance: f64,
    pub mean_edge: f64,
    pub singularities: usize,
    pub boundary_loops: usize,
    pub manifold: bool,
    pub consistent: bool,
    pub kept: Vec<KeptRing>,
    /// Max distance from each guide polyline to the output, one per guide.
    pub guide_fit: Vec<f64>,
}

impl Mesh {
    /// Build a quad-dominant mesh over this one. This mesh is not modified.
    ///
    /// # Errors
    /// The mesh has no faces, neither `faces` nor `edge` is set, or a kept
    /// ring is not a closed vertex loop on this mesh.
    pub fn retopo(&self, ask: &RetopoAsk) -> Result<RetopoDone, String> {
        let mut surface = surf::Surface::from_mesh(self)?;
        let mut rings = Vec::new();
        for (name, ids) in &ask.keep_rings {
            let Some(ring) = field::ring_from_ids(&surface, name, ids, true) else {
                return Err(format!("{name} is not a closed vertex ring on this mesh"));
            };
            rings.push(ring);
        }
        // Every part seam is a hard ring. `keep_rings` is the subset whose
        // vertex count is fixed; the others still align the field.
        for (name, seam) in &self.part_seams {
            if ask.keep_rings.iter().any(|(n, _)| n == name) {
                continue;
            }
            if let Some(ring) = field::ring_from_ids(&surface, name, &seam.ring, false) {
                rings.push(ring);
            }
        }
        let scale = target_edge(&surface, ask)?;
        for _ in 0..5 {
            // Subdivide only while the source is coarser than the target.
            // Edges already near the target length round to one lattice step;
            // splitting them in half lands on the rounding boundary.
            if surface.mean_edge() <= scale || surface.pos.len() > 80_000 {
                break;
            }
            let mids = surface.subdivide_once();
            for ring in &mut rings {
                field::split_chains(&mut ring.chains, &mids);
            }
        }
        let guides = project_guides(&surface, &ask.guides);
        let solved = field::solve(&surface, &guides, &rings, scale, ask.boundary);
        let extracted = extract::extract(&surface, &solved, scale)?;
        let mut out = mesh_from(&extracted.positions, &extracted.faces);
        if extract::volume(&extracted.positions, &extracted.faces) < 0.0 && boundary_count(&out) == 0 {
            for face in out.model.faces.values_mut() {
                face.reverse();
            }
        }
        let report = genos_meshcheck::topology::check(&out.model);
        let (poles, singularities, quad_fraction, mean_edge) = shape_stats(&out);
        let max_distance = max_distance(&surface, &extracted.positions);
        let guide_fit = guides.iter().map(|g| guide_distance(g, &out)).collect();
        let kept = kept_rings(&rings, &extracted.ring_ids);
        Ok(RetopoDone {
            faces: out.model.faces.len(),
            quad_fraction,
            poles,
            max_distance,
            mean_edge,
            singularities,
            boundary_loops: report.boundary_loops,
            manifold: report.non_manifold_edges.is_empty() && report.degenerate_faces.is_empty() && report.loose_vertices.is_empty(),
            consistent: report.inconsistent_winding.is_empty(),
            kept,
            guide_fit,
            mesh: out,
        })
    }
}

fn target_edge(surf: &surf::Surface, ask: &RetopoAsk) -> Result<f64, String> {
    if let Some(edge) = ask.edge {
        if edge.is_finite() && edge > 0.0 {
            return Ok(edge);
        }
        return Err("edge is above zero".into());
    }
    let faces = ask.target_faces.ok_or("retopo needs faces (a target count) or edge (a target length)")?;
    if faces == 0 {
        return Err("faces is at least 1".into());
    }
    Ok((surf.area().max(1e-8) / f64::from(faces)).sqrt())
}

fn project_guides(surf: &surf::Surface, guides: &[Vec<V3>]) -> Vec<field::GuideLine> {
    let proj = surf::Projector::new(surf);
    guides.iter().filter(|g| g.len() >= 2).map(|g| {
        let points: Vec<V3> = g.iter().map(|p| proj.project(surf, *p).0).collect();
        let end = length(sub(points[0], points[points.len() - 1]));
        let span = points.windows(2).map(|w| length(sub(w[1], w[0]))).fold(0.0, f64::max);
        // A loop that does not repeat its first point still ends one step away.
        let closed = points.len() >= 4 && end <= span * 1.75;
        let points = if closed && length(sub(points[0], points[points.len() - 1])) < 1e-8 {
            let mut p = points;
            p.pop();
            p
        } else {
            points
        };
        field::GuideLine { points, closed }
    }).collect()
}

fn mesh_from(pos: &[V3], faces: &[Vec<usize>]) -> Mesh {
    let mut mesh = Mesh::new();
    let ids: Vec<u64> = pos.iter().copied().map(|p| mesh.add_vertex(p)).collect();
    for face in faces {
        let corners: Vec<u64> = face.iter().filter_map(|i| ids.get(*i).copied()).collect();
        if corners.len() >= 3 {
            mesh.push_face(corners);
        }
    }
    mesh
}

fn boundary_count(mesh: &Mesh) -> usize {
    genos_meshcheck::topology::check(&mesh.model).boundary_loops
}

fn shape_stats(mesh: &Mesh) -> (BTreeMap<usize, usize>, usize, f64, f64) {
    let mut nbr: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    let mut edge_faces: BTreeMap<(u64, u64), usize> = BTreeMap::new();
    let mut quads = 0usize;
    for corners in mesh.model.faces.values() {
        if corners.len() == 4 {
            quads += 1;
        }
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            nbr.entry(a).or_default().insert(b);
            nbr.entry(b).or_default().insert(a);
            *edge_faces.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut poles = BTreeMap::new();
    let mut singularities = 0usize;
    for (v, nbrs) in &nbr {
        let valence = nbrs.len();
        if valence == 4 {
            continue;
        }
        *poles.entry(valence).or_default() += 1;
        let v = *v;
        let interior = nbrs.iter().all(|n| edge_faces.get(&(v.min(*n), v.max(*n))).copied().unwrap_or(0) >= 2);
        if interior {
            singularities += 1;
        }
    }
    let faces = mesh.model.faces.len().max(1);
    let quad_fraction = f64::from(u32::try_from(quads).unwrap_or(0)) / f64::from(u32::try_from(faces).unwrap_or(1));
    let mut sum = 0.0;
    let mut n = 0.0;
    let mut seen = BTreeSet::new();
    for (v, nbrs) in &nbr {
        for nbor in nbrs {
            let key = (v.min(nbor), v.max(nbor));
            if !seen.insert(key) {
                continue;
            }
            if let (Some(a), Some(b)) = (mesh.model.vertices.get(v), mesh.model.vertices.get(nbor)) {
                sum += length(sub(*a, *b));
                n += 1.0;
            }
        }
    }
    let mean_edge = if n == 0.0 { 0.0 } else { sum / n };
    (poles, singularities, quad_fraction, mean_edge)
}

fn max_distance(surf: &surf::Surface, pos: &[V3]) -> f64 {
    let proj = surf::Projector::new(surf);
    pos.iter().map(|p| length(sub(*p, proj.project(surf, *p).0))).fold(0.0, f64::max)
}

fn guide_distance(guide: &field::GuideLine, mesh: &Mesh) -> f64 {
    let mut edges = Vec::new();
    let mut seen = BTreeSet::new();
    for corners in mesh.model.faces.values() {
        for i in 0..corners.len() {
            let a = corners[i];
            let b = corners[(i + 1) % corners.len()];
            if seen.insert((a.min(b), a.max(b))) {
                if let (Some(pa), Some(pb)) = (mesh.model.vertices.get(&a), mesh.model.vertices.get(&b)) {
                    edges.push((*pa, *pb));
                }
            }
        }
    }
    guide.points.iter().map(|p| {
        edges.iter().map(|(a, b)| dist_seg(*p, *a, *b)).fold(f64::MAX, f64::min)
    }).fold(0.0, f64::max)
}

fn dist_seg(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    let t = if len2 < 1e-18 { 0.0 } else { (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0) };
    length(sub(p, [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t]))
}

fn kept_rings(rings: &[field::RingLine], ids: &[Vec<usize>]) -> Vec<KeptRing> {
    let mut out = Vec::new();
    let mut n = 0;
    for ring in rings {
        if !ring.keep {
            continue;
        }
        let found = ids.get(n).cloned().unwrap_or_default();
        n += 1;
        let distinct: BTreeSet<usize> = found.into_iter().collect();
        out.push(KeptRing { name: ring.name.clone(), requested: ring.verts.len(), vertices: distinct.len() });
    }
    out
}
