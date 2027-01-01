use super::{Vec3, VehicleLoadPoint};
use crate::road_motion::ride_tests::compliant_truck;

const DT: f32 = 1. / 60.;
const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);

fn cargo(x: f32) -> VehicleLoadPoint {
    VehicleLoadPoint {
        mass_kg: 240.,
        support: Vec3::new(x, 0.88, 0.7),
        center: Vec3::new(x, 1.2, 0.7),
        force_n: Vec3::ZERO,
    }
}

#[test]
fn transferring_mass_while_parked_reverses_lean_and_wheel_loading() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    for side in [-1., 1.] {
        for _ in 0..180 {
            car.set_loads(DT, &[cargo(side * 0.75)])?;
            car.settle(DT, 0., Vec3::ZERO, &FLAT, &mut [])?;
        }
        let ride = car.suspension().ok_or("missing suspension")?;
        let [fl, fr, rl, rr] = ride.loads;
        let roll = car.body()[1];
        eprintln!(
            "side {side} parked roll {:.3} degrees, drop {:.1} mm, loads {:?} N",
            roll.asin().to_degrees(),
            -car.body()[13] * 1000.,
            ride.loads
        );
        assert!((fl + fr + rl + rr - 3240. * 9.81).abs() < 10.);
        assert!((fr + rr - fl - rl) * side > 1000.);
        assert!(rl + rr > fl + fr);
        assert!((0.001..0.025).contains(&(-side * roll)), "roll {roll}");
    }
    car.set_loads(DT, &[])?;
    for _ in 0..300 {
        car.settle(DT, 0., Vec3::ZERO, &FLAT, &mut [])?;
    }
    assert!(
        car.body()[1].abs() < 0.0001 && car.body()[13].abs() < 0.0001,
        "{:?}",
        car.body()
    );
    Ok(())
}

#[test]
fn presented_weight_changes_ride_height_and_tips_toward_the_contact() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    let mut point = cargo(0.);
    for side in [-1., 1.] {
        point.support.x = side * 0.75;
        for i in 0..180u16 {
            let position = Vec3::new(120., 3., -f32::from(i) * DT * 4.);
            car.set_loads(DT, &[point])?;
            car.present(position, [0., 0.], 4., 0., &FLAT)?;
            assert!((car.body()[14] - position.z).abs() < 1e-5);
        }
        assert!((2.95..2.999).contains(&car.body()[13]));
        assert!(car.body()[1] * side < -0.001);
    }
    Ok(())
}

#[test]
fn landing_force_reaches_the_rear_springs_and_fades_while_driving() -> Result<(), &'static str> {
    let mut car = compliant_truck()?;
    car.speed = 5.;
    let mut other = car.clone();
    let mut point = cargo(0.);
    point.support.z = 2.;
    for i in 0..180 {
        point.force_n = if i < 5 { -Vec3::Y * 2500. } else { Vec3::ZERO };
        car.set_loads(DT, &[point])?;
        other.set_loads(
            DT,
            &[VehicleLoadPoint {
                force_n: Vec3::ZERO,
                ..point
            }],
        )?;
        car.step(DT, 0., 0., false, &FLAT);
        other.step(DT, 0., 0., false, &FLAT);
        if i == 8 {
            let compression = car.drawn_travel(2) - other.drawn_travel(2);
            assert!(compression > 0.003, "compression {compression}");
        }
    }
    assert!(car.body()[14] < -5.);
    assert!((car.drawn_travel(2) - other.drawn_travel(2)).abs() < 0.0002);
    Ok(())
}

#[test]
fn side_load_changes_left_and_right_spring_rebound_after_landing() -> Result<(), &'static str> {
    for side in [-1., 1.] {
        let mut car = compliant_truck()?;
        car.set_loads(DT, &[cargo(side * 0.75)])?;
        car.translate_body(Vec3::Y * 0.3);
        car.speed = 8.;
        let mut airborne = false;
        let mut compressed = false;
        let mut max_difference = 0_f32;
        for _ in 0..90 {
            car.step(DT, 0., 0., false, &FLAT);
            let ride = car.suspension().ok_or("missing suspension")?;
            airborne |= ride.loads.iter().all(|n| *n == 0.);
            compressed |= airborne && ride.travel[3].max(ride.travel[2]) > 0.04;
            if compressed && car.velocity().y > 0. {
                max_difference = max_difference.max((ride.travel[3] - ride.travel[2]) * side);
            }
        }
        eprintln!(
            "side {side} difference on rebound {:.2} mm",
            max_difference * 1000.
        );
        assert!(max_difference > 0.004, "difference {max_difference}");
    }
    Ok(())
}

#[test]
fn presented_turns_transfer_weight_through_the_roll_centres() -> Result<(), &'static str> {
    let turn = |height| -> Result<_, &'static str> {
        let mut car = compliant_truck()?;
        let mut tune = car.suspension().ok_or("ride")?.tune;
        tune.wheel.as_mut().ok_or("wheel")?.roll_centers_m = [height; 2];
        car.suspend(tune);
        let mut load = cargo(0.);
        load.center = Vec3::Y;
        load.support = Vec3::Y;
        for i in 0..240u16 {
            car.set_loads(DT, &[load])?;
            car.present(Vec3::ZERO, [0.4 * DT * f32::from(i), 0.], 5., 0., &FLAT)?;
        }
        let r = car.suspension().ok_or("ride")?;
        let [fl, fr, rl, rr] = r.loads;
        assert!(fl > fr && rl > rr);
        // The contact points move with roll. Check the actual restoring
        // moment against m * v * yaw_rate * height above the road.
        let moment: f32 = r.patches.iter().zip(r.loads).map(|(p, n)| -p.arm.x * n).sum();
        let expected = r.tune.mass_kg * 5. * 0.4 * -r.patches[0].arm.y;
        assert!((moment / expected - 1.).abs() < 0.05, "{moment} vs {expected}");
        Ok((r.offset.z, moment))
    };
    let (ground, low) = turn(0.)?;
    let (raised, high) = turn(0.4)?;
    assert!(raised > 0. && raised < ground * 0.85, "{raised} {ground}");
    assert!(high > 0. && (high / low - 1.).abs() < 0.1);
    Ok(())
}
