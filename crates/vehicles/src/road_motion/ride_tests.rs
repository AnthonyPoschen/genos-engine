use super::{RoadCar, Tuning, Vec3};
use genos_scene::Mat4;

const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);

fn truck() -> Result<RoadCar, &'static str> {
    truck_at(Vec3::ZERO)
}

pub(super) fn truck_at(eye: Vec3) -> Result<RoadCar, &'static str> {
    let mut car = RoadCar::new(eye, 0., 3.3, 1.82, 0.47, &FLAT).ok_or("level road")?;
    car.set_steering(super::Steering {
        inner_degrees: 43.,
        lock_seconds: 0.84,
        return_seconds: Some(0.38),
    });
    car.suspend(Tuning {
        wheel: None,
        mass_kg: 3000.,
        spring_n_m: [49_000.; 2],
        compression_ns_m: 5300.,
        rebound_ns_m: 7400.,
        bump_damping_ns_m: 18000.,
        anti_roll_nm_rad: [10_500.; 2],
        cg_right_m: 0.,
        cg_forward_m: 0.,
        roll_arm_m: 0.59,
        cg_height_m: 0.87,
        bump_m: 0.07,
        droop_m: 0.10,
        grip: 0.84,
    });
    Ok(car)
}

#[test]
fn a_raised_corner_cannot_push_the_tyre_through_the_wheel_arch() -> Result<(), &'static str> {
    let mut car = truck()?;
    car.speed = 12.;
    let ledge = |p: Vec3| {
        Some(if p.x < 0. && (-5.0..-3.0).contains(&p.z) {
            0.42
        } else {
            0.
        })
    };
    let mut peak = 0.0_f32;
    for _ in 0..480 {
        car.step(1. / 120., 0., 0., false, &ledge);
        let body = Mat4::from_cols(car.body()).inverse();
        for (i, pose) in car.wheels().into_iter().enumerate() {
            let hub = body.transform_point(Mat4::from_cols(pose).transform_point(Vec3::ZERO));
            let x = if i % 2 == 0 { -0.91 } else { 0.91 };
            let z = if i < 2 { -1.65 } else { 1.65 };
            assert!(
                (hub.x - x).abs() < 0.0001 && (hub.z - z).abs() < 0.0001,
                "{hub:?}"
            );
            let height = hub.y - 0.47;
            peak = peak.max(height);
            assert!((-0.1001..=0.0701).contains(&height), "{hub:?}");
        }
    }
    assert!(peak > 0.069, "the ledge must engage the stop");
    assert!(car.body()[13].abs() < 0.001, "chassis failed to settle");
    Ok(())
}

#[test]
fn tapping_turns_gently_holding_reaches_lock_and_release_centres() -> Result<(), &'static str> {
    for speed in [0., 21.] {
        let mut car = truck()?;
        car.speed = speed;
        car.step(0.10, 0., 1., false, &FLAT);
        let tap = car.inner_degrees();
        assert!((0.1..1.5).contains(&tap));
        car.step(0.4, 0., 1., false, &FLAT);
        assert!(car.inner_degrees() > tap * 5. && car.inner_degrees() < 25.);
        car.step(1., 0., 1., false, &FLAT);
        assert!((car.inner_degrees() - 43.).abs() < 0.01);
        let [_, right, _, _] = car.wheels();
        let steering = Mat4::from_cols(car.body())
            .inverse()
            .transform_vector(Vec3::new(right[0], right[1], right[2]));
        assert!((steering.z.atan2(steering.x).to_degrees() - 43.).abs() < 0.01);
        car.step(0.4, 0., 0., false, &FLAT);
        assert!(car.inner_degrees().abs() < 0.01);
    }
    Ok(())
}

#[test]
fn hard_turns_load_the_outer_tyres_and_the_body_recovers() -> Result<(), &'static str> {
    for steer in [-1., 1.] {
        let mut car = truck()?;
        car.speed = 22.;
        car.step(1., 0., steer, false, &FLAT);
        let roll = car.body()[1];
        assert!((0.04..0.09).contains(&(roll * steer)), "roll {roll}");
        let ride = car.suspension().ok_or("suspension")?;
        let [fl, fr, rl, rr] = ride.loads;
        assert!((fl - fr) * steer > 2000. && (rl - rr) * steer > 2000.);
        assert!(ride.lateral.abs() < 8.25);
        car.step(1., 0., 0., false, &FLAT);
        car.step(0.7, 0., 0., false, &FLAT);
        assert!(
            car.body()[1].abs() < 0.003,
            "recovery {} yaw {} slide {:?}",
            car.body()[1],
            car.yaw,
            car.slide
        );
    }
    Ok(())
}

#[test]
fn acceleration_squats_braking_dives_and_rest_settles() -> Result<(), &'static str> {
    let mut car = truck()?;
    car.step(1., 1., 0., false, &FLAT);
    let [fl, _, rl, _] = car.suspension().ok_or("suspension")?.travel;
    assert!(fl < -0.02 && rl > 0.02);
    car.step(0.35, 0., 0., true, &FLAT);
    let [fl, _, rl, _] = car.suspension().ok_or("suspension")?.travel;
    assert!(fl > 0.04 && rl < -0.04);
    car.step(1., 0., 0., true, &FLAT);
    car.step(0.5, 0., 0., true, &FLAT);
    let ride = car.suspension().ok_or("suspension")?;
    assert!(
        ride.travel.iter().all(|v| v.abs() < 0.003),
        "settle {:?} {} {:?}",
        ride.travel,
        car.speed,
        car.handling.angular
    );
    assert!(
        ride.loads.iter().all(|n| (n - 7357.5).abs() < 120.),
        "load {:?} speed {}",
        ride.loads,
        car.speed
    );
    Ok(())
}

#[test]
fn braking_at_full_lock_slows_the_car_and_keeps_it_turning() -> Result<(), &'static str> {
    for (throttle, brake) in [(0., true), (-1., false)] {
        let mut car = truck()?;
        car.step(1., 0., 1., false, &FLAT);
        car.speed = 25.;
        car.step(1., throttle, 1., brake, &FLAT);
        let ride = car.suspension().ok_or("suspension")?;
        assert!((16.5..21.0).contains(&car.speed), "speed {}", car.speed);
        assert!(
            ride.lateral > 4. && car.yaw() > 0.18,
            "lateral {} yaw {} speed {}",
            ride.lateral,
            car.yaw,
            car.speed
        );
        assert!(ride.longitudinal.hypot(ride.lateral) < 8.26);
        assert!((car.inner_degrees() - 43.).abs() < 0.01);
        if brake {
            for _ in 0..4 {
                car.step(1., throttle, 1., brake, &FLAT);
            }
            assert!(car.speed.abs() < 0.01, "braking stop {}", car.speed);
        }
    }
    Ok(())
}

pub(super) fn obstacle(
    face: [[f32; 3]; 3],
) -> Result<std::sync::Arc<genos_terrain::collision::Obstacles>, String> {
    named_obstacle(face, "wall.solid")
}

pub(super) fn named_obstacle(
    face: [[f32; 3]; 3],
    name: &str,
) -> Result<std::sync::Arc<genos_terrain::collision::Obstacles>, String> {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
    use genos_terrain::collision::Obstacles;
    use std::sync::Arc;

    let mut index = Obstacles::default();
    index.add_model(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: face.to_vec(),
                indices: vec![0, 1, 2],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![MeshInstance {
            node_name: Some(name.to_owned()),
            transform: Mat4::IDENTITY.cols,
            mesh: 0,
            skin: None,
        }],
        ..GltfScene::default()
    })?;
    index.build();
    Ok(Arc::new(index))
}

#[test]
fn a_sprung_truck_crosses_the_deck_and_drives_underneath() -> Result<(), String> {
    use genos_terrain::collision::Surface;
    use std::f32::consts::FRAC_PI_2;

    let bridge = named_obstacle(
        [[-12., 8., 14.], [12., 8., 14.], [0., 8., -32.]],
        "bridge.asphalt.deck",
    )?;
    let ground = |p: Vec3| {
        let terrain = if p.z.abs() > 14. { 8. } else { 0. };
        Some(bridge.support_height(p, terrain))
    };
    let tune = truck()?.suspension().ok_or("suspension")?.tune;
    for (eye, yaw, level, surface) in [
        (Vec3::new(0., 9.7, 20.), 0., 8., Surface::Pavement),
        (Vec3::new(-20., 1.7, 0.), FRAC_PI_2, 0., Surface::Dirt),
    ] {
        let mut car = RoadCar::new(eye, yaw, 3.3, 1.82, 0.47, &ground).ok_or("approach")?;
        car.set_body(Vec3::Y * 1.1, Vec3::new(1., 0.8, 2.5), Some(bridge.clone()));
        car.suspend(tune);
        car.speed = 16.;
        let mut midpoint = None;
        for _ in 0..360 {
            car.step(1. / 120., 0., 0., false, &ground);
            let pose = car.body();
            assert!(
                (pose[13] - level).abs() < 0.05,
                "vehicle left the road at {:?}",
                &pose[12..15]
            );
            if pose[12].hypot(pose[14]) < 1. {
                midpoint = Some(
                    car.suspension()
                        .ok_or("suspension")?
                        .patches
                        .map(|p| p.surface),
                );
            }
        }
        assert_eq!(midpoint, Some([surface; 4]));
        assert!((car.body()[12] - eye.x).hypot(car.body()[14] - eye.z) > 37.);
    }
    Ok(())
}

#[test]
fn a_parked_vehicle_blocks_the_lane_until_it_moves() -> Result<(), String> {
    let mut car = truck()?;
    let center = Vec3::Y * 1.1;
    let half = Vec3::new(1., 0.78, 2.5);
    car.set_body(center, half, Some(std::sync::Arc::default()));
    let parked = |x| super::Hull::new(Mat4::from_translation(Vec3::new(x, 0., -10.)), center, half);
    car.set_parked(&[parked(5.), parked(0.)]);
    for _ in 0..180 {
        car.step(1. / 60., 1., 0., false, &FLAT);
    }
    let stopped = car.body()[14];
    assert!((-5.1..-4.9).contains(&stopped), "stopped at {stopped}");
    car.set_parked(&[parked(5.)]);
    for _ in 0..120 {
        car.step(1. / 60., 1., 0., false, &FLAT);
    }
    assert!(car.body()[14] < -10., "truck did not clear the bay");
    Ok(())
}

#[test]
fn the_body_can_settle_at_a_wall_and_drive_away() -> Result<(), String> {
    let index = obstacle([[-8., 0., 16_396.], [8., 0., 16_396.], [0., 6., 16_396.]])?;
    // One float step here is about 2 mm. Vary the stopping gap and how
    // long the springs settle before the driver pulls away.
    for n in 0_i16..120 {
        let pause = f32::from(n % 24) / 120.;
        let z = 16_384. + f32::from(n / 24) * 0.006;
        let mut car = truck_at(Vec3::Z * z)?;
        car.set_body(
            Vec3::Y * 1.108,
            Vec3::new(1., 0.782, 2.5),
            Some(index.clone()),
        );
        for _ in 0..180 {
            car.step(1. / 60., -1., 0., false, &FLAT);
        }
        assert!(
            car.blocked && car.speed().abs() < 0.06,
            "{} {} {:?} {:?}",
            car.blocked,
            car.speed(),
            car.body(),
            car.handling.angular
        );
        car.step(pause, 0., 0., false, &FLAT);
        let stopped = car.body()[14];
        assert!(
            (16_393.3..16_393.55).contains(&stopped),
            "stopped at {stopped}"
        );
        for _ in 0..45 {
            car.step(1. / 60., 1., 0., false, &FLAT);
        }
        assert!(
            !car.blocked && car.speed() > 3. && car.body()[14] < stopped - 1.,
            "stuck after {pause}s at {stopped}, speed {}",
            car.speed()
        );
    }
    Ok(())
}

#[test]
fn a_downhill_impact_cannot_suspend_four_unloaded_wheels() -> Result<(), String> {
    // A rock face rising 0.75 m per metre. The nose catches it while the
    // chassis is falling and the wheels have reached full droop.
    let mut car = truck()?;
    car.set_body(
        Vec3::Y * 1.1,
        Vec3::new(1., 0.78, 2.5),
        Some(obstacle([[-5., 0., -1.4], [5., 0., -1.4], [0., 3., -5.4]])?),
    );
    let ride = car.ride.as_mut().ok_or("springs")?;
    ride.offset.x = 0.59;
    car.pose.body.cols[13] += 0.59;
    ride.loads.fill(0.);
    car.speed = 4.;
    let mut hit = false;
    for _ in 0..360 {
        car.step(1. / 120., 0., 0., false, &FLAT);
        hit |= car.blocked;
    }
    assert!(hit, "missed the rock");
    let ride = car.suspension().ok_or("suspension")?;
    assert!(
        ride.loads.iter().sum::<f32>() > 20000.,
        "hung at {:?}, loads {:?}",
        ride.offset,
        ride.loads
    );
    let landed = car.body()[14];
    car.step(1., -1., 0., false, &FLAT);
    assert!(car.body()[14] > landed + 1. && !car.blocked);
    Ok(())
}

fn approach(name: &str, speed: f32) -> Result<RoadCar, String> {
    impact_at_speed(name, speed, 110)
}

fn impact_at_speed(name: &str, speed: f32, guard: u32) -> Result<RoadCar, String> {
    collide(name, speed, guard, false)
}

#[test]
fn a_prediction_does_not_break_the_server_wall() -> Result<(), String> {
    let name = "damage.house.front.wall.solid";
    let predicted = collide(name, 13., 110, true)?;
    assert!(predicted.blocked);
    assert_eq!(predicted.obstacles.as_ref().unwrap().damage_revision(), 0);
    let server = collide(name, 13., 110, false)?;
    assert!(server.obstacles.as_ref().unwrap().is_destroyed("house", "front"));
    Ok(())
}

fn collide(name: &str, speed: f32, guard: u32, read_only: bool) -> Result<RoadCar, String> {
    let mut car = truck()?;
    car.set_body(
        Vec3::Y,
        Vec3::new(1.1, 0.7, 2.5),
        Some(named_obstacle(
            [[-8., 0., -5.], [8., 0., -5.], [0., 6., -5.]],
            name,
        )?),
    );
    car.enable_impacts(&genos_json::parse(&format!(
        r#"{{
        "restitution":0.2,"guard_kj":{guard},"engine_kj":260,
        "collapse_after":2,"pieces":{{"timber":14,"wall":90,"support":140}}
    }}"#,
    ))?)?;
    car.read_only_world = read_only;
    car.speed = speed;
    for _ in 0..240 {
        car.step(1. / 120., 0., 0., false, &FLAT);
        if car.hit.is_some() {
            return Ok(car);
        }
    }
    Err("missed contact".to_owned())
}

#[test]
fn hard_impacts_rebound_and_consume_guard_before_engine() -> Result<(), String> {
    let mild = approach("rock.solid", 7.)?;
    let [guard, engine] = mild.condition().ok_or("no wear")?;
    assert!(mild.blocked && mild.speed() < -1.);
    assert!((0. ..1.).contains(&guard) && (engine - 1.).abs() < f32::EPSILON);
    let bare = impact_at_speed("rock.solid", 7., 0)?;
    let [guard, engine] = bare.condition().ok_or("no wear")?;
    assert!(guard == 0. && engine > 0. && engine < 1.);
    let hard = approach("rock.solid", 12.)?;
    let [guard, engine] = hard.condition().ok_or("no wear")?;
    assert!(hard.speed() < mild.speed());
    assert!(guard == 0. && engine > 0. && engine < 1.);
    let wreck = approach("rock.solid", 20.)?;
    assert_eq!(wreck.condition(), Some([0., 0.]));
    Ok(())
}

#[test]
fn wall_absorbs_a_small_hit_but_a_breach_keeps_forward_momentum() -> Result<(), String> {
    let name = "damage.house.front.wall.solid";
    let mut slow = approach(name, 5.)?;
    assert!(slow.blocked && slow.speed() < 0. && slow.speed() > -0.5);
    slow.step(1., 1., 0., false, &FLAT);
    slow.step(1., 1., 0., false, &FLAT);
    assert_eq!(slow.obstacles.as_ref().ok_or("scene")?.damage_revision(), 0);
    assert_eq!(slow.impact.as_ref().ok_or("wear")?.count, 1);
    let mut fast = approach(name, 13.)?;
    assert!(!fast.blocked && (6. ..11.).contains(&fast.speed()));
    let [guard, engine] = fast.condition().ok_or("no wear")?;
    assert!((guard - 65. / 110.).abs() < 0.001 && (engine - 1.).abs() < f32::EPSILON);
    fast.step(1., 0., 0., false, &FLAT);
    assert!(fast.body()[14] < -8.);
    assert!(fast
        .obstacles
        .as_ref()
        .ok_or("scene")?
        .is_destroyed("house", "front"));
    fast.reset_damage();
    assert!(!fast
        .obstacles
        .as_ref()
        .ok_or("scene")?
        .is_destroyed("house", "front"));
    let fence = approach("damage.yard.a.timber.solid", 13.)?;
    assert!(fence.speed() > 11. && fence.condition().ok_or("no wear")?[0] > guard);
    Ok(())
}

#[test]
fn tyres_roll_onto_a_tread_and_restart_on_a_flight() -> Result<(), &'static str> {
    let mut car = truck()?;
    let stairs = |p: Vec3| Some(((-p.z - 2.) / 0.4).ceil().clamp(0., 16.) * 0.17);
    let at = |z| car.axles.rolling_height(Vec3::Z * z, -Vec3::Z, &stairs);
    assert_eq!(at(-1.5), Some(0.47));
    assert!(at(-1.8).is_some_and(|y| (0.5..0.64).contains(&y)));
    for _ in 0..240 {
        car.step(1. / 120., 1., 0., false, &stairs);
        if car.body()[14] < -4. {
            break;
        }
    }
    car.step(1., 0., 0., true, &stairs);
    assert!(
        car.speed().abs() < 0.05 && (-8. ..-4.).contains(&car.body()[14]),
        "stairs {} {:?} {:?}",
        car.speed,
        car.body(),
        car.suspension().map(|r| r.loads)
    );
    for _ in 0..480 {
        car.step(1. / 120., 1., 0., false, &stairs);
    }
    assert!(car.body()[14] < -12. && (car.body()[13] - 2.72).abs() < 0.03);
    Ok(())
}

pub(super) fn compliant_truck() -> Result<RoadCar, &'static str> {
    let mut car = truck()?;
    let mut tune = car.suspension().ok_or("missing suspension")?.tune;
    tune.wheel = Some(super::WheelTuning {
        roll_centers_m: [0.; 2],
        friction_n: [0.; 2],
        unsprung_kg: 100.,
        tyre: super::TyreSpring::linear(200_000.),
        rim_radius_m: None,
        tyre_damping_ns_m: 0.,
        relief_mps: 0.75,
        compression_limit_n: 2600.,
        rebound_limit_n: 4800.,
    });
    car.suspend(tune);
    Ok(car)
}

#[test]
fn tyre_carries_whole_corner_but_spring_only_carries_sprung_mass() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    for _ in 0..120 {
        car.step(1. / 120., 0., 0., false, &FLAT);
    }
    let ride = car.suspension().ok_or("missing suspension")?;
    for i in 0..4 {
        assert!((ride.loads[i] - 750. * 9.81).abs() < 1.);
        assert!((ride.spring[i] - 650. * 9.81).abs() < 1.);
        assert!((ride.deflection[i] - 0.03679).abs() < 0.0001);
        assert!(ride.travel[i].abs() < 0.0001);
    }
    Ok(())
}

#[test]
fn a_step_loads_the_tyre_before_the_hub_follows_and_releases_on_drop() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    let tick = 1. / 120.;
    let raised = |_: Vec3| Some(0.12);
    car.step(tick, 0., 0., false, &raised);
    let ride = car.suspension().ok_or("missing suspension")?;
    assert!((ride.loads[0] - 750. * 9.81 - 24_000.).abs() < 1.);
    assert!((0.005..0.02).contains(&ride.travel[0]));
    assert!((ride.damper[0] - 2600.).abs() < 1.);
    for _ in 0..480 {
        car.step(tick, 0., 0., false, &raised);
    }
    assert!((car.body()[13] - 0.12).abs() < 0.001);
    let mut rebound = 0_f32;
    let mut lost_contact = false;
    for _ in 0..480 {
        car.step(tick, 0., 0., false, &FLAT);
        let ride = car.suspension().ok_or("missing suspension")?;
        lost_contact |= ride.loads[0] == 0. && ride.patches[0].limit == 0.;
        rebound = rebound.min(ride.damper[0]);
        assert!((-0.1..=0.07).contains(&ride.travel[0]));
    }
    assert!(lost_contact);
    assert!((rebound + 4800.).abs() < 1., "{rebound}");
    assert!(car.body()[13].abs() < 0.001);
    Ok(())
}

#[test]
fn heavier_wheels_respond_more_slowly_to_the_same_road_step() -> Result<(), &'static str> {
    let response = |mass| -> Result<f32, &'static str> {
        let mut car = compliant_truck()?;
        let mut tune = car.suspension().ok_or("missing suspension")?.tune;
        let wheel = tune.wheel.as_mut().ok_or("missing wheel")?;
        wheel.unsprung_kg = mass;
        wheel.relief_mps = 0.2;
        car.suspend(tune);
        car.step(1. / 120., 0., 0., false, &|_| Some(0.08));
        let ride = car.suspension().ok_or("missing suspension")?;
        assert!((ride.damper[0] - 0.2 * tune.compression_ns_m).abs() < 1.);
        Ok(ride.wheel_speed[0])
    };
    let light = response(60.)?;
    let heavy = response(120.)?;
    assert!(heavy > 0. && (light - 2. * heavy).abs() < 0.001);
    Ok(())
}

#[test]
fn steering_through_centre_slews_at_the_commanded_rate_until_release() -> Result<(), &'static str> {
    let mut car = truck()?;
    car.step(1., 0., 1., false, &FLAT);
    for _ in 0..10 {
        let before = car.inner_degrees();
        car.step(0.1, 0., -1., false, &FLAT);
        let change = before - car.inner_degrees();
        assert!((4.9..5.3).contains(&change), "from {before} moved {change}");
    }
    car.step(0.69, 0., -1., false, &FLAT);
    assert!((car.inner_degrees() + 43.).abs() < 0.1);
    car.step(0.39, 0., 0., false, &FLAT);
    assert!(car.inner_degrees().abs() < 0.1);
    Ok(())
}

#[test]
fn locked_wheel_motion_recovers_the_whole_vehicle_inertia() -> Result<(), &'static str> {
    use genos_physics::Body;
    let mut car = compliant_truck()?;
    let mut tune = car.suspension().ok_or("ride")?.tune;
    tune.cg_forward_m = 0.25;
    tune.cg_right_m = 0.08;
    car.suspend(tune);
    let cargo = super::VehicleLoadPoint {
        mass_kg: 300.,
        support: Vec3::X,
        center: Vec3::new(0.5, 1., 1.),
        force_n: Vec3::ZERO,
    };
    car.set_loads(0., &[cargo])?;
    let ride = car.suspension().ok_or("missing suspension")?;
    let t = ride.tune;
    let wheel = t.wheel.ok_or("missing wheel")?;
    let half = Vec3::new(1.1, 0.8, 2.5);
    car.set_body(Vec3::ZERO, half, None);
    let ride = car.suspension().ok_or("ride")?;
    let mut chassis = car.chassis(ride, Mat4::IDENTITY);
    let mut whole = Body::cuboid(
        Vec3::ZERO,
        tune.mass_kg,
        Vec3::new(half.x, half.y.hypot(t.roll_arm_m), half.z),
    );
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        chassis.angular_velocity = axis;
        whole.angular_velocity = axis;
        let curb = Vec3::new(0.08, 0.87, -0.25);
        let cg = (curb * tune.mass_kg + cargo.center * cargo.mass_kg) / t.mass_kg;
        let translation = |mass, arm| 0.5 * mass * axis.cross(arm).length_squared();
        let expected = whole.rotational_energy()
            + translation(tune.mass_kg, curb - cg)
            + translation(cargo.mass_kg, cargo.center - cg);
        let sprung = t.mass_kg - 4. * wheel.unsprung_kg;
        let vertical = axis.cross(cg).y * (t.mass_kg / sprung - 1.);
        let wheel_energy = car
            .axles
            .offsets()
            .into_iter()
            .map(|arm| 0.5 * wheel.unsprung_kg * axis.cross(arm - cg).y.powi(2))
            .sum::<f32>();
        let actual = chassis.rotational_energy() + wheel_energy + 0.5 * sprung * vertical.powi(2);
        assert!((actual - expected).abs() < 0.01, "{axis:?}: {actual} vs {expected}");
    }
    Ok(())
}

#[test]
fn a_higher_roll_centre_reduces_lean_without_removing_load_transfer() -> Result<(), &'static str> {
    let turn = |height| -> Result<_, &'static str> {
        let mut car = compliant_truck()?;
        let mut tune = car.suspension().ok_or("missing suspension")?.tune;
        tune.wheel.as_mut().ok_or("missing wheel")?.roll_centers_m = [height; 2];
        car.suspend(tune);
        car.speed = 5.;
        for _ in 0..480 {
            let throttle = (0.02 + (5. - car.speed) * 4.).clamp(0.001, 1.);
            car.step(1. / 120., throttle, 0.7, false, &FLAT);
        }
        let r = car.suspension().ok_or("missing suspension")?;
        let [fl, fr, rl, rr] = r.loads;
        let transfer = (fl + rl - fr - rr) * car.axles.track * 0.5;
        let moment = tune.mass_kg * r.lateral * tune.cg_height_m;
        assert!(
            r.lateral > 2. && (transfer / moment - 1.).abs() < 0.2,
            "{transfer} {moment}"
        );
        Ok(r.offset.z)
    };
    let ground = turn(0.)?;
    let raised = turn(0.4)?;
    assert!(raised > 0. && raised < ground * 0.85, "{raised} {ground}");
    Ok(())
}

#[test]
fn wheel_motion_cancels_contact_scrub_at_the_roll_centre() -> Result<(), &'static str> {
    use genos_physics::Body;
    let mut car = compliant_truck()?;
    let mut tune = car.suspension().ok_or("missing suspension")?.tune;
    tune.wheel.as_mut().ok_or("missing wheel")?.roll_centers_m = [0.3, 0.4];
    car.suspend(tune);
    car.step(1. / 120., 0., 0., false, &FLAT);
    let ride = car.suspension().ok_or("missing suspension")?;
    let mut body = Body::cuboid(Vec3::Y * tune.cg_height_m, tune.mass_kg, Vec3::Y);
    body.angular_velocity = Vec3::Z;
    for (patch, height) in ride.patches.iter().zip([0.3, 0.3, 0.4, 0.4]) {
        body.velocity = Vec3::X * (height - tune.cg_height_m);
        assert!(patch.contact_velocity(&body, 0.).length() < 0.001);
    }
    Ok(())
}

#[test]
fn partial_pedals_produce_intermediate_acceleration_and_braking() -> Result<(), &'static str> {
    let speed = |start, throttle, brake, seconds| -> Result<f32, &'static str> {
        let mut car = compliant_truck()?;
        car.speed = start;
        car.step_with_trees(seconds, throttle, 0., brake, &FLAT, &mut []);
        Ok(car.speed())
    };
    let half = speed(0., 0.5, 0., 0.5)?;
    assert!(half > 0. && half < speed(0., 1., 0., 0.5)?);
    let coast = speed(12., 0., 0., 0.5)?;
    let light = speed(12., 0., 0.25, 0.5)?;
    let firm = speed(12., 0., 0.75, 0.5)?;
    let full = speed(12., 0., 1., 0.5)?;
    assert!(coast > light && light > firm && firm > full);
    let mut car = compliant_truck()?;
    car.speed = 1.;
    for _ in 0..3 {
        car.step_with_trees(1., 0., 0., 1., &FLAT, &mut []);
    }
    assert!(car.speed().abs() < 0.001);
    Ok(())
}

#[test]
fn rigid_tyre_reaches_the_road_as_the_inside_wheel_unloads() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    car.speed = 6.;
    let mut checked = false;
    for _ in 0..360 {
        let throttle = (0.02 + (6. - car.speed) * 4.).clamp(0.001, 1.);
        car.step(1. / 120., throttle, 0.8, false, &FLAT);
        let ride = car.suspension().ok_or("missing suspension")?;
        if (1500.0..5500.).contains(&ride.loads[3]) && ride.travel[3] > -0.06 {
            checked = true;
            let gap = car.wheels()[3][13] - car.pose.hubs[3].y;
            assert!(gap.abs() < 0.004, "rigid tyre gap {gap} at {} N", ride.loads[3]);
        }
    }
    assert!(checked);
    let mut airborne = car.clone();
    airborne.pose.body.cols[13] += 1.;
    airborne.step(1. / 120., 0., 0., false, &FLAT);
    assert!(airborne.wheels()[3][13] > airborne.pose.hubs[3].y + 0.8);
    Ok(())
}

#[test]
fn parked_load_compresses_the_near_corner_and_releases() -> Result<(), &'static str> {
    for mut car in [truck()?, compliant_truck()?] {
        let start = Mat4::from_cols(car.body()).transform_point(Vec3::ZERO);
        let point = Vec3::new(0.95, 0.5, 1.5);
        for _ in 0..2 {
            car.settle(1., 100., point, &FLAT, &mut [])?;
        }
        let [fl, fr, rl, rr] = car.suspension().ok_or("missing suspension")?.loads;
        assert!(
            (fl + fr + rl + rr - 30_411.).abs() < 10.,
            "{:?}",
            [fl, fr, rl, rr]
        );
        assert!(rr > rl + 300. && rr > fr + 300.);
        let pose = Mat4::from_cols(car.body());
        let parked = pose.transform_point(Vec3::ZERO);
        assert_eq!((start.x, start.z), (parked.x, parked.z));
        assert!(pose.transform_point(point).y < point.y - 0.01);
        assert!(pose.transform_vector(Vec3::X).y < 0.);
        assert!(pose.transform_vector(Vec3::Z).y < 0.);
        for _ in 0..2 {
            car.settle(1., 0., point, &FLAT, &mut [])?;
        }
        let height = Mat4::from_cols(car.body()).transform_point(point).y;
        assert!((height - point.y).abs() < 0.001);
    }
    Ok(())
}

#[test]
fn a_truck_aligned_with_the_bank_reports_no_body_lean() -> Result<(), &'static str> {
    let bank = |p: Vec3| Some(0.08 * p.x);
    let mut car = RoadCar::new(Vec3::ZERO, 0., 3.3, 1.82, 0.47, &bank).ok_or("bank")?;
    car.suspend(compliant_truck()?.suspension().ok_or("ride")?.tune);
    car.step(1. / 120., 0., 0., false, &bank);
    let roll = car.suspension().ok_or("ride")?.offset.z;
    assert!(roll.abs() < 0.001, "relative roll {roll}");
    Ok(())
}

#[test]
fn curb_loads_balance_the_declared_mass_centre_after_unloading() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    let mut tune = car.suspension().ok_or("ride")?.tune;
    tune.cg_forward_m = 0.33;
    tune.cg_right_m = 0.091;
    car.suspend(tune);
    for kg in [0., 180., 0.] {
        let load = super::VehicleLoadPoint {
            mass_kg: kg,
            support: Vec3::Y,
            center: Vec3::Y,
            force_n: Vec3::ZERO,
        };
        car.set_loads(0., if kg > 0. { std::slice::from_ref(&load) } else { &[] })?;
        for _ in 0..240 {
            car.settle(1. / 120., 0., Vec3::ZERO, &FLAT, &mut [])?;
        }
        let ride = car.suspension().ok_or("ride")?;
        let [fl, fr, _, rr] = ride.loads;
        assert!((fl + fr - (1800. + kg / 2.) * 9.81).abs() < 15., "{:?}", ride.loads);
        assert!((fr + rr - (1650. + kg / 2.) * 9.81).abs() < 15., "{:?}", ride.loads);
        if kg == 0. {
            assert!(ride.travel.iter().all(|x| x.abs() < 0.0001), "{:?}", ride.travel);
        }
    }
    Ok(())
}

#[test]
fn a_single_anti_roll_bar_transfers_load_on_its_own_axle() -> Result<(), &'static str> {
    for axle in [0, 1] {
        let mut car = compliant_truck()?;
        let mut tune = car.suspension().ok_or("ride")?.tune;
        tune.anti_roll_nm_rad = [0.; 2];
        tune.anti_roll_nm_rad[axle] = 30_000.;
        car.suspend(tune);
        let load = super::VehicleLoadPoint {
            mass_kg: 0.,
            support: Vec3::X * 0.8,
            center: Vec3::ZERO,
            force_n: -Vec3::Y * 2000.,
        };
        car.set_loads(0., &[load])?;
        for _ in 0..360 {
            car.settle(1. / 120., 0., Vec3::ZERO, &FLAT, &mut [])?;
        }
        let [fl, fr, rl, rr] = car.suspension().ok_or("ride")?.loads;
        let transfer = [fr - fl, rr - rl];
        assert!(transfer[axle] > transfer[1 - axle] * 1.1, "{transfer:?}");
    }
    Ok(())
}

#[test]
fn measured_ride_height_includes_spring_and_tyre_compliance_in_series() -> Result<(), &'static str>
{
    let mut car = compliant_truck()?;
    let mut tune = car.suspension().ok_or("ride")?.tune;
    tune.spring_n_m = [63_528.; 2];
    tune.wheel.as_mut().ok_or("wheel")?.tyre = super::TyreSpring::linear(204_394.);
    car.suspend(tune);
    // 1,270.56 N per wheel gives 20 mm of spring travel and 6.216 mm of tyre flex.
    let load = super::VehicleLoadPoint {
        mass_kg: 0.,
        support: Vec3::ZERO,
        center: Vec3::ZERO,
        force_n: -Vec3::Y * 5082.24,
    };
    car.set_loads(0., &[load])?;
    for _ in 0..3 {
        car.settle(1., 0., Vec3::ZERO, &FLAT, &mut [])?;
    }
    let ride = car.suspension().ok_or("ride")?;
    for travel in ride.travel {
        assert!((travel - 0.020).abs() < 0.0001, "spring travel {travel}");
    }
    let drop = -car.body()[13];
    assert!((drop - 0.026_216).abs() < 0.0001, "chassis drop {drop}");
    Ok(())
}

#[test]
fn linkage_friction_holds_small_loads_and_yields_above_breakaway() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    let mut tune = car.suspension().ok_or("ride")?.tune;
    tune.wheel.as_mut().ok_or("wheel")?.friction_n = [500.; 2];
    tune.wheel.as_mut().ok_or("wheel")?.tyre_damping_ns_m = 7500.;
    tune.spring_n_m = [40_000., 60_000.];
    car.suspend(tune);
    for (mass, sticks) in [(100., true), (400., false)] {
        for _ in 0..3 {
            car.settle(1., mass, Vec3::ZERO, &FLAT, &mut [])?;
        }
        let ride = car.suspension().ok_or("ride")?;
        let [fl, _, rl, _] = ride.travel;
        if sticks {
            assert!(
                ride.travel.iter().all(|x| x.abs() < 0.0001),
                "{:?}",
                ride.travel
            );
            let expected = -mass * 9.81 / (4. * 200_000.);
            assert!(
                (car.body()[13] - expected).abs() < 0.00005,
                "{}",
                car.body()[13]
            );
        } else {
            assert!(fl > rl && rl > 0.007, "{:?}", ride.travel);
            assert!(ride.friction.iter().all(|f| f.abs() <= 500.));
        }
    }
    Ok(())
}

#[test]
fn matched_steering_retraces_the_tap_at_each_speed() -> Result<(), &'static str> {
    for speed in [0., 8.333, 27.778] {
        let mut car = truck()?;
        car.speed = speed;
        car.rack.return_seconds = None;
        let mut angles = Vec::new();
        for _ in 0..60 {
            angles.push(car.inner_degrees());
            car.steer(1., 1. / 120.);
        }
        assert!(car.inner_degrees() > 8.);
        for angle in angles.into_iter().rev() {
            car.steer(0., 1. / 120.);
            assert!((car.inner_degrees() - angle).abs() < 0.001);
        }
    }
    Ok(())
}

#[test]
fn tyre_flex_does_not_move_the_rim_or_linkage() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    let mut tune = car.suspension().ok_or("ride")?.tune;
    tune.wheel.as_mut().ok_or("wheel")?.rim_radius_m = Some(0.23);
    car.suspend(tune);
    for _ in 0..3 {
        car.settle(1., 400., Vec3::ZERO, &FLAT, &mut [])?;
    }
    let ride = car.suspension().ok_or("ride")?;
    let wheel = Mat4::from_cols(car.wheels()[0]);
    let rim = car.wheel_part(0, wheel, 0.23);
    let tyre = car.wheel_part(0, wheel, 0.47);
    let hub = rim.transform_point(Vec3::ZERO);
    let local = Mat4::from_cols(car.body()).inverse().transform_point(hub);
    assert!((local.y - 0.47 - ride.travel[0]).abs() < 0.0001);
    assert!((car.drawn_travel(0) - ride.travel[0]).abs() < 0.0001);
    assert!((rim.transform_vector(Vec3::Y).length() - 1.).abs() < 0.0001);
    let height = tyre.transform_vector(Vec3::Y).length() * 0.47;
    assert!((height - hub.y).abs() < 0.0001);
    let report = car.readout("wheels");
    let gap = report.as_array().ok_or("wheels")?[0]
        .get("gap_m")
        .and_then(genos_json::Value::as_f64)
        .ok_or("gap")?;
    assert!(gap.abs() < 0.0001, "tyre gap {gap}");
    assert!((0.47 - height - 400. * 9.81 / 800_000.).abs() < 0.0001);
    Ok(())
}

#[test]
fn suspension_travel_moves_the_force_arm_along_the_contact_tangent() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    let mut ride = *car.suspension().ok_or("ride")?;
    ride.tune.wheel.as_mut().ok_or("wheel")?.roll_centers_m = [0.352, 0.415];
    let mut body = car.chassis(&ride, Mat4::from_cols(car.body()));
    let mut sample = |travel| {
        ride.travel.fill(travel);
        ride.support(&car.axles, &mut car.pose, &mut body, &FLAT, 1. / 120.)?;
        Some(ride.patches)
    };
    let rest = sample(0.).ok_or("level")?;
    for travel in [-0.04, 0.05] {
        let moved = sample(travel).ok_or("travel")?;
        for (i, (a, b)) in rest.iter().zip(moved).enumerate() {
            let expected = travel * a.travel_axis.x;
            assert!((b.arm.x - a.arm.x - expected).abs() < 1e-5, "corner {i}: expected {expected}");
            assert!((b.point.x - a.point.x - expected).abs() < 1e-5);
        }
    }
    Ok(())
}

#[test]
fn nonlinear_tyre_uses_the_loaded_radius_at_rest_and_under_payload() -> Result<(), String> {
    let mut car = compliant_truck()?;
    let mut tune = car.suspension().ok_or("ride")?.tune;
    let wheel = tune.wheel.as_mut().ok_or("wheel")?;
    wheel.tyre = super::TyreSpring::sampled(0.02, &[0., 3000., 9000., 16_000.], 400_000.)?;
    wheel.tyre_damping_ns_m = 3500.;
    wheel.rim_radius_m = Some(0.23);
    car.suspend(tune);
    for mass in [0., 720., 0.] {
        for _ in 0..4 {
            car.settle(1., mass, Vec3::ZERO, &FLAT, &mut [])?;
        }
        let ride = car.suspension().ok_or("ride")?;
        let load = (3000. + mass) * 9.81 / 4.;
        let depth = if load > 9000. {
            0.04 + (load - 9000.) / 350_000.
        } else {
            0.02 + (load - 3000.) / 300_000.
        };
        let spring = mass * 9.81 / (4. * 49_000.);
        let drop = spring + depth - 0.034_525;
        assert!((ride.deflection[0] - depth).abs() < 0.0001, "{:?}", ride.deflection);
        assert!((ride.loads[0] - load).abs() < 2., "{:?}", ride.loads);
        assert!((car.body()[13] + drop).abs() < 0.0001, "drop {drop}");
    }
    Ok(())
}

#[test]
fn wheel_droop_bridges_a_shallow_descent_but_a_step_launches_the_truck() -> Result<(), &'static str> {
    let dt = 1. / 120.;
    for sharp in [false, true] {
        let mut car = compliant_truck()?;
        car.speed = 100. / 3.6;
        let ground = |p: Vec3| {
            let past = -p.z - 6.;
            Some(if sharp && past > 0. { -1. } else { -(past / 40.).clamp(0., 1.) })
        };
        let mut longest = 0_f32;
        let mut front_first = false;
        for _ in 0..180 {
            car.step(dt, 0., 0., false, &ground);
            let [fl, fr, rl, rr] = car.suspension().ok_or("ride")?.loads;
            if fl + fr == 0. && rl + rr > 0. {
                front_first = true;
                assert!(car.handling.airtime.abs() < 1e-6);
            }
            longest = longest.max(car.handling.airtime);
        }
        if sharp {
            assert!(front_first && (0.18..0.4).contains(&longest), "{longest}");
            assert!(car.handling.last_flight > 0.);
        } else {
            assert!(longest.abs() < 1e-6, "{longest}");
        }
    }
    Ok(())
}

#[test]
fn compliant_wheels_and_chassis_share_gravity_in_free_fall() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    let dt = 1. / 120.;
    let mut previous = 0.;
    for _ in 0..60 {
        car.step(dt, 0., 0., false, &|_| Some(-10.));
        let ride = car.suspension().ok_or("ride")?;
        let wheel = ride.tune.wheel.ok_or("wheel")?.unsprung_kg;
        let sprung = ride.tune.mass_kg - 4. * wheel;
        let total = car.velocity().y * sprung + wheel * ride.wheel_speed.iter().sum::<f32>();
        let acceleration = (total - previous) / (dt * ride.tune.mass_kg);
        assert!((acceleration + 9.81).abs() < 0.01, "{acceleration}");
        previous = total;
    }
    assert!((car.handling.airtime - 0.5).abs() < 1e-5);
    Ok(())
}
