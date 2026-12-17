//! Vehicle preview on the editor's resident heightfield.
mod suspension;
use suspension::Suspension;
pub(super) use suspension::Tuning;

use genos_math::f32_from_f64;
use genos_scene::{Mat4, Vec2, Vec3};
use genos_terrain::collision::{Hull, Obstacles};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

type Ground<'a> = dyn Fn(Vec3) -> Option<f32> + 'a;

#[derive(Clone)]
struct Axles {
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
            let lateral = (0.5 * self.wheelbase - offset.z) * curvature;
            Vec2::new(forward, lateral)
        })
    }
}

#[derive(Clone, Copy)]
pub(super) struct Steering {
    pub inner_degrees: f32,
    pub lock_seconds: f32,
    pub return_seconds: f32,
}

#[derive(Clone)]
pub(super) struct RoadCar {
    axles: Axles,
    ride: Option<Suspension>,
    pose: Pose,
    x: f64,
    z: f64,
    yaw: f32,
    speed: f32,
    rack: Steering,
    steering: f32,
    roll: [f32; 4],
    bounds: Option<(Vec3, Vec3)>,
    obstacles: Option<Arc<Obstacles>>,
    pub(super) blocked: bool,
}

impl RoadCar {
    pub(super) fn new(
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
            wheelbase,
            track,
            radius,
        };
        Some(Self {
            pose: axles.place(eye, yaw, ground)?,
            axles,
            ride: None,
            x: f64::from(eye.x),
            z: f64::from(eye.z),
            yaw,
            speed: 0.0,
            rack: Steering {
                inner_degrees: 37.,
                lock_seconds: 0.8,
                return_seconds: 0.38,
            },
            steering: 0.0,
            roll: [0.0; 4],
            bounds: None,
            obstacles: None,
            blocked: false,
        })
    }

    pub(super) fn set_steering(&mut self, rack: Steering) {
        self.rack = rack;
    }

    pub(super) fn suspend(&mut self, tuning: Tuning) {
        self.ride = Some(Suspension::new(tuning, &self.pose));
    }

    pub(super) fn suspension(&self) -> Option<&Suspension> {
        self.ride.as_ref()
    }

    pub(super) fn set_body(&mut self, center: Vec3, half: Vec3, obstacles: Option<Arc<Obstacles>>) {
        self.bounds = Some((center, half));
        self.obstacles = obstacles;
    }

    pub(super) fn hull(&self) -> Option<Hull> {
        self.bounds
            .map(|(center, half)| Hull::new(self.pose.body, center, half))
    }

    pub(super) fn park(&mut self) {
        self.speed = 0.0;
    }

    fn steer(&mut self, input: f32, dt: f32) {
        let target = input.clamp(-1., 1.);
        let reversing = target * self.steering < 0.;
        let time = if target == 0. || reversing {
            self.rack.return_seconds
        } else {
            self.rack.lock_seconds * (1. + 0.7 * (self.speed.abs() / 23.).min(1.))
        };
        let step = dt / time;
        let goal = if reversing { 0. } else { target };
        self.steering += (goal - self.steering).clamp(-step, step);
    }

    pub(super) fn steering_lock(&self) -> f32 {
        self.steering * (0.08 + 0.92 * self.steering.abs())
    }

    pub(super) fn inner_degrees(&self) -> f32 {
        self.rack.inner_degrees * self.steering_lock()
    }

    fn rack_curvature(&self) -> f32 {
        let tangent = self.inner_degrees().to_radians().tan();
        tangent / (self.axles.wheelbase + 0.5 * self.axles.track * tangent.abs())
    }

    pub(super) fn speed(&self) -> f32 {
        self.speed
    }

    pub(super) fn yaw(&self) -> f32 {
        self.yaw
    }

    pub(super) fn body(&self) -> [f32; 16] {
        self.pose.body.cols
    }

    /// Front left, front right, rear left, rear right. Each mesh faces local +X.
    pub(super) fn wheels(&self) -> [[f32; 16]; 4] {
        let paths = self.axles.wheel_paths(self.rack_curvature());
        std::array::from_fn(|i| {
            let wheel = if let Some(ride) = &self.ride {
                let center =
                    self.axles.offsets()[i] + Vec3::Y * (self.axles.radius + ride.travel[i]);
                self.pose.body * Mat4::from_translation(center)
            } else {
                let mut wheel = self.pose.road;
                let hub = self.pose.hubs[i];
                wheel.cols[12..15].copy_from_slice(&[hub.x, hub.y, hub.z]);
                wheel
            };
            let turn = paths[i].y.atan2(paths[i].x);
            let face = if i % 2 == 0 { PI } else { 0.0 };
            (wheel
                * Mat4::from_axis_angle(Vec3::Y, -turn)
                * Mat4::from_axis_angle(Vec3::X, -self.roll[i])
                * Mat4::from_axis_angle(Vec3::Y, face))
            .cols
        })
    }

    fn curvature(&self, braking: bool) -> f32 {
        // At full steering lock split saturated grip equally between the two
        // axes while braking. Gentler turns leave more grip for slowing down.
        let limit = self.ride.as_ref().map_or(8., |ride| {
            if braking {
                ride.grip() * std::f32::consts::FRAC_1_SQRT_2
            } else {
                ride.grip()
            }
        });
        if limit == 0. {
            return 0.;
        }
        // The wheels can reach lock even when available lateral grip cannot
        // turn the vehicle that tightly. Preserve tight circles at low speed.
        let requested = self.rack_curvature();
        let demand = self.speed.powi(2) * requested;
        requested * limit / limit.hypot(demand)
    }

    fn next_speed(&self, dt: f32, throttle: f32, brake: bool, curvature: f32) -> f32 {
        let drag = 0.0035 * self.speed * self.speed;
        let (grip, grade) = self.ride.as_ref().map_or((f32::INFINITY, 0.), |ride| {
            let lateral = self.speed.powi(2) * curvature;
            (
                (ride.grip().powi(2) - lateral.powi(2)).max(0.).sqrt(),
                ride.grade(),
            )
        });
        let deceleration = if brake {
            9.0
        } else if throttle * self.speed < 0.0 {
            7.0
        } else if throttle == 0.0 {
            1.25 + drag
        } else {
            let acceleration =
                (4.5 * throttle).clamp(-grip, grip) - drag.copysign(self.speed) - grade;
            return (self.speed + acceleration * dt).clamp(-9.0, 34.0);
        };
        let change = deceleration.min(grip) * dt;
        let rolling = self.speed - grade * dt;
        if self.speed == 0. {
            return 0.;
        }
        let next = rolling - rolling.clamp(-change, change);
        if next * self.speed < 0. {
            0.
        } else {
            next.clamp(-9., 34.)
        }
    }

    /// Positive throttle drives forward along local -Z. Positive steering turns right.
    pub(super) fn step(
        &mut self,
        dt: f32,
        throttle: f32,
        steer: f32,
        brake: bool,
        ground: &Ground<'_>,
    ) {
        let mut remaining = dt.min(1.0);
        while remaining > 1e-6 {
            let tick = remaining.min(1.0 / 120.0);
            remaining -= tick;
            self.steer(steer, tick);
            let curvature = self.curvature(brake || throttle * self.speed < 0.);
            let speed = self.next_speed(tick, throttle, brake, curvature);
            let travel = f32::midpoint(self.speed, speed) * tick;
            let acceleration = (speed - self.speed) / tick;
            self.speed = speed;
            if travel != 0. {
                self.blocked = false;
            }
            if !self.advance(travel, tick, acceleration, curvature, ground) {
                self.speed = 0.0;
                break;
            }
        }
    }

    fn advance(
        &mut self,
        travel: f32,
        dt: f32,
        acceleration: f32,
        curvature: f32,
        ground: &Ground<'_>,
    ) -> bool {
        let turn = travel * curvature;
        let (sin, cos) = (self.yaw + 0.5 * turn).sin_cos();
        let lateral = 0.5 * self.axles.wheelbase * turn;
        let back = self.pose.road.transform_vector(Vec3::Z);
        let forward = travel * back.x.hypot(back.z);
        let x = self.x + f64::from(forward * sin + lateral * cos);
        let z = self.z + f64::from(-forward * cos + lateral * sin);
        let eye = Vec3::new(f32_from_f64(x), self.pose.body.cols[13], f32_from_f64(z));
        let yaw = (self.yaw + turn) % TAU;
        let Some(mut pose) = self.axles.place(eye, yaw, ground) else {
            return false;
        };
        let mut suspension = self.ride;
        if let Some(ride) = &mut suspension {
            if travel == 0.
                && (self.pose.road.cols[13] - pose.road.cols[13]).abs() > ride.tune.bump_m
            {
                *ride = Suspension::new(ride.tune, &pose);
            }
            ride.lateral = self.speed.powi(2) * curvature;
            ride.longitudinal = acceleration + ride.grade();
            ride.integrate(&self.axles, &mut pose, yaw, dt);
        }
        // Resolve before publishing a pose or rolling the wheels. Retry only the
        // clear part of a hit step, refitting pitch, steering and contact heights.
        if travel != 0. || self.blocked {
            if let (Some(index), Some((center, half))) = (&self.obstacles, self.bounds) {
                let start = Hull::new(self.pose.body, center, half);
                let sweep = |body| index.sweep(start, Hull::new(body, center, half));
                let mut contact = sweep(pose.body);
                // The first sub-millimetre of travel can round to zero on a
                // regional map. Squat can then push the tail into the wall
                // even when driving away. Hold the springs for that step and
                // sweep again, including the change of heading and grade.
                if contact.is_some_and(|hit| hit.normal.dot(back) * travel <= 0.) {
                    if let (Some(ride), Some(previous)) = (&mut suspension, &self.ride) {
                        ride.constrain(previous, &self.axles, &mut pose, yaw);
                        contact = sweep(pose.body);
                    }
                }
                if let Some(hit) = contact {
                    let safe = travel.abs() * hit.time - 0.012;
                    if !self.blocked && safe > 0. {
                        self.blocked = true;
                        self.advance(safe.copysign(travel), dt, acceleration, curvature, ground);
                    }
                    self.blocked = true;
                    return false;
                }
            }
        }
        self.ride = suspension;
        self.pose = pose;
        self.x = x;
        self.z = z;
        self.yaw = yaw;
        for (roll, path) in self.roll.iter_mut().zip(self.axles.wheel_paths(curvature)) {
            *roll = (*roll + travel * path.length() / self.axles.radius) % TAU;
        }
        true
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
