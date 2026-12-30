//! World-space heat sources and the CPU coverage the distortion pass uses.
//!
//! A source is a cone: origin, unit direction, radius at the origin, length,
//! and strength. The GPU pass copies `scene_lin`, then resamples it with a
//! screen offset that follows coverage along the camera ray.

/// Sources the pass packs for one frame.
pub const MAX_SOURCES: usize = 16;
/// Floats per packed source: origin.xyz, radius, direction.xyz, length, strength, pad.
pub const SOURCE_FLOATS: usize = 12;

/// Last heat dispatch. Zero before a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeatStats {
    /// Sources packed for the last draw.
    pub sources: u32,
    /// 1 when the last draw ran the warp.
    pub dispatches: u32,
}

/// One exhaust or vent. Direction is the flow, in world space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatSource {
    /// Cone origin, metres.
    pub origin: [f32; 3],
    /// Flow direction. The pack normalizes a non-zero vector.
    pub direction: [f32; 3],
    /// Radius at the origin, metres.
    pub radius: f32,
    /// Length along `direction`, metres.
    pub length: f32,
    /// Local strength. Zero drops the source.
    pub strength: f32,
}

impl HeatSource {
    /// True when the source can warp a pixel.
    #[must_use]
    pub fn active(&self) -> bool {
        self.strength > 0.0
            && self.radius > 0.0
            && self.length > 0.0
            && length(self.direction) > 1.0e-5
            && self.origin.iter().all(|v| v.is_finite())
    }

    /// Unit flow. A zero vector stays zero.
    #[must_use]
    pub fn axis(&self) -> [f32; 3] {
        let len = length(self.direction);
        if len <= 1.0e-5 {
            [0.0; 3]
        } else {
            [
                self.direction[0] / len,
                self.direction[1] / len,
                self.direction[2] / len,
            ]
        }
    }
}

/// Coverage of `point` by one cone, 0 outside, up to `strength` on the axis.
#[must_use]
pub fn coverage(source: &HeatSource, point: [f32; 3]) -> f32 {
    if !source.active() {
        return 0.0;
    }
    let axis = source.axis();
    let delta = [
        point[0] - source.origin[0],
        point[1] - source.origin[1],
        point[2] - source.origin[2],
    ];
    let along = delta[0] * axis[0] + delta[1] * axis[1] + delta[2] * axis[2];
    if along < 0.0 || along > source.length {
        return 0.0;
    }
    let radial = [
        delta[0] - axis[0] * along,
        delta[1] - axis[1] * along,
        delta[2] - axis[2] * along,
    ];
    let radius = source.radius * (1.0 + 0.6 * along / source.length);
    let dist = length(radial);
    if dist >= radius {
        0.0
    } else {
        source.strength * (1.0 - dist / radius) * (1.0 - along / source.length)
    }
}

/// Pack active sources, at most [`MAX_SOURCES`].
#[must_use]
pub fn pack(sources: &[HeatSource]) -> Vec<f32> {
    let mut out = Vec::new();
    for source in sources.iter().filter(|source| source.active()).take(MAX_SOURCES) {
        let axis = source.axis();
        out.extend_from_slice(&[
            source.origin[0],
            source.origin[1],
            source.origin[2],
            source.radius,
            axis[0],
            axis[1],
            axis[2],
            source.length,
            source.strength,
            0.0,
            0.0,
            0.0,
        ]);
    }
    out
}

/// Integrate coverage along a camera ray up to `limit` metres.
#[must_use]
pub fn ray_heat(sources: &[HeatSource], eye: [f32; 3], dir: [f32; 3], limit: f32) -> f32 {
    let mut heat = 0.0;
    for source in sources.iter().filter(|source| source.active()).take(MAX_SOURCES) {
        heat += cone_heat(source, eye, dir, limit);
    }
    heat
}

fn cone_heat(source: &HeatSource, eye: [f32; 3], dir: [f32; 3], limit: f32) -> f32 {
    let axis = source.axis();
    let mid = [
        source.origin[0] + axis[0] * source.length * 0.5,
        source.origin[1] + axis[1] * source.length * 0.5,
        source.origin[2] + axis[2] * source.length * 0.5,
    ];
    let bound = source.length * 0.5 + source.radius * 1.6;
    let to_mid = [mid[0] - eye[0], mid[1] - eye[1], mid[2] - eye[2]];
    let proj = to_mid[0] * dir[0] + to_mid[1] * dir[1] + to_mid[2] * dir[2];
    let closest = [
        eye[0] + dir[0] * proj - mid[0],
        eye[1] + dir[1] * proj - mid[1],
        eye[2] + dir[2] * proj - mid[2],
    ];
    let gap = length(closest);
    if gap >= bound {
        return 0.0;
    }
    let half = (bound * bound - gap * gap).sqrt();
    let start = (proj - half).max(0.0);
    let end = (proj + half).min(limit.max(0.0));
    if end <= start {
        return 0.0;
    }
    let mut heat = 0.0;
    for step in 0_u8..6 {
        let t = start + (end - start) * (f32::from(step) + 0.5) / 6.0;
        let point = [eye[0] + dir[0] * t, eye[1] + dir[1] * t, eye[2] + dir[2] * t];
        heat += coverage(source, point);
    }
    heat / 6.0
}

fn length(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "a test aborts when a fixture fails")]
mod tests {
    use super::*;

    fn vent() -> HeatSource {
        HeatSource {
            origin: [0.0, 1.0, 0.0],
            direction: [0.0, 0.0, 1.0],
            radius: 0.25,
            length: 1.5,
            strength: 1.0,
        }
    }

    #[test]
    fn coverage_is_hot_on_the_axis_and_cold_beside_the_cone() {
        let source = vent();
        assert!(coverage(&source, [0.0, 1.0, 0.2]) > 0.5);
        assert_eq!(coverage(&source, [2.0, 1.0, 0.2]), 0.0);
        assert_eq!(coverage(&source, [0.0, 1.0, -0.2]), 0.0);
        let packed = pack(&[source, HeatSource { strength: 0.0, ..source }]);
        assert_eq!(packed.len(), SOURCE_FLOATS);
        assert_eq!(&packed[4..7], &[0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_ray_through_the_cone_collects_heat_and_a_miss_does_not() {
        let source = vent();
        let hit = ray_heat(&[source], [0.0, 1.0, -2.0], [0.0, 0.0, 1.0], 8.0);
        let miss = ray_heat(&[source], [3.0, 1.0, -2.0], [0.0, 0.0, 1.0], 8.0);
        assert!(hit > 0.05, "hit {hit}");
        assert_eq!(miss, 0.0);
        let blocked = ray_heat(&[source], [0.0, 1.0, -2.0], [0.0, 0.0, 1.0], 1.0);
        assert_eq!(blocked, 0.0);
    }
}
