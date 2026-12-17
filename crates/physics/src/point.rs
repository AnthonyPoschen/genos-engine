//! Point impulses for callers that supply their own contact geometry.
//! Each arm runs from a body's center of mass to the contact in world axes.
//! Static, sleeping and inactive bodies act as fixed supports.

use genos_math::Vec3;

use crate::{conjugate, inertia_diagonal, solver, Body};

impl Body {
    /// World velocity at the end of `arm`, including the body's rotation.
    pub fn velocity_at(&self, arm: Vec3) -> Vec3 {
        if solver::inv_mass(self) == 0.0 {
            return Vec3::ZERO;
        }
        self.velocity + self.angular_velocity.cross(arm)
    }

    /// Apply a world impulse in N·s at the end of `arm`.
    pub fn apply_impulse(&mut self, arm: Vec3, impulse: Vec3) {
        if solver::inv_mass(self) == 0.0 {
            return;
        }
        self.velocity += impulse * self.inverse_mass;
        self.angular_velocity += solver::world_inverse_inertia(self, arm.cross(impulse));
    }

    /// Change in point speed along a unit direction per N·s in that direction.
    pub fn inverse_effective_mass(&self, arm: Vec3, direction: Vec3) -> f32 {
        solver::inv_mass(self) + solver::angular_inverse_mass(self, arm, direction)
    }

    /// Advance angular velocity and orientation by `dt` seconds. Position stays fixed.
    pub fn advance_rotation(&mut self, dt: f32) {
        if solver::inv_mass(self) == 0.0
            || !(dt > 0.0)
            || self.angular_velocity.length_squared() <= 0.0
        {
            return;
        }
        let local = conjugate(self.orientation).rotate(self.angular_velocity);
        let stepped = solver::implicit_gyroscopic(local, inertia_diagonal(*self), dt);
        self.angular_velocity = self.orientation.rotate(stepped);
        self.orientation =
            solver::integrate_orientation(self.orientation, self.angular_velocity, dt);
    }
}

/// A single contact for one time step. Reuse it across the velocity iterations.
#[derive(Clone, Copy, Debug)]
pub struct Contact {
    arm_a: Vec3,
    arm_b: Vec3,
    normal: Vec3,
    rebound: f32,
    friction: f32,
    tangents: [Vec3; 2],
    tangent_impulses: [f32; 2],
    /// Net impulse along the normal in N·s across all iterations.
    pub normal_impulse: f32,
}

impl Contact {
    /// Capture rebound before any contacts solve. The unit normal points from B to A.
    pub fn new(a: &Body, b: &Body, arm_a: Vec3, arm_b: Vec3, normal: Vec3) -> Self {
        let (t1, t2) = solver::tangent_axes(normal);
        Self {
            arm_a,
            arm_b,
            normal,
            rebound: solver::rebound(a, b, arm_a, arm_b, normal),
            friction: solver::friction(a, b),
            tangents: [t1, t2],
            tangent_impulses: [0.0; 2],
            normal_impulse: 0.0,
        }
    }

    /// Solve one velocity iteration on the original pair. The caller owns penetration correction.
    pub fn solve(&mut self, a: &mut Body, b: &mut Body) {
        let impulse = solver::normal_delta(
            a,
            b,
            self.normal,
            self.arm_a,
            self.arm_b,
            self.rebound,
            &mut self.normal_impulse,
        );
        solver::apply(a, b, self.arm_a, self.arm_b, impulse);
        let drag = solver::friction_delta(
            a,
            b,
            self.tangents,
            self.arm_a,
            self.arm_b,
            self.friction * self.normal_impulse,
            &mut self.tangent_impulses,
        );
        solver::apply(a, b, self.arm_a, self.arm_b, drag);
    }
}

#[cfg(test)]
mod tests {
    use crate::{point::Contact, Body};
    use genos_math::{Quat, Vec3};

    #[test]
    fn an_elastic_hit_transfers_momentum_to_a_movable_support() {
        for (mass, rebound, support_speed, impulse) in [(0.0, 4.0, 0.0, 8.0), (3.0, 2.0, -2.0, 6.0)]
        {
            let mut falling = Body::sphere(Vec3::Y, 1.0, 1.0);
            let mut support = Body::sphere(-Vec3::Y, mass, 1.0);
            falling.velocity = -4.0 * Vec3::Y;
            falling.restitution = 1.0;
            let mut contact = Contact::new(&falling, &support, -Vec3::Y, Vec3::Y, Vec3::Y);
            for _ in 0..8 {
                contact.solve(&mut falling, &mut support);
            }
            assert_eq!(falling.velocity, rebound * Vec3::Y);
            assert_eq!(support.velocity, support_speed * Vec3::Y);
            assert!((contact.normal_impulse - impulse).abs() < 1.0e-5);
        }
    }

    #[test]
    fn an_offset_hit_converts_translation_to_spin_far_from_the_origin() {
        let mut body = Body::cuboid(Vec3::new(17_000.0, 0.1, 0.0), 3.0, Vec3::new(0.1, 0.1, 0.1));
        body.velocity = -5.0 * Vec3::Y;
        let mut ground = Body::plane(Vec3::Y, 0.0);
        ground.restitution = 1.0;
        let arm = Vec3::new(0.1, -0.1, 0.0);
        let mut contact = Contact::new(&body, &ground, arm, Vec3::ZERO, Vec3::Y);
        contact.solve(&mut body, &mut ground);

        assert!((body.velocity.y + 1.0).abs() < 1.0e-5);
        assert!((body.velocity_at(arm).y - 5.0).abs() < 1.0e-5);
        assert!((body.rotational_energy() - 36.0).abs() < 1.0e-4);
    }

    #[test]
    fn friction_limits_sliding_without_a_low_speed_bounce() {
        let mut ball = Body::sphere(Vec3::Y, 2.0, 1.0);
        ball.velocity = Vec3::new(10.0, -1.0, 0.0);
        let mut ground = Body::plane(Vec3::Y, 0.0);
        ground.friction = 0.5;
        ground.restitution = 1.0;
        let mut contact = Contact::new(&ball, &ground, -Vec3::Y, Vec3::ZERO, Vec3::Y);
        for _ in 0..8 {
            contact.solve(&mut ball, &mut ground);
        }
        assert_eq!(ball.velocity, 9.5 * Vec3::X);
        assert_eq!(ball.angular_velocity, -1.25 * Vec3::Z);
    }

    #[test]
    fn a_rotated_box_takes_a_world_impulse_about_its_long_axis() {
        let mut body = Body::cuboid(Vec3::ZERO, 3.0, Vec3::new(2.0, 1.0, 1.0));
        body.orientation = Quat::from_axis_angle(Vec3::Y, std::f32::consts::FRAC_PI_2);
        let inverse_mass = body.inverse_effective_mass(Vec3::X, Vec3::Y);
        body.apply_impulse(Vec3::X, 6.0 * Vec3::Y);
        assert!((inverse_mass - 5.0 / 6.0).abs() < 1.0e-5);
        assert!((body.angular_velocity - 3.0 * Vec3::Z).length() < 1.0e-5);
        assert!((body.velocity_at(Vec3::X) - 5.0 * Vec3::Y).length() < 1.0e-5);
    }

    #[test]
    fn a_contact_releases_its_load_when_another_impulse_lifts_the_body() {
        let mut ball = Body::sphere(Vec3::Y, 2.0, 1.0);
        ball.velocity = -3.0 * Vec3::Y;
        let mut ground = Body::plane(Vec3::Y, 0.0);
        let mut contact = Contact::new(&ball, &ground, -Vec3::Y, Vec3::ZERO, Vec3::Y);
        contact.solve(&mut ball, &mut ground);
        assert_eq!(ball.velocity, Vec3::ZERO);
        ball.apply_impulse(Vec3::ZERO, 8.0 * Vec3::Y);
        contact.solve(&mut ball, &mut ground);
        assert!(contact.normal_impulse.abs() < 1.0e-5);
        assert_eq!(ball.velocity, Vec3::Y);
    }

    #[test]
    fn free_rotation_precesses_without_moving_the_center_or_gaining_energy() {
        let mut body = Body::cuboid(Vec3::ZERO, 3.0, Vec3::new(1.0, 2.0, 3.0));
        body.velocity = Vec3::X;
        body.angular_velocity = Vec3::new(1.0, 2.0, 0.0);
        let energy = body.rotational_energy();
        body.advance_rotation(1.0 / 60.0);
        assert!(body.angular_velocity.z.abs() > 0.01);
        assert!(body.orientation.rotate(Vec3::Z).x > 0.03);
        assert!(body.rotational_energy() <= energy);
        assert_eq!(body.position, Vec3::ZERO);
    }
}
