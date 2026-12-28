use super::World;

/// What the faces' sun shares depend on besides the field: each sun's
/// direction and whether it shines.
pub(super) fn cone_sun_key(scene: &genos_scene::Scene) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for i in 0..scene.light_len() {
        let light = scene.light(i);
        let d = light.direction;
        if d.x != 0.0 || d.y != 0.0 || d.z != 0.0 {
            [d.x.to_bits(), d.y.to_bits(), d.z.to_bits()].hash(&mut h);
            light.color.iter().any(|c| *c > 0.0).hash(&mut h);
        }
    }
    h.finish()
}

/// Point shadow rays are independent of sun direction and light colour.
pub(super) fn point_positions(world: &World) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let scene = &world.scene;
    for i in 0..scene.light_len() {
        if scene.spotlight(i).is_none() && !genos_scene::is_sun(scene.light(i)) {
            i.hash(&mut h);
            let p = scene.light_translation(i);
            [p.x, p.y, p.z].map(f32::to_bits).hash(&mut h);
            scene.light(i).color.map(f32::to_bits).hash(&mut h);
        }
    }
    h.finish()
}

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
    world.weather_light_key.hash(&mut h);
    settings.clouds.map(f32::to_bits).hash(&mut h);
    settings.atmosphere_per_km.to_bits().hash(&mut h);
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
    let rays = point_positions(&world);
    assert_ne!(point, cached);
    world.scene.light_mut(1).position = Vec3::Z;
    world.scene.light_mut(1).color = [0.; 3];
    assert!(world.scene.aim_spotlight(1, Vec3::Z, 25., 30.));
    assert_eq!(cached, key(&world));
    assert_eq!(rays, point_positions(&world));
    world.scene.light_mut(0).position = Vec3::Z;
    assert_ne!(rays, point_positions(&world));
    world.scene.light_mut(0).color = [0.; 3];
    assert_ne!(cached, key(&world));
}

#[test]
fn weather_changes_bounce_but_preserves_shadow_geometry() -> Result<(), String> {
    use genos_scene::{
        weather::{Column, WeatherGrid},
        Floor, Light, Scene, Vec3,
    };
    let floor = Floor {
        position: Vec3::ZERO,
        half_x: 10.,
        half_z: 10.,
        color: [1.; 3],
    };
    let sun = Light {
        position: Vec3::ZERO,
        direction: -Vec3::Y,
        color: [1.; 3],
    };
    let mut world = World::from_scene(Scene::from_lists(floor, vec![], vec![], vec![sun]));
    let key = |w: &World| cone_light_key(w, &w.scene.lighting);
    let geometry = |w: &World| (cone_sun_key(&w.scene), point_positions(w));
    let initial = (key(&world), geometry(&world));
    let column = Column::new(0., 12., 4., [0.; 2]);
    let grid = WeatherGrid::new([0.; 2], [1, 1], 512., vec![column])?;
    world.set_weather(Some(&grid))?;
    let clear = key(&world);
    world.set_weather(Some(&grid))?;
    assert_eq!(clear, key(&world));
    let mut cloud = Column::new(0., 12., 4., [0.; 2]);
    cloud.layers[4].liquid_g_kg = 0.2;
    let site = WeatherGrid::new([0.; 2], [2, 2], 256., vec![cloud; 4])?;
    world.set_nested_weather(&grid, [&site])?;
    assert_ne!(clear, key(&world));
    assert_eq!(initial.1, geometry(&world));
    world.set_weather(None)?;
    assert_eq!(initial.0, key(&world));
    Ok(())
}
