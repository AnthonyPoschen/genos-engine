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
