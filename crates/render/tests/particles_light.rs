#![expect(
    clippy::expect_used,
    reason = "graphics fixture failures abort the test"
)]
mod common;
use common::PresentedFrame;
use genos_render::{
    effects::{Emitter, GpuEffects},
    Renderer, World, PARTICLE_BOUNCE, PARTICLE_SORT, PARTICLE_TRANSPORT,
};
use genos_scene::{
    AmbientMode, Camera, Floor, HdrSettings, Light, ParticleQuality, Scene, Sky, Vec3,
};
use genos_window::{Lifecycle, Window};

#[test]
fn a_dense_cloud_receives_indirect_light_from_the_cone_field() {
    let mut owner = open();
    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 12.,
        half_z: 12.,
        color: [0.85; 3],
    });
    scene.sky = Some(Sky { color: [0.75; 3] });
    scene.hdr = HdrSettings::legacy_bytes();
    scene.lighting.ambient.mode = AmbientMode::Off;
    scene.lighting.cone.enabled = true;
    scene.lighting.sky = true;
    let mut world = World::from_scene(scene);
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 1.5, 0.), 0., -1.55);
    let mut stream = GpuEffects::new(8);
    stream.burst(
        Emitter {
            origin: [0., 0.25, -0.18],
            radius: [0.24; 3],
            opacity: [1.; 3],
            density: 32.,
            ..Default::default()
        },
        1,
        123,
    );
    stream.step(0.01);
    stream.present(&mut world);
    let mut center = |bounce: bool| {
        world.scene.lighting.cone.bounce = bounce;
        let mut ready_frames = 0;
        let start = std::time::Instant::now();
        while start.elapsed().as_secs() < 60 {
            let frame =
                PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera);
            if !bounce || owner.device.cone_field_fine() {
                ready_frames += 1;
                if ready_frames > 12 {
                    let p = usize::try_from(
                        (owner.device.height() / 2 * owner.device.width()
                            + owner.device.width() / 2)
                            * 4,
                    )
                    .expect("pixel");
                    return frame.pixels[p + 1];
                }
            }
        }
        panic!("cone field did not settle");
    };
    let on = center(true);
    let off = center(false);
    eprintln!("particle GI green channel {off} -> {on}");
    assert!(
        on > off.saturating_add(10),
        "indirect light did not reach the cloud (guard {PARTICLE_BOUNCE}): {off} -> {on}"
    );
}

fn open() -> Lifecycle<Renderer> {
    let mut window = Window::open_proof(128, 96).expect("window");
    let size = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, size.width, size.height).expect("renderer");
    Lifecycle::new(window, renderer, permit)
}

#[test]
fn overlapping_clouds_composite_in_depth_order_from_either_side() {
    let mut owner = open();
    let mut world = World::from_scene(Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 10.,
        half_z: 10.,
        color: [0.3; 3],
    }));
    world.scene.hdr = genos_scene::HdrSettings::legacy_bytes();
    let mut fx = GpuEffects::new(3);
    let mut camera = Camera::new(0., 2., 0.);
    for (z, color) in [(0.4, [1., 0., 0.]), (-0.4, [0., 0., 1.])] {
        fx.burst(
            Emitter {
                origin: [0., camera.position.y, z],
                color,
                emission: 1.,
                density: 10.,
                radius: [0.35; 3],
                ..Emitter::default()
            },
            1,
            414,
        );
    }
    fx.step(0.);
    fx.present(&mut world);
    for (z, yaw, near, far) in [(2., 0., 2, 0), (-2., std::f32::consts::PI, 0, 2)] {
        camera.set_pose(Vec3::new(0., camera.position.y, z), yaw, 0.);
        let pixels =
            PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera).pixels;
        let renderer = &owner.device;
        let center =
            usize::try_from((renderer.height() / 2 * renderer.width() + renderer.width() / 2) * 4)
                .expect("pixel");
        assert_eq!(renderer.effect_stats().visible, 2);
        assert!(
            pixels[center + near] > pixels[center + far].saturating_add(64),
            "the nearer cloud must dominate after turning the camera (guard {PARTICLE_SORT}): {:?}",
            &pixels[center..center + 3]
        );
    }
}

fn sunlit_floor() -> World {
    let mut scene = Scene::empty(Floor {
        position: Vec3::ZERO,
        half_x: 10.,
        half_z: 10.,
        color: [0.6; 3],
    });
    scene.hdr = HdrSettings::legacy_bytes();
    scene.lighting.ambient.mode = AmbientMode::Off;
    scene.lighting.sky = false;
    scene.lighting.cone.bounce = false;
    scene.push_light(Light {
        position: Vec3::ZERO,
        direction: Vec3::new(0., -1., 0.),
        color: [3.; 3],
    });
    World::from_scene(scene)
}

fn center_rgb(
    owner: &mut Lifecycle<Renderer>,
    world: &mut World,
    camera: &Camera,
    quality: ParticleQuality,
) -> [u8; 3] {
    world.scene.lighting.particle_quality = quality;
    let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, world, camera);
    let renderer = &owner.device;
    let center =
        usize::try_from((renderer.height() / 2 * renderer.width() + renderer.width() / 2) * 4)
            .expect("pixel");
    let [b, g, r] = frame.pixels[center..center + 3].try_into().expect("BGR");
    [r, g, b]
}

fn cloud() -> Emitter {
    Emitter {
        origin: [0., 2., 0.],
        radius: [0.8; 3],
        density: 4.,
        ..Emitter::default()
    }
}

#[test]
fn sunlight_scattered_inside_a_cloud_reaches_its_shaded_side() {
    use ParticleQuality::{High, Low, Medium, Ultra};
    let mut owner = open();
    let mut world = sunlit_floor();
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 2., 3.), 0., 0.);
    let mut fx = GpuEffects::new(8);
    fx.burst(cloud(), 1, 123);
    fx.step(0.);
    fx.present(&mut world);
    let [low, medium, high, ultra] = [Low, Medium, High, Ultra]
        .map(|quality| center_rgb(&mut owner, &mut world, &camera, quality)[1]);
    eprintln!("cloud green by quality: {low} {medium} {high} {ultra}");
    assert!(
        low > medium.saturating_add(5),
        "missing self-shadow (guard {PARTICLE_TRANSPORT})"
    );
    assert!(
        ultra > high.saturating_add(2),
        "missing multiple scattering (guard {PARTICLE_TRANSPORT})"
    );
}

#[test]
fn an_offscreen_cloud_shades_and_lights_the_floor_until_cleared() {
    use ParticleQuality::{High, Medium};
    let mut owner = open();
    let mut world = sunlit_floor();
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0., 0.15, 0.), 0., -1.55);
    let mut fx = GpuEffects::new(8);
    fx.present(&mut world);
    let mut floor = |quality| center_rgb(&mut owner, &mut world, &camera, quality);
    let clear = floor(High);
    let green = Emitter {
        // Leave a measurable transmitted component below the cloud.
        origin: [0., 1., 0.],
        density: 0.65,
        color: [0., 1., 0.],
        ..cloud()
    };
    fx.burst(green, 1, 123);
    fx.step(0.);
    let medium = floor(Medium);
    let shade = floor(High);
    fx.clear();
    fx.burst(
        Emitter {
            emission: 4.,
            ..green
        },
        1,
        123,
    );
    fx.step(0.);
    let glow = floor(High);
    fx.clear();
    let restored = floor(High);
    eprintln!("floor RGB: clear {clear:?}, medium {medium:?}, shade {shade:?}, glow {glow:?}, restored {restored:?}");
    assert!(
        medium[0].abs_diff(clear[0]) < 4,
        "Medium changed floor lighting"
    );
    assert!(
        clear[0] > shade[0].saturating_add(10),
        "missing shadow (guard {PARTICLE_TRANSPORT})"
    );
    assert!(
        shade[1] > shade[0].saturating_add(2),
        "missing scattered sunlight (guard {PARTICLE_TRANSPORT})"
    );
    assert!(
        glow[1] > shade[1].saturating_add(5),
        "missing particle emission (guard {PARTICLE_TRANSPORT})"
    );
    assert!(
        restored.iter().zip(clear).all(|(a, b)| a.abs_diff(b) < 4),
        "stale particle lighting"
    );

    // Static authored frames must retain the same offscreen caster as a live stream.
    genos_render::effects::present(
        &mut world,
        &[genos_render::effects::Particle {
            center: green.origin,
            radius: green.radius[0],
            color: green.color,
            opacity: 1.,
            density: green.density,
            emission: 0.,
            rotation: 0.,
            seed: 123,
        }],
    );
    let authored = center_rgb(&mut owner, &mut world, &camera, High);
    assert!(
        authored.iter().zip(shade).all(|(a, b)| a.abs_diff(b) < 4),
        "static caster {authored:?} differs from the live frame {shade:?}"
    );
}
