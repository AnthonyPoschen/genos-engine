//! UE5 Nanite readiness checks: the 7 Essential Model Preparation Rules plus
//! UE 5.7 Nanite Foliage checks.
//!
//! Every rule reports compact metrics and offending face or part IDs so an
//! agent can turn a failure directly into a targeted mesh edit.

use std::fmt;
use std::str::FromStr;

use crate::model::{count, Model};
use crate::nanite_geom::{
    check_foliage, check_part_extents, check_render_uvs, find_overlapping_faces, measure_bounds,
    measure_triangles, partition_geometry,
};

/// Cluster size used to estimate leaf cluster counts (64 triangles per cluster).
pub const CLUSTER_TRIANGLES: usize = 64;
/// Aspect ratio (longest edge / shortest altitude) above which a triangle is a sliver.
pub const SLIVER_ASPECT_LIMIT: f64 = 20.0;
/// Minimum interior angle in degrees below which a triangle is a sliver.
pub const SLIVER_MIN_ANGLE_DEG: f64 = 3.0;
/// Centroid distance tolerance in metres for coplanar/overlapping face detection.
pub const OVERLAP_CENTROID_TOL_M: f64 = 1e-3;
/// Minimum absolute normal dot product for coplanar/overlapping face detection.
pub const OVERLAP_NORMAL_DOT_MIN: f64 = 0.995;
/// Minimum real-world bounding diagonal in metres.
pub const MIN_SCALE_DIAGONAL_M: f64 = 0.01;
/// Maximum real-world bounding diagonal in metres.
pub const MAX_SCALE_DIAGONAL_M: f64 = 500.0;
/// Render triangle count above which a decoupled collision proxy is required,
/// and maximum triangle count allowed for that proxy.
pub const COLLISION_PROXY_TRIANGLE_LIMIT: usize = 256;
/// Minimum flat isolated 2-triangle quad area in square metres flagged as an alpha card.
pub const ALPHA_CARD_MIN_AREA_M2: f64 = 0.02;

pub(crate) const ZERO_AREA_EPS: f64 = 1e-12;

/// Asset category that sets Nanite density and modular part limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AssetRole {
    Hero,
    #[default]
    Prop,
    Architecture,
    Foliage,
}

impl AssetRole {
    /// Canonical lowercase CLI/JSON name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hero => "hero",
            Self::Prop => "prop",
            Self::Architecture => "architecture",
            Self::Foliage => "foliage",
        }
    }

    /// Maximum triangles per square metre for this role.
    #[must_use]
    pub const fn max_triangles_per_m2(self) -> f64 {
        match self {
            Self::Hero => 500_000.0,
            Self::Prop => 50_000.0,
            Self::Architecture => 25_000.0,
            Self::Foliage => 100_000.0,
        }
    }

    /// Maximum single-part bounding diagonal in metres before modular splitting is required.
    #[must_use]
    pub const fn max_part_diagonal_m(self) -> f64 {
        match self {
            Self::Hero | Self::Prop | Self::Architecture => 16.0,
            Self::Foliage => 32.0,
        }
    }
}

impl fmt::Display for AssetRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AssetRole {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "hero" => Ok(Self::Hero),
            "prop" => Ok(Self::Prop),
            "architecture" => Ok(Self::Architecture),
            "foliage" => Ok(Self::Foliage),
            other => Err(format!(
                "unknown asset role '{other}' (expected hero, prop, architecture, or foliage)"
            )),
        }
    }
}

/// One sliver face measurement.
#[derive(Clone, Debug, PartialEq)]
pub struct SliverFace {
    pub face: u64,
    pub aspect_ratio: f64,
    pub min_angle_deg: f64,
}

/// One part whose bounding diagonal exceeds the role limit.
#[derive(Clone, Debug, PartialEq)]
pub struct OversizedPart {
    pub name: String,
    pub diagonal_m: f64,
}

/// UE 5.7 Nanite Foliage readiness findings (populated when `role == AssetRole::Foliage`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoliageReport {
    /// Face IDs belonging to isolated flat low-poly quads likely authored as alpha cards.
    pub alpha_card_faces: Vec<u64>,
    /// Number of distinct render parts available for Nanite Assembly instancing.
    pub assembly_parts: usize,
    /// Whether the asset has skeletal bones for GPU skeletal wind instead of WPO.
    pub has_skeleton: bool,
    /// Whether the asset has multiple reusable assembly parts (`assembly_parts >= 2`).
    pub assembly_ready: bool,
}

/// Complete Nanite readiness report covering all 7 rules plus optional foliage checks.
#[derive(Clone, Debug, PartialEq)]
pub struct Nanite {
    pub role: AssetRole,
    // Rule 1: Density tier
    pub render_triangles: usize,
    pub estimated_clusters: usize,
    pub surface_area_m2: f64,
    pub triangles_per_m2: f64,
    pub density_limit_per_m2: f64,
    pub degenerate_area: bool,
    // Rule 2: Sliver triangles
    pub worst_aspect_ratio: f64,
    pub min_angle_deg: f64,
    pub sliver_faces: Vec<SliverFace>,
    // Rule 3: Overlapping / hidden coplanar faces
    pub overlapping_faces: Vec<[u64; 2]>,
    // Rule 4: Real-world scale
    pub bounds_diagonal_m: f64,
    pub non_finite_bounds: bool,
    // Rule 5: Modular part extent
    pub max_part_diagonal_m: f64,
    pub part_diagonal_limit_m: f64,
    pub oversized_parts: Vec<OversizedPart>,
    // Rule 6: UVs & Lerp UVs
    pub uv_unmapped: bool,
    pub uv_incomplete_faces: Vec<u64>,
    pub uv_degenerate_faces: Vec<u64>,
    pub uv_stretch_p95: f64,
    pub uv_stretch_limit: f64,
    // Rule 7: Decoupled collision
    pub collision_shapes: usize,
    pub collision_proxy_triangles: usize,
    // Foliage (when role == AssetRole::Foliage)
    pub foliage: Option<FoliageReport>,
}

/// Run all 7 Nanite preparation rules (and foliage checks when `role == AssetRole::Foliage`).
#[must_use]
pub fn check(model: &Model, role: AssetRole, uv_stretch_limit: f64) -> Nanite {
    let split = partition_geometry(model);
    let (surface_area_m2, worst_aspect_ratio, min_angle_deg, sliver_faces) =
        measure_triangles(model, &split.render_faces);
    let triangles_per_m2 = if surface_area_m2 > ZERO_AREA_EPS {
        count(split.render_triangles) / surface_area_m2
    } else {
        0.0
    };
    let degenerate_area = split.render_triangles == 0 || surface_area_m2 <= ZERO_AREA_EPS;
    let overlapping_faces = find_overlapping_faces(model, &split.render_faces);
    let (bounds_diagonal_m, non_finite_bounds) = measure_bounds(model, &split.render_vertices);
    let part_diagonal_limit_m = role.max_part_diagonal_m();
    let (max_part_diagonal_m, oversized_parts) =
        check_part_extents(model, bounds_diagonal_m, part_diagonal_limit_m);
    let uv_report = check_render_uvs(model, &split.render_faces, split.has_collision_faces);
    let foliage = (role == AssetRole::Foliage)
        .then(|| check_foliage(model, &split.render_faces, split.render_triangles));

    Nanite {
        role,
        render_triangles: split.render_triangles,
        estimated_clusters: split.render_triangles.div_ceil(CLUSTER_TRIANGLES),
        surface_area_m2,
        triangles_per_m2,
        density_limit_per_m2: role.max_triangles_per_m2(),
        degenerate_area,
        worst_aspect_ratio,
        min_angle_deg,
        sliver_faces,
        overlapping_faces,
        bounds_diagonal_m,
        non_finite_bounds,
        max_part_diagonal_m,
        part_diagonal_limit_m,
        oversized_parts,
        uv_unmapped: uv_report.unmapped,
        uv_incomplete_faces: uv_report.incomplete_faces,
        uv_degenerate_faces: uv_report.degenerate_faces,
        uv_stretch_p95: uv_report.stretch_p95,
        uv_stretch_limit,
        collision_shapes: split.collision_shapes,
        collision_proxy_triangles: split.collision_proxy_triangles,
        foliage,
    }
}

impl Nanite {
    /// Compact per-rule failures, empty when the mesh is Nanite-ready.
    #[must_use]
    pub fn failures(&self) -> Vec<String> {
        let mut out = Vec::new();
        // Rule 1: Density tier
        if self.degenerate_area {
            out.push("rule 1 (density): mesh has zero surface area (empty or degenerate)".into());
        } else if self.triangles_per_m2 > self.density_limit_per_m2 {
            out.push(format!(
                "rule 1 (density): {:.0} tris/m^2 exceeds {} limit of {:.0} tris/m^2 ({} tris, ~{} clusters)",
                self.triangles_per_m2,
                self.role,
                self.density_limit_per_m2,
                self.render_triangles,
                self.estimated_clusters
            ));
        }
        // Rule 2: Sliver triangles
        if !self.sliver_faces.is_empty() {
            let sample: Vec<u64> = self.sliver_faces.iter().take(5).map(|s| s.face).collect();
            out.push(format!(
                "rule 2 (slivers): {} sliver face(s) (worst aspect {:.1} > {SLIVER_ASPECT_LIMIT:.1} or min angle {:.2} deg < {SLIVER_MIN_ANGLE_DEG:.1} deg; faces {sample:?})",
                self.sliver_faces.len(),
                self.worst_aspect_ratio,
                self.min_angle_deg
            ));
        }
        // Rule 3: Overlapping / hidden coplanar faces
        if !self.overlapping_faces.is_empty() {
            let sample: Vec<[u64; 2]> = self.overlapping_faces.iter().take(5).copied().collect();
            out.push(format!(
                "rule 3 (overlap): {} overlapping/coplanar face pair(s) (pairs {sample:?})",
                self.overlapping_faces.len()
            ));
        }
        // Rule 4: Real-world scale
        if self.non_finite_bounds {
            out.push("rule 4 (scale): mesh has non-finite vertex coordinates".into());
        } else if self.bounds_diagonal_m < MIN_SCALE_DIAGONAL_M {
            out.push(format!(
                "rule 4 (scale): bounding diagonal {:.4} m is below {MIN_SCALE_DIAGONAL_M:.2} m (check unit scale)",
                self.bounds_diagonal_m
            ));
        } else if self.bounds_diagonal_m > MAX_SCALE_DIAGONAL_M {
            out.push(format!(
                "rule 4 (scale): bounding diagonal {:.2} m exceeds {MAX_SCALE_DIAGONAL_M:.1} m (check unit scale)",
                self.bounds_diagonal_m
            ));
        }
        // Rule 5: Modular part extent
        if let Some(largest) = self.oversized_parts.first() {
            out.push(format!(
                "rule 5 (modularity): {} part(s) exceed {:.1} m diagonal (largest '{}' is {:.2} m); split into modular parts",
                self.oversized_parts.len(),
                self.part_diagonal_limit_m,
                largest.name,
                largest.diagonal_m
            ));
        }
        self.push_uv_and_collision_failures(&mut out);
        self.push_foliage_failures(&mut out);
        out
    }

    fn push_uv_and_collision_failures(&self, out: &mut Vec<String>) {
        // Rule 6: UVs & Lerp UVs
        if self.render_triangles > 0 && self.uv_unmapped {
            out.push(
                "rule 6 (uv): mesh has no UVs (required for Lerp UVs during cluster simplification)"
                    .into(),
            );
        } else {
            if !self.uv_incomplete_faces.is_empty() {
                out.push(format!(
                    "rule 6 (uv): {} face(s) missing complete UVs",
                    self.uv_incomplete_faces.len()
                ));
            }
            if !self.uv_degenerate_faces.is_empty() {
                out.push(format!(
                    "rule 6 (uv): {} face(s) have zero UV area",
                    self.uv_degenerate_faces.len()
                ));
            }
            if self.uv_stretch_p95 > self.uv_stretch_limit {
                out.push(format!(
                    "rule 6 (uv): UV stretch p95 {:.2} exceeds {:.2}",
                    self.uv_stretch_p95, self.uv_stretch_limit
                ));
            }
        }
        // Rule 7: Decoupled collision
        if self.render_triangles > COLLISION_PROXY_TRIANGLE_LIMIT {
            if self.collision_shapes == 0 {
                out.push(format!(
                    "rule 7 (collision): high-poly mesh ({} tris > {COLLISION_PROXY_TRIANGLE_LIMIT}) has no decoupled collision proxy",
                    self.render_triangles
                ));
            } else if self.collision_proxy_triangles > COLLISION_PROXY_TRIANGLE_LIMIT {
                out.push(format!(
                    "rule 7 (collision): collision proxy has {} tris (exceeds {COLLISION_PROXY_TRIANGLE_LIMIT}-tri limit)",
                    self.collision_proxy_triangles
                ));
            }
        }
    }

    fn push_foliage_failures(&self, out: &mut Vec<String>) {
        if let Some(foliage) = &self.foliage {
            if !foliage.alpha_card_faces.is_empty() {
                let sample: Vec<u64> = foliage.alpha_card_faces.iter().take(5).copied().collect();
                out.push(format!(
                    "foliage (alpha-cards): {} face(s) form isolated flat alpha-card quads (faces {sample:?}); author opaque leaf/needle geometry",
                    foliage.alpha_card_faces.len()
                ));
            }
            if !foliage.assembly_ready {
                out.push(format!(
                    "foliage (assembly): only {} render part(s); split into reusable assembly parts (trunk, branches, leaf clusters)",
                    foliage.assembly_parts
                ));
            }
        }
    }
}
