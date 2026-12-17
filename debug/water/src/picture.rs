use super::{controls::Controls, Mode, Options, Trial, DT};
use genos_math::{Mat4, Vec3};
use genos_physics::Shape;
use genos_physics_debug::scenes::box_hull;
use genos_render::{Bounds, DrawKind, Object, Renderer, WaterMotion, World};
use genos_window::{Lifecycle, Window};
use std::time::Instant;

fn models(trial: &Trial) -> Result<(World, usize), String> {
    let mut world = World::from_scene(trial.scene.clone());
    let first = world.objects.len();
    for (i, body) in trial.camera.physics.bodies[trial.hull..].iter().enumerate() {
        let Shape::Box { half_extents } = body.shape else {
            return Err("expected a box".into());
        };
        let second = trial.second == Some(i + trial.hull);
        world
            .objects
            .push(model(half_extents, i == 0 || second, second));
    }
    Ok((world, first))
}

pub(super) fn show(trial: &mut Trial, options: &mut Options) -> Result<(), String> {
    let (mut world, mut first) = models(trial)?;
    let mut controls = Controls::default();
    let playing = options.mode == Mode::Play;
    let (width, height) = if playing { (1152, 648) } else { (768, 432) };
    let mut window = Window::open_named(
        width,
        height,
        "genos-water",
        "Genos Water    W/S thrust    A/D steer    Esc close",
    )?;
    let frame = window.pump();
    let (device, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)?;
    let mut life = Lifecycle::new(window, device, permit);
    let mut last = Instant::now();
    let mut elapsed = 0.0;
    loop {
        let frame = life.window.pump();
        if frame.closing || (frame.escape && !options.screenshot) {
            return Ok(());
        }
        if frame.resized {
            life.device.resize(frame.width, frame.height)?;
        }
        let mut overlay = Vec::new();
        if playing && !frame.escape {
            controls.read(&life.window, &frame);
            if !controls.paused {
                elapsed += last.elapsed().as_secs_f32().min(0.1);
                let (thrust, turn) = controls.forces(options);
                while elapsed >= DT && options.steps.is_none_or(|max| trial.ticks < max) {
                    trial.tick(thrust, turn);
                    elapsed -= DT;
                }
            }
            if controls.panel(trial, options, &frame, &mut overlay) {
                *trial = Trial::new(options)?;
                (world, first) = models(trial)?;
                elapsed = 0.0;
            }
            last = Instant::now();
        }
        let done = frame.escape
            || options.mode != Mode::Play
            || options.steps.is_some_and(|max| trial.ticks >= max);
        world
            .scene
            .water
            .set_appearance(0, controls.appearance(trial, options))?;
        update(&mut world, first, trial, options);
        let image = life.device.draw_with_overlay(
            &world,
            &trial.camera,
            &overlay,
            done && options.screenshot,
            false,
        )?;
        if done {
            if options.screenshot {
                let pixels = image.ok_or("missing frame readback")?;
                let dir = std::path::Path::new(&world.scene.debug.out).join("water");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let base = dir.join(format!("{}-{}", options.scene, options.view));
                genos_debug::png::write_png(
                    &base.with_extension("png"),
                    life.device.width(),
                    life.device.height(),
                    &pixels,
                )?;
                std::fs::write(base.with_extension("json"), trial.metrics()?)
                    .map_err(|e| e.to_string())?;
                eprintln!("Saved {}", base.with_extension("png").display());
            }
            return Ok(());
        }
    }
}

fn update(world: &mut World, first: usize, trial: &mut Trial, options: &Options) {
    world.scene.water_seconds = trial.scene.water_seconds;
    world.scene.reflections.crest_foam = options.crest_foam;
    world.scene.reflections.caustics = if options.effects.caustics {
        genos_scene::Caustics::Image
    } else {
        genos_scene::Caustics::Off
    };
    world.scene.reflections.water_reflections = options.effects.reflections;
    trial.set_view(options);
    let camera = &mut trial.camera;
    let bodies = &camera.physics.bodies[trial.hull..];
    if options.wake {
        world.water_motions.clear();
        for id in [Some(trial.hull), trial.second].into_iter().flatten() {
            let body = &camera.physics.bodies[id];
            world.water_motions.push(WaterMotion {
                center: body.position,
                velocity: body.velocity,
                half_width: 1.0,
                half_height: 0.5,
            });
        }
    }
    for (object, body) in world.objects[first..].iter_mut().zip(bodies) {
        if let DrawKind::Mesh { pose, .. } = &mut object.kind {
            *pose =
                (Mat4::from_translation(body.position) * Mat4::from_quat(body.orientation)).cols;
            object.bounds.center = [body.position.x, body.position.y, body.position.z];
        }
    }
    if options.view == "follow" {
        let p = bodies[0].position;
        camera.position = p + Vec3::new(-5.0, 2.75, 5.8);
        (camera.yaw, camera.pitch) =
            genos_scene_lib::look_yaw_pitch([-5.0, 2.75, 5.8], [0.0, 0.4, 0.0]);
    }
}

fn model(half: Vec3, hull: bool, second: bool) -> Object {
    let mut vertices = Vec::new();
    let mut colors = Vec::new();
    let mut block = |center: Vec3, h: Vec3, color: [f32; 3]| {
        for vertex in box_hull(h).into_iter().flatten() {
            let p = center + vertex;
            vertices.push([p.x, p.y, p.z]);
            colors.push(color);
        }
    };
    let dark = [0.045, 0.085, 0.12];
    let stripe = if second {
        [0.1, 0.78, 0.84]
    } else {
        [0.95, 0.31, 0.04]
    };
    if hull {
        block(Vec3::ZERO, half, dark);
        block(Vec3::Y * 0.26, Vec3::new(2.01, 0.045, 1.01), stripe);
        block(
            Vec3::Y * 0.47,
            Vec3::new(2.02, 0.035, 1.02),
            [0.50, 0.59, 0.61],
        );
        for side in [-1.0, 1.0] {
            block(
                Vec3::new(0.0, 0.58, side * 0.975),
                Vec3::new(2.0, 0.08, 0.035),
                dark,
            );
            block(
                Vec3::new(-1.83, 0.62, side * 0.48),
                Vec3::new(0.19, 0.14, 0.18),
                dark,
            );
        }
        block(
            Vec3::new(1.1, 0.68, 0.0),
            Vec3::new(0.32, 0.18, 0.58),
            [0.78, 0.83, 0.81],
        );
        block(
            Vec3::new(1.1, 0.96, 0.0),
            Vec3::new(0.31, 0.1, 0.57),
            [0.07, 0.17, 0.23],
        );
        block(
            Vec3::new(1.1, 1.08, 0.0),
            Vec3::new(0.36, 0.04, 0.62),
            stripe,
        );
    } else {
        block(Vec3::ZERO, half, stripe);
        for x in [-0.21, 0.21] {
            block(
                Vec3::X * x,
                Vec3::new(0.025, half.y + 0.01, half.z + 0.01),
                dark,
            );
        }
    }
    Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds {
            center: [0.0; 3],
            half: [half.length() + 0.2; 3],
        },
        kind: DrawKind::Mesh {
            vertices,
            colors,
            pose: Mat4::IDENTITY.cols,
            color: dark,
            emission: [0.0; 3],
            surface: None,
            normals: vec![],
            texcoords: vec![],
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_surface_camera_tracks_the_wave_without_changing_replay() -> Result<(), String> {
        let mut options = Options {
            scene: "ocean".into(),
            ..Options::default()
        };
        let mut chase = Trial::new(&options)?;
        options.view = "surface".into();
        let mut eye = Trial::new(&options)?;
        let (mut world, first) = models(&eye)?;
        for height in [-0.01, 0.0, 0.01] {
            options.eye_height = height;
            for _ in 0..30 {
                chase.tick(4500.0, 120.0);
                eye.tick(4500.0, 120.0);
                update(&mut world, first, &mut eye, &options);
            }
            let p = eye.camera.position;
            let column = world
                .scene
                .water
                .sample(
                    genos_physics::WidePos::new(p.x.into(), p.y.into(), p.z.into()),
                    world.scene.water_seconds,
                )
                .ok_or("missing waves")?;
            assert!((column.immersion + height).abs() < 1.0e-5);
            assert_eq!(chase.metrics()?, eye.metrics()?);
        }
        Ok(())
    }
}
