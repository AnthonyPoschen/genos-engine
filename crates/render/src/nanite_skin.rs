//! Phase 6 (`crates/render`): GPU-skinned cluster bounds + border-weight certification,
//! and Nanite Scope local pixels-per-degree magnification & narrow-frustum visibility pass.

use std::collections::BTreeMap;

use genos_load::BoundingSphere;
use genos_math::floor_i32;

use crate::reversed_z::perspective_reversed_z;

/// Conservative pose-expanded bounding sphere descriptor for a GPU-skinned cluster.
#[derive(Clone, Debug, PartialEq)]
pub struct SkinnedClusterBounds {
    pub rest_bounds: BoundingSphere,
    pub bone_indices: Vec<u16>,
    pub extra_margin: f32,
}

impl SkinnedClusterBounds {
    /// Build rest-pose sphere and unique influencing bone list from cluster vertices.
    #[must_use]
    pub fn from_cluster_vertices(
        positions: &[[f32; 3]],
        vertex_bones: &[[u16; 4]],
        vertex_weights: &[[f32; 4]],
    ) -> Self {
        let rest_bounds = bounding_sphere_from_points(positions);
        let mut bones = Vec::new();

        for (b, w) in vertex_bones.iter().zip(vertex_weights.iter()) {
            for slot in 0..4 {
                if w[slot] > 1.0e-5 && !bones.contains(&b[slot]) {
                    bones.push(b[slot]);
                }
            }
        }
        bones.sort_unstable();

        Self {
            rest_bounds,
            bone_indices: bones,
            extra_margin: 0.0,
        }
    }

    /// Compute a conservative world-space bounding sphere enclosing every possible convex
    /// linear-blend skinning pose across `self.bone_indices`.
    ///
    /// Because skinning weights are non-negative and sum to 1, any skinned vertex lies inside
    /// the convex hull of its transformed positions under each influencing bone matrix. Taking
    /// the union sphere over the 8 AABB corners of `rest_bounds` transformed by every
    /// influencing bone guarantees zero false-negative frustum or Hi-Z culls.
    #[must_use]
    pub fn expanded_sphere(&self, bone_matrices: &[[f32; 16]]) -> BoundingSphere {
        if self.bone_indices.is_empty() || bone_matrices.is_empty() {
            return BoundingSphere {
                center: self.rest_bounds.center,
                radius: self.rest_bounds.radius + self.extra_margin.max(0.0),
            };
        }

        let c = self.rest_bounds.center;
        let r = self.rest_bounds.radius;
        let mut samples = Vec::with_capacity(self.bone_indices.len().saturating_mul(8));

        for &bone_idx in &self.bone_indices {
            let Some(mat) = bone_matrices.get(usize::from(bone_idx)) else {
                continue;
            };
            for sx in [-1.0_f32, 1.0] {
                for sy in [-1.0_f32, 1.0] {
                    for sz in [-1.0_f32, 1.0] {
                        let corner = [c[0] + sx * r, c[1] + sy * r, c[2] + sz * r];
                        samples.push(transform_point(mat, corner));
                    }
                }
            }
        }

        if samples.is_empty() {
            return BoundingSphere {
                center: self.rest_bounds.center,
                radius: self.rest_bounds.radius + self.extra_margin.max(0.0),
            };
        }

        let mut sphere = bounding_sphere_from_points(&samples);
        sphere.radius += self.extra_margin.max(0.0);
        sphere
    }

    /// Compute a tight conservative bounding sphere for rigid (orthonormal rotation +
    /// translation) bone transforms such as dual-quaternion skinning. Avoids the `sqrt(3)`
    /// corner-box bloat so identity-pose skinned meshes keep their exact rest-pose sphere.
    #[must_use]
    pub fn expanded_sphere_rigid(
        &self,
        bone_matrices: &[[f32; 16]],
        extra_margin: f32,
    ) -> BoundingSphere {
        let margin = self.extra_margin.max(0.0) + extra_margin.max(0.0);
        if self.bone_indices.is_empty() || bone_matrices.is_empty() {
            return BoundingSphere {
                center: self.rest_bounds.center,
                radius: self.rest_bounds.radius + margin,
            };
        }

        let c = self.rest_bounds.center;
        let r = self.rest_bounds.radius;
        let mut centers = Vec::with_capacity(self.bone_indices.len());
        let mut has_out_of_range = false;
        for &bone_idx in &self.bone_indices {
            if let Some(mat) = bone_matrices.get(usize::from(bone_idx)) {
                centers.push(transform_point(mat, c));
            } else {
                has_out_of_range = true;
            }
        }
        if has_out_of_range {
            // Synthetic corrective joints (>= bone_count) can blend any real bone.
            centers.clear();
            for mat in bone_matrices {
                centers.push(transform_point(mat, c));
            }
        }
        if centers.is_empty() {
            return BoundingSphere {
                center: c,
                radius: r + margin,
            };
        }
        if centers.len() == 1 {
            return BoundingSphere {
                center: centers[0],
                radius: r + margin,
            };
        }
        let hull = bounding_sphere_from_points(&centers);
        BoundingSphere {
            center: hull.center,
            radius: hull.radius + r + margin,
        }
    }
}

/// Shared border vertex record comparing skinning weights across two adjacent clusters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedBorderVertex {
    pub vertex_id: u32,
    pub cluster_a: u32,
    pub cluster_b: u32,
    pub bones_a: [u16; 4],
    pub weights_a: [f32; 4],
    pub bones_b: [u16; 4],
    pub weights_b: [f32; 4],
}

/// Single shared border vertex whose bone weights diverge across adjacent clusters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BorderWeightMismatch {
    pub vertex_id: u32,
    pub cluster_a: u32,
    pub cluster_b: u32,
    pub max_weight_delta: f32,
}

/// Certification result for GPU-skinned cluster DAG rendering.
#[derive(Clone, Debug, PartialEq)]
pub enum SkinnedClusterCertification {
    /// All shared border vertices have matching bone weights within tolerance.
    Certified,
    /// Diverging border weights would crack under animation; fall back to discrete skinned LOD.
    DiscreteFallback {
        mismatches: Vec<BorderWeightMismatch>,
    },
}

impl SkinnedClusterCertification {
    /// Returns true when the rig is certified for GPU-skinned cluster rendering.
    #[must_use]
    pub const fn is_certified(&self) -> bool {
        matches!(self, Self::Certified)
    }
}

/// Verify that every shared border vertex preserves identical bone weights across adjacent
/// clusters. Any divergence above `tolerance` flags a mismatch and triggers discrete skinned
/// LOD fallback so animated silhouettes never crack.
#[must_use]
pub fn verify_border_weights(
    shared_borders: &[SharedBorderVertex],
    tolerance: f32,
) -> SkinnedClusterCertification {
    let tol = tolerance.abs();
    let mut mismatches = Vec::new();

    for border in shared_borders {
        let map_a = bone_weight_map(border.bones_a, border.weights_a);
        let map_b = bone_weight_map(border.bones_b, border.weights_b);

        let mut max_delta = 0.0_f32;
        for (&bone, &wa) in &map_a {
            let wb = map_b.get(&bone).copied().unwrap_or(0.0);
            max_delta = max_delta.max((wa - wb).abs());
        }
        for (&bone, &wb) in &map_b {
            if !map_a.contains_key(&bone) {
                max_delta = max_delta.max(wb.abs());
            }
        }

        if max_delta > tol {
            mismatches.push(BorderWeightMismatch {
                vertex_id: border.vertex_id,
                cluster_a: border.cluster_a,
                cluster_b: border.cluster_b,
                max_weight_delta: max_delta,
            });
        }
    }

    if mismatches.is_empty() {
        SkinnedClusterCertification::Certified
    } else {
        SkinnedClusterCertification::DiscreteFallback { mismatches }
    }
}

fn bone_weight_map(bones: [u16; 4], weights: [f32; 4]) -> BTreeMap<u16, f32> {
    let mut out: BTreeMap<u16, f32> = BTreeMap::new();
    for slot in 0..4 {
        let w = weights[slot];
        if w.abs() > 1.0e-6 {
            *out.entry(bones[slot]).or_insert(0.0) += w;
        }
    }
    out
}

/// Narrow-frustum scope visibility-buffer pass descriptor built by [`NaniteScopeView`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScopeVisPassDesc {
    pub view_proj: [f32; 16],
    pub narrow_fov_y_rad: f32,
    pub viewport_rect: [u32; 4],
    pub effective_ppd_scale: f32,
    pub lod_error_px: f32,
}

/// Phase 6 Nanite Scope view: computes local pixels-per-degree magnification inside the optic
/// cone and builds a narrow-frustum visibility-buffer pass so magnified targets pull finer DAG
/// clusters and streaming pages without refining the exterior mountain range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NaniteScopeView {
    pub center_uv: [f32; 2],
    pub radius_uv: f32,
    pub magnification: f32,
    pub base_fov_y_rad: f32,
    pub aspect: f32,
    pub near_plane: f32,
}

impl NaniteScopeView {
    /// Returns true if normalized screen coordinate `screen_pos` (`0..=1`) lies inside the
    /// scope cone.
    #[must_use]
    pub fn contains_screen_pos(&self, screen_pos: [f32; 2]) -> bool {
        let dx = screen_pos[0] - self.center_uv[0];
        let dy = screen_pos[1] - self.center_uv[1];
        let r = self.radius_uv.max(0.0);
        dx * dx + dy * dy <= r * r
    }

    /// Compute the local projected-error scale at `screen_pos`: magnified inside the scope
    /// cone, `1x` (`base_proj_scale`) outside.
    #[must_use]
    pub fn local_proj_scale(&self, screen_pos: [f32; 2], base_proj_scale: f32) -> f32 {
        local_proj_scale(
            screen_pos,
            self.center_uv,
            self.radius_uv,
            base_proj_scale,
            self.magnification,
        )
    }

    /// Build a narrow-frustum reversed-Z visibility-buffer pass descriptor covering only the
    /// scope cone.
    #[must_use]
    pub fn build_scope_vis_pass(
        &self,
        view: &[f32; 16],
        full_width: u32,
        full_height: u32,
        lod_error_px: f32,
    ) -> ScopeVisPassDesc {
        let mag = self.magnification.max(1.0);
        let narrow_tan = (self.base_fov_y_rad * 0.5).tan() / mag;
        let narrow_fov_y_rad = 2.0 * narrow_tan.atan();
        let proj = perspective_reversed_z(narrow_fov_y_rad, self.aspect.max(1.0e-3), self.near_plane);
        let view_proj = mul_mat4(&proj, view);

        let wf = u32_to_f32(full_width);
        let hf = u32_to_f32(full_height);
        let r = self.radius_uv.clamp(0.0, 1.0);

        let x0 = floor_i32(f64::from((self.center_uv[0] - r).clamp(0.0, 1.0) * wf))
            .clamp(0, i32::try_from(full_width).unwrap_or(0));
        let x1 = floor_i32(f64::from(((self.center_uv[0] + r).clamp(0.0, 1.0) * wf).ceil()))
            .clamp(0, i32::try_from(full_width).unwrap_or(0));
        let y0 = floor_i32(f64::from((self.center_uv[1] - r).clamp(0.0, 1.0) * hf))
            .clamp(0, i32::try_from(full_height).unwrap_or(0));
        let y1 = floor_i32(f64::from(((self.center_uv[1] + r).clamp(0.0, 1.0) * hf).ceil()))
            .clamp(0, i32::try_from(full_height).unwrap_or(0));

        let ux0 = u32::try_from(x0).unwrap_or(0);
        let uy0 = u32::try_from(y0).unwrap_or(0);
        let uw = u32::try_from(x1.saturating_sub(x0)).unwrap_or(0).max(1).min(full_width);
        let uh = u32::try_from(y1.saturating_sub(y0)).unwrap_or(0).max(1).min(full_height);

        ScopeVisPassDesc {
            view_proj,
            narrow_fov_y_rad,
            viewport_rect: [ux0, uy0, uw, uh],
            effective_ppd_scale: mag,
            lod_error_px,
        }
    }
}

/// Compute local pixels-per-degree projected scale at `screen_pos`.
///
/// Inside the scope cone centered at `scope_center` with radius `scope_radius`, returns
/// `base_proj_scale * scope_magnification.max(1.0)`; outside the cone, returns
/// `base_proj_scale` unchanged.
#[must_use]
pub fn local_proj_scale(
    screen_pos: [f32; 2],
    scope_center: [f32; 2],
    scope_radius: f32,
    base_proj_scale: f32,
    scope_magnification: f32,
) -> f32 {
    let dx = screen_pos[0] - scope_center[0];
    let dy = screen_pos[1] - scope_center[1];
    let r = scope_radius.max(0.0);
    if dx * dx + dy * dy <= r * r {
        base_proj_scale * scope_magnification.max(1.0)
    } else {
        base_proj_scale
    }
}

fn bounding_sphere_from_points(points: &[[f32; 3]]) -> BoundingSphere {
    if points.is_empty() {
        return BoundingSphere {
            center: [0.0; 3],
            radius: 0.0,
        };
    }
    let mut bmin = [f32::INFINITY; 3];
    let mut bmax = [f32::NEG_INFINITY; 3];
    for &p in points {
        for axis in 0..3 {
            bmin[axis] = bmin[axis].min(p[axis]);
            bmax[axis] = bmax[axis].max(p[axis]);
        }
    }
    let center = [
        f32::midpoint(bmin[0], bmax[0]),
        f32::midpoint(bmin[1], bmax[1]),
        f32::midpoint(bmin[2], bmax[2]),
    ];
    let mut max_r2 = 0.0_f32;
    for &p in points {
        let dx = p[0] - center[0];
        let dy = p[1] - center[1];
        let dz = p[2] - center[2];
        max_r2 = max_r2.max(dx * dx + dy * dy + dz * dz);
    }
    BoundingSphere {
        center,
        radius: max_r2.sqrt(),
    }
}

fn transform_point(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

fn mul_mat4(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    for col in 0..4 {
        for row in 0..4 {
            out[col * 4 + row] = a[row] * b[col * 4]
                + a[4 + row] * b[col * 4 + 1]
                + a[8 + row] * b[col * 4 + 2]
                + a[12 + row] * b[col * 4 + 3];
        }
    }
    out
}

fn u32_to_f32(v: u32) -> f32 {
    let hi = u16::try_from(v >> 16).unwrap_or(0);
    let lo = u16::try_from(v & 0xFFFF).unwrap_or(0);
    f32::from(hi) * 65_536.0 + f32::from(lo)
}
