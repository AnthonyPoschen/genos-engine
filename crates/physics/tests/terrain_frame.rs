use genos_math::{curvature::CellFrame, Vec3};
use genos_physics::{step, Body, World, GRAVITY};

#[test]
fn bodies_fall_radially_and_fast_horizontal_motion_gains_clearance() {
    let fall = |frame, speed| {
        let mut world = World::new(GRAVITY);
        world.terrain_frame = frame;
        let mut body = Body::sphere(Vec3::new(102_400., 500., 0.), 10., 1.);
        body.velocity.z = speed;
        let id = world.insert(body);
        step(&mut world, 0.01);
        world.bodies[id].velocity
    };
    let left = Some(CellFrame::new([99_840., 2560.]));
    let right = Some(CellFrame::new([104_960., 2560.]));
    assert_eq!(fall(left, 0.), fall(None, 0.));
    let flight = fall(left, 300.);
    assert_eq!(flight, fall(right, 300.));
    let gain = flight.y - fall(None, 300.).y;
    assert!((gain - 0.000_141_28).abs() < 1e-6);
}

#[test]
fn rebasing_a_moving_body_preserves_its_terrain_acceleration() {
    let simulate = |origin: Vec3| {
        let mut world = World::new(GRAVITY);
        world.origin = genos_physics::WidePos::new(
            f64::from(origin.x),
            f64::from(origin.y),
            f64::from(origin.z),
        );
        world.terrain_frame = Some(CellFrame::new([98_000., -85_000.]));
        let mut body = Body::sphere(Vec3::new(98_200., 1_000., -84_500.) - origin, 10., 1.);
        body.velocity = Vec3::new(0., -100., 300.);
        let id = world.insert(body);
        step(&mut world, 0.01);
        world.bodies[id].velocity
    };
    assert_eq!(
        simulate(Vec3::ZERO),
        simulate(Vec3::new(98_000., 950., -85_000.))
    );
}

#[test]
fn horizontal_free_flight_gains_the_surface_drop_once() {
    let flight = genos_physics::projectile::Flight {
        gravity_y: 0.,
        drag: 0.,
        dt: 0.01,
    };
    let mut point = Vec3::ZERO;
    let mut velocity = Vec3::Z * 800.;
    for _ in 0..100 {
        let (next, delta) = flight.advance(point, velocity);
        point += delta;
        velocity = next;
    }
    assert!((point.y - genos_math::curvature::drop_m(0., 800.)).abs() < 1e-5);
}
