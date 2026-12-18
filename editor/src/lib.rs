//! The editor (`genos-editor`, `make editor`) opens on a full-window scene.
//! Find locates scene objects and project assets. Select an object for
//! inspection, movement and agent tools. MCP is on port 8765. The mesh viewer
//! is the other binary of this package, `genos-mesh` (`make mesh`).
//!
//! The model is `genos-editor-dock`. This file is the window, the renderer,
//! and the MCP host around it. The record is `docs/systems/editor/README.md`.

use std::path::PathBuf;
use std::time::Instant;

use genos_debug::png;
use genos_json::Value;
use genos_editor_dock::{DebugEvent, Editor, EditorInput, EditorKey};
use genos_input::{InputCode, InputSystem};
use genos_render::{Antialias, GpuKind, Renderer, ScreenLine, ScreenRect};
use genos_scene::{Camera, Scene};
use genos_scene_program::{LiveScene, Program};

mod docs;
mod game;
pub use game::launch_game;
pub mod preview;
pub use vehicle::{PreviewModel, PreviewVehicle};
mod grass_brush;
mod road_motion;
#[cfg(unix)]
mod session_log;
mod sound;
mod startup;
mod vehicle;
mod viewer_ads;
mod viewer_world;
use genos_window::{extent_changed, FocusGate, Window};

/// The scene the editor opens when none is named: three solids and a lamp.
const DEFAULT_SCENE: &str = "room";

const USAGE: &str = "\
genos-editor: the scene editor

  --size WxH        window size in pixels (default 1280x720)
  --mcp-port PORT   loopback MCP port (default 8765; GENOS_MCP_PORT applies
                    only when this is omitted)
  --frames N        draw N frames, write a screenshot, and quit
  --scene NAME      the scene to open (default room). Settings lists the rest
  --drive JSON      an editor command run once the scene is open (repeatable)
                    {\"do\":\"command\",\"id\":\"play\"} starts Play where supported.
                    {\"do\":\"vehicle\",...} starts a terrain drive preview.
                    See docs/systems/editor/README.md for the model and axle fields.
  --ui-system FILE  machine UI file (default $XDG_CONFIG_HOME/genos/editor.json
                    or ~/.config/genos/editor.json)
  --ui-project FILE project UI file (default .genos/editor.json in the working directory)
  --press X,Y       a left click at that window pixel, one per ten frames after the
                    first thirty (repeatable). Pointer edits save to the scene file.
  --grass-brush     start with terrain painting active (B toggles). Wheel sets radius,
                    Ctrl+wheel sets length, Shift erases. Drags save <out>/foliage/grass.json.
  --headless        open the proof window (no focus, for checks)
  --viewer-gpu      draw the mesh viewer with the full GPU path (lit maps, ambient
                    specular) on a software device too (lavapipe review renders);
                    by default only a hardware GPU draws it
  --scope K=V[,K=V] weapon optic settings at launch (repeatable): enabled, quality,
                    distortion, fringe, exit_pupil, reticle_brightness, periphery
                    (docs/systems/scopes.md; MCP set_scope_settings edits the same
                    value; no environment mirror)
  --audio-bank FILE  project sound bank (default assets/audio.json if present)
  --out DIR         output for sessions/ logs and --frames editor.png (default ./genos-debug/editor)
  --help            this text
";

struct Options {
    size: (u32, u32),
    mcp_port: Option<u16>,
    frames: Option<u32>,
    headless: bool,
    grass_brush: bool,
    viewer_gpu: bool,
    out: PathBuf,
    audio_bank: Option<PathBuf>,
    scene: String,
    drive: Vec<String>,
    ui_system: Option<PathBuf>,
    ui_project: PathBuf,
    /// `--scope` key=value pairs, applied to the scene's `ScopeSettings`.
    scope: Vec<(String, String)>,
    presses: Vec<[f32; 2]>,
}

fn options() -> Result<Option<Options>, String> {
    let mut opts = Options {
        size: (1280, 720),
        mcp_port: None,
        frames: None,
        headless: false,
        grass_brush: false,
        viewer_gpu: false,
        audio_bank: None,
        out: PathBuf::from("genos-debug").join("editor"),
        scene: DEFAULT_SCENE.to_string(),
        drive: Vec::new(),
        ui_system: genos_ui::user_config_dir().map(|dir| dir.join("genos/editor.json")),
        ui_project: PathBuf::from(".genos/editor.json"),
        scope: Vec::new(),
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
            "--ui-system" => opts.ui_system = Some(value("--ui-system")?.into()),
            "--ui-project" => opts.ui_project = value("--ui-project")?.into(),
            "--scope" => {
                for pair in value("--scope")?.split(',').filter(|p| !p.trim().is_empty()) {
                    let (key, val) = pair.split_once('=').ok_or("--scope is KEY=VALUE[,KEY=VALUE]")?;
                    genos_scene::ScopeSettings::default().set_key(key.trim(), val.trim())?;
                    opts.scope.push((key.trim().to_owned(), val.trim().to_owned()));
                }
            }
            "--press" => {
                let text = value("--press")?;
                let (x, y) = text.split_once(',').ok_or("--press is X,Y")?;
                opts.presses.push([
                    x.parse().map_err(|_| "--press x is not a number")?,
                    y.parse().map_err(|_| "--press y is not a number")?,
                ]);
            }
            "--grass-brush" => opts.grass_brush = true,
            "--headless" => opts.headless = true,
            "--viewer-gpu" => opts.viewer_gpu = true,
            "--audio-bank" => opts.audio_bank = Some(value("--audio-bank")?.into()),
            "--out" => opts.out = PathBuf::from(value("--out")?),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(Some(opts))
}

/// Launch the Linux editor, optionally with project controls in the opening scene.
pub fn launch(open: Option<preview::OpenPreview>) -> ! {
    launch_editor(open.map(preview::Launch::Immediate))
}

/// Offer Play in each supported scene. Each press starts a new project preview.
pub fn launch_play(available: fn(&preview::LiveScene) -> bool, open: preview::OpenPreview) -> ! {
    launch_editor(Some(preview::Launch::OnPlay(preview::Play { available, open })))
}

fn launch_editor(project: Option<preview::Launch>) -> ! {
    genos_window::release_driver_on_process_exit();
    genos_scene_program::use_program(Program { name: "genos-editor", mesh_documents: Some(docs::open_documents), ..Program::MESH });
    let opts = match options() {
        Ok(Some(opts)) => opts,
        Ok(None) => genos_window::exit(0),
        Err(err) => {
            eprintln!("genos-editor: {err}");
            genos_window::exit(1)
        }
    };
    #[cfg(unix)]
    let log = session_log::start(&opts.out, &opts.scene);
    let code = match run(&opts, project) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("genos-editor: {err}");
            1
        }
    };
    #[cfg(unix)]
    if let Some(log) = log {
        log.finish(code);
    }
    genos_window::exit(code)
}

fn keys(input: &InputSystem) -> Vec<EditorKey> {
    let key = |code| input.keyboard.pressed(code);
    let control = held(input, InputCode::key_control_left, InputCode::key_control_right);
    let shift = held(input, InputCode::key_shift_left, InputCode::key_shift_right);
    let mut out = Vec::new();
    let alt = held(input, InputCode::key_alt_left, InputCode::key_alt_right);
    if control && key(InputCode::key_f) {
        out.push(EditorKey::Find);
    }
    if control && key(InputCode::key_z) {
        out.push(match (shift, alt) {
            (true, _) => EditorKey::Redo,
            (false, true) => EditorKey::UndoAgent,
            (false, false) => EditorKey::Undo,
        });
    }
    if control && key(InputCode::key_y) {
        out.push(EditorKey::Redo);
    }
    if control && shift && key(InputCode::key_d) {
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
            (InputCode::key_p, EditorKey::SelectParent),
            (InputCode::key_1, EditorKey::Move),
            (InputCode::key_2, EditorKey::Rotate),
            (InputCode::key_3, EditorKey::Scale),
            (InputCode::key_r, EditorKey::Scale),
            (InputCode::key_equal, EditorKey::Char(if shift { '+' } else { '=' })),
            (InputCode::key_minus, EditorKey::Char(if shift { '_' } else { '-' })),
        ] {
            if key(code) {
                out.push(action);
            }
        }
    }
    out.extend(genos_ui::typed_char(input).map(EditorKey::Char));
    for (code, action) in [
        (InputCode::key_backspace, EditorKey::Backspace),
        (InputCode::key_enter, EditorKey::Enter),
        (InputCode::key_up, EditorKey::Up),
        (InputCode::key_down, EditorKey::Down),
        (InputCode::key_left, EditorKey::Left),
        (InputCode::key_right, EditorKey::Right),
    ] {
        if key(code) {
            out.push(action);
        }
    }
    out
}

fn lateral_keys(input: &InputSystem, key: impl Fn(InputCode) -> bool) -> (bool, bool) {
    use InputCode as K;
    let duplicate = held(input, K::key_control_left, K::key_control_right)
        && held(input, K::key_shift_left, K::key_shift_right);
    (
        (key(K::key_d) && !duplicate) || key(K::key_l) || key(K::key_right),
        key(K::key_a) || key(K::key_j) || key(K::key_left),
    )
}

fn vehicle_steering(input: &InputSystem, previous: f32) -> f32 {
    match lateral_keys(input, |k| input.keyboard.down(k)) {
        (true, false) => 1.,
        (false, true) => -1.,
        (false, false) => 0.,
        (true, true) => match lateral_keys(input, |k| input.keyboard.pressed(k)) {
            (true, false) => 1.,
            (false, true) => -1.,
            _ => previous,
        },
    }
}

fn walk(input: &InputSystem) -> [f32; 3] {
    use InputCode as K;
    let down = |code| input.keyboard.down(code);
    let (right, left) = lateral_keys(input, down);
    let axis = |positive, negative| f32::from(i8::from(positive) - i8::from(negative));
    [
        axis(right, left),
        axis(
            down(K::key_w) || down(K::key_i) || down(K::key_up),
            down(K::key_s) || down(K::key_k) || down(K::key_down),
        ),
        axis(down(K::key_q) || down(K::key_u), down(K::key_e) || down(K::key_o)),
    ]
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

/// The editor, the scene it edits, and the debug pages around it.
struct Rig {
    brush: grass_brush::Brush,
    editor: Editor,
    vehicle: Option<vehicle::Preview>,
    play: Option<preview::Play>,
    preview: Option<Box<dyn preview::Preview>>,
    preview_ms: u64,
    live: LiveScene,
    tools: genos_debug::Tools,
    camera: Camera,
    /// The scene both sides last agreed on. A side that differs from it changed.
    mirror: Scene,
    epoch: u64,
    /// The unviewed scenes the agent tools were last told about.
    shared: Vec<(String, Scene)>,
    /// Relative pointer motion this frame while the pointer is locked.
    motion: Option<[f32; 2]>,
    /// True when a hardware GPU renders the full-screen mesh viewer directly.
    viewer_gpu: bool,
    /// Persistent GPU world and camera for the full-screen mesh viewer.
    viewer_world: viewer_world::ViewerWorld,
    /// The last aim report printed (`viewer_ads`), so a still aim prints once.
    ads_report: Option<String>,
}

impl Rig {
    /// Sync the editor and the live scene using the newer copy. The
    /// editor wins a tie.
    fn reconcile(&mut self) {
        self.sync_scenes();
        self.share_open_scenes();
    }

    fn sync_scenes(&mut self) {
        if *self.editor.scene() != self.mirror {
            self.live.replace_scene(self.editor.scene().clone());
        } else if *self.live.scene() != self.mirror {
            let held = self.editor.holding();
            self.editor.adopt_scene(self.live.scene().clone());
            if held || self.editor.scene() != self.live.scene() {
                // Reflect a hold or a conflict that rolled back a preview.
                self.live.replace_scene(self.editor.scene().clone());
            }
        } else {
            return;
        }
        self.mirror = self.editor.scene().clone();
    }

    /// The agent tools see the scenes the editor holds but does not show, and
    /// the editor takes what an agent changed in them.
    fn share_open_scenes(&mut self) {
        if self.editor.holding() {
            // The tools keep an unviewed scene's edits until the switch goes off.
            self.editor.set_held_elsewhere(u32::try_from(genos_mcp::open_scenes::pending()).unwrap_or(u32::MAX));
        } else {
            self.editor.set_held_elsewhere(0);
            for (name, scene) in genos_mcp::open_scenes::take_edits() {
                if let Err(err) = self.editor.adopt_scene_of(&name, scene) {
                    eprintln!("genos-editor: {err}");
                }
            }
        }
        for target in genos_mcp::open_scenes::take_undo_requests() {
            let viewed = target.is_none();
            let name = target.unwrap_or_else(|| self.editor.scene_name().to_string());
            match self.editor.undo_agent_in(&name) {
                Ok(()) if viewed => {
                    if let Err(err) = genos_mcp::inspect::save_scene(self.editor.scene()) {
                        eprintln!("genos-editor: {err}");
                    }
                }
                Ok(()) => {}
                Err(err) => eprintln!("genos-editor: undo in {name}: {err}"),
            }
        }
        let mut steps = self.editor.agent_undo_steps().into_iter();
        let viewed = steps.next().map_or(0, |first| first.1);
        genos_mcp::open_scenes::publish_steps(viewed, steps.collect());
        let others = self.editor.other_scenes();
        if others != self.shared {
            genos_mcp::open_scenes::publish(self.editor.scene_name(), others.clone());
            self.shared = others;
        }
    }

    /// A scene finished loading: the editor opens it as a new document.
    fn follow_epoch(&mut self) {
        if self.live.epoch() != self.epoch {
            self.epoch = self.live.epoch();
            self.preview = None;
            self.editor.show_preview(None);
            self.brush.close();
            self.vehicle = vehicle::Preview::parked(&mut self.live).unwrap_or_else(|err| {
                eprintln!("genos-editor: cannot park vehicle: {err}");
                None
            });
            self.editor.show_drive(None);
            self.editor.open_scene_with_overrides(self.live.scene().clone(), self.live.editor_overrides());
            self.mirror = self.editor.scene().clone();
            follow(&mut self.editor, &self.camera);
        }
    }
}

/// The mesh documents the viewer reads: a workspace an agent opened by name, a
/// native mesh, or an asset. The program registers before the scene loads.
const MESH_SOURCE: genos_editor_dock::MeshSource = genos_editor_dock::MeshSource {
    names: genos_scene_program::mesh_view_names,
    revision: genos_scene_program::mesh_view_revision,
    snapshot: genos_scene_program::mesh_view_snapshot,
    pose: genos_scene_program::mesh_view_pose,
    files: genos_scene_program::mesh_view_files,
    open_file: genos_scene_program::mesh_view_open_file,
    checkpoint: genos_scene_program::mesh_view_checkpoint,
    anim: genos_scene_program::mesh_view_anim,
    wear: genos_scene_program::mesh_view_wear,
    weapon: genos_scene_program::mesh_view_weapon,
};

fn run(opts: &Options, project: Option<preview::Launch>) -> Result<i32, String> {
    let (open, play) = match project {
        Some(preview::Launch::OnPlay(play)) => (None, Some(play)),
        Some(preview::Launch::Immediate(open)) => (Some(open), None),
        None => (None, None),
    };
    let Some(mut session) = start(opts, play)? else {
        return Ok(0);
    };
    if (open.is_some() || session.rig.editor.playing()) && session.rig.vehicle.as_ref().is_some_and(vehicle::Preview::active) {
        return Err("a project preview cannot control a vehicle preview".into());
    }
    if let Some(open) = open {
        session.rig.preview = Some(open(&mut session.rig.live)?);
    }
    loop {
        if let Some(code) = pump(opts, &mut session)? {
            return Ok(code);
        }
    }
}

fn drive_opening(
    opts: &Options,
    editor: &mut Editor,
    live: &mut LiveScene,
    camera: &mut Camera,
    tools: &mut genos_debug::Tools,
    renderer: &mut Renderer,
) -> Result<Option<vehicle::Preview>, String> {
    let mut vehicle = None;
    for text in &opts.drive {
        let command = genos_json::parse(text)?;
        if command.get("do").and_then(Value::as_str) == Some("vehicle") {
            if vehicle.is_some() {
                return Err("only one vehicle preview can run at a time".into());
            }
            vehicle = Some(vehicle::Preview::open(&command, editor, live)?);
            continue;
        }
        editor.drive_on_terrain(text, &|eye| live.terrain_height(eye))?;
        save_edits(editor, live);
        let actions = editor.take_ui_actions();
        if !actions.is_empty() {
            live.replace_scene(editor.scene().clone());
            live.apply(&actions, camera, tools, Some(renderer))?;
            editor.adopt_scene(live.scene().clone());
            editor.set_ui_catalog(live.ui_bindings(tools, None), live.ui_unavailable(tools));
        }
    }
    match vehicle {
        Some(_) => Ok(vehicle),
        None => vehicle::Preview::parked(live),
    }
}

/// The window, the editor, and the debug pages, or `None` if the window closed
/// before the first frame.
fn start(opts: &Options, play: Option<preview::Play>) -> Result<Option<Session>, String> {
    let launch = Instant::now();
    let mut live = LiveScene::open(&opts.out, &opts.scene)?;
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
    let mut camera = Camera::opening();
    live.opening_view(&mut camera)?;
    for (key, val) in &opts.scope {
        genos_debug::Host::scene(live.host()).scope.set_key(key, val)?;
    }
    let mut editor = Editor::workspace();
    startup::desktop_font(&mut editor);
    editor.open_scene_with_overrides(live.scene().clone(), live.editor_overrides());
    editor.set_viewport([f32_of(first.width), f32_of(first.height)]);
    let mut tools = genos_debug::Tools::new();
    genos_mcp::command::reserve(&["select", "editor_viewer", "editor_asset_tree", "editor_context", "editor_surface_trace", "editor_tool", "editor_ui"]);
    tools.set_out_dir(opts.out.join("shots"));
    editor.set_scene_name(live.scene_name());
    editor.set_ui_catalog(live.ui_bindings(&tools, None), live.ui_unavailable(&tools));
    if let Err(error) = editor.load_ui(opts.ui_system.clone(), Some(opts.ui_project.clone())) {
        eprintln!("genos-editor: using default UI: {error}");
    }
    let model = live.panel(&tools);
    editor.show_debug(model.blocks, model.tab, model.folds);
    let opening = startup::overlay(&mut editor);
    let (renderer, permit) = Renderer::open_with_overlay(window.display, window.surface, first.width, first.height, &opening)?;
    eprintln!("genos-startup editor renderer ready: {:.1} ms", launch.elapsed().as_secs_f64() * 1000.0);
    let mut owner = genos_window::Lifecycle::new(window, renderer, permit);
    drop(opening);
    let renderer = &mut *owner.device;
    let viewer_gpu = opts.viewer_gpu || renderer.gpu_kind() == GpuKind::Hardware;
    editor.set_viewer_gpu(viewer_gpu);
    if viewer_gpu {
        editor.prepare_mesh_on_open(viewer_world::ViewerWorld::prepare);
        editor.set_mesh_checks(genos_scene_program::mesh_gpu_checks);
        editor.set_mesh_source(genos_editor_dock::MeshSource {
            revision: genos_scene_program::mesh_gpu_revision,
            snapshot: genos_scene_program::mesh_gpu_snapshot,
            ..MESH_SOURCE
        });
    } else {
        editor.set_mesh_source(MESH_SOURCE);
    }
    editor.set_viewport([f32_of(renderer.width()), f32_of(renderer.height())]);
    follow(&mut editor, &camera);
    place(&mut camera, &editor);
    editor.set_play_available(play.is_some_and(|project| (project.available)(&live)));
    let vehicle = drive_opening(opts, &mut editor, &mut live, &mut camera, &mut tools, renderer)?;
    // The runtime still has the unedited opening scene. Put the driven
    // scene there before the first reconcile, or that step would take
    // the runtime copy as a change and wipe the drives.
    live.replace_scene(editor.scene().clone());
    let host = genos_mcp::Host::new(editor.scene().clone(), camera.clone());
    let port = opts.mcp_port.unwrap_or_else(genos_mcp::listen_port);
    let server = genos_mcp::Server::start_on(host, port)?;
    eprintln!("genos-editor mcp {}", server.url());
    let mirror = editor.scene().clone();
    let size = (renderer.width(), renderer.height());
    let initial_pipelines = renderer.pipeline_times().len();
    let mut rig = Rig {
        brush: grass_brush::Brush::new(opts.grass_brush && live.terrain_grass().is_some(), &opts.out),
        editor,
        vehicle,
        play,
        preview: None,
        preview_ms: 0,
        live,
        tools,
        camera,
        mirror,
        epoch: 0,
        shared: Vec::new(),
        motion: None,
        viewer_gpu,
        viewer_world: viewer_world::ViewerWorld::new(),
        ads_report: None,
    };
    rig.reconcile();
    Ok(Some(Session {
        owner,
        rig,
        sound: sound::Sound::for_session(opts),
        server: Some(server),
        input: InputSystem::new(),
        focus: FocusGate::default(),
        size,
        drawn: 0,
        initial_pipelines,
        clock: Instant::now(),
        born: launch,
        lock: PointerLock::default(),
        fps: genos_ui::FpsOverlay::new(),
        fps_clock: Instant::now(),
    }))
}

struct Session {
    owner: genos_window::Lifecycle<Renderer>,
    rig: Rig,
    sound: Option<sound::Sound>,
    server: Option<genos_mcp::Server>,
    input: InputSystem,
    focus: FocusGate,
    size: (u32, u32),
    drawn: u32,
    initial_pipelines: usize,
    clock: Instant,
    /// When the window opened. A double click is measured against it.
    born: Instant,
    /// The pointer lock for a camera drag.
    lock: PointerLock,
    /// The frame-rate plate (Debug panel, Perf, fps), drawn in the viewport.
    fps: genos_ui::FpsOverlay,
    /// The end of the last frame the plate counted.
    fps_clock: Instant,
}

/// Infinite mouse for an orbit or pan drag. While a drag holds the pointer
/// the window locks it (Wayland pointer constraints with relative motion, or
/// an X11 grab with raw motion), the editor takes the relative motion, and
/// the pointer stays where the drag began, so no jump follows the release.
/// With no lock to be had the drag uses the pointer's own position.
#[derive(Default)]
struct PointerLock {
    /// The lock is asked for.
    held: bool,
    /// Where the pointer was when the lock began.
    frozen: [f32; 2],
    /// The compositor refused a lock. Not asked for again.
    refused: bool,
}

impl PointerLock {
    /// The pointer position and relative motion the editor sees this frame.
    fn input(&self, at: [f32; 2], gated: &genos_window::GatedInput) -> ([f32; 2], Option<[f32; 2]>) {
        if self.held {
            (self.frozen, Some([gated.mouse_dx, gated.mouse_dy]))
        } else {
            (at, None)
        }
    }

    /// Follow what the editor wants: lock for a drag, unlock after it.
    fn follow(&mut self, window: &mut Window, wants: bool, at: [f32; 2]) {
        if wants && !self.held && !self.refused {
            match window.lock_cursor() {
                Ok(()) => {
                    self.held = true;
                    self.frozen = at;
                }
                Err(err) => {
                    eprintln!("genos-editor: pointer lock unavailable ({err}); the drag stops at the screen edge");
                    self.refused = true;
                }
            }
        } else if !wants && self.held {
            if let Err(err) = window.unlock_cursor() {
                eprintln!("genos-editor: pointer unlock: {err}");
            }
            self.held = false;
        }
        if !wants {
            self.refused = false;
        }
    }
}

/// One frame. `Some(code)` ends the run.
fn pump(opts: &Options, session: &mut Session) -> Result<Option<i32>, String> {
    // Each presentation advances the simulation one fixed tick. A flat
    // screen can otherwise run thousands of ticks per second without vsync.
    if session.rig.preview.as_ref().and_then(|p| p.screen()).is_some() {
        wait_deadline(std::time::Duration::from_secs_f64(1. / 60.).saturating_sub(session.clock.elapsed()));
    }
    let window = &mut *session.owner.window;
    let renderer = &mut *session.owner.device;
    let frame = window.pump();
    if frame.closing {
        session.server = None;
        return Ok(Some(session.rig.tools.quit_code().unwrap_or(0)));
    }
    let inactive = frame.minimized || !frame.focused;
    if let Some(sound) = &session.sound {
        sound.output.mute(inactive);
    }
    if inactive {
        session.rig.editor.cancel_recording();
        session.rig.editor.cancel_play_look();
        session.lock.follow(window, false, [frame.pointer_x, frame.pointer_y]);
    }
    if frame.minimized {
        apply_context_calls(&mut session.rig);
        wait_deadline(std::time::Duration::from_millis(16));
        return Ok(None);
    }
    if extent_changed(session.size.0, session.size.1, frame.width, frame.height) || frame.resized {
        renderer.resize(frame.width, frame.height)?;
        session.size = (renderer.width(), renderer.height());
    }
    session.rig.editor.set_viewport([f32_of(session.size.0), f32_of(session.size.1)]);
    apply_selects(&mut session.rig.editor);
    apply_ui_calls(&mut session.rig, renderer);
    apply_context_calls(&mut session.rig);
    apply_viewer_calls(&mut session.rig.editor);
    apply_asset_tree_calls(&mut session.rig.editor);
    let gated = session.focus.gate(&frame);
    session.input.begin_frame();
    window.write_devices(&mut session.input, &gated);
    if session.rig.play.is_some() || session.rig.preview.is_some() || session.rig.vehicle.is_some() {
        session.input.poll_gamepads();
    }
    let clicks = scripted_press(&opts.presses, session.drawn);
    // A scripted press runs at a fixed 60 Hz, whatever the frame took.
    let now_ms = match clicks {
        Some(_) => u64::from(session.drawn) * 16,
        None => u64::try_from(session.born.elapsed().as_millis()).unwrap_or(u64::MAX),
    };
    let at = clicks.map_or([frame.pointer_x, frame.pointer_y], |(at, _)| at);
    // A locked pointer stays where the drag began and its motion comes relative.
    let (held_at, motion) = session.lock.input([frame.pointer_x, frame.pointer_y], &gated);
    let scripted = clicks.or_else(|| motion.map(|_| (held_at, gated.mouse_left)));
    session.rig.motion = if clicks.is_some() { None } else { motion };
    step(&mut session.rig, &frame, &gated, &session.input, renderer, scripted, now_ms)?;
    if clicks.is_none() {
        let looking = session.rig.vehicle.as_ref().is_some_and(vehicle::Preview::looking);
        session.lock.follow(window, frame.focused && (looking || session.rig.editor.wants_pointer_lock()), at);
    }
    let read = sync_scene(&mut session.rig, renderer);
    let now = Instant::now();
    let frame_seconds = now.saturating_duration_since(session.fps_clock).as_secs_f32();
    session.fps_clock = now;
    if let Some(sound) = &mut session.sound {
        sound.update(&session.rig, frame_seconds.min(0.1));
    }
    let plate = FpsPlate {
        overlay: &mut session.fps,
        settings: session.rig.live.scene().fps_counter.effective(),
        frame_seconds,
    };
    let overlay = if session.rig.preview.as_ref().and_then(|p| p.screen()).is_some() {
        Vec::new()
    } else {
        paint_frame(&mut session.rig.editor, &session.rig.tools, &session.rig.brush, renderer, plate)
    };
    session.drawn = session.drawn.saturating_add(1);
    let last = opts.frames.is_some_and(|limit| session.drawn >= limit);
    let shot = genos_mcp::take_shot_request();
    let pixels = draw_frame(&mut session.rig, renderer, &overlay, read || shot || last, shot, &mut session.clock)?;
    if session.drawn == 1 {
        for (name, elapsed) in renderer.pipeline_times().into_iter().skip(session.initial_pipelines) {
            eprintln!("genos-startup first scene pipeline {name}: {:.1} ms", elapsed.as_secs_f64() * 1000.0);
        }
        eprintln!("genos-startup editor first scene: {:.1} ms", session.born.elapsed().as_secs_f64() * 1000.0);
    }
    if let Some(car) = &session.rig.vehicle {
        session.rig.live.advance_with_wheels(1.0 / 60.0, car.foliage_steps());
    } else {
        session.rig.live.advance(1.0 / 60.0);
    }
    if last {
        write_shot(&opts.out, renderer, pixels.as_deref())?;
        println!("genos-editor frames={}", session.drawn);
        for line in renderer.stream_probe().lines() {
            println!("{line}");
        }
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
    if let Some(prepared) = rig.editor.take_prepared_mesh() {
        rig.viewer_world = prepared;
    }
    let pixels = if let Some(screen) = rig.preview.as_ref().and_then(|p| p.screen()) {
        renderer.present_pixels(renderer.width(), renderer.height(), screen)?;
        want.then(|| screen.to_vec())
    } else if let Some(state) = rig.editor.viewer_state() {
        if rig.viewer_gpu {
            rig.viewer_world.sync(&state);
            let settings = rig.live.scene().scope;
            let (scope, report) = rig.viewer_world.aim(&state, &settings);
            renderer.set_scope(scope);
            if let Some(line) = report {
                if rig.ads_report.as_deref() != Some(line.as_str()) {
                    eprintln!("genos-editor: {line}");
                    rig.ads_report = Some(line);
                }
            }
            renderer.set_antialias(Antialias::Fxaa);
            renderer.draw_with_overlay(
                rig.viewer_world.world(),
                rig.viewer_world.camera(),
                overlay,
                want,
                false,
            )?
        } else {
            renderer.set_scope(None);
            renderer.set_antialias(Antialias::Off);
            renderer.draw_with_overlay(
                rig.viewer_world.backdrop(),
                rig.viewer_world.camera(),
                overlay,
                want,
                false,
            )?
        }
    } else {
        renderer.set_scope(None);
        renderer.set_antialias(if rig.vehicle.is_some() { Antialias::Fxaa } else { Antialias::Off });
        renderer.draw_with_overlay(rig.live.world(), &rig.camera, overlay, want, false)?
    };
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

/// One frame of input. The editor routes the pointer and reports
/// changes from the Settings controls to the program.
fn step(
    rig: &mut Rig,
    frame: &genos_window::Frame,
    gated: &genos_window::GatedInput,
    input: &InputSystem,
    renderer: &mut Renderer,
    scripted: Option<([f32; 2], bool)>,
    now_ms: u64,
) -> Result<(), String> {
    rig.live.pump(&mut rig.camera, renderer)?;
    rig.follow_epoch();
    let (at, left) = scripted.unwrap_or(([frame.pointer_x, frame.pointer_y], gated.mouse_left));
    rig.editor.set_scene_name(rig.live.scene_name());
    let mut pointer = editor_input(at, left, gated, input, now_ms);
    pointer.motion = rig.motion;
    refresh_components(rig);
    let eye = rig.editor.camera().eye();
    let preview_input = frame.focused && rig.editor.viewport_keys() && !pointer.ctrl;
    if preview_input && rig.play.is_some() && !rig.editor.playing()
        && !rig.vehicle.as_ref().is_some_and(vehicle::Preview::active)
        && input.gamepads.iter().any(|pad| pad.view.connected && pad.pressed(InputCode::gamepad_start))
    {
        if let Err(error) = rig.editor.drive(r#"{"do":"command","id":"play"}"#) {
            eprintln!("genos-editor: {error}");
        }
    }
    let previewing = rig.preview.is_some() || rig.editor.playing();
    if previewing {
        if preview_input {
            pointer.keys.clear();
            pointer.walk = [0.; 3];
            if !rig.editor.playing() {
                pointer.wheel = 0.;
            }
        }
    } else if let Some(car) = &mut rig.vehicle {
        if !car.update(&mut rig.live, &mut rig.editor, &mut pointer, input, frame.focused) {
            rig.vehicle = None;
            rig.editor.show_drive(None);
        }
    }
    // Locked camera motion is still physical input. Only --press synthesizes a click.
    rig.editor.show_suspension(rig.vehicle.as_ref().and_then(vehicle::Preview::suspension));
    rig.editor.set_obstacles(
        rig.live.terrain_obstacles(),
        rig.vehicle.as_ref().and_then(vehicle::Preview::parked_hull),
        rig.vehicle.as_ref().and_then(vehicle::Preview::driving_hit),
    );
    let can_paint = !previewing && rig.live.terrain_grass().is_some() && rig.editor.viewport_keys()
        && !rig.vehicle.as_ref().is_some_and(vehicle::Preview::active)
        && rig.motion.is_none() && (frame.focused || scripted.is_some());
    if can_paint && input.keyboard.pressed(InputCode::key_b) && !pointer.ctrl {
        rig.brush.active ^= true;
        pointer.keys.retain(|k| !matches!(k, EditorKey::Char('b' | 'B')));
    }
    if let Some(play) = rig.play {
        rig.editor.set_play_available(!rig.brush.active && !rig.live.loading() && (play.available)(&rig.live));
    }
    let picture = rig.editor.camera().picture(f32_of(renderer.width()), f32_of(renderer.height()));
    rig.brush.update(&mut rig.live, &mut pointer, picture, can_paint);
    let height = |eye| rig.live.terrain_height(eye);
    let takeover = rig.preview.as_ref().and_then(|p| p.screen()).is_some();
    let result = if takeover {
        Ok(())
    } else if (scripted.is_none() || rig.motion.is_some()) && frame.focused {
        rig.editor.window_input_on_terrain(&pointer, &height)
    } else {
        rig.editor.input_on_terrain(&pointer, &height)
    };
    if let Err(err) = result {
        eprintln!("genos-editor: {err}");
    }
    let active = if takeover { frame.focused } else { preview_input && rig.editor.viewport_keys() };
    let screen = preview::ScreenInput {
        size: [renderer.width(), renderer.height()],
        position: at,
        down: left,
        wheel: gated.wheel_y,
    };
    if let Err(error) = rig.step_preview(now_ms, screen, active.then_some(input)) {
        if rig.play.is_none() {
            return Err(error);
        }
        eprintln!("genos-editor: {error}");
        rig.leave_preview();
        rig.editor.play_failed(error);
    }
    renderer.follow_camera_motion(eye, rig.editor.camera().eye());
    save_edits(&mut rig.editor, &mut rig.live);
    for open in rig.editor.take_opens() {
        eprintln!("genos-editor: no {} view opens from the editor ({})", open.kind.name(), open.asset);
    }
    place(&mut rig.camera, &rig.editor);
    apply_debug(rig, renderer)?;
    refresh_components(rig);
    let model = rig.live.panel(&rig.tools);
    rig.editor.show_debug(model.blocks, model.tab, model.folds);
    follow(&mut rig.editor, &rig.camera);
    place(&mut rig.camera, &rig.editor);
    rig.follow_epoch();
    rig.editor.set_vehicle_available(rig.vehicle.is_some());
    rig.editor.set_hatch_opening(rig.vehicle.as_ref().and_then(vehicle::Preview::hatch_opening));
    Ok(())
}

/// A save failure leaves the live edit in place and the warning visible.
fn save_edits(editor: &mut Editor, live: &mut LiveScene) {
    let edits = editor.take_scene_edits();
    if edits.is_empty() {
        return;
    }
    let result = live.save_editor_edits(editor.scene_name(), editor.scene(), &edits);
    if let Err(err) = &result {
        eprintln!("genos-editor: scene changes unsaved: {err}");
    }
    editor.set_save_error(result.err());
}

/// Live MCP `select` calls: the editor runs them as drive so the Selection panel
/// follows, and the tool replies with what was selected.
fn apply_selects(editor: &mut Editor) {
    for pending in genos_mcp::command::take_named(&["select"]) {
        let mut value = pending.args;
        if let Value::Object(pairs) = &mut value {
            if !pairs.iter().any(|(key, _)| key == "do") {
                pairs.insert(0, ("do".into(), Value::String("select".into())));
            }
        }
        let result = editor
            .drive(&genos_json::encode(&value))
            .map(|()| editor.select_json());
        genos_mcp::command::reply(pending.id, result);
    }
}

/// Live MCP `editor_viewer` calls: one viewer action, then the viewer's state.
fn apply_viewer_calls(editor: &mut Editor) {
    for pending in genos_mcp::command::take_named(&["editor_viewer"]) {
        genos_mcp::command::reply(pending.id, editor.viewer_call(&pending.args));
    }
}

/// Live MCP `editor_asset_tree` calls: query the project catalogue and return a page of rows.
fn apply_asset_tree_calls(editor: &mut Editor) {
    for pending in genos_mcp::command::take_named(&["editor_asset_tree"]) {
        genos_mcp::command::reply(pending.id, editor.asset_tree_call(&pending.args));
    }
}

/// Settings uses the same settings code as the lighting program's menu.
fn apply_debug(rig: &mut Rig, renderer: &mut Renderer) -> Result<(), String> {
    let mut actions = rig.editor.take_ui_actions();
    for event in rig.editor.take_debug_events() {
        match event {
            DebugEvent::Act(action) => actions.push(action),
            DebugEvent::Tab(id) => rig.live.set_tab(id)?,
            DebugEvent::Fold { id, collapsed } => rig.live.set_fold(id, collapsed)?,
        }
    }
    rig.live.apply(&actions, &mut rig.camera, &mut rig.tools, Some(renderer))
}

fn refresh_components(rig: &mut Rig) {
    let keys = rig.editor.ui_keys();
    if !keys.is_empty() {
        let rows = rig.live.ui_bindings(&rig.tools, Some(keys));
        rig.editor.refresh_ui_rows(rows);
    }
}

fn apply_ui_calls(rig: &mut Rig, renderer: &mut Renderer) {
    for pending in genos_mcp::command::take_named(&["editor_ui"]) {
        rig.editor.set_ui_catalog(
            rig.live.ui_bindings(&rig.tools, None),
            rig.live.ui_unavailable(&rig.tools),
        );
        let result = rig.editor.ui_call(&pending.args).and_then(|reply| {
            let actions = rig.editor.take_ui_actions();
            if !actions.is_empty() {
                rig.live.apply(&actions, &mut rig.camera, &mut rig.tools, Some(renderer))?;
            }
            rig.sync_scenes();
            Ok(reply)
        });
        genos_mcp::command::reply(pending.id, result);
    }
}

fn apply_context_calls(rig: &mut Rig) {
    for pending in genos_mcp::command::take_named(&["editor_context", "editor_surface_trace", "editor_tool"]) {
        let result = if pending.name == "editor_context" {
            let objects = rig.vehicle.iter().filter_map(vehicle::Preview::exposed)
                .chain(rig.preview.as_ref().and_then(|project| project.exposed()));
            rig.editor.agent_context_with_objects(&pending.args, objects)
        } else if pending.name == "editor_surface_trace" {
            rig.live.terrain_obstacles()
                .ok_or_else(|| "a surface trace needs terrain".to_owned())
                .and_then(|index| index.trace_query(&pending.args))
        } else {
            rig.editor.agent_tool(&pending.args)
        };
        genos_mcp::command::reply(pending.id, result);
    }
}

fn editor_input(
    at: [f32; 2],
    left: bool,
    gated: &genos_window::GatedInput,
    input: &InputSystem,
    now_ms: u64,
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
        walk: walk(input),
        now_ms,
        motion: None,
    }
}

/// One frame for the frame-rate plate.
struct FpsPlate<'a> {
    overlay: &'a mut genos_ui::FpsOverlay,
    settings: genos_scene::FpsCounterSettings,
    frame_seconds: f32,
}

/// The workspace, Settings controls, the frame-rate plate, and
/// the gizmo strokes handed to the renderer.
fn paint_frame(
    editor: &mut Editor,
    tools: &genos_debug::Tools,
    brush: &grass_brush::Brush,
    renderer: &mut Renderer,
    plate: FpsPlate<'_>,
) -> Vec<ScreenRect> {
    let paint = editor.paint();
    let mut overlay: Vec<ScreenRect> = paint
        .rects
        .iter()
        .map(|p| ScreenRect { x: p.x, y: p.y, w: p.w, h: p.h, color: p.color })
        .collect();
    overlay.extend_from_slice(tools.overlay());
    // The plate sits in the viewport's corner, where the panels do not cover it.
    let view = paint.viewport;
    let FpsPlate { overlay: fps, settings, frame_seconds } = plate;
    fps.note(settings.enabled, settings.rate_hz, frame_seconds, [view.w, view.h]);
    if settings.enabled {
        overlay.extend(fps.paints().iter().map(|p| ScreenRect {
            x: view.x + p.x,
            y: view.y + p.y,
            w: p.w,
            h: p.h,
            color: p.color,
        }));
    }
    let mut lines: Vec<ScreenLine> = paint
        .strokes
        .iter()
        .map(|s| ScreenLine { a: s.a, b: s.b, width: s.width, color: s.color })
        .collect();
    brush.overlay(&mut overlay, &mut lines, [view.w, view.h]);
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
    genos_mcp::inspect::set_editor_preview(rig.editor.previewing());
    let read = rig.tools.before_draw(&mut genos_debug::Ctx {
        renderer,
        camera: &mut rig.camera,
        host: rig.live.host(),
    });
    rig.follow_epoch();
    rig.reconcile();
    // The debug host can move the eye after the regular input pass.
    if !rig.vehicle.as_ref().is_some_and(vehicle::Preview::active) {
        follow(&mut rig.editor, &rig.camera);
    }
    place(&mut rig.camera, &rig.editor);
    if rig.vehicle.as_ref().is_some_and(vehicle::Preview::in_cab) {
        rig.camera.view_tan = 37.5_f32.to_radians().tan();
    }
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

#[cfg(test)]
mod navigation_tests {
    use super::{editor_input, Editor, EditorKey, InputCode, InputSystem};
    use genos_scene::Vec3;

    #[test]
    fn overlapping_steering_keys_follow_the_latest_press_until_release() {
        use InputCode as K;
        let mut input = InputSystem::new();
        let mut steer = 0.;
        for (key, down, expected) in [
            (K::key_a, true, -1.), (K::key_d, true, 1.),
            (K::key_d, true, 1.), (K::key_d, false, -1.),
            (K::key_a, false, 0.), (K::key_d, true, 1.),
            (K::key_a, true, -1.), (K::key_d, false, -1.),
            (K::key_a, false, 0.),
        ] {
            input.begin_frame();
            input.set_key(key, down);
            steer = super::vehicle_steering(&input, steer);
            assert_eq!(steer, expected);
        }
    }

    fn travel(codes: &[InputCode]) -> Result<Vec3, String> {
        let mut input = InputSystem::new();
        let mut editor = Editor::new();
        editor.open_demo();
        editor.look_from(Vec3::ZERO, 0., 0.);
        for code in codes {
            input.set_key(*code, true);
        }
        let keys = editor_input([640., 360.], false, &genos_window::GatedInput::default(), &input, 100);
        assert!(!keys.keys.iter().any(|key| matches!(key,
            EditorKey::Move | EditorKey::Rotate | EditorKey::Find | EditorKey::Duplicate)));
        editor.input(&keys)?;
        Ok(editor.camera().eye())
    }

    #[test]
    fn g_types_in_find_and_toggles_terrain_walk_in_the_viewport() -> Result<(), String> {
        use InputCode as K;
        let mut input = InputSystem::new();
        let mut editor = Editor::new();
        editor.open_demo();
        editor.look_from(Vec3::new(0., 100., 0.), 0., -1.2);
        editor.drive(r#"{"do":"workspace","panel":"find"}"#)?;
        let mut now = 0;
        let mut frame = |code, down| -> Result<_, String> {
            now += 100;
            input.begin_frame();
            input.set_key(code, down);
            let keys = editor_input([640., 360.], false, &genos_window::GatedInput::default(), &input, now);
            editor.window_input_on_terrain(&keys, &|_| Some(10.))?;
            Ok(editor.camera().eye())
        };
        assert!((frame(K::key_g, true)?.y - 100.).abs() < 0.001);
        frame(K::key_g, false)?;
        frame(K::key_escape, true)?;
        frame(K::key_escape, false)?;
        assert!((frame(K::key_g, true)?.y - 11.7).abs() < 0.001);
        let moved = frame(K::key_i, true)?;
        assert!((moved - Vec3::new(0., 11.7, -0.16)).length() < 0.001);
        frame(K::key_i, false)?;
        frame(K::key_g, false)?;
        frame(K::key_g, true)?;
        assert!((frame(K::key_q, true)?.y - 12.5).abs() < 0.001);
        Ok(())
    }

    #[test]
    fn both_layouts_move_without_a_mouse_or_edit_shortcuts() -> Result<(), String> {
        use InputCode as K;
        for (key, other, direction) in [
            (K::key_w, K::key_i, Vec3::new(0., 0., -0.8)),
            (K::key_s, K::key_k, Vec3::new(0., 0., 0.8)),
            (K::key_a, K::key_j, Vec3::new(-0.8, 0., 0.)),
            (K::key_d, K::key_l, Vec3::new(0.8, 0., 0.)),
            (K::key_q, K::key_u, Vec3::new(0., 0.8, 0.)),
            (K::key_e, K::key_o, Vec3::new(0., -0.8, 0.)),
        ] {
            for code in [key, other] {
                assert!((travel(&[code])? - direction).length() < 0.001, "{code:?}");
                let heading = direction.normalize();
                let slow = travel(&[K::key_control_left, code])?.dot(heading);
                let fast = travel(&[code, K::key_shift_right])?.dot(heading);
                assert!((0.7..0.8).contains(&slow), "{code:?}: {slow}");
                assert!((0.8..0.9).contains(&fast), "{code:?}: {fast}");
            }
        }
        assert!((0.7..0.8).contains(&travel(&[K::key_control_right, K::key_k])?.z));
        assert!((-0.9..-0.8).contains(&travel(&[K::key_shift_left, K::key_up])?.z));
        Ok(())
    }
}
