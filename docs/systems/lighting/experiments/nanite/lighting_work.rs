use genos_render::{Renderer, World};
use genos_scene::{Camera, Floor, Light, LightingPreset, LightingSettings, Scene, Vec3, Wall};
use std::{fs, path::PathBuf, time::Instant};
fn main() -> Result<(), String> {
    let out = PathBuf::from(std::env::args().nth(1).ok_or("output")?);
    let asset = std::env::args().nth(2).ok_or("model")?;
    let mut renderer = Renderer::open_offscreen(1280, 720)?;
    let model =
        genos_load::load_gltf_file(std::path::Path::new(&asset)).map_err(|e| e.to_string())?;
    for night in [false, true] {
        let mut lights = vec![Light {
            position: Vec3::new(1.5, 2.5, -1.0),
            color: [3., 2., 1.],
            direction: Vec3::ZERO,
        }];
        if !night {
            lights.push(Light {
                position: Vec3::ZERO,
                color: [3., 2.9, 2.8],
                direction: Vec3::new(0.45, -1., 0.35),
            });
        }
        let mut scene = Scene::from_lists(
            Floor {
                position: Vec3::ZERO,
                half_x: 20.,
                half_z: 20.,
                color: [0.6; 3],
            },
            vec![Wall {
                position: Vec3::new(0., 0., 4.),
                half_x: 6.,
                half_z: 0.1,
                height: 3.,
                base: 0.,
                color: [0.7, 0.6, 0.5],
                absorption: 0.,
                reflectance: -1.,
                color_mix: -1.,
            }],
            vec![],
            lights,
        );
        scene.ceiling = None;
        scene.sky = None;
        scene.lighting = LightingSettings::preset(LightingPreset::High);
        scene.hdr = genos_scene::HdrSettings::legacy_bytes();
        let mut world = World::from_scene(scene);
        let start = Instant::now();
        world.add_landscape(&model);
        println!("IMPORT_US night={night} us={}", start.elapsed().as_micros());
        let mut cam = Camera::opening();
        cam.set_pose(Vec3::new(-3., 1.84, -4.), 2.498, -0.19);
        for frame in 0..220 {
            if frame == 150 {
                cam.set_pose(Vec3::new(-3., 1.84, -4.), -0.5, -0.19);
            }
            if frame == 160 {
                cam.set_pose(Vec3::new(-3., 1.84, -4.), 2.498, -0.19);
            }
            if let Some(bytes) = renderer.draw(&world, &cam, matches!(frame, 149 | 160 | 219))? {
                fs::write(out.join(format!("{night}-{frame}.bgra")), bytes)
                    .map_err(|e| e.to_string())?;
            }
            if let Some(log) = renderer.take_performance_samples() {
                print!("{log}");
            }
        }
    }
    Ok(())
}
