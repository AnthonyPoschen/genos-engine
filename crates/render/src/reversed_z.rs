//! Reversed-Z infinite far-plane projection for Vulkan.
//!
//! Genos Engine uses a right-handed Y-up, -Z forward view space with Vulkan
//! clip-space Y flipped (`cols[5] = -f`) and depth in `[0.0, 1.0]`.
//! Reversed-Z maps the near plane (`z_view = -near`) to `1.0` and infinity
//! (`z_view -> -inf`) to `0.0`, paired with a `D32_SFLOAT` depth buffer
//! cleared to `0.0` and a `GREATER_OR_EQUAL` depth test (ADR 0050).

/// Clear value for a reversed-Z `D32_SFLOAT` depth buffer.
pub const REVERSED_Z_CLEAR: f32 = 0.0;

/// Default near clip plane distance in meters (ADR 0050).
pub const DEFAULT_NEAR_PLANE_M: f32 = 0.05;

/// Default cull view distance in meters (ADR 0050).
pub const DEFAULT_VIEW_DISTANCE_M: f32 = 20_000.0;

/// Column-major Vulkan reversed-Z infinite far-plane perspective matrix.
///
/// View space is right-handed Y-up, -Z forward. Vulkan clip Y is inverted.
/// `z_view = -near` maps to `z_ndc = 1.0`, and `z_view -> -inf` maps to `0.0`.
#[must_use]
pub fn perspective_reversed_z(fov_y_rad: f32, aspect: f32, near: f32) -> [f32; 16] {
    let focal = 1.0 / (fov_y_rad * 0.5).tan();
    let mut cols = [0.0_f32; 16];
    cols[0] = focal / aspect;
    cols[5] = -focal;
    cols[11] = -1.0;
    cols[14] = near;
    cols
}

/// Reversed-Z NDC depth for a view-space distance `dist` (`dist = -z_view`).
///
/// Returns `1.0` at `dist == near` and `0.0` at `dist == f32::INFINITY`.
#[must_use]
pub fn depth_at_distance(near: f32, dist: f32) -> f32 {
    if dist <= 0.0 {
        return 1.0;
    }
    if dist.is_infinite() {
        return REVERSED_Z_CLEAR;
    }
    near / dist
}

/// Recover linear view-space distance from a reversed-Z NDC depth value.
#[must_use]
pub fn distance_from_depth(near: f32, depth: f32) -> f32 {
    if depth <= REVERSED_Z_CLEAR {
        return f32::INFINITY;
    }
    near / depth
}

/// Multiply a column-major 4x4 projection matrix by a view-space point `(x, y, z, 1)`.
#[must_use]
pub fn project_view_point(proj: &[f32; 16], view_pos: [f32; 3]) -> [f32; 4] {
    let [x, y, z] = view_pos;
    [
        proj[0] * x + proj[4] * y + proj[8] * z + proj[12],
        proj[1] * x + proj[5] * y + proj[9] * z + proj[13],
        proj[2] * x + proj[6] * y + proj[10] * z + proj[14],
        proj[3] * x + proj[7] * y + proj[11] * z + proj[15],
    ]
}

#[cfg(test)]
mod tests {
    use super::{
        depth_at_distance, distance_from_depth, perspective_reversed_z, project_view_point,
        DEFAULT_NEAR_PLANE_M, REVERSED_Z_CLEAR,
    };

    #[test]
    fn near_plane_maps_to_one_and_infinity_maps_to_zero() {
        let proj = perspective_reversed_z(60.0_f32.to_radians(), 16.0 / 9.0, DEFAULT_NEAR_PLANE_M);
        let near_clip = project_view_point(&proj, [0.0, 0.0, -DEFAULT_NEAR_PLANE_M]);
        let near_ndc = near_clip[2] / near_clip[3];
        assert!((near_ndc - 1.0).abs() < 1e-6);
        assert!((depth_at_distance(DEFAULT_NEAR_PLANE_M, DEFAULT_NEAR_PLANE_M) - 1.0).abs() < 1e-6);

        let far_ndc = depth_at_distance(DEFAULT_NEAR_PLANE_M, f32::INFINITY);
        assert_eq!(far_ndc.to_bits(), REVERSED_Z_CLEAR.to_bits());

        let very_far_clip = project_view_point(&proj, [0.0, 0.0, -1.0e12]);
        let very_far_ndc = very_far_clip[2] / very_far_clip[3];
        assert!(very_far_ndc >= 0.0 && very_far_ndc < 1e-10);
    }

    #[test]
    fn five_centimeters_at_sixteen_km_have_distinct_f32_depths() {
        let proj = perspective_reversed_z(60.0_f32.to_radians(), 16.0 / 9.0, DEFAULT_NEAR_PLANE_M);
        let d1 = 16_000.0_f32;
        let d2 = 16_000.05_f32;

        let z1 = depth_at_distance(DEFAULT_NEAR_PLANE_M, d1);
        let z2 = depth_at_distance(DEFAULT_NEAR_PLANE_M, d2);
        assert!(z1 > z2, "expected z1 ({z1}) > z2 ({z2})");
        assert!(z1.to_bits() > z2.to_bits());

        let c1 = project_view_point(&proj, [0.0, 0.0, -d1]);
        let c2 = project_view_point(&proj, [0.0, 0.0, -d2]);
        let ndc1 = c1[2] / c1[3];
        let ndc2 = c2[2] / c2[3];
        assert!(ndc1 > ndc2, "expected projected ndc1 ({ndc1}) > ndc2 ({ndc2})");
        assert!(ndc1.to_bits() > ndc2.to_bits());

        let recovered = distance_from_depth(DEFAULT_NEAR_PLANE_M, z1);
        assert!((recovered - d1).abs() < 1e-2);
    }
}
