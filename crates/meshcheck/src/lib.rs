//! Self-verification of a mesh: compact numbers that name the failure.
//!
//! An agent that edits a mesh asks these checks what is wrong and where, in
//! ids it can act on. Every check reports what it covered, and a failure is
//! a short sentence with a number. A mesh with no failures has nothing the
//! checks know how to see; the pictures (fixed views, bone overlay, weight
//! heatmaps) are a separate layer on the engine's renderer. The record is
//! `docs/systems/mesh-checks.md`.

pub mod budget;
mod json;
pub mod model;
pub mod skin;
pub mod topology;
pub mod uv;

use genos_json::{array, bool as json_bool, object, string, Value};

pub use model::{load, parse, Model};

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
}

impl Default for Options {
    fn default() -> Self {
        Self {
            triangle_budget: None,
            texture_size: None,
            uv_stretch_limit: 2.0,
            density_ratio_limit: 3.0,
            pose_stretch_limit: 1.5,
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
    pub budget: budget::Budget,
    /// Every failure, each starting with the check that found it.
    pub failures: Vec<String>,
}

/// Run every check.
#[must_use]
pub fn run(model: &Model, options: &Options) -> Report {
    let topology = topology::check(model);
    let uv = uv::check(model, options.texture_size);
    let skin = skin::check(model);
    let pose = skin::stress(model, options.pose_stretch_limit);
    let budget = budget::check(model, options.triangle_budget);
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
    gather("budget", budget.failures());
    Report {
        topology,
        uv,
        skin,
        pose,
        budget,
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
            ("budget", json::budget(&self.budget)),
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
            format!("pose: {} stress poses, worst edge {:.2}x, {} edges over {:.2}x", p.poses, p.worst_ratio(), p.edges_over_limit, p.limit),
        ];
        for level in &self.budget.levels {
            lines.push(format!(
                "budget: LOD{} {} triangles in {} objects",
                level.lod, level.triangles, level.objects
            ));
        }
        if self.failures.is_empty() {
            lines.push("ok".into());
        }
        lines.extend(self.failures.iter().map(|f| format!("FAIL {f}")));
        lines.join("\n")
    }
}
