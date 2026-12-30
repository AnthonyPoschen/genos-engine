use super::{Hull, Mat4, Rubble, Vec3};

const DT: f32 = 1. / 60.;
const GROUND: Vec3 = Vec3::new(17_000., 920., -19_200.);
const BLOCK: Vec3 = Vec3::new(0.26, 0.18, 0.15);

fn simulate(rubble: &mut Rubble, frames: usize, car: Option<(Hull, Vec3, f32)>) {
    for _ in 0..frames {
        rubble.step(DT, &|_| Some(GROUND.y), car);
    }
}

fn center(rubble: &Rubble, id: usize, start: Vec3) -> Vec3 {
    rubble
        .pose(id)
        .map_or(Vec3::ZERO, |pose| pose.transform_point(start))
        - GROUND
}

fn vehicle(position: Vec3, velocity: Vec3) -> (Hull, Vec3, f32) {
    let hull = Hull::new(
        Mat4::IDENTITY,
        GROUND + position + Vec3::Y * 0.6,
        Vec3::new(1., 0.42, 1.8),
    );
    (hull, velocity, 1200.)
}

#[test]
fn a_pile_supports_a_wheel_after_landing_and_reset_clears_it() {
    let mut rubble = Rubble::default();
    for id in 0..3_u16 {
        rubble.spawn(
            id.into(),
            GROUND + Vec3::Y * (1. + f32::from(id) * 0.5),
            BLOCK,
            Vec3::ZERO,
            32.,
        );
    }
    rubble.step(1. / 120., &|_| Some(GROUND.y), None);
    assert_eq!(rubble.height(GROUND), None);
    simulate(&mut rubble, 180, None);
    assert_eq!(rubble.stats(), (3, 0, 96.));
    let height = rubble.height(GROUND).unwrap_or_default() - GROUND.y;
    assert!((height - 1.08).abs() < 0.04, "{height}");
    let lower = rubble.height_below(GROUND, GROUND.y + 0.5);
    assert!(lower.is_some_and(|y| (y - GROUND.y - 0.36).abs() < 0.04));
    assert_eq!(rubble.height_below(GROUND, GROUND.y + 0.1), None);
    assert_eq!(rubble.height(GROUND + Vec3::Z), None);
    rubble = Rubble::default();
    assert_eq!(rubble.pose(2), None);
    assert_eq!(rubble.height(GROUND), None);
}

#[test]
fn a_shove_slows_the_car_and_moves_a_sleeping_block_without_dragging_it_in_reverse() {
    let mut rubble = Rubble::default();
    let start = GROUND + Vec3::Y * BLOCK.y;
    rubble.spawn(0, start, BLOCK, Vec3::ZERO, 180.);
    simulate(&mut rubble, 90, None);
    assert_eq!(rubble.stats().1, 0);
    let mut speed = 9.;
    let mut x = -2.;
    for _ in 0..15 {
        let car = vehicle(Vec3::X * x, Vec3::X * speed);
        speed += rubble.step(DT, &|_| Some(GROUND.y), Some(car)).x;
        x += speed * DT;
    }
    let after = center(&rubble, 0, start);
    assert!(speed > 0. && speed < 8.7, "{speed}");
    assert!(after.x > 0.7, "{after:?}");
    let reverse = -Vec3::X * 5.;
    for _ in 0..40 {
        let car = vehicle(Vec3::X * x, reverse);
        let change = rubble.step(DT, &|_| Some(GROUND.y), Some(car));
        assert!(change.x < 0.05, "{change:?}");
        x += reverse.x * DT;
    }
    assert!(center(&rubble, 0, start).x >= after.x - 0.1);
}

#[test]
fn a_roof_load_slides_off_when_the_vehicle_backs_away() {
    for retained in [false, true] {
        let mut rubble = Rubble::default();
        let start = GROUND + Vec3::Y * 2.;
        rubble.spawn(0, start, BLOCK, Vec3::ZERO, 70.);
        if retained {
            rubble.keep_support(&[0]);
        }
        simulate(&mut rubble, 120, Some(vehicle(Vec3::ZERO, Vec3::ZERO)));
        let supported = center(&rubble, 0, start);
        assert!((supported.y - 1.2).abs() < 0.03, "{supported:?}");
        assert_eq!(rubble.height(GROUND), None);
        assert_eq!(rubble.stats().1, 0);
        let reverse = -Vec3::Z * 6.;
        for tick in 0..90_u16 {
            let car = vehicle(reverse * (f32::from(tick) * DT), reverse);
            rubble.step(DT, &|_| Some(GROUND.y), Some(car));
        }
        let end = center(&rubble, 0, start);
        assert!(end.z > -4. && end.z < -0.05 && end.y < 0.4, "{end:?}");
    }
}

#[test]
fn standing_walls_arrest_tumbling_fragments_and_the_rest_pose_preserves_world_vertices() {
    let mut rubble = Rubble::default();
    let wall = Hull::new(
        Mat4::IDENTITY,
        GROUND + Vec3::new(2., 1., 0.),
        Vec3::new(0.15, 1., 2.),
    );
    let start = GROUND + Vec3::Y;
    rubble.spawn_rotated(1, start, BLOCK, Vec3::X * 10., 60., 1.3);
    rubble.set_walls(&[wall]);
    let point = start + Vec3::X;
    let initial = rubble.pose(1).unwrap_or(Mat4::IDENTITY);
    assert!((initial.transform_point(point) - point).length() < 0.005);
    simulate(&mut rubble, 10, None);
    let turn = rubble.pose(1).unwrap_or(Mat4::IDENTITY);
    assert!(turn.transform_vector(Vec3::Y).x.abs() > 0.1);
    simulate(&mut rubble, 120, None);
    let end = center(&rubble, 1, start);
    assert!(end.x < 1.86 && end.y > 0.1 && end.y < 0.4, "{end:?}");
}

#[test]
fn a_turn_sheds_loose_rubble_at_the_rear_edge() {
    let mut rubble = Rubble::default();
    let start = GROUND + Vec3::new(0., 1.5, 1.55);
    rubble.spawn(0, start, BLOCK, Vec3::ZERO, 38.);
    simulate(&mut rubble, 100, Some(vehicle(Vec3::ZERO, Vec3::ZERO)));
    assert!(center(&rubble, 0, start).y > 1.);
    let mut car = vehicle(Vec3::ZERO, Vec3::ZERO);
    for tick in 1..=32_u16 {
        let yaw = std::f32::consts::FRAC_PI_2 * f32::from(tick) / 32.;
        let pose = Mat4::from_translation(car.0.center) * Mat4::from_axis_angle(Vec3::Y, yaw);
        car.0 = Hull::new(pose, Vec3::ZERO, Vec3::new(1., 0.42, 1.8));
        rubble.step(DT, &|_| Some(GROUND.y), Some(car));
    }
    simulate(&mut rubble, 90, Some(car));
    let end = center(&rubble, 0, start);
    assert!(end.y < 0.35 && end.x > 0.1, "{end:?}");
}

#[test]
fn loss_of_a_wall_wakes_the_supported_fragment_but_leaves_distant_rubble_asleep() {
    for retained in [false, true] {
        let mut rubble = Rubble::default();
        let start = GROUND + Vec3::Y * 1.5;
        let wall = Hull::new(
            Mat4::IDENTITY,
            GROUND + Vec3::Y * 0.45,
            Vec3::new(0.5, 0.45, 0.5),
        );
        rubble.spawn(0, start, BLOCK, Vec3::ZERO, 42.);
        rubble.spawn(1, start + Vec3::Z * 40., BLOCK, Vec3::ZERO, 32.);
        if retained {
            rubble.keep_support(&[0, 1]);
        }
        rubble.set_walls(&[wall]);
        simulate(&mut rubble, 120, None);
        assert!(center(&rubble, 0, start).y > 1.);
        rubble.set_walls(&[]);
        assert_eq!(rubble.stats().1, 1);
        simulate(&mut rubble, 90, None);
        let end = center(&rubble, 0, start);
        assert!((end.y - BLOCK.y).abs() < 0.01, "{end:?}");
        if retained {
            assert!((rubble.fixed_height(GROUND, 0.4) - GROUND.y - 2. * BLOCK.y).abs() < 0.01);
        }
    }
}

#[test]
fn free_spin_and_translation_stay_with_the_vehicle_integrator() {
    let mut rubble = Rubble::default();
    rubble.spawn(0, GROUND + Vec3::X * 5., BLOCK, Vec3::ZERO, 30.);
    let (hull, _, mass) = vehicle(Vec3::ZERO, Vec3::ZERO);
    let mut body = genos_physics::Body::cuboid(hull.center, mass, Vec3::new(1., 0.42, 1.8));
    body.velocity = Vec3::new(3., -0.83, 2.);
    body.angular_velocity = Vec3::new(0.7, 1.2, -0.43);
    body.friction = 0.7;
    let original = body;
    rubble.step_with_body(DT, &|_| Some(GROUND.y), hull, &mut body);
    assert_eq!(body, original);
}

#[test]
fn an_offset_impact_changes_chassis_spin_without_advancing_the_pose() {
    let mut rubble = Rubble::default();
    rubble.spawn(
        0,
        GROUND + Vec3::new(1.31, 0.6, 1.4),
        BLOCK,
        Vec3::ZERO,
        170.,
    );
    let (hull, velocity, mass) = vehicle(Vec3::ZERO, Vec3::X * 6.);
    let mut body = genos_physics::Body::cuboid(hull.center, mass, Vec3::new(1., 0.42, 1.8));
    body.velocity = velocity;
    let original = body;
    rubble.step_with_body(DT, &|_| Some(GROUND.y), hull, &mut body);
    assert!(body.velocity.x < 5.9 && body.angular_velocity.y < -0.05);
    assert_eq!(body.position, original.position);
    assert_eq!(body.orientation, original.orientation);
}
