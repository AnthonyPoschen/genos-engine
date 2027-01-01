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
use genos_scene::Camera;
use genos_scene_program::{LiveScene, Program};

#[cfg(feature = "autocook")]
mod autocook;
mod docs;
mod documents;
mod game;
mod materials;
mod resume;
pub use game::{launch_game, launch_game_with_output};
pub mod preview;
pub mod audio_workstation;
pub use genos_vehicles::{RoadVehicle, VehicleLoadPoint};
pub use vehicle::{PreviewModel, PreviewVehicle};
mod grass_brush;
mod grades;
mod modes;
mod group_refresh;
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
  --capture-ms LIST with --frames N, capture at increasing preview times in ms, then quit
  --capture-frames  with --frames N, also save frame-000001.png through frame N
  --scene NAME      open a specific scene at its starting camera
  --default-scene NAME   fallback when no last scene is available (room)
  --fresh           ignore saved views and leave them unchanged
  --resume          restore the usual session for a capture without a requested setup
  --fps-counter [on|off]  override the FPS display for this run
  --drive JSON      an editor command run once the scene is open (repeatable)
                    {\"do\":\"command\",\"id\":\"play\"} starts Play where supported.
                    {\"do\":\"vehicle\",...} starts a terrain drive preview.
                    See docs/systems/editor/README.md for the model and axle fields.
  --ui-system FILE  machine UI file (default $XDG_CONFIG_HOME/genos/editor.json
                    or ~/.config/genos/editor.json)
  --ui-project FILE project UI file (default .genos/editor.json in the working directory)
  --press X,Y       a left click at that window pixel, one per ten frames after the
                    first thirty (repeatable). Pointer edits save to the scene file.
  --flora-studio    open the terrain template library with a live 32 m preview
  --flora-hour H    local solar hour in Flora Studio (0 to below 24)
  --flora-camera X,Y,Z,YAW,PITCH,TAN  studio eye, radians and half-FOV tangent
  --flora-clean     hide the studio controls for captures
  --grass-brush     start with terrain painting active (B toggles). Wheel sets radius,
                    Ctrl+wheel sets length, Shift erases. Drags save <out>/foliage/grass.json.
  --headless        open the proof window without focus or background model cooking
  --performance-profile  stream editor, renderer and lighting samples to stdout
  --viewer-gpu      draw the mesh viewer with the full GPU path (lit maps, ambient
                    specular) on a software device too (lavapipe review renders);
                    by default only a hardware GPU draws it
  --aa MODE         off, fxaa, taa2x, taa4x, taa8x (taa, default), fsr or dlaa at native resolution. Overrides project AA in Play.
  --material-anisotropy N  texture filtering at 4, 8 (default) or 16. Overrides
                    the project materials.txt
  --scope K=V[,K=V] weapon optic settings at launch (repeatable): enabled, quality,
                    distortion, fringe, exit_pupil, reticle_brightness, periphery
                    (docs/systems/scopes.md; MCP set_scope_settings edits the same
                    value; no environment mirror)
  --audio-bank FILE  project sound bank (default assets/audio.json if present)
  --out DIR         output for sessions/ logs and --frames editor.png (default ./genos-debug/editor)
  --help            this text
";

#[derive(Clone, Copy, PartialEq)]
enum Capture {
    Last,
    Sequence,
}

#[derive(Clone, Default)]
struct FloraPreview {
    enabled: bool,
    camera: Option<Camera>,
    hour: Option<f32>,
    clean: bool,
}

struct Options {
    size: (u32, u32),
    mcp_port: Option<u16>,
    frames: Option<u32>,
    capture: Capture,
    capture_ms: Vec<u32>,
    headless: bool,
    grass_brush: bool,
    flora_studio: FloraPreview,
    viewer_gpu: bool,
    out: PathBuf,
    audio_bank: Option<PathBuf>,
    scene: String,
    explicit_scene: bool,
    resume: Option<bool>,
    drive: Vec<String>,
    ui_system: Option<PathBuf>,
    ui_project: PathBuf,
    /// `--scope` key=value pairs, applied to the scene's `ScopeSettings`.
    scope: Vec<(String, String)>,
    anisotropy: Option<String>,
    aa: Option<Antialias>,
    presses: Vec<[f32; 2]>,
    performance_profile: bool,
}

fn options() -> Result<Option<Options>, String> {
    let mut opts = Options {
        size: (1280, 720),
        mcp_port: None,
        frames: None,
        capture: Capture::Last,
        capture_ms: Vec::new(),
        headless: false,
        grass_brush: false,
        flora_studio: FloraPreview::default(),
        viewer_gpu: false,
        audio_bank: None,
        out: PathBuf::from("genos-debug").join("editor"),
        scene: DEFAULT_SCENE.to_string(),
        explicit_scene: false,
        resume: None,
        drive: Vec::new(),
        ui_system: genos_ui::user_config_dir().map(|dir| dir.join("genos/editor.json")),
        ui_project: PathBuf::from(".genos/editor.json"),
        scope: Vec::new(),
        anisotropy: None,
        aa: None,
        presses: Vec::new(),
        performance_profile: false,
    };
    let mut args = std::env::args().skip(1).peekable();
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
            "--scene" => {
                opts.explicit_scene = true;
                opts.scene = value("--scene")?;
            }
            "--default-scene" => {
                let fallback = value("--default-scene")?;
                if !opts.explicit_scene { opts.scene = fallback; }
            }
            "--fresh" => opts.resume = Some(false),
            "--resume" => opts.resume = Some(true),
            "--fps-counter" => {
                args.next_if(|s| !s.starts_with('-'));
                genos_scene::FpsCounterSettings::cli()?;
            }
            flag if flag.starts_with("--fps-counter=") => {
                genos_scene::FpsCounterSettings::cli()?;
            }
            "--capture-ms" => {
                for item in value("--capture-ms")?.split(',') {
                    let ms = item.parse::<u32>().map_err(|_| "--capture-ms expects milliseconds")?;
                    if opts.capture_ms.last().is_some_and(|&last| last >= ms) {
                        return Err("--capture-ms times must increase".into());
                    }
                    opts.capture_ms.push(ms);
                }
            }
            "--capture-frames" => opts.capture = Capture::Sequence,
            "--drive" => opts.drive.push(value("--drive")?),
            "--ui-system" => opts.ui_system = Some(value("--ui-system")?.into()),
            "--ui-project" => opts.ui_project = value("--ui-project")?.into(),
            "--aa" => opts.aa = Some(Antialias::parse(&value("--aa")?)?),
            "--material-anisotropy" => opts.anisotropy = Some(value("--material-anisotropy")?),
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
            "--flora-studio" => opts.flora_studio.enabled = true,
            "--flora-clean" => opts.flora_studio.clean = true,
            "--flora-hour" => {
                let hour = value("--flora-hour")?
                    .parse::<f32>()
                    .map_err(|_| "Invalid hour")?;
                if !(0.0..24.0).contains(&hour) {
                    return Err("--flora-hour must be in [0, 24)".into());
                }
                opts.flora_studio.hour = Some(hour);
            }
            "--flora-camera" => {
                let pose = value("--flora-camera")?
                    .split(',')
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "Invalid camera coordinate")?;
                let [x, y, z, yaw, pitch, tan] = pose[..] else {
                    return Err("--flora-camera expects X,Y,Z,YAW,PITCH,TAN".into());
                };
                if tan <= 0. || !pose.iter().all(|x| x.is_finite()) {
                    return Err("Camera needs finite coordinates and positive TAN".into());
                }
                let mut camera = Camera::opening();
                camera.set_pose(genos_scene::Vec3::new(x, y, z), yaw, pitch);
                camera.view_tan = tan;
                opts.flora_studio.camera = Some(camera);
            }
            "--grass-brush" => opts.grass_brush = true,
            "--headless" => opts.headless = true,
            // Renderer reads this switch directly, as in the game launcher.
            "--performance-profile" => opts.performance_profile = true,
            "--viewer-gpu" => opts.viewer_gpu = true,
            "--audio-bank" => opts.audio_bank = Some(value("--audio-bank")?.into()),
            "--out" => opts.out = PathBuf::from(value("--out")?),
            other => return Err(format!("unknown argument {other}\n{USAGE}")),
        }
    }
    if opts.capture == Capture::Sequence && opts.frames.unwrap_or_default() == 0 {
        return Err("--capture-frames requires a positive --frames count".into());
    }
    if !opts.capture_ms.is_empty() && (opts.frames.unwrap_or_default() == 0 || opts.capture == Capture::Sequence) {
        return Err("--capture-ms requires positive --frames and excludes --capture-frames".into());
    }
    let preview = &opts.flora_studio;
    if !preview.enabled && (preview.camera.is_some() || preview.hour.is_some() || preview.clean) {
        return Err("Flora preview options require --flora-studio".into());
    }
    Ok(Some(opts))
}

/// Launch the Linux editor, optionally with project controls in the opening scene.
pub fn launch(open: Option<preview::OpenPreview>) -> ! {
    launch_editor(open.map(preview::Launch::Immediate))
}

/// Offer Play in each supported scene. Each press starts a new project preview.
pub fn launch_play(available: fn(&preview::LiveScene) -> bool, open: preview::OpenPreview) -> ! {
    launch_play_with_settings(available, open, None)
}

/// Register a project Settings page for each editable scene that supports it.
pub fn launch_play_with_settings(
    available: fn(&preview::LiveScene) -> bool,
    open: preview::OpenPreview,
    settings: Option<preview::OpenSettings>,
) -> ! {
    launch_editor(Some(preview::Launch::OnPlay(preview::Play { available, open, settings })))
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
    let history = resume::History::open(&opts);
    #[cfg(unix)]
    let log = session_log::start(&opts.out, history.as_ref().and_then(|h| h.last.as_ref()).map_or(&opts.scene, |v| &v.scene));
    let code = match run(&opts, project, history) {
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

use genos_editor_dock::input::{held, keys, lateral_keys, walk};

fn vehicle_steering(input: &InputSystem, previous: f32) -> f32 {
    steering_axis(
        lateral_keys(input, |k| input.keyboard.down(k)),
        lateral_keys(input, |k| input.keyboard.pressed(k)),
        previous,
    )
}

fn steering_axis(held: (bool, bool), pressed: (bool, bool), previous: f32) -> f32 {
    match held {
        (true, false) => 1.,
        (false, true) => -1.,
        (false, false) => 0.,
        (true, true) => match pressed {
            (true, false) => 1.,
            (false, true) => -1.,
            _ => previous,
        },
    }
}

fn place(camera: &mut Camera, editor: &Editor) {
    let orbit = editor.camera();
    preview::apply_lens(camera, None);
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
    open_flora: FloraPreview,
    grades: grades::Panel,
    modes: modes::Menu,
    groups: group_refresh::Watch,
    editor: Editor,
    vehicle: Option<vehicle::Preview>,
    play: Option<preview::Play>,
    preview: Option<Box<dyn preview::Preview>>,
    preview_ms: u64,
    settings: Option<Box<dyn preview::EditorSettings>>,
    settings_ready: bool,
    launch_filter: genos_load::Anisotropy,
    aa: Option<Antialias>,
    live: LiveScene,
    tools: genos_debug::Tools,
    camera: Camera,
    documents: documents::Documents,
    epoch: u64,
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
    fn editing(&self) -> bool {
        self.preview.is_none() && !self.editor.playing()
            && !self.live.loading() && self.editor.viewer_document().is_none()
    }

    /// A scene finished loading: the editor opens it as a new document.
    fn follow_epoch(&mut self) {
        if self.live.epoch() != self.epoch {
            self.epoch = self.live.epoch();
            self.preview = None;
            self.settings = None;
            self.settings_ready = false;
            self.editor.show_preview(None);
            self.brush.close();
            self.grades.close();
            self.modes = modes::Menu::default();
            self.vehicle = vehicle::Preview::parked(&mut self.live).unwrap_or_else(|err| {
                eprintln!("genos-editor: cannot park vehicle: {err}");
                None
            });
            self.editor.show_drive(None);
            self.editor.open_scene_with_overrides(self.live.scene().clone(), self.live.editor_overrides());
            self.editor.set_scene_name(self.live.scene_name());
            self.documents.loaded(&self.editor);
            follow(&mut self.editor, &self.camera);
        }
        self.editor.set_terrain_cells(self.live.terrain_cell_m());
        self.editor.set_terrain_bounds(self.live.terrain_bounds());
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

fn run(opts: &Options, project: Option<preview::Launch>, mut history: Option<resume::History>) -> Result<i32, String> {
    #[cfg(feature = "autocook")]
    let _cooking = if opts.headless { None } else { autocook::start() };
    let (open, play) = match project {
        Some(preview::Launch::OnPlay(play)) => (None, Some(play)),
        Some(preview::Launch::Immediate(open)) => (Some(open), None),
        None => (None, None),
    };
    let saved = history.as_ref().and_then(|h| h.last.as_ref());
    let Some(mut session) = start(opts, play, saved)? else {
        return Ok(0);
    };
    if (open.is_some() || session.rig.editor.playing()) && session.rig.vehicle.as_ref().is_some_and(vehicle::Preview::active) {
        return Err("a project preview cannot control a vehicle preview".into());
    }
    if let Some(open) = open {
        session.rig.preview = Some(open(&mut session.rig.live)?);
    }
    loop {
        let result = pump(opts, &mut session)?;
        if let Some(history) = &mut history {
            history.checkpoint(&session.rig, result.is_some());
        }
        if let Some(code) = result {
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
    editor.set_terrain_cells(live.terrain_cell_m());
    editor.set_terrain_bounds(live.terrain_bounds());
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
        editor.drive_on_terrain(text, &|eye| live.survey_height(eye))?;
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
fn start(opts: &Options, play: Option<preview::Play>, saved: Option<&resume::View>) -> Result<Option<Session>, String> {
    let launch = Instant::now();
    let materials = materials::load(opts.anisotropy.as_deref())?;
    let mut live = match saved {
        Some(view) if view.scene != opts.scene => LiveScene::open(&opts.out, &view.scene).or_else(|err| {
            eprintln!("genos-editor: could not restore {}: {err}", view.scene);
            LiveScene::open(&opts.out, &opts.scene)
        })?,
        _ => LiveScene::open(&opts.out, &opts.scene)?,
    };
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
    if let Some(view) = saved {
        let scene = genos_debug::Host::scene(live.host());
        scene.fps_counter.enabled = view.fps;
        scene.debug.light_gizmos = view.wireframes;
        editor.set_light_gizmos(view.lights);
        if let Err(err) = editor.set_antialias(&view.antialias) {
            eprintln!("genos-editor: ignoring saved anti-aliasing preference: {err}");
        }
    }
    editor.force_antialias(opts.aa.map(Antialias::name));
    startup::desktop_font(&mut editor);
    editor.open_scene_with_overrides(live.scene().clone(), live.editor_overrides());
    editor.set_viewport([f32_of(first.width), f32_of(first.height)]);
    let mut tools = genos_debug::Tools::new();
    tools.set_out_dir(opts.out.join("shots"));
    editor.set_scene_name(live.scene_name());
    let groups = group_refresh::Watch::new(&editor);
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
    renderer.set_material_settings(materials);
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
    if let Some(view) = saved.filter(|view| view.scene == live.scene_name()) {
        let c = view.camera;
        editor.set_camera(c.target, c.yaw, c.pitch, c.distance);
    }
    place(&mut camera, &editor);
    editor.set_play_available(play.is_some_and(|project| (project.available)(&live)));
    let vehicle = drive_opening(opts, &mut editor, &mut live, &mut camera, &mut tools, renderer)?;
    // A scripted camera can open beyond the scene's initial terrain window.
    // Start the capture clock with that window resident, even on slow disks.
    // Play opens its own camera. Loading the parked editor view first
    // can seed the indirect lighting with terrain the player never sees.
    if opts.headless && !opts.drive.is_empty() && !editor.playing()
        && live.terrain_cell_m().is_some() && !live.loading()
    {
        let eye = editor.camera().eye();
        if live.terrain_height(eye).is_none() {
            live.prepare_terrain(eye)?;
        }
    }
    // The runtime still has the unedited opening scene. Put the driven
    // scene there before the first reconcile, or that step would take
    // the runtime copy as a change and wipe the drives.
    live.replace_scene(editor.scene().clone());
    let host = genos_mcp::Host::new(editor.scene().clone(), camera.clone());
    let port = opts.mcp_port.unwrap_or_else(genos_mcp::listen_port);
    let server = genos_mcp::Server::start_on(host, port)?;
    eprintln!("genos-editor mcp {}", server.url());
    let size = (renderer.width(), renderer.height());
    let initial_pipelines = renderer.pipeline_times().len();
    let mut rig = Rig {
        groups,
        documents: documents::Documents::new(&editor),
        grades: grades::Panel::new(),
        modes: modes::Menu::default(),
        open_flora: opts.flora_studio.clone(),
        brush: grass_brush::Brush::new(opts.grass_brush && live.terrain_grass().is_some(), &opts.out, &live)?,
        editor,
        vehicle,
        play,
        preview: None,
        preview_ms: 0,
        settings: None,
        settings_ready: false,
        launch_filter: materials.anisotropy,
        aa: opts.aa,
        live,
        tools,
        camera,
        epoch: 0,
        motion: None,
        viewer_gpu,
        viewer_world: viewer_world::ViewerWorld::new(),
        ads_report: None,
    };
    rig.documents.reconcile(&mut rig.editor, &mut rig.live);
    Ok(Some(Session {
        owner,
        rig,
        sound: sound::Sound::for_session(opts),
        server: Some(server),
        terrain_view: genos_mcp::terrain_view::Publisher::open(),
        input: InputSystem::new(),
        focus: FocusGate::default(),
        size,
        drawn: 0,
        captured: 0,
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
    terrain_view: Option<genos_mcp::terrain_view::Publisher>,
    input: InputSystem,
    focus: FocusGate,
    size: (u32, u32),
    drawn: u32,
    captured: usize,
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
    /// Lock origin, or last absolute position when capture is unavailable.
    frozen: [f32; 2],
    /// The compositor refused a lock. Not asked for again.
    refused: bool,
}

impl PointerLock {
    /// The pointer position and relative motion the editor sees this frame.
    fn input(&mut self, at: [f32; 2], gated: &genos_window::GatedInput) -> ([f32; 2], Option<[f32; 2]>) {
        if self.held {
            (self.frozen, Some([gated.mouse_dx, gated.mouse_dy]))
        } else if self.refused {
            let [x, y] = std::mem::replace(&mut self.frozen, at);
            (at, Some([at[0] - x, at[1] - y]))
        } else {
            (at, None)
        }
    }

    /// Follow what the editor wants: lock for a drag, unlock after it.
    fn follow(&mut self, window: &mut Window, wants: bool, at: [f32; 2]) {
        if wants && !self.held && !self.refused {
            self.frozen = at;
            match window.lock_cursor() {
                Ok(()) => {
                    self.held = true;
                }
                Err(err) => {
                    eprintln!("genos-editor: pointer lock unavailable ({err}); mouse look stops at the screen edge");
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
    let mut profile = opts.performance_profile.then(|| (Instant::now(), String::new()));
    let mut mark = |stage: &str| {
        if let Some((previous, row)) = &mut profile {
            use std::fmt::Write;
            let now = Instant::now();
            let _ = write!(row, " {stage}={}", now.duration_since(*previous).as_micros());
            *previous = now;
        }
    };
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
    let rig = &mut session.rig;
    rig.documents.serve_live(&mut rig.editor, &mut rig.live, &rig.camera);
    if rig.live.terrain_cell_m().is_some() {
        rig.groups.poll(&mut rig.editor, Instant::now());
    }
    if let Some(view) = &session.terrain_view {
        let scene = rig.live.terrain_cell_m().and_then(|_| rig.live.entry().path.as_deref());
        view.poll(scene, || rig.editor.agent_context(&genos_json::object([])).ok());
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
    if let Some(world) = session.rig.live.terrain_world_mut() {
        // Both views share the plant batches. Keep the finer detail when
        // the previous frame had a magnified optic.
        let zoom = renderer.scope().map_or(1., genos_render::scope::ScopeView::magnification);
        world.vegetation_focal_px = zoom * 0.5 * f32_of(session.size.1) / session.rig.camera.view_tan.max(0.001);
    }
    apply_ui_calls(&mut session.rig, renderer);
    apply_context_calls(&mut session.rig);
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
    mark("input");
    let rig = &mut session.rig;
    preview::pump_scene(&mut rig.live, &mut rig.camera, renderer, rig.preview.as_deref())?;
    mark("stream");
    step(&mut session.rig, &frame, &gated, &session.input, renderer, scripted, now_ms)?;
    if clicks.is_none() {
        let looking = session.rig.captures_mouse()
            || session.rig.vehicle.as_ref().is_some_and(vehicle::Preview::looking);
        session.lock.follow(window, frame.focused && (looking || session.rig.editor.wants_pointer_lock()), at);
    }
    mark("step");
    let read = sync_scene(&mut session.rig, renderer);
    mark("sync");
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
    let viewport = [f32_of(renderer.width()), f32_of(renderer.height())];
    let overlay = if let Some(rects) = session.rig.brush.studio_overlay(viewport) {
        renderer.set_overlay_lines(&[]);
        renderer.set_overlay_quads(&[]);
        rects
    } else if session.rig.preview.as_ref().and_then(|p| p.screen()).is_some() {
        renderer.set_overlay_lines(&[]);
        renderer.set_overlay_quads(&[]);
        Vec::new()
    } else if let Some(preview) = session.rig.preview.as_ref().filter(|p| p.has_overlay()) {
        preview::draw_quads(renderer, Some(preview.as_ref()), viewport)?;
        if let Some((rects, lines)) = preview.overlay(viewport) {
            renderer.set_overlay_lines(&lines);
            rects
        } else {
            renderer.set_overlay_lines(&[]);
            Vec::new()
        }
    } else {
        let rig = &session.rig;
        let map = rig.settings.as_ref().filter(|_| rig.editing()).and_then(|s| s.climate_map());
        preview::draw_layers(renderer, rig.preview.as_deref(), viewport, map)?;
        paint_frame(&mut session.rig, renderer, plate)
    };
    mark("overlay");
    let result = finish_frame(opts, session, &overlay, read, &mut mark)?;
    mark("advance");
    if let Some((_, row)) = profile {
        use std::io::Write;
        writeln!(std::io::stdout().lock(), "EDITOR_US frame={}{}", session.drawn, row)
            .map_err(|e| format!("editor performance profile: {e}"))?;
    }
    Ok(result)
}

fn finish_frame(
    opts: &Options,
    session: &mut Session,
    overlay: &[ScreenRect],
    read: bool,
    mark: &mut impl FnMut(&str),
) -> Result<Option<i32>, String> {
    let renderer = &mut *session.owner.device;
    session.drawn = session.drawn.saturating_add(1);
    let limit = opts.frames.is_some_and(|limit| session.drawn >= limit);
    let times = &opts.capture_ms;
    let mut due = None;
    if let Some(&target) = times.get(session.captured) {
        if let Some(now) = session.rig.preview.as_ref().and_then(|p| p.capture_time_ms()) {
            eprintln!("preview_frame frame={} time_ms={now} elapsed_us={}", session.drawn, session.born.elapsed().as_micros());
            if now >= target {
                if times.get(session.captured + 1).is_some_and(|&next| now >= next) {
                    return Err(format!("Multiple preview times crossed at {now} ms, first requested {target} ms"));
                }
                due = Some((target, now));
                session.captured += 1;
            }
        }
        if limit && session.captured < times.len() {
            return Err(format!("Frame limit reached before preview capture at {} ms", times[session.captured]));
        }
    }
    let last = limit || (!times.is_empty() && session.captured == times.len());
    let shot = genos_mcp::take_shot_request();
    let read_back = read || shot || last || due.is_some() || opts.capture == Capture::Sequence;
    let pixels = draw_frame(&mut session.rig, renderer, overlay, read_back, shot, &mut session.clock)?;
    mark("draw");
    if let Some(samples) = renderer.take_performance_samples() {
        use std::io::Write;
        std::io::stdout().lock().write_all(samples.as_bytes())
            .map_err(|e| format!("editor performance profile: {e}"))?;
    }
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
    if let Some((target, now)) = due {
        let name = format!("preview-{target:06}.png");
        write_shot(&opts.out, &name, renderer, pixels.as_deref())?;
        eprintln!("preview_capture frame={} target_ms={target} time_ms={now}", session.drawn);
    }
    if opts.capture == Capture::Sequence {
        let name = format!("frame-{:06}.png", session.drawn);
        write_shot(&opts.out, &name, renderer, pixels.as_deref())?;
    }
    if last {
        write_shot(&opts.out, "editor.png", renderer, pixels.as_deref())?;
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
    let preview = rig.preview.as_deref().filter(|_| rig.editor.viewer_document().is_none());
    let studio = preview.and_then(preview::Preview::world);
    if preview.is_some() {
        preview::apply_lens(&mut rig.camera, preview);
    }
    let aa = match (rig.aa, preview) {
        (None, None) => Some(Antialias::parse(rig.editor.antialias())?),
        (forced, _) => forced,
    };
    preview::apply_graphics(renderer, preview, rig.launch_filter, aa);
    let pixels = if let Some((world, camera)) = rig.brush.studio_view() {
        renderer.set_scope(None);
        renderer.draw_with_overlay(world, camera, overlay, want, false)?
    } else if let Some(screen) = rig.preview.as_ref().and_then(|p| p.screen()) {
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
    } else if let Some(studio) = studio {
        renderer.draw_with_overlay(studio, &rig.camera, overlay, want, false)?
    } else {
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
    rig.follow_epoch();
    let (at, left) = scripted.unwrap_or(([frame.pointer_x, frame.pointer_y], gated.mouse_left));
    rig.editor.set_scene_name(rig.live.scene_name());
    let mut pointer = editor_input(at, left, gated, input, now_ms);
    pointer.motion = rig.motion;
    refresh_components(rig);
    if rig.open_flora.enabled && !rig.live.loading() {
        let preview = std::mem::take(&mut rig.open_flora);
        rig.brush.open_studio(&rig.live)?;
        rig.brush.studio_preview(preview.camera, preview.hour, preview.clean)?;
    }
    if rig.brush.in_studio() {
        if input.keyboard.pressed(InputCode::key_period) {
            pointer.keys.push(EditorKey::Char('.'));
        }
        rig.brush.studio_input(&mut rig.live, &pointer, frame.focused || scripted.is_some());
        return Ok(());
    }
    let in_settings = rig.editor.debug_rect().is_some();
    let preview_input = !in_settings && frame.focused && rig.editor.viewport_keys() && !pointer.ctrl;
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
    let show_modes = !previewing && rig.live.terrain_cell_m().is_some() && rig.live.entry().path.is_some()
        && !rig.live.loading() && rig.editor.viewport_keys()
        && !rig.vehicle.as_ref().is_some_and(vehicle::Preview::active)
        && rig.motion.is_none();
    let can_grade = show_modes && (frame.focused || scripted.is_some());
    let can_paint = can_grade && rig.live.terrain_grass().is_some();
    if rig.editor.cells_open() {
        rig.grades.active = false;
    }
    if rig.editor.cells_open() && rig.brush.active {
        rig.brush.toggle();
    }
    if can_paint && input.keyboard.pressed(InputCode::key_b) && !pointer.ctrl {
        rig.grades.active = false;
        rig.brush.toggle();
        pointer.keys.retain(|k| !matches!(k, EditorKey::Char('b' | 'B')));
    }
    if let Some(play) = rig.play {
        rig.editor.set_play_available(!rig.brush.active && !rig.grades.active && !rig.live.loading() && (play.available)(&rig.live));
    }
    let picture = rig.editor.camera().picture(f32_of(renderer.width()), f32_of(renderer.height()));
    rig.mode_input(&mut pointer, picture, show_modes, can_grade);
    rig.grades.update(&mut rig.live, &mut pointer, picture, can_grade);
    if rig.grades.active && rig.brush.active {
        rig.brush.toggle();
    }
    rig.brush.update(&mut rig.live, &mut pointer, picture, can_paint);
    if rig.brush.active {
        rig.grades.active = false;
    }
    if can_grade && (rig.grades.active || rig.brush.active) && rig.editor.cells_open() {
        rig.editor.drive(r#"{"do":"command","id":"viewport"}"#)?;
    }
    if let Some(eye) = rig.grades.eye.take().or_else(|| rig.brush.take_frame(&rig.live, picture)) {
        rig.editor.look_from(eye, 0., -genos_scene::PITCH_LIMIT);
    }
    let height = |eye| rig.live.survey_height(eye);
    let takeover = rig.captures_mouse()
        || rig.preview.as_ref().is_some_and(|p| p.screen().is_some() || p.has_overlay());
    let before_walk = rig.editor.camera().eye();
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
    if !takeover {
        rig.editor.constrain_walk(before_walk, |a, b| rig.live.tree_walk_fraction(a, b));
    }
    let active = if takeover { frame.focused } else { preview_input && rig.editor.viewport_keys() };
    let screen = preview::ScreenInput {
        size: [renderer.width(), renderer.height()],
        position: at,
        down: left,
        right_down: frame.focused && input.mouse.down(InputCode::mouse_right),
        wheel: gated.wheel_y,
    };
    if let Err(error) = rig.step_preview(renderer, now_ms, screen, active.then_some(input)) {
        if rig.play.is_none() {
            return Err(error);
        }
        eprintln!("genos-editor: {error}");
        rig.leave_preview();
        rig.editor.play_failed(error);
    }
    save_edits(&mut rig.editor, &mut rig.live);
    for open in rig.editor.take_opens() {
        eprintln!("genos-editor: no {} view opens from the editor ({})", open.kind.name(), open.asset);
    }
    place(&mut rig.camera, &rig.editor);
    let editing = rig.editing();
    if editing && !rig.settings_ready {
        if let Some(open) = rig.play.and_then(|play| play.settings) {
            rig.settings = open(&rig.live)?;
        }
        rig.settings_ready = true;
    }
    apply_debug(rig, renderer)?;
    if editing {
        if let Some(settings) = &mut rig.settings {
            let seconds = preview::frame_seconds(&mut rig.preview_ms, now_ms);
            settings.update(&mut rig.live, preview::View {
                eye: rig.camera.position,
                yaw: rig.camera.yaw,
                pitch: rig.camera.pitch,
                hint: String::new(),
            }, seconds)?;
        }
    }
    refresh_components(rig);
    let mut model = rig.live.panel(&rig.tools);
    let mut open = None;
    if let Some(project) = rig.preview.as_mut() {
        if let Some(page) = project.settings_page() {
            if project.take_settings_request() {
                open = Some(page.id);
            }
            model.blocks.push(genos_ui::PanelBlock::Tabs(genos_ui::PanelTabs {
                id: page.id,
                tabs: vec![page],
            }));
        }
    }
    if editing {
        if let Some(settings) = &mut rig.settings {
            let page = settings.page();
            if settings.take_request() {
                open = Some(page.id);
            }
            model.blocks.push(genos_ui::PanelBlock::Tabs(genos_ui::PanelTabs {
                id: page.id,
                tabs: vec![page],
            }));
        }
    }
    rig.editor.show_debug(model.blocks, model.tab, model.folds);
    if let Some(id) = open {
        rig.editor.open_settings_page(id)?;
    }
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

/// Settings uses the same settings code as the lighting program's menu.
fn apply_debug(rig: &mut Rig, renderer: &mut Renderer) -> Result<(), String> {
    let mut actions = rig.editor.take_ui_actions();
    for event in rig.editor.take_debug_events() {
        match event {
            DebugEvent::Act(action) => {
                let handled = match &mut rig.preview {
                    Some(project) => project.apply_setting(&action),
                    None => rig.settings.as_mut().is_some_and(|s| s.apply(&action)),
                };
                if !handled {
                    actions.push(action);
                }
            }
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
            rig.documents.reconcile(&mut rig.editor, &mut rig.live);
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
    rig: &mut Rig,
    renderer: &mut Renderer,
    plate: FpsPlate<'_>,
) -> Vec<ScreenRect> {
    let Rig { editor, live, tools, brush, grades, .. } = rig;
    editor.set_terrain_cells(live.terrain_cell_m());
    editor.set_terrain_bounds(live.terrain_bounds());
    let paint = editor.paint_on_terrain(&|eye| live.survey_height(eye));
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
    grades.overlay(&mut overlay, &mut lines);
    rig.draw_modes(&mut overlay, &mut lines);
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
    rig.documents.reconcile(&mut rig.editor, &mut rig.live);
    genos_mcp::inspect::set_editor_preview(rig.editor.previewing());
    let read = rig.tools.before_draw(&mut genos_debug::Ctx {
        renderer,
        camera: &mut rig.camera,
        host: rig.live.host(),
    });
    rig.follow_epoch();
    rig.documents.reconcile(&mut rig.editor, &mut rig.live);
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

fn write_shot(out: &std::path::Path, name: &str, renderer: &Renderer, pixels: Option<&[u8]>) -> Result<(), String> {
    let Some(px) = pixels else {
        return Err(format!("{name} was not read back"));
    };
    std::fs::create_dir_all(out).map_err(|err| err.to_string())?;
    let path = out.join(name);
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
    fn captured_look_tracks_fractional_counts_and_distance() {
        use super::preview::mouse_look;
        use std::f32::consts::TAU;

        let [yaw, pitch] = mouse_look([0.25, 0.5]);
        assert!((yaw * 40_000. - TAU).abs() < 1e-6);
        assert!((pitch * 20_000. + TAU).abs() < 1e-6);
        assert_eq!(mouse_look([0.5, 1.]), [2. * yaw, 2. * pitch]);
    }

    #[test]
    fn mouse_look_uses_each_delta_once_even_if_the_compositor_refuses_capture() -> Result<(), String> {
        use super::{preview::mouse_look, PointerLock};
        let origin = [100., 200.];
        let moved = [110., 180.];
        let mut fallback = PointerLock { frozen: origin, refused: true, held: false };
        let mut locked = PointerLock { frozen: origin, refused: false, held: true };
        let raw = genos_window::GatedInput { mouse_dx: 10., mouse_dy: -20., ..Default::default() };
        let (p, relative) = locked.input(origin, &raw);
        assert_eq!(p, origin);
        let (p, absolute) = fallback.input(moved, &genos_window::GatedInput::default());
        assert_eq!(p, moved);
        let look = mouse_look(relative.ok_or("missing relative motion")?);
        assert!(look[0] > 0. && look[1] > 0.);
        assert_eq!(mouse_look(absolute.ok_or("missing fallback motion")?), look);
        assert_eq!(fallback.input(moved, &genos_window::GatedInput::default()).1, Some([0.; 2]));
        assert_eq!(PointerLock::default().input(moved, &raw), (moved, None));
        Ok(())
    }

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
