use genos_scene::{Mat4, Vec3};
use genos_terrain::collision::{Hull, Obstacles};
use genos_vehicles::RoadVehicle;

const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);
const HALF: Vec3 = Vec3::new(1., 0.78, 2.5);

fn truck() -> Result<RoadVehicle, String> {
    let config = genos_json::parse(
        r#"{
        "track":1.82,"wheelbase":3.3,"radius":0.47,
        "suspension":{
            "mass_kg":3000,"spring_n_m":49000,"compression_ns_m":5300,
            "rebound_ns_m":7400,"bump_damping_ns_m":18000,"anti_roll_nm_rad":10500,
            "cg_height_m":0.87,"roll_arm_m":0.59,"bump_m":0.07,"droop_m":0.1,"grip":0.84
        }
    }"#,
    )?;
    RoadVehicle::new(&config, Vec3::ZERO, 0., Vec3::Y, HALF, &FLAT)
}

#[test]
fn correction_discards_old_motion_and_drives_from_the_supplied_pose() -> Result<(), String> {
    let mut truck = truck()?;
    truck.step_analog(0.7, 1., -1., 0., &FLAT);
    let center = Vec3::new(3., 0., 5.);
    truck.reset(center, std::f32::consts::FRAC_PI_2, 0., 10., 0., &FLAT)?;
    assert!((truck.velocity() - Vec3::X * 10.).length() < 0.001);
    truck.step_analog(0.1, 0., 0., 0., &FLAT);
    let moved = truck.body().transform_point(Vec3::ZERO) - center;
    assert!((moved - Vec3::X).length() < 0.05, "{moved:?}");
    Ok(())
}

#[test]
fn a_host_can_lend_its_parked_hulls_for_one_step_at_a_time() -> Result<(), String> {
    let mut truck = truck()?;
    let world = Obstacles::default();
    let parked = Hull::new(Mat4::from_translation(-Vec3::Z * 10.), Vec3::Y, HALF);
    for _ in 0..180 {
        truck.step_on(1. / 60., 1., 0., 0., &FLAT, &world, &[parked]);
    }
    let stopped = truck.body().transform_point(Vec3::ZERO).z;
    assert!((-5.1..-4.9).contains(&stopped), "{stopped}");
    for _ in 0..120 {
        truck.step_on(1. / 60., 1., 0., 0., &FLAT, &world, &[]);
    }
    assert!(truck.body().transform_point(Vec3::ZERO).z < -10.);
    Ok(())
}

#[test]
fn a_banked_airborne_snapshot_keeps_height_and_sideways_momentum() -> Result<(), String> {
    let mut truck = truck()?;
    let center = Vec3::Y * 15.;
    let velocity = Vec3::new(2., 4., -8.);
    truck.reset_rigid(center, [0., 0., 0.5], velocity, -0.4)?;
    assert_eq!(truck.body().transform_point(Vec3::ZERO), center);
    assert!((truck.body().transform_vector(Vec3::X).y - 0.5_f32.sin()).abs() < 0.001);
    assert!((truck.velocity() - velocity).length() < 0.001);
    truck.step_analog(0.1, 0., 0., 0., &FLAT);
    let moved = truck.body().transform_point(Vec3::ZERO) - center;
    assert!((moved - velocity * 0.1).length() < 0.1, "{moved:?}");
    Ok(())
}
