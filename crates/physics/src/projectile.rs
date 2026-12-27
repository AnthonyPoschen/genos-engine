//! Free flight in terrain coordinates. Games provide drag, launch speed,
//! lifetime, collision response and the fixed step shared with prediction.
use genos_math::{curvature, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct Flight {
    /// Linear drag coefficient in inverse seconds.
    pub drag: f32,
    /// Signed local acceleration in metres per second squared.
    pub gravity_y: f32,
    pub dt: f32,
}

impl Flight {
    /// End velocity and displacement for one swept collision query.
    #[must_use]
    pub fn advance(self, position: Vec3, velocity: Vec3) -> (Vec3, Vec3) {
        let acceleration = curvature::acceleration(position, velocity, self.gravity_y);
        let next = velocity * (1. - self.drag * self.dt) + acceleration * self.dt;
        (next, (velocity + next) * (0.5 * self.dt))
    }

    /// Fit a launch direction to a map displacement using the actual fixed
    /// step. Accumulate relative to launch to retain precision far from zero.
    #[must_use]
    pub fn direction(self, origin: Vec3, offset: Vec3, speed: f32, ticks: u32) -> Vec3 {
        let mut direction = offset.normalize();
        let range = offset.length();
        for _ in 0..3 {
            let mut velocity = direction * speed;
            let mut travel = Vec3::ZERO;
            for _ in 0..ticks {
                let (next, segment) = self.advance(origin + travel, velocity);
                let forward = segment.dot(direction);
                if forward <= 0. {
                    return direction;
                }
                let fraction = (offset - travel).dot(direction) / forward;
                if fraction <= 1. {
                    let miss = offset - (travel + segment * fraction);
                    direction = (direction * range + miss).normalize();
                    break;
                }
                travel += segment;
                velocity = next;
            }
        }
        direction
    }
}
