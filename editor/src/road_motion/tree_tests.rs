use super::{RoadCar, Tree, Vec3};
use genos_foliage::Wind;

const FLAT: fn(Vec3) -> Option<f32> = |_| Some(0.);
const BUMPER: f32 = 0.87;
const DEPTH: f32 = 2.20;

fn car(suspended: bool, speed: f32) -> Result<RoadCar, &'static str> {
    let mut car = if suspended {
        super::ride_tests::truck_at(Vec3::ZERO)?
    } else {
        RoadCar::new(Vec3::ZERO, 0., 3., 2., 0.5, &FLAT).ok_or("ground")?
    };
    car.set_body(Vec3::Y * BUMPER, Vec3::new(1., 0.22, DEPTH), None);
    car.speed = speed;
    Ok(car)
}

fn drive(car: &mut RoadCar, tree: &mut Tree, frames: u16, dt: f32, throttle: f32) {
    for _ in 0..frames {
        car.step_with_trees(dt, throttle, 0., false, &FLAT, &mut [tree]);
        for (tick, _) in car.foliage_steps() {
            tree.step(tick, 0., &Wind::default(), &[]);
        }
    }
}

#[test]
fn terrain_foliage_a_central_trunk_stops_the_bumper_and_allows_reverse() -> Result<(), &'static str>
{
    for suspended in [false, true] {
        let mut car = car(suspended, 10.)?;
        let mut trunk = Tree::new(-Vec3::Z * 4., 10., 42);
        drive(&mut car, &mut trunk, 120, 1. / 60., 1.);
        assert!(car.speed().abs() < 0.15, "{suspended}: {}", car.speed());
        assert!(!trunk.segments()[0].broken);
        let at = car.body()[14];
        assert!((-1.8..-1.3).contains(&at), "{suspended}: {at}");
        let hit = car.tree_hit.ok_or("missed")?;
        assert!(hit.impulse > 22_000. && !hit.broken);
        drive(&mut car, &mut trunk, 60, 1. / 60., -1.);
        assert!(!car.blocked && car.speed() < -1. && car.body()[14] > at + 0.4);
    }
    Ok(())
}

#[test]
fn terrain_foliage_a_sapling_stops_a_crawl_and_shears_at_bumper_height_at_speed(
) -> Result<(), &'static str> {
    for suspended in [false, true] {
        let mut slow = car(suspended, 1.)?;
        let mut trunk = Tree::new(-Vec3::Z * 2.4, 3., 7);
        drive(&mut slow, &mut trunk, 120, 1. / 60., 1.);
        assert!(slow.speed().abs() < 0.15);
        assert!(!trunk.segments()[0].broken);
        for frames in [4_u16, 12, 24, 48] {
            let mut fast = car(suspended, 10.)?;
            let mut clear = fast.clone();
            let mut tree = Tree::new(-Vec3::Z * 4., 3., 7);
            let mut verge = Tree::new(Vec3::new(-1.2, 0., -4.), 3., 7);
            let dt = 0.4 / f32::from(frames);
            drive(&mut fast, &mut tree, frames, dt, 1.);
            drive(&mut clear, &mut verge, frames, dt, 1.);
            assert!(clear.tree_hit.is_none());
            assert!(
                fast.speed() > 6. && clear.speed() - fast.speed() > 0.75,
                "{} {}",
                fast.speed(),
                clear.speed()
            );
            assert!(!fast.blocked && fast.body()[14] < -3.);
            assert!(tree.segments()[0].broken);
            let stump = tree
                .segments()
                .iter()
                .find(|s| s.is_stump())
                .ok_or("stump")?;
            let impact = fast.tree_hit.ok_or("impact")?;
            assert!((stump.end.y - impact.point.y).abs() < 0.01);
            assert!((stump.end.y - BUMPER).abs() < 0.24);
        }
    }
    Ok(())
}

#[test]
fn terrain_foliage_glancing_contact_keeps_tangential_motion() -> Result<(), &'static str> {
    for suspended in [false, true] {
        let mut car = car(suspended, 10.)?;
        let mut trunk = Tree::new(Vec3::new(1.26, 0., -4.), 10., 8);
        drive(&mut car, &mut trunk, 48, 1. / 120., 1.);
        let hit = car.tree_hit.ok_or("missed trunk")?;
        assert!(!hit.broken);
        assert!(
            car.speed() > 3.,
            "{suspended}: {car_speed}",
            car_speed = car.speed()
        );
        assert!(car.body()[12] < -0.03 && car.body()[14] < -2.);
    }
    Ok(())
}

#[test]
fn terrain_foliage_the_first_surface_wins_even_within_one_tick() -> Result<(), String> {
    for suspended in [false, true] {
        for (tree_z, should_break) in [(-2.50, false), (-2.34, true)] {
            let mut car = car(suspended, 34.)?;
            let z = -2.35;
            car.obstacles = Some(super::ride_tests::obstacle([
                [-8., -4., z],
                [8., -4., z],
                [0., 8., z],
            ])?);
            let mut tree = Tree::new(Vec3::Z * tree_z, 3., 7);
            drive(&mut car, &mut tree, 1, 1. / 120., 1.);
            assert_eq!(tree.segments()[0].broken, should_break);
            assert!(car.blocked && car.body()[14] - DEPTH > z - 0.001);
        }
    }
    Ok(())
}

#[test]
fn terrain_foliage_resolves_two_trunks_in_one_fast_substep() -> Result<(), &'static str> {
    let mut car = car(true, 34.)?;
    let mut a = Tree::new(Vec3::new(-0.5, 0., -2.36), 3., 3);
    let mut b = Tree::new(Vec3::new(0.5, 0., -2.49), 3., 4);
    car.step_with_trees(1. / 120., 1., 0., false, &FLAT, &mut [&mut b, &mut a]);
    assert!(a.segments()[0].broken && b.segments()[0].broken);
    let readout = car.readout("collision");
    let hit = readout.get("last_tree_impact").ok_or("missing tree hit")?;
    assert_eq!(
        hit.get("broken").and_then(genos_json::Value::as_bool),
        Some(true)
    );
    let z = hit
        .get("point_m")
        .and_then(genos_json::Value::as_array)
        .and_then(|p| p.get(2))
        .and_then(genos_json::Value::as_f64)
        .ok_or("no impact Z")?;
    assert!((z + 2.394).abs() < 0.005);
    Ok(())
}
