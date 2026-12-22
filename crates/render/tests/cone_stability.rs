#![cfg_attr(test, expect(clippy::expect_used, reason = "a test aborts when a fixture fails"))]

//! The cone-traced cascades are stable: nothing is dropped, the presented
//! frame comes back bit for bit after the camera turns away and back, and a
//! probe's seat does not move with a turn of the head
//! (`docs/systems/lighting/cone-traced-cascades-plan.md`, section 18).
//! A lamp's light follows it in the frame it moves.
//! `scripts/ci-gate-knockout.sh` knocks out `cone_table_cap`,
//! `cone_face_sight`, `cone_wall_visibility`, `cone_corner_bounce`, `cone_fold_shadow`, `cone_contact_shadow`, `cone_lamp_edge`, `cone_lamp_corner`, `cone_lamp_outline`, `cone_world_lamp_detail`, `cone_grazing_lamp`, `cone_field_seat`, `cone_first_frame`, `cone_lamp_follow`, `cone_clip_stable` and `cone_world_fade` and these go red.

mod common;

use common::PresentedFrame;
use genos_render::{Renderer, World, CONE_CLIP_STABLE, CONE_CONTACT_SHADOW, CONE_CORNER_BOUNCE, CONE_FACE_SIGHT, CONE_FIELD_SEAT, CONE_FIRST_FRAME, CONE_FOLD_SHADOW, CONE_GRAZING_LAMP, CONE_LAMP_CORNER, CONE_LAMP_EDGE, CONE_LAMP_FOLLOW, CONE_LAMP_OUTLINE, CONE_TABLE_CAP, CONE_WALL_VISIBILITY, CONE_WORLD_FADE, CONE_WORLD_LAMP_DETAIL};
use genos_scene::{Camera, Floor, LightingPreset, LightingSettings, Light, Scene, Vec3, Wall};
use genos_window::Window;

/// Frames drawn at a pose before it is read, and the least real time they
/// take: the bounce keeps a short history that steps by frame time
/// (`cone_gpu.rs` `CONE_BOUNCE_SECONDS`), so a count of fast frames alone left
/// the light still arriving when the frame was read.
const SETTLE: u32 = 3;
const SETTLE_SECONDS: f32 = 2.0;
/// A seat that moves more than this has moved (metres).
const SEAT_HELD: f32 = 0.001;

fn open() -> (std::sync::MutexGuard<'static, ()>, genos_window::Lifecycle<Renderer>) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(320, 180).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height).expect("renderer");
    (guard, genos_window::Lifecycle::new(window, renderer, permit))
}

/// A floor, a wall and one lamp, in cone mode, with exposure fixed so a turn
/// does not move it.
fn scene() -> Scene {
    let mut scene = Scene::from_lists(
        Floor { position: Vec3::ZERO, half_x: 4.0, half_z: 4.0, color: [0.8, 0.8, 0.8] },
        vec![Wall {
            position: Vec3::new(0.0, 0.0, -1.0),
            half_x: 2.0,
            half_z: 0.1,
            height: 2.0,
            base: 0.0,
            color: [0.8, 0.7, 0.6],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        }],
        Vec::new(),
        vec![Light { position: Vec3::new(0.5, 1.5, 0.5), color: [1.0, 0.9, 0.8], direction: Vec3::ZERO }],
    );
    scene.ceiling = None;
    scene.sky = None;
    let mut lighting = LightingSettings::preset(LightingPreset::Fallback);
    lighting.cone.enabled = true;
    scene.lighting = lighting;
    scene.hdr = genos_scene::HdrSettings::legacy_bytes();
    scene
}

fn camera(yaw: f32) -> Camera {
    let mut camera = Camera::opening();
    camera.set_pose(Vec3::new(0.0, 1.4, 3.0), yaw, -0.25);
    camera
}

#[test]
fn the_lamp_lights_the_wall_on_the_first_presented_frame() {
    let (_gpu, mut owner) = open();
    let mut wall = scene();
    wall.floor.color = [0.0; 3];
    let world = World::from_scene(wall);
    let frame = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &camera(0.0));
    let luma = frame.luma();
    let lit = luma.iter().filter(|&&value| value > 16.0).count();
    eprintln!("first frame: {lit} of {} pixels lit", luma.len());
    assert!(
        lit > luma.len() / 10,
        "only {lit} pixels lit by the lamp on the first frame (guard {CONE_FIRST_FRAME})"
    );
}

fn draw(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) -> PresentedFrame {
    let mut frame = None;
    let started = std::time::Instant::now();
    let mut drawn = 0;
    while drawn < SETTLE || started.elapsed().as_secs_f32() < SETTLE_SECONDS {
        frame = Some(PresentedFrame::from_draw(window, renderer, world, camera));
        drawn += 1;
    }
    frame.expect("a frame")
}

/// Draw until the field with its fine levels is built and uploaded and the
/// cascades have run (a world's first field holds the coarse levels alone).
fn resident(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) {
    // The field builds on a thread; frames keep drawing meanwhile.
    let mut ready = false;
    for _ in 0..3000 {
        let _ = PresentedFrame::from_draw(window, renderer, world, camera);
        let stats = renderer.cone_stats().expect("cone stats");
        if stats.first().is_some_and(|s| s.probes > 0) && renderer.cone_field_fine() {
            ready = true;
            break;
        }
    }
    assert!(ready, "the cone field never became resident");
}

/// Nothing is dropped, and a turn away and back gives the same presented
/// frame. Fails when `cone_table_cap` is knocked out.
#[test]
fn the_cone_cascades_drop_nothing_and_turn_back_to_the_same_frame() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = World::from_scene(scene());
    resident(window, renderer, &world, &camera(0.0));
    let before = draw(window, renderer, &world, &camera(0.0));
    let stats = renderer.cone_stats().expect("cone stats");
    let dropped: u32 = stats.iter().map(|s| s.dropped_compact + s.dropped_insert).sum();
    eprintln!("cone gate: probes {:?}, dropped {dropped}", stats.iter().map(|s| s.probes).collect::<Vec<_>>());
    assert_eq!(dropped, 0, "the cone cascades dropped {dropped} probes (guard {CONE_TABLE_CAP})");
    let _ = draw(window, renderer, &world, &camera(0.5));
    let after = draw(window, renderer, &world, &camera(0.0));
    let changed = far_apart(&before, &after);
    eprintln!("cone gate: {changed} pixels changed by more than one code after turning away and back");
    assert_eq!(changed, 0, "{changed} presented pixels changed after a turn away and back (guard {CONE_TABLE_CAP})");
}

/// Every cascade-0 probe seen before and after a 5 degree yaw keeps its seat.
/// Fails when `cone_field_seat` is knocked out.
#[test]
fn a_turn_of_the_head_does_not_move_a_cone_probe() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = World::from_scene(scene());
    resident(window, renderer, &world, &camera(0.0));
    let _ = draw(window, renderer, &world, &camera(0.0));
    let before = renderer.cone_probes(0).expect("probes");
    let _ = draw(window, renderer, &world, &camera(5.0_f32.to_radians()));
    let after = renderer.cone_probes(0).expect("probes");
    let mut shared = 0usize;
    let mut moved = 0usize;
    for a in &before {
        if let Some(b) = after.iter().find(|b| b.lod == a.lod && b.face == a.face && b.cell == a.cell) {
            shared += 1;
            let d = (0..3).map(|k| (a.seat[k] - b.seat[k]).powi(2)).sum::<f32>().sqrt();
            if d > SEAT_HELD {
                moved += 1;
            }
        }
    }
    eprintln!("cone gate: {moved} of {shared} shared probes moved their seat");
    assert!(shared > 0, "no probe was seen at both poses");
    assert_eq!(moved, 0, "{moved} of {shared} probes moved their seat with a turn of the head (guard {CONE_FIELD_SEAT})");
}

/// Pixels whose display codes differ by more than one: a lamp whose light
/// lags changes many by far more.
fn far_apart(a: &PresentedFrame, b: &PresentedFrame) -> usize {
    a.pixels
        .chunks(4)
        .zip(b.pixels.chunks(4))
        .filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 1))
        .count()
}

/// A pixel the lamp's own light changed: by this many display codes or more.
/// The bounce moves more pixels, by less.
const LAMP_CHANGE: u8 = 8;

/// Of the pixels a move changed by [`LAMP_CHANGE`] codes or more (`before`
/// to `later`), how many there are, and how many hold under half of their
/// change in `next`. The lamp's own light is in the frame it moved in; the
/// bounce follows over its short history in real time, so "every pixel
/// within a code by the next frame" held only while a frame was long enough
/// for the bounce to arrive in one (it failed at 17 ms a frame).
fn late_pixels(before: &PresentedFrame, next: &PresentedFrame, later: &PresentedFrame) -> (usize, usize) {
    let (mut strong, mut late) = (0, 0);
    for ((b, n), l) in before.pixels.chunks(4).zip(next.pixels.chunks(4)).zip(later.pixels.chunks(4)) {
        let change = (0..3).map(|k| b[k].abs_diff(l[k])).max().unwrap_or(0);
        let left = (0..3).map(|k| n[k].abs_diff(l[k])).max().unwrap_or(0);
        if change >= LAMP_CHANGE {
            strong += 1;
            if u32::from(left) * 2 > u32::from(change) {
                late += 1;
            }
        }
    }
    (strong, late)
}

/// Draw for at least `seconds` of real time (and 30 frames): the bounce's
/// short history steps by frame time.
fn draw_for(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera, seconds: f32) -> PresentedFrame {
    let start = std::time::Instant::now();
    let mut frame = None;
    let mut frames = 0;
    while frames < 30 || start.elapsed().as_secs_f32() < seconds {
        frame = Some(PresentedFrame::from_draw(window, renderer, world, camera));
        frames += 1;
    }
    frame.expect("a frame")
}

/// A lamp that moves is lit where it is in the next frame: its direct light
/// does not wait, so nine in ten of the pixels it changed strongly hold at
/// least half their change in that frame (the bounce, a short history,
/// settles over a few tenths of a second; plan section 18 step 6 and section
/// 20). A second later it matches a world built with the lamp there. Fails
/// when `cone_lamp_follow` is knocked out: the lamps' rays are cast once and
/// never again.
#[test]
fn a_moved_lamp_lights_from_its_new_place_in_the_next_frame() {
    check_lamp_move(scene);
}

#[test]
fn an_unmapped_lamp_discards_cached_rays_on_the_frame_it_moves() {
    check_lamp_move(|| {
        let mut world = scene();
        world.lighting.cone.lamp_map_tiles = 0;
        world
    });
}

fn check_lamp_move(scene: impl Fn() -> Scene) {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut world = World::from_scene(scene());
    let camera = camera(0.0);
    let moved_to = Vec3::new(-0.8, 1.2, 0.3);
    resident(window, renderer, &world, &camera);
    let before = draw_for(window, renderer, &world, &camera, 1.0);
    world.scene.light_mut(0).position = moved_to;
    let next = PresentedFrame::from_draw(window, renderer, &world, &camera);
    let later = draw_for(window, renderer, &world, &camera, 1.0);
    let dropped = renderer.cone_lamp_drops().expect("lamp drops");
    // The same scene with the lamp built where it moved to.
    let mut placed = scene();
    placed.light_mut(0).position = moved_to;
    let fresh_world = World::from_scene(placed);
    resident(window, renderer, &fresh_world, &camera);
    let fresh = draw_for(window, renderer, &fresh_world, &camera, 1.0);
    let moved = far_apart(&before, &later);
    let (strong, lagging) = late_pixels(&before, &next, &later);
    let elsewhere = far_apart(&later, &fresh);
    eprintln!("cone gate: {moved} pixels changed with the move, {strong} by {LAMP_CHANGE} codes or more; {lagging} of those hold under half their change in the next frame; {elsewhere} apart from the lamp built there; {dropped} lamp points dropped");
    assert!(moved > 100, "only {moved} pixels changed when the lamp moved (guard {CONE_LAMP_FOLLOW})");
    assert_eq!(dropped, 0, "the lamp hash dropped {dropped} points (guard {CONE_LAMP_FOLLOW})");
    assert!(strong > 100, "only {strong} pixels changed by {LAMP_CHANGE} codes when the lamp moved (guard {CONE_LAMP_FOLLOW})");
    assert!(lagging * 10 <= strong, "{lagging} of {strong} pixels held under half their change in the frame the lamp moved in (guard {CONE_LAMP_FOLLOW})");
    assert_eq!(elsewhere, 0, "{elsewhere} pixels differ from the lamp built where it moved (guard {CONE_LAMP_FOLLOW})");
}

/// A corridor with columns beside bright coloured walls across the fine clip
/// boundaries (`±4 m` at level 2, `±8 m` at level 3), lit by sun and bounce
/// with exposure fixed.
fn corridor_scene() -> Scene {
    let wall = |x: f32, z: f32, hx: f32, hz: f32, height: f32, color: [f32; 3]| Wall {
        position: Vec3::new(x, 0.0, z),
        half_x: hx,
        half_z: hz,
        height,
        base: 0.0,
        color,
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let mut scene = Scene::from_lists(
        Floor { position: Vec3::new(0.0, 0.0, -4.0), half_x: 2.6, half_z: 7.0, color: [0.75, 0.72, 0.65] },
        vec![
            // Shaded back wall and right colonnade wall.
            wall(0.0, -11.0, 2.6, 0.2, 3.8, [0.7, 0.68, 0.64]),
            wall(2.4, -4.0, 0.2, 7.0, 3.8, [0.72, 0.70, 0.66]),
            // Partial roof over the right colonnade so sun hits the left floor/panels
            // while the colonnade wall and columns are bounce-lit, as in Sponza.
            Wall {
                position: Vec3::new(0.8, 0.0, -4.0),
                half_x: 1.6,
                half_z: 7.0,
                height: 0.2,
                base: 3.6,
                color: [0.7, 0.68, 0.64],
                absorption: 0.0,
                reflectance: -1.0,
                color_mix: -1.0,
            },
            // Columns along the left side with bright coloured panels right behind them,
            // straddling the 4 m (level 2) and 8 m (level 3) clip boundaries from z = 2.
            wall(-1.2, -2.0, 0.25, 0.25, 3.6, [0.68, 0.66, 0.62]),
            wall(-1.6, -2.2, 0.08, 0.9, 3.0, [0.1, 0.25, 0.95]),
            wall(-1.2, -5.7, 0.25, 0.25, 3.6, [0.68, 0.66, 0.62]),
            wall(-1.6, -5.9, 0.08, 0.9, 3.0, [0.95, 0.12, 0.08]),
        ],
        Vec::new(),
        vec![Light { position: Vec3::new(0.45, -1.0, 0.2), color: [2.2, 2.0, 1.8], direction: Vec3::new(0.45, -1.0, 0.2) }],
    );
    scene.ceiling = None;
    scene.sky = Some(genos_scene::Sky { color: [0.35, 0.44, 0.58] });
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.enabled = true;
    scene.lighting = lighting;
    scene.hdr = genos_scene::HdrSettings::legacy_bytes();
    scene
}

/// Pixels whose display codes jump by at least `limit`.
fn jumped_pixels(a: &PresentedFrame, b: &PresentedFrame, limit: u8) -> (usize, u8) {
    let mut count = 0usize;
    let mut max_delta = 0u8;
    for (p, q) in a.pixels.chunks(4).zip(b.pixels.chunks(4)) {
        let delta = (0..3).map(|k| p[k].abs_diff(q[k])).max().unwrap_or(0);
        if delta > max_delta {
            max_delta = delta;
        }
        if delta >= limit {
            count += 1;
        }
    }
    (count, max_delta)
}

/// Walking past `CLIP_MOVE` swaps the fine clip volumes around the new eye,
/// and holding still across that swap must not pop the presented frame.
/// Fails when `cone_clip_stable` is knocked out.
#[test]
fn a_clip_volume_swap_keeps_the_presented_frame_steady() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let world = World::from_scene(corridor_scene());
    let mut cam = Camera::opening();
    cam.set_pose(Vec3::new(0.2, 1.6, 2.0), 0.0, -0.08);
    resident(window, renderer, &world, &cam);
    let _ = draw_for(window, renderer, &world, &cam, 0.5);
    let initial_report = renderer.cone_field_report();

    // Walk forward past CLIP_MOVE (2.0 m) to trigger a clip-volume rebuild.
    for z in [1.4_f32, 0.8, 0.2, -0.15] {
        cam.set_pose(Vec3::new(0.2, 1.6, z), 0.0, -0.08);
        let _ = PresentedFrame::from_draw(window, renderer, &world, &cam);
    }

    // Hold at z = -0.15 across the field swap: record the frame drawn with
    // the old clip volumes right before the swap, then the settled frame after.
    let mut before_swap = PresentedFrame::from_draw(window, renderer, &world, &cam);
    let mut swapped = false;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    while std::time::Instant::now() < deadline {
        let frame = PresentedFrame::from_draw(window, renderer, &world, &cam);
        if renderer.cone_field_report() != initial_report {
            swapped = true;
            break;
        }
        before_swap = frame;
    }
    assert!(swapped, "walking 2.15 m never triggered a clip-volume field swap");
    let after_swap = draw_for(window, renderer, &world, &cam, 0.6);
    let (jumped, max_delta) = jumped_pixels(&before_swap, &after_swap, 12);
    eprintln!("cone gate: clip swap changed {jumped} pixels by >= 12 codes (max {max_delta})");
    // A handful of direct-sun shadow-edge pixels may reclassify across a fine
    // clip boundary; a clip-swap GI pop moves thousands (knockout: ~5,800).
    assert!(
        jumped <= 16,
        "{jumped} presented pixels jumped by >= 12 codes across a clip-volume swap (max {max_delta}) (guard {CONE_CLIP_STABLE})"
    );
}

/// The coarsest floor probes sit at y=-4. Crossing y=124 drops that row
/// from the world layer. Zoom so the seam is visible at test resolution.
#[test]
fn leaving_the_world_layer_does_not_switch_off_a_wall_at_once() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut room = genos_scene::load_str(include_str!("../../../examples/stress/scenes/room.rhai")).expect("room");
    room.light_mut(0).position = Vec3::new(7.345, 1.391, 6.0);
    room.hdr = genos_scene::HdrSettings::legacy_bytes();
    room.lighting = LightingSettings::preset(LightingPreset::High);
    let mut world = World::from_scene(room);
    let mut eye = camera(0.0);
    eye.view_tan *= 0.25;
    eye.set_pose(Vec3::new(-4.0, 123.99, -17.0), 2.944, -1.38);
    resident(window, renderer, &world, &eye);
    let before = draw(window, renderer, &world, &eye);
    eye.set_pose(Vec3::new(-4.0, 124.01, -17.0), 2.944, -1.38);
    let after = draw(window, renderer, &world, &eye);
    for frame in [&before, &after] {
        let lit = frame.pixels.as_chunks::<4>().0.iter().filter(|p| p[..3].iter().any(|&c| c > 8)).count();
        assert!(lit > 100, "missing lit room at the world layer edge");
    }
    let changed = far_apart(&before, &after);
    eprintln!("world layer exit: {changed} pixels changed by more than one code");
    assert!(changed < 60, "{changed} pixels changed at the world layer edge (guard {CONE_WORLD_FADE})");

    // A fade which has already gone black on both sides also passes
    // the seam check. Require actual bounce at the reported editor view
    // and again with the whole room well beyond the old 24 m cut-off.
    world.scene.lighting.cone.view = genos_scene::ConeView::Bounce;
    eye = Camera::opening();
    eye.set_pose(Vec3::new(5.65378, 26.64814, 21.18717), -0.40799, -1.106);
    world.scene.light_at_mut(0).expect("lamp").position = Vec3::new(20.44344, 1.78688, 6.0);
    let lit = |frame: PresentedFrame| frame.luma().into_iter().filter(|&y| y > 2.0).count();
    let editor = lit(draw(window, renderer, &world, &eye));
    eye.set_pose(Vec3::new(0.0, 80.0, 0.0), 0.0, -1.535);
    world.scene.light_at_mut(0).expect("lamp").position = Vec3::new(0.0, 2.5, 3.0);
    let distant = lit(draw(window, renderer, &world, &eye));
    eprintln!("room bounce pixels at editor distance {editor}, at 80 m {distant}");
    assert!(editor > 100 && distant > 100, "missing room bounce");
}

/// A lamp behind two touching walls leaked a bright stripe along the floor
/// at 8 km. Even at the origin a floor voxel could borrow a lit probe from
/// across the wall. Grade the brightest pixel so neither can hide in a mean.
#[test]
fn a_wall_blocks_lamp_and_bounce_at_eight_kilometres() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let x = 8000.0;
    let z = -8000.0;
    let wall = |offset: f32| Wall {
        position: Vec3::new(x + offset, 0.0, z),
        half_x: 4.0,
        half_z: 0.08,
        height: 2.6,
        base: 0.0,
        color: [0.8; 3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let mut room = Scene::from_lists(
        Floor { position: Vec3::new(x, 0.0, z), half_x: 8.0, half_z: 8.0, color: [0.8; 3] },
        vec![wall(-4.0), wall(4.0)],
        Vec::new(),
        vec![Light { position: Vec3::new(x, 1.3, z + 0.7), color: [4.768; 3], direction: Vec3::ZERO }],
    );
    room.ceiling = None;
    room.sky = None;
    room.lighting = LightingSettings::preset(LightingPreset::High);
    room.hdr = genos_scene::HdrSettings::legacy_bytes();
    let mut world = World::from_scene(room);
    let mut eye = Camera::opening();
    eye.set_pose(Vec3::new(x, 1.5, z - 1.5), std::f32::consts::PI, -0.55);
    resident(window, renderer, &world, &eye);
    let peak = |frame: PresentedFrame| frame.luma().into_iter().fold(0.0_f64, f64::max);
    let blocked = peak(draw_for(window, renderer, &world, &eye, 0.6));
    world.scene.light_at_mut(0).expect("lamp").position.z = z - 1.2;
    let lit = peak(draw(window, renderer, &world, &eye));
    eprintln!("peak luma behind the wall {blocked:.2}, in front {lit:.2}");
    assert!(lit > 120.0, "lamp did not light the floor");
    assert!(blocked < 32.0, "lamp leaked through the wall at {blocked:.2} codes (guard {CONE_FACE_SIGHT})");
}

/// Extend both Room walls past the floor. Only the upper part of the
/// picture can see the corridor over the wall. Grade the near side,
/// including the wall/floor seam, after reallocating the cascade tables.
#[test]
fn the_room_corner_blocks_bounce_after_a_resize() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let wall = |x, z, half_x, half_z| Wall {
        position: Vec3::new(x, 0.0, z),
        half_x,
        half_z,
        height: 3.2,
        base: 0.0,
        color: [0.8; 3],
        absorption: 0.0,
        reflectance: -1.0,
        color_mix: -1.0,
    };
    let outside = Vec3::new(7.0, 1.86375, 6.0);
    let mut room = Scene::from_lists(
        Floor { position: Vec3::new(0.0, 0.0, 1.4), half_x: 8.0, half_z: 9.36, color: [0.8; 3] },
        vec![wall(-2.0, 5.0, 8.0, 0.2), wall(6.0, -2.5, 0.2, 7.5)],
        Vec::new(),
        vec![Light { position: outside, color: [4.768; 3], direction: Vec3::ZERO }],
    );
    room.ceiling = None;
    room.sky = None;
    room.lighting = LightingSettings::preset(LightingPreset::High);
    room.lighting.cone.view = genos_scene::ConeView::Bounce;
    room.hdr = genos_scene::HdrSettings::legacy_bytes();
    let mut world = World::from_scene(room);
    let mut eye = Camera::opening();
    eye.set_pose(Vec3::new(-6.27545, 5.6629, -10.02791), 2.4, -0.33528);
    let peak = |frame: PresentedFrame| {
        let luma = frame.luma();
        luma[luma.len() * 2 / 5..].iter().copied().fold(0.0_f64, f64::max)
    };
    resident(window, renderer, &world, &eye);
    for (width, height, scale) in [(320, 180, 2), (347, 195, 1), (347, 195, 4)] {
        renderer.resize(width, height).expect("resize");
        world.scene.lighting.cone.shade_scale = scale;
        world.scene.light_at_mut(0).expect("lamp").position = outside;
        let dark = peak(draw_for(window, renderer, &world, &eye, 0.25));
        world.scene.light_at_mut(0).expect("lamp").position = Vec3::new(0.0, 2.5, 3.0);
        let lit = peak(draw_for(window, renderer, &world, &eye, 0.25));
        eprintln!("{width}x{height} scale {scale}, peak bounce outside {dark:.2}, inside {lit:.2}");
        assert!(lit > 40.0, "missing bounce with the lamp inside");
        assert!(dark < 2.0, "wall leaked {dark:.2} display codes (guard {CONE_WALL_VISIBILITY})");
    }
}

/// The floor beyond the tip of the red box's shadow stays lit. A narrow
/// field of view keeps the editor's pixel scale on the small proof window.
#[test]
fn the_red_box_casts_no_detached_shadow_lines() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut room = genos_scene::load_str(include_str!("../../../examples/stress/scenes/room.rhai")).expect("room");
    room.solid_mut(0).position.z = -0.058_828;
    room.light_mut(0).position = Vec3::new(8.444_904, 4.275_947, 6.769_498);
    room.lighting = LightingSettings::preset(LightingPreset::High);
    room.lighting.cone.view = genos_scene::ConeView::Direct;
    room.lighting.cone.bounce = false;
    room.lighting.cone.sun = false;
    room.hdr = genos_scene::HdrSettings::legacy_bytes();
    let world = World::from_scene(room);
    let mut eye = Camera::opening();
    eye.set_pose(Vec3::new(-3.389_07, 18.738_69, -7.778_93), -2.938_606, -1.349_698);
    eye.view_tan = 0.075_525;
    resident(window, renderer, &world, &eye);
    let luma = draw_for(window, renderer, &world, &eye, 0.25).luma();
    let strip = |y: usize| luma[y * 320 + 90..y * 320 + 130].iter().sum::<f64>() / 40.0;
    let shadow = strip(48);
    let floor = strip(160);
    let mut dips = 0;
    for y in 120..150 {
        for x in 60..230 {
            let i = y * 320 + x;
            if luma[i - 4].min(luma[i + 4]) > luma[i] + 2.5 {
                dips += 1;
            }
        }
    }
    eprintln!("box shadow {shadow:.1}, floor {floor:.1}, {dips} isolated dark pixels");
    assert!(floor > 12.0 && shadow < 0.5 * floor, "missing box shadow or lit floor");
    assert!(dips < 5, "{dips} detached shadow pixels (guard {CONE_LAMP_EDGE})");
}

/// The soft edge stays smooth at the corners in both Room drags. On a
/// straight section, luma stays within 2 codes of the adjacent pixels' mean.
#[test]
fn the_red_box_shadow_has_no_steps_or_spikes_at_its_corners() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let box_drag = [(100, 49), (205, 46), (219, 145)];
    let lamp_drag = [(206, 126)];
    let mut worst = 0;
    for (box_z, lamp_x, position, yaw, pitch, view_tan, corners) in [
        (-0.451_838, 8.608_398, Vec3::new(4.232_51, 11.529_61, -3.085_91), 4.749_239, -0.980_218, 0.11, &box_drag[..]),
        (-0.058_828, 6.845_076, Vec3::new(-3.389_07, 18.738_69, -7.778_93), 3.024_754, -1.327_075, 0.075_525, &lamp_drag[..]),
    ] {
        let mut room = genos_scene::load_str(include_str!("../../../examples/stress/scenes/room.rhai")).expect("room");
        room.solid_mut(0).position.z = box_z;
        room.light_mut(0).position = Vec3::new(lamp_x, 4.275_947, 6.769_498);
        room.lighting = LightingSettings::preset(LightingPreset::High);
        room.lighting.cone.view = genos_scene::ConeView::Direct;
        room.lighting.cone.bounce = false;
        room.lighting.cone.sun = false;
        room.hdr = genos_scene::HdrSettings::legacy_bytes();
        let world = World::from_scene(room);
        let mut eye = Camera::opening();
        eye.set_pose(position, yaw, pitch);
        eye.view_tan = view_tan;
        resident(window, renderer, &world, &eye);
        let luma = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
        for &(cx, cy) in corners {
            let mut shadow = 255.0_f64;
            let mut floor = 0.0_f64;
            let mut steps = 0;
            for y in cy - 16..cy + 16 {
                for x in cx - 16..cx + 16 {
                    let i = y * 320 + x;
                    shadow = shadow.min(luma[i]);
                    floor = floor.max(luma[i]);
                    let across = f64::midpoint(luma[i - 1], luma[i + 1]);
                    let down = f64::midpoint(luma[i - 320], luma[i + 320]);
                    if across.max(down) > luma[i] + 3.0 {
                        steps += 1;
                    }
                }
            }
            eprintln!("corner ({cx}, {cy}) shadow {shadow:.1}, floor {floor:.1}, {steps} sharp steps");
            assert!(floor > 12.0 && shadow < 0.5 * floor, "missing shadow edge at ({cx}, {cy})");
            worst = worst.max(steps);
        }
    }
    assert!(worst < 4, "{worst} sharp steps at a box shadow corner (guard {CONE_LAMP_CORNER})");
}

fn inner_bay(view: genos_scene::ConeView) -> (World, Camera) {
    let mut room = genos_scene::load_str(include_str!("../../../examples/stress/scenes/room.rhai")).expect("room");
    room.lighting = LightingSettings::preset(LightingPreset::High);
    room.lighting.cone.view = view;
    room.hdr = genos_scene::HdrSettings::for_preset(LightingPreset::High);
    room.hdr.exposure_mode = genos_scene::ExposureMode::Fixed;
    room.hdr.ev100 = -1.8;
    room.hdr.bloom = false;
    room.light_mut(0).position = Vec3::new(18.51027, 2.2, 6.0);
    let world = World::from_scene(room);
    let mut eye = Camera::opening();
    eye.set_pose(Vec3::new(6.61944, 20.01812, 38.04828), -0.024, -0.594);
    (world, eye)
}

/// Room, looking down the corridor from the editor. The lamp crosses the
/// height of the 2.6 m wall but stays hidden from the recessed bay. The
/// neighbouring corridor should still receive bounce.
#[test]
fn raising_a_lamp_past_the_wall_does_not_flash_the_inner_bay() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let (mut world, eye) = inner_bay(genos_scene::ConeView::Bounce);
    renderer.resize(640, 360).expect("resize");
    resident(window, renderer, &world, &eye);
    let low = draw_for(window, renderer, &world, &eye, 0.5).luma();
    for height in [2.43129, 2.61, 2.7, 3.0] {
        world.scene.light_at_mut(0).expect("lamp").position.y = height;
        let high = draw_for(window, renderer, &world, &eye, 0.25).luma();
        let mut change = 0.0_f64;
        let mut lit = 0.0_f64;
        // Interior wall and an equally sized patch 25 pixels into the corridor.
        for y in 148..157 {
            for x in 263..278 {
                let i = y * 640 + x;
                change = change.max((high[i] - low[i]).abs());
                lit = lit.max(high[i + 25]);
            }
        }
        eprintln!("lamp {height} m, bay changed by {change:.2} codes, lit corridor {lit:.2}");
        assert!(lit > 40.0, "lost bounce in the corridor");
        assert!(change < 10.0, "bay flashed by {change:.2} codes (guard {CONE_CORNER_BOUNCE})");
    }
}

/// The top few rows of the same wall flashed for single frames while
/// dragging the lamp. Read each moving frame before the still map takes over.
#[test]
fn a_grazing_lamp_does_not_flash_below_the_wall_top() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let (mut world, mut eye) = inner_bay(genos_scene::ConeView::Direct);
    // Crop the centre of the 2526 x 1376 editor view at its original pixel scale.
    eye.view_tan *= 360.0 / 1376.0;
    renderer.resize(640, 360).expect("resize");
    resident(window, renderer, &world, &eye);
    let mut peak = 0.0_f64;
    let mut lit = 0.0_f64;
    for step in 0_u16..=50 {
        world.scene.light_at_mut(0).expect("lamp").position.y = 2.0 + f32::from(step) * 0.025;
        let image = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
        for row in image.as_chunks::<640>().0.iter().skip(53).take(3) {
            peak = row[100..163].iter().copied().fold(peak, f64::max);
        }
        lit = image.into_iter().fold(lit, f64::max);
    }
    eprintln!("grazing lamp, peak below wall top {peak:.2}, lit {lit:.2}");
    assert!(lit > 60.0, "missing direct lighting");
    assert!(peak < 5.0, "flash below wall top {peak:.2} (guard {CONE_GRAZING_LAMP})");
}

fn folded_curtain() -> (World, Camera) {
    use genos_load::Primitive;
    const AMPLITUDE: f32 = 0.045;
    const WAVE_NUMBER: f32 = std::f32::consts::TAU / 0.4;
    let mut cloth = Primitive { material: Some(0), ..Primitive::default() };
    for column in 0_u16..=96 {
        let x = f32::from(column) * 0.025 - 1.2;
        let phase = x * WAVE_NUMBER;
        let slope = AMPLITUDE * WAVE_NUMBER * phase.cos();
        let length = slope.hypot(1.0);
        for y in [0.25, 2.75] {
            cloth.positions.push([x, y, AMPLITUDE * phase.sin()]);
            cloth.normals.push([-slope / length, 0.0, 1.0 / length]);
        }
        if column > 0 {
            let i = u32::from(column) * 2;
            cloth.indices.extend([i - 2, i, i + 1, i - 2, i + 1, i - 1]);
        }
    }
    let lamp = Light { position: Vec3::new(-5.0, 1.5, 2.1), color: [12.0; 3], direction: Vec3::ZERO };
    lit_sheet(cloth, lamp)
}

fn lit_sheet(sheet: genos_load::Primitive, lamp: Light) -> (World, Camera) {
    let floor = Floor { position: Vec3::ZERO, half_x: 2.0, half_z: 2.0, color: [0.0; 3] };
    let world = lit_mesh(sheet, lamp, floor, genos_scene::ConeView::Direct);
    let mut eye = Camera::opening();
    eye.set_pose(Vec3::new(0.0, 1.5, 1.5), 0.0, 0.0);
    (world, eye)
}

fn lit_mesh(sheet: genos_load::Primitive, lamp: Light, floor: Floor, view: genos_scene::ConeView) -> World {
    use genos_load::{GltfMesh, GltfScene, MeshInstance, PbrMaterial};
    let pose = genos_render::identity_pose();
    let model = GltfScene {
        meshes: vec![GltfMesh { primitives: vec![sheet], ..GltfMesh::default() }],
        instances: vec![MeshInstance { mesh: 0, node_name: None, transform: pose, skin: None }],
        materials: vec![PbrMaterial { metallic: 0.0, double_sided: true, ..PbrMaterial::default() }],
        ..GltfScene::default()
    };
    let mut scene = Scene::from_lists(
        floor,
        Vec::new(),
        Vec::new(),
        vec![lamp],
    );
    scene.sky = None;
    scene.ceiling = None;
    scene.lighting = LightingSettings::preset(LightingPreset::High);
    scene.lighting.cone.view = view;
    scene.lighting.cone.sun = false;
    scene.lighting.cone.bounce = view == genos_scene::ConeView::Bounce;
    scene.hdr = genos_scene::HdrSettings::legacy_bytes();
    let mut world = World::from_scene(scene);
    let bake = genos_bake::BakeSettings {
        mode: genos_bake::BakeMode::OnLoad,
        cache_dir: std::env::temp_dir().join("genos-lit-sheet-test"),
        ..genos_bake::BakeSettings::default()
    };
    world.add_gltf_level(&model, &pose, &bake).expect("lit mesh");
    world.keep_gltf_surface(&model, &pose);
    world
}

/// Move the lamp 5 mm per frame in one direction. The shadow can move
/// across a fold, but a pixel inside it must not flash for a single frame.
#[test]
fn a_moving_lamp_does_not_flash_in_curtain_folds() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let (mut world, eye) = folded_curtain();
    resident(window, renderer, &world, &eye);
    let start = world.scene.light_mut(0).position.z;
    let mut frames = Vec::new();
    let mut fine_tiles = 0;
    for step in 1_u16..=24 {
        world.scene.light_mut(0).position.z = start + f32::from(step) * 0.005;
        let image = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
        let [_, listed] = renderer.cone_map_tiles().expect("map tiles");
        fine_tiles += listed[4];
        frames.push(image);
    }

    let mut lit = 0;
    let mut dark = 0;
    let mut changed = 0;
    let mut flashes = 0;
    let last = frames.last().expect("last lamp position");
    for y in 24..156 {
        for x in 70..250 {
            let i = y * 320 + x;
            lit += usize::from(frames[0][i] > 50.0);
            dark += usize::from(frames[0][i] < 10.0);
            changed += usize::from((frames[0][i] - last[i]).abs() >= 8.0);
            for triple in frames.windows(3) {
                let a = triple[1][i] - triple[0][i];
                let b = triple[2][i] - triple[1][i];
                flashes += usize::from(a * b < 0.0 && a.abs().min(b.abs()) >= 24.0);
            }
        }
    }
    eprintln!("curtain: {fine_tiles} fine tiles, {lit} lit, {dark} dark, {changed} changed, {flashes} flashes");
    assert!(fine_tiles > 0, "missing fine lamp map");
    assert!(lit > 5_000 && dark > 5_000, "lost the lit or shadowed folds");
    assert!(changed > 500, "lamp motion changed only {changed} pixels");
    assert!(flashes < 10, "{flashes} curtain flashes (guard {CONE_FOLD_SHADOW})");
}

/// A flat surface under a grazing lamp has no blocker. A contact ray
/// crossing its own distance field used to paint alternating black rows.
#[test]
fn a_grazing_lamp_does_not_stripe_flat_stone() {
    use genos_load::Primitive;
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut stone = Primitive { material: Some(0), ..Primitive::default() };
    let slope = 0.125_f32;
    let length = slope.hypot(1.0);
    for x in [-2.0, 2.0] {
        for y in [0.25, 2.75] {
            stone.positions.push([x, y, (y - 1.5) * slope]);
            stone.normals.push([0.0, -slope / length, 1.0 / length]);
        }
    }
    stone.indices.extend([0, 2, 3, 0, 3, 1]);
    let lamp = Light { position: Vec3::new(-5.0, 1.5, 0.23), color: [38.0; 3], direction: Vec3::ZERO };
    let (world, eye) = lit_sheet(stone, lamp);
    resident(window, renderer, &world, &eye);
    let image = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
    // Compare the middle 100 pixels of adjacent rows, away from the edges.
    let mut lowest = f64::MAX;
    let mut peak = 0.0_f64;
    let row = |i: usize| image[i * 320 + 110..i * 320 + 210].iter().sum::<f64>() / 100.0;
    for y in 30..150 {
        lowest = lowest.min(row(y));
        peak = peak.max((row(y) - row(y - 1)).abs());
    }
    eprintln!("grazing stone minimum {lowest:.1}, largest row step {peak:.1}");
    assert!(peak < 8.0, "horizontal stripes on flat stone, row step {peak:.1} (guard {CONE_CONTACT_SHADOW})");
    assert!(lowest > 100.0, "grazing lamp lost on clear stone, minimum {lowest:.1}");
}

/// A straight lip casts a straight shadow on a flat sheet. Its right
/// edge should move left down the image, with no teeth pointing back.
#[test]
fn a_straight_lip_casts_a_smooth_shadow() {
    use genos_load::Primitive;
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut stone = Primitive { material: Some(0), ..Primitive::default() };
    for x in [-2.0, 2.0] {
        for y in [0.25, 2.75] {
            stone.positions.push([x, y, 0.0]);
            stone.normals.push([0.0, 0.0, 1.0]);
        }
    }
    let slope = 0.25_f32;
    let length = slope.hypot(1.0);
    for z in [0.0, 0.145] {
        for y in [0.25, 2.75] {
            stone.positions.push([-0.2 + (y - 1.5) * slope, y, z]);
            stone.normals.push([-1.0 / length, slope / length, 0.0]);
        }
    }
    stone.indices.extend([0, 2, 3, 0, 3, 1, 4, 6, 7, 4, 7, 5]);
    let lamp = Light { position: Vec3::new(-4.0, 2.0, 2.3), color: [12.0; 3], direction: Vec3::ZERO };
    let (world, eye) = lit_sheet(stone, lamp);
    resident(window, renderer, &world, &eye);
    let image = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
    let mut previous = 240;
    let mut backwards = 0;
    let mut dark = 0;
    for y in 30..150 {
        let row = &image[y * 320 + 80..=y * 320 + 240];
        let edge = row.iter().rposition(|&value| value < 95.0).expect("missing shadow");
        backwards += edge.saturating_sub(previous);
        previous = edge;
        dark += row.iter().filter(|&&value| value < 95.0).count();
    }
    eprintln!("lip shadow {dark} dark pixels, {backwards} pixels backwards");
    assert!((1_000..4_000).contains(&dark), "lost the lip shadow or lit sheet, {dark} dark pixels");
    assert!(backwards < 5, "shadow teeth on straight lip, {backwards} pixels backwards (guard {CONE_CONTACT_SHADOW})");
}

/// The floor reflects lamp light onto the shaded side of a pillar.
/// Moving the lamp must not switch the whole patch of floor on and off.
#[test]
fn a_moving_lamp_does_not_flash_bounce_on_the_pillar_base() {
    use genos_load::Primitive;
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut mesh = Primitive {
        material: Some(0),
        ..Primitive::default()
    };
    let mut quad = |points: [[f32; 3]; 4], normal| {
        let i = u32::try_from(mesh.positions.len()).expect("vertex index");
        mesh.positions.extend(points);
        mesh.normals.extend([normal; 4]);
        mesh.indices.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
    };
    quad(
        [[1., 0., -7.], [1., 0., 4.], [14., 0., 4.], [14., 0., -7.]],
        [0., 1., 0.],
    );
    for ([x, z], [u, v], normal) in [
        ([8.4, -2.25], [9.16, -2.25], [0., 0., 1.]),
        ([9.16, -2.25], [9.16, -2.98], [1., 0., 0.]),
        ([9.16, -2.98], [8.4, -2.98], [0., 0., -1.]),
        ([8.4, -2.98], [8.4, -2.25], [-1., 0., 0.]),
    ] {
        quad([[x, 0., z], [u, 0., v], [u, 4., v], [x, 4., z]], normal);
    }
    let floor = Floor { position: Vec3::new(0.0, -2.0, 0.0), half_x: 1.0, half_z: 1.0, color: [0.0; 3] };
    let lamp = Light { position: Vec3::new(5.0, 1.4, -1.2), color: [2.0; 3], direction: Vec3::ZERO };
    let mut world = lit_mesh(mesh, lamp, floor, genos_scene::ConeView::Bounce);
    let mut eye = Camera::opening();
    eye.set_pose(Vec3::new(12.0576, 1.06543, -0.42557), 4.67479, -0.2);
    resident(window, renderer, &world, &eye);
    // Let the new field receive light before measuring the moving shadow.
    for _ in 0..4 {
        let _ = PresentedFrame::from_draw(window, renderer, &world, &eye);
    }

    // Average the shaded side at the foot of the pillar.
    let mut previous = None;
    let mut peak = 0.0_f64;
    let mut lowest = f64::MAX;
    for step in 0_u16..=10 {
        world.scene.light_mut(0).position.y = 1.4 + f32::from(step) * 0.03;
        let image = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
        if step < 4 {
            continue;
        }
        let mut patch = 0.0;
        for y in 114..120 {
            patch += image[y * 320 + 270..y * 320 + 276].iter().sum::<f64>() / 36.0;
        }
        lowest = lowest.min(patch);
        if let Some(last) = previous {
            let change: f64 = patch - last;
            peak = peak.max(change.abs());
        }
        previous = Some(patch);
    }
    eprintln!("pillar bounce minimum {lowest:.2}, peak step {peak:.2}");
    assert!(lowest > 10.0, "lost bounce on the pillar");
    assert!(peak < 10.0, "bounce on the pillar jumped by {peak:.2} (guard {CONE_WORLD_LAMP_DETAIL})");
}

const ROOM_WIDTH: usize = 960;

/// The cylinder's round shadow has a convex tip. Its edge cannot pull
/// inside both ends of a chord spanning 20 rows.
fn cylinder_tooth(luma: &[f64]) -> usize {
    let edge: Vec<_> = (210..268)
        .map(|y| {
            let row = &luma[y * ROOM_WIDTH..(y + 1) * ROOM_WIDTH];
            (830..905).find(|&x| row[x] > 12.0).unwrap_or(905)
        })
        .collect();
    assert!((855..880).contains(&edge[0]) && edge.iter().any(|&x| x >= 890), "missing cylinder shadow or lit floor");
    edge.windows(21).map(|w| w[0].min(w[20]).saturating_sub(w[10])).max().expect("tip")
}

/// Follow the left edge from the projected floor corner down the
/// first 12 rows. These shadow edges move at most one pixel per row.
fn contact_step(luma: &[f64], corner_x: usize, corner_y: usize) -> usize {
    let mut previous = corner_x;
    let mut largest = 0;
    for y in corner_y..corner_y + 12 {
        let row = &luma[y * ROOM_WIDTH..(y + 1) * ROOM_WIDTH];
        let edge = (corner_x - 10..corner_x + 24).find(|&x| row[x] < 50.0).expect("missing shadow");
        largest = largest.max(edge.abs_diff(previous));
        previous = edge;
    }
    largest
}

/// A straight wall shadow crosses each column once. A dark point
/// between two brighter samples in the same column is a spike.
fn wall_shadow_spike(luma: &[f64]) -> f64 {
    let (rows, _) = luma.as_chunks::<ROOM_WIDTH>();
    let mut peak = 0.0_f64;
    for y in 283..507 {
        for x in 55..100 {
            peak = peak.max(rows[y - 3][x].min(rows[y + 3][x]) - rows[y][x]);
        }
    }
    peak
}

/// Across three steps in one direction, an edge crosses a given pixel
/// at most once. A frame brighter than both neighbours is a flash.
fn overlap_flash(
    draw_at: impl FnMut(f32) -> Vec<f64>,
    positions: [f32; 3],
    x: std::ops::Range<usize>,
    y: std::ops::Range<usize>,
) -> f64 {
    let [before, middle, after] = positions.map(draw_at);
    let mut peak = 0.0_f64;
    for row in y {
        for column in x.clone() {
            let i = row * ROOM_WIDTH + column;
            peak = peak.max(middle[i] - before[i].max(after[i]));
        }
    }
    eprintln!("lamp x = {positions:?}, peak flash {peak:.1}");
    peak
}

/// On the return stroke the real triangle of lit floor opens between
/// the wall and green box. Each row can have only one lit interval.
/// A second bright strip leaves a dark gap between two bright pixels.
fn split_floor_gap(luma: &[f64]) -> f64 {
    let (rows, _) = luma.as_chunks::<ROOM_WIDTH>();
    let mut gap = 0.0_f64;
    for row in &rows[389..438] {
        let strip = &row[302..340];
        for (i, &v) in strip.iter().enumerate() {
            let left = strip[..i].iter().copied().fold(0.0_f64, f64::max);
            let right = strip[i + 1..].iter().copied().fold(0.0_f64, f64::max);
            gap = gap.max(left.min(right) - v);
        }
    }
    gap
}

/// Inside each face the edge is straight. Compare the first lit pixel
/// with the midpoint of the edge ten rows above and ten below it.
fn shadow_edge_error(luma: &[f64], x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> f64 {
    let (rows, _) = luma.as_chunks::<ROOM_WIDTH>();
    let edge: Vec<_> = rows[y]
        .iter()
        .map(|row| {
            assert!(row[x.start] < 5.0 && row[x.end - 1] > 15.0, "missing shadow or lit surface");
            let first = x.clone().find(|&i| row[i] > 15.0).expect("lit edge");
            f64::from(u32::try_from(first).expect("pixel column"))
        })
        .collect();
    edge.windows(21).map(|w| (w[10] - w[0].midpoint(w[20])).abs()).reduce(f64::max).expect("edge")
}

#[test]
fn the_room_shadows_keep_their_outlines_as_the_lamp_moves() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut room = genos_scene::load_str(include_str!("../../../examples/stress/scenes/room.rhai")).expect("room");
    room.solid_mut(0).position.z = -0.058_828;
    room.light_mut(0).position = Vec3::new(7.202_837, 4.275_947, 6.769_498);
    room.light_mut(0).color = [0.183_384_63; 3];
    room.lighting = LightingSettings::preset(LightingPreset::High);
    room.lighting.cone.view = genos_scene::ConeView::Direct;
    room.lighting.cone.bounce = false;
    room.lighting.cone.sun = false;
    room.hdr = genos_scene::HdrSettings::legacy_bytes();
    room.hdr.legacy_bytes = false;
    room.hdr.ev100 = -8.0;
    let mut world = World::from_scene(room);
    let mut eye = Camera::opening();
    eye.set_pose(Vec3::new(0.027_59, 19.718_6, -12.429_89), 3.144, -1.023_28);
    eye.view_tan = 0.22;
    renderer.resize(960, 540).expect("resize");
    resident(window, renderer, &world, &eye);

    let mut step = 0;
    let mut leak = 0.0_f64;
    let initial_x = world.scene.light(0).position.x;
    let mut drag = |lamp_x| {
        world.scene.light_mut(0).position.x = lamp_x;
        let luma = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
        assert!(luma[455 * ROOM_WIDTH + 538] > 25.0, "lost the open floor at lamp x = {lamp_x}");
        luma
    };
    let mut measure = |lamp_x| {
        let luma = drag(lamp_x);
        let red = contact_step(&luma, 440, 288);
        let green = contact_step(&luma, 301, 380);
        step = step.max(red).max(green);
        // The wall blocks this strip even where its shadow meets the cylinder's.
        let overlap = luma.as_chunks::<ROOM_WIDTH>().0[165..173].iter()
            .flat_map(|row| &row[690..810]).copied().fold(0.0_f64, f64::max);
        let lit = luma[183 * ROOM_WIDTH + 805];
        assert!(lit > 25.0, "missing lit floor by the shadow overlap at lamp x = {lamp_x}");
        leak = leak.max(overlap / lit);
        eprintln!("lamp x = {lamp_x}, contact step red {red} px, green {green} px, overlap peak {overlap:.1}, lit floor {lit:.1}");
        luma
    };

    let first = measure(initial_x);
    let tooth = cylinder_tooth(&first);
    let wall = contact_step(&first, 138, 346);
    let spike = wall_shadow_spike(&measure(5.6));
    measure(4.0);
    let last = measure(3.2);
    let crossing = 183 * ROOM_WIDTH + 758;
    assert!(first[crossing] < 5.0 && last[crossing] > 25.0, "cylinder shadow did not cross the floor");
    eprintln!("cylinder tooth {tooth} px, wall contact step {wall} px, wall spike {spike:.1}");
    // Around 5.15 seconds in the drag the cylinder tip reaches the floor
    // boundary, where the rays can miss both the cylinder and the floor.
    let rim = overlap_flash(&mut drag, [7.313_58, 7.469_071, 7.585_687], 875..902, 208..274);
    // Two crossings on the return stroke. The thinner gap at the green
    // box can fall just outside the strip crossed in the other direction.
    let tip = overlap_flash(&mut drag, [7.488_507, 7.410_762, 7.342_735], 751..787, 171..188);
    let strip = [7.760_609, 7.682_867, 7.605_123].into_iter()
        .map(|x| split_floor_gap(&drag(x))).fold(0.0_f64, f64::max);
    eprintln!("gap between strips of lit floor {strip:.1}");
    // Above the projected wall top. Rows 174 and 175 enter the soft
    // edge as the walls cross, even when both outlines are exact.
    let walls = overlap_flash(&mut drag, [6.574_962, 6.652_714, 6.788_778], 236..270, 153..174);
    let lip = overlap_flash(&mut drag, [7.517_661, 7.449_635, 7.420_48], 300..335, 153..174);
    let boxes = overlap_flash(&mut drag, [-3.18, -3.23, -3.28], 338..375, 410..420);
    let corner = overlap_flash(drag, [7.70, 7.75, 7.80], 326..340, 410..430);
    assert!(walls < 24.0 && lip < 24.0, "wall crossing {walls:.1} {lip:.1} (guard {CONE_LAMP_OUTLINE})");
    assert!(rim < 24.0, "flash at the floor boundary {rim:.1} (guard {CONE_LAMP_OUTLINE})");
    assert!(tip < 24.0 && strip < 24.0,
        "return flash at cylinder {tip:.1}, split at green box {strip:.1} (guard {CONE_LAMP_OUTLINE})");
    assert!(boxes < 24.0 && corner < 24.0,
        "flash between boxes {boxes:.1}, by wall {corner:.1} (guard {CONE_LAMP_OUTLINE})");
    assert!(spike < 24.0, "spike on wall shadow {spike:.1} codes (guard {CONE_LAMP_OUTLINE})");
    assert!(tooth <= 2 && wall <= 2 && step <= 2 && leak < 0.25,
        "cylinder tooth {tooth} px, contact steps wall {wall} px, box {step} px, overlap leak {leak:.2} (guard {CONE_LAMP_OUTLINE})");

    // With the lamp beyond the wall its shadow crosses the green box
    // while the box's shadow extends beyond the wall's on the floor.
    eye.set_pose(Vec3::new(0.812_13, 15.941_63, -13.177_52), 3.208, -0.887_28);
    let mut top_error = 0.0_f64;
    let mut floor_error = 0.0_f64;
    for lamp_x in [17.60, 17.679_285, 17.76, 17.839_285, 17.919_285] {
        world.scene.light_mut(0).position = Vec3::new(lamp_x, 6.852_528, 6.769_498);
        let luma = PresentedFrame::from_draw(window, renderer, &world, &eye).luma();
        let top = shadow_edge_error(&luma, 300..364, 285..351);
        let floor = shadow_edge_error(&luma, 548..624, 414..493);
        eprintln!("lamp x = {lamp_x}, edge error on green box {top} px, floor {floor} px");
        top_error = top_error.max(top);
        floor_error = floor_error.max(floor);
    }
    assert!(top_error <= 2.0 && floor_error <= 2.0,
        "shadow notch on green box {top_error} px, floor {floor_error} px (guard {CONE_LAMP_OUTLINE})");
}

/// Sweep the projected 6.25 cm shadow edge through the detail transition.
/// A dimming lamp or a missing map tile must not black out the wall.
#[test]
fn a_lamp_stays_lit_as_its_shadow_detail_becomes_subpixel() {
    let (_gpu, mut owner) = open();
    let mut room = scene();
    room.lighting = LightingSettings::preset(LightingPreset::High);
    room.lighting.cone.view = genos_scene::ConeView::Direct;
    let world = World::from_scene(room);
    let mut eye = camera(0.0);
    eye.set_pose(Vec3::new(0., 1., 6.), 0., 0.);
    resident(&mut owner.window, &mut owner.device, &world, &eye);
    let mut samples = Vec::new();
    for step in (0_u16..=112).chain((0..112).rev()) {
        let depth = 6. + f32::from(step) * 0.5;
        eye.set_pose(Vec3::new(0., 1., depth), 0., 0.);
        let luma = PresentedFrame::from_draw(&mut owner.window, &mut owner.device, &world, &eye).luma();
        let centre = (89..91).map(|y| luma[y * 320 + 159] + luma[y * 320 + 160]).sum::<f64>() * 0.25;
        samples.push(centre);
    }
    let low = samples.iter().copied().fold(f64::INFINITY, f64::min);
    let step = samples.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0., f64::max);
    eprintln!("lamp sweep minimum {low:.2}, largest step {step:.2}");
    assert!(low > 30. && step < 18., "light lost or flashed at a detail boundary");
}
