//! The editor (`genos-editor`, `make editor`): the dock with the hierarchy,
//! the viewport, the inspector, and the debug pages over the live picture.
//! A click in the viewport picks; the selection gets move, rotate, and scale
//! gizmos; each edit is one undo step. MCP is on port 8765. The mesh viewer
//! is the other binary of this package, `genos-mesh` (`make mesh`).
//!
//! The model is `genos-editor-dock`. This file is the window, the renderer,
//! and the MCP host around it. The record is `docs/systems/editor/README.md`.

use std::path::PathBuf;
use std::time::Instant;

use genos_debug::png;
use genos_editor_dock::{Editor, EditorInput, EditorKey};
use genos_input::{InputCode, InputSystem};
use genos_render::{Renderer, ScreenLine, ScreenRect, World};
use genos_scene::{Camera, Scene};
use genos_window::{extent_changed, FocusGate, Window};

const USAGE: &str = "\
genos-editor: the scene editor

  --size WxH        window size in pixels (default 1280x720)
  --mcp-port PORT   loopback MCP port (default 8765; GENOS_MCP_PORT applies
                    only when this is omitted)
  --frames N        draw N frames, write a screenshot, and quit
  --headless        open the proof window (no focus, for checks)
  --out DIR         where --frames writes editor.png (default ./genos-debug/editor)
  --help            this text
";

struct Options {
    size: (u32, u32),
    mcp_port: Option<u16>,
    frames: Option<u32>,
    headless: bool,
    out: PathBuf,
}

fn options() -> Result<Option<Options>, String> {
    let mut opts = Options {
        size: (1280, 720),
        mcp_port: None,
        frames: None,
        headless: false,
        out: PathBuf::from("genos-debug").join("editor"),
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |flag: &str| args.next().ok_or_else(|| format!("{flag} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "--size" => {
                let text = value("--size")?;
                let (w, h) = text.split_once('x').ok_or("--size is WxH")?;
                opts.size = (
                    w.parse().map_err(|_| "--size width is not a number")?,
                    h.parse().map_err(|_| "--size height is not a number")?,
                );
            }
            "--mcp-port" => {
                opts.mcp_port = Some(value("--mcp-port")?.parse().map_err(|_| "--mcp-port is not a port")?);
            }
            "--frames" => {
                opts.frames = Some(value("--frames")?.parse().map_err(|_| "--frames is not a count")?);
            }
            "--headless" => opts.headless = true,
            "--out" => opts.out = PathBuf::from(value("--out")?),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(Some(opts))
}

/// The scene the debug tools and the MCP edit tools write.
struct App {
    world: World,
}

impl genos_debug::Host for App {
    fn scene(&mut self) -> &mut Scene {
        &mut self.world.scene
    }
}

fn main() {
    genos_window::release_driver_on_process_exit();
    let code = match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("genos-editor: {err}");
            1
        }
    };
    genos_window::exit(code)
}

fn keys(input: &InputSystem) -> Vec<EditorKey> {
    let key = |code| input.keyboard.pressed(code);
    let control = input.keyboard.down(InputCode::key_control_left) || input.keyboard.down(InputCode::key_control_right);
    let shift = input.keyboard.down(InputCode::key_shift_left) || input.keyboard.down(InputCode::key_shift_right);
    let mut out = Vec::new();
    if control && key(InputCode::key_z) {
        out.push(if shift { EditorKey::Redo } else { EditorKey::Undo });
    }
    if control && key(InputCode::key_y) {
        out.push(EditorKey::Redo);
    }
    if control && key(InputCode::key_d) {
        out.push(EditorKey::Duplicate);
    }
    if key(InputCode::key_delete) {
        out.push(EditorKey::Delete);
    }
    if !control {
        for (code, action) in [
            (InputCode::key_f, EditorKey::Frame),
            (InputCode::key_w, EditorKey::Move),
            (InputCode::key_e, EditorKey::Rotate),
            (InputCode::key_r, EditorKey::Scale),
        ] {
            if key(code) {
                out.push(action);
            }
        }
    }
    out
}

fn place(camera: &mut Camera, editor: &Editor) {
    let orbit = editor.camera();
    camera.view_tan = genos_gizmo::DEFAULT_VIEW_TAN;
    camera.parallel_half = 0.0;
    camera.captured = false;
    camera.set_pose(orbit.eye(), orbit.yaw, orbit.pitch);
}

fn run() -> Result<i32, String> {
    let Some(opts) = options()? else {
        return Ok(0);
    };
    let mut editor = Editor::new();
    editor.open_demo();
    let (width, height) = opts.size;
    let mut window = if opts.headless {
        Window::open_proof_on(width, height, None)?
    } else {
        Window::open_named_on(width, height, "genos-editor", "Genos editor", None)?
    };
    window.install_seat_pump();
    Renderer::set_blocker(genos_window::seat_enter, genos_window::seat_leave);
    let first = window.pump();
    if first.closing {
        return Ok(0);
    }
    let (renderer, permit) = Renderer::open(window.display, window.surface, first.width, first.height)?;
    let mut owner = genos_window::Lifecycle::new(window, renderer, permit);
    let window = &mut *owner.window;
    let renderer = &mut *owner.device;
    let mut camera = Camera::opening();
    editor.set_viewport([f32_of(renderer.width()), f32_of(renderer.height())]);
    place(&mut camera, &editor);
    let mut app = App {
        world: World::from_scene(editor.scene().clone()),
    };
    let host = genos_mcp::Host::new(editor.scene().clone(), camera.clone());
    let port = opts.mcp_port.unwrap_or_else(genos_mcp::listen_port);
    let server = genos_mcp::Server::start_on(host, port)?;
    eprintln!("genos-editor mcp {}", server.url());
    let mut tools = genos_debug::Tools::new();
    tools.set_out_dir(opts.out.join("shots"));
    let mut input = InputSystem::new();
    let mut focus = FocusGate::default();
    let mut size = (renderer.width(), renderer.height());
    let mut drawn = 0_u32;
    let mut clock = Instant::now();
    loop {
        let frame = window.pump();
        if frame.closing {
            drop(server);
            return Ok(tools.quit_code().unwrap_or(0));
        }
        if frame.minimized {
            wait_deadline(std::time::Duration::from_millis(16));
            continue;
        }
        if extent_changed(size.0, size.1, frame.width, frame.height) || frame.resized {
            renderer.resize(frame.width, frame.height)?;
            size = (renderer.width(), renderer.height());
        }
        editor.set_viewport([f32_of(size.0), f32_of(size.1)]);
        let gated = focus.gate(&frame);
        input.begin_frame();
        window.write_devices(&mut input, &gated);
        let step = editor_input(&frame, &gated, &input);
        if let Err(err) = editor.input(&step) {
            eprintln!("genos-editor: {err}");
        }
        let read = sync_scene(&mut editor, &mut app, &mut tools, renderer, &mut camera);
        let overlay = paint_frame(&mut editor, &tools, renderer);
        drawn = drawn.saturating_add(1);
        let last = opts.frames.is_some_and(|limit| drawn >= limit);
        let shot = genos_mcp::take_shot_request();
        let want = read || shot || last;
        let now = Instant::now();
        let frame_ms = now.saturating_duration_since(clock).as_secs_f64() * 1000.0;
        clock = now;
        renderer.set_frame_dt(1.0 / 60.0);
        let draw_at = Instant::now();
        let pixels = renderer.draw_with_overlay(&app.world, &camera, &overlay, want, false)?;
        if shot {
            send_shot(renderer, pixels.as_deref());
        }
        tools.after_draw(
            renderer,
            pixels.as_deref(),
            genos_debug::FrameTiming {
                frame_ms,
                draw_ms: draw_at.elapsed().as_secs_f64() * 1000.0,
                gpu_ms: None,
            },
        );
        if last {
            write_shot(&opts.out, renderer, pixels.as_deref())?;
            println!("genos-editor frames={drawn}");
            drop(server);
            return Ok(0);
        }
        if let Some(code) = tools.quit_code() {
            drop(server);
            return Ok(code);
        }
    }
}

fn editor_input(frame: &genos_window::Frame, gated: &genos_window::GatedInput, input: &InputSystem) -> EditorInput {
    let shift = input.keyboard.down(InputCode::key_shift_left) || input.keyboard.down(InputCode::key_shift_right);
    EditorInput {
        x: frame.pointer_x,
        y: frame.pointer_y,
        buttons: [
            gated.mouse_left,
            input.mouse.down(InputCode::mouse_right),
            input.mouse.down(InputCode::mouse_middle),
        ],
        wheel: gated.wheel_y,
        shift,
        keys: keys(input),
    }
}

/// The dock rectangles, and the gizmo strokes handed to the renderer.
fn paint_frame(editor: &mut Editor, tools: &genos_debug::Tools, renderer: &mut Renderer) -> Vec<ScreenRect> {
    let paint = editor.paint();
    let mut overlay: Vec<ScreenRect> = paint
        .rects
        .iter()
        .map(|p| ScreenRect { x: p.x, y: p.y, w: p.w, h: p.h, color: p.color })
        .collect();
    overlay.extend_from_slice(tools.overlay());
    let lines: Vec<ScreenLine> = paint
        .strokes
        .iter()
        .map(|s| ScreenLine { a: s.a, b: s.b, width: s.width, color: s.color })
        .collect();
    renderer.set_overlay_lines(&lines);
    overlay
}

/// Wait out a minimized window without a fixed sleep.
fn wait_deadline(duration: std::time::Duration) {
    let deadline = Instant::now() + duration;
    let pair = (std::sync::Mutex::new(()), std::sync::Condvar::new());
    while Instant::now() < deadline {
        let guard = pair.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let remaining = deadline.saturating_duration_since(Instant::now());
        let _ = pair.1.wait_timeout(guard, remaining);
    }
}

/// The editor's edits go to the drawn scene; an agent's come back. True
/// when a debug command needs this frame read back.
fn sync_scene(editor: &mut Editor, app: &mut App, tools: &mut genos_debug::Tools, renderer: &mut Renderer, camera: &mut Camera) -> bool {
    if app.world.scene != *editor.scene() {
        app.world = World::from_scene(editor.scene().clone());
    }
    place(camera, editor);
    let read = tools.before_draw(&mut genos_debug::Ctx {
        renderer,
        camera,
        host: app,
    });
    if app.world.scene != *editor.scene() {
        editor.adopt_scene(app.world.scene.clone());
        app.world = World::from_scene(editor.scene().clone());
    }
    place(camera, editor);
    read
}

/// Answer a live `screenshot` with this frame, or ask for the next one.
fn send_shot(renderer: &Renderer, pixels: Option<&[u8]>) {
    match pixels {
        Some(px) if !px.is_empty() => {
            genos_mcp::finish_shot(&png::encode_png(renderer.width(), renderer.height(), px));
        }
        _ => genos_mcp::requeue_shot(),
    }
}

/// `--frames`: the last frame as `<out>/editor.png`.
fn write_shot(out: &std::path::Path, renderer: &Renderer, pixels: Option<&[u8]>) -> Result<(), String> {
    let Some(px) = pixels else {
        return Err("the last frame was not read back".into());
    };
    std::fs::create_dir_all(out).map_err(|err| err.to_string())?;
    let path = out.join("editor.png");
    png::write_png(&path, renderer.width(), renderer.height(), px)?;
    println!("genos-editor wrote {}", path.display());
    Ok(())
}

fn f32_of(value: u32) -> f32 {
    u16::try_from(value).map_or(f32::from(u16::MAX), f32::from)
}
