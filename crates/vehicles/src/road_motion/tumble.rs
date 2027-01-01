use super::{RoadCar, Vec3};
use crate::road_motion::ride_tests::{obstacle, truck_at};

const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);

fn rolling_truck(rate: f32) -> Result<RoadCar, &'static str> {
    let mut car = truck_at(Vec3::new(17_000., 0., 17_000.))?;
    car.set_body(Vec3::Y * 1.108, Vec3::new(1.114, 0.782, 2.5), None);
    car.handling.angular = Vec3::Z * rate;
    car.handling.vertical = 0.91 * rate;
    car.speed = 24.;
    car.slide = -Vec3::X * (0.87 * rate);
    Ok(car)
}

#[test]
fn a_tipped_truck_bounces_and_slides_to_rest_on_its_side_or_roof() -> Result<(), &'static str> {
    for (rate, up, height) in [(2.5, 0., 1.114), (4.2, -1., 1.89)] {
        let mut car = rolling_truck(rate)?;
        let mut descending = false;
        let mut rebound = false;
        for _ in 0..360 {
            car.step(1. / 60., 0., 0., false, &FLAT);
            descending |= car.velocity().y < -1.;
            rebound |= descending && car.body()[5] < 0.1 && car.velocity().y > 0.25;
        }
        let rest = car.body();
        assert!(rebound, "no rebound at {rate}");
        assert!(
            (rest[5] - up).abs() < 0.01 && (rest[13] - height).abs() < 0.01,
            "{rest:?}"
        );
        assert!(rest[14] < 16_980.);
        car.step(1., 1., 1., false, &FLAT);
        assert!(rest
            .iter()
            .zip(car.body())
            .all(|(a, b)| (a - b).abs() < 0.001));
    }
    Ok(())
}

#[test]
fn partial_and_full_rolls_can_land_on_the_tyres_and_keep_driving() -> Result<(), &'static str> {
    for (rate, inverted) in [(2., false), (5., true)] {
        let mut car = rolling_truck(rate)?;
        let mut lowest = 1_f32;
        for _ in 0..300 {
            car.step(1. / 60., 0., 0., false, &FLAT);
            lowest = lowest.min(car.body()[5]);
        }
        assert!(lowest < 0.96, "lowest {lowest} at {rate}");
        assert_eq!(lowest < -0.95, inverted);
        assert!(car.body()[5] > 0.99);
        assert!(car
            .wheels()
            .iter()
            .all(|wheel| (wheel[13] - 0.47).abs() < 0.01));
        let speed = car.speed();
        car.step(0.5, 1., 0., false, &FLAT);
        assert!(car.speed() > speed + 0.4);
    }
    Ok(())
}

#[test]
fn a_swept_chassis_and_low_tyre_both_hit_thin_rails_in_a_roll() -> Result<(), String> {
    for (height, z, reach) in [(1.2, 16_997.4, 2.5), (0.1, 16_997.8, 2.12)] {
        let mut car = rolling_truck(2.5)?;
        car.obstacles = Some(obstacle([
            [16_996., height, z],
            [17_004., height, z],
            [17_000., height + 0.15, z],
        ])?);
        car.step(1. / 120., 0., 0., false, &FLAT);
        assert!(car.blocked && car.body()[14] - reach >= z);
        assert!(car.speed() < 20.);
    }
    Ok(())
}
#[test]
fn the_suspension_can_catch_a_landing_across_an_uneven_grade() -> Result<(), &'static str> {
    let mut car = rolling_truck(1.5)?;
    let road = |p: Vec3| {
        let x = p.x - 17_000.;
        let z = p.z - 17_000.;
        Some(0.025 * (x + z).sin() + x * 0.12)
    };
    for _ in 0..3 {
        car.step(1., 0., 0., true, &road);
    }
    assert!(car.body()[5] > 0.97);
    assert!(
        car.speed().abs() < 15.,
        "braking cannot resume, speed {}",
        car.speed()
    );
    Ok(())
}
