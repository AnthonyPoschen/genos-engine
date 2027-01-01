#![cfg_attr(test, expect(clippy::expect_used, reason = "a test aborts when a fixture fails"))]
#![cfg_attr(test, expect(clippy::as_conversions, reason = "pixel indices and counts in a measurement"))]
#![cfg_attr(test, expect(clippy::cast_precision_loss, reason = "pixel counts to means"))]

//! A moving lamp's shadow stays close to the still one.
//!
//! The lamp-map tiles of a lamp on the move are traced with fewer rays and,
//! past the frame's tile budget, at a coarser level
//! (`cone_cascades.moving_rays`, `cone_cascades.moving_near`). The lamp is
//! moved a step every frame past a box, as the editor's gizmo drags it, and
//! each frame is graded against the same lamp position parked and settled
//! (the converged still frame: the lamp map traced in full). Only the lamp's
//! direct light is drawn (no bounce, no sun), so the error is the shadow's.
//!
//! The grade is the mean absolute luma error, in display codes, over the
//! shadow's edge band in the reference, and over the part of it in the lower
//! half of the picture (the floor near the camera).
//!
//! `the_moving_lamp_sweep` is the measurement behind the default
//! (`cargo test --release -p genos-render --test cone_moving_shadow -- --ignored --nocapture`;
//! it writes the frames it grades to `genos-debug/shadow-drag/`).
//! `a_moving_lamp_keeps_its_near_shadow_edge` is the gate.

mod common;

use common::PresentedFrame;
use genos_render::{Renderer, World, CONE_DRAG_SHADOW};
use genos_scene::{Camera, Floor, Light, LightingPreset, LightingSettings, Scene, Shape, Solid, Vec3, Wall};
use genos_window::Window;

const WIDTH: u32 = 480;
const HEIGHT: u32 = 270;
/// Frames the lamp moves, and metres it moves each (3 m/s at 60 Hz).
const FRAMES: u32 = 12;
const STEP: f32 = 0.05;
const X0: f32 = -1.4;
/// Real time a parked lamp is drawn for before it is read: the tiles are
/// traced in full once it has stood still, and a finer one blends in over
/// 0.15 s (`CONE_MAP_FADE_MS`).
const SETTLE_SECONDS: f32 = 0.5;
const SETTLE_FRAMES: u32 = 4;
/// An edge pixel in the reference: the luma changes this much (codes) over
/// the two pixels about it, and the band is that dilated by `BAND` pixels.
const EDGE_CODES: f64 = 14.0;
const BAND: usize = 2;
/// A pixel is wrong when it is this many codes off.
const WRONG_CODES: f64 = 20.0;
const DUMP: &str = "genos-debug/shadow-drag";

#[derive(Clone, Copy, Debug)]
struct Case {
    label: &'static str,
    rays: u32,
    near: f32,
    tiles: u32,
}

fn open() -> (std::sync::MutexGuard<'static, ()>, genos_window::Lifecycle<Renderer>) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(WIDTH, HEIGHT).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height).expect("renderer");
    (guard, genos_window::Lifecycle::new(window, renderer, permit))
}

/// A floor, a back wall, a box and one lamp in front of it: the box's shadow
/// falls on the floor and the wall behind it, in view of the camera.
fn scene(case: &Case) -> Scene {
    let mut scene = Scene::from_lists(
        Floor { position: Vec3::ZERO, half_x: 5.0, half_z: 5.0, color: [0.8, 0.8, 0.8] },
        vec![Wall {
            position: Vec3::new(0.0, 0.0, -1.6),
            half_x: 3.0,
            half_z: 0.1,
            height: 2.5,
            base: 0.0,
            color: [0.8, 0.7, 0.6],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        vec![Solid {
            shape: Shape::Square,
            position: Vec3::new(0.0, 0.0, 0.0),
            size: 0.6,
            height: 1.0,
            color: [0.85, 0.2, 0.15],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        vec![Light { position: Vec3::new(X0, 1.7, 1.2), color: [3.0, 2.7, 2.4], direction: Vec3::ZERO }],
    );
    scene.ceiling = None;
    scene.sky = None;
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.bounce = false;
    lighting.cone.sun = false;
    lighting.cone.world_layer = false;
    lighting.cone.moving_rays = case.rays;
    lighting.cone.moving_near = case.near;
    lighting.cone.lamp_map_tiles = case.tiles;
    scene.lighting = lighting;
    scene.hdr = genos_scene::HdrSettings::legacy_bytes();
    scene
}

fn camera() -> Camera {
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0.2, 1.3, 2.9), 0.0, -0.3);
    camera
}

fn lamp_at(world: &mut World, frame: u32) {
    if let Some(lamp) = world.scene.light_at_mut(0) {
        lamp.position.x = X0 + STEP * frame as f32;
    }
}

fn draw(window: &mut Window, renderer: &mut Renderer, world: &World) -> Vec<u8> {
    PresentedFrame::from_draw(window, renderer, world, &camera()).pixels
}

/// Draw until the field with its fine levels is resident.
fn resident(window: &mut Window, renderer: &mut Renderer, world: &World) {
    for _ in 0..3000 {
        let _ = draw(window, renderer, world);
        let stats = renderer.cone_stats().expect("cone stats");
        if stats.first().is_some_and(|s| s.probes > 0) && renderer.cone_field_fine() {
            return;
        }
    }
    assert!(renderer.cone_field_fine(), "the cone field never became resident");
}

/// Draw the parked lamp until its tiles are all traced in full and blended in.
fn settle(window: &mut Window, renderer: &mut Renderer, world: &World) -> Vec<u8> {
    let started = std::time::Instant::now();
    let mut drawn = 0;
    loop {
        let pixels = draw(window, renderer, world);
        drawn += 1;
        if drawn >= SETTLE_FRAMES && started.elapsed().as_secs_f32() >= SETTLE_SECONDS {
            return pixels;
        }
    }
}

/// The converged still frame of the lamp at each step of the move.
fn reference() -> Vec<Vec<u8>> {
    let case = Case { label: "reference", rays: 21, near: 0.0, tiles: 1024 };
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut world = World::from_scene(scene(&case));
    resident(window, renderer, &world);
    (0..=FRAMES)
        .map(|frame| {
            lamp_at(&mut world, frame);
            settle(window, renderer, &world)
        })
        .collect()
}

struct Run {
    frames: Vec<Vec<u8>>,
    asked: [u32; 5],
    listed: [u32; 5],
}

/// The lamp parked and settled, then moved one step a frame.
fn moving(case: &Case) -> Run {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut world = World::from_scene(scene(case));
    resident(window, renderer, &world);
    lamp_at(&mut world, 0);
    let mut frames = vec![settle(window, renderer, &world)];
    let mut asked = [0u32; 5];
    let mut listed = [0u32; 5];
    for frame in 1..=FRAMES {
        lamp_at(&mut world, frame);
        frames.push(draw(window, renderer, &world));
        let [a, l] = renderer.cone_map_tiles().expect("map tiles");
        for level in 0..5 {
            asked[level] += a[level];
            listed[level] += l[level];
        }
    }
    Run { frames, asked, listed }
}

fn luma(pixels: &[u8]) -> Vec<f64> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| 0.0722 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.2126 * f64::from(p[2]))
        .collect()
}

/// Pixels of the shadow's edge in `still`, as a band, and the part of it in
/// the lower half of the picture.
fn band(still: &[f64]) -> (Vec<bool>, Vec<bool>) {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let at = |x: usize, y: usize| still[y.min(h - 1) * w + x.min(w - 1)];
    let mut wide = vec![false; still.len()];
    for y in 0..h {
        for x in 0..w {
            let grad = (at(x + 1, y) - at(x.saturating_sub(1), y)).abs()
                + (at(x, y + 1) - at(x, y.saturating_sub(1))).abs();
            if grad <= EDGE_CODES {
                continue;
            }
            for qy in y.saturating_sub(BAND)..=(y + BAND).min(h - 1) {
                for qx in x.saturating_sub(BAND)..=(x + BAND).min(w - 1) {
                    wide[qy * w + qx] = true;
                }
            }
        }
    }
    let near: Vec<bool> = wide.iter().enumerate().map(|(i, &on)| on && i / w >= h / 2).collect();
    (wide, near)
}

#[derive(Clone, Copy, Debug, Default)]
struct Grade {
    /// Mean abs luma error over the edge band, codes.
    edge: f64,
    /// Same, over the band in the lower half (near the camera).
    near: f64,
    /// Share of the near band that is wrong by `WRONG_CODES` or more.
    wrong: f64,
    /// Mean abs luma error over the whole picture.
    whole: f64,
    /// Frame-to-frame change of the error in the near band: how much the
    /// shadow pops against the still sequence's own change.
    pop: f64,
}

fn mean_over(mask: &[bool], a: &[f64], b: &[f64]) -> f64 {
    let (mut sum, mut n) = (0.0, 0.0);
    for ((&on, &x), &y) in mask.iter().zip(a).zip(b) {
        if on {
            sum += (x - y).abs();
            n += 1.0;
        }
    }
    if n > 0.0 { sum / n } else { 0.0 }
}

fn grade(frames: &[Vec<u8>], still: &[Vec<u8>]) -> Grade {
    let lumas: Vec<Vec<f64>> = frames.iter().map(|f| luma(f)).collect();
    let refs: Vec<Vec<f64>> = still.iter().map(|f| luma(f)).collect();
    let everywhere = vec![true; lumas[0].len()];
    let mut g = Grade::default();
    let mut counted = 0.0;
    let mut pops = 0.0;
    // Frame 0 is the parked lamp; the move is frames 1 on.
    for f in 1..lumas.len() {
        let (wide, near) = band(&refs[f]);
        g.edge += mean_over(&wide, &lumas[f], &refs[f]);
        g.near += mean_over(&near, &lumas[f], &refs[f]);
        g.whole += mean_over(&everywhere, &lumas[f], &refs[f]);
        let (mut bad, mut n) = (0.0, 0.0);
        let (mut pop, mut pn) = (0.0, 0.0);
        for i in 0..near.len() {
            if near[i] {
                n += 1.0;
                if (lumas[f][i] - refs[f][i]).abs() >= WRONG_CODES {
                    bad += 1.0;
                }
                let moved = (lumas[f][i] - lumas[f - 1][i]) - (refs[f][i] - refs[f - 1][i]);
                pop += moved.abs();
                pn += 1.0;
            }
        }
        g.wrong += if n > 0.0 { bad / n } else { 0.0 };
        pops += if pn > 0.0 { pop / pn } else { 0.0 };
        counted += 1.0;
    }
    g.edge /= counted;
    g.near /= counted;
    g.whole /= counted;
    g.wrong /= counted;
    g.pop = pops / counted;
    g
}

fn dump(label: &str, frames: &[Vec<u8>]) {
    std::fs::create_dir_all(DUMP).expect("dump dir");
    for (i, frame) in frames.iter().enumerate() {
        std::fs::write(format!("{DUMP}/{label}_{i:02}.bgra"), frame).expect("dump frame");
    }
    std::fs::write(format!("{DUMP}/size.txt"), format!("{WIDTH} {HEIGHT}\n")).expect("size");
}

fn report(case: &Case, run: &Run, g: &Grade) {
    eprintln!(
        "{:<14} rays {:>2} near {:>4.1} tiles {:>4} | edge {:>6.2} near {:>6.2} wrong {:>5.1}% whole {:>5.2} pop {:>6.2} | asked {:?} listed {:?}",
        case.label,
        case.rays,
        case.near,
        case.tiles,
        g.edge,
        g.near,
        g.wrong * 100.0,
        g.whole,
        g.pop,
        run.asked,
        run.listed
    );
}

/// The measurement behind the default: every ray count with the budget as it
/// is, and a budget too small for the scene with and without the near rule.
#[test]
#[ignore = "a measurement, not a gate: it writes the frames it grades"]
fn the_moving_lamp_sweep() {
    let still = reference();
    dump("still", &still);
    let mut cases = Vec::new();
    for (label, rays) in [("rays05", 5), ("rays09", 9), ("rays13", 13), ("rays17", 17), ("rays21", 21)] {
        cases.push(Case { label, rays, near: 8.0, tiles: 1024 });
    }
    cases.push(Case { label: "tight-far", rays: 21, near: 0.0, tiles: 24 });
    cases.push(Case { label: "tight-near", rays: 21, near: 8.0, tiles: 24 });
    cases.push(Case { label: "tight5-far", rays: 5, near: 0.0, tiles: 24 });
    cases.push(Case { label: "tight13-near", rays: 13, near: 8.0, tiles: 24 });
    for case in &cases {
        let started = std::time::Instant::now();
        let run = moving(case);
        let g = grade(&run.frames, &still);
        report(case, &run, &g);
        eprintln!("  ({:.1} s for {} frames)", started.elapsed().as_secs_f32(), FRAMES);
        dump(case.label, &run.frames);
    }
}

/// A lamp on the move keeps its shadow near the still one when the tile
/// budget is too small for the scene: the tiles near the camera are still
/// traced and traced in full, where the old rule (five rays, the budget
/// cutting every level alike) left the edge ragged and wide.
#[test]
fn a_moving_lamp_keeps_its_near_shadow_edge() {
    let still = reference();
    let kept = Case {
        label: "default",
        rays: genos_scene::MOVING_RAYS_DEFAULT,
        near: genos_scene::MOVING_NEAR_DEFAULT,
        tiles: 24,
    };
    let old = Case { label: "old", rays: genos_scene::MOVING_RAYS_MIN, near: 0.0, tiles: 24 };
    let kept_run = moving(&kept);
    let old_run = moving(&old);
    let kept_grade = grade(&kept_run.frames, &still);
    let old_grade = grade(&old_run.frames, &still);
    report(&kept, &kept_run, &kept_grade);
    report(&old, &old_run, &old_grade);
    assert!(kept_grade.near < 6.0, "the near edge is {:.2} codes off", kept_grade.near);
    assert!(kept_grade.wrong < 0.08, "{:.1}% of the near edge is wrong", kept_grade.wrong * 100.0);
    assert!(
        old_grade.near > 3.0 * kept_grade.near,
        "the measure sees no difference: old {:.2}, kept {:.2}",
        old_grade.near,
        kept_grade.near
    );
}

/// A gizmo drag often leaves an unchanged draw between updates. Every new
/// position then had to fade from the coarsest map, even with budget left.
#[test]
fn a_lamp_drag_after_a_pause_uses_the_current_shadow() {
    let case = Case { label: "drag", rays: 21, near: 0.0, tiles: 1024 };
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut world = World::from_scene(scene(&case));
    resident(window, renderer, &world);
    let _ = settle(window, renderer, &world);
    lamp_at(&mut world, FRAMES);
    let first = luma(&draw(window, renderer, &world));
    let parked = luma(&settle(window, renderer, &world));
    let (edge, _) = band(&parked);
    assert!(edge.iter().filter(|&&on| on).count() > 1000, "missing reference edge");
    let error = mean_over(&edge, &first, &parked);
    eprintln!("first frame after a pause: {error:.2} codes off the parked edge");
    assert!(error < 5.0, "the first shadow is {error:.2} codes off (guard {CONE_DRAG_SHADOW})");
}

#[test]
fn a_rolling_wheel_keeps_its_shadow_and_leaves_no_trail() {
    for sun in [true, false] {
        check_wheel_shadow(sun);
    }
    check_stacked_sun_shadow();
}

// The camera looks below these slabs. Only their shadows cross the floor.
// Move them together so the replacement field sees the whole stack in the
// sun path while the static geometry stays unchanged.
fn check_stacked_sun_shadow() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let slabs = [2.0, 2.6, 3.2, 3.8].map(|y| Solid {
        shape: Shape::Square,
        position: Vec3::new(4.5, y, 0.0),
        size: 1.6,
        height: 0.15,
        color: [0.6; 3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    });
    let mut ground = Scene::from_lists(
        Floor { position: Vec3::ZERO, half_x: 6., half_z: 6., color: [0.6; 3] },
        vec![],
        slabs.to_vec(),
        vec![Light {
            position: Vec3::new(0., 6., 0.),
            color: [3.; 3],
            direction: Vec3::new(0., -1., 0.),
        }],
    );
    ground.ceiling = None;
    ground.sky = None;
    ground.lighting = LightingSettings::preset(LightingPreset::High);
    ground.lighting.cone.sun = true;
    ground.lighting.cone.bounce = false;
    ground.hdr = genos_scene::HdrSettings::legacy_bytes();
    let mut world = World::from_scene(ground);
    resident(window, renderer, &world);
    let clear = luma(&draw(window, renderer, &world));
    for i in 0..4 {
        world.scene.solid_mut(i).position.x = 0.0;
    }
    resident(window, renderer, &world);
    let blocked = luma(&draw(window, renderer, &world));
    let shadow: Vec<_> = clear.iter().zip(&blocked).map(|(a, b)| a - b > 30.).collect();
    assert!(shadow.iter().filter(|&&on| on).count() > 150, "stack cast no floor shadow");
    for i in 0..4 {
        world.scene.solid_mut(i).position.x = 4.5;
    }
    let moved = luma(&draw(window, renderer, &world));
    let error = mean_over(&shadow, &clear, &moved);
    assert!(error < 2., "first frame after slabs moved left {error:.2} codes of shadow");
}

fn check_wheel_shadow(sun: bool) {
    use genos_render::{MovingOccluder, CONE_MOVING_OCCLUDERS};
    use genos_scene::Mat4;
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut ground = Scene::from_lists(
        Floor { position: Vec3::ZERO, half_x: 6., half_z: 6., color: [0.6; 3] },
        vec![],
        vec![],
        vec![Light {
            position: Vec3::new(0., 6., 0.),
            color: [3.; 3],
            direction: Vec3::new(0.25, -1., 0.15),
        }],
    );
    ground.ceiling = None;
    ground.lighting = LightingSettings::preset(LightingPreset::High);
    ground.sky = (!sun).then_some(genos_scene::Sky { color: [0.5; 3] });
    ground.lighting.cone.sun = sun;
    ground.lighting.cone.bounce = !sun;
    ground.hdr = genos_scene::HdrSettings::legacy_bytes();
    let mut world = World::from_scene(ground);
    resident(window, renderer, &world);
    let baseline = luma(&settle(window, renderer, &world));
    let wheel = |x, spin| MovingOccluder {
        pose: (Mat4::from_translation(Vec3::new(x, 0.47, 0.5))
            * Mat4::from_axis_angle(Vec3::X, spin)).cols,
        half: [0.16, 0.47, 0.47],
        cylinder: true,
    };
    world.moving_occluders.push(wheel(-0.7, 0.));
    let first = luma(&draw(window, renderer, &world));
    let contrast = if sun { 30. } else { 12. };
    let mask = |pic: &[f64]| -> Vec<bool> {
        baseline.iter().zip(pic).map(|(a, b)| a - b > contrast).collect()
    };
    let shadow = mask(&first);
    let area = shadow.iter().filter(|&&on| on).count();
    assert!(area > 150, "sun={sun}, only {area} shaded pixels (guard {CONE_MOVING_OCCLUDERS})");
    world.moving_occluders[0] = wheel(-0.7, std::f32::consts::FRAC_PI_4);
    let rolled = luma(&draw(window, renderer, &world));
    assert!(mean_over(&shadow, &first, &rolled) < 2., "tread rotation changed the shadow");
    world.moving_occluders[0] = wheel(0.7, 0.);
    let moved = luma(&draw(window, renderer, &world));
    assert!(mean_over(&shadow, &baseline, &moved) < 2., "stale contact shadow");
    let next = mask(&moved);
    assert!(next.iter().filter(|&&on| on).count() > 150, "new contact missing");
    world.moving_occluders.clear();
    let cleared = luma(&draw(window, renderer, &world));
    assert!(mean_over(&next, &baseline, &cleared) < 2., "removed wheel still casts a shadow");
}
