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
        map_acceleration(
            self.down_at(position.x, position.z),
            position,
            velocity,
            gravity_y,
        )
    }
}

/// Same radial dynamics for simulations without a resident terrain stream.
#[must_use]
pub fn acceleration(position: Vec3, velocity: Vec3, gravity_y: f32) -> Vec3 {
    map_acceleration(down(position.x, position.z), position, velocity, gravity_y)
}

fn map_acceleration(d: Vec3, position: Vec3, velocity: Vec3, gravity_y: f32) -> Vec3 {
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

/// Straight optical ray in the observer's tangent frame. Its map height
/// varies along the path because the reference sea surface curves away.
#[derive(Clone, Copy, Debug)]
pub struct Sightline {
    from: Vec3,
    to: Vec3,
    drop: f32,
}

impl Sightline {
    #[must_use]
    pub fn new(from: Vec3, to: Vec3) -> Self {
        Self {
            from,
            to,
            drop: drop_m(to.x - from.x, to.z - from.z),
        }
    }

    /// Convert a point on a visual ray back to a terrain coordinate.
    #[must_use]
    pub fn map_point(eye: Vec3, relative: Vec3) -> Vec3 {
        eye + (relative + Vec3::Y * drop_m(relative.x, relative.z))
    }

    /// Direction in the same eye-relative space the renderer uses.
    #[must_use]
    pub fn direction(self) -> Vec3 {
        (self.to - self.from - Vec3::Y * self.drop).normalize()
    }

    /// Heightmap position at a fraction of the distance along the ray.
    #[must_use]
    pub fn at(self, t: f32) -> Vec3 {
        if t.to_bits() == 1_f32.to_bits() {
            return self.to;
        }
        let d = (self.to - self.from) * t;
        // Up to 2 km the quadratic differs by less than one f32 ulp.
        let offset = if self.drop <= 0.3 && t.abs() <= 1. {
            self.drop * t * (t - 1.)
        } else {
            drop_m(d.x, d.z) - self.drop * t
        };
        self.from + (d + Vec3::Y * offset)
    }

    /// Whether the sea-level sphere leaves the optical path clear.
    /// Terrain and structures still need separate sampling.
    #[must_use]
    pub fn above_horizon(self) -> bool {
        if self.from.y < 0. || self.to.y < 0. {
            return false;
        }
        let d = self.to - self.from;
        let distance_sq = d.x * d.x + d.z * d.z;
        let fall = self.drop - d.y;
        if fall <= 0. || distance_sq == 0. {
            return true;
        }
        // The lowest clearance is at the tangent parallel to the ray, or
        // an endpoint when that tangent lies past the target.
        let t = RADIUS_M * fall / (distance_sq * (distance_sq + fall * fall)).sqrt();
        t >= 1. || self.at(t).y >= 0.
    }

    /// Approximate the map curve for straight collision queries. At 128 m
    /// the largest vertical deviation is about 0.32 mm.
    pub fn segments(self) -> impl Iterator<Item = (Vec3, Vec3)> {
        let d = self.to - self.from;
        let n = u16::try_from(crate::floor_i32(f64::from((d.x.hypot(d.z) / 128.).ceil())))
            .unwrap_or(u16::MAX)
            .max(1);
        (0..n).map(move |i| {
            (
                self.at(f32::from(i) / f32::from(n)),
                self.at(f32::from(i + 1) / f32::from(n)),
            )
        })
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

#[cfg(test)]
mod sight_tests {
    use super::*;
    #[test]
    fn low_observers_lose_each_other_but_see_a_tower() {
        let eye = Vec3::new(-10_000., 1.7, 90_000.);
        let target = eye + Vec3::X * 10_000.;
        let ray = Sightline::new(eye, target);
        assert!(!ray.above_horizon());
        assert!(ray.at(0.5).y < 0.);
        assert!(Sightline::new(eye, target + Vec3::Y * 15.).above_horizon());
        assert!(Sightline::new(eye, eye + Vec3::X * 9_000.).above_horizon());
        let mut end = eye;
        for (a, b) in ray.segments() {
            assert_eq!(end, a);
            assert!((b - a).length() < 129.);
            end = b;
        }
        assert_eq!(end, target);
    }
    #[test]
    fn optical_ray_matches_the_renderer_and_extends_beyond_its_target() {
        let eye = Vec3::new(0., 900., 0.);
        let ray = Sightline::new(eye, Vec3::new(0., 500., 50_000.));
        for t in [0.25, 0.5, 1., 1.2] {
            let point = ray.at(t);
            let relative = point - eye - Vec3::Y * drop_m(point.x, point.z);
            assert!((relative.normalize() - ray.direction()).length() < 1e-6);
            assert!((Sightline::map_point(eye, relative) - point).length() < 0.001);
        }
    }
}
