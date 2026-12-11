#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]
#![expect(clippy::many_single_char_names, reason = "pixel and basis math: x, y, a, b, r, u, f")]

//! Weapon optics read from the presented frame (`docs/systems/scopes.md`).
//!
//! A test chart at 100 m through the ACOG is 4 times its naked-eye width and
//! its edge stays as sharp as a rasterized edge; a reflex dot stays on its
//! target when the eye moves in the window; the lens adds no render target.
//! The knockouts (`scripts/ci-gate-knockout.sh`) are `scope_true_zoom` (a
//! screen-space upscale: the edge widens) and `reticle_at_infinity` (a dot
//! painted on the glass: it leaves the target).

mod common;

use common::PresentedFrame;
use genos_render::scope::{self, LensOptic, LensPose, ReticleShape, ScopeKind, ScopeView};
use genos_render::{DrawKind, Object, Renderer, Surface, World, Bounds, MAT_VIEWMODEL};
use genos_scene::{
    AmbientMode, Camera, DisplayTransform, ExposureMode, Floor, HdrSettings, LightingPreset,
    LightingSettings, OutputMode, Scene, ScopeSettings, Sky, Vec3,
};
use genos_window::Window;

const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;
const BASE_TAN: f32 = 0.577_350_26;
const SETTLE: usize = 6;
const CHART_AT: f32 = 100.0;
/// The chart's turn about the line of sight (radians): 8 degrees.
const SLANT: f32 = 0.139_626_34;
/// Only crossings this close to the picture's centre (pixels) are the chart's.
const NEAR_CENTRE: f64 = 80.0;

fn open() -> (std::sync::MutexGuard<'static, ()>, genos_window::Lifecycle<Renderer>) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(WIDTH, HEIGHT).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) = Renderer::open(window.display, window.surface, frame.width, frame.height).expect("renderer");
    (guard, genos_window::Lifecycle::new(window, renderer, permit))
}

fn dark_world() -> World {
    let mut scene = Scene::from_lists(
        Floor { position: Vec3::new(0.0, -1000.0, 0.0), half_x: 0.01, half_z: 0.01, color: [0.0; 3] },
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    scene.ceiling = None;
    scene.sky = Some(Sky { color: [0.0; 3] });
    let mut lighting = LightingSettings::preset(LightingPreset::High);
    lighting.cone.enabled = false;
    lighting.direct.enabled = true;
    lighting.direct.max_lights = 0;
    lighting.shadows.enabled = false;
    lighting.emissive = true;
    lighting.ambient.mode = AmbientMode::Hemisphere;
    lighting.ambient.color = [0.3, 0.3, 0.3];
    lighting.ambient.ground = [0.1, 0.1, 0.1];
    lighting.ambient.intensity = 1.0;
    scene.lighting = lighting;
    let mut hdr = HdrSettings::for_preset(LightingPreset::High);
    hdr.display = DisplayTransform::Agx;
    hdr.exposure_mode = ExposureMode::Fixed;
    hdr.ev100 = 0.0;
    hdr.bloom = false;
    hdr.output = OutputMode::Sdr;
    hdr.legacy_bytes = false;
    scene.hdr = hdr;
    let mut world = World::from_scene(scene);
    if let Some(floor) = world.objects.first_mut() {
        floor.hidden = true;
        floor.affects_light = false;
    }
    world
}

fn quad(centre: Vec3, right: Vec3, up: Vec3, half: [f32; 2]) -> Vec<[f32; 3]> {
    let c = |x: f32, y: f32| {
        let p = centre + right * x + up * y;
        [p.x, p.y, p.z]
    };
    let (a, b, cc, d) = (c(-half[0], -half[1]), c(half[0], -half[1]), c(half[0], half[1]), c(-half[0], half[1]));
    // Wound toward the eye.
    vec![a, b, cc, a, cc, d]
}

fn mesh(vertices: Vec<[f32; 3]>, color: [f32; 3], emission: [f32; 3], pose: [f32; 16], surface: Option<usize>) -> Object {
    Object {
        hidden: false,
        affects_light: false,
        bounds: Bounds { center: [0.0; 3], half: [1.0e4; 3] },
        kind: DrawKind::Mesh {
            vertices,
            normals: Vec::new(),
            texcoords: Vec::new(),
            color,
            colors: Vec::new(),
            pose,
            emission,
            surface,
        },
    }
}

/// A box in the camera's frame (x right, y up, z forward), as triangles.
fn block(lo: [f32; 3], hi: [f32; 3]) -> Vec<[f32; 3]> {
    let p = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
    let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let mut out = Vec::new();
    for f in faces {
        for t in [[f[0], f[1], f[2]], [f[0], f[2], f[3]]] {
            for i in t {
                out.push(p(i));
            }
        }
    }
    out
}

fn camera_frame_pose(camera: &Camera) -> [f32; 16] {
    let (r, u, f) = scope::basis(camera);
    let e = camera.position;
    [r.x, r.y, r.z, 0.0, u.x, u.y, u.z, 0.0, f.x, f.y, f.z, 0.0, e.x, e.y, e.z, 1.0]
}

fn acog() -> LensOptic {
    LensOptic {
        kind: ScopeKind::Magnified,
        magnification: 4.0,
        eye_relief: 0.038,
        exit_pupil: 0.008,
        true_field_deg: 7.0,
        lens_half: [0.0155, 0.0155],
        cut: [-0.001, 1.0e6],
        reticle: ReticleShape::Chevron,
        reticle_moa: 9.0,
        reticle_color: [1.0, 0.15, 0.1],
        illumination: 1.0,
        etched: true,
        tint: [0.97, 0.99, 1.0],
        distortion: 0.04,
    }
}

fn reflex() -> LensOptic {
    LensOptic {
        kind: ScopeKind::Reflex,
        magnification: 1.0,
        eye_relief: 0.08,
        exit_pupil: 0.0,
        true_field_deg: 0.0,
        lens_half: [0.010, 0.0074],
        cut: [-0.004, 0.004],
        reticle: ReticleShape::Dot,
        reticle_moa: 3.0,
        reticle_color: [1.0, 0.0, 0.0],
        illumination: 1.0,
        etched: false,
        tint: [0.98, 0.96, 0.9],
        distortion: 0.0,
    }
}

/// Luma of the presented BGRA frame.
fn luma(frame: &PresentedFrame) -> Vec<f64> {
    frame.luma()
}

/// The two places along row `y` where the luma crosses half way between the
/// row's darkest and brightest value (linear between pixels): the chart's left
/// and right edges.
fn edges(l: &[f64], y: usize) -> (f64, f64, f64, f64) {
    let w = usize::try_from(WIDTH).expect("width");
    let row = &l[y * w..(y + 1) * w];
    let lo = row.iter().copied().fold(f64::MAX, f64::min);
    let hi = row.iter().copied().fold(f64::MIN, f64::max);
    let half = f64::midpoint(lo, hi);
    let mut cross = Vec::new();
    for x in 0..w - 1 {
        let (a, b) = (row[x] - half, row[x + 1] - half);
        let at = fx(x) + a / (a - b) + 0.5;
        if a.signum() != b.signum() && (a - b).abs() > 1e-9 && (at - 0.5 * fx(w)).abs() < NEAR_CENTRE {
            cross.push(at);
        }
    }
    let left = cross.iter().copied().fold(f64::MAX, f64::min);
    let right = cross.iter().copied().fold(f64::MIN, f64::max);
    (left, right, lo, hi)
}

/// 10 to 90 percent rise of the left edge along row `y`, in pixels.
fn edge_width(l: &[f64], y: usize, left: f64, lo: f64, hi: f64) -> f64 {
    let w = usize::try_from(WIDTH).expect("width");
    let row = &l[y * w..(y + 1) * w];
    let at = |frac: f64| {
        let level = lo + frac * (hi - lo);
        let start = ix(left).saturating_sub(12);
        for x in start..start.saturating_add(24).min(w - 1) {
            let (a, b) = (row[x] - level, row[x + 1] - level);
            if a <= 0.0 && b > 0.0 {
                return fx(x) + a / (a - b) + 0.5;
            }
        }
        f64::NAN
    };
    at(0.9) - at(0.1)
}

fn settle(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) -> PresentedFrame {
    let mut frame = None;
    for _ in 0..SETTLE {
        frame = Some(PresentedFrame::from_draw(window, renderer, world, camera));
    }
    frame.expect("frame")
}

fn chart_world(camera: &Camera) -> (World, usize) {
    let mut world = dark_world();
    let (r, u, f) = scope::basis(camera);
    let centre = camera.position + f * CHART_AT;
    let (s, c) = SLANT.sin_cos();
    let (sr, su) = (r * c + u * s, u * c - r * s);
    world.objects.push(mesh(quad(centre, sr, su, [2.0, 2.0]), [1.0; 3], [2.0, 2.0, 2.0], genos_render::identity_pose(), None));
    world.surfaces.push(Surface {
        color: [0; 4],
        normal: [0; 4],
        cutoff: 0.0,
        two_sided: true,
        roughness: 0.8,
        metallic: 0.0,
        material_flags: MAT_VIEWMODEL,
    });
    let surface = world.surfaces.len() - 1;
    // The optic's body: a solid block round the lens's axis, a viewmodel.
    let mut body = mesh(block([-0.03, -0.03, 0.038], [0.03, 0.03, 0.19]), [0.2, 0.2, 0.2], [0.0; 3], camera_frame_pose(camera), Some(surface));
    body.hidden = true;
    world.objects.push(body);
    let at = world.objects.len() - 1;
    (world, at)
}

fn set_pose(world: &mut World, at: usize, pose: [f32; 16]) {
    if let DrawKind::Mesh { pose: p, .. } = &mut world.objects[at].kind {
        *p = pose;
    }
}

/// The ACOG's 4x: a 4 m chart at 100 m is 4.0 +- 0.1 times its naked-eye
/// width at the same field of view, and its edge rises within 1.5 pixels (a
/// rasterized edge, not an upscale), seen through a hole in the optic's body.
/// The lens allocates no device memory and creates no Vulkan object.
#[test]
fn the_acog_magnifies_four_times_and_stays_sharp() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    camera.view_tan = BASE_TAN;
    let (mut world, body) = chart_world(&camera);
    renderer.set_scope(None);
    let naked_frame = settle(window, renderer, &world, &camera);
    dump("naked_gate.ppm", &naked_frame);
    let naked = luma(&naked_frame);
    let bytes_naked = renderer.device_bytes();
    let traffic_naked = renderer.vk_traffic();
    let (naked_width, naked_edge, hi0, naked_rows) = chart_measure(&naked);

    let view = ScopeView {
        optic: acog(),
        pose: LensPose { lens: [0.0, 0.0, 0.038], aim: [0.0, 0.0, CHART_AT] },
        base_tan: BASE_TAN,
        settings: ScopeSettings::default(),
    };
    camera.view_tan = view.render_tan();
    world.objects[body].hidden = false;
    let pose = scope::viewmodel_pose(camera_frame_pose(&camera), &camera, view.squeeze(camera.view_tan));
    set_pose(&mut world, body, pose);
    renderer.set_scope(Some(view));
    let frame = settle(window, renderer, &world, &camera);
    let scoped = luma(&frame);
    let (scoped_width, scoped_edge, hi1, scoped_rows) = chart_measure(&scoped);
    let ratio = scoped_width / naked_width;
    eprintln!(
        "scope gate: naked width {naked_width:.3} px edge {naked_edge:.2} px ({naked_rows} rows); acog width {scoped_width:.3} px edge {scoped_edge:.2} px ({scoped_rows} rows); ratio {ratio:.4}; bytes {} -> {}",
        bytes_naked,
        renderer.device_bytes()
    );
    dump("acog_gate.ppm", &frame);
    assert!((ratio - 4.0).abs() <= 0.1, "the chart through the ACOG is {ratio:.3} times its naked width, not 4.0 +- 0.1 (guard scope_true_zoom)");
    assert!(scoped_edge <= 1.5, "the chart's edge through the ACOG rises over {scoped_edge:.2} px: an upscale, not a rasterized edge (guard scope_true_zoom)");
    assert!(hi1 > 0.8 * hi0, "the chart is not seen through the optic's body (portal): peak {hi1:.1} against {hi0:.1}");
    assert_eq!(renderer.device_bytes(), bytes_naked, "the lens allocated device memory: a render target");
    let traffic = renderer.vk_traffic();
    assert_eq!(
        (traffic.create_image, traffic.create_image_view),
        (traffic_naked.create_image, traffic_naked.create_image_view),
        "the lens created an image: a render target ({traffic_naked:?} -> {traffic:?})"
    );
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
    let (r, u, f) = scope::basis(&home);
    let zero = 50.0;
    let lens = [0.0, 0.0, 0.08];
    let mut world = dark_world();
    let target = home.position + f * (lens[2] + zero);
    world.objects.push(mesh(quad(target, r, u, [0.05, 0.05]), [0.5; 3], [0.35, 0.35, 0.35], genos_render::identity_pose(), None));
    let moa_per_px = 2.0 * base_tan / genos_math::f32_from_f64(f64::from(HEIGHT)) * 10_800.0 / std::f32::consts::PI;
    let mut worst = 0.0f32;
    for offset in [[0.0f32, 0.0], [0.006, 0.0], [-0.006, 0.0], [0.0, 0.004], [0.0, -0.004], [0.004, 0.003]] {
        let mut camera = home.clone();
        camera.view_tan = base_tan;
        camera.position = home.position + r * offset[0] + u * offset[1];
        let view = ScopeView {
            optic: reflex(),
            pose: LensPose {
                lens: [lens[0] - offset[0], lens[1] - offset[1], lens[2]],
                aim: [-offset[0], -offset[1], lens[2] + zero],
            },
            base_tan,
            settings: ScopeSettings::default(),
        };
        let mut dark = view;
        dark.settings.reticle_brightness = 0.0;
        renderer.set_scope(Some(dark));
        let bare = settle(window, renderer, &world, &camera);
        renderer.set_scope(Some(view));
        let frame = settle(window, renderer, &world, &camera);
        let (dot, spot) = centroids(&frame, &bare);
        let gap = ((dot[0] - spot[0]).powi(2) + (dot[1] - spot[1]).powi(2)).sqrt() * moa_per_px;
        eprintln!("reflex gate: eye {offset:?} m: dot {dot:?} target {spot:?} gap {gap:.3} MOA");
        dump(&format!("reflex_{:+.0}_{:+.0}.ppm", offset[0] * 1000.0, offset[1] * 1000.0), &frame);
        worst = worst.max(gap);
    }
    assert!(worst <= 1.0, "the reflex dot leaves its target by {worst:.3} MOA when the eye moves (guard reticle_at_infinity)");
}

/// Entering ADS: the first zoomed frame already equals the settled zoomed
/// frame (mean difference under 1 code): no trace of the wide frame.
#[test]
fn entering_ads_leaves_no_trace_of_the_wide_frame() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    camera.view_tan = BASE_TAN;
    let (world, _) = chart_world(&camera);
    renderer.set_scope(None);
    let _ = settle(window, renderer, &world, &camera);
    let view = ScopeView {
        optic: acog(),
        pose: LensPose { lens: [0.0, 0.0, 0.038], aim: [0.0, 0.0, CHART_AT] },
        base_tan: BASE_TAN,
        settings: ScopeSettings::default(),
    };
    camera.view_tan = view.render_tan();
    renderer.set_scope(Some(view));
    let first = luma(&PresentedFrame::from_draw(window, renderer, &world, &camera));
    let settled = luma(&settle(window, renderer, &world, &camera));
    let mean = first.iter().zip(&settled).map(|(a, b)| (a - b).abs()).sum::<f64>() / fx(first.len());
    let worst = first.iter().zip(&settled).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
    eprintln!("ads entry gate: mean {mean:.4} worst {worst:.1} codes");
    assert!(mean < 1.0, "the first zoomed frame differs from the settled one by {mean:.3} codes on average");
}

/// Centroids (x, y px) of the dot (what `frame` adds over `bare` in red)
/// and of the target (`bare`'s green), each weighted by its own signal.
fn centroids(frame: &PresentedFrame, bare: &PresentedFrame) -> ([f32; 2], [f32; 2]) {
    let w = usize::try_from(WIDTH).expect("width");
    let mut dot = [0.0f64; 3];
    let mut spot = [0.0f64; 3];
    for (i, (px, under)) in frame.pixels.as_chunks::<4>().0.iter().zip(bare.pixels.as_chunks::<4>().0).enumerate() {
        let x = fx(i % w) + 0.5;
        let y = fx(i / w) + 0.5;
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

/// A whole number as f64 (pixel counts and indices are far under 2^52).
fn fx(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The whole pixel at or below a non-negative position.
fn ix(v: f64) -> usize {
    if v.is_nan() || v < 0.0 {
        return 0;
    }
    let mut n = 0usize;
    let mut step = 1usize << 20;
    while step > 0 {
        if fx(n + step) <= v {
            n += step;
        }
        step >>= 1;
    }
    n
}

/// A binary PPM of the BGRA frame, for a person to look at, in the test's
/// own target folder (`CARGO_TARGET_TMPDIR/scope_picture`).
fn dump(name: &str, frame: &PresentedFrame) {
    let dir = concat!(env!("CARGO_TARGET_TMPDIR"), "/scope_picture");
    let mut out = format!("P6\n{WIDTH} {HEIGHT}\n255\n").into_bytes();
    for px in frame.pixels.as_chunks::<4>().0 {
        out.extend_from_slice(&[px[2], px[1], px[0]]);
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(std::path::Path::new(dir).join(name), out);
}

/// The chart's mean width (pixels) and mean 10-90 percent rise of its left
/// edge over the rows through the middle half of the chart, and the peak luma.
fn chart_measure(l: &[f64]) -> (f64, f64, f64, usize) {
    let h = usize::try_from(HEIGHT).expect("height");
    let mut rows = Vec::new();
    for y in 0..h {
        let (left, right, lo, hi) = edges(l, y);
        if left.is_finite() && right.is_finite() && right > left && hi - lo > 40.0 {
            rows.push((y, left, right, lo, hi));
        }
    }
    let n = rows.len();
    let keep = &rows[n / 4..n - n / 4];
    let width = keep.iter().map(|r| r.2 - r.1).sum::<f64>() / fx(keep.len().max(1));
    let rises: Vec<f64> = keep.iter().map(|r| edge_width(l, r.0, r.1, r.3, r.4)).filter(|v| v.is_finite()).collect();
    let rise = rises.iter().sum::<f64>() / fx(rises.len().max(1));
    let peak = keep.iter().map(|r| r.4).fold(0.0, f64::max);
    (width, rise, peak, keep.len())
}

/// The lens's cost: the display pass's GPU time (`Renderer::hdr_ms`) with no
/// optic and through the ACOG, a mean over 30 frames each. A probe, not a
/// gate: lavapipe time is not a GPU's. The numbers go to `docs/systems/scopes.md`.
#[test]
fn the_lens_pass_time_is_measured() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    camera.view_tan = BASE_TAN;
    let (world, _) = chart_world(&camera);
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
    let view = ScopeView {
        optic: acog(),
        pose: LensPose { lens: [0.0, 0.0, 0.038], aim: [0.0, 0.0, CHART_AT] },
        base_tan: BASE_TAN,
        settings: ScopeSettings::default(),
    };
    camera.view_tan = view.render_tan();
    renderer.set_scope(Some(view));
    let lens = mean(renderer, &camera);
    eprintln!("scope cost: display pass {bare:.3} ms bare, {lens:.3} ms through the ACOG ({WIDTH}x{HEIGHT}, {:?})", renderer.gpu_kind());
    assert!(bare.is_finite() && lens.is_finite());
}
