//! Feature-aware bilateral Taubin surface polish ("Polish by Features").
//!
//! Automatically detects sharp dihedral creases, part/PolyGroup borders, and
//! marked UV/part seams. Open boundaries and feature corners stay locked;
//! smooth feature-curve vertices slide strictly along their curve tangent;
//! interior vertices receive bilateral normal-weighted Taubin smoothing that
//! removes high-frequency noise while preserving volume and crisp features.

use std::collections::{BTreeMap, BTreeSet};

use crate::deform_ops::taubin_mu;
use crate::vec3::{add, dot, length, newell, scale, sub, unit, V3};
use crate::Mesh;

const MAX_STEPS: usize = 200;
const UV_EPS: f64 = 1e-6;
/// Minimum cosine of opposite tangent directions at a smooth feature vertex
/// (`-0.5` corresponds to a 60° turn; sharper turns lock as corners).
const CORNER_COS_LIMIT: f64 = -0.5;

/// Options for [`Mesh::polish_features`].
#[derive(Clone, Debug)]
pub struct PolishAsk {
    /// Scope to one named part; when `None`, uses `selection` or the whole mesh.
    pub part: Option<String>,
    /// Explicit selection flag (`Some(true)` requires a selection, `Some(false)` uses whole mesh,
    /// `None` uses current selection when non-empty else whole mesh).
    pub selection: Option<bool>,
    /// Number of bilateral Taubin passes.
    pub steps: usize,
    /// Smoothing strength in `(0, 1]`.
    pub strength: f64,
    /// Dihedral angle threshold (degrees) above which an interior edge is a feature crease.
    pub crease_angle_deg: f64,
    /// Treat edges between faces in different parts as feature edges.
    pub keep_part_borders: bool,
    /// Treat marked UV seams, UV discontinuities, part seams, and feature lines as feature edges.
    pub keep_seams: bool,
}

impl Default for PolishAsk {
    fn default() -> Self {
        Self {
            part: None,
            selection: None,
            steps: 5,
            strength: 0.5,
            crease_angle_deg: 28.0,
            keep_part_borders: true,
            keep_seams: true,
        }
    }
}

/// Observability report returned by [`Mesh::polish_features`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolishReport {
    pub moved: usize,
    pub feature_edges: usize,
    pub feature_vertices: usize,
    pub before_roughness_p95: f64,
    pub after_roughness_p95: f64,
}

#[derive(Clone, Copy, Debug)]
enum VertexKind {
    Locked,
    FeatureCurve(u64, u64),
    Interior,
}

struct ScopeTopology {
    relevant_faces: BTreeSet<u64>,
    normal_faces: BTreeSet<u64>,
    edge_faces: BTreeMap<[u64; 2], Vec<u64>>,
    neighbours: BTreeMap<u64, Vec<u64>>,
}

struct FeatureGraph {
    feature_edges: BTreeSet<[u64; 2]>,
    kinds: BTreeMap<u64, VertexKind>,
    interior_set: BTreeSet<u64>,
    feature_vertices: usize,
}

fn edge_key(a: u64, b: u64) -> [u64; 2] {
    if a < b { [a, b] } else { [b, a] }
}

fn percentile_95(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let idx = ((sorted.len() - 1) * 95 + 50) / 100;
    sorted[idx.min(sorted.len() - 1)]
}

fn uv_discontinuous(mesh: &Mesh, f1: u64, f2: u64, edge: [u64; 2]) -> bool {
    let (Some(u1), Some(u2)) = (mesh.model.uvs.get(&f1), mesh.model.uvs.get(&f2)) else {
        return false;
    };
    for v in edge {
        if let (Some(a), Some(b)) = (u1.get(&v), u2.get(&v)) {
            if (a[0] - b[0]).abs() > UV_EPS || (a[1] - b[1]).abs() > UV_EPS {
                return true;
            }
        }
    }
    false
}

fn face_part_signatures(mesh: &Mesh, faces: &BTreeSet<u64>) -> BTreeMap<u64, Vec<u32>> {
    let mut vert_parts: BTreeMap<u64, Vec<u32>> = BTreeMap::new();
    for (idx, part) in mesh.parts.values().enumerate() {
        let tag = u32::try_from(idx).unwrap_or(u32::MAX);
        for &v in &part.vertices {
            vert_parts.entry(v).or_default().push(tag);
        }
    }
    let mut out = BTreeMap::new();
    for &fid in faces {
        let Some(corners) = mesh.model.faces.get(&fid) else { continue };
        let Some((&first, rest)) = corners.split_first() else {
            out.insert(fid, Vec::new());
            continue;
        };
        let mut sig = vert_parts.get(&first).cloned().unwrap_or_default();
        for v in rest {
            if sig.is_empty() {
                break;
            }
            let Some(other) = vert_parts.get(v) else {
                sig.clear();
                break;
            };
            sig.retain(|tag| other.binary_search(tag).is_ok());
        }
        out.insert(fid, sig);
    }
    out
}

fn part_seam_edges(mesh: &Mesh) -> BTreeSet<[u64; 2]> {
    let mut edges = BTreeSet::new();
    for seam in mesh.part_seams.values() {
        let ring = &seam.ring;
        if ring.len() < 2 {
            continue;
        }
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            edges.insert(edge_key(a, b));
        }
    }
    edges
}

fn compute_face_normals(
    mesh: &Mesh,
    faces: &BTreeSet<u64>,
    positions: &BTreeMap<u64, V3>,
) -> BTreeMap<u64, V3> {
    let mut out = BTreeMap::new();
    for &fid in faces {
        let Some(corners) = mesh.model.faces.get(&fid) else { continue };
        let pts: Vec<V3> = corners.iter().filter_map(|v| positions.get(v).copied()).collect();
        if pts.len() >= 3 {
            if let Some(n) = unit(newell(&pts)) {
                out.insert(fid, n);
            }
        }
    }
    out
}

fn compute_vertex_normals(
    mesh: &Mesh,
    faces: &BTreeSet<u64>,
    positions: &BTreeMap<u64, V3>,
) -> BTreeMap<u64, V3> {
    let mut sums: BTreeMap<u64, V3> = BTreeMap::new();
    for &fid in faces {
        let Some(corners) = mesh.model.faces.get(&fid) else { continue };
        let pts: Vec<V3> = corners.iter().filter_map(|v| positions.get(v).copied()).collect();
        if pts.len() < 3 {
            continue;
        }
        let n = newell(&pts);
        for &v in corners {
            let slot = sums.entry(v).or_insert([0.0; 3]);
            *slot = add(*slot, n);
        }
    }
    sums.into_iter().filter_map(|(v, s)| unit(s).map(|u| (v, u))).collect()
}

fn effective_neighbour_normal(
    v: u64,
    u: u64,
    u_is_interior: bool,
    v_normals: &BTreeMap<u64, V3>,
    f_normals: &BTreeMap<u64, V3>,
    edge_faces: &BTreeMap<[u64; 2], Vec<u64>>,
) -> Option<V3> {
    if u_is_interior {
        return v_normals.get(&u).copied();
    }
    let faces = edge_faces.get(&edge_key(v, u))?;
    let mut sum = [0.0; 3];
    for f in faces {
        if let Some(&n) = f_normals.get(f) {
            sum = add(sum, n);
        }
    }
    unit(sum).or_else(|| v_normals.get(&u).copied())
}

/// Per-vertex surface roughness (degrees): mean dihedral bend across incident
/// interior non-feature edges, reported at the 95th percentile. Unlike averaged
/// vertex-normal differences, edge dihedrals catch checkerboard and sawtooth
/// voxel lumps without cancellation.
fn measure_roughness_p95(
    measure_verts: &[u64],
    feature_edges: &BTreeSet<[u64; 2]>,
    neighbours: &BTreeMap<u64, Vec<u64>>,
    edge_faces: &BTreeMap<[u64; 2], Vec<u64>>,
    f_normals: &BTreeMap<u64, V3>,
) -> f64 {
    let mut per_vert = Vec::with_capacity(measure_verts.len());
    for &v in measure_verts {
        let Some(nbrs) = neighbours.get(&v) else { continue };
        let mut sum = 0.0_f64;
        let mut count = 0_usize;
        for &u in nbrs {
            let e = edge_key(v, u);
            if feature_edges.contains(&e) {
                continue;
            }
            let Some(faces) = edge_faces.get(&e) else { continue };
            let [f1, f2] = faces.as_slice() else { continue };
            let (Some(n1), Some(n2)) = (f_normals.get(f1), f_normals.get(f2)) else { continue };
            sum += dot(*n1, *n2).clamp(-1.0, 1.0).acos().to_degrees();
            count += 1;
        }
        if count > 0 {
            per_vert.push(sum / f64::from(u32::try_from(count).unwrap_or(1)));
        }
    }
    percentile_95(&per_vert)
}

fn validate_polish_ask(ask: &PolishAsk) -> Result<(), String> {
    if ask.steps == 0 || ask.steps > MAX_STEPS {
        return Err(format!("steps must be between 1 and {MAX_STEPS}"));
    }
    if !(ask.strength.is_finite() && ask.strength > 0.0 && ask.strength <= 1.0) {
        return Err("strength must be above 0 and at most 1".into());
    }
    if !(ask.crease_angle_deg.is_finite() && (0.0..=180.0).contains(&ask.crease_angle_deg)) {
        return Err("crease_angle_deg must be between 0 and 180".into());
    }
    if ask.part.is_some() && ask.selection == Some(true) {
        return Err("give part or selection, not both".into());
    }
    Ok(())
}

fn build_scope_topology(mesh: &Mesh, scope: &BTreeSet<u64>) -> ScopeTopology {
    let mut relevant_faces = BTreeSet::new();
    let mut edge_faces: BTreeMap<[u64; 2], Vec<u64>> = BTreeMap::new();
    let mut neighbours_set: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
    for (&fid, corners) in &mesh.model.faces {
        if !corners.iter().any(|v| scope.contains(v)) {
            continue;
        }
        relevant_faces.insert(fid);
        for (i, &a) in corners.iter().enumerate() {
            let b = corners[(i + 1) % corners.len()];
            edge_faces.entry(edge_key(a, b)).or_default().push(fid);
            neighbours_set.entry(a).or_default().insert(b);
            neighbours_set.entry(b).or_default().insert(a);
        }
    }
    let one_ring: BTreeSet<u64> = neighbours_set.keys().copied().collect();
    let mut normal_faces = relevant_faces.clone();
    for (&fid, corners) in &mesh.model.faces {
        if corners.iter().any(|v| one_ring.contains(v)) {
            normal_faces.insert(fid);
        }
    }
    let neighbours = neighbours_set
        .into_iter()
        .map(|(v, set)| (v, set.into_iter().collect()))
        .collect();
    ScopeTopology { relevant_faces, normal_faces, edge_faces, neighbours }
}

fn detect_features(
    mesh: &Mesh,
    scope: &BTreeSet<u64>,
    topo: &ScopeTopology,
    initial_face_normals: &BTreeMap<u64, V3>,
    ask: &PolishAsk,
) -> FeatureGraph {
    let face_parts = if ask.keep_part_borders {
        face_part_signatures(mesh, &topo.relevant_faces)
    } else {
        BTreeMap::new()
    };
    let seam_ring_edges = if ask.keep_seams {
        part_seam_edges(mesh)
    } else {
        BTreeSet::new()
    };

    let mut locked_boundary = BTreeSet::new();
    let mut feature_edges = BTreeSet::new();
    for (&edge, faces) in &topo.edge_faces {
        if !scope.contains(&edge[0]) && !scope.contains(&edge[1]) {
            continue;
        }
        if faces.len() != 2 {
            locked_boundary.insert(edge[0]);
            locked_boundary.insert(edge[1]);
            continue;
        }
        let (f1, f2) = (faces[0], faces[1]);
        let is_crease = match (initial_face_normals.get(&f1), initial_face_normals.get(&f2)) {
            (Some(n1), Some(n2)) => {
                dot(*n1, *n2).clamp(-1.0, 1.0).acos().to_degrees() > ask.crease_angle_deg
            }
            _ => false,
        };
        let is_part_border = ask.keep_part_borders
            && face_parts.get(&f1).zip(face_parts.get(&f2)).is_some_and(|(a, b)| a != b);
        let is_seam = ask.keep_seams
            && (mesh.seams.contains(&edge)
                || mesh.feature_lines.contains(&edge)
                || seam_ring_edges.contains(&edge)
                || uv_discontinuous(mesh, f1, f2, edge));
        if is_crease || is_part_border || is_seam {
            feature_edges.insert(edge);
        }
    }

    let mut feature_nbrs: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for &[a, b] in &feature_edges {
        feature_nbrs.entry(a).or_default().push(b);
        feature_nbrs.entry(b).or_default().push(a);
    }

    let mut kinds = BTreeMap::new();
    let mut interior_set = BTreeSet::new();
    let mut feature_vertices = 0_usize;
    for &v in scope {
        let f_nbrs = feature_nbrs.get(&v).map_or(&[][..], Vec::as_slice);
        if !f_nbrs.is_empty() {
            feature_vertices += 1;
        }
        if locked_boundary.contains(&v) || mesh.freedom(v) <= 1e-12 {
            kinds.insert(v, VertexKind::Locked);
            continue;
        }
        match f_nbrs {
            [] => {
                kinds.insert(v, VertexKind::Interior);
                interior_set.insert(v);
            }
            [a, b] => {
                let kind = classify_curve_vertex(mesh, v, *a, *b);
                kinds.insert(v, kind);
            }
            _ => {
                kinds.insert(v, VertexKind::Locked);
            }
        }
    }
    FeatureGraph { feature_edges, kinds, interior_set, feature_vertices }
}

fn classify_curve_vertex(mesh: &Mesh, v: u64, a: u64, b: u64) -> VertexKind {
    match (
        mesh.model.vertices.get(&v),
        mesh.model.vertices.get(&a),
        mesh.model.vertices.get(&b),
    ) {
        (Some(&p), Some(&pa), Some(&pb)) => match (unit(sub(pa, p)), unit(sub(pb, p))) {
            (Some(u1), Some(u2)) if dot(u1, u2) <= CORNER_COS_LIMIT => VertexKind::FeatureCurve(a, b),
            _ => VertexKind::Locked,
        },
        _ => VertexKind::Locked,
    }
}

fn bilateral_taubin_step(
    mesh: &mut Mesh,
    topo: &ScopeTopology,
    features: &FeatureGraph,
    lambda: f64,
    mu: f64,
    inv_two_sigma_sq: f64,
) {
    let f_normals = compute_face_normals(mesh, &topo.relevant_faces, &mesh.model.vertices);
    let v_normals = compute_vertex_normals(mesh, &topo.normal_faces, &mesh.model.vertices);
    let mut weights: BTreeMap<u64, Vec<(u64, f64)>> = BTreeMap::new();
    let mut mid_updates: Vec<(u64, V3)> = Vec::new();

    for (&v, &kind) in &features.kinds {
        let Some(&p) = mesh.model.vertices.get(&v) else { continue };
        let freedom = mesh.freedom(v);
        match kind {
            VertexKind::Locked => {}
            VertexKind::FeatureCurve(a, b) => {
                let (Some(&pa), Some(&pb)) = (mesh.model.vertices.get(&a), mesh.model.vertices.get(&b)) else {
                    continue;
                };
                let Some(tangent) = unit(sub(pb, pa)) else { continue };
                let mid = [
                    f64::midpoint(pa[0], pb[0]),
                    f64::midpoint(pa[1], pb[1]),
                    f64::midpoint(pa[2], pb[2]),
                ];
                let proj = dot(sub(mid, p), tangent);
                mid_updates.push((v, add(p, scale(tangent, proj * lambda * freedom))));
            }
            VertexKind::Interior => {
                let Some(&nv) = v_normals.get(&v) else { continue };
                let Some(nbrs) = topo.neighbours.get(&v) else { continue };
                if nbrs.is_empty() {
                    continue;
                }
                let mut w_list = Vec::with_capacity(nbrs.len());
                let mut sum_w = 0.0_f64;
                let mut sum_p = [0.0; 3];
                for &u in nbrs {
                    let Some(&pu) = mesh.model.vertices.get(&u) else { continue };
                    let angle = effective_neighbour_normal(
                        v,
                        u,
                        features.interior_set.contains(&u),
                        &v_normals,
                        &f_normals,
                        &topo.edge_faces,
                    )
                    .map_or(0.0, |nu| dot(nv, nu).clamp(-1.0, 1.0).acos());
                    let w = (-angle * angle * inv_two_sigma_sq).exp().max(1e-4);
                    sum_w += w;
                    sum_p = add(sum_p, scale(pu, w));
                    w_list.push((u, w));
                }
                if sum_w > 0.0 {
                    let mean = scale(sum_p, 1.0 / sum_w);
                    mid_updates.push((v, add(p, scale(sub(mean, p), lambda * freedom))));
                    weights.insert(v, w_list);
                }
            }
        }
    }

    for (v, next_p) in mid_updates {
        mesh.model.vertices.insert(v, next_p);
    }

    let mut back_updates: Vec<(u64, V3)> = Vec::with_capacity(weights.len());
    for (v, w_list) in &weights {
        let Some(&p) = mesh.model.vertices.get(v) else { continue };
        let freedom = mesh.freedom(*v);
        let mut sum_w = 0.0_f64;
        let mut sum_p = [0.0; 3];
        for &(u, w) in w_list {
            if let Some(&pu) = mesh.model.vertices.get(&u) {
                sum_w += w;
                sum_p = add(sum_p, scale(pu, w));
            }
        }
        if sum_w > 0.0 {
            let mean = scale(sum_p, 1.0 / sum_w);
            back_updates.push((*v, add(p, scale(sub(mean, p), mu * freedom))));
        }
    }
    for (v, next_p) in back_updates {
        mesh.model.vertices.insert(v, next_p);
    }
}

impl Mesh {
    fn resolve_polish_scope(&self, ask: &PolishAsk) -> Result<BTreeSet<u64>, String> {
        let scope: BTreeSet<u64> = if let Some(name) = &ask.part {
            self.part_vertices(name, true)?
        } else if ask.selection == Some(true) {
            if self.selection.vertices.is_empty() {
                return Err("nothing is selected".into());
            }
            self.selection.vertices.clone()
        } else if ask.selection == Some(false) || self.selection.vertices.is_empty() {
            self.model.vertices.keys().copied().collect()
        } else {
            self.selection.vertices.clone()
        };
        if scope.is_empty() {
            return Err("polish_features scope has no vertices".into());
        }
        Ok(scope)
    }

    /// Feature-aware bilateral Taubin surface polish over the whole mesh, a
    /// named part, or the current selection (respecting the paint mask).
    ///
    /// # Errors
    /// Unknown part, conflicting scope flags, empty scope, or out-of-range parameters.
    pub fn polish_features(&mut self, ask: &PolishAsk) -> Result<PolishReport, String> {
        validate_polish_ask(ask)?;
        let scope = self.resolve_polish_scope(ask)?;
        let topo = build_scope_topology(self, &scope);
        let initial_face_normals = compute_face_normals(self, &topo.relevant_faces, &self.model.vertices);
        let features = detect_features(self, &scope, &topo, &initial_face_normals, ask);

        let measure_verts: Vec<u64> = if features.interior_set.is_empty() {
            scope.iter().copied().collect()
        } else {
            features.interior_set.iter().copied().collect()
        };
        let before_roughness_p95 = measure_roughness_p95(
            &measure_verts,
            &features.feature_edges,
            &topo.neighbours,
            &topo.edge_faces,
            &initial_face_normals,
        );
        let before_positions: BTreeMap<u64, V3> = scope
            .iter()
            .filter_map(|v| self.model.vertices.get(v).map(|p| (*v, *p)))
            .collect();

        let lambda = ask.strength.clamp(0.0, 0.5);
        let mu = taubin_mu(lambda);
        let sigma = ask.crease_angle_deg.to_radians().max(0.15);
        let inv_two_sigma_sq = 1.0 / (2.0 * sigma * sigma);

        for _ in 0..ask.steps {
            bilateral_taubin_step(self, &topo, &features, lambda, mu, inv_two_sigma_sq);
        }

        let after_face_normals = compute_face_normals(self, &topo.relevant_faces, &self.model.vertices);
        let after_roughness_p95 = measure_roughness_p95(
            &measure_verts,
            &features.feature_edges,
            &topo.neighbours,
            &topo.edge_faces,
            &after_face_normals,
        );
        let moved = before_positions
            .iter()
            .filter(|(v, old_p)| {
                self.model
                    .vertices
                    .get(v)
                    .is_some_and(|new_p| length(sub(*new_p, **old_p)) > 1e-12)
            })
            .count();

        Ok(PolishReport {
            moved,
            feature_edges: features.feature_edges.len(),
            feature_vertices: features.feature_vertices,
            before_roughness_p95,
            after_roughness_p95,
        })
    }
}
