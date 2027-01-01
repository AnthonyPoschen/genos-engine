//! Project-owned loads, in the same local frame as the wheel hardpoints.
use super::{Mat4, Pose, RoadCar, Suspension, Vec3};
use genos_physics::Body;

const DT: f32 = 1. / 120.;

/// One supported share of a payload. For multiple contacts split the mass
/// between them and supply the same mass centre for each.
#[derive(Clone, Copy, Debug)]
pub struct VehicleLoadPoint {
    /// Mass currently borne by this vehicle, in kilograms.
    pub mass_kg: f32,
    /// Contact with the vehicle, in local metres.
    pub support: Vec3,
    /// Centre of the carried mass, in local metres.
    pub center: Vec3,
    /// Additional contact force on the vehicle in local newtons, excluding
    /// gravity. Negative Y compresses the springs.
    pub force_n: Vec3,
}

#[derive(Clone, Default)]
pub(super) struct Payload {
    points: Vec<VehicleLoadPoint>,
    seconds: f32,
    presented: Option<Presented>,
}

#[derive(Clone)]
struct Presented {
    local: Mat4,
    vertical: f32,
    angular: Vec3,
    velocity: Vec3,
    pending: f32,
}

fn square(v: Vec3) -> Vec3 {
    Vec3::new(v.x * v.x, v.y * v.y, v.z * v.z)
}

impl Payload {
    // A cuboid contributes m * half_extent² / 3 along each coordinate.
    // Add the parallel-axis terms around the combined centre of mass.
    pub(super) fn inertia(&self, ride: &Suspension, half: Vec3) -> Vec3 {
        if self.points.is_empty() {
            return half;
        }
        let mut moment = square(ride.curb_cg - ride.cg) * ride.curb_mass;
        for p in &self.points {
            moment += square(p.center - ride.cg) * p.mass_kg;
        }
        let dims = (square(half) * ride.curb_mass + moment * 3.) / ride.tune.mass_kg;
        Vec3::new(dims.x.sqrt(), dims.y.sqrt(), dims.z.sqrt())
    }

    pub(super) fn apply(&self, ride: &Suspension, body: &mut Body, dt: f32) {
        let reaction = ride.loads.iter().sum::<f32>() / ride.tune.mass_kg;
        for p in &self.points {
            let arm = body.orientation.rotate(p.support - ride.cg);
            let impulse = body.orientation.rotate(p.force_n) * dt;
            if let Some(wheel) = ride.tune.wheel {
                ride.apply_chassis(body, wheel, arm, impulse);
            } else {
                body.apply_impulse(arm, impulse);
            }
            // Gravity already acts on the combined mass. Shift just its
            // reaction to the contact. In free flight there is no reaction.
            let weight = Vec3::Y * (reaction * p.mass_kg * dt);
            body.apply_impulse(body.orientation.rotate(p.center - p.support), weight);
            body.apply_impulse(Vec3::ZERO, -weight);
        }
    }
}

impl RoadCar {
    /// # Errors
    /// Rejects negative time or mass, non-finite values, arithmetic overflow
    /// and nonempty loads on a vehicle without suspension.
    pub fn set_loads(
        &mut self,
        seconds: f32,
        points: &[VehicleLoadPoint],
    ) -> Result<(), &'static str> {
        if !seconds.is_finite() || seconds < 0. {
            return Err("invalid payload time");
        }
        let Some(ride) = &mut self.ride else {
            return if points.is_empty() {
                Ok(())
            } else {
                Err("a vehicle load needs suspension")
            };
        };
        let mut mass = ride.curb_mass;
        let mut moment = ride.curb_cg * mass;
        for p in points {
            if !p.mass_kg.is_finite()
                || p.mass_kg < 0.
                || ![p.support, p.center, p.force_n]
                    .iter()
                    .all(|v| v.length_squared().is_finite())
            {
                return Err("invalid vehicle payload");
            }
            mass += p.mass_kg;
            moment += p.center * p.mass_kg;
        }
        if !mass.is_finite() || !moment.length_squared().is_finite() {
            return Err("vehicle payload overflow");
        }
        ride.cg = if points.is_empty() {
            ride.curb_cg
        } else {
            moment / mass
        };
        ride.tune.mass_kg = mass;
        ride.tune.cg_height_m = ride.cg.y;
        self.payload.points.clear();
        self.payload.points.extend_from_slice(points);
        self.payload.seconds = seconds;
        Ok(())
    }

    pub(super) fn resume_driving(&mut self) {
        if let Some(frame) = self.payload.presented.take() {
            self.handling.vertical = frame.vertical;
            self.handling.angular = self.pose.road.transform_vector(frame.angular);
        }
    }

    // The caller drives the road frame. Solve only heave, pitch and roll
    // relative to it, using the driven vehicle's tyres, springs and damping.
    pub(super) fn present_ride(&mut self, mut pose: Pose) -> Result<Pose, &'static str> {
        let Some(mut ride) = self.ride else {
            return Ok(pose);
        };
        if self.payload.points.is_empty() && self.payload.presented.is_none() {
            self.ride = Some(Suspension::new(ride.tune, &pose, &self.axles));
            return Ok(pose);
        }
        let velocity = pose.body.transform_vector(-Vec3::Z) * self.speed;
        let mut frame = self.payload.presented.take().unwrap_or(Presented {
            local: Mat4::IDENTITY,
            vertical: 0.,
            angular: Vec3::ZERO,
            velocity,
            pending: 0.,
        });
        frame.pending += self.payload.seconds.min(1.);
        let change = velocity - frame.velocity;
        let accel = Vec3::new(
            change.dot(pose.body.transform_vector(Vec3::X)),
            0.,
            change.dot(pose.body.transform_vector(Vec3::Z)),
        ) / frame.pending.max(DT);
        // A network correction cannot transmit more torque through the
        // ground than the tyres can supply.
        let accel = accel / (accel.length() / (ride.tune.grip * 9.81)).max(1.);
        // The presentation body moves in local coordinates. Sample at the
        // replicated world pose and leave planar motion to the network.
        let gravity_y = genos_math::curvature::acceleration(
            pose.body.transform_point(ride.cg), velocity, genos_physics::GRAVITY.y,
        ).y;
        let mut local = pose.clone();
        while frame.pending >= DT - 1e-6 {
            frame.pending -= DT;
            frame.velocity = velocity;
            let mut body = self.chassis(&ride, frame.local);
            body.velocity = Vec3::Y * frame.vertical;
            body.angular_velocity = frame.angular;
            self.payload.apply(&ride, &mut body, DT);
            body.velocity.y += gravity_y * DT;
            ride.support(&self.axles, &mut local, &mut body, &|_| Some(0.), DT)
                .ok_or("missing local support")?;
            // The route supplies acceleration but no individual tyre forces.
            // Share the required impulse by normal load at the four contacts.
            let total = ride.loads.iter().sum::<f32>();
            if total > 0. {
                let impulse = accel * (ride.tune.mass_kg * DT / total);
                for (i, patch) in ride.patches.into_iter().enumerate() {
                    ride.apply_contact(&mut body, i, patch, impulse * ride.loads[i]);
                }
            }
            if let Some(wheel) = ride.tune.wheel {
                ride.compliant_support(wheel, &mut body, self.axles.track, DT, gravity_y);
                ride.advance_wheels(wheel, &mut body, DT);
            }
            body.angular_velocity.y = 0.;
            body.advance_rotation(DT);
            frame.vertical = body.velocity.y;
            frame.angular = body.angular_velocity;
            let height = body.position.y + frame.vertical * DT - body.orientation.rotate(ride.cg).y;
            let nose = body.orientation.rotate(-Vec3::Z);
            let yaw = nose.x.atan2(-nose.z);
            frame.local = Mat4::from_translation(Vec3::Y * height)
                * Mat4::from_axis_angle(Vec3::Y, yaw)
                * Mat4::from_quat(body.orientation);
        }
        pose.body = pose.body * frame.local;
        self.ride = Some(ride);
        // After unloading, let the springs settle before releasing the
        // presentation solver back to the unloaded road pose.
        if !self.payload.points.is_empty()
            || ride.offset.length_squared() > 1e-8
            || frame.vertical.abs() > 1e-4
            || frame.angular.length_squared() > 1e-8
            || ride.wheel_speed.iter().any(|speed| speed.abs() > 1e-4)
        {
            self.payload.presented = Some(frame);
        }
        Ok(pose)
    }
}

#[cfg(test)]
mod tests;
