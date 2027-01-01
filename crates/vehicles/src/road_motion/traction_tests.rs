use super::{ride_tests::truck_at, RoadCar, Vec3};
use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
use genos_scene::Mat4;
use genos_terrain::collision::{Obstacles, Surface};
use std::sync::Arc;

const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);
const DT: f32 = 1. / 120.;

fn runway(left: &str, right: &str) -> Result<RoadCar, String> {
    let mut mesh = GltfScene::default();
    for (name, edge) in [(left, -500.), (right, 500.)] {
        mesh.instances.push(MeshInstance {
            node_name: Some(format!("pad.{name}")),
            mesh: mesh.meshes.len(),
            skin: None,
            transform: Mat4::IDENTITY.cols,
        });
        mesh.meshes.push(GltfMesh {
            primitives: vec![Primitive {
                positions: vec![
                    [0., 0., -500.],
                    [edge, 0., -500.],
                    [0., 0., 500.],
                    [edge, 0., 500.],
                ],
                indices: vec![0, 1, 2, 2, 1, 3],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        });
    }
    let mut index = Obstacles::default();
    index.add_model(&mesh)?;
    index.build();
    let mut car = truck_at(Vec3::ZERO)?;
    car.set_body(
        Vec3::Y * 1.1,
        Vec3::new(1.114, 0.782, 2.55),
        Some(Arc::new(index)),
    );
    car.set_tyres(&genos_json::parse(
        r#"{
        "reference_n":7357.5,"saturation_n":16500,"sensitivity":0.13,
        "pavement":1.3,"dirt":0.86,"grass":0.73,"peak_slip_rad":0.115,
        "sliding_ratio":0.83,"drainage_mm":5,"pressure_kpa":240,
        "wet_ratio":0.83,"water_mm":0
    }"#,
    )?)?;
    car.drive.rear = 0.65;
    Ok(car)
}

#[test]
fn every_corner_spends_its_own_load_and_surface_budget() -> Result<(), String> {
    let mut car = runway("pavement", "grass")?;
    car.speed = 15.;
    car.step(DT, 1., 0., false, &FLAT);
    let [left, right, ..] = car.ride.ok_or("springs")?.patches;
    assert_eq!(left.surface, Surface::Pavement);
    assert_eq!(right.surface, Surface::Grass);
    assert!(left.limit > 1.6 * right.limit);
    let mut car = runway("pavement", "pavement")?;
    car.speed = 18.;
    let mut transfer = false;
    for _ in 0..90 {
        car.step(DT, 1., 1., false, &FLAT);
        let ride = car.ride.ok_or("springs")?;
        for p in ride.patches {
            assert!(p.side.hypot(p.drive) <= p.limit + 0.01);
        }
        let [outside, inside, ..] = ride.loads;
        if outside > 1.5 * inside && inside > 1000. {
            let [a, b, ..] = ride.patches;
            assert!(a.limit > b.limit && a.limit / outside < b.limit / inside);
            transfer = true;
        }
    }
    assert!(transfer);
    Ok(())
}

#[test]
fn identical_steering_pulse_breaks_rear_grip_earlier_on_dirt() -> Result<(), String> {
    let peak = |surface| -> Result<f32, String> {
        let mut car = runway(surface, surface)?;
        car.speed = 22.;
        let mut slip = 0_f32;
        for tick in 0..300 {
            car.step(DT, 1., if tick < 70 { 1. } else { 0. }, false, &FLAT);
            assert!(car.body()[5] > 0.96);
            let rear = car.ride.ok_or("springs")?.patches[2];
            slip = slip.max(rear.slip.abs());
        }
        Ok(slip)
    };
    let loose = peak("dirt")?;
    let dry = peak("pavement")?;
    assert!(
        loose > 0.3 && dry < 0.2,
        "slip on dirt {loose}, asphalt {dry}"
    );
    Ok(())
}

#[test]
fn slicks_trade_dry_pavement_grip_for_drainage_and_loose_ground() -> Result<(), String> {
    for surface in ["pavement", "dirt", "grass"] {
        let mut tread = runway(surface, surface)?;
        tread.speed = 30.;
        let mut slick = tread.clone();
        slick.tyres.pavement = 1.85;
        slick.tyres.dirt = 0.48;
        slick.tyres.grass = 0.34;
        slick.tyres.tyre.drainage_mm = 0.;
        for car in [&mut slick, &mut tread] {
            car.step(DT, 0., 0., false, &FLAT);
        }
        let grip = |car: &RoadCar| car.ride.map_or(0., |s| s.grip());
        assert_eq!(grip(&slick) > grip(&tread), surface == "pavement");
        for car in [&mut slick, &mut tread] {
            car.tyres.film = 2.;
            car.step(0.4, 0., 1., true, &FLAT);
        }
        assert!(grip(&slick) < 0.01 && grip(&tread) > 1.);
        assert!(slick.speed > tread.speed && slick.yaw.abs() < 0.001);
        slick.speed = 8.;
        slick.step(DT, 0., 0., true, &FLAT);
        assert!(grip(&slick) > 1.);
        slick.tyres.film = 0.;
        slick.step(DT, 0., 0., true, &FLAT);
        assert!(slick
            .ride
            .is_some_and(|r| r.patches.iter().all(|p| p.lift == 0.)));
    }
    Ok(())
}

#[test]
fn hard_corner_lifts_the_inside_pair_before_a_roll_and_low_grip_allows_sliding(
) -> Result<(), String> {
    for surface in ["pavement", "dirt"] {
        let mut car = runway(surface, surface)?;
        car.speed = 25.;
        let mut lifted = false;
        let mut tipped = false;
        for _ in 0..360 {
            car.step(DT, 1., 1., false, &FLAT);
            let [fl, fr, rl, rr] = car.ride.ok_or("springs")?.loads;
            lifted |= fl + rl > 12000. && fr + rr < 1.;
            if car.body()[5] < 0.25 {
                assert!(lifted);
                tipped = true;
                break;
            }
        }
        assert_eq!(tipped, surface == "pavement");
    }
    Ok(())
}

#[test]
fn airborne_drive_and_brakes_cannot_cancel_gravity_or_redirect_the_body() -> Result<(), String> {
    let mut car = runway("pavement", "pavement")?;
    car.pose.body.cols[13] += 3.;
    car.speed = 31.;
    car.step(0.5, 1., 1., true, &FLAT);
    assert!((car.handling.vertical + 4.905).abs() < 0.01);
    assert!((car.speed - 31.).abs() < 0.01 && car.yaw.abs() < 0.001);
    assert!(car
        .ride
        .is_some_and(|r| r.loads.iter().all(|n| *n == 0.) && r.grip() == 0.));
    car.step(1., 0., 0., false, &FLAT);
    assert!(car.body()[13] < 0.2 && car.handling.last_flight > 0.5);
    Ok(())
}

#[test]
fn a_dirt_bend_at_forty_kmh_keeps_the_rear_tyres_in_adhesion() -> Result<(), String> {
    for direction in [-1., 1.] {
        let mut car = runway("dirt", "dirt")?;
        let target = 40. / 3.6;
        car.speed = target;
        // Hold road speed on a roughly 20 m bend. Check actual turn rate
        // as well as slip so steering less cannot make this pass.
        for tick in 0..420 {
            let throttle = ((target - car.speed) * 0.9 + 0.1).clamp(0., 1.);
            car.step(DT, throttle, direction * 0.49, false, &FLAT);
            if tick > 120 {
                let radius = car.speed / car.handling.angular.y.abs();
                assert!((18. ..22.).contains(&radius), "radius {radius}");
                assert!((car.speed - target).abs() < 0.3);
                for patch in &car.ride.ok_or("springs")?.patches[2..] {
                    assert!(patch.slip.abs().to_degrees() < 5.5);
                }
            }
        }
        assert!(car.yaw() * direction > 1.6);
    }
    Ok(())
}

#[test]
fn a_powered_dirt_turn_at_forty_kmh_recovers_when_the_wheel_centres() -> Result<(), String> {
    let mut car = runway("dirt", "dirt")?;
    car.speed = 40. / 3.6;
    let mut peak = 0_f32;
    for tick in 0..300 {
        let steer = if tick < 78 { 1. } else { 0. };
        let throttle = if tick < 122 { 1. } else { 0. };
        car.step(DT, throttle, steer, false, &FLAT);
        peak = peak.max(car.slide.length());
        if tick >= 78 + 78 {
            assert!(
                car.slide.length() < 0.2,
                "residual drift {}",
                car.slide.length()
            );
        }
    }
    assert!(
        car.yaw() > 0.23 && peak < 0.8,
        "yaw {} peak {peak}",
        car.yaw()
    );
    Ok(())
}

#[test]
fn braking_after_a_reverse_flick_allows_rotation_then_recovers_grip() -> Result<(), String> {
    let recovery = |surface| -> Result<f32, String> {
        let mut car = runway(surface, surface)?;
        car.speed = -30. / 3.6;
        let mut peak = 0_f32;
        let mut last_slide = 0_f32;
        for tick in 0_i16..360 {
            let steer = if tick < 88 { 1. } else { 0. };
            let brake = tick >= 56;
            car.step(DT, if brake { 0. } else { -1. }, steer, brake, &FLAT);
            let side = car.slide.length();
            peak = peak.max(side);
            if tick >= 88 && side > 0.25 {
                last_slide = f32::from(tick - 88) * DT;
            }
        }
        assert!(
            peak > 1. && car.yaw() < -0.35,
            "swing {} peak {peak}",
            car.yaw()
        );
        assert!(car.velocity().length() < 0.02 && car.handling.angular.length() < 0.02);
        Ok(last_slide)
    };
    let dirt = recovery("dirt")?;
    let pavement = recovery("pavement")?;
    assert!(
        pavement + 0.15 < dirt && dirt < 0.9,
        "dirt {dirt} pavement {pavement}"
    );
    Ok(())
}

#[test]
fn a_small_sideways_drift_cannot_oscillate_under_braking_at_walking_speed() -> Result<(), String> {
    for surface in ["dirt", "pavement"] {
        for side in [-0.15, 0.15] {
            let mut car = runway(surface, surface)?;
            car.speed = 1.;
            car.slide = Vec3::X * side;
            for tick in 0..240 {
                car.step(DT, 0., 0., true, &FLAT);
                if tick > 60 {
                    assert!(
                        car.slide.length() < 0.04,
                        "{surface} {tick} {:?}",
                        car.slide
                    );
                }
            }
        }
    }
    Ok(())
}

#[test]
fn reversing_a_drift_cannot_turn_stored_shear_into_thrust() -> Result<(), String> {
    let mut car = runway("pavement", "pavement")?;
    car.speed = 20.;
    car.slide = Vec3::X * 2.;
    for _ in 0..6 {
        car.step(DT, 0., 0., false, &FLAT);
    }
    car.slide = -Vec3::X;
    car.step(DT, 0., 0., false, &FLAT);
    for p in car.ride.ok_or("springs")?.patches {
        assert!(p.slip < 0. && p.side * p.slip <= 0.);
    }
    Ok(())
}

fn loose_car() -> Result<RoadCar, String> {
    let mut car = runway("loose_gravel", "loose_gravel")?;
    let tyre = genos_json::parse(
        r#"{
        "reference_n":7500,"saturation_n":17000,"sensitivity":0.11,
        "compound":1,"tread":1,"inertia_kg_m2":7.3,"relaxation_m":0.35,
        "longitudinal_stiffness_per_n":[18,15],"cornering_stiffness_per_n":[10,8],
        "peak_ratio":[0.11,0.12],"peak_angle_rad":[0.15,0.18],"sliding_ratio":0.94,
        "drainage_mm":5,"pressure_kpa":103,"rear_pressure_kpa":124,"wet_ratio":0.83,"water_mm":0
    }"#,
    )?;
    let road = genos_json::parse(
        r#"{"adhesion":0.5,"engagement":0.8,"firmness":0.25,
        "rolling":0.045,"sliding":0.98,"moisture":0}"#,
    )?;
    let roads = genos_json::object(
        ["pavement", "dirt", "gravel", "loose_gravel", "grass", "mud"]
            .map(|name| (name, road.clone())),
    );
    car.set_rolling(&tyre, &roads)?;
    Ok(car)
}

#[test]
fn rear_bias_redirects_drive_when_one_wheel_spins() -> Result<(), String> {
    let mut car = loose_car()?;
    car.set_drive(&genos_json::parse(r#"{"low_torque_nm":8000,"cruise_torque_nm":8000,"shift_mps":6,"forward_mps":34,"reverse_mps":9,"rear_share":0.6,"front_bias":1,"rear_bias":3}"#)?)?;
    let ride = car.ride.as_mut().ok_or("missing suspension")?;
    for i in [0, 2] {
        ride.patches[i].spin.omega = 30.;
    }
    car.step(DT, 1., 0., false, &FLAT);
    let wheels = car.ride.ok_or("missing suspension")?.patches;
    let actual = wheels.map(|p| p.torque_nm);
    for (got, want) in actual.into_iter().zip([1600., 1600., 1200., 3600.]) {
        assert!((got - want).abs() < 0.1, "{actual:?}");
    }
    assert!(wheels[2].spin.omega > wheels[3].spin.omega);
    car.step(DT, 0., 0., true, &FLAT);
    assert!(car
        .ride
        .ok_or("missing suspension")?
        .patches
        .iter()
        .all(|p| p.torque_nm == 0.));
    Ok(())
}

#[test]
fn loose_gravel_allows_spin_then_recovers_and_brakes_without_reversing() -> Result<(), String> {
    let mut car = loose_car()?;
    // Apply enough torque to pass peak slip even as the rear axle loads up.
    car.set_drive(&genos_json::parse(r#"{"low_torque_nm":16000,"cruise_torque_nm":11000,"shift_mps":6,"forward_mps":34,"reverse_mps":9,"rear_share":0.65}"#)?)?;
    let mut peak = 0_f32;
    for _ in 0..240 {
        car.step(DT, 1., 0., false, &FLAT);
        for patch in car.ride.ok_or("missing suspension")?.patches {
            peak = peak.max(patch.spin.slip_ratio);
        }
    }
    assert!(
        peak > 0.12 && car.speed > 5.,
        "peak {peak}, speed {}",
        car.speed
    );
    for _ in 0..120 {
        car.step(DT, 0., 0., false, &FLAT);
    }
    for patch in car.ride.ok_or("missing suspension")?.patches {
        assert_eq!(patch.surface, Surface::LooseGravel);
        assert!(
            patch.spin.slip_ratio.abs() < 0.03,
            "slip {}",
            patch.spin.slip_ratio
        );
    }
    for _ in 0..480 {
        car.step(DT, 0., 0., true, &FLAT);
        // The chassis can rock around the stationary contact during rebound.
        for patch in car.ride.ok_or("missing suspension")?.patches {
            assert!(patch.spin.omega >= -0.001, "spin {}", patch.spin.omega);
        }
    }
    assert!(car.speed.abs() < 0.001);
    car.park();
    for _ in 0..120 {
        car.step(DT, -0.5, 0., false, &FLAT);
    }
    assert!(car.speed < -1.);
    Ok(())
}

#[test]
fn power_limits_running_speed_and_body_drag_slows_coasting() -> Result<(), String> {
    let run = |watts, area| -> Result<(f32, f32, f32), String> {
        let mut car = loose_car()?;
        car.set_drive(&genos_json::parse(&format!(
            r#"{{"low_torque_nm":5000,"cruise_torque_nm":5000,"shift_mps":6,
            "forward_mps":40,"reverse_mps":9,"rear_share":0.5,"front_bias":2,"rear_bias":2,
            "wheel_power_w":{watts},"drag_area_m2":{area}}}"#
        ))?)?;
        for _ in 0..60 {
            car.step(DT, 1., 0., false, &FLAT);
        }
        let launch = car.speed;
        for _ in 0..1140 {
            car.step(DT, 1., 0., false, &FLAT);
        }
        let cruise = car.speed;
        for _ in 0..120 {
            car.step(DT, 0., 0., false, &FLAT);
        }
        Ok((launch, cruise, cruise - car.speed))
    };
    let standard = run(90000, 0)?;
    let limited = run(45000, 0)?;
    let high_drag = run(90000, 6)?;
    assert!((standard.0 - limited.0).abs() < 0.01);
    assert!(standard.1 > limited.1 + 2.);
    assert!(standard.1 > high_drag.1);
    assert!(high_drag.2 > standard.2 + 0.1);
    Ok(())
}

#[test]
fn keyboard_strokes_reach_the_axles_over_twenty_four_ticks() -> Result<(), String> {
    use crate::DriveInput;
    let mut car = loose_car()?;
    car.set_drive(&genos_json::parse(r#"{"low_torque_nm":1000,"cruise_torque_nm":1000,"shift_mps":6,"forward_mps":34,"reverse_mps":9,"rear_share":0.5,"front_bias":1,"rear_bias":1}"#)?)?;
    for (gas, held, expected) in [
        (true, 1., [0.5, 1.]),
        (true, 0., [0.5, 0.]),
        (false, 1., [0.5, 1.]),
        (false, 0., [0.5, 0.]),
    ] {
        let command = DriveInput {
            enabled: true,
            keyboard: if gas { [held, 0.] } else { [0., held] },
            ..DriveInput::default()
        };
        for pressure in expected {
            car.step_driver(0.1, Some(command), &FLAT, &mut []);
            let torque: f32 = car
                .ride
                .ok_or("ride")?
                .patches
                .iter()
                .map(|p| p.torque_nm)
                .sum();
            let expected_nm = if gas {
                pressure * 1000.
            } else {
                0.
            };
            assert!(
                (torque - expected_nm).abs() < 0.1,
                "{torque} vs {expected_nm}"
            );
            if !gas {
                assert!((car.pedal_pressure().1 - pressure).abs() < 0.0001);
            }
        }
    }
    let command = DriveInput {
        enabled: true,
        triggers: [0.75, 0.],
        ..DriveInput::default()
    };
    car.step_driver(DT, Some(command), &FLAT, &mut []);
    assert_eq!(car.pedal_pressure(), (0.75, 0.));
    Ok(())
}

#[test]
fn reverse_ratio_scales_torque_before_distribution() -> Result<(), String> {
    let mut car = loose_car()?;
    car.set_drive(&genos_json::parse(r#"{
        "low_torque_nm":1000, "cruise_torque_nm":1000, "reverse_torque_ratio":0.8,
        "shift_mps":6, "forward_mps":34, "reverse_mps":9,
        "rear_share":0.5, "front_bias":1, "rear_bias":1
    }"#)?)?;
    car.step(DT, -1., 0., false, &FLAT);
    let ride = car.ride.ok_or("ride")?;
    let torque: f32 = ride.patches.iter().map(|p| p.torque_nm).sum();
    assert!((torque + 800.).abs() < 0.1, "{torque}");
    Ok(())
}

#[test]
fn airborne_road_speed_reduces_drop_relative_to_the_map() -> Result<(), String> {
    let mut moving = runway("pavement", "pavement")?;
    let mut still = runway("pavement", "pavement")?;
    moving.speed = 31.;
    for car in [&mut moving, &mut still] {
        car.pose.body.cols[13] += 3.;
        car.step(0.5, 0., 0., false, &FLAT);
    }
    // Over half a second the local radius recedes at v²/R.
    let gain = moving.handling.vertical - still.handling.vertical;
    assert!((0.00006..0.00009).contains(&gain), "{gain}");
    Ok(())
}

#[test]
fn rear_steering_keeps_front_wheels_straight_and_front_drive_leaves_rear_unpowered() -> Result<(), String> {
    let mut car = runway("pavement", "pavement")?;
    car.set_rear_steering(true);
    car.drive.rear = 0.;
    car.step(DT, 1., 0., false, &FLAT);
    let [fl, fr, rl, rr] = car.suspension().ok_or("missing suspension")?.patches;
    assert!(fl.drive > 0. && fr.drive > 0.);
    assert_eq!((rl.drive, rr.drive), (0., 0.));
    for _ in 0..120 {
        car.step(DT, 0., 1., true, &FLAT);
    }
    let local = Mat4::from_cols(car.body()).inverse();
    let [fl, fr, rl, rr] = car.wheels().map(|m| {
        local.transform_vector(Mat4::from_cols(m).transform_vector(Vec3::X)).z.abs()
    });
    assert!(fl < 0.001 && fr < 0.001);
    assert!(rr > rl && rl > 0.2);
    Ok(())
}

#[test]
fn recurring_rain_restores_authored_grip_and_film_after_drying() -> Result<(), String> {
    let mut car = runway("pavement", "pavement")?;
    car.tyres.film = 0.5;
    let grip = car.ride.ok_or("springs")?.tune.grip;
    for _ in 0..120 {
        car.set_contact_conditions(0.75, 2.);
        assert_eq!(car.ride.ok_or("springs")?.tune.grip, grip * 0.75);
        assert_eq!(car.tyres.film, 2.5);
    }
    car.set_contact_conditions(1., 0.);
    assert_eq!(car.ride.ok_or("springs")?.tune.grip, grip);
    assert_eq!(car.tyres.film, 0.5);
    Ok(())
}
