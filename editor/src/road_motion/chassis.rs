//! The terrain vehicle solver without a prescribed mesh hierarchy or camera.
use super::{Ground, Hull, Mat4, Obstacles, RoadCar, Vec3, VehicleLoadPoint};
use genos_json::Value;
use std::sync::Arc;

/// Four-wheel chassis for projects that attach their own implements and draws.
/// Local forward is -Z. The origin lies between the axles at road level.
#[derive(Clone)]
pub struct RoadVehicle(RoadCar);

impl RoadVehicle {
    /// Uses the same steering, suspension, tyre and drivetrain settings as PreviewVehicle.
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
        if car.ride.is_none()
            || !center.length_squared().is_finite()
            || ![half.x, half.y, half.z]
                .iter()
                .all(|v| v.is_finite() && *v > 0.)
        {
            return Err("a road vehicle requires suspension and positive chassis extents".into());
        }
        car.set_body(center, half, None);
        Ok(Self(car))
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
        self.0.step_with_trees(
            dt,
            throttle.clamp(-1., 1.),
            steer.clamp(-1., 1.),
            f32::from(u8::from(brake)),
            ground,
            &mut [],
        );
    }
    pub fn park(&mut self) {
        self.0.park();
    }
    pub fn body(&self) -> Mat4 {
        self.0.pose.body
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
    pub fn wheel_loads_n(&self) -> [f32; 4] {
        self.0.ride.as_ref().expect("suspended chassis").loads
    }
    pub fn mass_kg(&self) -> f32 {
        self.0
            .ride
            .as_ref()
            .expect("suspended chassis")
            .tune
            .mass_kg
    }
    pub fn center_of_mass(&self) -> Vec3 {
        self.0.ride.as_ref().expect("suspended chassis").cg
    }
    pub fn readout(&self, key: &str) -> Value {
        self.0.readout(key)
    }
}
