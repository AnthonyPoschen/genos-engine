//! The terrain vehicle solver without a prescribed mesh hierarchy or camera.
use super::{Ground, Hull, Mat4, Obstacles, RoadCar, Vec3, VehicleLoadPoint};
use genos_json::Value;
use std::sync::Arc;

/// Four-wheel chassis for projects that attach their own implements and draws.
/// Local forward is -Z. The origin lies between the axles at road level.
#[derive(Clone)]
pub struct RoadVehicle(RoadCar);

#[derive(Clone, Copy)]
pub(super) struct SurfaceReference {
    grip: f32,
    film_mm: f32,
}

impl RoadCar {
    /// Set the road grip multiplier and additional water film in millimetres.
    /// Each update is relative to the configured tyres, even across repeated frames.
    pub fn set_contact_conditions(&mut self, grip_fraction: f32, water_mm: f32) {
        let Some(ride) = &mut self.ride else { return };
        let reference = self.dry_contact.get_or_insert(SurfaceReference {
            grip: ride.tune.grip,
            film_mm: self.tyres.film,
        });
        ride.tune.grip = reference.grip * grip_fraction.clamp(0., 1.);
        self.tyres.film = (reference.film_mm + water_mm.max(0.)).min(100.);
    }
}

impl RoadVehicle {
    /// Uses the same steering, suspension, tyre and drivetrain settings as `PreviewVehicle`.
    /// # Errors
    /// Returns a configuration error or a missing terrain contact.
    pub fn new(
        config: &Value,
        position: Vec3,
        yaw: f32,
        center: Vec3,
        half: Vec3,
        ground: &Ground<'_>,
    ) -> Result<Self, String> {
        let (mut car, ..) = crate::vehicle::configured_car(config, position, yaw, ground)?;
        if !center.length_squared().is_finite()
            || ![half.x, half.y, half.z]
                .iter()
                .all(|v| v.is_finite() && *v > 0.)
        {
            return Err("a road vehicle requires suspension and positive chassis extents".into());
        }
        car.set_body(center, half, None);
        if car.ride.is_none() {
            return Err("a road vehicle requires suspension".into());
        }
        Ok(Self(car))
    }

    /// Apply contact conditions relative to the configured tyre and road.
    /// A grip fraction of one and zero additional water restore dry settings.
    pub fn set_contact_conditions(&mut self, grip_fraction: f32, water_mm: f32) {
        self.0.set_contact_conditions(grip_fraction, water_mm);
    }

    /// Supply the terrain's labelled surfaces and the other vehicles in the scene.
    pub fn contacts(&mut self, obstacles: Option<Arc<Obstacles>>, parked: &[Hull]) {
        self.0.obstacles = obstacles;
        self.0.set_parked(parked);
    }

    /// Replace the entire payload. Use the mass centre as the support for rigid attachments.
    /// # Errors
    /// Rejects invalid masses, centres or forces without changing the current load.
    pub fn loads(&mut self, points: &[VehicleLoadPoint]) -> Result<(), &'static str> {
        self.0.set_loads(0., points)
    }

    /// Positive throttle goes forward. Positive steering turns right.
    pub fn step(&mut self, dt: f32, throttle: f32, steer: f32, brake: bool, ground: &Ground<'_>) {
        self.step_analog(dt, throttle, steer, f32::from(u8::from(brake)), ground);
    }

    pub fn step_analog(
        &mut self,
        dt: f32,
        throttle: f32,
        steer: f32,
        brake: f32,
        ground: &Ground<'_>,
    ) {
        self.0.step_with_trees(
            dt,
            throttle.clamp(-1., 1.),
            steer.clamp(-1., 1.),
            brake.clamp(0., 1.),
            ground,
            &mut [],
        );
    }
    /// Prediction can read collisions without fracturing structures or advancing
    /// the host's debris simulation when inputs replay.
    pub fn set_read_only_world(&mut self, enabled: bool) {
        self.0.read_only_world = enabled;
    }

    /// Borrow the host's collision world for this step only.
    #[allow(clippy::too_many_arguments)]
    pub fn step_on(
        &mut self,
        dt: f32,
        throttle: f32,
        steer: f32,
        brake: f32,
        ground: &Ground<'_>,
        obstacles: &Obstacles,
        parked: &[Hull],
    ) {
        self.set_parked(parked);
        self.0.input = (
            throttle.clamp(-1., 1.),
            steer.clamp(-1., 1.),
            brake.clamp(0., 1.),
        );
        self.0.advance(dt, None, ground, &mut [], Some(obstacles));
    }

    pub fn set_parked(&mut self, parked: &[Hull]) {
        self.0.set_parked(parked);
    }

    pub fn set_guard(&mut self, center: Vec3, half: Vec3) {
        self.0.set_guard(center, half);
    }

    /// # Errors
    /// Returns an error if the vehicle has no suspension or the impact
    /// configuration is invalid.
    pub fn enable_impacts(&mut self, config: &Value) -> Result<(), String> {
        self.0.enable_impacts(config)
    }

    pub fn hull(&self) -> Hull {
        let Some(hull) = self.0.hull() else {
            unreachable!("RoadVehicle::new installs a validated chassis")
        };
        hull
    }

    pub fn velocity(&self) -> Vec3 {
        self.0.velocity()
    }

    pub fn steering(&self) -> f32 {
        self.0.steering
    }

    /// Restore a replicated road pose. Discard stale impulses and partial ticks.
    ///
    /// # Errors
    /// Returns an error for a non-finite pose, speed or steering input, or if
    /// the axles or suspension cannot resolve ground support.
    pub fn reset(
        &mut self,
        position: Vec3,
        yaw: f32,
        pitch: f32,
        speed: f32,
        steer: f32,
        ground: &Ground<'_>,
    ) -> Result<(), &'static str> {
        let car = &mut self.0;
        car.present(position, [yaw, pitch], speed, steer, ground)?;
        self.clear_motion();
        Ok(())
    }

    /// Restore a rigid snapshot without projecting it onto local terrain.
    /// Angles are yaw, pitch and roll in radians. Velocity is in world space.
    ///
    /// # Errors
    /// Returns an error if the pose, steering input, squared velocity magnitude
    /// or forward speed is non-finite.
    pub fn reset_rigid(
        &mut self,
        position: Vec3,
        angles: [f32; 3],
        velocity: Vec3,
        steer: f32,
    ) -> Result<(), &'static str> {
        if !velocity.length_squared().is_finite() {
            return Err("non-finite vehicle velocity");
        }
        let (sin, cos) = angles[0].sin_cos();
        let speed = velocity.dot(Vec3::new(sin, 0., -cos));
        self.0.present_rigid(position, angles, speed, steer)?;
        self.clear_motion();
        let right = self.0.axes().1;
        self.0.slide = right * velocity.dot(right);
        self.0.handling.vertical = velocity.y;
        Ok(())
    }

    /// Correct a prediction at the corresponding tick. Preserve suspension travel,
    /// angular velocity and tyre slip across small position and velocity errors.
    /// Use `reset_rigid` for a fresh spawn or a teleport.
    ///
    /// # Errors
    /// Returns an error if the corrected pose, squared velocity magnitude,
    /// forward speed or current steering input is non-finite.
    pub fn correct_rigid(
        &mut self,
        position: Vec3,
        angles: [f32; 3],
        velocity: Vec3,
    ) -> Result<(), &'static str> {
        let speed = self.speed();
        let ride = self.0.ride;
        let handling = self.0.handling;
        let reversal = self.0.reversal_span;
        self.reset_rigid(position, angles, velocity, self.steering())?;
        self.0.handling.angular = handling.angular;
        self.0.reversal_span = reversal;
        self.0.ride = ride;
        let change = (self.speed() - speed) / self.0.axles.radius;
        if let Some(ride) = &mut self.0.ride {
            for patch in &mut ride.patches {
                patch.spin.omega += change;
            }
        }
        Ok(())
    }

    fn clear_motion(&mut self) {
        let car = &mut self.0;
        car.resume_driving();
        car.handling = super::handling::Handling::default();
        car.slide = Vec3::ZERO;
        car.pending_s = 0.;
        car.release_pedals();
        car.blocked = false;
        car.hit = None;
        car.tree_hit = None;
        car.missing_ground = false;
        car.foliage.clear();
        let Some(ride) = &mut car.ride else {
            unreachable!("RoadVehicle::new requires suspension")
        };
        for patch in &mut ride.patches {
            patch.spin.omega = car.speed / car.axles.radius;
        }
    }

    pub fn park(&mut self) {
        self.0.park();
    }
    pub fn body(&self) -> Mat4 {
        self.0.pose.body
    }
    /// Whether a solid contact blocked motion on the last step.
    pub fn blocked(&self) -> bool {
        self.0.blocked
    }
    pub fn speed(&self) -> f32 {
        self.0.speed()
    }
    pub fn yaw(&self) -> f32 {
        self.0.yaw()
    }
    /// Front left, front right, rear left, rear right. Mesh outside faces +X.
    pub fn wheels(&self) -> [Mat4; 4] {
        self.0.wheels().map(Mat4::from_cols)
    }
    fn suspension(&self) -> &super::Suspension {
        let Some(ride) = &self.0.ride else {
            unreachable!("RoadVehicle::new requires suspension")
        };
        ride
    }

    pub fn wheel_loads_n(&self) -> [f32; 4] {
        self.suspension().loads
    }
    pub fn mass_kg(&self) -> f32 {
        self.suspension().tune.mass_kg
    }
    pub fn center_of_mass(&self) -> Vec3 {
        self.suspension().cg
    }
    pub fn readout(&self, key: &str) -> Value {
        self.0.readout(key)
    }
}
