#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]

//! Presented-frame gates for the streamed material atlas
//! (`scripts/ci-gate-knockout.sh`).
//!
//! ```text
//! cargo test -p genos-render --test atlas_stream -- --test-threads=1 --nocapture
//! ```
//!
//! - `a_far_fine_draw_is_sharp_beside_a_near_coarse_one`: two draws share the
//!   colour atlas. The near one has large texels, the far one fine texels. The
//!   far one must keep its fine checker (guard `atlas_finest_draw`).
//! - `a_coarse_resident_mip_draws_a_ramp_not_a_step`: a mip bias holds the
//!   atlas at a coarse mip. A black and white edge must draw as a ramp, not a
//!   step (guard `atlas_linear_stretch`).

#[path = "common/card.rs"]
mod card;
mod common;

use card::{card, empty_world};
use common::PresentedFrame;
use genos_render::{
    DebugView, Renderer, ViewMode, World,
    ATLAS_FINEST_DRAW, ATLAS_LINEAR_STRETCH,
};
use genos_scene::Camera;
use genos_window::Window;

/// Window size. The picture is graded in these pixels.
const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;
/// Side of each image in the atlas, in texels.
const IMAGE: u32 = 128;
/// Frames drawn before the grade, so the streamer reaches the wanted mip.
const SETTLE_FRAMES: usize = 90;
/// The camera eye: x = 0, z = 4, at the scene's eye height.
const EYE_Z: f32 = 4.0;
/// The far card sits this far from the eye; the near card at one metre.
const FAR_Z: f32 = 2.0;
const NEAR_Z: f32 = 3.0;

fn open() -> (
    std::sync::MutexGuard<'static, ()>,
    genos_window::Lifecycle<Renderer>,
) {
    static GPU: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = GPU
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut window = Window::open_proof(WIDTH, HEIGHT).expect("proof window");
    let frame = window.pump();
    let (renderer, permit) =
        Renderer::open(window.display, window.surface, frame.width, frame.height)
            .expect("renderer");
    (
        guard,
        genos_window::Lifecycle::new(window, renderer, permit),
    )
}

/// A square image: `texel(x, y)` is true for white, false for black.
fn image(texel: impl Fn(u32, u32) -> bool) -> Vec<u8> {
    let mut rgba = Vec::new();
    for y in 0..IMAGE {
        for x in 0..IMAGE {
            let value = if texel(x, y) { 255 } else { 0 };
            rgba.extend_from_slice(&[value, value, value, 255]);
        }
    }
    rgba
}

fn eye_height(camera: &Camera) -> f32 {
    camera.position.y
}

fn settle(window: &mut Window, renderer: &mut Renderer, world: &World, camera: &Camera) -> PresentedFrame {
    renderer.set_debug_view(DebugView {
        mode: ViewMode::Albedo,
        lamp: 0,
    });
    let mut frame = None;
    for _ in 0..SETTLE_FRAMES {
        frame = Some(PresentedFrame::from_draw(window, renderer, world, camera));
    }
    frame.expect("settled frame")
}

/// Luma of the pixels in the box `[x0, x1) x [y0, y1)`.
fn region(frame: &PresentedFrame, x0: usize, x1: usize, y0: usize, y1: usize) -> Vec<f64> {
    let luma = frame.luma();
    let width = usize::try_from(WIDTH).unwrap_or(0);
    let mut out = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            if let Some(value) = luma.get(y * width + x) {
                out.push(*value);
            }
        }
    }
    out
}

fn deviation(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let count = f64::from(u32::try_from(values.len()).unwrap_or(u32::MAX));
    let mean = values.iter().sum::<f64>() / count;
    (values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / count).sqrt()
}

fn probe_lines(renderer: &Renderer) -> String {
    renderer.stream_probe().lines().join("; ")
}

/// The far card's checker survives a near card with large texels on the same atlas.
///
/// The far card shows 64 texels of 2-texel cells over about 128 pixels: mip 0.
/// The near card shows its whole image over about 16 pixels: mip 3. At mip 2
/// and coarser the checker is flat grey. Knocking out `atlas_finest_draw`
/// lets the nearer card set the atlas's mip.
#[test]
fn a_far_fine_draw_is_sharp_beside_a_near_coarse_one() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let camera = Camera::new(0.0, EYE_Z, 0.0);
    let y = eye_height(&camera);
    let mut world = empty_world();
    let checker = world
        .add_color_surface(IMAGE, IMAGE, image(|x, y| (x / 2 + y / 2) % 2 == 0))
        .expect("checker surface");
    let plain = world
        .add_color_surface(IMAGE, IMAGE, image(|x, _| x < IMAGE / 2))
        .expect("plain surface");
    world.objects.push(card(checker, 0.0, y, FAR_Z, 1.6, 0.5));
    world.objects.push(card(plain, -0.6, y + 0.2, NEAR_Z, 0.1, 1.0));
    let frame = settle(window, renderer, &world, &camera);
    let middle = region(&frame, 130, 190, 60, 120);
    let spread = deviation(&middle);
    let probe = probe_lines(renderer);
    eprintln!("atlas finest gate: checker spread {spread:.1} (> 40 passes); {probe}");
    assert!(
        spread > 40.0,
        "the far checker drew flat at a coarse mip (guard {ATLAS_FINEST_DRAW}): spread {spread:.1}; {probe}"
    );
}

/// A coarse resident mip stretches with linear filtering.
///
/// The card shows a black left half and a white right half, held at mip 4
/// (8 texels across) by a mip bias. Mip 4 keeps the edge on a texel border,
/// so a nearest stretch draws a step one or two pixels wide; a linear stretch
/// draws a ramp about one texel of that mip (16 atlas texels) wide.
#[test]
fn a_coarse_resident_mip_draws_a_ramp_not_a_step() {
    let (_gpu, mut owner) = open();
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut settings = renderer.material_settings();
    settings.mip_bias = 4.0;
    renderer.set_material_settings(settings);
    let camera = Camera::new(0.0, EYE_Z, 0.0);
    let y = eye_height(&camera);
    let mut world = empty_world();
    let halves = world
        .add_color_surface(IMAGE, IMAGE, image(|x, _| x >= IMAGE / 2))
        .expect("halves surface");
    world.objects.push(card(halves, 0.0, y, FAR_Z, 1.6, 1.0));
    let frame = settle(window, renderer, &world, &camera);
    let row = region(&frame, 100, 220, 90, 91);
    let low = row.iter().copied().fold(f64::MAX, f64::min);
    let high = row.iter().copied().fold(f64::MIN, f64::max);
    let span = high - low;
    let ramp = row
        .iter()
        .filter(|v| **v > low + span * 0.2 && **v < high - span * 0.2)
        .count();
    let probe = probe_lines(renderer);
    eprintln!("atlas stretch gate: ramp {ramp} px (>= 6 passes), span {span:.1}; {probe}");
    assert!(
        span > 100.0 && ramp >= 6,
        "the coarse edge drew as a step (guard {ATLAS_LINEAR_STRETCH}): ramp {ramp} px, span {span:.1}; {probe}"
    );
}
