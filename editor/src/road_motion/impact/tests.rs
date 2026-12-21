use crate::road_motion::{
    ride_tests::{named_obstacle, truck_at},
    RoadCar, Vec3,
};
const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);
const DT: f32 = 1. / 120.;

fn approach(direction: f32, role: &str, distance: f32) -> Result<RoadCar, String> {
    let mut car = truck_at(Vec3::ZERO)?;
    let z = -direction * (2.5 + distance);
    let index = named_obstacle(
        [[-8., 0., z], [8., 0., z], [0., 6., z]],
        &format!("damage.test.panel.{role}.solid"),
    )?;
    car.set_body(Vec3::Y, Vec3::new(1.1, 0.7, 2.5), Some(index));
    car.enable_impacts(&genos_json::parse(r#"{
        "restitution":0.2,"guard_kj":110,"engine_kj":260,"rear_bumper_kj":48,"rear_drive_kj":180,"collapse_after":2,
        "pieces":{"timber":2,"wall":90},
        "materials":{
            "timber":{"endurance_kj":1.8,"yield_n":2800,"yield_seconds":0.14,"restitution":0.08,"crush_ratio":0},
            "wall":{"endurance_kj":32,"yield_n":38000,"yield_seconds":0.7,"restitution":0.05,"crush_ratio":0.5}
        }
    }"#)?)?;
    Ok(car)
}

#[test]
fn either_end_can_push_through_a_weak_fastener_without_crushing_the_vehicle() -> Result<(), String>
{
    for sign in [-1., 1.] {
        for gap in [0.002, 3.] {
            let mut car = approach(sign, "timber", gap)?;
            car.step(1., sign, 0., false, &FLAT);
            car.step(1., sign, 0., false, &FLAT);
            let damage = car.impact.as_ref().ok_or("wear")?;
            assert!(
                car.body()[14] * sign < -gap - 1.,
                "{sign} gap {gap} damage {damage:?}"
            );
            assert_eq!(damage.condition(), [1., 1.]);
            assert_eq!(damage.rear_condition(), [1., 1.]);
            assert_eq!(damage.last.ok_or("no hit")?.rear, sign < 0.);
        }
    }
    Ok(())
}

#[test]
fn a_rear_collision_spends_the_bumper_then_the_rear_drive() -> Result<(), String> {
    let mut car = approach(-1., "shell", 1.)?;
    car.speed = -9.;
    car.step(0.4, -1., 0., false, &FLAT);
    let d = car.impact.as_ref().ok_or("wear")?;
    assert_eq!(d.condition(), [1., 1.]);
    let [bumper, axle] = d.rear_condition();
    assert!(bumper.abs() < 0.001 && axle > 0. && axle < 1.);
    // Compare the same loaded wheels and speed before the next body motion.
    // A damaged rear drive still leaves the front axle able to pull away.
    let mut intact = car.clone();
    intact.impact = None;
    car.step(DT, 1., 0., false, &FLAT);
    intact.step(DT, 1., 0., false, &FLAT);
    let damaged = car.suspension().ok_or("suspension")?.patches;
    let fresh = intact.suspension().ok_or("suspension")?.patches;
    for i in 0..2 {
        assert!(damaged[i].drive > 0. && (damaged[i].drive - fresh[i].drive).abs() < 0.1);
        assert!(damaged[i + 2].drive < fresh[i + 2].drive && damaged[i + 2].drive > 0.);
    }
    assert!(car.speed() < intact.speed());
    Ok(())
}

#[test]
fn steady_subcritical_thrust_cannot_replace_repeated_impacts() -> Result<(), String> {
    let mut car = approach(1., "wall", 0.002)?;
    for _ in 0..4 {
        car.step(1., 1., 0., false, &FLAT);
    }
    let index = car.obstacles.clone().ok_or("wall")?;
    assert_eq!(index.damage_revision(), 0);
    assert!(
        index.fatigue(0) < 0.001,
        "static fatigue {}",
        index.fatigue(0)
    );
    let mut knocks = 0;
    for _ in 0..8 {
        car.step(0.55, -1., 0., false, &FLAT);
        car.step(0.5, 0., 0., true, &FLAT);
        for _ in 0..160 {
            car.step(DT, 1., 0., false, &FLAT);
            if car.hit.is_some() {
                knocks += 1;
                break;
            }
        }
        if knocks == 1 {
            assert!((0.01..1.).contains(&index.fatigue(0)));
        }
        if index.is_destroyed("test", "panel") {
            break;
        }
    }
    assert!(
        knocks >= 2 && index.is_destroyed("test", "panel"),
        "knocks {knocks} fatigue {}",
        index.fatigue(0)
    );
    car.reset_damage();
    assert!(index.fatigue(0) < 0.001 && !index.is_destroyed("test", "panel"));
    Ok(())
}

#[test]
fn traction_and_torque_together_can_overload_a_wall_from_rest() -> Result<(), String> {
    for heavy in [false, true] {
        let mut car = approach(1., "wall", 0.002)?;
        car.set_drive(&genos_json::parse(
            r#"{
            "low_torque_nm":40000,"cruise_torque_nm":16000,"shift_mps":6,
            "forward_mps":34,"reverse_mps":9,"rear_share":0.5
        }"#,
        )?)?;
        if heavy {
            let tune = &mut car.ride.as_mut().ok_or("suspension")?.tune;
            tune.mass_kg *= 4.;
            tune.spring_n_m = tune.spring_n_m.map(|rate| rate * 4.);
            tune.compression_ns_m *= 4.;
            tune.rebound_ns_m *= 4.;
        }
        let index = car.obstacles.clone().ok_or("wall")?;
        car.step(0.25, 1., 0., false, &FLAT);
        assert!(!index.is_destroyed("test", "panel"));
        for _ in 0..4 {
            car.step(1., 1., 0., false, &FLAT);
        }
        assert_eq!(
            index.is_destroyed("test", "panel"),
            heavy,
            "fatigue {}",
            index.fatigue(0)
        );
        assert_eq!(car.condition(), Some([1., 1.]));
    }
    Ok(())
}
