//! Roll the tyre over the actual tread edge. A single height sample under
//! the hub teleports the whole wheel up the riser in a single substep.
use super::{Axles, Ground, Mat4, Pose, Vec3};

impl Axles {
    pub(super) fn rolling_height(
        &self,
        center: Vec3,
        forward: Vec3,
        ground: &Ground<'_>,
    ) -> Option<f32> {
        let middle = ground(center)?;
        let mut best = middle + self.radius;
        for direction in [forward, -forward] {
            let mut last = middle;
            for i in 1_i16..=10 {
                let d = self.radius * f32::from(i) * 0.1;
                let Some(height) = ground(center + direction * d) else {
                    break;
                };
                let mut edge = d;
                // Bisect an abrupt rise so changing which sample first
                // reaches a kerb does not kick the spring a second time.
                if height - last > self.radius * 0.1 {
                    let mut lo = edge - self.radius * 0.1;
                    for _ in 0..5 {
                        let mid = f32::midpoint(lo, edge);
                        if ground(center + direction * mid)
                            .is_some_and(|y| y > f32::midpoint(last, height))
                        {
                            edge = mid;
                        } else {
                            lo = mid;
                        }
                    }
                }
                best = best.max(height + (self.radius.powi(2) - edge.powi(2)).max(0.).sqrt());
                last = height;
            }
        }
        Some(best)
    }

    pub(super) fn rolling_pose(&self, eye: Vec3, yaw: f32, ground: &Ground<'_>) -> Option<Pose> {
        let level = Mat4::from_translation(Vec3::new(eye.x, ground(eye)?, eye.z))
            * Mat4::from_axis_angle(Vec3::Y, -yaw);
        let forward = level.transform_vector(-Vec3::Z);
        let mut road = level;
        let mut hubs = [Vec3::ZERO; 4];
        // First estimate the grade, then sample at the resulting wheelbase
        // projected onto the ground. The offset is measured at the hub.
        for pass in 0..2 {
            for (hub, offset) in hubs.iter_mut().zip(self.offsets()) {
                *hub = road.transform_point(offset + Vec3::Y * self.radius);
                hub.y = eye.y;
                hub.y = self.rolling_height(*hub, forward, ground)?;
            }
            let [fl, fr, rl, rr] = hubs.map(|p| p.y);
            let grade = (fl - rl + fr - rr) * 0.5 / self.wheelbase;
            let pitch = if pass == 0 {
                grade.atan()
            } else {
                grade.clamp(-1., 1.).asin()
            };
            let crossfall = (fr - fl + rr - rl) * 0.5 / self.track;
            let bank = (crossfall / pitch.cos().max(0.2)).atan();
            road = level
                * Mat4::from_axis_angle(Vec3::X, pitch)
                * Mat4::from_axis_angle(Vec3::Z, bank);
        }
        Some(Pose {
            road,
            body: road,
            hubs,
        })
    }
}
