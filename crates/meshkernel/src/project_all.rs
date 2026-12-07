//! Re-project a low-poly cage (whole mesh or named part) onto a high-poly
//! target sculpt using a deterministic triangle AABB BVH, preserving all
//! source topology, UVs, seam rings, parts, bones, and skin weights.

use std::collections::{BTreeMap, BTreeSet};

use genos_meshcheck::topology;

use crate::bvh::{triangles_from_faces, Aabb, RayHit, TriBvh};
use crate::deform_ops::along_surface;
use crate::vec3::{add, centroid, dot, length, lerp, newell, scale, sub, unit, V3};
use crate::Mesh;

/// Options for [`Mesh::project_all`].
#[derive(Clone, Debug)]
pub struct ProjectAsk {
    /// Source part to project; whole mesh when `None`.
    pub part: Option<String>,
    /// Target part name inside the target mesh; whole target mesh when `None`.
    pub target_part: Option<String>,
    /// Maximum projection search distance; auto-scaled from source bounds when `None`.
    pub max_distance: Option<f64>,
    /// Pin open mesh boundaries, part borders, and part-seam rings.
    pub pin_boundary: bool,
    /// Named `part_seams` rings to keep locked regardless of `pin_boundary`.
    pub keep_rings: Vec<String>,
    /// Tangential relaxation + re-projection passes after the initial projection.
    pub relax_steps: usize,
    /// Step weight for each tangential relaxation pass (`0..=1`).
    pub relax_strength: f64,
}

impl Default for ProjectAsk {
    fn default() -> Self {
        Self {
            part: None,
            target_part: None,
            max_distance: None,
            pin_boundary: true,
            keep_rings: Vec::new(),
            relax_steps: 2,
            relax_strength: 0.45,
        }
    }
}

/// Observability report returned by [`Mesh::project_all`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectReport {
    pub projected: usize,
    pub skipped_masked: usize,
    pub skipped_pinned: usize,
    pub mean_distance: f64,
    pub p95_distance: f64,
    pub max_distance: f64,
    pub before_mean_distance: f64,
    pub before_p95_distance: f64,
    pub after_mean_distance: f64,
    pub after_p95_distance: f64,
    pub folds: usize,
    pub boundary_loops: usize,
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

fn mean_of(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let count = f64::from(u32::try_from(values.len()).unwrap_or(u32::MAX));
    values.iter().sum::<f64>() / count
}

fn choose_ray_hit(out_hit: Option<RayHit>, in_hit: Option<RayHit>, normal: V3) -> Option<RayHit> {
    let out_good = out_hit.filter(|h| dot(h.normal, normal) >= 0.0);
    let in_good = in_hit.filter(|h| dot(h.normal, normal) >= 0.0);
    match (out_good, in_good) {
        (Some(a), Some(b)) => Some(if a.t <= b.t { a } else { b }),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn project_point(p: V3, normal: Option<V3>, bvh: &TriBvh, max_dist: f64) -> Option<V3> {
    if let Some(n) = normal {
        let out_hit = bvh.ray_hit(p, n, max_dist);
        let in_hit = bvh.ray_hit(p, scale(n, -1.0), max_dist);
        if let Some(hit) = choose_ray_hit(out_hit, in_hit, n) {
            if let Some(near) = bvh.closest_point(p, hit.t * 0.5) {
                return Some(near.point);
            }
            return Some(hit.point);
        }
        if let Some(near) = bvh.closest_point(p, max_dist) {
            return Some(near.point);
        }
        return match (out_hit, in_hit) {
            (Some(a), Some(b)) => Some(if a.t <= b.t { a.point } else { b.point }),
            (Some(a), None) => Some(a.point),
            (None, Some(b)) => Some(b.point),
            (None, None) => None,
        };
    }
    bvh.closest_point(p, max_dist).map(|h| h.point)
}

fn face_normal(mesh: &Mesh, face_id: u64) -> Option<V3> {
    let corners = mesh.model.faces.get(&face_id)?;
    let pts: Vec<V3> = corners
        .iter()
        .filter_map(|v| mesh.model.vertices.get(v).copied())
        .collect();
    if pts.len() < 3 {
        return None;
    }
    unit(newell(&pts))
}

fn validate_project_ask(ask: &ProjectAsk) -> Result<(), String> {
    if let Some(d) = ask.max_distance {
        if !(d.is_finite() && d > 0.0) {
            return Err("max_distance must be above 0".into());
        }
    }
    if !(ask.relax_strength.is_finite() && (0.0..=1.0).contains(&ask.relax_strength)) {
        return Err("relax_strength must be between 0 and 1".into());
    }
    if ask.relax_steps > 64 {
        return Err("relax_steps must be at most 64".into());
    }
    Ok(())
}

fn surface_distances(mesh: &Mesh, active: &[(u64, f64)], bvh: &TriBvh) -> Vec<f64> {
    active
        .iter()
        .filter_map(|(v, _)| {
            let p = mesh.model.vertices.get(v)?;
            bvh.closest_point(*p, f64::INFINITY).map(|h| h.dist)
        })
        .collect()
}

impl Mesh {
    /// Re-project vertices of `self` (whole mesh or `ask.part`) onto `target`
    /// (whole target or `ask.target_part`).
    ///
    /// # Errors
    /// Unknown part or seam name, invalid parameter ranges, or empty source/target.
    pub fn project_all(&mut self, target: &Self, ask: &ProjectAsk) -> Result<ProjectReport, String> {
        let target_faces: Vec<u64> = match &ask.target_part {
            Some(name) => target.part_faces(name)?,
            None => target.model.faces.keys().copied().collect(),
        };
        let target_tris = triangles_from_faces(target, &target_faces, &target.model.vertices);
        if target_tris.is_empty() {
            return Err("project_all target has no faces".into());
        }
        let bvh = TriBvh::build(target_tris);
        self.project_onto_bvh(&bvh, ask, None)
    }

    /// Re-project vertices of `self` onto `ask.target_part` inside the same document.
    ///
    /// # Errors
    /// Missing `target_part`, unknown part or seam, or empty source/target.
    pub fn project_all_self(&mut self, ask: &ProjectAsk) -> Result<ProjectReport, String> {
        let target_name = ask
            .target_part
            .as_deref()
            .ok_or("project_all within the same document needs target_part")?;
        if ask.part.as_deref() == Some(target_name) {
            return Err("source part and target_part must be different".into());
        }
        let target_verts = self.part_vertices(target_name, true)?;
        let target_faces = self.part_faces(target_name)?;
        let target_tris = triangles_from_faces(self, &target_faces, &self.model.vertices);
        if target_tris.is_empty() {
            return Err(format!("target part {target_name} has no faces"));
        }
        let bvh = TriBvh::build(target_tris);
        self.project_onto_bvh(&bvh, ask, Some(&target_verts))
    }

    fn project_onto_bvh(
        &mut self,
        bvh: &TriBvh,
        ask: &ProjectAsk,
        exclude_verts: Option<&BTreeSet<u64>>,
    ) -> Result<ProjectReport, String> {
        validate_project_ask(ask)?;
        let mut source_verts: BTreeSet<u64> = match &ask.part {
            Some(name) => self.part_vertices(name, true)?,
            None => self.model.vertices.keys().copied().collect(),
        };
        if let Some(excluded) = exclude_verts {
            source_verts.retain(|v| !excluded.contains(v));
        }
        if source_verts.is_empty() {
            return Err("project_all source has no vertices".into());
        }

        let pinned = self.collect_pinned(&source_verts, ask)?;
        let mut bounds = Aabb::empty();
        for v in &source_verts {
            if let Some(&p) = self.model.vertices.get(v) {
                bounds.expand_point(p);
            }
        }
        let max_dist = ask
            .max_distance
            .unwrap_or_else(|| 0.5 * length(sub(bounds.max, bounds.min)).max(1e-3));

        let (mut skipped_pinned, mut skipped_masked) = (0_usize, 0_usize);
        let mut active: Vec<(u64, f64)> = Vec::new();
        for &v in &source_verts {
            if pinned.contains(&v) {
                skipped_pinned += 1;
            } else {
                let freedom = self.freedom(v);
                if freedom <= 1e-12 {
                    skipped_masked += 1;
                } else {
                    active.push((v, freedom));
                }
            }
        }

        let before_dists = surface_distances(self, &active, bvh);
        let initial_positions: BTreeMap<u64, V3> = active
            .iter()
            .filter_map(|(v, _)| self.model.vertices.get(v).map(|p| (*v, *p)))
            .collect();
        let projected_ids = self.apply_initial_projection(bvh, &source_verts, &active, max_dist);

        if ask.relax_steps > 0 && ask.relax_strength > 0.0 && !projected_ids.is_empty() {
            self.relax_on_surface(
                bvh,
                &source_verts,
                &active,
                &projected_ids,
                ask.relax_steps,
                ask.relax_strength,
                max_dist,
            );
        }

        let move_dists: Vec<f64> = projected_ids
            .iter()
            .filter_map(|v| {
                let old_p = initial_positions.get(v)?;
                let new_p = self.model.vertices.get(v)?;
                Some(length(sub(*new_p, *old_p)))
            })
            .collect();
        let after_dists = surface_distances(self, &active, bvh);
        let folds = self.junk_report(&source_verts, 5.0, 100.0, 0, true)?.folds;
        let boundary_loops = topology::check(&self.model).boundary_loops;

        Ok(ProjectReport {
            projected: projected_ids.len(),
            skipped_masked,
            skipped_pinned,
            mean_distance: mean_of(&move_dists),
            p95_distance: percentile_95(&move_dists),
            max_distance: move_dists.iter().copied().fold(0.0, f64::max),
            before_mean_distance: mean_of(&before_dists),
            before_p95_distance: percentile_95(&before_dists),
            after_mean_distance: mean_of(&after_dists),
            after_p95_distance: percentile_95(&after_dists),
            folds,
            boundary_loops,
        })
    }

    fn apply_initial_projection(
        &mut self,
        bvh: &TriBvh,
        source_verts: &BTreeSet<u64>,
        active: &[(u64, f64)],
        max_dist: f64,
    ) -> BTreeSet<u64> {
        let normals = self.normals_at(source_verts);
        let mut projected_ids = BTreeSet::new();
        let mut updates: Vec<(u64, V3)> = Vec::with_capacity(active.len());
        for &(v, freedom) in active {
            let Some(&p) = self.model.vertices.get(&v) else { continue };
            if let Some(hit_p) = project_point(p, normals.get(&v).copied(), bvh, max_dist) {
                updates.push((v, lerp(p, hit_p, freedom)));
                projected_ids.insert(v);
            }
        }
        for (v, new_p) in updates {
            self.model.vertices.insert(v, new_p);
        }
        projected_ids
    }

    fn collect_pinned(&self, source_verts: &BTreeSet<u64>, ask: &ProjectAsk) -> Result<BTreeSet<u64>, String> {
        let mut pinned = BTreeSet::new();
        for name in &ask.keep_rings {
            let seam = self
                .part_seams
                .get(name)
                .ok_or_else(|| format!("{name} is not a seam"))?;
            pinned.extend(seam.ring.iter().copied());
        }
        if !ask.pin_boundary {
            return Ok(pinned);
        }
        for seam in self.part_seams.values() {
            pinned.extend(seam.ring.iter().copied());
        }
        let mut edge_faces: BTreeMap<[u64; 2], Vec<bool>> = BTreeMap::new();
        for corners in self.model.faces.values() {
            let in_source = !corners.is_empty() && corners.iter().all(|v| source_verts.contains(v));
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                let edge = if a < b { [a, b] } else { [b, a] };
                edge_faces.entry(edge).or_default().push(in_source);
            }
        }
        for (edge, flags) in edge_faces {
            let is_open = flags.len() != 2;
            let is_part_border = flags.iter().any(|&f| f) && flags.iter().any(|&f| !f);
            if is_open || is_part_border {
                pinned.insert(edge[0]);
                pinned.insert(edge[1]);
            }
        }
        Ok(pinned)
    }

    #[allow(clippy::too_many_arguments, reason = "internal relaxation loop")]
    fn relax_on_surface(
        &mut self,
        bvh: &TriBvh,
        source_verts: &BTreeSet<u64>,
        active: &[(u64, f64)],
        projected_ids: &BTreeSet<u64>,
        steps: usize,
        strength: f64,
        max_dist: f64,
    ) {
        let mut neighbours: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        let mut vert_faces: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for (&fid, corners) in &self.model.faces {
            if !corners.iter().any(|v| source_verts.contains(v)) {
                continue;
            }
            for (i, &a) in corners.iter().enumerate() {
                let b = corners[(i + 1) % corners.len()];
                neighbours.entry(a).or_default().insert(b);
                neighbours.entry(b).or_default().insert(a);
                vert_faces.entry(a).or_default().push(fid);
            }
        }
        for _ in 0..steps {
            let normals = self.normals_at(source_verts);
            let mut proposed: Vec<(u64, V3)> = Vec::with_capacity(projected_ids.len());
            for &(v, freedom) in active {
                if !projected_ids.contains(&v) {
                    continue;
                }
                let Some(&p) = self.model.vertices.get(&v) else { continue };
                let Some(n) = normals.get(&v).copied() else { continue };
                let near: Vec<V3> = neighbours
                    .get(&v)
                    .into_iter()
                    .flatten()
                    .filter_map(|u| self.model.vertices.get(u).copied())
                    .collect();
                if near.is_empty() {
                    continue;
                }
                let mean = centroid(&near);
                let tang = along_surface(sub(mean, p), n);
                let cand = add(p, scale(tang, strength * freedom));
                if let Some(reproj) = project_point(cand, Some(n), bvh, max_dist) {
                    proposed.push((v, reproj));
                }
            }
            for (v, cand) in proposed {
                let Some(&old_p) = self.model.vertices.get(&v) else { continue };
                let faces = vert_faces.get(&v).map_or(&[][..], Vec::as_slice);
                let old_normals: Vec<Option<V3>> = faces.iter().map(|&f| face_normal(self, f)).collect();
                self.model.vertices.insert(v, cand);
                let flipped = faces.iter().zip(&old_normals).any(|(&f, old_n)| {
                    let Some(before_n) = *old_n else { return false };
                    match face_normal(self, f) {
                        Some(after_n) => dot(before_n, after_n) <= 0.1,
                        None => true,
                    }
                });
                if flipped {
                    self.model.vertices.insert(v, old_p);
                }
            }
        }
    }
}
