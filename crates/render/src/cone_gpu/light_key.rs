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

/// The stored point contribution includes colour and is independent of daylight.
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

#[derive(Default)]
pub(super) struct SunStep {
    previous: Option<BounceSun>,
    pub(super) small: bool,
}

struct BounceSun {
    phase: u32,
    inputs: u64,
    direction: genos_scene::Vec3,
    air: f32,
}

/// Only changes to cached lighting should flush the field. Direct shadow
/// rays and the faces' sun shares still see every change of direction.
pub(super) fn cone_light_key(
    world: &World,
    settings: &genos_scene::LightingSettings,
    step: &mut SunStep,
) -> u64 {
    let scene = &world.scene;
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut sun = None;
    for i in 0..scene.light_len() {
        let light = scene.light(i);
        // The direct beam and its first bounce are solved independently.
        if scene.spotlight(i).is_some() {
            continue;
        }
        i.hash(&mut h);
        let mut direction = light.direction;
        if world.weather.is_some() && sun.is_none() && genos_scene::is_sun(light) {
            let unit = direction.normalize();
            // Near the horizon even a small turn can move a shadow far.
            if unit.y < -0.2 {
                i.hash(&mut h);
                sun = Some(unit);
                direction = genos_scene::Vec3::ZERO;
            }
        }
        let place = scene.light_translation(i);
        [
            place.x.to_bits(),
            place.y.to_bits(),
            place.z.to_bits(),
            direction.x.to_bits(),
            direction.y.to_bits(),
            direction.z.to_bits(),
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
    world.weather_bounce_key.hash(&mut h);
    let phase = world.cloud_bounce_step();
    settings.clouds.map(f32::to_bits).hash(&mut h);
    settings.sky_ambient_scale().map(f32::to_bits).hash(&mut h);
    [
        settings.sky,
        settings.cone.direct_lamps,
        settings.cone.sun,
        settings.cone.bounce,
    ]
    .hash(&mut h);
    step.small = false;
    if let Some(direction) = sun {
        let inputs = h.finish();
        let air = settings.atmosphere_per_km;
        // Slow frames can skip cloud steps. A different weather grid, lamp
        // or sky color still requires an immediate update.
        if let Some(old) = &step.previous {
            let distance = (old.direction - direction).length_squared();
            // Local humidity changes the air along a moving view. Allow
            // the same gradual update as daylight only for a small optical
            // depth change. A switch to or from vacuum is a full refresh.
            let drift = (air - old.air).abs();
            // At one kilometre this bounds the change in transmission
            // to one part per thousand.
            const MAX_AIR_STEP: f32 = 0.001;
            let gradual = air == old.air || (air > 0. && old.air > 0. && drift <= MAX_AIR_STEP);
            step.small = inputs == old.inputs && gradual
                && phase >= old.phase
                && (phase > old.phase || distance > 0. || drift > 0.)
                && distance < 0.12_f32.to_radians().powi(2);
        }
        step.previous = Some(BounceSun {
            phase,
            inputs,
            direction,
            air,
        });
        [
            direction.x.to_bits(),
            direction.y.to_bits(),
            direction.z.to_bits(),
        ]
        .hash(&mut h);
    } else {
        step.previous = None;
    }
    settings.atmosphere_per_km.to_bits().hash(&mut h);
    phase.hash(&mut h);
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
    let key = |w: &World| cone_light_key(w, &w.scene.lighting, &mut SunStep::default());
    let point = key(&world);
    assert!(world.scene.aim_spotlight(1, Vec3::X, 20., 45.));
    let cached = key(&world);
    let rays = point_positions(&world);
    assert_ne!(point, cached);
    world.scene.light_mut(1).position = Vec3::Z;
    world.scene.light_mut(1).color = [0.; 3];
    assert!(world.scene.aim_spotlight(1, Vec3::Z, 25., 30.));
    assert_eq!(cached, key(&world));
    world.scene.remove_light(1);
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
    let key = |w: &World| cone_light_key(w, &w.scene.lighting, &mut SunStep::default());
    let geometry = |w: &World| (cone_sun_key(&w.scene), point_positions(w));
    let initial = (key(&world), geometry(&world));
    let column = Column::new(0., 12., 4., [0.; 2]);
    let grid = WeatherGrid::new([0.; 2], [1, 1], 512., vec![column])?;
    world.set_weather(Some(&grid))?;
    let clear = key(&world);
    let presented = world.weather_light_key;
    use genos_scene::weather::RunoffPatch;
    let mut patch = RunoffPatch {
        origin: [0.; 2],
        cells: vec![None; RunoffPatch::SIDE.pow(2)],
    };
    for x in [0., 64.] {
        patch.origin[0] = x;
        world.set_weather_with_runoff(&grid, [], Some(&patch))?;
        assert_ne!(presented, world.weather_light_key);
        assert_eq!(clear, key(&world));
    }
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
    let mut step = SunStep::default();
    let mut sample = |w: &World| {
        let key = cone_light_key(w, &w.scene.lighting, &mut step);
        (key, step.small)
    };
    world.set_weather(Some(&grid))?;
    world.set_cloud_phase(0, 0.);
    sample(&world);
    let bank = WeatherGrid::new([0.; 2], [1, 1], 512., vec![cloud])?;
    world.set_weather(Some(&bank))?;
    world.set_cloud_phase(1, 0.);
    let (start, change) = sample(&world);
    assert!(!change);
    world.set_cloud_phase(1, 1. / 32.);
    let (moved, change) = sample(&world);
    assert_ne!(start, moved);
    assert!(change);
    world.set_cloud_phase(1, 3. / 32.);
    assert!(sample(&world).1);
    world.set_cloud_phase(1, 0.);
    assert!(!sample(&world).1);
    Ok(())
}

#[test]
fn spread_only_small_solar_turns_in_stable_weather() -> Result<(), String> {
    use genos_scene::{
        sun_direction,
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
    let lamp = Light {
        position: Vec3::Y,
        direction: Vec3::ZERO,
        color: [1.; 3],
    };
    let mut world = World::from_scene(Scene::from_lists(floor, vec![], vec![], vec![sun, lamp]));
    let mut step = SunStep::default();
    let mut sample = |w: &mut World, elevation| {
        w.scene.light_mut(0).direction = sun_direction(225., elevation, 1.);
        let _ = cone_light_key(w, &w.scene.lighting, &mut step);
        step.small
    };
    assert!(!sample(&mut world, 30.));
    assert!(!sample(&mut world, 30.025));
    let field = |water| {
        let mut column = Column::new(0., 12., 4., [0.; 2]);
        column.layers[4].liquid_g_kg = water;
        WeatherGrid::new([0.; 2], [1, 1], 512., vec![column])
    };
    world.set_weather(Some(&field(0.)?))?;
    assert!(!sample(&mut world, 30.05));
    assert!(sample(&mut world, 30.075));
    assert!(!sample(&mut world, 30.075));
    world.scene.lighting.atmosphere_per_km = 0.1;
    sample(&mut world, 30.075);
    world.scene.lighting.atmosphere_per_km = 0.1002;
    assert!(sample(&mut world, 30.075));
    world.scene.lighting.atmosphere_per_km = 0.3;
    assert!(!sample(&mut world, 30.075));
    world.scene.lighting.atmosphere_per_km = 0.3001;
    world.set_weather(Some(&field(0.2)?))?;
    assert!(!sample(&mut world, 30.1));
    world.scene.light_mut(0).color = [2.; 3];
    assert!(!sample(&mut world, 30.125));
    assert!(sample(&mut world, 30.15));
    // A gradual daylight change on the same frame must never defer a lamp.
    world.scene.light_mut(1).position = Vec3::X;
    assert!(!sample(&mut world, 30.16));
    world.scene.light_mut(1).color = [0.; 3];
    assert!(!sample(&mut world, 30.17));
    assert!(!sample(&mut world, 32.));
    assert!(!sample(&mut world, 5.));
    assert!(!sample(&mut world, 5.025));
    Ok(())
}
