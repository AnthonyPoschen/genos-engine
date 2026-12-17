#![cfg_attr(
    test,
    expect(
        clippy::as_conversions,
        reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
    )
)]
#![cfg_attr(
    test,
    expect(
        clippy::cast_precision_loss,
        reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
    )
)]

use genos_physics::{step, Body, World, GRAVITY};
use genos_scene::Vec3;

#[test]
fn attaching_a_scene_shares_the_river_current_and_clock() -> Result<(), String> {
    use genos_physics::FloatBox;
    use genos_scene::water::{RiverPoint, Water, WidePos};
    use genos_scene::{update, Actions, Camera, Floor, Scene};

    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 10.0,
        half_z: 10.0,
        color: [0.5; 3],
    });
    let point = |x| RiverPoint {
        center: WidePos::new(x, 5.0, 0.0),
        width: 6.0,
        depth: 4.0,
        speed: 2.0,
    };
    scene.water.add_river(vec![point(-8.0), point(8.0)])?;
    scene.water_seconds = 3.0;
    let original = scene.clone();
    let mut camera = Camera::opening();
    camera.attach_scene(&scene);
    let half = Vec3::new(0.5, 0.5, 0.5);
    let id = camera
        .physics
        .insert(Body::cuboid(Vec3::new(0.0, 5.0, 0.0), 500.0, half));
    camera
        .physics
        .set_buoyancy(id, vec![FloatBox::new(Vec3::ZERO, half)])?;
    let dt = 1.0 / 60.0;
    update(&mut camera, &mut scene, &Actions::default(), dt);
    assert!(camera.physics.bodies[id].velocity.x > 0.0);
    assert!((scene.water_seconds - (3.0 + dt)).abs() < 1e-6);
    assert_eq!(scene, original, "a clock tick counted as a document edit");

    let mut appearance = scene.water.appearance(0).ok_or("missing river")?;
    appearance.color = [0.6, 0.4, 0.1];
    scene.water.set_appearance(0, appearance)?;
    assert_ne!(scene, original);
    update(&mut camera, &mut scene, &Actions::default(), dt);
    assert!((scene.water_seconds - (3.0 + 2.0 * dt)).abs() < 1e-6);

    scene.water = Water::new();
    scene.water.add_ocean(0.0, 1.0, vec![])?;
    scene.water_seconds = 0.0;
    update(&mut camera, &mut scene, &Actions::default(), dt);
    assert!(
        scene.water_seconds.abs() < 1e-6,
        "stale world overwrote a new scene"
    );
    Ok(())
}

#[test]
fn the_scene_crate_reads_a_physics_fall() {
    let start = Vec3::new(0.0, 5.0, 1.0);
    let mut world = World::new(GRAVITY);
    world.insert(Body::sphere(start, 3.0, 0.2));
    let dt = 0.002;
    let steps = 200;
    for _ in 0..steps {
        step(&mut world, dt);
    }
    let t = steps as f32 * dt;
    let displacement = world.bodies[0].position.y - start.y;
    let expected = 0.5 * GRAVITY.y * t * t;
    let error = (displacement - expected).abs() / expected.abs();
    assert!(
        error < 0.01,
        "displacement {displacement} expected {expected}"
    );
}
