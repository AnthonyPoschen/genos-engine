use genos_math::Vec3;
use genos_physics::{Body, Explosion, ExplosionTarget, Presence, World};

#[test]
fn blast_pushes_live_masses_and_preserves_the_source_and_ignored_bodies() {
    let mut world = World::new(Vec3::ZERO);
    let center = Vec3::new(-10240., 100., 320.);
    let mut insert = |x, mass| world.insert(Body::sphere(center + Vec3::X * x, mass, 0.1));
    let source = insert(0., 0.5);
    let light = insert(1., 2.);
    let heavy = insert(-3., 4.);
    let edge = insert(5., 1.);
    let distant = insert(-8., 1.);
    let static_body = insert(2., 0.);
    let debris = insert(-1., 3.);
    let ignored = insert(-2., 1.);
    world.bodies[source].velocity = -Vec3::Y;
    world.bodies[heavy].sleeping = true;
    world.bodies[debris].presence = Presence::Culled;
    let blast = Explosion::new(center, 5., 20.)
        .with_core_radius(1.)
        .with_reflection(Vec3::Y * 10., 15.);
    assert_eq!(world.explode(&blast, &[source, ignored]), 2);
    assert_eq!(world.bodies[source].velocity, -Vec3::Y);
    assert_eq!(world.bodies[light].velocity, Vec3::new(10., 7.5, 0.));
    assert_eq!(world.bodies[heavy].velocity, Vec3::new(-2.5, 1.875, 0.));
    for index in [edge, distant, static_body, debris, ignored] {
        assert_eq!(world.bodies[index].velocity, Vec3::ZERO);
    }
    genos_physics::step(&mut world, 1. / 60.);
    assert!(world.bodies[heavy].position.x < center.x - 3.);
    assert_eq!(world.bodies[debris].presence, Presence::Culled);
}

#[test]
fn one_wave_reaches_a_game_owned_target_and_a_rigid_body() {
    struct Actor(Vec3);
    impl ExplosionTarget for Actor {
        fn position(&self) -> Vec3 {
            -Vec3::X
        }
        fn apply_impulse(&mut self, impulse: Vec3) {
            self.0 += impulse;
        }
    }
    let mut actor = Actor(Vec3::ZERO);
    let mut body = Body::sphere(Vec3::X, 1., 0.1);
    let targets: [(u8, &mut dyn ExplosionTarget); 2] = [(0, &mut actor), (1, &mut body)];
    let wave = Explosion::new(Vec3::ZERO, 2., 16.);
    assert_eq!(wave.apply(targets, &[]), 2);
    assert_eq!(actor.0, -Vec3::X * 8.);
    assert_eq!(body.velocity, Vec3::X * 8.);
    assert_eq!(wave.impulse_at(Vec3::ZERO), Vec3::ZERO);
    for radius in [0., -1., f32::NAN] {
        assert_eq!(
            Explosion::new(Vec3::ZERO, radius, 32.).impulse_at(Vec3::X),
            Vec3::ZERO
        );
    }
}
