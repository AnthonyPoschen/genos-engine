//! Physics debug binary core: scene picker, a fixed-step session, per-step
//! stats, a bitwise state hash for replay, and snapshot plus restore.
//! Headless: no window, no draw. `main.rs` adds the CLI and the MCP commands.

pub mod scenes;

use std::time::Instant;

use genos_physics::{step, World};

pub use scenes::{find, SceneInfo, SCENES};

pub const DT: f32 = 1.0 / 60.0;

/// What one step did, as one JSON line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepRecord {
    pub step: u32,
    pub step_us: u128,
    pub bodies: usize,
    pub ccd_applied: bool,
    pub toi_failed: u32,
    pub toi_deferred: u32,
    pub pair_slices: u32,
    pub dynamic_pair_impulses: u32,
    pub linear_energy: f32,
    pub rotational_energy: f32,
    pub max_speed: f32,
    pub min_y: f32,
    pub hash: u64,
    pub contact_points: u32,
    pub sleeping_bodies: u32,
    pub pair_tests: u32,
    pub broadphase_builds: u32,
    pub tree_nodes: u32,
    pub islands: u32,
    pub awake_bodies: u32,
    pub solver_bodies: u32,
    pub wheel_rays: u32,
    pub vehicle_count: u32,
    pub tyre_contacts: u32,
    pub drive_wheels: u32,
    /// Wide radius of the first orbit, or 0 when the scene has none.
    pub orbit_radius_m: f64,
    pub displaced_m3: f32,
    pub buoyancy_n: f32,
    pub heel_deg: f32,
}

impl StepRecord {
    #[must_use]
    pub fn json(&self, scene: &str) -> String {
        format!(
            "{{\"scene\":\"{scene}\",\"step\":{},\"step_us\":{},\"bodies\":{},\"ccd_applied\":{},\"toi_failed\":{},\"toi_deferred\":{},\"pair_slices\":{},\"dynamic_pair_impulses\":{},\"linear_energy\":{:.6},\"rotational_energy\":{:.6},\"max_speed\":{:.6},\"min_y\":{:.6},\"hash\":\"{:016x}\",\"contact_points\":{},\"sleeping_bodies\":{},\"pair_tests\":{},\"broadphase_builds\":{},\"tree_nodes\":{},\"islands\":{},\"awake_bodies\":{},\"solver_bodies\":{},\"wheel_rays\":{},\"vehicle_count\":{},\"tyre_contacts\":{},\"drive_wheels\":{},\"orbit_radius_m\":{:.6},\"displaced_m3\":{:.6},\"buoyancy_n\":{:.3},\"heel_deg\":{:.4}}}",
            self.step,
            self.step_us,
            self.bodies,
            self.ccd_applied,
            self.toi_failed,
            self.toi_deferred,
            self.pair_slices,
            self.dynamic_pair_impulses,
            self.linear_energy,
            self.rotational_energy,
            self.max_speed,
            self.min_y,
            self.hash,
            self.contact_points,
            self.sleeping_bodies,
            self.pair_tests,
            self.broadphase_builds,
            self.tree_nodes,
            self.islands,
            self.awake_bodies,
            self.solver_bodies,
            self.wheel_rays,
            self.vehicle_count,
            self.tyre_contacts,
            self.drive_wheels,
            self.orbit_radius_m,
            self.displaced_m3,
            self.buoyancy_n,
            self.heel_deg,
        )
    }
}

/// FNV-1a over every body's pose and velocities, then each wheel length and omega.
/// An orbit also mixes its wide position, wide velocity, and gravitational parameter.
/// `World.origin` is mixed on every world.
#[must_use]
pub fn state_hash(world: &World) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for body in &world.bodies {
        let o = body.orientation;
        for value in [
            body.position.x,
            body.position.y,
            body.position.z,
            o.x,
            o.y,
            o.z,
            o.w,
            body.velocity.x,
            body.velocity.y,
            body.velocity.z,
            body.angular_velocity.x,
            body.angular_velocity.y,
            body.angular_velocity.z,
        ] {
            mix_f32(&mut hash, value);
        }
    }
    for vehicle in &world.vehicles {
        let Some(genos_physics::GroundContact::Wheeled(ground)) = vehicle.ground else {
            continue;
        };
        for (length, wheel) in ground.lengths.iter().zip(ground.wheels.iter()) {
            mix_f32(&mut hash, *length);
            mix_f32(&mut hash, wheel.omega);
        }
    }
    for vehicle in &world.vehicles {
        let Some(orbit) = vehicle.space.and_then(|space| space.orbit) else {
            continue;
        };
        for value in [
            orbit.position.x,
            orbit.position.y,
            orbit.position.z,
            orbit.velocity.x,
            orbit.velocity.y,
            orbit.velocity.z,
            orbit.gm,
        ] {
            mix_f64(&mut hash, value);
        }
    }
    if !world.water.is_empty() {
        mix_f64(&mut hash, world.water_seconds);
    }
    mix_f64(&mut hash, world.origin.x);
    mix_f64(&mut hash, world.origin.y);
    mix_f64(&mut hash, world.origin.z);
    hash
}

fn mix_f32(hash: &mut u64, value: f32) {
    mix_bytes(hash, &value.to_bits().to_le_bytes());
}

fn mix_f64(hash: &mut u64, value: f64) {
    mix_bytes(hash, &value.to_bits().to_le_bytes());
}

fn mix_bytes(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
}

fn orbit_radius_m(world: &World) -> f64 {
    let Some(orbit) = world
        .vehicles
        .iter()
        .find_map(|vehicle| vehicle.space.and_then(|space| space.orbit))
    else {
        return 0.0;
    };
    let position = orbit.position;
    (position.x * position.x + position.y * position.y + position.z * position.z).sqrt()
}

/// One loaded scene stepping on a fixed step from step 0.
#[derive(Clone)]
pub struct Session {
    pub scene: &'static SceneInfo,
    pub world: World,
    pub steps: u32,
    pub records: Vec<StepRecord>,
}

impl Session {
    #[must_use]
    pub fn load(scene: &'static SceneInfo) -> Self {
        Self {
            scene,
            world: scene.build(),
            steps: 0,
            records: Vec::new(),
        }
    }

    pub fn reset(&mut self) {
        *self = Self::load(self.scene);
    }

    pub fn step(&mut self) -> StepRecord {
        let start = Instant::now();
        step(&mut self.world, DT);
        let step_us = start.elapsed().as_micros();
        let stats = self.world.step_stats;
        let load = self.world.water_load(0);
        let mut record = StepRecord {
            displaced_m3: load.map_or(0.0, |l| l.volume_m3),
            buoyancy_n: load.map_or(0.0, |l| l.buoyancy_n),
            heel_deg: load.map_or(0.0, |_| {
                let up = self.world.bodies[0].orientation.rotate(genos_math::Vec3::Y);
                up.z.atan2(up.y).to_degrees()
            }),
            step: self.steps,
            step_us,
            bodies: self.world.bodies.len(),
            ccd_applied: stats.ccd_applied,
            toi_failed: stats.toi_failed,
            toi_deferred: stats.toi_deferred,
            pair_slices: stats.pair_slices,
            dynamic_pair_impulses: stats.dynamic_pair_impulses,
            linear_energy: 0.0,
            rotational_energy: 0.0,
            max_speed: 0.0,
            min_y: f32::INFINITY,
            hash: state_hash(&self.world),
            wheel_rays: stats.wheel_rays,
            vehicle_count: stats.vehicle_count,
            tyre_contacts: stats.tyre_contacts,
            drive_wheels: stats.drive_wheels,
            orbit_radius_m: orbit_radius_m(&self.world),
            contact_points: stats.contact_points,
            sleeping_bodies: stats.sleeping_bodies,
            pair_tests: stats.pair_tests,
            broadphase_builds: stats.broadphase_builds,
            tree_nodes: stats.tree_nodes,
            islands: stats.islands,
            awake_bodies: stats.awake_bodies,
            solver_bodies: stats.solver_bodies,
        };
        for body in self
            .world
            .bodies
            .iter()
            .filter(|body| body.inverse_mass > 0.0)
        {
            let speed = body.velocity.length();
            record.linear_energy += 0.5 * body.mass() * speed * speed;
            record.rotational_energy += body.rotational_energy();
            record.max_speed = record.max_speed.max(speed);
            record.min_y = record.min_y.min(body.position.y);
        }
        self.steps += 1;
        self.records.push(record);
        record
    }

    pub fn run(&mut self, steps: u32) -> &[StepRecord] {
        let from = self.records.len();
        for _ in 0..steps {
            self.step();
        }
        &self.records[from..]
    }
}

/// Run a scene twice from step 0 and compare the hash after every step.
///
/// # Errors
///
/// The first step whose hashes differ.
pub fn replay(scene: &'static SceneInfo, steps: u32) -> Result<u64, u32> {
    let mut first = Session::load(scene);
    let mut second = Session::load(scene);
    let mut last = 0;
    for index in 0..steps {
        let a = first.step().hash;
        let b = second.step().hash;
        if a != b {
            return Err(index);
        }
        last = a;
    }
    Ok(last)
}

/// Snapshot at `at`, run on to `steps`, restore, run again: both tails must
/// hash the same.
///
/// # Errors
///
/// The first mismatched step.
pub fn checkpoint(scene: &'static SceneInfo, at: u32, steps: u32) -> Result<u64, u32> {
    let mut session = Session::load(scene);
    session.run(at);
    let snapshot = session.clone();
    let straight: Vec<u64> = session
        .run(steps.saturating_sub(at))
        .iter()
        .map(|r| r.hash)
        .collect();
    let mut restored = snapshot;
    let again: Vec<u64> = restored
        .run(steps.saturating_sub(at))
        .iter()
        .map(|r| r.hash)
        .collect();
    for (offset, (a, b)) in straight.iter().zip(&again).enumerate() {
        if a != b {
            return Err(at + u32::try_from(offset).unwrap_or(u32::MAX));
        }
    }
    Ok(straight
        .last()
        .copied()
        .unwrap_or_else(|| state_hash(&restored.world)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_builds_and_replays_bitwise() {
        for scene in &SCENES {
            let steps = scene.steps.min(30);
            assert!(replay(scene, steps).is_ok(), "{} diverged", scene.name);
        }
    }

    #[test]
    fn checkpoint_restore_matches_a_straight_run() {
        for scene in &SCENES {
            assert!(
                checkpoint(scene, 10, 25).is_ok(),
                "{} restore diverged",
                scene.name
            );
        }
    }

    #[test]
    fn ship_lanes_never_cross() {
        let mut session = Session::load(find("ship_lanes").unwrap_or(&SCENES[0]));
        session.run(60);
        for pair in session.world.bodies.chunks(2) {
            assert!(pair[0].position.x < pair[1].position.x, "a lane tunnelled");
        }
        let failed: u32 = session.records.iter().map(|r| r.toi_failed).sum();
        assert_eq!(failed, 0);
    }

    #[test]
    fn resting_pile_stays_above_the_slab_and_settles() {
        let mut session = Session::load(find("resting_pile").unwrap_or(&SCENES[0]));
        session.run(240);
        let last = session.records.last().copied().unwrap_or(session.step());
        assert!(last.min_y > 0.3, "a cube sank to {}", last.min_y);
        assert!(
            last.max_speed.is_finite() && last.max_speed < 0.5,
            "pile ran away at {}",
            last.max_speed
        );
    }

    #[test]
    fn resting_pile_settles_with_sleep_off() {
        let mut session = Session::load(find("resting_pile").unwrap_or(&SCENES[0]));
        // Sleep would zero the residual. The gate has to hold while every body stays awake.
        session.world.sleep_time = 1.0e9;
        session.run(240);
        let last = session.records.last().copied().unwrap_or(session.step());
        assert!(last.min_y > 0.3, "a cube sank to {}", last.min_y);
        assert!(
            last.max_speed.is_finite() && last.max_speed < 0.5,
            "pile ran away at {}",
            last.max_speed
        );
        let mut peak_spin = 0.0_f32;
        for body in session.world.bodies.iter().skip(1) {
            peak_spin = peak_spin.max(body.angular_velocity.length());
        }
        assert!(
            peak_spin < 0.05,
            "resting hull still spinning at {peak_spin} rad/s"
        );
    }

    #[test]
    fn falling_edge_rests_on_the_static_edge() {
        let mut session = Session::load(find("hull_edges").unwrap_or(&SCENES[0]));
        session.run(60);
        let top = session.world.bodies[5];
        let reach = 0.5 * std::f32::consts::SQRT_2;
        assert!(
            (top.position.y - 2.0 * reach).abs() < 0.01,
            "edge rest at {}",
            top.position.y
        );
        assert!(top.velocity.length() < 1.0e-3);
    }

    #[test]
    fn layer_filter_drops_the_debris_pair() {
        let mut session = Session::load(find("layer_filter").unwrap_or(&SCENES[0]));
        let record = session.step();
        assert_eq!(record.pair_tests, 0);
        assert!(!session.world.in_static_tree(0));
        assert!(session.world.in_dynamic_tree(0));
        assert!(session.world.in_dynamic_tree(1));
    }

    #[test]
    fn static_grid_keeps_statics_out_of_the_dynamic_tree() {
        let session = Session::load(find("static_grid_10k").unwrap_or(&SCENES[0]));
        assert!(session.world.in_static_tree(0));
        assert!(!session.world.in_dynamic_tree(0));
        let sphere = session.world.bodies.len() - 1;
        assert!(session.world.in_dynamic_tree(sphere));
        assert!(!session.world.in_static_tree(sphere));
    }

    #[test]
    fn sleep_island_wakes_only_the_touched_stack() {
        let mut session = Session::load(find("sleep_island").unwrap_or(&SCENES[0]));
        session.run(180);
        assert!(session.world.bodies[1].sleeping);
        assert!(session.world.bodies[2].sleeping);
        assert!(session.world.bodies[3].sleeping);
        assert!(session.world.bodies[4].sleeping);
        assert_eq!(
            session.world.bodies[1].island,
            session.world.bodies[2].island
        );
        let sphere = session.world.insert(genos_physics::Body::sphere(
            genos_math::Vec3::new(0.0, 3.0, 0.0),
            0.0,
            0.4,
        ));
        session
            .world
            .set_position(sphere, genos_math::Vec3::new(0.0, 1.6, 0.0));
        let record = session.step();
        assert!(!session.world.bodies[1].sleeping);
        assert!(!session.world.bodies[2].sleeping);
        assert!(session.world.bodies[3].sleeping);
        assert!(record.solver_bodies >= 2);
    }

    #[test]
    fn static_grid_holds_ten_thousand_static_bodies() {
        let session = Session::load(find("static_grid_10k").unwrap_or(&SCENES[0]));
        let statics = session
            .world
            .bodies
            .iter()
            .filter(|b| b.inverse_mass == 0.0)
            .count();
        assert_eq!(statics, 10_000);
    }

    #[test]
    fn thruster_scene_spins_and_replays() {
        let scene = find("thruster").unwrap_or(&SCENES[0]);
        assert_eq!(scene.name, "thruster");
        assert_eq!(scene.steps, 60);
        let mut session = Session::load(scene);
        session.run(60);
        assert_eq!(session.steps, 60);
        let record = session.records[59];
        assert_eq!(record.wheel_rays, 0);
        assert_eq!(record.vehicle_count, 1);
        let line = record.json("thruster");
        assert!(line.contains("\"wheel_rays\":0"));
        assert!(line.contains("\"vehicle_count\":1"));
        assert!(genos_mcp::parse(&line).is_ok());
        let spin = session.world.bodies[0].angular_velocity.z;
        assert!((spin + 3.0).abs() / 3.0 <= 0.01, "offset spin {spin}");
        assert!(replay(scene, 60).is_ok(), "thruster replay diverged");
    }

    #[test]
    fn an_asleep_thruster_wakes_on_the_debug_scene() {
        let scene = find("thruster").unwrap_or(&SCENES[0]);
        assert_eq!(scene.name, "thruster");
        let mut session = Session::load(scene);
        session.world.bodies[0].sleeping = true;
        session.world.bodies[0].sleep_time = 0.5;
        session.run(5);
        assert_eq!(session.steps, 5);
        let body = session.world.bodies[0];
        let record = session.records[4];
        assert!(!body.sleeping, "the thruster scene stayed asleep");
        assert!(
            body.angular_velocity.z < 0.0,
            "offset spin {}",
            body.angular_velocity.z
        );
        assert!(!body.motor);
        assert_eq!(record.wheel_rays, 0);
        assert_eq!(record.sleeping_bodies, 0);
        assert_eq!(record.vehicle_count, 1);
        assert!(
            checkpoint(scene, 10, 25).is_ok(),
            "thruster checkpoint diverged"
        );
    }

    #[test]
    fn chassis_rest_casts_four_rays_and_the_hash_covers_lengths() {
        let mut session = Session::load(find("chassis_rest").unwrap_or(&SCENES[0]));
        assert_eq!(session.scene.name, "chassis_rest");
        let record = session.step();
        assert_eq!(record.wheel_rays, 4);
        assert_eq!(record.vehicle_count, 1);
        let line = record.json("chassis_rest");
        assert!(line.contains("\"wheel_rays\":4"));
        assert!(line.contains("\"vehicle_count\":1"));
        assert_eq!(record.tyre_contacts, 0);
        assert_eq!(record.drive_wheels, 0);
        assert!(line.contains("\"tyre_contacts\":0"));
        assert!(line.contains("\"drive_wheels\":0"));
        assert!(genos_mcp::parse(&line).is_ok());
        let before = record.hash;
        let Some(genos_physics::GroundContact::Wheeled(ref mut ground)) =
            session.world.vehicles[0].ground
        else {
            assert!(session.world.vehicles[0].ground.is_some());
            return;
        };
        ground.lengths[0] += 0.01;
        assert_ne!(state_hash(&session.world), before);
    }

    #[test]
    fn locked_wheel_slows_and_the_hash_covers_omega() {
        let Some(scene) = find("locked_wheel") else {
            assert!(find("locked_wheel").is_some());
            return;
        };
        let mut session = Session::load(scene);
        let mut twin = Session::load(scene);
        let first = session.step();
        let twin_first = twin.step();
        assert_eq!(first.tyre_contacts, 4);
        assert_eq!(first.wheel_rays, 4);
        assert_eq!(first.hash, twin_first.hash);
        let line = first.json("locked_wheel");
        assert!(line.contains("\"tyre_contacts\":4"));
        assert!(genos_mcp::parse(&line).is_ok());
        let before = first.hash;
        assert!(
            set_first_omega(&mut session.world, 0.25),
            "locked scene has no wheeled ground"
        );
        assert_ne!(state_hash(&session.world), before);
        assert!(set_first_omega(&mut session.world, 0.0));
        assert_eq!(state_hash(&session.world), before);
        for _ in 1..60 {
            session.step();
            twin.step();
        }
        let last = session.records.last().copied();
        let twin_last = twin.records.last().copied();
        let (Some(last), Some(twin_last)) = (last, twin_last) else {
            assert!(session.records.last().is_some());
            return;
        };
        assert_eq!(last.hash, twin_last.hash);
        assert!(
            last.max_speed < 6.0,
            "locked scene speed {}",
            last.max_speed
        );
        assert_eq!(last.tyre_contacts, 4);
    }

    fn set_first_omega(world: &mut genos_physics::World, omega: f32) -> bool {
        let Some(vehicle) = world.vehicles.first_mut() else {
            return false;
        };
        let Some(genos_physics::GroundContact::Wheeled(ref mut ground)) = vehicle.ground else {
            return false;
        };
        let Some(wheel) = ground.wheels.first_mut() else {
            return false;
        };
        wheel.omega = omega;
        true
    }

    #[test]
    fn first_gear_drives_and_counts_driven_wheels() {
        let Some(scene) = find("first_gear") else {
            assert!(find("first_gear").is_some());
            return;
        };
        let mut session = Session::load(scene);
        let mut twin = Session::load(scene);
        let first = session.step();
        let twin_first = twin.step();
        assert_eq!(first.drive_wheels, 4);
        assert_eq!(first.wheel_rays, 4);
        assert_eq!(first.hash, twin_first.hash);
        let line = first.json("first_gear");
        assert!(line.contains("\"drive_wheels\":4"));
        assert!(genos_mcp::parse(&line).is_ok());
        for _ in 1..120 {
            session.step();
            twin.step();
        }
        let last = session.records.last().copied();
        let twin_last = twin.records.last().copied();
        let (Some(last), Some(twin_last)) = (last, twin_last) else {
            assert!(session.records.last().is_some());
            return;
        };
        assert_eq!(last.hash, twin_last.hash);
        assert!(last.max_speed > 1.0, "first gear speed {}", last.max_speed);
        assert_eq!(last.drive_wheels, 4);

        let mut open = Session::load(scene);
        assert!(set_clutch(&mut open.world, 0.0), "first gear has no clutch");
        let opened = open.step();
        assert_eq!(opened.drive_wheels, 0);
        assert!(
            opened.max_speed < 1.0,
            "open clutch speed {}",
            opened.max_speed
        );
    }

    fn set_clutch(world: &mut genos_physics::World, clutch: f32) -> bool {
        let Some(vehicle) = world.vehicles.first_mut() else {
            return false;
        };
        let Some(genos_physics::GroundContact::Wheeled(ref mut ground)) = vehicle.ground else {
            return false;
        };
        let Some(drive) = ground.drive.as_mut() else {
            return false;
        };
        drive.clutch = clutch;
        true
    }

    #[test]
    fn aero_trim_holds_altitude_and_casts_no_rays() {
        let scene = find("aero_trim").unwrap_or(&SCENES[0]);
        let mut session = Session::load(scene);
        assert_eq!(session.scene.name, "aero_trim");
        let record = session.step();
        assert_eq!(record.wheel_rays, 0);
        assert_eq!(record.vehicle_count, 1);
        let line = record.json("aero_trim");
        assert!(line.contains("\"wheel_rays\":0"));
        assert!(line.contains("\"vehicle_count\":1"));
        assert!(genos_mcp::parse(&line).is_ok());
        session.run(119);
        let body = session.world.bodies[0];
        assert_eq!(body.position.y.to_bits(), 100.0_f32.to_bits());
        assert_eq!(body.velocity.x.to_bits(), 50.0_f32.to_bits());
        assert_eq!(body.velocity.y.to_bits(), 0.0_f32.to_bits());
        assert_eq!(body.angular_velocity, genos_math::Vec3::ZERO);
        assert_eq!(session.world.step_stats.wheel_rays, 0);
        assert!(replay(scene, 120).is_ok());
    }

    #[test]
    fn an_asleep_aero_trim_wakes_on_the_first_step() {
        let scene = find("aero_trim").unwrap_or(&SCENES[0]);
        assert_eq!(scene.name, "aero_trim");
        let mut session = Session::load(scene);
        assert!(
            session.world.vehicles[0].aircraft.is_some(),
            "aero trim has no aircraft"
        );
        let Some(aircraft) = session.world.vehicles[0].aircraft else {
            return;
        };
        let inverse_mass = session.world.bodies[0].inverse_mass;
        session.world.bodies[0].sleeping = true;
        session.world.bodies[0].sleep_time = 0.5;
        session.world.bodies[0].velocity = genos_math::Vec3::ZERO;
        let record = session.step();
        let body = session.world.bodies[0];
        let thrust = aircraft.throttle * aircraft.thrust_max;
        assert!(!body.sleeping, "aero_trim stayed asleep");
        assert_eq!(
            body.velocity.x.to_bits(),
            ((thrust * inverse_mass) * (1.0 / 60.0)).to_bits(),
            "thrust {}",
            body.velocity.x
        );
        assert_eq!(
            body.velocity.y.to_bits(),
            (genos_physics::GRAVITY.y * (1.0 / 60.0)).to_bits(),
            "fall {}",
            body.velocity.y
        );
        assert_eq!(body.velocity.z.to_bits(), 0.0_f32.to_bits());
        assert!(!body.motor);
        assert!(body.spring.is_none());
        assert_eq!(record.wheel_rays, 0);
        assert_eq!(record.sleeping_bodies, 0);
        assert_eq!(record.vehicle_count, 1);
        assert!(replay(scene, 120).is_ok(), "aero_trim replay diverged");
    }

    #[test]
    fn gear_miss_matches_the_aircraft_and_casts_four_rays() {
        let scene = find("gear_miss").unwrap_or(&SCENES[0]);
        let mut session = Session::load(scene);
        assert_eq!(session.scene.name, "gear_miss");
        let record = session.step();
        assert_eq!(record.wheel_rays, 4);
        assert_eq!(record.vehicle_count, 1);
        let line = record.json("gear_miss");
        assert!(line.contains("\"wheel_rays\":4"));
        assert!(genos_mcp::parse(&line).is_ok());
        session.run(119);
        let body = session.world.bodies[0];
        assert_eq!(body.position.y.to_bits(), 100.0_f32.to_bits());
        assert_eq!(body.velocity.x.to_bits(), 50.0_f32.to_bits());
        assert_eq!(body.velocity.y.to_bits(), 0.0_f32.to_bits());
        assert_eq!(body.angular_velocity, genos_math::Vec3::ZERO);
        assert_eq!(session.world.step_stats.wheel_rays, 4);
        assert!(!body.motor);
        assert!(replay(scene, 120).is_ok(), "gear_miss replay diverged");
        assert!(
            checkpoint(scene, 20, 120).is_ok(),
            "gear_miss checkpoint diverged"
        );
    }

    #[test]
    fn gear_plane_shares_the_weight() {
        let scene = find("gear_plane").unwrap_or(&SCENES[0]);
        let mut session = Session::load(scene);
        assert_eq!(session.scene.name, "gear_plane");
        session.run(180);
        let body = session.world.bodies[session.world.vehicles[0].chassis];
        let height_error = (body.position.y - 0.386_954).abs();
        assert!(
            height_error < 0.02,
            "centre y {} is {height_error} m from 0.386954",
            body.position.y
        );
        assert!(
            body.velocity.y.abs() < 0.05,
            "vertical speed {}",
            body.velocity.y
        );
        assert!(
            (body.velocity.x - 20.0).abs() < 0.05,
            "forward speed {}",
            body.velocity.x
        );
        assert_eq!(session.world.step_stats.wheel_rays, 4);
        assert!(!body.motor);
        assert!(body.spring.is_none());
        assert!(replay(scene, 180).is_ok(), "gear_plane replay diverged");
        assert!(
            checkpoint(scene, 30, 180).is_ok(),
            "gear_plane checkpoint diverged"
        );
    }

    #[test]
    fn orbit_scene_keeps_its_radius_and_replays() {
        let scene = find("orbit").unwrap_or(&SCENES[0]);
        assert_eq!(scene.name, "orbit");
        assert_eq!(scene.steps, 200);
        let mut session = Session::load(scene);
        let parked = session.world.bodies[1].position;
        session.run(200);
        assert_eq!(session.steps, 200);
        let record = session.records[199];
        let error = (record.orbit_radius_m - 1.0e7).abs();
        assert!(
            error <= 0.05,
            "orbit radius {} error {error}",
            record.orbit_radius_m
        );
        assert_eq!(session.world.bodies[1].position, parked);
        assert_eq!(session.world.bodies[1].velocity, genos_math::Vec3::ZERO);
        assert_eq!(record.wheel_rays, 0);
        assert_eq!(record.vehicle_count, 1);
        let line = record.json("orbit");
        assert!(line.contains("\"orbit_radius_m\":"));
        assert!(genos_mcp::parse(&line).is_ok());
        let before = record.hash;
        session.world.origin.x += 1.0;
        assert_ne!(state_hash(&session.world), before);
        session.world.origin.x -= 1.0;
        assert_eq!(state_hash(&session.world), before);
        let Some(space) = session.world.vehicles[0].space.as_mut() else {
            assert!(session.world.vehicles[0].space.is_some());
            return;
        };
        let Some(orbit) = space.orbit.as_mut() else {
            assert!(space.orbit.is_some());
            return;
        };
        orbit.gm = 0.0;
        assert_ne!(state_hash(&session.world), before);
        assert!(replay(scene, 30).is_ok(), "orbit replay diverged");
        assert!(
            checkpoint(scene, 10, 25).is_ok(),
            "orbit checkpoint diverged"
        );
    }

    #[test]
    fn json_line_names_the_scene_and_hash() {
        let mut session = Session::load(&SCENES[0]);
        let line = session.step().json("ship_lanes");
        assert!(line.starts_with("{\"scene\":\"ship_lanes\",\"step\":0,"));
        assert!(genos_mcp::parse(&line).is_ok());
    }
}
