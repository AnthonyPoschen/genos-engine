#![expect(clippy::expect_used, reason = "a test aborts when a fixture fails")]
#![expect(
    clippy::cast_precision_loss,
    reason = "picture means divide by the readback length"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "ROI bounds come from the proof window size"
)]
#![expect(
    clippy::cast_sign_loss,
    reason = "ROI bounds come from the proof window size"
)]

//! Heat haze on the HDR picture. An empty source list leaves the frame unchanged.
//! A cone in front of a striped wall shifts pixels. A wall inside the cone stays sharp.
//! lavapipe times are not a score.

use genos_render::{HeatSource, Renderer, World};
use genos_scene::{
    Camera, ExposureMode, Floor, HdrSettings, LightingPreset, LightingSettings, Scene, Vec3, Wall,
};
use genos_window::{Lifecycle, Window};

fn open() -> Lifecycle<Renderer> {
    let mut window = Window::open_proof(96, 96).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height).expect("renderer");
    Lifecycle::new(window, renderer, permit)
}

fn stripe(x: f32, z: f32, bright: bool, half_x: f32) -> Wall {
    Wall {
        position: Vec3::new(x, 0.0, z),
        half_x,
        half_z: 0.1,
        height: 4.0,
        base: 0.0,
        color: if bright {
            [0.95, 0.95, 0.92]
        } else {
            [0.04, 0.04, 0.05]
        },
        absorption: 0.0,
        reflectance: 0.8,
        color_mix: 1.0,
    }
}

fn world() -> World {
    striped_world(-4.0, 0.11)
}

fn striped_world(z: f32, half_x: f32) -> World {
    let mut walls = Vec::new();
    for index in -16..=16 {
        walls.push(stripe(index as f32 * 0.24, z, index % 2 == 0, half_x));
    }
    let mut scene = Scene::from_lists(
        Floor {
            position: Vec3::new(0.0, 0.0, 0.0),
            half_x: 8.0,
            half_z: 8.0,
            color: [0.15, 0.15, 0.15],
        },
        walls,
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = None;
    scene.lighting = LightingSettings::preset(LightingPreset::Fallback);
    let mut hdr = HdrSettings::for_preset(LightingPreset::Low);
    hdr.exposure_mode = ExposureMode::Fixed;
    hdr.ev100 = -2.0;
    hdr.bloom = false;
    hdr.legacy_bytes = false;
    scene.hdr = hdr;
    World::from_scene(scene)
}

fn draw(life: &mut Lifecycle<Renderer>, world: &World, camera: &Camera) -> Vec<u8> {
    let _ = life.window.pump();
    life.device
        .draw(world, camera, true)
        .expect("draw")
        .expect("readback")
}

fn mean_abs(left: &[u8], right: &[u8]) -> f32 {
    let mut sum = 0.0;
    let mut count = 0.0;
    for (a, b) in left.iter().zip(right) {
        sum += f32::from(a.abs_diff(*b));
        count += 1.0;
    }
    if count == 0.0 {
        0.0
    } else {
        sum / count
    }
}

fn roi_mean(left: &[u8], right: &[u8], width: u32, x0: u32, y0: u32, x1: u32, y1: u32) -> f32 {
    let mut sum = 0.0;
    let mut count = 0.0;
    for y in y0..y1 {
        for x in x0..x1 {
            let at = ((y * width + x) * 4) as usize;
            for channel in 0..3 {
                sum += f32::from(left[at + channel].abs_diff(right[at + channel]));
                count += 1.0;
            }
        }
    }
    if count == 0.0 {
        0.0
    } else {
        sum / count
    }
}

fn cone() -> HeatSource {
    HeatSource {
        origin: [0.0, 1.7, -1.6],
        direction: [0.0, 0.0, -1.0],
        radius: 0.45,
        length: 1.8,
        strength: 2.0,
    }
}

#[test]
fn empty_sources_leave_the_picture_and_a_cone_warps_the_wall() {
    let mut life = open();
    let camera = Camera::new(0.0, 0.0, 0.0);
    let mut world = world();
    let width = life.device.width();
    let height = life.device.height();
    for _ in 0..36 {
        let _ = draw(&mut life, &world, &camera);
    }
    let cold = draw(&mut life, &world, &camera);
    let cold_next = draw(&mut life, &world, &camera);
    assert_eq!(life.device.heat_stats().dispatches, 0);
    let cold_drift = mean_abs(&cold, &cold_next);

    world.heat.push(cone());
    let _ = draw(&mut life, &world, &camera);
    let warped = draw(&mut life, &world, &camera);
    let stats = life.device.heat_stats();
    assert_eq!(stats.sources, 1);
    assert_eq!(stats.dispatches, 1);
    let warp_delta = mean_abs(&cold_next, &warped);
    let center = roi_mean(
        &cold_next,
        &warped,
        width,
        width / 2 - 12,
        height / 2 - 12,
        width / 2 + 12,
        height / 2 + 12,
    );
    let corner = roi_mean(&cold_next, &warped, width, 0, 0, 12, 12);
    assert!(
        warp_delta > cold_drift * 3.0 && warp_delta > 0.4,
        "cone left the striped wall unchanged: warp {warp_delta} cold drift {cold_drift}"
    );
    assert!(
        center > corner * 2.0 && center > 0.6,
        "warp missed the cone: center {center} corner {corner}"
    );

    world.scene.heat.enabled = false;
    let _ = draw(&mut life, &world, &camera);
    let restored = draw(&mut life, &world, &camera);
    let restored_next = draw(&mut life, &world, &camera);
    assert_eq!(life.device.heat_stats().dispatches, 0);
    let restore_drift = mean_abs(&restored, &restored_next);
    let undo = mean_abs(&warped, &restored);
    assert!(
        undo > warp_delta * 0.5 && restore_drift < warp_delta * 0.5,
        "disabled heat stayed warped: undo {undo} restore drift {restore_drift} warp {warp_delta}"
    );
}

#[test]
fn a_striped_wall_inside_the_cone_stays_sharp() {
    let mut life = open();
    let camera = Camera::new(0.0, 0.0, 0.0);
    let mut world = striped_world(-2.0, 0.12);
    let width = life.device.width();
    let height = life.device.height();
    for _ in 0..36 {
        let _ = draw(&mut life, &world, &camera);
    }
    let cold = draw(&mut life, &world, &camera);
    let cold_next = draw(&mut life, &world, &camera);
    let cold_drift = mean_abs(&cold, &cold_next);

    world.heat.push(cone());
    world.scene.heat.enabled = false;
    let _ = draw(&mut life, &world, &camera);
    let sharp = draw(&mut life, &world, &camera);
    let sharp_next = draw(&mut life, &world, &camera);
    let sharp_drift = roi_mean(
        &sharp,
        &sharp_next,
        width,
        width / 2 - 12,
        height / 2 - 12,
        width / 2 + 12,
        height / 2 + 12,
    );

    world.scene.heat.enabled = true;
    let _ = draw(&mut life, &world, &camera);
    let hot = draw(&mut life, &world, &camera);
    let stats = life.device.heat_stats();
    assert_eq!(stats.sources, 1);
    assert_eq!(stats.dispatches, 1);
    let warp_delta = mean_abs(&sharp_next, &hot);
    let center = roi_mean(
        &sharp_next,
        &hot,
        width,
        width / 2 - 12,
        height / 2 - 12,
        width / 2 + 12,
        height / 2 + 12,
    );
    assert!(
        warp_delta <= cold_drift * 3.0 + 0.2 && center <= sharp_drift * 3.0 + 0.2,
        "near wall warped: warp {warp_delta} center {center} cold drift {cold_drift} sharp drift {sharp_drift}"
    );
}
