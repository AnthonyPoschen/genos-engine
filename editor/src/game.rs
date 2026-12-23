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
    let mut frames = None;
    let mut anisotropy = None;
    let mut aa = None;
    let mut args = env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{title}\n  --aa MODE   override project AA with off, fxaa, taa, fsr or dlaa at native resolution\n  --material-anisotropy N  texture filtering at 4, 8 (default) or 16. Overrides materials.txt in the game resources.\n  --frames N  save game.png after N frames and exit\n  --out DIR   session and screenshot directory (default {})", out.display());
                return Ok(());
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
    let materials = super::materials::load(anisotropy.as_deref())?;
    let mut live = LiveScene::open_game(root, scene, &out)?;
    let mut camera = Camera::opening();
    live.opening_view(&mut camera)?;
    let mut project = open(&mut live)?;
    let mut window = Display::read(project.as_ref()).open(id, title)?;
    window.install_seat_pump();
    Renderer::set_blocker(genos_window::seat_enter, genos_window::seat_leave);
    let first = window.pump();
    if first.closing {
        return Ok(());
    }
    let (renderer, permit) =
        Renderer::open_with_cache(window.display, window.surface, first.width, first.height, &out.join("pipeline-cache"))?;
    let mut owner = Lifecycle::new(window, renderer, permit);
    owner.device.set_material_settings(materials);
    play(
        &mut owner,
        &mut live,
        &mut camera,
        project.as_mut(),
        aa,
        frames,
        &out,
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
    if frame.resized
        || genos_window::extent_changed(
            renderer.width(),
            renderer.height(),
            frame.width,
            frame.height,
        )
    {
        renderer.resize(frame.width, frame.height)?;
    }
    Ok(true)
}

fn play(
    owner: &mut Lifecycle<Renderer>,
    live: &mut LiveScene,
    camera: &mut Camera,
    project: &mut dyn Preview,
    aa: Option<genos_render::Antialias>,
    mut frames: Option<u32>,
    out: &Path,
) -> Result<(), String> {
    let (window, renderer) = (&mut *owner.window, &mut *owner.device);
    let mut focus = FocusGate::default();
    let mut input = InputSystem::new();
    let mut pointer = PointerLock::default();
    let mut clock = Instant::now();
    let mut sound = Sound::project(None);
    let session = Instant::now();
    let mut next_report = Duration::ZERO;
    let launch_filter = renderer.material_settings().anisotropy;
    let default_aa = renderer.antialias();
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
        let view = project.update(live, controls)?;
        if project.exit_requested() {
            break;
        }
        super::preview::apply_graphics(renderer, Some(project), launch_filter, default_aa, aa);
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
        let pixels = if let Some(screen) = project.screen() {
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
        };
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
