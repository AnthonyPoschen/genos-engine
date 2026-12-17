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
        "pavement":1.3,"dirt":0.8,"grass":0.73,"peak_slip_rad":0.115,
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
