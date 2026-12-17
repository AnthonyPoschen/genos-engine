use genos_math::{optics::GerstnerWave, Quat, Vec3};
use genos_physics::{step, water::RiverPoint, Body, FloatBox, WidePos, World, GRAVITY};

const DT: f32 = 1.0 / 60.0;
const HALF: Vec3 = Vec3::new(2.0, 0.5, 1.0);

fn boat() -> Result<World, String> {
    let mut world = World::new(GRAVITY);
    let hull = world.insert(Body::cuboid(Vec3::Y * 0.25, 2_000.0, HALF));
    world.bodies[hull].friction = 0.65;
    world.set_buoyancy(hull, vec![FloatBox::new(Vec3::ZERO, HALF)])?;
    Ok(world)
}

fn run(world: &mut World, ticks: usize) {
    for _ in 0..ticks {
        step(world, DT);
    }
}

#[test]
fn the_reference_box_balances_weight_and_loses_momentum_to_water() -> Result<(), String> {
    let mut world = World::new(GRAVITY);
    world.water.add_ocean(0.0, 10.0, vec![])?;
    let half = Vec3::new(1.0, 0.5, 1.0);
    let id = world.insert(Body::cuboid(Vec3::Y * 0.25, 1000.0, half));
    world.set_buoyancy(id, vec![FloatBox::new(Vec3::ZERO, half)])?;
    world.bodies[id].velocity.x = 4.0;
    step(&mut world, DT);
    let load = world.water_load(id).ok_or("missing displacement")?;
    assert!((load.buoyancy_n - 9810.0).abs() < 0.01);
    assert!((load.drag_n.x + 8000.0).abs() < 0.01);
    let v = world.bodies[id].velocity;
    assert!(
        (v.x - 3.866_667).abs() < 1.0e-6 && v.y.abs() < 1.0e-6,
        "{v:?}"
    );
    assert!(world.bodies[id].angular_velocity.z < 0.0);
    Ok(())
}

#[test]
fn a_tilted_drop_recovers_then_a_real_deck_load_adds_draft_and_heel() -> Result<(), String> {
    let mut world = boat()?;
    world.water.add_ocean(0.0, 10.0, vec![])?;
    world.bodies[0].position.y = 1.2;
    world.bodies[0].orientation = Quat::from_axis_angle(Vec3::X, 0.28);
    run(&mut world, 360);
    let hull = &world.bodies[0];
    assert!(
        (hull.position.y - 0.25).abs() < 0.001 && hull.velocity.y.abs() < 0.001,
        "{:?} {:?}",
        hull.position,
        hull.velocity
    );
    assert!(hull.orientation.rotate(Vec3::Y).y > 0.9999);
    let cargo = world.insert(Body::cuboid(
        hull.position + Vec3::new(0.0, 0.75, 0.55),
        400.0,
        Vec3::new(0.35, 0.2, 0.25),
    ));
    run(&mut world, 480);
    let hull = &world.bodies[0];
    let up = hull.orientation.rotate(Vec3::Y);
    let load = world.water_load(0).ok_or("missing displacement")?;
    let cargo_pos = world.bodies[cargo].position;
    assert!(
        cargo_pos.y > 0.75
            && (cargo_pos.z - hull.position.z) > 0.2
            && (cargo_pos.z - hull.position.z) < 1.0,
        "{cargo_pos:?}"
    );
    assert!(
        (load.volume_m3 - 2.4).abs() < 0.04 && (hull.position.y - 0.20).abs() < 0.01,
        "{load:?} {:?}",
        hull.position
    );
    assert!(
        up.z > 0.05 && up.y > 0.96 && hull.angular_velocity.length() < 0.02,
        "{up:?} {:?}",
        hull.angular_velocity
    );
    world.remove(cargo);
    run(&mut world, 360);
    assert!((world.bodies[0].position.y - 0.25).abs() < 0.001);
    Ok(())
}

#[test]
fn waves_wake_the_hull_and_keep_it_moving_after_the_sleep_window() -> Result<(), String> {
    let mut world = boat()?;
    world.water.add_ocean(
        0.0,
        15.0,
        vec![GerstnerWave {
            direction: [1.0, 0.0],
            amplitude: 0.18,
            wavelength: 12.0,
            speed: 3.0,
            steepness: 0.45,
        }],
    )?;
    world.bodies[0].sleeping = true;
    run(&mut world, 240);
    let mut low = f32::MAX;
    let mut high = f32::MIN;
    let mut pitch = 0.0_f32;
    for _ in 0..240 {
        step(&mut world, DT);
        let hull = &world.bodies[0];
        low = low.min(hull.position.y);
        high = high.max(hull.position.y);
        pitch = pitch.max(hull.orientation.rotate(Vec3::X).y.abs());
    }
    assert!(
        high - low > 0.22 && high < 0.55 && low > -0.05,
        "{low} {high}"
    );
    assert!(pitch > 0.05 && pitch < 0.2, "{pitch}");
    Ok(())
}

#[test]
fn current_carries_a_hull_under_a_dry_bridge_and_into_a_solid_pier() -> Result<(), String> {
    let mut world = boat()?;
    world.origin = WidePos::new(-23000.0, 152.0, 12000.0);
    let endpoint = |x: f64| RiverPoint {
        center: WidePos::new(
            world.origin.x + x,
            world.origin.y - x * 0.003,
            world.origin.z,
        ),
        width: 20.0,
        depth: 4.0,
        speed: 2.0,
    };
    world
        .water
        .add_river(vec![endpoint(-50.0), endpoint(50.0)])?;
    let deck = world.insert(Body::cuboid(
        Vec3::new(4.0, 6.0, 0.0),
        0.0,
        Vec3::new(2.0, 0.2, 10.0),
    ));
    assert!(world
        .set_buoyancy(deck, vec![FloatBox::new(Vec3::ZERO, HALF)])
        .is_err());
    world.insert(Body::cuboid(
        Vec3::new(13.0, 1.0, 0.0),
        0.0,
        Vec3::new(1.0, 3.0, 2.5),
    ));
    run(&mut world, 360);
    let hull = &world.bodies[0];
    assert!(
        hull.position.x > 7.0 && hull.velocity.x > 1.5 && hull.position.y < 0.24,
        "{:?} {:?}",
        hull.position,
        hull.velocity
    );
    run(&mut world, 240);
    let hull = &world.bodies[0];
    assert!(
        (hull.position.x - 10.0).abs() < 0.05 && hull.velocity.x.abs() < 0.1,
        "{:?} {:?}",
        hull.position,
        hull.velocity
    );
    Ok(())
}

#[test]
fn buoyancy_stops_at_the_bed_and_the_bank_and_when_detached() -> Result<(), String> {
    let mut world = boat()?;
    world.water.add_lake(
        vec![[-4.0, -3.0], [4.0, -3.0], [4.0, 3.0], [-4.0, 3.0]],
        0.0,
        0.6,
    )?;
    assert!(world
        .set_buoyancy(0, vec![FloatBox::new(Vec3::ZERO, Vec3::ZERO)])
        .is_err());
    world.set_position(0, Vec3::Y * -0.25);
    step(&mut world, DT);
    assert!((world.water_load(0).ok_or("missing displacement")?.volume_m3 - 4.8).abs() < 0.001);
    for pos in [Vec3::Y * -2.0, Vec3::Z * 6.0, Vec3::Y * 6.0] {
        world.set_position(0, pos);
        world.bodies[0].velocity = Vec3::ZERO;
        step(&mut world, DT);
        assert_eq!(world.bodies[0].velocity, GRAVITY * DT);
    }
    world.set_buoyancy(0, vec![])?;
    world.set_position(0, Vec3::ZERO);
    world.bodies[0].velocity = Vec3::ZERO;
    step(&mut world, DT);
    assert_eq!(world.bodies[0].velocity, GRAVITY * DT);
    Ok(())
}

#[test]
fn two_afloat_hulls_exchange_momentum_then_settle() -> Result<(), String> {
    let mut world = boat()?;
    world.water.add_ocean(0.0, 10.0, vec![])?;
    let second = world.insert(Body::cuboid(Vec3::new(5.0, 0.25, 0.6), 2_000.0, HALF));
    world.set_buoyancy(second, vec![FloatBox::new(Vec3::ZERO, HALF)])?;
    world.bodies[0].velocity.x = 4.0;
    let mut impact = false;
    let mut yaw_rate = 0.0_f32;
    for _ in 0..90 {
        step(&mut world, DT);
        impact |= world.step_stats.contact_points > 0;
        yaw_rate = yaw_rate.max(world.bodies[second].angular_velocity.y.abs());
    }
    let target = &world.bodies[second];
    eprintln!(
        "impact={impact}, target {:?}, yaw rate {yaw_rate}",
        target.position
    );
    assert!(impact && target.position.x > 5.6 && target.velocity.x > 0.3);
    assert!(yaw_rate > 0.03, "an offset hit should turn the second boat");
    run(&mut world, 480);
    for hull in &world.bodies {
        assert!((hull.position.y - 0.25).abs() < 0.01);
        assert!(hull.orientation.rotate(Vec3::Y).y > 0.999);
    }
    Ok(())
}

#[test]
fn live_queries_match_serial_after_thrust_teleport_and_region_changes() -> Result<(), String> {
    use genos_physics::water::{WaterRequest, WaterThread};
    use std::time::{Duration, Instant};
    let ocean = || -> Result<World, String> {
        let mut world = boat()?;
        world.water.add_ocean(
            0.0,
            8.0,
            vec![GerstnerWave {
                direction: [0.8, 0.6],
                amplitude: 0.3,
                wavelength: 8.0,
                speed: 2.5,
                steepness: 0.3,
            }],
        )?;
        Ok(world)
    };
    let mut live = ocean()?;
    let mut serial = ocean()?;
    let source = live.water.clone();
    let worker = WaterThread::start(
        WaterRequest {
            input: (),
            generation: 0,
            paused: true,
            stop_at: None,
        },
        |(), _| Ok(()),
    )?;
    worker.serve(&source);
    let deadline = Instant::now() + Duration::from_secs(3);
    for tick in 0..32 {
        if tick > 0 {
            while worker.buoyancy_batches().0 < tick {
                if Instant::now() > deadline {
                    return Err(format!("no query batch at tick {tick}"));
                }
                std::thread::yield_now();
            }
        }
        let before = worker.buoyancy_batches().1;
        for world in [&mut live, &mut serial] {
            world.bodies[0].velocity.x += 0.2;
            match tick {
                4 => world.set_position(0, Vec3::new(3.5, -0.1, 0.0)),
                6 => world.origin.x += 0.25,
                8 => world.water_seconds = 25.0,
                10 => world.set_buoyancy(0, vec![FloatBox::new(Vec3::X * 0.15, HALF)])?,
                12 => world.bodies[0].orientation = Quat::from_axis_angle(Vec3::Z, 0.12),
                14 => {
                    world.water.add_lake(
                        vec![[-8., -8.], [8., -8.], [8., 8.], [-8., 8.]],
                        0.3,
                        1.0,
                    )?;
                }
                _ => {}
            }
        }
        if tick == 14 {
            assert!(!source.same_columns(&live.water));
            worker.serve(&live.water);
        }
        step(&mut live, DT);
        step(&mut serial, DT);
        assert_eq!(live, serial, "tick {tick}");
        let expected = !matches!(tick, 0 | 4 | 6 | 8 | 10 | 12 | 14);
        assert_eq!(
            worker.buoyancy_batches().1 - before,
            u64::from(expected),
            "tick {tick}"
        );
    }
    drop(worker);
    step(&mut live, DT);
    step(&mut serial, DT);
    assert_eq!(live, serial);
    Ok(())
}
