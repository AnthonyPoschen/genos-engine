//! Keep the OS event loop and Vulkan on the window thread during scene construction.
use super::{
    f32_of, Camera, Duration, Instant, Lifecycle, LiveScene, Path, Renderer, ScreenRect, Window,
};

pub(super) fn open(
    window: Window,
    title: &str,
    width: u32,
    height: u32,
    out: &Path,
) -> Result<Lifecycle<Renderer>, String> {
    let (renderer, permit) = Renderer::open_with_loading(
        window.display,
        window.surface,
        width,
        height,
        &overlay(title, width, height, Duration::ZERO),
        &out.join("pipeline-cache"),
    )?;
    Ok(Lifecycle::new(window, renderer, permit))
}

pub(super) fn load(
    owner: &mut Lifecycle<Renderer>,
    title: &str,
    root: &Path,
    scene: &Path,
    out: &Path,
    started: Instant,
) -> Result<Option<(LiveScene, Camera)>, String> {
    let ready = started.elapsed();
    let (root, scene, out) = (root.to_owned(), scene.to_owned(), out.to_owned());
    let worker = std::thread::Builder::new()
        .name("genos-game-load".into())
        .stack_size(16 << 20)
        .spawn(move || {
            let mut live = LiveScene::open_game(&root, &scene, &out)?;
            let mut camera = Camera::opening();
            live.opening_view(&mut camera)?;
            Ok::<_, String>((live, camera))
        })
        .map_err(|e| e.to_string())?;
    let mut frames = 0u64;
    let renderer = &mut *owner.device;
    loop {
        let tick = Instant::now();
        let frame = owner.window.pump();
        if frame.closing {
            return Ok(None);
        }
        if worker.is_finished() {
            let (mut live, camera) = worker.join().map_err(|_| "Scene loader panicked")??;
            live.log_session(&format!(
                "startup renderer_ms={} scene_ms={} loading_frames={frames}",
                ready.as_millis(),
                started.elapsed().as_millis()
            ));
            return Ok(Some((live, camera)));
        }
        if !frame.minimized && frame.width != 0 && frame.height != 0 {
            if renderer.surface_extent() != [frame.width, frame.height] {
                renderer.resize(frame.width, frame.height)?;
            }
            renderer.present_loading(&overlay(
                title,
                renderer.width(),
                renderer.height(),
                started.elapsed(),
            ))?;
            frames += 1;
        }
        crate::wait_deadline(Duration::from_millis(33).saturating_sub(tick.elapsed()));
    }
}

fn overlay(title: &str, width: u32, height: u32, elapsed: Duration) -> Vec<ScreenRect> {
    let (w, h) = (f32_of(width), f32_of(height));
    let mut rects = vec![ScreenRect {
        x: 0.,
        y: 0.,
        w,
        h,
        color: [0.045, 0.068, 0.083],
    }];
    let cx = (w * 0.5).round();
    let cy = (h * 0.5).round();
    let accent = [0.94, 0.68, 0.28];
    let phase = elapsed.as_secs_f32() * std::f32::consts::TAU;
    for i in 0..16 {
        let fraction = f32_of(i) / 16.;
        let (sin, cos) = (phase - std::f32::consts::TAU * fraction).sin_cos();
        rects.push(ScreenRect {
            x: (cx + sin * 21.).round() - 2.,
            y: (cy - cos * 21.).round() - 2.,
            w: 5.,
            h: 5.,
            color: accent.map(|v| v * (1. - fraction * 0.85)),
        });
    }
    let mut label = |text: &str, y: f32, scale: f32, color| {
        let (marks, width) = genos_ui::small_text(text, 0., 0., color);
        let x = (cx - width * scale * 0.5).round();
        rects.extend(marks.into_iter().map(|m| ScreenRect {
            x: x + m.x * scale,
            y: y + m.y * scale,
            w: m.w * scale,
            h: m.h * scale,
            color: m.color,
        }));
    };
    label(&title.to_uppercase(), cy - 85., 3., [0.90, 0.93, 0.94]);
    label("LOADING", cy + 53., 2., [0.58, 0.68, 0.72]);
    if genos_render::Antialias::Dlaa.installed() {
        label("NVIDIA RTX - DLSS SDK", h - 38., 1., [0.58, 0.68, 0.72]);
    }
    rects
}
