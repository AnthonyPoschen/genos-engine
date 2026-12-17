//! Load the scene traced by the cascade reference.
use super::{normalize, GltfWalls, Options};
use genos_render::{identity_pose, GltfSurface};
use genos_scene::{Floor, Light, Scene, Sky, Vec3};
use genos_scene_lib::Kind;
use genos_stress::building::{Layout, LightMix};
use genos_stress::stage::{Scale, Stage};

/// The scene to trace: its lamps and sky, and its surfaces.
pub(super) fn load_scene(
    root: &std::path::Path,
    entry: &genos_scene_lib::Entry,
    o: &Options,
) -> Result<(Scene, Option<GltfWalls>), String> {
    match &entry.kind {
        Kind::Stress(spec) => {
            let layout = Layout::parse(&spec.layout)
                .ok_or_else(|| format!("unknown layout {}", spec.layout))?;
            let mut stage = Stage::new(
                Scale::parse(&spec.scale)?,
                1,
                LightMix {
                    count: o.lamps.unwrap_or(spec.lights),
                    dynamic_pct: spec.dynamic,
                    layout,
                },
                1.0,
                spec.time,
                120.0,
            );
            stage.sun_frozen = spec.freeze_sun;
            stage.boxes_still = spec.still_boxes;
            stage.lamps_still = spec.still_lamps;
            stage.sky_on = spec.sky;
            stage.apply();
            Ok((stage.world.scene.clone(), None))
        }
        Kind::Terrain { .. } => Err("the cascade reference does not trace streamed terrain".into()),
        Kind::Gltf {
            path,
            sun,
            sky,
            lamps,
        } => {
            let full = root.join(path);
            let model = genos_load::load_gltf_file(&full)
                .map_err(|e| format!("{}: {e}", full.display()))?;
            // The analytic floor is not part of the model: park it far away, as
            // the scene program does.
            let mut scene = Scene::from_lists(
                Floor {
                    position: Vec3::new(1000.0, 0.0, 0.0),
                    half_x: 0.01,
                    half_z: 0.01,
                    color: [0.2, 0.2, 0.2],
                },
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
            scene.ceiling = None;
            scene.sky = sky.map(|color| Sky { color });
            if let Some(sun) = sun {
                let d = normalize(sun.direction);
                scene.push_light(Light {
                    position: Vec3::new(0.0, 7.0, 0.0),
                    color: sun.color,
                    direction: Vec3::new(d[0], d[1], d[2]),
                });
            }
            for lamp in lamps {
                scene.push_light(Light {
                    position: Vec3::new(lamp.position[0], lamp.position[1], lamp.position[2]),
                    color: lamp.color,
                    direction: Vec3::ZERO,
                });
            }
            Ok((
                scene,
                Some(GltfWalls(GltfSurface::from_gltf(&model, &identity_pose()))),
            ))
        }
        Kind::Rhai { .. } | Kind::Mesh { .. } => Err(format!(
            "{} is neither a `kind stress` nor a `kind gltf` scene",
            entry.name
        )),
    }
}
