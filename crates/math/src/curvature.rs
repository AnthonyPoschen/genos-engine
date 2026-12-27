//! Earth-sized terrain. X/Z are map coordinates, Y is altitude above sea level.
use crate::Vec3;

/// Mean radius in metres.
pub const RADIUS_M: f32 = 6_371_000.;
/// Fixed in planet space. The map origin touches sea level at [0,0,0].
pub const CENTER: Vec3 = Vec3::new(0., -RADIUS_M, 0.);

/// Sag below the tangent at the observer. Rationalized to keep sub-metre precision.
#[must_use]
pub fn drop_m(dx: f32, dz: f32) -> f32 {
    let d2 = dx * dx + dz * dz;
    d2 / (RADIUS_M + (RADIUS_M * RADIUS_M - d2).max(0.).sqrt())
}

/// Unit vector toward the common centre in planet axes. Heights follow the radius.
#[must_use]
pub fn down(x: f32, z: f32) -> Vec3 {
    Vec3::new(-x, drop_m(x, z) - RADIUS_M, -z).normalize()
}

/// Per-cell radial reference, independent of camera and terrain height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellFrame {
    /// Terrain coordinates of the centre in metres.
    pub center: [f32; 2],
    /// Inward unit direction in planet axes.
    pub down: Vec3,
}

impl CellFrame {
    #[must_use]
    pub fn new([x, z]: [f32; 2]) -> Self {
        Self {
            center: [x, z],
            down: down(x, z),
        }
    }

    /// Correct the cell reference at the sample. Reconstruct the vertical
    /// direction cosine so neighbouring cells agree along their shared edge.
    #[must_use]
    pub fn down_at(self, x: f32, z: f32) -> Vec3 {
        let a = self.down.x - (x - self.center[0]) / RADIUS_M;
        let b = self.down.z - (z - self.center[1]) / RADIUS_M;
        Vec3::new(a, -(1. - a * a - b * b).max(0.).sqrt(), b)
    }

    /// Acceleration in heightmap coordinates for a body in radial gravity.
    /// With p = center + (R+h)u and u the unit outward direction, radial
    /// acceleration is h'' - (R+h)|u'|². Tangential acceleration vanishes.
    /// Stationary objects thus fall straight down in the map at every latitude.
    #[must_use]
    pub fn acceleration(self, position: Vec3, velocity: Vec3, gravity_y: f32) -> Vec3 {
        let d = self.down_at(position.x, position.z);
        let radius = (RADIUS_M + position.y).max(1.);
        let vertical = (d.x * velocity.x + d.z * velocity.z) / d.y.min(-0.001);
        let angular_sq = (velocity.x * velocity.x + velocity.z * velocity.z + vertical * vertical)
            / (RADIUS_M * RADIUS_M);
        let rate = 2. * velocity.y / radius;
        Vec3::new(
            -position.x * angular_sq - rate * velocity.x,
            gravity_y + radius * angular_sq,
            -position.z * angular_sq - rate * velocity.z,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn coast_and_shared_edges() {
        assert!((drop_m(50_000., 0.) - 196.205).abs() < 0.01);
        assert!((drop_m(100., 0.) - 0.000_785).abs() < 0.000_001);
        let x = 102_400.;
        let a = CellFrame::new([x - 2560., -2560.]);
        let b = CellFrame::new([x + 2560., -2560.]);
        let edge = a.down_at(x, -150.);
        assert!((edge - b.down_at(x, -150.)).length() < 1e-7);
        let surface = Vec3::new(x, -drop_m(x, -150.), -150.);
        assert!(((CENTER - surface).normalize() - edge).length() < 1e-7);
        assert_eq!(
            a.acceleration(surface, Vec3::ZERO, -9.81),
            Vec3::new(0., -9.81, 0.)
        );
    }
}
