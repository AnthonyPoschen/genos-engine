use crate::road_motion::{ride_tests::compliant_truck, Obstacles, RoadCar, Vec3};
use genos_scene::Mat4;

const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);
const DT: f32 = 1. / 120.;

fn ledge(height: f32) -> Result<RoadCar, String> {
    angled(height, 0.)
}

fn angled(height: f32, angle: f32) -> Result<RoadCar, String> {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, Primitive};
    let mut index = Obstacles::default();
    index.add_model(&GltfScene {
        meshes: vec![GltfMesh {
            primitives: vec![Primitive {
                positions: vec![
                    [-5., -1., -2.35],
                    [5., -1., -2.35],
                    [-5., height, -2.35],
                    [5., height, -2.35],
                    [-5., height, -15.],
                    [5., height, -15.],
                ],
                indices: vec![0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5],
                ..Primitive::default()
            }],
            ..GltfMesh::default()
        }],
        instances: vec![MeshInstance {
            node_name: Some("ledge.solid".to_owned()),
            transform: Mat4::from_axis_angle(Vec3::Y, angle).cols,
            mesh: 0,
            skin: None,
        }],
        ..GltfScene::default()
    })?;
    index.build();
    let mut car = compliant_truck()?;
    car.axles.wheelbase = 3.66;
    let mut tune = car.suspension().ok_or("missing suspension")?.tune;
    tune.grip = 0.68;
    tune.mass_kg = 3075.;
    tune.cg_height_m = 0.81;
    tune.spring_n_m = [63528.; 2];
    tune.anti_roll_nm_rad = [21000.; 2];
    tune.wheel.as_mut().ok_or("missing wheel")?.roll_centers_m = [0.352, 0.415];
    car.suspend(tune);
    car.tyres.tyre.reference_n = 8563.;
    car.tyres.tyre.sensitivity = 0.11;
    car.set_body(
        Vec3::new(0., 1.255, 0.341),
        Vec3::new(1.114, 0.785, 2.601),
        Some(std::sync::Arc::new(index)),
    );
    car.drive.crawl = Some((18000., 1.35));
    Ok(car)
}

#[test]
fn climb_a_tall_face_and_reverse_to_level_ground() -> Result<(), String> {
    let mut car = ledge(3.)?;
    for _ in 0..160 {
        car.step(DT, 1., 0., false, &FLAT);
    }
    for i in 0..2 {
        assert!(car.hub(i).y > 1.8 && car.hub(i).z > -2.05);
        assert!((car.hub(i + 2).y - 0.47).abs() < 0.05);
    }
    for _ in 0..600 {
        car.step(DT, -0.45, 0., false, &FLAT);
        assert!(car.hub(0).y > 0.38, "front axle bottomed out");
    }
    assert!(car.body()[14] > 0.5 && car.body()[9].abs() < 0.03);
    Ok(())
}

#[test]
fn front_axle_rolls_onto_a_step_then_backs_off_the_lip() -> Result<(), String> {
    let mut car = ledge(0.9144)?;
    for _ in 0..180 {
        car.step(DT, 1., 0., false, &FLAT);
    }
    assert!(car.hub(0).z < -2.6 && car.hub(0).y > 1.3);
    for _ in 0..60 {
        car.step(DT, 0., 0., true, &FLAT);
    }
    assert!(car.hub(0).y > 1.3 && car.speed.abs() < 0.1);
    for _ in 0..540 {
        car.step(DT, -0.45, 0., false, &FLAT);
    }
    assert!(car.body()[14] > 0.3 && (car.hub(0).y - 0.47).abs() < 0.05);
    Ok(())
}

#[test]
fn slip_or_insufficient_torque_keeps_the_axle_down() -> Result<(), String> {
    for settings in [(18000., 0.1), (2500., 1.35)] {
        let mut car = ledge(3.)?;
        car.drive.crawl = Some(settings);
        for _ in 0..300 {
            car.step(DT, 1., 0., false, &FLAT);
        }
        assert!(car.hub(0).y < 0.65 && car.hub(0).z > -2.05);
    }
    Ok(())
}

#[test]
fn projected_guard_stops_the_nose_before_the_tyres_can_climb() -> Result<(), String> {
    for guarded in [true, false] {
        let mut car = ledge(3.)?;
        car.translate_body(Vec3::Z * 0.20);
        if guarded {
            car.set_guard(Vec3::new(0., 0.875, -2.287), Vec3::new(0.85, 0.315, 0.027));
        }
        let protection = if guarded { 110 } else { 0 };
        car.enable_impacts(&genos_json::parse(&format!(
            r#"{{
            "guard_kj":{protection},"engine_kj":260,
            "restitution":0.2,"collapse_after":2,"pieces":{{"wall":90}}
        }}"#
        ))?)?;
        for _ in 0..200 {
            car.step(DT, 1., 0., false, &FLAT);
        }
        if guarded {
            let guard = Mat4::from_cols(car.body()).transform_point(Vec3::new(0., 0.56, -2.314));
            assert!(
                (guard.z + 2.35).abs() < 0.003 && car.hub(0).y < 0.6,
                "{guard:?}"
            );
        } else {
            assert_eq!(car.condition(), Some([0., 1.]));
            assert_eq!(car.rear_condition(), Some([0., 1.]));
            assert!(car.hub(0).y > 1.5, "{:?}", car.body());
        }
    }
    Ok(())
}

#[test]
fn guarded_truck_can_load_the_leading_tyre_at_a_shallow_angle() -> Result<(), String> {
    for sign in [-1_f32, 1.] {
        let mut car = angled(1.4, sign * 10_f32.to_radians())?;
        car.translate_body(Vec3::Z * 0.23);
        car.set_guard(Vec3::new(0., 0.875, -2.287), Vec3::new(0.85, 0.315, 0.027));
        let leading = usize::from(sign < 0.);
        for _ in 0..240 {
            car.step(DT, 1., 0., false, &FLAT);
        }
        assert!(car.hub(leading).y > 0.67, "{:?}", car.hub(leading));
        assert!(car.hub(1 - leading).y < 0.56);
        for _ in 0..240 {
            car.step(DT, -0.6, 0., false, &FLAT);
        }
        assert!((car.hub(leading).y - 0.47).abs() < 0.05);
        assert!(car.body()[14] > 0.5);
    }
    Ok(())
}

#[test]
fn a_loaded_vehicle_can_still_get_its_front_axle_onto_a_step() -> Result<(), String> {
    let mut car = ledge(0.9144)?;
    let passenger = crate::VehicleLoadPoint {
        mass_kg: 95.,
        support: Vec3::new(-0.65, 0.9, -0.35),
        center: Vec3::new(-0.65, 1.21, -0.35),
        force_n: Vec3::ZERO,
    };
    car.set_loads(DT, &[passenger])?;
    for _ in 0..210 {
        car.step(DT, 1., 0., false, &FLAT);
    }
    for i in 0..2 {
        assert!(car.hub(i).z < -2.6 && car.hub(i).y > 1.3, "{:?}", car.hub(i));
    }
    Ok(())
}

#[test]
fn tyres_resting_on_a_solid_platform_are_not_in_flight() -> Result<(), String> {
    let mut car = ledge(0.9)?;
    car.translate_body(Vec3::new(0., 0.9, -8.));
    for _ in 0..240 {
        car.step(DT, 0., 0., false, &FLAT);
    }
    let ride = car.suspension().ok_or("ride")?;
    assert!(ride.solid.iter().all(|p| p.2 > 1000.));
    assert!(ride.loads.iter().all(|n| n.abs() < 0.01));
    assert!(car.handling.airtime.abs() < 1e-6, "{}", car.handling.airtime);
    Ok(())
}
