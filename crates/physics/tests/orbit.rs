//! S2 wide orbit on one chassis.
//!
//! Velocity Verlet integrates `f64` position and velocity. The chassis linear
//! pose is that state minus `World.origin`. A body with no orbit is not pulled.
//! Uniform gravity is not added to the orbit and is not cleared for anyone else.
//! Angular momentum about the origin is the conserved momentum: the central
//! force changes linear momentum. Specific energy is `v²/2 − GM/r`.

use genos_math::Vec3;
use genos_physics::{
    step, Body, Orbit, Thruster, WidePos, World, GRAVITY, ORBIT_GM, ORBIT_RADIUS_M,
};

const DT_LONG: f32 = 1.0;
const STEPS: u32 = 200;

#[test]
fn a_circular_orbit_at_1e7_metres_keeps_its_radius() {
    let mut world = genos_physics::circular_orbit_world();
    let mut twin = genos_physics::circular_orbit_world();
    let start = require_orbit(&world);
    assert_eq!(start.gm.to_bits(), ORBIT_GM.to_bits());
    let h0 = angular_momentum(start.position, start.velocity);
    let e0 = specific_energy(start.position, start.velocity, start.gm);
    let parked = world.bodies[1].position;
    for _ in 0..STEPS {
        step(&mut world, DT_LONG);
        step(&mut twin, DT_LONG);
        assert!(same_orbit(&world, &twin), "two orbit runs diverged");
        assert_eq!(world.step_stats.wheel_rays, 0);
        assert_eq!(world.step_stats.vehicle_count, 1);
        assert!(!world.step_stats.ccd_applied);
        assert_eq!(world.bodies[1].position, parked);
        assert_eq!(world.bodies[1].velocity, Vec3::ZERO);
    }
    let orbit = require_orbit(&world);
    let error = (radius(orbit.position) - ORBIT_RADIUS_M).abs();
    assert!(
        error <= 0.05,
        "wide radius error {error} m, position {:?}",
        orbit.position
    );
    let pose_error = (f32_radius(world.bodies[0].position) - ORBIT_RADIUS_M).abs();
    assert!(
        pose_error > 0.05,
        "f32 pose held the radius without an origin shift, error {pose_error}"
    );
    let h = angular_momentum(orbit.position, orbit.velocity);
    let h_rel = (h - h0).abs() / h0.abs();
    assert!(
        h_rel <= 1.0e-9,
        "angular momentum about the origin drifted, relative {h_rel}, h {h}, h0 {h0}"
    );
    let energy = specific_energy(orbit.position, orbit.velocity, orbit.gm);
    let e_rel = (energy - e0).abs() / e0.abs();
    assert!(
        e_rel <= 1.0e-8,
        "specific energy drifted, relative {e_rel}, e {energy}, e0 {e0}"
    );
    println!("orbit_radius_error_m={error}");
    println!("orbit_angular_momentum_rel={h_rel}");
    println!("orbit_energy_rel={e_rel}");
    assert!(world.bodies[0].velocity.length().is_finite());
    assert!(!world.bodies[0].motor);
    assert!(world.bodies[0].spring.is_none());
    assert_eq!(world.gravity, Vec3::ZERO);

    world.shift_origin(orbit.position);
    let shifted = require_orbit(&world);
    let pose = world.bodies[0].position;
    assert_eq!(
        (shifted.position.x - world.origin.x).to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(
        (shifted.position.y - world.origin.y).to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(
        (shifted.position.z - world.origin.z).to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(pose.x.to_bits(), 0.0_f32.to_bits(), "pose x");
    assert_eq!(pose.y.to_bits(), 0.0_f32.to_bits(), "pose y");
    assert_eq!(pose.z.to_bits(), 0.0_f32.to_bits(), "pose z");
}

#[test]
fn a_zero_gm_coast_leaves_the_circular_radius() {
    let mut world = genos_physics::circular_orbit_world();
    assert!(
        world
            .vehicles
            .first()
            .is_some_and(|vehicle| vehicle.space.is_some_and(|space| space.orbit.is_some())),
        "fixture stores an orbit"
    );
    let Some(orbit) = orbit_slot(&mut world) else {
        return;
    };
    orbit.gm = 0.0;
    let velocity = orbit.velocity;
    let speed = radius(velocity);
    for _ in 0..STEPS {
        step(&mut world, DT_LONG);
    }
    let orbit = require_orbit(&world);
    let error = (radius(orbit.position) - ORBIT_RADIUS_M).abs();
    assert!(
        error > 1.0e4,
        "a coast stayed on the circular radius, error {error}"
    );
    let mut position = WidePos::new(ORBIT_RADIUS_M, 0.0, 0.0);
    let mut velocity = velocity;
    for _ in 0..STEPS {
        let next = independent_verlet(position, velocity, 0.0, WidePos::ZERO, f64::from(DT_LONG));
        position = next.0;
        velocity = next.1;
    }
    assert_wide_bits(orbit.position, position);
    assert_wide_bits(orbit.velocity, velocity);
    let travelled = speed * f64::from(STEPS) * f64::from(DT_LONG);
    let coast_y = (orbit.position.y - travelled).abs();
    assert!(
        coast_y < 1.0e-6,
        "coast y drifted {coast_y} m from speed * time"
    );
    let coast_x = (orbit.position.x - ORBIT_RADIUS_M).abs();
    assert!(coast_x < 1.0e-6, "coast x drifted {coast_x} m");
}

#[test]
fn an_orbit_leaves_uniform_gravity_on_a_body_with_no_orbit() {
    let mut world = genos_physics::circular_orbit_world();
    world.gravity = GRAVITY;
    let start = require_orbit(&world);
    let dt = 1.0_f32 / 60.0;
    step(&mut world, dt);
    let expected = GRAVITY.y * dt;
    assert_eq!(world.bodies[1].velocity.y.to_bits(), expected.to_bits());
    assert_eq!(world.bodies[1].velocity.x.to_bits(), 0.0_f32.to_bits());
    assert_eq!(world.gravity, GRAVITY);
    let (position, velocity) = independent_verlet(
        start.position,
        start.velocity,
        start.gm,
        WidePos::ZERO,
        f64::from(dt),
    );
    let got = require_orbit(&world);
    assert_wide_bits(got.position, position);
    assert_wide_bits(got.velocity, velocity);
    assert_ne!(
        world.bodies[0].velocity.y.to_bits(),
        expected.to_bits(),
        "the orbit chassis took the uniform gravity kick"
    );
}

#[test]
fn a_centre_thruster_changes_linear_momentum() {
    let mut world = genos_physics::circular_orbit_world();
    open_thruster(&mut world, Vec3::ZERO, 1_000.0);
    let start = require_orbit(&world);
    let dt = 1.0_f32 / 60.0;
    let thrust = chassis_thrust(1_000.0);
    step(&mut world, dt);
    let (position, velocity) = independent_verlet(
        start.position,
        start.velocity,
        start.gm,
        thrust,
        f64::from(dt),
    );
    let (bare_p, bare_v) = independent_verlet(
        start.position,
        start.velocity,
        start.gm,
        WidePos::ZERO,
        f64::from(dt),
    );
    let got = require_orbit(&world);
    assert_wide_bits(got.position, position);
    assert_wide_bits(got.velocity, velocity);
    assert_ne!(
        got.velocity.x.to_bits(),
        bare_v.x.to_bits(),
        "thrust did not change wide velocity"
    );
    assert_ne!(got.position.x.to_bits(), bare_p.x.to_bits());
    assert_eq!(world.bodies[0].angular_velocity, Vec3::ZERO);
}

#[test]
fn an_offset_thruster_keeps_torque_and_force() {
    let mut world = genos_physics::circular_orbit_world();
    open_thruster(&mut world, Vec3::new(0.0, 2.0, 0.0), 1_000.0);
    let start = require_orbit(&world);
    let dt = 1.0_f32 / 60.0;
    step(&mut world, dt);
    let thrust = chassis_thrust(1_000.0);
    let (position, velocity) = independent_verlet(
        start.position,
        start.velocity,
        start.gm,
        thrust,
        f64::from(dt),
    );
    let got = require_orbit(&world);
    assert_wide_bits(got.position, position);
    assert_wide_bits(got.velocity, velocity);
    let mut plain = genos_physics::circular_orbit_world();
    open_thruster(&mut plain, Vec3::new(0.0, 2.0, 0.0), 1_000.0);
    drop_orbit(&mut plain);
    assert!(plain
        .vehicles
        .first()
        .is_some_and(|vehicle| { vehicle.space.is_some_and(|space| space.orbit.is_none()) }));
    step(&mut plain, dt);
    assert_eq!(
        world.bodies[0].angular_velocity.x.to_bits(),
        plain.bodies[0].angular_velocity.x.to_bits()
    );
    assert_eq!(
        world.bodies[0].angular_velocity.y.to_bits(),
        plain.bodies[0].angular_velocity.y.to_bits()
    );
    assert_eq!(
        world.bodies[0].angular_velocity.z.to_bits(),
        plain.bodies[0].angular_velocity.z.to_bits()
    );
    let omega = -3.0_f32 * dt;
    let spun = world.bodies[0].angular_velocity.z.to_bits();
    assert!(
        spun.abs_diff(omega.to_bits()) <= 1,
        "offset torque left ωz more than one ulp from -3 dt"
    );
    assert_eq!(
        world.bodies[0].angular_velocity.x.to_bits(),
        0.0_f32.to_bits()
    );
    assert_eq!(
        world.bodies[0].angular_velocity.y.to_bits(),
        0.0_f32.to_bits()
    );
}

#[test]
fn a_contact_does_not_keep_the_chassis_off_the_orbit() {
    let mut clean = genos_physics::circular_orbit_world();
    let mut hit = genos_physics::circular_orbit_world();
    let origin = require_orbit(&clean).position;
    clean.shift_origin(origin);
    hit.shift_origin(origin);
    hit.insert(Body::cuboid(
        Vec3::ZERO,
        0.0,
        Vec3::new(200.0, 200.0, 200.0),
    ));
    let dt = 1.0_f32 / 60.0;
    step(&mut clean, dt);
    step(&mut hit, dt);
    assert_eq!(
        clean.step_stats.contact_points, 0,
        "the clean orbit touched something"
    );
    assert!(
        hit.step_stats.contact_points > 0,
        "the overlapping box produced no contact, so the oracle is weak"
    );
    assert_wide_bits(require_orbit(&hit).position, require_orbit(&clean).position);
    assert_wide_bits(require_orbit(&hit).velocity, require_orbit(&clean).velocity);
    assert_eq!(hit.bodies[0].position, clean.bodies[0].position);
    assert_eq!(hit.bodies[0].velocity, clean.bodies[0].velocity);
}

#[test]
fn a_sleeping_orbit_does_not_move() {
    let mut world = genos_physics::circular_orbit_world();
    assert!(
        world
            .vehicles
            .first()
            .is_some_and(|vehicle| vehicle.space.is_some_and(|space| space.orbit.is_some())),
        "fixture stores an orbit"
    );
    let Some(orbit) = orbit_slot(&mut world) else {
        return;
    };
    orbit.velocity = WidePos::ZERO;
    world.bodies[0].velocity = Vec3::ZERO;
    world.bodies[0].sleeping = true;
    let before = require_orbit(&world).position;
    let pose = world.bodies[0].position;
    step(&mut world, DT_LONG);
    let after = require_orbit(&world).position;
    assert_wide_bits(before, after);
    assert!(world.bodies[0].sleeping);
    assert_eq!(world.bodies[0].position, pose);
    assert_eq!(world.bodies[0].velocity, Vec3::ZERO);
}

#[test]
fn a_non_finite_gm_leaves_the_wide_position() {
    let mut world = genos_physics::circular_orbit_world();
    world.gravity = GRAVITY;
    assert!(
        world
            .vehicles
            .first()
            .is_some_and(|vehicle| vehicle.space.is_some_and(|space| space.orbit.is_some())),
        "fixture stores an orbit"
    );
    let Some(orbit) = orbit_slot(&mut world) else {
        return;
    };
    orbit.gm = f64::NAN;
    orbit.velocity = WidePos::ZERO;
    world.bodies[0].velocity = Vec3::ZERO;
    let before = require_orbit(&world).position;
    let pose = world.bodies[0].position;
    step(&mut world, 1.0 / 60.0);
    let after = require_orbit(&world);
    assert_wide_bits(before, after.position);
    assert!(after.gm.is_nan());
    assert_eq!(world.bodies[0].position, pose);
    assert_eq!(
        world.bodies[0].velocity,
        Vec3::ZERO,
        "a rejected orbit still took the f32 gravity kick"
    );
}

fn drop_orbit(world: &mut World) {
    let Some(vehicle) = world.vehicles.first_mut() else {
        return;
    };
    let Some(space) = vehicle.space.as_mut() else {
        return;
    };
    space.orbit = None;
}

fn chassis_thrust(newtons: f32) -> WidePos {
    // The chassis stores mass as an `f32` inverse. The wide step widens that value.
    let scale = f64::from(1.0_f32 / 1_000.0_f32);
    let accel = f64::from(newtons) * scale;
    assert!(
        (accel - f64::from(newtons) / 1_000.0).abs() < 1.0e-4,
        "f32 inverse mass is not the 1 000 kg chassis"
    );
    WidePos::new(accel, 0.0, 0.0)
}

fn orbit_slot(world: &mut World) -> Option<&mut Orbit> {
    world
        .vehicles
        .first_mut()
        .and_then(|vehicle| vehicle.space.as_mut())
        .and_then(|space| space.orbit.as_mut())
}

fn open_thruster(world: &mut World, local_position: Vec3, max_force: f32) {
    let Some(space) = world
        .vehicles
        .first_mut()
        .and_then(|vehicle| vehicle.space.as_mut())
    else {
        assert!(world
            .vehicles
            .first()
            .is_some_and(|vehicle| vehicle.space.is_some()));
        return;
    };
    space.count = 1;
    space.thrusters[0] = Thruster {
        local_position,
        local_direction: Vec3::X,
        max_force,
        throttle: 1.0,
    };
}

fn require_orbit(world: &World) -> Orbit {
    let found = world
        .vehicles
        .first()
        .and_then(|vehicle| vehicle.space)
        .and_then(|space| space.orbit);
    assert!(found.is_some(), "fixture stores an orbit");
    found.unwrap_or(Orbit {
        position: WidePos::ZERO,
        velocity: WidePos::ZERO,
        gm: 0.0,
    })
}

fn same_orbit(left: &World, right: &World) -> bool {
    let a = require_orbit(left);
    let b = require_orbit(right);
    a.position.x.to_bits() == b.position.x.to_bits()
        && a.position.y.to_bits() == b.position.y.to_bits()
        && a.position.z.to_bits() == b.position.z.to_bits()
        && a.velocity.x.to_bits() == b.velocity.x.to_bits()
        && a.velocity.y.to_bits() == b.velocity.y.to_bits()
        && a.velocity.z.to_bits() == b.velocity.z.to_bits()
        && a.gm.to_bits() == b.gm.to_bits()
        && left.bodies[0].position == right.bodies[0].position
        && left.bodies[0].velocity == right.bodies[0].velocity
}

/// Velocity Verlet. `thrust` is added to the central acceleration at both kicks.
fn independent_verlet(
    position: WidePos,
    velocity: WidePos,
    gm: f64,
    thrust: WidePos,
    dt: f64,
) -> (WidePos, WidePos) {
    let kick = point_pull(position, gm, thrust);
    let half = dt * 0.5;
    let midway = WidePos::new(
        velocity.x + kick.x * half,
        velocity.y + kick.y * half,
        velocity.z + kick.z * half,
    );
    let next = WidePos::new(
        position.x + midway.x * dt,
        position.y + midway.y * dt,
        position.z + midway.z * dt,
    );
    let land = point_pull(next, gm, thrust);
    let velocity = WidePos::new(
        midway.x + land.x * half,
        midway.y + land.y * half,
        midway.z + land.z * half,
    );
    (next, velocity)
}

fn point_pull(position: WidePos, gm: f64, thrust: WidePos) -> WidePos {
    let r2 = position.x * position.x + position.y * position.y + position.z * position.z;
    let radius = r2.sqrt();
    let cube = r2 * radius;
    let scale = -gm / cube;
    let mut accel = WidePos::new(position.x * scale, position.y * scale, position.z * scale);
    if thrust.x != 0.0 || thrust.y != 0.0 || thrust.z != 0.0 {
        accel = WidePos::new(accel.x + thrust.x, accel.y + thrust.y, accel.z + thrust.z);
    }
    accel
}

fn assert_wide_bits(got: WidePos, want: WidePos) {
    assert_eq!(got.x.to_bits(), want.x.to_bits(), "wide x");
    assert_eq!(got.y.to_bits(), want.y.to_bits(), "wide y");
    assert_eq!(got.z.to_bits(), want.z.to_bits(), "wide z");
}

fn angular_momentum(position: WidePos, velocity: WidePos) -> f64 {
    position.x * velocity.y - position.y * velocity.x
}

fn specific_energy(position: WidePos, velocity: WidePos, gm: f64) -> f64 {
    let speed_sq = velocity.x * velocity.x + velocity.y * velocity.y + velocity.z * velocity.z;
    0.5 * speed_sq - gm / radius(position)
}

fn radius(position: WidePos) -> f64 {
    (position.x * position.x + position.y * position.y + position.z * position.z).sqrt()
}

fn f32_radius(position: Vec3) -> f64 {
    let x = f64::from(position.x);
    let y = f64::from(position.y);
    let z = f64::from(position.z);
    (x * x + y * y + z * z).sqrt()
}
