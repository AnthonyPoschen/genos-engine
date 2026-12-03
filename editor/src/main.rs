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
use genos_render::{Renderer, ScreenLine, ScreenRect};
use genos_scene::{Camera, Scene};
use genos_scene_program::DebugDock;
use genos_ui::Pointer;
use genos_window::{extent_changed, FocusGate, Window};

/// The scene the editor opens when none is named: three solids and a lamp.
const DEFAULT_SCENE: &str = "room";

const USAGE: &str = "\
genos-editor: the scene editor

  --size WxH        window size in pixels (default 1280x720)
  --mcp-port PORT   loopback MCP port (default 8765; GENOS_MCP_PORT applies
                    only when this is omitted)
  --frames N        draw N frames, write a screenshot, and quit
  --scene NAME      the scene to open (default room); the Debug pages list the rest
  --drive JSON      an editor command run once the scene is open (repeatable)
  --press X,Y       a left click at that window pixel, one per ten frames after the
                    first thirty (repeatable)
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
    scene: String,
    drive: Vec<String>,
    presses: Vec<[f32; 2]>,
}

fn options() -> Result<Option<Options>, String> {
    let mut opts = Options {
        size: (1280, 720),
        mcp_port: None,
        frames: None,
        headless: false,
        out: PathBuf::from("genos-debug").join("editor"),
        scene: DEFAULT_SCENE.to_string(),
        drive: Vec::new(),
        presses: Vec::new(),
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
            "--scene" => opts.scene = value("--scene")?,
            "--drive" => opts.drive.push(value("--drive")?),
            "--press" => {
                let text = value("--press")?;
                let (x, y) = text.split_once(',').ok_or("--press is X,Y")?;
                opts.presses.push([
                    x.parse().map_err(|_| "--press x is not a number")?,
                    y.parse().map_err(|_| "--press y is not a number")?,
                ]);
            }
            "--headless" => opts.headless = true,
            "--out" => opts.out = PathBuf::from(value("--out")?),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(Some(opts))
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
    let control = held(input, InputCode::key_control_left, InputCode::key_control_right);
    let shift = held(input, InputCode::key_shift_left, InputCode::key_shift_right);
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
    if key(InputCode::key_escape) {
        out.push(EditorKey::Clear);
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

fn held(input: &InputSystem, left: InputCode, right: InputCode) -> bool {
    input.keyboard.down(left) || input.keyboard.down(right)
}

fn place(camera: &mut Camera, editor: &Editor) {
    let orbit = editor.camera();
    camera.view_tan = genos_gizmo::DEFAULT_VIEW_TAN;
    camera.parallel_half = 0.0;
    camera.captured = false;
    camera.set_pose(orbit.eye(), orbit.yaw, orbit.pitch);
}

/// A debug page moved the camera (a checkpoint, a scene's first view): the
/// orbit follows it.
fn follow(editor: &mut Editor, camera: &Camera) {
    let orbit = editor.camera();
    let moved = (camera.position - orbit.eye()).length() > 1.0e-3
        || (camera.yaw - orbit.yaw).abs() > 1.0e-4
        || (camera.pitch - orbit.pitch).abs() > 1.0e-4;
    if moved {
        editor.look_from(camera.position, camera.yaw, camera.pitch);
    }
}

/// Who owns the pointer: the editor, or the Debug leaf. A press decides, and
/// the owner keeps it until the button is up.
#[derive(Default)]
struct Route {
    left_before: bool,
    debug_press: bool,
}

impl Route {
    fn debug_owns(&mut self, editor: &Editor, at: [f32; 2], left: bool) -> bool {
        let inside = editor
            .debug_rect()
            .is_some_and(|r| at[0] >= r[0] && at[0] < r[0] + r[2] && at[1] >= r[1] && at[1] < r[1] + r[3]);
        if left && !self.left_before {
            self.debug_press = inside;
        }
        if !left {
            self.debug_press = false;
        }
        self.left_before = left;
        self.debug_press || (inside && !left)
    }
}

/// The editor, the scene it edits, and the debug pages around it.
struct Rig {
    editor: Editor,
    dock: DebugDock,
    tools: genos_debug::Tools,
    camera: Camera,
    /// The scene both sides last agreed on. A side that differs from it changed.
    mirror: Scene,
    epoch: u64,
    route: Route,
}

impl Rig {
    /// The newer of the editor's scene and the dock's goes to the other. The
    /// editor wins a tie.
    fn reconcile(&mut self) {
        if *self.editor.scene() != self.mirror {
            self.dock.replace_scene(self.editor.scene().clone());
        } else if *self.dock.scene() != self.mirror {
            self.editor.adopt_scene(self.dock.scene().clone());
        } else {
            return;
        }
        self.mirror = self.editor.scene().clone();
    }

    /// A scene finished loading: the editor opens it as a new document.
    fn follow_epoch(&mut self) {
        if self.dock.epoch() != self.epoch {
            self.epoch = self.dock.epoch();
            self.editor.open_scene(self.dock.scene().clone());
            self.mirror = self.editor.scene().clone();
            follow(&mut self.editor, &self.camera);
        }
    }
}

fn run() -> Result<i32, String> {
    let Some(opts) = options()? else {
        return Ok(0);
    };
    let Some(mut session) = start(&opts)? else {
        return Ok(0);
    };
    loop {
        if let Some(code) = pump(&opts, &mut session)? {
            return Ok(code);
        }
    }
}

/// The window, the editor, and the debug pages, or `None` if the window closed
/// before the first frame.
fn start(opts: &Options) -> Result<Option<Session>, String> {
    let mut dock = DebugDock::open(&opts.out, &opts.scene)?;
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
        return Ok(None);
    }
    let (renderer, permit) = Renderer::open(window.display, window.surface, first.width, first.height)?;
    let mut owner = genos_window::Lifecycle::new(window, renderer, permit);
    let renderer = &mut *owner.device;
    let mut camera = Camera::opening();
    dock.opening_view(&mut camera)?;
    let mut editor = Editor::new();
    editor.open_scene(dock.scene().clone());
    editor.set_viewport([f32_of(renderer.width()), f32_of(renderer.height())]);
    follow(&mut editor, &camera);
    place(&mut camera, &editor);
    for text in &opts.drive {
        editor.drive(text)?;
    }
    // The dock still has the unedited opening scene. Put the driven
    // scene there before the first reconcile, or that step would take
    // the dock's copy as a change and wipe the drives.
    dock.replace_scene(editor.scene().clone());
    let host = genos_mcp::Host::new(editor.scene().clone(), camera.clone());
    let port = opts.mcp_port.unwrap_or_else(genos_mcp::listen_port);
    let server = genos_mcp::Server::start_on(host, port)?;
    eprintln!("genos-editor mcp {}", server.url());
    let mut tools = genos_debug::Tools::new();
    tools.set_out_dir(opts.out.join("shots"));
    let mirror = editor.scene().clone();
    let size = (renderer.width(), renderer.height());
    let mut rig = Rig { editor, dock, tools, camera, mirror, epoch: 0, route: Route::default() };
    rig.reconcile();
    Ok(Some(Session {
        owner,
        rig,
        server: Some(server),
        input: InputSystem::new(),
        focus: FocusGate::default(),
        size,
        drawn: 0,
        clock: Instant::now(),
    }))
}

struct Session {
    owner: genos_window::Lifecycle<Renderer>,
    rig: Rig,
    server: Option<genos_mcp::Server>,
    input: InputSystem,
    focus: FocusGate,
    size: (u32, u32),
    drawn: u32,
    clock: Instant,
}

/// One frame. `Some(code)` ends the run.
fn pump(opts: &Options, session: &mut Session) -> Result<Option<i32>, String> {
    let window = &mut *session.owner.window;
    let renderer = &mut *session.owner.device;
    let frame = window.pump();
    if frame.closing {
        session.server = None;
        return Ok(Some(session.rig.tools.quit_code().unwrap_or(0)));
    }
    if frame.minimized {
        wait_deadline(std::time::Duration::from_millis(16));
        return Ok(None);
    }
    if extent_changed(session.size.0, session.size.1, frame.width, frame.height) || frame.resized {
        renderer.resize(frame.width, frame.height)?;
        session.size = (renderer.width(), renderer.height());
    }
    session.rig.editor.set_viewport([f32_of(session.size.0), f32_of(session.size.1)]);
    let gated = session.focus.gate(&frame);
    session.input.begin_frame();
    window.write_devices(&mut session.input, &gated);
    let clicks = scripted_press(&opts.presses, session.drawn);
    let debug = step(&mut session.rig, &frame, &gated, &session.input, renderer, clicks)?;
    let read = sync_scene(&mut session.rig, renderer);
    let overlay = paint_frame(&mut session.rig.editor, &session.rig.tools, renderer, debug);
    session.drawn = session.drawn.saturating_add(1);
    let last = opts.frames.is_some_and(|limit| session.drawn >= limit);
    let shot = genos_mcp::take_shot_request();
    let pixels = draw_frame(&mut session.rig, renderer, &overlay, read || shot || last, shot, &mut session.clock)?;
    session.rig.dock.advance(1.0 / 60.0);
    if last {
        write_shot(&opts.out, renderer, pixels.as_deref())?;
        println!("genos-editor frames={}", session.drawn);
        session.server = None;
        return Ok(Some(0));
    }
    if let Some(code) = session.rig.tools.quit_code() {
        session.server = None;
        return Ok(Some(code));
    }
    Ok(None)
}

fn draw_frame(
    rig: &mut Rig,
    renderer: &mut Renderer,
    overlay: &[ScreenRect],
    want: bool,
    shot: bool,
    clock: &mut Instant,
) -> Result<Option<Vec<u8>>, String> {
    let now = Instant::now();
    let frame_ms = now.saturating_duration_since(*clock).as_secs_f64() * 1000.0;
    *clock = now;
    renderer.set_frame_dt(1.0 / 60.0);
    let draw_at = Instant::now();
    let pixels = renderer.draw_with_overlay(rig.dock.world(), &rig.camera, overlay, want, false)?;
    if shot {
        send_shot(renderer, pixels.as_deref());
    }
    rig.tools.after_draw(
        renderer,
        pixels.as_deref(),
        genos_debug::FrameTiming {
            frame_ms,
            draw_ms: draw_at.elapsed().as_secs_f64() * 1000.0,
            gpu_ms: None,
        },
    );
    Ok(pixels)
}

/// A scripted click: `--press` entries fire ten frames apart from frame 30,
/// each as two frames down and one up. The pointer stays on the last press
/// between and after clicks so a dropdown list is not closed by a jump to
/// the window's default pointer.
fn scripted_press(presses: &[[f32; 2]], drawn: u32) -> Option<([f32; 2], bool)> {
    let since = drawn.checked_sub(30)?;
    let slot = usize::try_from(since / 10).ok()?;
    let at = *presses.get(slot).or_else(|| presses.last())?;
    let down = slot < presses.len() && matches!(since % 10, 0 | 1);
    Some((at, down))
}

/// One frame of input: the editor's or the Debug leaf's, by who owns the
/// pointer. Returns what the debug pages draw.
fn step(
    rig: &mut Rig,
    frame: &genos_window::Frame,
    gated: &genos_window::GatedInput,
    input: &InputSystem,
    renderer: &mut Renderer,
    scripted: Option<([f32; 2], bool)>,
) -> Result<Vec<ScreenRect>, String> {
    rig.dock.pump(&mut rig.camera, renderer)?;
    rig.follow_epoch();
    let (at, left) = scripted.unwrap_or(([frame.pointer_x, frame.pointer_y], gated.mouse_left));
    let debug_owns = rig.route.debug_owns(&rig.editor, at, left);
    let mut step = editor_input(at, left, gated, input);
    if debug_owns {
        step.buttons = [false; 3];
        step.wheel = 0.0;
        step.keys.clear();
    }
    if let Err(err) = rig.editor.input(&step) {
        eprintln!("genos-editor: {err}");
    }
    place(&mut rig.camera, &rig.editor);
    let Some(rect) = rig.editor.debug_rect() else {
        return Ok(Vec::new());
    };
    let pointer = if debug_owns {
        rig.dock.pointer(input, at, left, gated.wheel_y)
    } else {
        Pointer { x: -1.0e4, y: -1.0e4, ..Pointer::default() }
    };
    if debug_owns {
        rig.dock.hotkeys(input, &mut rig.camera, &mut rig.tools, renderer)?;
    }
    let paints = rig.dock.frame(rect, pointer, &mut rig.camera, &mut rig.tools, renderer)?;
    follow(&mut rig.editor, &rig.camera);
    place(&mut rig.camera, &rig.editor);
    rig.follow_epoch();
    Ok(paints)
}

fn editor_input(
    at: [f32; 2],
    left: bool,
    gated: &genos_window::GatedInput,
    input: &InputSystem,
) -> EditorInput {
    EditorInput {
        x: at[0],
        y: at[1],
        buttons: [
            left,
            input.mouse.down(InputCode::mouse_right),
            input.mouse.down(InputCode::mouse_middle),
        ],
        wheel: gated.wheel_y,
        shift: held(input, InputCode::key_shift_left, InputCode::key_shift_right),
        ctrl: held(input, InputCode::key_control_left, InputCode::key_control_right),
        keys: keys(input),
    }
}

/// The dock rectangles, the debug pages over the Debug leaf, and the gizmo
/// strokes handed to the renderer.
fn paint_frame(
    editor: &mut Editor,
    tools: &genos_debug::Tools,
    renderer: &mut Renderer,
    debug: Vec<ScreenRect>,
) -> Vec<ScreenRect> {
    let paint = editor.paint();
    let mut overlay: Vec<ScreenRect> = paint
        .rects
        .iter()
        .map(|p| ScreenRect { x: p.x, y: p.y, w: p.w, h: p.h, color: p.color })
        .collect();
    overlay.extend(debug);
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

/// The editor's edits go to the drawn scene; an agent's and the debug
/// pages' come back. True when a debug command needs this frame read back.
fn sync_scene(rig: &mut Rig, renderer: &mut Renderer) -> bool {
    rig.reconcile();
    let read = rig.tools.before_draw(&mut genos_debug::Ctx {
        renderer,
        camera: &mut rig.camera,
        host: rig.dock.host(),
    });
    rig.reconcile();
    place(&mut rig.camera, &rig.editor);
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
