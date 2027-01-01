#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]

//! Weapon optics read from the presented frame (`docs/systems/scopes.md`,
//! ADR 0052: a screen-space lens on the one 1x frame).
//!
//! Gates, each with its own knockout (`scripts/ci-gate-knockout.sh`):
//! - a chart at 100 m through the ACOG is 4 times its naked-eye width and a
//!   chart outside the lens stays 1x (`scope_screen_lens`: the whole camera
//!   zooms, so the outside chart is 4x too);
//! - an eye 4 mm off the axis sees the scope shadow (a crescent) where the
//!   exit-pupil model puts it (`scope_exit_pupil`);
//! - a reflex dot stays on its target when the eye moves in the window
//!   (`reticle_at_infinity`);
//! - a steady view through the lens is sharp after the lens history adds
//!   jittered frames (`scope_lens_accumulates`: bicubic only);
//! - the lens makes no render image (`scope_one_view`).

mod common;
mod scope_fixture;

use common::PresentedFrame;
use genos_render::scope::{LensPose, ScopeView};
use genos_render::Renderer;
use genos_scene::{Camera, ScopeQuality, ScopeSettings};
use genos_window::Window;
use scope_fixture as sf;

const SETTLE: usize = 6;
/// Frames of a steady view before the sharpness is read.
const STEADY_FRAMES: usize = 64;
/// The steady edge through the lens may be this many times the naked edge.
const SHARP_BOUND: f64 = 2.0;

fn open() -> (std::sync::MutexGuard<'static, ()>, genos_window::Lifecycle<Renderer>) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(sf::WIDTH, sf::HEIGHT).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) = Renderer::open(window.display, window.surface, frame.width, frame.height).expect("renderer");
    (guard, genos_window::Lifecycle::new(window, renderer, permit))
}

fn settle_n(window: &mut Window, renderer: &mut Renderer, world: &genos_render::World, camera: &Camera, n: usize) -> PresentedFrame {
    let mut frame = None;
    for _ in 0..n {
        frame = Some(PresentedFrame::from_draw(window, renderer, world, camera));
    }
    frame.expect("frame")
}

/// A PPM of the frame in the test's target folder (`CARGO_TARGET_TMPDIR/scope_picture`).
fn dump(name: &str, frame: &PresentedFrame) {
    let dir = std::path::Path::new(concat!(env!("CARGO_TARGET_TMPDIR"), "/scope_picture"));
    sf::write_ppm(&dir.join(name), &frame.pixels);
}

fn base_camera() -> Camera {
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    camera.view_tan = sf::BASE_TAN;
    camera
}

/// The ACOG's 4x: two bars 3 m apart at 100 m are 4.0 +- 0.1 times their
/// naked-eye gap, seen through a hole in the optic's body, and two bars 6 m
/// apart outside the lens stay 1.0 +- 0.02 times theirs. A gap between luma
/// centroids does not move when an edge blurs.
#[test]
fn the_acog_magnifies_four_times_and_the_rest_stays_at_1x() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut camera = base_camera();
    let (mut world, body) = sf::chart_world(&camera, true);
    let side_col = sf::column_of(sf::SIDE_TAN);
    let centre_col = sf::fx(usize::try_from(sf::WIDTH / 2).expect("width"));
    renderer.set_scope(None);
    let naked = settle_n(window, renderer, &world, &camera, SETTLE);
    dump("naked_gate.ppm", &naked);
    let naked_l = naked.luma();
    let (n_centre, n_side) = (sf::bar_gap(&naked_l, centre_col, 60.0), sf::bar_gap(&naked_l, side_col, 40.0));

    // An unlit reticle: its light between the bars would pull the centroids.
    let view = sf::acog_view([0.0; 3], ScopeSettings { reticle_brightness: 0.0, ..sf::measure_settings() });
    camera.view_tan = view.render_tan();
    sf::show_body(&mut world, body, &camera, &view);
    renderer.set_scope(Some(view));
    let frame = settle_n(window, renderer, &world, &camera, SETTLE);
    dump("acog_gate.ppm", &frame);
    let l = frame.luma();
    let (centre, side) = (sf::bar_gap(&l, centre_col, 60.0), sf::bar_gap(&l, side_col, 40.0));
    let ratio = centre / n_centre;
    let side_ratio = side / n_side;
    eprintln!("scope gate: bars on the axis {n_centre:.3} px naked, {centre:.3} px through the ACOG: {ratio:.4}x; outside the lens {n_side:.3} px and {side:.3} px: {side_ratio:.4}x");
    assert!((ratio - 4.0).abs() <= 0.1, "the bars through the ACOG are {ratio:.3} times their naked gap, not 4.0 +- 0.1 (guard scope_screen_lens)");
    assert!(
        (side_ratio - 1.0).abs() <= 0.02,
        "the bars outside the lens are {side_ratio:.3} times their naked gap, not 1.0 +- 0.02: the world outside the lens zoomed (guard scope_screen_lens)"
    );
}

/// The scope shadow: with the eye 4 mm right of the axis and 15 mm past the
/// eye relief, the right of the image is dark and the left is lit, and the
/// edge of the dark crescent is where the exit-pupil model puts it (within
/// 3 pixels on three rows: the edge is curved).
#[test]
fn an_off_axis_eye_sees_the_crescent_where_the_optics_put_it() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let eye = [0.004f32, 0.0, 0.015];
    let mut camera = base_camera();
    let (r, _, _) = genos_render::scope::basis(&camera);
    camera.position += r * eye[0];
    let world = sf::wall_world(&camera);
    let settings = ScopeSettings { temporal: false, distortion: 0.0, ..sf::measure_settings() };
    renderer.set_scope(Some(sf::acog_view(eye, ScopeSettings { exit_pupil: false, ..settings })));
    let open_l = settle_n(window, renderer, &world, &camera, SETTLE).luma();
    renderer.set_scope(Some(sf::acog_view(eye, settings)));
    let frame = settle_n(window, renderer, &world, &camera, SETTLE);
    dump("crescent_gate.ppm", &frame);
    let l = frame.luma();
    let w = usize::try_from(sf::WIDTH).expect("width");
    let centre = w / 2;
    let field_px = sf::column_of(0.24) - sf::fx(centre);
    let (from, to) = (centre - sf::ix(field_px), centre + sf::ix(field_px));
    let mut worst = 0.0f64;
    for qy in [0.0f32, 0.1, -0.1] {
        let y = sf::row_of(qy);
        // The model's dark edge on this row: where no light passes (a 3 percent
        // code is far under 1 percent of the light on the display curve).
        let model = (from..to)
            .map(|x| sf::fx(x) + 0.5)
            .find(|&c| sf::pupil_model([0.004, 0.0], 0.015, [sf::tan_of_column(c), f64::from(qy)]) < 0.001)
            .unwrap_or(f64::NAN);
        let seen = sf::falls_under(&l, &open_l, y, from, to, 0.03).unwrap_or(f64::NAN);
        eprintln!("crescent gate: row q_y {qy:+.2}: dark edge at column {seen:.1}, model {model:.1}");
        worst = worst.max((seen - model).abs());
    }
    let y = sf::row_of(0.0);
    let lit = l[y * w + sf::ix(sf::column_of(-0.2))] / open_l[y * w + sf::ix(sf::column_of(-0.2))].max(1.0);
    let dark = l[y * w + sf::ix(sf::column_of(0.2))] / open_l[y * w + sf::ix(sf::column_of(0.2))].max(1.0);
    eprintln!("crescent gate: left {lit:.3}, right {dark:.3} of the open lens; edge error {worst:.1} px");
    assert!(lit > 0.95 && dark < 0.05, "no scope shadow with the eye 4 mm off: left {lit:.3}, right {dark:.3} of the open lens (guard scope_exit_pupil)");
    assert!(worst <= 3.0, "the crescent's edge is {worst:.1} px from the exit-pupil model (guard scope_exit_pupil)");

    // A closed tube hides a bright chart even if the eye lines up with it.
    let (chart, _) = sf::chart_world(&camera, false);
    let mut view = sf::acog_view([0.; 3], ScopeSettings { dirt: 1., coating: 1., ..ScopeSettings::default() });
    renderer.set_scope(Some(view));
    let visible = settle_n(window, renderer, &chart, &camera, SETTLE).luma();
    view.optic.true_field_deg = 0.;
    assert!(!view.temporal());
    renderer.set_scope(Some(view));
    let closed = settle_n(window, renderer, &chart, &camera, SETTLE);
    dump("closed_glass.ppm", &closed);
    let blocked = closed.luma();
    let row = y * w;
    let peak = |values: &[f64]| values[row + centre - 8..row + centre + 8].iter().copied().fold(0.0, f64::max);
    eprintln!("closed glass gate: chart peak {:.1} open, {:.1} closed", peak(&visible), peak(&blocked));
    assert!(peak(&visible) > 100.0);
    assert!(peak(&blocked) < 40.0, "chart or reticle shines through closed glass");
}

/// A reflex dot stays on its target at the parallax-free distance when the
/// eye moves in the window: the dot's centroid is within 1 MOA of the
/// target's for eye offsets up to 6 mm (a narrow lens, 1 MOA a pixel).
#[test]
fn the_reflex_dot_stays_on_the_target_when_the_eye_moves() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let base_tan = (4.0f32).to_radians().tan();
    let home = Camera::new(0.0, 0.0, 0.0);
    let (r, u, f) = genos_render::scope::basis(&home);
    let zero = 50.0;
    let lens = [0.0, 0.0, 0.08];
    let mut world = sf::dark_world();
    let target = home.position + f * (lens[2] + zero);
    world.objects.push(sf::mesh(sf::quad(target, r, u, [0.05, 0.05]), [0.5; 3], [0.35, 0.35, 0.35], genos_render::identity_pose(), None));
    let moa_per_px = 2.0 * base_tan / genos_math::f32_from_f64(f64::from(sf::HEIGHT)) * 10_800.0 / std::f32::consts::PI;
    let mut worst = 0.0f32;
    for offset in [[0.0f32, 0.0], [0.006, 0.0], [-0.006, 0.0], [0.0, 0.004], [0.0, -0.004], [0.004, 0.003]] {
        let mut camera = home.clone();
        camera.view_tan = base_tan;
        camera.position = home.position + r * offset[0] + u * offset[1];
        let view = ScopeView {
            optic: sf::reflex(),
            pose: LensPose {
                lens: [lens[0] - offset[0], lens[1] - offset[1], lens[2]],
                aim: [-offset[0], -offset[1], lens[2] + zero],
            },
            base_tan,
            settings: sf::measure_settings(),
        };
        let mut dark = view;
        dark.settings.reticle_brightness = 0.0;
        renderer.set_scope(Some(dark));
        let bare = settle_n(window, renderer, &world, &camera, SETTLE);
        renderer.set_scope(Some(view));
        let frame = settle_n(window, renderer, &world, &camera, SETTLE);
        let (dot, spot) = centroids(&frame, &bare);
        let gap = ((dot[0] - spot[0]).powi(2) + (dot[1] - spot[1]).powi(2)).sqrt() * moa_per_px;
        eprintln!("reflex gate: eye {offset:?} m: dot {dot:?} target {spot:?} gap {gap:.3} MOA");
        dump(&format!("reflex_{:+.0}_{:+.0}.ppm", offset[0] * 1000.0, offset[1] * 1000.0), &frame);
        worst = worst.max(gap);
    }
    assert!(worst <= 1.0, "the reflex dot leaves its target by {worst:.3} MOA when the eye moves (guard reticle_at_infinity)");
}

/// The magnified chart's edge (10-90 percent) through the ACOG after
/// `frames` frames with `settings`, and the frame.
fn lens_edge(window: &mut Window, renderer: &mut Renderer, settings: ScopeSettings, frames: usize) -> (f64, PresentedFrame) {
    let mut camera = base_camera();
    let (mut world, body) = sf::chart_world(&camera, false);
    let view = sf::acog_view([0.0; 3], settings);
    camera.view_tan = view.render_tan();
    sf::show_body(&mut world, body, &camera, &view);
    renderer.set_scope(Some(view));
    let frame = settle_n(window, renderer, &world, &camera, frames);
    let centre_col = sf::fx(usize::try_from(sf::WIDTH / 2).expect("width"));
    (sf::chart_edge(&frame.luma(), centre_col), frame)
}

/// Steady sharpness: after 64 steady frames the lens history makes the
/// magnified chart's edge at most twice the naked-eye edge (a rasterized
/// edge); one bicubic frame alone is about four times as wide.
#[test]
fn a_steady_view_through_the_lens_is_sharp_after_accumulation() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let camera = base_camera();
    let (world, _) = sf::chart_world(&camera, false);
    renderer.set_scope(None);
    let naked = settle_n(window, renderer, &world, &camera, SETTLE);
    let centre_col = sf::fx(usize::try_from(sf::WIDTH / 2).expect("width"));
    let naked_edge = sf::chart_edge(&naked.luma(), centre_col);
    let (bicubic, _) = lens_edge(window, renderer, ScopeSettings { temporal: false, ..sf::measure_settings() }, SETTLE);
    let (steady, frame) = lens_edge(window, renderer, sf::measure_settings(), STEADY_FRAMES);
    dump("sharp_gate.ppm", &frame);
    eprintln!("sharp gate: naked edge {naked_edge:.2} px; through the lens: bicubic {bicubic:.2} px, history after {STEADY_FRAMES} frames {steady:.2} px (bound {:.2})", SHARP_BOUND * naked_edge);
    assert!(
        steady <= SHARP_BOUND * naked_edge,
        "the steady edge through the lens is {steady:.2} px, over {SHARP_BOUND} times the naked {naked_edge:.2} px (guard scope_lens_accumulates)"
    );
}

/// No picture-in-picture: the lens creates no image and no image view, and
/// its only device memory is the lens history buffer (16 bytes a pixel).
#[test]
fn the_lens_makes_no_render_image() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut camera = base_camera();
    let (mut world, body) = sf::chart_world(&camera, false);
    renderer.set_scope(None);
    let _ = settle_n(window, renderer, &world, &camera, SETTLE);
    let bytes = renderer.device_bytes();
    let before = renderer.vk_traffic();
    let view = sf::acog_view([0.0; 3], sf::measure_settings());
    camera.view_tan = view.render_tan();
    sf::show_body(&mut world, body, &camera, &view);
    renderer.set_scope(Some(view));
    let _ = settle_n(window, renderer, &world, &camera, SETTLE);
    let after = renderer.vk_traffic();
    let added = renderer.device_bytes() - bytes;
    let history = u64::from(sf::WIDTH) * u64::from(sf::HEIGHT) * 16;
    eprintln!("one view gate: images {} -> {}, views {} -> {}, device bytes +{added} (history {history})", before.create_image, after.create_image, before.create_image_view, after.create_image_view);
    assert_eq!(
        (after.create_image, after.create_image_view),
        (before.create_image, before.create_image_view),
        "the lens created an image: a render target (guard scope_one_view)"
    );
    assert!(added <= history, "the lens added {added} device bytes, more than its history of {history} (guard scope_one_view)");
}

/// Entering and leaving ADS: the first frame with the lens (no history)
/// equals the settled one, and the first frame after it equals the settled
/// naked frame (mean difference under 1 code): the light's history does not
/// smear across the change, because the camera does not zoom.
#[test]
fn entering_and_leaving_ads_leave_no_trace() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let camera = base_camera();
    let (world, _) = sf::chart_world(&camera, false);
    renderer.set_scope(None);
    let naked = settle_n(window, renderer, &world, &camera, SETTLE).luma();
    renderer.set_scope(Some(sf::acog_view([0.0; 3], ScopeSettings { temporal: false, ..sf::measure_settings() })));
    let first = PresentedFrame::from_draw(window, renderer, &world, &camera).luma();
    let settled = settle_n(window, renderer, &world, &camera, SETTLE).luma();
    renderer.set_scope(None);
    let back = PresentedFrame::from_draw(window, renderer, &world, &camera).luma();
    let mean = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum::<f64>() / sf::fx(a.len());
    let (enter, leave) = (mean(&first, &settled), mean(&back, &naked));
    eprintln!("ads change gate: entering mean {enter:.4} codes, leaving mean {leave:.4} codes");
    assert!(enter < 1.0, "the first lens frame differs from the settled one by {enter:.3} codes on average");
    assert!(leave < 1.0, "the first frame after the lens differs from the settled naked one by {leave:.3} codes on average");
}

/// Centroids (x, y px) of the dot (what `frame` adds over `bare` in red)
/// and of the target (`bare`'s green), each weighted by its own signal.
fn centroids(frame: &PresentedFrame, bare: &PresentedFrame) -> ([f32; 2], [f32; 2]) {
    let w = usize::try_from(sf::WIDTH).expect("width");
    let mut dot = [0.0f64; 3];
    let mut spot = [0.0f64; 3];
    for (i, (px, under)) in frame.pixels.as_chunks::<4>().0.iter().zip(bare.pixels.as_chunks::<4>().0).enumerate() {
        let x = sf::fx(i % w) + 0.5;
        let y = sf::fx(i / w) + 0.5;
        let red = (f64::from(px[2]) - f64::from(under[2])).max(0.0);
        let grey = f64::from(under[1]);
        let red = if red > 8.0 { red } else { 0.0 };
        let grey = if grey > 8.0 { grey } else { 0.0 };
        for (acc, v) in [(&mut dot, red), (&mut spot, grey)] {
            acc[0] += v * x;
            acc[1] += v * y;
            acc[2] += v;
        }
    }
    let c = |a: [f64; 3]| [genos_math::f32_from_f64(a[0] / a[2].max(1e-9)), genos_math::f32_from_f64(a[1] / a[2].max(1e-9))];
    (c(dot), c(spot))
}

/// The lens's cost: the display pass's GPU time (`Renderer::hdr_ms`) with no
/// optic, through the ACOG at low quality and at high quality with the lens
/// history, a mean over 30 frames each. A probe: lavapipe time is a CPU's.
#[test]
fn the_lens_pass_time_is_measured() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut camera = base_camera();
    let (world, _) = sf::chart_world(&camera, false);
    let mut mean = |renderer: &mut Renderer, camera: &Camera| {
        let mut sum = 0.0;
        for _ in 0..30 {
            let _ = PresentedFrame::from_draw(window, renderer, &world, camera);
            sum += renderer.hdr_ms();
        }
        sum / 30.0
    };
    renderer.set_scope(None);
    let _ = mean(renderer, &camera);
    let bare = mean(renderer, &camera);
    let low = sf::acog_view([0.0; 3], ScopeSettings { quality: ScopeQuality::Low, ..ScopeSettings::default() });
    camera.view_tan = low.render_tan();
    renderer.set_scope(Some(low));
    let low_ms = mean(renderer, &camera);
    renderer.set_scope(Some(sf::acog_view([0.0; 3], ScopeSettings::default())));
    let high_ms = mean(renderer, &camera);
    eprintln!("scope cost: display pass {bare:.3} ms bare, {low_ms:.3} ms low, {high_ms:.3} ms high ({}x{}, {:?})", sf::WIDTH, sf::HEIGHT, renderer.gpu_kind());
    assert!(bare.is_finite() && low_ms.is_finite() && high_ms.is_finite());
}

#[test]
fn horseshoe_grows_with_power_and_only_the_centre_lights_up() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let camera = base_camera();
    let world = sf::wall_world(&camera);
    let mut view = sf::acog_view([0.; 3], ScopeSettings { temporal: false, ..sf::measure_settings() });
    view.optic.reticle = genos_render::scope::ReticleShape::parse("horseshoe").expect("reticle");
    view.optic.reticle_moa = 36.;
    let width = usize::try_from(sf::WIDTH).expect("width");
    let centre = sf::row_of(0.) * width + width / 2;
    for power in [1., 6.] {
        view.optic.magnification = power;
        view.optic.true_field_deg = 28. / power;
        view.optic.illumination = 0.;
        renderer.set_scope(Some(view));
        let dark = settle_n(window, renderer, &world, &camera, SETTLE).luma();
        view.optic.illumination = 1.;
        renderer.set_scope(Some(view));
        let lit = settle_n(window, renderer, &world, &camera, SETTLE).luma();
        let hair = centre + 37;
        assert!(lit[hair] < lit[hair + width * 6] - 20., "missing etched hair at {power}x");
        assert!((lit[hair] - dark[hair]).abs() < 5., "outer hair glows at {power}x");
        let bright = |x: usize| lit[centre + x] - dark[centre + x] > 30.;
        let far = (9..17).any(bright);
        assert_eq!(far, power > 1., "wrong angular size at {power}x");
        assert!((0..4).any(bright), "missing central aim mark at {power}x");
    }
}

/// The chart is behind the viewing eye and only visible to the remote camera.
#[test]
fn two_displays_share_a_remote_zoom_and_keep_the_middle_clear() {
    use genos_render::monitor::{MonitorView, Screen};
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let eye = base_camera();
    let (right, up, forward) = eye.basis();
    let screens = [-0.33, 0.33].map(|offset| Some(Screen {
        center: eye.position + forward + right * offset,
        right: right * 0.24,
        up: up * 0.16,
    }));
    let mut camera = eye.clone();
    camera.yaw += std::f32::consts::PI;
    camera.position += right * 10.;
    let (world, _) = sf::chart_world(&camera, false);
    let mut previous = 0;
    for (name, tan) in [("panels.ppm", 0.4), ("zoom.ppm", 0.4 / 60.)] {
        camera.view_tan = tan;
        renderer.set_monitor(Some(MonitorView { camera: camera.clone(), screens }));
        let frame = settle_n(window, renderer, &world, &eye, SETTLE);
        dump(name, &frame);
        let luma = frame.luma();
        let row = &luma[240 * 640..241 * 640];
        let lit = |line: &[f64]| line.iter().filter(|v| **v > 100.).count();
        let left = lit(&row[..300]);
        let right = lit(&row[340..]);
        assert_eq!(lit(&row[300..340]), 0);
        assert!(left.abs_diff(right) <= 2 && left > previous, "{name} left {left} right {right}");
        previous = left;
    }
}

#[test]
fn atlas_stays_on_the_display_when_the_eye_turns() {
    use genos_math::{Mat4, Vec3};
    use genos_render::{
        OverlayAtlas,
        monitor::{AtlasPanel, Screen},
    };

    let (_gpu, mut owner) = open();
    let renderer = &mut *owner.device;
    let window = &mut *owner.window;
    let mut eye = base_camera();
    let model = Mat4::from_translation(eye.position);
    let screen = Screen {
        center: -Vec3::Z,
        right: Vec3::X * 0.24,
        up: Vec3::Y * 0.16,
    };
    let mut world = sf::dark_world();
    world.objects.push(sf::mesh(
        sf::quad(screen.center, Vec3::X, Vec3::Y, [0.24, 0.16]),
        [1.; 3],
        [2.; 3],
        model.cols,
        None,
    ));
    renderer
        .set_overlay_atlas(Some(&OverlayAtlas {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
            key: 7,
        }))
        .expect("white panel");
    for (yaw, pitch, roll) in [(0., 0., 0.), (0.32, -0.18, 0.23), (-0.4, 0.13, -0.2)] {
        eye.yaw = yaw;
        eye.pitch = pitch;
        eye.roll = roll;
        world.objects.last_mut().expect("display").hidden = false;
        renderer.set_atlas_panels([None; 2]);
        let mesh = settle_n(window, renderer, &world, &eye, SETTLE).luma();
        world.objects.last_mut().expect("display").hidden = true;
        renderer.set_atlas_panels([
            Some(AtlasPanel {
                model,
                screen,
                uv: [0., 0., 1., 1.],
            }),
            None,
        ]);
        let map = settle_n(window, renderer, &world, &eye, SETTLE).luma();
        let covered = mesh.iter().filter(|v| **v > 100.).count();
        let mismatch = mesh
            .iter()
            .zip(&map)
            .filter(|(a, b)| (**a > 100.) != (**b > 100.))
            .count();
        assert!(
            covered > 1000 && mismatch < 500,
            "yaw {yaw}: {mismatch} pixels differ across {covered} display pixels"
        );
    }
}
