use super::World;

/// Only changes to cached lighting should flush the field.
pub(super) fn cone_light_key(world: &World, settings: &genos_scene::LightingSettings) -> u64 {
    let scene = &world.scene;
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    scene.light_len().hash(&mut h);
    for i in 0..scene.light_len() {
        let light = scene.light(i);
        // Moving beams are evaluated at resolve and never enter the bounce field.
        if scene.spotlight(i).is_some() {
            i.hash(&mut h);
            continue;
        }
        [
            light.position.x.to_bits(),
            light.position.y.to_bits(),
            light.position.z.to_bits(),
            light.direction.x.to_bits(),
            light.direction.y.to_bits(),
            light.direction.z.to_bits(),
            light.color[0].to_bits(),
            light.color[1].to_bits(),
            light.color[2].to_bits(),
        ]
        .hash(&mut h);
    }
    scene
        .sky
        .as_ref()
        .map(|s| s.color.map(f32::to_bits))
        .hash(&mut h);
    (world.terrain_horizon_m > 0.0).hash(&mut h);
    settings.ambient.ground.map(f32::to_bits).hash(&mut h);
    settings.sky_ambient_scale().map(f32::to_bits).hash(&mut h);
    [
        settings.sky,
        settings.cone.direct_lamps,
        settings.cone.sun,
        settings.cone.bounce,
    ]
    .hash(&mut h);
    h.finish()
}

#[test]
fn moving_spotlight_preserves_cached_lamps() {
    use genos_scene::{Floor, Light, Scene, Vec3};
    let floor = Floor {
        position: Vec3::ZERO,
        half_x: 10.,
        half_z: 10.,
        color: [1.; 3],
    };
    let lamp = Light {
        position: Vec3::Y,
        direction: Vec3::ZERO,
        color: [1.; 3],
    };
    let mut world = World::from_scene(Scene::from_lists(floor, vec![], vec![], vec![lamp; 2]));
    let key = |w: &World| cone_light_key(w, &w.scene.lighting);
    let point = key(&world);
    assert!(world.scene.aim_spotlight(1, Vec3::X, 20., 45.));
    let cached = key(&world);
    assert_ne!(point, cached);
    world.scene.light_mut(1).position = Vec3::Z;
    world.scene.light_mut(1).color = [0.; 3];
    assert!(world.scene.aim_spotlight(1, Vec3::Z, 25., 30.));
    assert_eq!(cached, key(&world));
    world.scene.light_mut(0).color = [0.; 3];
    assert_ne!(cached, key(&world));
}
