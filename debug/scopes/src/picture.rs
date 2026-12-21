//! `genos-scopes --picture`: the lens probes on a GPU (ADR 0052). It opens a
//! proof window (a private headless Weston on CI), draws the gate scenes of
//! `crates/render/tests/scope_fixture`, and reports numbers: the magnification
//! in and outside the lens, the sharpness steady and moving, the scope shadow
//! against the model, the reticle's parallax against the eye's offset, and
//! the lens pass's cost. Frames go to OUT as PPM.

use std::path::Path;

use genos_render::scope::ScopeView;
use genos_render::{Renderer, World};
use genos_scene::{Camera, ScopeQuality, ScopeSettings};
use genos_window::Window;

#[path = "../../../crates/render/tests/scope_fixture/mod.rs"]
mod sf;

/// Frames to settle a still view, and to fill the lens history.
const SETTLE: usize = 6;
const STEADY: usize = 64;
/// The moving probe: frames, and the turn per frame in lens pixels.
const MOVING: usize = 32;
/// A slow aim (a fraction of a pixel, so the history moves by a fraction)
/// and a fast one.
const MOVE_PX: [f32; 2] = [0.7, 3.3];

struct Gpu<'a> {
    window: &'a mut Window,
    renderer: &'a mut Renderer,
}

impl Gpu<'_> {
    fn frame(&mut self, world: &World, camera: &Camera) -> Result<Vec<u8>, String> {
        let _ = self.window.pump();
        self.renderer.draw(world, camera, true)?.ok_or_else(|| "no readback".to_owned())
    }

    fn settle(&mut self, world: &World, camera: &Camera, n: usize) -> Result<Vec<u8>, String> {
        let mut last = Vec::new();
        for _ in 0..n {
            last = self.frame(world, camera)?;
        }
        Ok(last)
    }

    fn hdr_mean(&mut self, world: &World, camera: &Camera) -> Result<f64, String> {
        let mut sum = 0.0;
        for _ in 0..30 {
            let _ = self.frame(world, camera)?;
            sum += self.renderer.hdr_ms();
        }
        Ok(sum / 30.0)
    }
}

fn centre_col() -> f64 {
    sf::fx(usize::try_from(sf::WIDTH / 2).unwrap_or(0))
}

/// Run the probes; one line each into `lines`, frames into `out`.
///
/// # Errors
/// No window, no renderer, or a draw fails.
pub fn probes(out: &Path, lines: &mut Vec<String>) -> Result<(), String> {
    let mut window = Window::open_proof(sf::WIDTH, sf::HEIGHT)?;
    let size = window.pump();
    let (renderer, permit) = Renderer::open(window.display, window.surface, size.width, size.height)?;
    let mut life = genos_window::Lifecycle::new(window, renderer, permit);
    let mut gpu = Gpu { window: &mut life.window, renderer: &mut life.device };
    run(&mut gpu, out, lines)
}

fn glass(gpu: &mut Gpu<'_>, out: &Path, wall: &World, camera: &Camera, lines: &mut Vec<String>) -> Result<(), String> {
    let mut frame = |eye, coating, reticle_brightness, name: &str| -> Result<Vec<f64>, String> {
        let settings = ScopeSettings { temporal: false, coating, reticle_brightness, ..sf::measure_settings() };
        gpu.renderer.set_scope(Some(sf::acog_view(eye, settings)));
        let px = gpu.settle(wall, camera, SETTLE)?;
        sf::write_ppm(&out.join(name), &px);
        Ok(sf::luma(&px))
    };
    let eye = [0.004, 0.0, 0.015];
    let clear = frame(eye, 0.0, 0.0, "bare_glass.ppm")?;
    let film = frame(eye, 1.0, 0.0, "coated_glass.ppm")?;
    let dark = frame([0.; 3], 1.0, 0.0, "unlit_marks.ppm")?;
    let lit = frame([0.; 3], 1.0, 1.0, "lit_marks.ppm")?;
    let w = usize::try_from(sf::WIDTH).unwrap_or(0);
    let y = sf::row_of(0.0);
    let above = (y - 5..y - 1).flat_map(|row| (w / 2 - 4..w / 2 + 5).map(move |col| row * w + col));
    let halo = above.map(|i| lit[i] - dark[i]).fold(0.0, f64::max);
    lines.push(format!(
        "PROBE glass: mean coating change {:.2} luma codes at 4 mm right and 15 mm back, peak halo {halo:.2} codes above the chevron",
        lens_difference(&clear, &film)
    ));
    Ok(())
}

fn run(gpu: &mut Gpu, out: &Path, lines: &mut Vec<String>) -> Result<(), String> {
    let base = {
        let mut c = Camera::new(0.0, 0.0, 0.0);
        c.view_tan = sf::BASE_TAN;
        c
    };
    let unlit = ScopeSettings { reticle_brightness: 0.0, ..sf::measure_settings() };
    // Magnification: bar gaps in and outside the lens.
    let (mut bars, body) = sf::chart_world(&base, true);
    gpu.renderer.set_scope(None);
    let naked = sf::luma(&gpu.settle(&bars, &base, SETTLE)?);
    let view = sf::acog_view([0.0; 3], unlit);
    let mut camera = base.clone();
    camera.view_tan = view.render_tan();
    sf::show_body(&mut bars, body, &camera, &view);
    gpu.renderer.set_scope(Some(view));
    let lens = gpu.settle(&bars, &camera, SETTLE)?;
    sf::write_ppm(&out.join("magnification.ppm"), &lens);
    let lens = sf::luma(&lens);
    let side = sf::column_of(sf::SIDE_TAN);
    let inside = sf::bar_gap(&lens, centre_col(), 60.0) / sf::bar_gap(&naked, centre_col(), 60.0);
    let outside = sf::bar_gap(&lens, side, 40.0) / sf::bar_gap(&naked, side, 40.0);
    lines.push(format!("PROBE magnification: {inside:.4}x through the ACOG (4.0 +- 0.1), {outside:.4}x outside the lens (1.0); camera tangent {:.4} (1x {:.4})", camera.view_tan, sf::BASE_TAN));

    // Sharpness: naked, bicubic only, history steady, history while turning.
    let (chart, body) = sf::chart_world(&base, false);
    gpu.renderer.set_scope(None);
    let naked = sf::chart_edge(&sf::luma(&gpu.settle(&chart, &base, SETTLE)?), centre_col());
    let edge = |gpu: &mut Gpu, settings: ScopeSettings, frames: usize, name: &str| -> Result<f64, String> {
        let mut world = chart.clone();
        let view = sf::acog_view([0.0; 3], settings);
        let mut camera = base.clone();
        camera.view_tan = view.render_tan();
        sf::show_body(&mut world, body, &camera, &view);
        gpu.renderer.set_scope(Some(view));
        let px = gpu.settle(&world, &camera, frames)?;
        sf::write_ppm(&out.join(name), &px);
        Ok(sf::chart_edge(&sf::luma(&px), centre_col()))
    };
    let bicubic = edge(gpu, ScopeSettings { temporal: false, ..sf::measure_settings() }, SETTLE, "bicubic.ppm")?;
    let low = edge(gpu, ScopeSettings { quality: ScopeQuality::Low, ..sf::measure_settings() }, SETTLE, "low.ppm")?;
    let steady = edge(gpu, sf::measure_settings(), STEADY, "steady.ppm")?;
    let slow = moving_edge(gpu, &chart, body, out, MOVE_PX[0], sf::measure_settings())?;
    let fast = moving_edge(gpu, &chart, body, out, MOVE_PX[1], sf::measure_settings())?;
    let low_settings = ScopeSettings { quality: ScopeQuality::Low, ..sf::measure_settings() };
    let low_slow = moving_edge(gpu, &chart, body, out, MOVE_PX[0], low_settings)?;
    let low_fast = moving_edge(gpu, &chart, body, out, MOVE_PX[1], low_settings)?;
    lines.push(format!(
        "PROBE sharpness (10-90 edge, px): naked {naked:.2}; through the lens: low {low:.2}, high bicubic {bicubic:.2}, history steady after {STEADY} frames {steady:.2} ({:.2}x naked), turning {} lens px a frame {:.2} (low {:.2}; {:.2} codes off the frame with no history), {} lens px a frame {:.2} (low {:.2}; {:.2} codes off)",
        steady / naked,
        MOVE_PX[0],
        slow.0,
        low_slow.0,
        slow.1,
        MOVE_PX[1],
        fast.0,
        low_fast.0,
        fast.1
    ));

    // The scope shadow against the model, eye 4 mm off and 15 mm back.
    let eye = [0.004f32, 0.0, 0.015];
    let mut cam = base.clone();
    let (r, _, _) = genos_render::scope::basis(&cam);
    cam.position += r * eye[0];
    let wall = sf::wall_world(&cam);
    let plain = ScopeSettings { temporal: false, distortion: 0.0, ..sf::measure_settings() };
    gpu.renderer.set_scope(Some(sf::acog_view(eye, ScopeSettings { exit_pupil: false, ..plain })));
    let open = sf::luma(&gpu.settle(&wall, &cam, SETTLE)?);
    gpu.renderer.set_scope(Some(sf::acog_view(eye, plain)));
    let shadow = gpu.settle(&wall, &cam, SETTLE)?;
    sf::write_ppm(&out.join("crescent.ppm"), &shadow);
    let shadow = sf::luma(&shadow);
    let w = usize::try_from(sf::WIDTH).unwrap_or(0);
    let c = w / 2;
    let span = sf::ix(sf::column_of(0.24) - sf::fx(c));
    let y = sf::row_of(0.0);
    let seen = sf::falls_under(&shadow, &open, y, c - span, c + span, 0.03).unwrap_or(f64::NAN);
    let model = (c - span..c + span).map(|x| sf::fx(x) + 0.5).find(|&x| sf::pupil_model([0.004, 0.0], 0.015, [sf::tan_of_column(x), 0.0]) < 0.001).unwrap_or(f64::NAN);
    lines.push(format!("PROBE scope shadow: eye 4 mm right, 15 mm back: dark from column {seen:.1}, model {model:.1} ({:+.1} px)", seen - model));

    glass(gpu, out, &wall, &base, lines)?;

    // Cost: the display pass bare, low and high.
    gpu.renderer.set_scope(None);
    let _ = gpu.hdr_mean(&chart, &base)?;
    let bare_ms = gpu.hdr_mean(&chart, &base)?;
    gpu.renderer.set_scope(Some(sf::acog_view([0.0; 3], ScopeSettings { quality: ScopeQuality::Low, ..ScopeSettings::default() })));
    let low_ms = gpu.hdr_mean(&chart, &base)?;
    gpu.renderer.set_scope(Some(sf::acog_view([0.0; 3], ScopeSettings::default())));
    let high_ms = gpu.hdr_mean(&chart, &base)?;
    lines.push(format!(
        "PROBE lens cost: display pass {bare_ms:.3} ms bare, {low_ms:.3} ms low, {high_ms:.3} ms high ({}x{}, {:?}; lavapipe is a CPU); lens history {} bytes",
        sf::WIDTH,
        sf::HEIGHT,
        gpu.renderer.gpu_kind(),
        u64::from(sf::WIDTH) * u64::from(sf::HEIGHT) * 16
    ));
    gpu.renderer.set_scope(None);
    Ok(())
}

/// The edge after `MOVING` frames of a steady turn of `speed` lens pixels a
/// frame (the camera turns; the chart stays near the middle).
fn moving_edge(gpu: &mut Gpu, chart: &World, body: usize, out: &Path, speed: f32, settings: ScopeSettings) -> Result<(f64, f64), String> {
    let mut camera = Camera::new(0.0, 0.0, 0.0);
    camera.view_tan = sf::BASE_TAN;
    let px_tan = 2.0 * sf::BASE_TAN / genos_math::f32_from_f64(f64::from(sf::HEIGHT));
    let step = speed * px_tan / 4.0;
    let half = genos_math::f32_from_f64(f64::from(u32::try_from(MOVING).unwrap_or(0)) * 0.5);
    camera.yaw -= step * half;
    let mut world = chart.clone();
    let view: ScopeView = sf::acog_view([0.0; 3], settings);
    camera.view_tan = view.render_tan();
    gpu.renderer.set_scope(Some(view));
    let mut px = Vec::new();
    for _ in 0..MOVING {
        sf::show_body(&mut world, body, &camera, &view);
        px = gpu.frame(&world, &camera)?;
        camera.yaw += step;
    }
    sf::write_ppm(&out.join(format!("moving_{}_{speed}.ppm", settings.quality.name())), &px);
    // The same last view with no history: a trail or a ghost differs from it.
    camera.yaw -= step;
    gpu.renderer.set_scope(Some(sf::acog_view([0.0; 3], ScopeSettings { temporal: false, ..settings })));
    let still = sf::luma(&gpu.settle(&world, &camera, SETTLE)?);
    let l = sf::luma(&px);
    Ok((sf::chart_edge(&l, centre_col()), lens_difference(&l, &still)))
}

/// Mean luma difference (codes) inside 90 pixels of the picture's centre.
fn lens_difference(a: &[f64], b: &[f64]) -> f64 {
    let w = usize::try_from(sf::WIDTH).unwrap_or(0);
    let (cx, cy) = (sf::fx(w / 2), sf::fx(usize::try_from(sf::HEIGHT / 2).unwrap_or(0)));
    let (mut sum, mut n) = (0.0, 0.0);
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if (sf::fx(i % w) - cx).hypot(sf::fx(i / w) - cy) < 90.0 {
            sum += (x - y).abs();
            n += 1.0;
        }
    }
    sum / n
}
