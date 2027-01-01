//! Self-verification of a mesh: compact numbers that name the failure.
//!
//! An agent that edits a mesh asks these checks what is wrong and where, in
//! ids it can act on. Every check reports what it covered, and a failure is
//! a short sentence with a number. A mesh with no failures has nothing the
//! checks know how to see; the pictures (fixed views, bone overlay, weight
//! heatmaps) are a separate layer on the engine's renderer. The record is
//! `docs/systems/mesh-checks.md`.

pub mod budget;
pub mod evaluate;
pub mod fit;
mod json;
pub mod model;
pub mod nanite;
mod nanite_geom;
pub mod skin;
pub mod topology;
pub mod uv;

use genos_json::{array, bool as json_bool, object, string, Value};

pub use evaluate::{evaluate, project, ClothingPair, Evaluation, Mask};
pub use model::{load, parse, Model};
pub use nanite::AssetRole;

/// What to grade against.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Level 0 triangle budget.
    pub triangle_budget: Option<usize>,
    /// Side of the square texture in pixels, for texel density.
    pub texture_size: Option<f64>,
    /// UV stretch p95 limit.
    pub uv_stretch_limit: f64,
    /// Largest texel density ratio between faces.
    pub density_ratio_limit: f64,
    /// Edge length change that counts as stretch in a stress pose.
    pub pose_stretch_limit: f64,
    /// Posed volume over rest volume; below this is a failure.
    pub pose_volume_limit: f64,
    /// Rest joint radius over posed radius after a 180-degree twist; above this is a failure.
    pub pose_twist_limit: f64,
    /// Share of a bone segment that may sit outside the mesh, 0 to 1.
    pub fit_outside_fraction: f64,
    /// Max distance a bone may sit outside the mesh; `None` uses 2% of the bounding diagonal.
    pub fit_outside_distance: Option<f64>,
    /// Centroid offset as a fraction of the local cross-section radius.
    pub fit_centroid_ratio: f64,
    /// Median edge over bounding diagonal; above this, evaluate calls the surface crude.
    pub detail_edge_ratio: f64,
    /// Front-view reference mask for the silhouette score. `None` leaves it unchecked.
    pub silhouette: Option<evaluate::Mask>,
    pub silhouette_iou_limit: f64,
    /// Inner and outer vertex sets for clothing poke-through. `None` leaves it unchecked.
    pub clothing: Option<evaluate::ClothingPair>,
    /// Vertices of the face or head. `None` leaves the face score unchecked.
    pub face_vertices: Option<Vec<u64>>,
    /// Run UE5 Nanite readiness checks (7 preparation rules + foliage checks).
    pub nanite: bool,
    /// Asset role for Nanite density and modularity checks.
    pub asset_role: nanite::AssetRole,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            triangle_budget: None,
            texture_size: None,
            uv_stretch_limit: 2.0,
            density_ratio_limit: 3.0,
            pose_stretch_limit: 1.5,
            pose_volume_limit: 0.5,
            pose_twist_limit: 2.0,
            fit_outside_fraction: 0.05,
            fit_outside_distance: None,
            fit_centroid_ratio: 0.5,
            detail_edge_ratio: 0.25,
            silhouette: None,
            silhouette_iou_limit: 0.8,
            clothing: None,
            face_vertices: None,
            nanite: false,
            asset_role: nanite::AssetRole::Prop,
        }
    }
}

/// All the checks on one mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub topology: topology::Topology,
    pub uv: uv::Uv,
    pub skin: skin::Skin,
    pub pose: skin::Pose,
    pub fit: fit::Fit,
    pub budget: budget::Budget,
    pub nanite: Option<nanite::Nanite>,
    /// Every failure, each starting with the check that found it.
    pub failures: Vec<String>,
}

/// Run every check.
#[must_use]
pub fn run(model: &Model, options: &Options) -> Report {
    let topology = topology::check(model);
    let uv = uv::check(model, options.texture_size);
    let skin = skin::check(model);
    let pose = skin::stress_limits(
        model,
        options.pose_stretch_limit,
        options.pose_volume_limit,
        options.pose_twist_limit,
    );
    let fit = fit::check(
        model,
        options.fit_outside_fraction,
        options.fit_outside_distance,
        options.fit_centroid_ratio,
    );
    let budget = budget::check(model, options.triangle_budget);
    let nanite = options
        .nanite
        .then(|| nanite::check(model, options.asset_role, options.uv_stretch_limit));
    let mut failures = Vec::new();
    let mut gather = |check: &str, list: Vec<String>| {
        failures.extend(list.into_iter().map(|f| format!("{check}: {f}")));
    };
    gather("topology", topology.failures());
    gather(
        "uv",
        uv.failures(options.uv_stretch_limit, options.density_ratio_limit),
    );
    gather("skin", skin.failures());
    gather("pose", pose.failures());
    gather("fit", fit.failures());
    gather("budget", budget.failures());
    if let Some(n) = &nanite {
        gather("nanite", n.failures());
    }
    Report {
        topology,
        uv,
        skin,
        pose,
        fit,
        budget,
        nanite,
        failures,
    }
}

impl Report {
    /// The report as JSON.
    #[must_use]
    pub fn to_json(&self) -> Value {
        object([
            ("ok", json_bool(self.failures.is_empty())),
            (
                "failures",
                array(self.failures.iter().map(|f| string(f.clone())).collect()),
            ),
            ("topology", json::topology(&self.topology)),
            ("uv", json::uv(&self.uv)),
            ("skin", json::skin(&self.skin)),
            ("pose", json::pose(&self.pose)),
            ("fit", json::fit(&self.fit)),
            ("budget", json::budget(&self.budget)),
            (
                "nanite",
                self.nanite.as_ref().map_or(Value::Null, json::nanite),
            ),
        ])
    }

    /// One line per check, then each failure.
    #[must_use]
    pub fn summary(&self) -> String {
        let (t, u, s, p) = (&self.topology, &self.uv, &self.skin, &self.pose);
        let mut lines = vec![
            format!(
                "topology: {} vertices, {} faces, {} triangles, {} boundary loops, {} non-manifold edges, {} inconsistent winding",
                t.vertices, t.faces, t.triangles, t.boundary_loops, t.non_manifold_edges.len(), t.inconsistent_winding.len()
            ),
            if u.unmapped {
                "uv: none (not mapped)".to_owned()
            } else {
                format!(
                    "uv: {} mapped, {} incomplete, stretch mean {:.2} p95 {:.2}, {} mirrored, {} outside 0..1",
                    u.mapped_faces, u.incomplete_faces.len(), u.stretch_mean, u.stretch_p95, u.mirrored_faces, u.out_of_range_faces
                )
            },
            format!(
                "skin: {} bones, {} weighted, {} unweighted, {} nearest-bone mismatches, {} unused bones",
                s.bones, s.weighted_vertices, s.unweighted_vertices.len(), s.mismatches.len(), s.unused_bones.len()
            ),
            format!(
                "pose: {} stress poses, worst edge {:.2}x, {} edges over {:.2}x, volume {:.2}x, candy-wrapper {:.2}x",
                p.poses,
                p.worst_ratio(),
                p.edges_over_limit,
                p.limit,
                p.worst_volume.as_ref().map_or(1.0, |v| v.ratio),
                p.worst_twist.as_ref().map_or(1.0, |t| t.ratio)
            ),
            format!(
                "fit: {} bones, worst {:.0}% outside, {}",
                self.fit.bones.len(),
                self.fit.bones.iter().map(|b| b.outside_fraction).fold(0.0, f64::max) * 100.0,
                if self.fit.closed { "mesh is closed" } else { "mesh is not closed" }
            ),
        ];
        for level in &self.budget.levels {
            lines.push(format!(
                "budget: LOD{} {} triangles in {} objects",
                level.lod, level.triangles, level.objects
            ));
        }
        if let Some(n) = &self.nanite {
            lines.push(format!(
                "nanite ({}): {} tris (~{} clusters, {:.0} tris/m^2), diag {:.2} m, {} slivers, {} overlaps, collision {} shapes",
                n.role,
                n.render_triangles,
                n.estimated_clusters,
                n.triangles_per_m2,
                n.bounds_diagonal_m,
                n.sliver_faces.len(),
                n.overlapping_faces.len(),
                n.collision_shapes,
            ));
            if let Some(f) = &n.foliage {
                lines.push(format!(
                    "nanite-foliage: {} alpha-card faces, {} assembly parts, skeleton {}, assembly_ready {}",
                    f.alpha_card_faces.len(),
                    f.assembly_parts,
                    if f.has_skeleton { "yes" } else { "no" },
                    if f.assembly_ready { "yes" } else { "no" },
                ));
            }
        }
        if self.failures.is_empty() {
            lines.push("ok".into());
        }
        lines.extend(self.failures.iter().map(|f| format!("FAIL {f}")));
        lines.join("\n")
    }
}
