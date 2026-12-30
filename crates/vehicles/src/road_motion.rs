//! Vehicle motion on a terrain heightfield.
mod contact;
mod chassis;
pub use chassis::RoadVehicle;
mod handling;
mod impact;
mod payload;
pub use payload::VehicleLoadPoint;
mod suspension;
mod telemetry;
mod traction;
mod trees;
#[cfg(test)]
mod tree_tests;
#[cfg(test)]
mod tumble;
mod tyre;
use suspension::Suspension;
pub(super) use suspension::{Tuning, TyreSpring, WheelTuning};

use genos_foliage::{tree::Tree, Contact};
use genos_math::f32_from_f64;
use genos_scene::{Mat4, Vec2, Vec3};
use genos_terrain::collision::{Hull, Obstacles};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

type Ground<'a> = dyn Fn(Vec3) -> Option<f32> + 'a;

#[derive(Clone)]
struct Axles {
    rear_steer: bool,
    wheelbase: f32,
    track: f32,
    radius: f32,
}

#[derive(Clone)]
struct Pose {
    road: Mat4,
    body: Mat4,
    hubs: [Vec3; 4],
}

impl Axles {
    fn offsets(&self) -> [Vec3; 4] {
        let side = Vec3::X * (0.5 * self.track);
        let back = Vec3::Z * (0.5 * self.wheelbase);
        [-back - side, -back + side, back - side, back + side]
    }

    fn contacts(&self, body: Mat4, layer: f32, ground: &Ground<'_>) -> Option<[Vec3; 4]> {
        let mut points = self.offsets().map(|offset| body.transform_point(offset));
        for point in &mut points {
            point.y = ground(Vec3::new(point.x, layer, point.z))?;
        }
        Some(points)
    }

    fn place(&self, eye: Vec3, yaw: f32, ground: &Ground<'_>) -> Option<Pose> {
        let center = Vec3::new(eye.x, ground(eye)?, eye.z);
        let level = Mat4::from_translation(center) * Mat4::from_axis_angle(Vec3::Y, -yaw);
        let [fl, fr, rl, rr] = self.contacts(level, eye.y, ground)?;
        let grade = ((fl.y - rl.y) + (fr.y - rr.y)) / (2.0 * self.wheelbase);
        let crossfall = ((fr.y - fl.y) + (rr.y - rl.y)) / (2.0 * self.track);
        let pitch = grade.atan();
        let bank = (crossfall * pitch.cos()).atan();
        let body =
            level * Mat4::from_axis_angle(Vec3::X, pitch) * Mat4::from_axis_angle(Vec3::Z, bank);
        let lift = body.transform_vector(Vec3::Y) * self.radius;
        let hubs = self.contacts(body, eye.y, ground)?.map(|hit| hit + lift);
        Some(Pose {
            road: body,
            body,
            hubs,
        })
    }

    fn wheel_paths(&self, curvature: f32) -> [Vec2; 4] {
        self.offsets().map(|offset| {
            let forward = 1.0 - offset.x * curvature;
            let fixed_z = if self.rear_steer { -0.5 } else { 0.5 } * self.wheelbase;
            let lateral = (fixed_z - offset.z) * curvature;
            Vec2::new(forward, lateral)
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Steering {
    pub inner_degrees: f32,
    pub lock_seconds: f32,
    pub return_seconds: Option<f32>,
}

#[derive(Clone)]
pub struct RoadCar {
    axles: Axles,
    ride: Option<Suspension>,
    payload: payload::Payload,
    pose: Pose,
    x: f64,
    z: f64,
    yaw: f32,
    speed: f32,
    rack: Steering,
    steering: f32,
    reversal_span: f32,
    roll: [f32; 4],
    bounds: Option<(Vec3, Vec3)>,
    guard: Option<(Vec3, Vec3)>,
    obstacles: Option<Arc<Obstacles>>,
    parked: Vec<Hull>,
    read_only_world: bool,
    pub blocked: bool,
    hit: Option<genos_terrain::collision::Hit>,
    tree_hit: Option<trees::TreeHit>,
    slide: Vec3,
    impact: Option<impact::Damage>,
    input: (f32, f32, f32),
    pedals: crate::preview::Pedals,
    missing_ground: bool,
    tyres: traction::Profile,
    dry_contact: Option<chassis::SurfaceReference>,
    drive: traction::Drive,
    handling: handling::Handling,
    pending_s: f32,
    foliage: Vec<(f32, [Contact; 4])>,
}

impl RoadCar {
    pub fn new(
        eye: Vec3,
        yaw: f32,
        wheelbase: f32,
        track: f32,
        radius: f32,
        ground: &Ground<'_>,
    ) -> Option<Self> {
        if wheelbase <= 0.0 || track <= 0.0 || radius <= 0.0 {
            return None;
        }
        let axles = Axles {
            rear_steer: false,
            wheelbase,
            track,
            radius,
        };
        Some(Self {
            pose: axles.place(eye, yaw, ground)?,
            axles,
            ride: None,
            payload: payload::Payload::default(),
            x: f64::from(eye.x),
            z: f64::from(eye.z),
            yaw,
            speed: 0.0,
            rack: Steering {
                inner_degrees: 37.,
                lock_seconds: 0.8,
                return_seconds: Some(0.38),
            },
            steering: 0.0,
            reversal_span: 0.,
            roll: [0.0; 4],
            bounds: None,
            guard: None,
            obstacles: None,
            parked: Vec::new(),
            read_only_world: false,
            blocked: false,
            hit: None,
            tree_hit: None,
            slide: Vec3::ZERO,
            impact: None,
            input: (0., 0., 0.),
            pedals: crate::preview::Pedals::default(),
            missing_ground: false,
            tyres: traction::Profile::default(),
            dry_contact: None,
            drive: traction::Drive::default(),
            handling: handling::Handling::default(),
            pending_s: 0.,
            foliage: Vec::new(),
        })
    }

    pub fn set_rear_steering(&mut self, rear: bool) {
        self.axles.rear_steer = rear;
    }

    pub(crate) fn set_steering(&mut self, rack: Steering) {
        self.rack = rack;
    }

    pub(crate) fn suspend(&mut self, tuning: Tuning) {
        self.ride = Some(Suspension::new(tuning, &self.pose, &self.axles));
    }

    pub fn suspension(&self) -> Option<&Suspension> {
        self.ride.as_ref()
    }

    pub fn set_body(&mut self, center: Vec3, half: Vec3, obstacles: Option<Arc<Obstacles>>) {
        self.bounds = Some((center, half));
        self.obstacles = obstacles;
    }

    pub fn roof_height(&self) -> Option<f32> {
        self.bounds.map(|(center, half)| center.y + half.y)
    }

    pub fn hull(&self) -> Option<Hull> {
        self.bounds
            .map(|(center, half)| Hull::new(self.pose.body, center, half))
    }

    pub fn set_parked(&mut self, parked: &[Hull]) {
        self.parked.clear();
        self.parked.extend_from_slice(parked);
    }

    pub fn release_pedals(&mut self) {
        self.pedals = crate::preview::Pedals::default();
        self.input = (0., 0., 0.);
    }

    pub fn park(&mut self) {
        self.release_pedals();
        if let Some(ride) = &mut self.ride {
            for patch in &mut ride.patches {
                patch.torque_nm = 0.;
                patch.spin = genos_physics::tyre::Spin::default();
            }
        }
        self.speed = 0.0;
        self.slide = Vec3::ZERO;
    }

    fn steer(&mut self, input: f32, dt: f32) {
        let target = input.clamp(-1., 1.);
        let lock = self.rack.lock_seconds * (1. + 0.3 * (self.speed.abs() / 23.).min(1.));
        let time = if target == 0. { self.rack.return_seconds.unwrap_or(lock) } else { lock };
        // Cross the centre on a straight line between the current angle
        // and its mirror. The tap curve resumes outside that interval.
        if target * self.steering < 0. && self.reversal_span == 0. {
            self.reversal_span = self.steering.abs().min(target.abs());
        }
        let step = dt / time;
        self.steering += (target - self.steering).clamp(-step, step);
        if self.steering.abs() >= self.reversal_span || (target == 0. && self.steering == 0.) {
            self.reversal_span = 0.;
        }
    }

    pub fn steering_lock(&self) -> f32 {
        self.steering * (0.08 + 0.92 * self.steering.abs().max(self.reversal_span))
    }

    pub fn inner_degrees(&self) -> f32 {
        self.rack.inner_degrees * self.steering_lock()
    }

    fn rack_curvature(&self) -> f32 {
        let tangent = self.inner_degrees().to_radians().tan();
        tangent / (self.axles.wheelbase + 0.5 * self.axles.track * tangent.abs())
    }

    pub fn pedal_pressure(&self) -> (f32, f32) {
        (self.input.0, self.input.2)
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn yaw(&self) -> f32 {
        self.yaw
    }

    pub fn body(&self) -> [f32; 16] {
        self.pose.body.cols
    }

    /// At speed a wheel can cross a trunk between frames. Keep its path at the
    /// contact solver's time resolution so the plant sees each load once.
    pub fn foliage_steps(&self) -> impl Iterator<Item = (f32, &[Contact])> {
        self.foliage.iter().map(|(dt, wheels)| (*dt, wheels.as_slice()))
    }

    pub fn stationary_contacts(&mut self, dt: f32) {
        self.foliage.clear();
        self.foliage.push((dt, self.foliage_contacts(Vec3::ZERO)));
    }

    fn foliage_contacts(&self, velocity: Vec3) -> [Contact; 4] {
        let mass = self.ride.as_ref().map_or_else(
            || self.tyres.tyre.reference_n / genos_physics::GRAVITY.y.abs(),
            |ride| ride.tune.mass_kg * 0.25,
        );
        std::array::from_fn(|i| Contact {
            center: self.hub(i),
            radius: self.axles.radius,
            velocity,
            mass,
        })
    }

    fn hub(&self, i: usize) -> Vec3 {
        if let Some(ride) = &self.ride {
            let center = self.axles.offsets()[i] + Vec3::Y * (self.axles.radius + ride.travel[i]);
            self.pose.body.transform_point(center)
        } else {
            self.pose.hubs[i]
        }
    }

    /// For a single rigid mesh, account for changes in tyre
    /// deflection in the drawing only. At zero load the correction stops
    /// growing, so an airborne wheel still separates from the ground.
    pub fn drawn_travel(&self, i: usize) -> f32 {
        let Some(ride) = &self.ride else { return 0. };
        let travel = ride.travel[i];
        let Some(wheel) = ride.tune.wheel else { return travel; };
        if wheel.rim_radius_m.is_some() {
            return travel;
        }
        let nominal = wheel.tyre.depth(ride.curb_load[i]);
        (travel + ride.deflection[i] - nominal).clamp(-ride.tune.droop_m, ride.tune.bump_m)
    }

    fn tyre_radius_change(&self, i: usize, ride: &Suspension, wheel: WheelTuning) -> f32 {
        let Some(rim) = wheel.rim_radius_m else { return 0. };
        let nominal = wheel.tyre.depth(ride.curb_load[i]);
        (nominal - ride.deflection[i]).max(rim - self.axles.radius)
    }

    /// Scale the tyre vertically about its hub before drawing, leaving
    /// the rim, linkage and suspension travel independent of tyre load.
    pub fn wheel_part(&self, i: usize, mut pose: Mat4, extent: f32) -> Mat4 {
        let Some(ride) = &self.ride else { return pose };
        let Some(wheel) = ride.tune.wheel else { return pose };
        let Some(rim) = wheel.rim_radius_m else { return pose };
        if extent > rim + 1e-5 {
            let scale = 1. + self.tyre_radius_change(i, ride, wheel) / self.axles.radius;
            for index in [1, 5, 9] {
                pose.cols[index] *= scale;
            }
        }
        pose
    }

    /// Front left, front right, rear left, rear right. Each mesh faces local +X.
    pub fn wheels(&self) -> [[f32; 16]; 4] {
        let paths = self.axles.wheel_paths(self.rack_curvature());
        std::array::from_fn(|i| {
            let mut wheel = if self.ride.is_some() { self.pose.body } else { self.pose.road };
            let hub = if self.ride.is_some() {
                let center = self.axles.offsets()[i] + Vec3::Y * (self.axles.radius + self.drawn_travel(i));
                self.pose.body.transform_point(center)
            } else {
                self.pose.hubs[i]
            };
            wheel.cols[12..15].copy_from_slice(&[hub.x, hub.y, hub.z]);
            let turn = paths[i].y.atan2(paths[i].x);
            let face = if i % 2 == 0 { PI } else { 0.0 };
            (wheel
                * Mat4::from_axis_angle(Vec3::Y, -turn)
                * Mat4::from_axis_angle(Vec3::X, -self.roll[i])
                * Mat4::from_axis_angle(Vec3::Y, face))
            .cols
        })
    }

    fn braking_rate(&self, drag: f32) -> f32 {
        let coast = (1.25 + drag).min(9.);
        coast + self.input.2 * (9. - coast)
    }

    // Model-only previews without suspension follow the authoring surface.
    fn preview(&mut self, dt: f32, ground: &Ground<'_>, trees: &mut [&mut Tree]) {
        let (throttle, _, brake) = self.input;
        let drag = 0.0035 * self.speed.powi(2);
        let speed = if brake > 0. || throttle == 0. || self.speed * throttle < 0. {
            let rate = if brake > 0. {
                self.braking_rate(drag)
            } else if throttle == 0. {
                1.25 + drag
            } else {
                7.
            };
            self.speed - self.speed.clamp(-rate * dt, rate * dt)
        } else {
            (self.speed + (4.5 * throttle - drag.copysign(self.speed)) * dt).clamp(-9., 34.)
        };
        let travel = f32::midpoint(self.speed, speed) * dt;
        let turn = self.rack_curvature() * travel;
        let (sin, cos) = (self.yaw + 0.5 * turn).sin_cos();
        let lateral = 0.5 * self.axles.wheelbase * turn;
        let x = self.x + f64::from(travel * sin + lateral * cos);
        let z = self.z + f64::from(-travel * cos + lateral * sin);
        let eye = Vec3::new(f32_from_f64(x), self.pose.body.cols[13], f32_from_f64(z));
        let Some(pose) = self.axles.place(eye, self.yaw + turn, ground) else {
            self.missing_ground = true;
            self.speed = 0.;
            return;
        };
        let (fraction, speed, slide) = self.preview_sweep(pose.body, travel, speed, trees);
        let turn = turn * fraction;
        let travel = travel * fraction;
        if fraction < 1. || slide != Vec3::ZERO {
            let x = self.x + (x - self.x) * f64::from(fraction) + f64::from(slide.x);
            let z = self.z + (z - self.z) * f64::from(fraction) + f64::from(slide.z);
            let location = Vec3::new(f32_from_f64(x), eye.y, f32_from_f64(z));
            let Some(pose) = self.axles.place(location, self.yaw + turn, ground) else {
                self.missing_ground = true;
                self.speed = 0.;
                return;
            };
            self.pose = pose;
            self.x = x;
            self.z = z;
        } else {
            self.pose = pose;
            self.x = x;
            self.z = z;
        }
        self.yaw += turn;
        self.speed = speed;
        self.roll_by(travel);
    }

    /// # Errors
    /// Returns an error for a non-finite pose, speed or steering input, or if
    /// the axles or suspension cannot resolve ground support.
    pub fn present(
        &mut self,
        center: Vec3,
        [yaw, pitch]: [f32; 2],
        speed: f32,
        steer: f32,
        ground: &Ground<'_>,
    ) -> Result<(), &'static str> {
        self.present_pose(center, [yaw, pitch, 0.], speed, steer, Some(ground))
    }

    /// # Errors
    /// Returns an error if the pose, speed or steering input is non-finite.
    pub fn present_rigid(
        &mut self,
        center: Vec3,
        angles: [f32; 3],
        speed: f32,
        steer: f32,
    ) -> Result<(), &'static str> {
        self.present_pose(center, angles, speed, steer, None)
    }

    fn present_pose(
        &mut self,
        center: Vec3,
        [yaw, pitch, roll]: [f32; 3],
        speed: f32,
        steer: f32,
        terrain: Option<&Ground<'_>>,
    ) -> Result<(), &'static str> {
        if ![center.x, center.y, center.z, yaw, pitch, roll, speed, steer].into_iter().all(f32::is_finite) {
            return Err("non-finite vehicle pose");
        }
        // Local terrain supplies slope only. A different streamed level of
        // detail must never move the supplied chassis centre.
        let pose = if let Some(ground) = terrain.filter(|_| pitch == 0.) {
            let base = ground(center);
            self.axles.place(center, yaw, &|p| {
                Some(base.zip(ground(p)).map_or(center.y, |(origin, y)| center.y + (y - origin)))
            }).ok_or("cannot place vehicle")?
        } else {
            let body = Mat4::from_translation(center)
                * Mat4::from_axis_angle(Vec3::Y, -yaw)
                * Mat4::from_axis_angle(Vec3::X, pitch)
                * Mat4::from_axis_angle(Vec3::Z, roll);
            let hubs = self.axles.offsets().map(|p| body.transform_point(p + Vec3::Y * self.axles.radius));
            Pose { body, road: body, hubs }
        };
        let old = self.pose.body.transform_point(Vec3::ZERO);
        let travel = (center - old).dot(pose.body.transform_vector(-Vec3::Z));
        self.x = f64::from(center.x);
        self.z = f64::from(center.z);
        self.yaw = yaw;
        self.speed = speed;
        self.reversal_span = 0.;
        self.steering = steer.clamp(-1., 1.);
        self.pose = if terrain.is_some() {
            self.present_ride(pose)?
        } else {
            self.resume_driving();
            if let Some(ride) = &mut self.ride {
                let mut fresh = Suspension::new(ride.tune, &pose, &self.axles);
                fresh.curb_mass = ride.curb_mass;
                fresh.curb_cg = ride.curb_cg;
                fresh.curb_load = ride.curb_load;
                fresh.cg = ride.cg;
                *ride = fresh;
            }
            pose
        };
        if travel.abs() <= self.axles.wheelbase {
            self.roll_by(travel);
        }
        Ok(())
    }

    fn roll_by(&mut self, travel: f32) {
        let paths = self.axles.wheel_paths(self.rack_curvature());
        for (roll, path) in self.roll.iter_mut().zip(paths) {
            *roll = (*roll + travel * path.length() / self.axles.radius) % TAU;
        }
    }

    #[cfg(test)]
    fn step(&mut self, dt: f32, throttle: f32, steer: f32, brake: bool, ground: &Ground<'_>) {
        self.step_with_trees(dt, throttle, steer, f32::from(u8::from(brake)), ground, &mut []);
    }

    /// Positive throttle drives forward along local -Z. Positive steering turns right.
    pub fn step_with_trees(
        &mut self,
        dt: f32,
        throttle: f32,
        steer: f32,
        brake: f32,
        ground: &Ground<'_>,
        trees: &mut [&mut Tree],
    ) {
        self.input = (throttle, steer, brake);
        self.step_driver(dt, None, ground, trees);
    }

    pub fn step_driver(
        &mut self,
        dt: f32,
        driver: Option<crate::preview::DriveInput>,
        ground: &Ground<'_>,
        trees: &mut [&mut Tree],
    ) {
        let obstacles = self.obstacles.clone();
        self.advance(dt, driver, ground, trees, obstacles.as_deref());
    }

    fn advance(
        &mut self,
        dt: f32,
        driver: Option<crate::preview::DriveInput>,
        ground: &Ground<'_>,
        trees: &mut [&mut Tree],
        obstacles: Option<&Obstacles>,
    ) {
        self.resume_driving();
        self.foliage.clear();
        self.handling.rubble_delta = Vec3::ZERO;
        if let Some(impact) = self.impact.as_mut() {
            impact.force_n = 0.;
        }
        let surface = |p: Vec3| {
            let y = ground(p)?;
            Some(
                obstacles
                    .as_ref()
                    .and_then(|i| i.rubble_height(Vec3::new(p.x, y, p.z), p.y))
                    .unwrap_or(y),
            )
        };
        // Contact impulses, damping and traction use the same step at every frame rate.
        let mut remaining = dt.min(1.0) + self.pending_s;
        if self.ride.is_some() && remaining < 1. / 120. - 1e-6 {
            self.pending_s = remaining;
            return;
        }
        self.blocked = false;
        self.hit = None;
        while remaining > 1e-6 {
            if self.ride.is_some() && remaining < 1. / 120. - 1e-6 {
                break;
            }
            let tick = remaining.min(1.0 / 120.0);
            remaining -= tick;
            if let Some(command) = driver {
                let (gas, brake) = self.pedals.advance(command, tick);
                self.input = (gas, command.steer, brake);
            }
            self.steer(self.input.1, tick);
            self.missing_ground = false;
            if let Some(ride) = self.ride {
                if self
                    .integrate(tick, ride, ground, &surface, trees, obstacles)
                    .is_none()
                {
                    self.missing_ground = true;
                    self.park();
                }
            } else {
                self.preview(tick, ground, trees);
            }
            self.foliage
                .push((tick, self.foliage_contacts(self.velocity())));
        }
        self.pending_s = remaining;
    }
}

#[cfg(test)]
mod tests {
    use super::RoadCar;
    use genos_scene::{Mat4, Vec3};
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn the_bumper_stops_at_a_thin_rail_and_can_back_out() -> Result<(), String> {
        use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
        use genos_terrain::collision::Obstacles;
        use std::sync::Arc;

        let mut index = Obstacles::default();
        index.add_model(&GltfScene {
            meshes: vec![GltfMesh {
                primitives: vec![Primitive {
                    positions: vec![[-8., 0.6, -8.], [8., 0.6, -8.], [0., 0.8, -8.]],
                    indices: vec![0, 1, 2],
                    ..Primitive::default()
                }],
                ..GltfMesh::default()
            }],
            instances: vec![MeshInstance {
                node_name: Some("rail.solid".to_owned()),
                transform: Mat4::IDENTITY.cols,
                mesh: 0,
                skin: None,
            }],
            ..GltfScene::default()
        })?;
        index.build();
        let flat = |_: Vec3| Some(0.);
        let mut car = RoadCar::new(Vec3::ZERO, 0., 3., 2., 0.5, &flat).ok_or("flat ground")?;
        car.set_body(Vec3::Y, Vec3::new(1., 0.8, 2.), Some(Arc::new(index)));
        car.speed = 34.;
        for _ in 0..3 {
            car.step(0.4, 1., 0., false, &flat);
            assert!(car.blocked && car.speed().abs() < 1e-5);
            assert!((-6.0..-5.98).contains(&car.body()[14]));
        }
        car.step(0.5, -1., 0., false, &flat);
        assert!(!car.blocked && car.speed() < 0. && car.body()[14] > -5.5);
        Ok(())
    }

    #[test]
    fn a_right_angle_faces_east_and_keeps_the_wheel_faces_outside() -> Result<(), &'static str> {
        let eye = Vec3::new(22000.0, 100.0, 0.0);
        let flat = |_: Vec3| Some(10.0);
        let mut car = RoadCar::new(eye, FRAC_PI_2, 3.0, 2.0, 0.5, &flat).ok_or("flat ground")?;
        let body = Mat4::from_cols(car.body());
        assert!((body.transform_vector(-Vec3::Z) - Vec3::X).length() < 1e-5);
        let corners = [(1.5, -1.0), (1.5, 1.0), (-1.5, -1.0), (-1.5, 1.0)];
        for (wheel, (x, z)) in car.wheels().into_iter().zip(corners) {
            let hub = Mat4::from_cols(wheel).transform_point(Vec3::ZERO);
            assert!((hub - Vec3::new(eye.x + x, 10.5, z)).length() < 1e-4);
            assert!(wheel[2] * z > 0.999);
        }
        for _ in 0..60 {
            car.step(1.0 / 60.0, 0.01, 0.0, false, &flat);
        }
        assert!(car.body()[12] > eye.x + 0.01);
        Ok(())
    }

    #[test]
    fn presented_vehicle_tracks_the_external_center_and_rolls_only_with_motion() -> Result<(), &'static str> {
        let origin = Vec3::new(22_000., 3., -140.);
        let mut car = super::ride_tests::truck_at(origin)?;
        let center = origin - Vec3::Z * 0.25;
        car.present(center, [0., 0.], 4., 1., &|_| None)?;
        let body = Mat4::from_cols(car.body());
        assert!((body.transform_point(Vec3::ZERO) - center).length() < 1e-5);
        let [fl, fr, rl, rr] = car.wheels();
        assert!(fr[2] > -fl[2] && fl[2] < -0.1);
        assert!(rl[6] < -0.4 && rr[6] < -0.4);
        car.present(center, [0., 0.], 4., 1., &|_| None)?;
        assert!((car.wheels()[3][6] - rr[6]).abs() < 1e-5);
        car.present(origin, [0., 0.], -4., 1., &|_| None)?;
        assert!(car.wheels()[3][6].abs() < 1e-5);
        car.present(center, [FRAC_PI_2, 0.], 0., 0., &|p| Some(0.2 * (p.x - origin.x)))?;
        let tilted = Mat4::from_cols(car.body());
        assert!((tilted.transform_point(Vec3::ZERO) - center).length() < 1e-5);
        assert!(tilted.transform_vector(-Vec3::Z).y > 0.15);
        car.present(center, [FRAC_PI_2, 0.5], 0., 0., &|_| Some(0.))?;
        let [front, _, rear, _] = car.wheels();
        assert!((front[13] - rear[13] - 3.3 * 0.5_f32.sin()).abs() < 0.001);
        Ok(())
    }

    #[test]
    fn accelerating_coasting_braking_and_reversing_roll_the_wheels() -> Result<(), &'static str> {
        let flat = |_: Vec3| Some(0.0);
        let mut car = RoadCar::new(Vec3::ZERO, 0.0, 3.0, 2.0, 0.5, &flat).ok_or("flat ground")?;
        car.step(0.3, 1.0, 0.0, false, &flat);
        let speed = car.speed();
        assert!(speed > 0.0 && car.body()[14] < 0.0);
        assert!(car.wheels().iter().all(|wheel| wheel[6] < -0.1));
        car.step(0.3, 0.0, 0.0, false, &flat);
        assert!(car.speed() > 0.0 && car.speed() < speed);
        car.step(0.3, 1.0, 0.0, true, &flat);
        assert!(car.speed().abs() < 1e-6);
        let stopped = car.body()[14];
        car.step(0.5, -1.0, 0.0, false, &flat);
        assert!(car.speed() < 0.0 && car.body()[14] > stopped);
        Ok(())
    }

    #[test]
    fn the_front_wheels_steer_right_and_reverse_changes_the_turn() -> Result<(), &'static str> {
        let flat = |_: Vec3| Some(0.0);
        let mut car = RoadCar::new(Vec3::ZERO, 0.0, 3.0, 2.0, 0.5, &flat).ok_or("flat ground")?;
        car.step(0.5, 0.0, 1.0, false, &flat);
        assert!(car.yaw().abs() < 1e-6);
        let [fl, fr, rl, rr] = car.wheels();
        assert!(fr[2] > -fl[2] && fl[2] < -0.1);
        assert!(rl[2].abs() < 1e-5 && rr[2].abs() < 1e-5);
        car.step(1.0, 1.0, 1.0, false, &flat);
        assert!(car.yaw() > 0.0 && car.body()[12] > 0.0);
        car.step(1.0, 0.0, 1.0, true, &flat);
        let heading = car.yaw();
        car.step(1.0, -1.0, 1.0, false, &flat);
        assert!(car.yaw() < heading);
        Ok(())
    }

    #[test]
    fn the_chassis_follows_the_grade_and_each_tyre_meets_uneven_ground() -> Result<(), &'static str>
    {
        let ramp = |p: Vec3| 12.0 + 0.35 * p.x - 0.15 * p.z + 0.04 * p.x * p.z;
        let ground = |p: Vec3| (p.y > 10.0).then(|| ramp(p));
        let eye = Vec3::new(0.0, 23.0, 0.0);
        let mut car = RoadCar::new(eye, 0.0, 3.0, 2.0, 0.5, &ground).ok_or("ramp")?;
        let up = Mat4::from_cols(car.body()).transform_vector(Vec3::Y);
        let normal = Vec3::new(-0.35, 1.0, 0.15).normalize();
        assert!((up - normal).length() < 1e-5);
        car.step(1.0, 1.0, 0.0, false, &ground);
        assert!(car.body()[13] > 12.0);
        let up = Mat4::from_cols(car.body()).transform_vector(Vec3::Y);
        for wheel in car.wheels() {
            let hub = Mat4::from_cols(wheel).transform_point(Vec3::ZERO);
            let contact = hub - up * 0.5;
            assert!((contact.y - ramp(contact)).abs() < 1e-4);
        }
        Ok(())
    }

    #[test]
    fn a_single_missing_contact_stops_travel_but_allows_backing_out() -> Result<(), &'static str> {
        let edge = |p: Vec3| (p.x <= 0.0 || p.z >= -3.0).then_some(0.0);
        let spawn = |z| RoadCar::new(Vec3::new(0.0, 0.0, z), 0.0, 3.0, 2.0, 0.5, &edge);
        assert!(spawn(-2.0).is_none());
        let mut car = spawn(0.0).ok_or("start before edge")?;
        car.step(1.0, 1.0, 0.0, false, &edge);
        let stopped = car.body()[14];
        assert!((-1.5..-1.3).contains(&stopped));
        assert!(car.speed().abs() < 1e-6);
        car.step(0.5, -1.0, 0.0, false, &edge);
        assert!(car.body()[14] > stopped);
        Ok(())
    }

    #[test]
    fn a_parked_car_settles_on_newly_loaded_terrain() -> Result<(), &'static str> {
        let mut car =
            RoadCar::new(Vec3::ZERO, 0.0, 3.0, 2.0, 0.5, &|_| Some(10.0)).ok_or("coarse ground")?;
        car.step(1.0 / 60.0, 0.0, 0.0, false, &|_| Some(9.0));
        assert!((car.body()[13] - 9.0).abs() < 1e-5);
        assert!(car.wheels().iter().all(|w| (w[13] - 9.5).abs() < 1e-5));
        Ok(())
    }
}

#[cfg(test)]
mod ride_tests;

#[cfg(test)]
mod traction_tests;
