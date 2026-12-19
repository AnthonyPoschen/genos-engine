//! Cosmetic motion of a rigid prop relative to its animated parent.

use crate::{
    ik::{conj, mul},
    JointTransform, Quat, Vec3,
};

#[derive(Clone, Copy, Debug)]
pub struct Sphere {
    pub center: Vec3,
    pub radius: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct BoxCollider {
    pub min: Vec3,
    pub max: Vec3,
}

/// The allowed half-space has dot(point, unit normal) >= offset.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub normal: Vec3,
    pub offset: f32,
}

/// The mount and spheres are prop-local. All other positions use the parent's frame.
#[derive(Clone, Copy, Debug)]
pub struct Suspension<'a> {
    pub anchor: Vec3,
    pub mount: Vec3,
    pub length: f32,
    pub travel: Vec3,
    pub angle: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub spheres: &'a [Sphere],
    pub boxes: &'a [BoxCollider],
    pub ground: Option<Plane>,
}

#[derive(Clone, Copy, Debug)]
pub struct Suspended {
    pub pose: JointTransform,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
}

fn clamp(point: Vec3, min: Vec3, max: Vec3) -> Vec3 {
    Vec3::new(
        point.x.clamp(min.x, max.x),
        point.y.clamp(min.y, max.y),
        point.z.clamp(min.z, max.z),
    )
}

impl BoxCollider {
    fn push(self, point: Vec3, radius: f32) -> Vec3 {
        let delta = point - clamp(point, self.min, self.max);
        let squared = delta.length_squared();
        if squared >= radius * radius {
            return Vec3::ZERO;
        }
        if squared > 0.0 {
            return delta * (radius / squared.sqrt() - 1.0);
        }
        let low = self.min - point;
        let high = self.max - point;
        let mut nearest = f32::INFINITY;
        let mut push = Vec3::ZERO;
        for (axis, lo, hi) in [
            (Vec3::X, low.x, high.x),
            (Vec3::Y, low.y, high.y),
            (Vec3::Z, low.z, high.z),
        ] {
            if -lo < nearest {
                nearest = -lo;
                push = axis * (lo - radius);
            }
            if hi < nearest {
                nearest = hi;
                push = axis * (hi + radius);
            }
        }
        push
    }
}

fn rotation_vector(to: Quat, from: Quat) -> Vec3 {
    let turn = mul(to, conj(from));
    let axis = Vec3::new(turn.x, turn.y, turn.z);
    let size = axis.length();
    if size < 1e-7 {
        return Vec3::ZERO;
    }
    axis * (2.0 * size.atan2(turn.w.abs()).copysign(turn.w) / size)
}

fn rotated(rotation: Quat, turn: Vec3) -> Quat {
    mul(Quat::from_axis_angle(turn, turn.length()), rotation).normalize()
}

impl Suspended {
    #[must_use]
    pub fn new(pose: JointTransform, velocity: Vec3) -> Self {
        Self {
            pose,
            velocity,
            angular_velocity: Vec3::ZERO,
        }
    }

    /// Advance at most 100 ms. Supply gravity minus parent acceleration in m/s².
    pub fn step(
        &mut self,
        seconds: f32,
        target: JointTransform,
        acceleration: Vec3,
        setup: &Suspension<'_>,
    ) {
        if !seconds.is_finite() || seconds <= 0. {
            return;
        }
        let mut dt = seconds.min(0.1);
        let mut steps = 1;
        while dt > 1. / 120. {
            steps *= 2;
            dt *= 0.5;
        }
        let inertia = setup
            .spheres
            .iter()
            .map(|ball| ball.center.length_squared() + ball.radius * ball.radius)
            .fold(setup.mount.length_squared(), f32::max)
            .max(1e-6)
            / 3.;
        for _ in 0..steps {
            let spring = (target.translation - self.pose.translation) * setup.stiffness;
            let torque = rotation_vector(target.rotation, self.pose.rotation) * setup.stiffness;
            let decay = 1. / (1. + setup.damping * dt);
            self.velocity = (self.velocity + (spring + acceleration) * dt) * decay;
            self.angular_velocity = (self.angular_velocity + torque * dt) * decay;
            self.pose.translation += self.velocity * dt;
            self.pose.rotation = rotated(self.pose.rotation, self.angular_velocity * dt);
            for _ in 0..4 {
                self.limit(target, setup);
                let lever = self.pose.rotation.rotate(setup.mount);
                let pull = setup.anchor - (self.pose.translation + lever);
                let excess = pull.length() - setup.length;
                let mut changed = false;
                if excess > 0. {
                    self.project(lever, pull.normalize() * excess, inertia);
                    changed = true;
                }
                for ball in setup.spheres {
                    let mut arm = self.pose.rotation.rotate(ball.center);
                    for obstacle in setup.boxes {
                        let push = obstacle.push(self.pose.translation + arm, ball.radius);
                        if push.length_squared() > 0. {
                            self.project(arm, push, inertia);
                            arm = self.pose.rotation.rotate(ball.center);
                            changed = true;
                        }
                    }
                    if let Some(plane) = setup.ground {
                        let depth = ball.radius + plane.offset
                            - plane.normal.dot(self.pose.translation + arm);
                        if depth > 0. {
                            self.project(arm, plane.normal * depth, inertia);
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
        }
    }

    fn limit(&mut self, target: JointTransform, setup: &Suspension<'_>) {
        let low = target.translation - setup.travel;
        let high = target.translation + setup.travel;
        let point = self.pose.translation;
        self.pose.translation = clamp(point, low, high);
        let outward = (point - self.pose.translation).normalize();
        self.velocity -= outward * self.velocity.dot(outward).max(0.);
        let turn = rotation_vector(self.pose.rotation, target.rotation);
        if turn.length() > setup.angle {
            let axis = turn.normalize();
            self.pose.rotation = rotated(target.rotation, axis * setup.angle);
            self.angular_velocity -= axis * self.angular_velocity.dot(axis).max(0.);
        }
    }

    fn project(&mut self, arm: Vec3, push: Vec3, inertia: f32) {
        let normal = push.normalize();
        let axis = arm.cross(normal);
        let weight = 1. / (inertia + axis.length_squared());
        self.pose.translation += push * (inertia * weight);
        self.pose.rotation = rotated(self.pose.rotation, axis * (push.length() * weight));
        let incoming = self.velocity.dot(normal) + self.angular_velocity.dot(axis);
        if incoming < 0. {
            self.velocity -= normal * (incoming * inertia * weight);
            self.angular_velocity -= axis * (incoming * weight);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETUP: Suspension<'static> = Suspension {
        anchor: Vec3::new(0., 0.2, 0.),
        mount: Vec3::ZERO,
        length: 0.25,
        travel: Vec3::new(0.1, 0.1, 0.1),
        angle: 0.25,
        stiffness: 100.,
        damping: 16.,
        spheres: &[Sphere {
            center: Vec3::ZERO,
            radius: 0.025,
        }],
        boxes: &[],
        ground: None,
    };

    #[test]
    fn release_sways_to_the_side_then_hangs_on_the_tether() {
        let mut prop = Suspended::new(JointTransform::IDENTITY, Vec3::X * 3.);
        prop.angular_velocity = Vec3::Y * 8.;
        let mut peak = 0_f32;
        let mut peak_turn = 0_f32;
        for _ in 0..120 {
            prop.step(1. / 60., JointTransform::IDENTITY, Vec3::Y * -9.81, &SETUP);
            let position = prop.pose.translation;
            assert!((SETUP.anchor - position).length() <= SETUP.length + 1e-5);
            peak = peak.max(position.x);
            peak_turn = peak_turn.max(2. * prop.pose.rotation.w.clamp(-1., 1.).acos());
        }
        assert!((0.05..=0.100_01).contains(&peak));
        assert!((0.2..=SETUP.angle + 1e-5).contains(&peak_turn));
        assert!(prop.pose.rotation.w > 0.999_99);
        assert!((prop.pose.translation + Vec3::Y * 0.05).length() < 1e-4);
        assert!(prop.velocity.length() < 1e-4);
    }

    #[test]
    fn an_off_center_obstacle_turns_the_prop_while_the_floor_supports_it() {
        let tip = Vec3::X * 0.2;
        let setup = Suspension {
            length: 0.5,
            boxes: &[BoxCollider {
                min: Vec3::new(0.1, -0.2, -0.2),
                max: Vec3::new(0.3, 0.2, 0.),
            }],
            ground: Some(Plane {
                normal: Vec3::Y,
                offset: -0.06,
            }),
            spheres: &[
                Sphere {
                    center: tip,
                    radius: 0.025,
                },
                Sphere {
                    center: -tip,
                    radius: 0.025,
                },
            ],
            ..SETUP
        };
        let mut prop = Suspended::new(JointTransform::IDENTITY, Vec3::ZERO);
        for _ in 0..120 {
            prop.step(1. / 60., JointTransform::IDENTITY, Vec3::Y * -9.81, &setup);
        }
        let right = prop.pose.translation + prop.pose.rotation.rotate(tip);
        let left = prop.pose.translation - prop.pose.rotation.rotate(tip);
        assert!((right.z - 0.025).abs() < 0.001, "right {right:?}");
        assert!(left.z < right.z - 0.01, "left {left:?}");
        assert!((left.y + 0.035).abs() < 0.001 && (right.y + 0.035).abs() < 0.001);
        assert!(prop.pose.rotation.w >= (setup.angle / 2.).cos());
    }
}
