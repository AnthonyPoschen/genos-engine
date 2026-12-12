//! The scene runner's common stage for a workspace or a spawned native mesh.
use crate::{point_light, sun_light, MESH_FILL_LIGHTS, MESH_GROUND_COLOR};
use genos_scene::{
    DebugSettings, EventLoopSettings, Floor, FogSettings, FpsCounterSettings, MenuSettings, ParticleSettings, ReflectionSettings, Scene,
    Sky, Vec3,
};
use genos_scene_lib::{Lamp, Sun};

pub(crate) fn mesh_stage(min: [f32; 3], max: [f32; 3], reach: f32, sun: Option<&Sun>, sky: Option<[f32; 3]>, lamps: &[Lamp]) -> Scene {
    let mut scene = {
        let mut __scene = Scene::from_lists(
            Floor {
                position: Vec3::new(f32::midpoint(min[0], max[0]), 0.0, f32::midpoint(min[2], max[2])),
                half_x: reach,
                half_z: reach,
                color: MESH_GROUND_COLOR,
            },
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        __scene.ceiling = None;
        __scene.sky = sky.map(|color| Sky { color });
        __scene.lighting = genos_scene::LightingSettings::default();
        __scene.debug = DebugSettings::default();
        __scene.fps_counter = FpsCounterSettings::default();
        __scene.event_loop = EventLoopSettings::default();
        __scene.reflections = ReflectionSettings::default();
        __scene.hdr = genos_scene::HdrSettings::legacy_bytes();
        __scene.fog = FogSettings::default();
        __scene.particles = ParticleSettings::default();
        __scene.menu = MenuSettings::default();
        __scene
    };
    if let Some(sun) = sun {
        scene.push_light(sun_light(sun));
        // The web viewer lights a mesh with a key light and two weaker ones
        // from the other sides, so no face is black. The scene's sun is the
        // key; these are the other two, at the web viewer's strengths.
        for (direction, share) in MESH_FILL_LIGHTS {
            scene.push_light(sun_light(&Sun {
                direction,
                color: sun.color.map(|channel| channel * share),
            }));
        }
    }
    for lamp in lamps {
        scene.push_light(point_light(lamp));
    }
    scene
}
