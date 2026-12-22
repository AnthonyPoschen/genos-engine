#![expect(
    clippy::expect_used,
    reason = "graphics fixture failures abort the test"
)]
mod common;
use common::PresentedFrame;
use genos_render::{
    effects::{Emitter, GpuEffects},
    Renderer, World,
};
use genos_scene::{AmbientMode, Camera, Floor, HdrSettings, Scene, Sky, Vec3};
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
        "indirect light did not reach the cloud: {off} -> {on}"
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
            "the nearer cloud must dominate after turning the camera: {:?}",
            &pixels[center..center + 3]
        );
    }
}
