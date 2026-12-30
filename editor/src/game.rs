mod loading;
mod profile;
mod display;
use display::{Display, Output};
use super::{
    f32_of,
    preview::{Controls, LiveScene, OpenPreview, PlayMenu, Preview, ScreenInput},
    sound::Sound,
    PointerLock,
};
use genos_input::{InputCode, InputSystem};
use genos_render::{Renderer, ScreenRect};
use genos_scene::Camera;
use genos_window::{FocusGate, Lifecycle, Window};
use std::{
    env,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Start the project's Play session directly from an installed directory.
pub fn launch_game(id: &str, title: &str, scene: &str, open: OpenPreview) -> ! {
    launch_game_with_output(id, title, scene, open, PathBuf::from("genos-debug/game"))
}

/// Start an installed game with a project-selected writable output directory.
pub fn launch_game_with_output(id: &str, title: &str, scene: &str, open: OpenPreview, out: PathBuf) -> ! {
    genos_window::release_driver_on_process_exit();
    match run(id, title, Path::new(scene), open, out) {
        Ok(()) => genos_window::exit(0),
        Err(error) => {
            eprintln!("{title}: {error}");
            genos_window::exit(1)
        }
    }
}

fn run(id: &str, title: &str, scene: &Path, open: OpenPreview, mut out: PathBuf) -> Result<(), String> {
    let mut profile = false;
    let mut render_scale = 100;
    let mut frames = None;
    let mut anisotropy = None;
    let mut aa = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{title}\n  --aa MODE   override project AA with off, fxaa, taa2x, taa4x, taa8x (taa), fsr or dlaa at the render resolution\n  --render-scale N  render SDR at 50 to 100 percent of window size, including UI (default 100). HDR-capable surfaces stay native.\n  --material-anisotropy N  texture filtering at 4, 8 (default) or 16. Overrides materials.txt in the game resources.\n  --performance-profile  record CPU, GPU and memory samples in performance-profile.log\n  --frames N  save game.png after N frames and exit\n  --out DIR   session and screenshot directory (default {})", out.display());
                return Ok(());
            }
            Some("--performance-profile") => profile = true,
            Some("--render-scale") => {
                render_scale = args.next().and_then(|n| n.to_str()?.parse::<u32>().ok())
                    .filter(|n| (50..=100).contains(n))
                    .ok_or("--render-scale needs a percentage from 50 to 100")?;
            }
            Some("--aa") => {
                let value = args.next().and_then(|n| n.into_string().ok()).ok_or("--aa needs a value")?;
                aa = Some(genos_render::Antialias::parse(&value)?);
            }
            Some("--material-anisotropy") => {
                anisotropy = Some(args.next().and_then(|n| n.into_string().ok())
                    .ok_or("--material-anisotropy needs a value")?);
            }
            Some("--frames") => {
                frames = Some(
                    args.next()
                        .and_then(|n| n.to_str()?.parse::<u32>().ok())
                        .filter(|n| *n > 0)
                        .ok_or("--frames needs a positive count")?,
                );
            }
            Some("--out") => {
                out = std::path::absolute(args.next().ok_or("--out needs a directory")?)
                    .map_err(|e| e.to_string())?;
            }
            _ => return Err(format!("unknown argument {}", arg.to_string_lossy())),
        }
    }
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let root = exe.parent().ok_or("missing game directory")?;
    #[cfg(target_os = "macos")]
    let resources = root.parent().map(|dir| dir.join("Resources"));
    #[cfg(target_os = "macos")]
    let root = resources.as_deref().filter(|dir| root.ends_with("Contents/MacOS") && dir.is_dir()).unwrap_or(root);
    env::set_current_dir(root).map_err(|e| e.to_string())?;
    let started = Instant::now();
    let mut window = Display::opening().open(id, title)?;
    window.install_seat_pump();
    Renderer::set_blocker(genos_window::seat_enter, genos_window::seat_leave);
    let first = window.pump();
    if first.closing {
        return Ok(());
    }
    let mut owner = loading::open(window, title, first.width, first.height, &out)?;
    let materials = super::materials::load(anisotropy.as_deref())?;
    let Some((mut live, mut camera)) = loading::load(&mut owner, title, root, scene, &out, started)? else {
        return Ok(());
    };
    let mut project = open(&mut live)?;
    live.log_session(&format!("startup play_ms={}", started.elapsed().as_millis()));
    owner.device.set_render_scale(render_scale)?;
    owner.device.set_material_settings(materials);
    play(
        &mut owner,
        &mut live,
        &mut camera,
        project.as_mut(),
        aa,
        frames,
        &out,
        profile,
    )
}

fn prepare_frame(
    window: &mut Window,
    renderer: &mut Renderer,
    frame: &genos_window::Frame,
    sound: Option<&Sound>,
    pointer: &mut PointerLock,
) -> Result<bool, String> {
    let active = frame.focused && !frame.minimized;
    if let Some(sound) = sound {
        sound.output.mute(!active);
    }
    if frame.minimized {
        pointer.follow(window, false, [0.; 2]);
        super::wait_deadline(Duration::from_millis(16));
        return Ok(false);
    }
    let [width, height] = renderer.surface_extent();
    if frame.resized
        || genos_window::extent_changed(
            width,
            height,
            frame.width,
            frame.height,
        )
    {
        renderer.resize(frame.width, frame.height)?;
    }
    Ok(true)
}

fn gpu_event(
    live: &mut LiveScene,
    log: &mut Option<std::io::BufWriter<std::fs::File>>,
    bytes: &mut usize,
    event: &str,
) {
    use std::io::Write;
    live.log_session(event);
    if let Some(writer) = log {
        *bytes += event.len() + 1;
        let _ = writeln!(writer, "{event}").and_then(|()| writer.flush());
    }
}

fn play(
    owner: &mut Lifecycle<Renderer>,
    live: &mut LiveScene,
    camera: &mut Camera,
    project: &mut dyn Preview,
    aa: Option<genos_render::Antialias>,
    mut frames: Option<u32>,
    out: &Path,
    profile: bool,
) -> Result<(), String> {
    let (window, renderer) = (&mut *owner.window, &mut *owner.device);
    use std::io::Write;
    let mut log = if profile {
        let path = out.join("performance-profile.log");
        let file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut writer = std::io::BufWriter::new(file);
        writeln!(writer, "{}\n{}", profile::hardware(), renderer.take_performance_samples().unwrap_or_default()).map_err(|e| e.to_string())?;
        writeln!(writer, "CPU_US elapsed wall times include waits. GPU_MS samples arrive after the flight fence.").map_err(|e| e.to_string())?;
        Some(writer)
    } else {
        None
    };
    let mut bytes = 0usize;
    let mut previous = None;
    let mut next_memory = Duration::ZERO;
    let mut was_scoped = false;
    let mut focus = FocusGate::default();
    let mut input = InputSystem::new();
    let mut pointer = PointerLock::default();
    let mut clock = Instant::now();
    let mut sound = Sound::project(None);
    let session = Instant::now();
    let mut next_report = Duration::ZERO;
    let launch_filter = renderer.material_settings().anisotropy;
    let mut menu = None;
    let mut output = Output::default();
    loop {
        let started = Instant::now();
        let elapsed = session.elapsed();
        if elapsed >= next_report {
            let audio = genos_audio::output::stats().map_or_else(
                || genos_audio::output::open_error().unwrap_or_else(|| "inactive".into()),
                |stats| format!("{stats:?}"),
            );
            live.log_session(&format!("audio t={}s environment={} {audio}", elapsed.as_secs(), sound.is_some()));
            live.log_session(&renderer.memory_report());
            next_report = elapsed + Duration::from_secs(10);
        }
        output.apply(window, renderer, Display::read(project))?;
        let frame = window.pump();
        if frame.closing {
            break;
        }
        if !prepare_frame(window, renderer, &frame, sound.as_ref(), &mut pointer)? {
            continue;
        }
        let active = frame.focused;
        let gated = focus.gate(&frame);
        input.begin_frame();
        window.write_devices(&mut input, &gated);
        input.poll_gamepads();
        let at = [frame.pointer_x, frame.pointer_y];
        let size = [renderer.width(), renderer.height()];
        let viewport = size.map(f32_of);
        let (position, motion) = pointer.input(at, &gated);
        let surface = renderer.surface_extent();
        let position = picture_position(position, surface, size);
        let look = if active && (project.capture_mouse() || input.mouse.down(InputCode::mouse_right)) {
            super::preview::mouse_look(motion.unwrap_or_default())
        } else {
            [0.; 2]
        };
        let dt = clock.elapsed().as_secs_f32().min(0.1);
        clock = Instant::now();
        let mut controls = Controls::sample(dt, active.then_some(&input), look);
        controls.screen = ScreenInput {
            size,
            position,
            down: gated.mouse_left,
            right_down: active && input.mouse.down(InputCode::mouse_right),
            wheel: gated.wheel_y,
        };
        if active && input.mouse.pressed(InputCode::mouse_left) {
            controls.menu_choice = PlayMenu::game_overlay(menu.as_ref(), "", viewport, position).1;
        }
        let update = log.as_ref().map(|_| Instant::now());
        project.graphics_capabilities(renderer);
        let view = project.update(live, controls)?;
        if project.exit_requested() {
            break;
        }
        let scene = log.as_ref().map(|_| Instant::now());
        super::preview::apply_graphics(renderer, Some(project), launch_filter, aa);
        view.apply_to(camera, project.camera_roll());
        super::preview::pump_scene(live, camera, renderer, Some(project))?;
        if let Some(sound) = &mut sound {
            sound.update_project(camera, live, project, dt);
        }
        menu = project.menu();
        let looking = active
            && project.screen().is_none()
            && !project.has_overlay()
            && menu.is_none()
            && (project.capture_mouse() || input.mouse.down(InputCode::mouse_right));
        pointer.follow(window, looking, at);
        let last = frames == Some(1);
        renderer.set_frame_dt(dt);
        let scoped = project.scope().is_some();
        let world = project.world().unwrap_or_else(|| live.world());
        let transition = project.screen().is_none() && (renderer.materials_changed(world) || scoped != was_scoped);
        if transition {
            let color = &world.color_atlas;
            let normal = &world.normal_atlas;
            let event = format!(
                "GPU_BEGIN scoped={scoped} preview={} color={:x}/{}x{} normal={:x}/{}x{} {}",
                project.world().is_some(), color.key, color.width, color.height,
                normal.key, normal.width, normal.height, renderer.memory_report(),
            );
            gpu_event(live, &mut log, &mut bytes, &event);
        }
        was_scoped = scoped;
        let render = log.as_ref().map(|_| Instant::now());
        let pixels = (|| -> Result<_, String> {
            Ok(if let Some(screen) = project.screen() {
                renderer.set_overlay_lines(&[]);
                renderer.set_overlay_quads(&[]);
                renderer.present_pixels(size[0], size[1], screen)?;
                last.then(|| screen.to_vec())
            } else if project.has_overlay() {
                super::preview::draw_quads(renderer, Some(project), viewport)?;
                let (rects, lines) = project.overlay(viewport).unwrap_or_default();
                renderer.set_overlay_lines(&lines);
                let world = project.world().unwrap_or_else(|| live.world());
                renderer.draw_with_overlay(world, camera, &rects, last, false)?
            } else {
                renderer.set_overlay_lines(&[]);
                super::preview::draw_quads(renderer, Some(project), viewport)?;
                let overlay = menu_overlay(menu.as_ref(), &view.hint, viewport, position);
                renderer.draw_with_overlay(live.world(), camera, &overlay, last, false)?
            })
        })();
        let allocation = renderer.take_allocation_failure();
        if pixels.is_err() || allocation.is_some() {
            let event = format!("GPU_DIAGNOSTIC scoped={scoped} error={:?} {} {}",
                pixels.as_ref().err(), allocation.as_deref().unwrap_or(""), renderer.memory_report());
            gpu_event(live, &mut log, &mut bytes, &event);
        }
        let pixels = pixels?;
        if let (Some(writer), Some(update), Some(scene), Some(render)) =
            (&mut log, update, scene, render)
        {
            let end = Instant::now();
            let interval = started.duration_since(previous.replace(started).unwrap_or(started));
            let samples = renderer.take_performance_samples().unwrap_or_default();
            let mut row = format!(
                "CPU_US t={} interval={} input={} update={} scene={} render={} size={}x{} preview={} scoped={} surface={}x{}\n{}",
                elapsed.as_micros(), interval.as_micros(), (update - started).as_micros(),
                (scene - update).as_micros(), (render - scene).as_micros(), (end - render).as_micros(),
                size[0], size[1], project.world().is_some(), project.scope().is_some(), surface[0], surface[1], samples
            );
            let flush = transition || elapsed >= next_memory;
            if flush {
                use std::fmt::Write as _;
                let _ = writeln!(row, "SETTINGS vsync={:?} fps_limit={:?} distance={:?} shadows={:?} aa={:?} anisotropy={:?}",
                    project.vsync(), project.fps_limit(), project.draw_distance(), project.shadow_quality(),
                    renderer.antialias(), renderer.material_settings().anisotropy);
                row.push_str(&renderer.memory_report());
                row.push('\n');
                next_memory = elapsed + Duration::from_secs(1);
            }
            bytes += row.len();
            let full = bytes >= 64 * 1024 * 1024;
            if full {
                row.push_str("Recording stopped at 64 MiB.\n");
            }
            if writer.write_all(row.as_bytes()).is_err() || (flush && writer.flush().is_err()) || full {
                renderer.stop_performance_samples();
                log = None;
            }
        }
        if last {
            genos_debug::png::write_png(
                &out.join("game.png"),
                size[0],
                size[1],
                &pixels.ok_or("no frame readback")?,
            )?;
            break;
        }
        if let Some(count) = &mut frames {
            *count -= 1;
        }
        live.advance(dt);
        output.pace(started);
    }
    project.leave(live);
    Ok(())
}

fn menu_overlay(
    menu: Option<&PlayMenu>,
    hint: &str,
    viewport: [f32; 2],
    position: [f32; 2],
) -> Vec<ScreenRect> {
    let (paints, _) = PlayMenu::game_overlay(menu, hint, viewport, position);
    paints
        .into_iter()
        .map(|p| ScreenRect {
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            color: p.color,
        })
        .collect()
}

// Raw mouse deltas stay in device units. Only absolute hit testing follows
// the resolution of the rendered overlay.
fn picture_position(at: [f32; 2], surface: [u32; 2], picture: [u32; 2]) -> [f32; 2] {
    if surface == picture {
        return at;
    }
    std::array::from_fn(|i| at[i] * f32_of(picture[i]) / f32_of(surface[i].max(1)))
}

#[test]
fn scaled_overlay_keeps_the_same_pointer_target_after_resize() {
    assert_eq!(picture_position([640., 360.], [1280, 720], [960, 540]), [480., 270.]);
    assert_eq!(picture_position([1720., 684.5], [3440, 1369], [2580, 1027]), [1290., 513.5]);
}
