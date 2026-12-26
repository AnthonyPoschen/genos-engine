#![expect(
    clippy::as_conversions,
    reason = "TODO(lint-2026-10-14): pre-existing cast. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_lossless,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_possible_truncation,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_precision_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::cast_sign_loss,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::explicit_iter_loop,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::manual_pattern_char_comparison,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::many_single_char_names,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::missing_errors_doc,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::must_use_candidate,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::too_many_lines,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![cfg_attr(
    test,
    expect(clippy::expect_used, reason = "a test aborts when a fixture fails")
)]
#![cfg_attr(
    test,
    expect(clippy::unwrap_used, reason = "a test aborts when a fixture fails")
)]
#![expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "TODO(lint-2026-10-14): pedantic backlog. docs/LINT_RULES.md"
)]
#![expect(
    clippy::wildcard_enum_match_arm,
    reason = "TODO(lint-2026-10-14): pre-existing wildcard match. docs/LINT_RULES.md"
)]

//! The frame side of the debug tools: runs queued commands against the renderer,
//! the scene and the camera, holds edits the example's own update would undo, and
//! answers waits and captures after the frames they need.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use genos_mcp::json::Value;
use genos_render::{DebugView, Renderer, SceneRead, ScreenRect, ViewMode};
use genos_scene::{Camera, Light, LightingPreset, LightingSettings, Scene, Vec3, PITCH_LIMIT};

use crate::image::{Flicker, Image, Region};
use crate::knobs::{CheckpointPose, Host, Knob, LoadPace};
use crate::reference::{self, RefSetup, Reference};
use crate::settings_update::{apply_event_loop_update, apply_net_update, event_loop_value, net_value};
use crate::value::{list, num, obj, text, vec3, Args};

mod present;
mod settings;
mod projectors;
mod water;
mod heat;
use present::{capture_at, diff_value, frames_reply, read_this_draw, settle_on_present, shots_on_present};
use settings::{
    apply_animation_update, apply_debug_update, apply_fog_update, apply_fps_update,
    apply_hdr_update, apply_lighting_update, apply_material_update, apply_menu_update, apply_particle_update,
    apply_reflection_update, fog_settings_value, fog_stats_value, fps_counter_value, hdr_value,
    lighting_report, menu_value, particle_settings_value, particle_stats_value, reflection_stats_value,
    reflection_value,
};

/// Scene seconds per frame when time runs on a fixed step.
pub const DEFAULT_STEP: f32 = 1.0 / 60.0;

/// What the example hands the tools before it draws.
pub struct Ctx<'a> {
    pub renderer: &'a mut Renderer,
    pub camera: &'a mut Camera,
    pub host: &'a mut dyn Host,
}

/// Where the frame's time went, as the example measured it.
#[derive(Clone, Debug, Default)]
pub struct FrameTiming {
    /// Wall time since the last frame began.
    pub frame_ms: f64,
    /// CPU time of the draw call.
    pub draw_ms: f64,
    /// GPU time of the picture, when the example profiles it.
    pub gpu_ms: Option<f64>,
}

/// What a picture shows: a debug view of the faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub view: DebugView,
}

impl Look {
    /// `full`, `direct`, `bounce`, `nobounce` (the same as `direct`), `albedo`,
    /// `normal`, `depth`, `light:I`, `variance`, `path`, `voxels`.
    pub fn parse(spec: &str) -> Result<Self, String> {
        let (head, arg) = match spec.split_once(':') {
            Some((h, a)) => (h.trim(), Some(a.trim())),
            None => (spec.trim(), None),
        };
        let mut look = Look {
            view: DebugView::default(),
        };
        look.view.mode = if head == "nobounce" {
            ViewMode::Direct
        } else {
            ViewMode::parse(head).ok_or_else(|| {
                format!(
                    "unknown view {head}: use full, direct, bounce, nobounce, albedo, normal, depth, light:I, variance, path, voxels"
                )
            })?
        };
        if let Some(a) = arg {
            if look.view.mode != ViewMode::Light {
                return Err(format!(
                    "{head} takes no argument (bounce limits went with the old lighting)"
                ));
            }
            look.view.lamp = a
                .parse()
                .map_err(|_| format!("light:{a} needs a lamp index"))?;
        }
        Ok(look)
    }

    pub fn name(&self) -> String {
        match self.view.mode {
            ViewMode::Light => format!("light:{}", self.view.lamp),
            mode => mode.name().to_string(),
        }
    }
}

#[derive(Clone, Debug)]
struct Path {
    points: Vec<Vec3>,
    frames: u32,
    start: u64,
    looped: bool,
}

impl Path {
    fn at(&self, frame: u64) -> Vec3 {
        let n = self.points.len();
        if n == 1 {
            return self.points[0];
        }
        let mut t = (frame.saturating_sub(self.start)) as f32 / self.frames.max(1) as f32;
        t = if self.looped { t.fract() } else { t.min(1.0) };
        let f = t * (n - 1) as f32;
        let i = (f.floor() as usize).min(n - 2);
        let s = f - i as f32;
        self.points[i] + (self.points[i + 1] - self.points[i]) * s
    }
}

#[derive(Clone, Debug, Default)]
struct LightEdit {
    off: bool,
    /// The colour the light had when it was turned off. A scene that keeps
    /// its lights from frame to frame (a still scene) has no other record of
    /// it: turned on again, the lamp stayed black.
    was: Option<[f32; 3]>,
    color: Option<[f32; 3]>,
    intensity: Option<f32>,
    position: Option<Vec3>,
    path: Option<Path>,
}

impl LightEdit {
    fn apply(&mut self, light: &mut Light, frame: u64) {
        if !self.off {
            if let Some(was) = self.was.take() {
                if light.color.iter().all(|c| *c == 0.0) {
                    light.color = was;
                }
            }
        }
        if let Some(path) = &self.path {
            light.position = path.at(frame);
        } else if let Some(p) = self.position {
            light.position = p;
        }
        if let Some(c) = self.color {
            light.color = c;
        }
        if let Some(k) = self.intensity {
            light.color = light.color.map(|c| c * k);
        }
        if self.off {
            if light.color.iter().any(|c| *c != 0.0) {
                self.was = Some(light.color);
            }
            light.color = [0.0; 3];
        }
    }
}

#[derive(Clone, Debug, Default)]
struct ObjectEdit {
    position: Option<Vec3>,
    yaw: Option<f32>,
    /// Radians per second added on top of the example's turn.
    spin: f32,
    spun: f32,
    frozen: Option<(Vec3, f32)>,
    path: Option<Path>,
    /// Material override, 0 to 1. Only the reference tracer reads these today:
    /// solids have no roughness or metallic in the live renderer until the
    /// specular pass (ADR 0024) lands, so the picture ignores them.
    roughness: Option<f32>,
    metallic: Option<f32>,
}

/// A picture a job wants this frame.
///
/// `ui` keeps the debug menu, the menu tab, the frame-rate plate, and tool
/// overlays in the readback. It is false unless the command set it.
#[derive(Clone, Copy, Debug)]
struct Shot {
    look: Look,
    ui: bool,
}

enum Then {
    /// Save each picture; reply with paths and luminance.
    Save {
        paths: Vec<Option<PathBuf>>,
        names: Vec<Option<String>>,
        size: Option<(u32, u32)>,
        region: Region,
    },
    /// Diff the two pictures.
    Diff {
        out: Option<PathBuf>,
        threshold: u8,
        gain: f32,
        region: Region,
    },
}

/// A picture saved from one known present.
///
/// `path` is already resolved against the shot directory. `size` resamples
/// that present; it does not draw another one.
#[derive(Clone)]
struct FrameCapture {
    path: Option<PathBuf>,
    size: Option<(u32, u32)>,
    look: Look,
    ui: bool,
}

/// Presents still owed after the settle present, and the ids frozen there.
struct SettleHold {
    /// Tail presents not yet drawn, including the one that saves.
    left: u32,
    /// Tail presents requested. The saved present is `settled_frame + total`.
    total: u32,
    settled_frame: u64,
    settled_still: u32,
    settled_frames: u32,
    settled_wall_ms: f64,
    capture: Option<FrameCapture>,
}

enum Job {
    Frames {
        left: u32,
        /// Present count when the job was taken, before any of its presents.
        accepted: u64,
    },
    Settle {
        left: u32,
        quiet: u32,
        need: u32,
        frames: u32,
        /// Wall milliseconds until settle. The tail does not add to this.
        wall_ms: f64,
        /// Presents to draw after the settle present. None replies on that present.
        then_frames: Option<u32>,
        capture: Option<FrameCapture>,
        hold: Option<SettleHold>,
    },
    Shots {
        shots: Vec<Shot>,
        got: Vec<Image>,
        then: Then,
        /// Present index these pixels must come from. None takes the next present.
        at: Option<u64>,
    },
    /// Trace a ground-truth reference off the frame thread, then (optionally)
    /// compare a live picture with it.
    Reference(Box<RefJob>),
    Flicker {
        left: u32,
        shot: Shot,
        flicker: Flicker,
        heatmap: Option<PathBuf>,
        frames_dir: Option<PathBuf>,
        index: u32,
    },
    /// A scene command is running off the frame thread; the host answers by ticket.
    SceneCommand {
        ticket: u64,
    },
    /// A scene file is loading off the frame thread.
    SceneLoad {
        name: String,
        checkpoint: String,
    },
}

/// The layers a reference writes: `full` the picture alone, `specular` also
/// the primary specular lobe alone (`<prefix>-reference-spec.png`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Aov {
    Full,
    Specular,
}

struct RefJob {
    /// Where traces are kept for reuse (None: always trace).
    cache: Option<PathBuf>,
    spp: u32,
    max_spp: u32,
    noise_target: f32,
    seconds: f32,
    block: u32,
    max_bounces: u32,
    /// Trace the scene's triangles instead of its analytic shapes.
    triangles: bool,
    /// What the trace saw ([`RefSetup::geometry`]), for the reply. A stored
    /// reference keeps the name of the request.
    geometry: &'static str,
    /// `aov`: which layers to write besides the full picture.
    aov: Aov,
    size: (u32, u32),
    worker: Option<std::thread::JoinHandle<Reference>>,
    reference: Option<Reference>,
    /// Frames the live picture must wait after the trace starts.
    frames_left: u32,
    /// None: only trace (the `reference` command).
    shot: Option<Shot>,
    live: Option<Image>,
    name: String,
    prefix: Option<String>,
    grid: (u32, u32),
    region: Region,
    paused: bool,
    /// Scene-referred read of the live frame. None falls back to the display image.
    scene: Option<SceneRead>,
    /// The live picture used the legacy shoulder, so a missing scene image may undo it.
    legacy_display: bool,
    /// `measure: true` ([`RefTiming::Measure`]): see there.
    timing: RefTiming,
}

/// When a reference job takes its live picture and its trace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RefTiming {
    /// The frame after the trace (and `frames`); frames draw while it traces.
    Interactive,
    /// Scripted and headless measurement. Exactly one frame is drawn, so the
    /// lighting updates once per measurement: the draw after the request. It is the
    /// live picture for `compare`, after `frames`. `reference` has no live picture,
    /// so `frames` is ignored. The frame thread then joins the CPU trace, and window
    /// events are not handled until the trace ends.
    Measure,
}

/// The `measure` argument of `reference` and `compare` (default interactive).
fn ref_timing(args: &Args) -> Result<RefTiming, String> {
    Ok(if args.bool("measure")? == Some(true) {
        RefTiming::Measure
    } else {
        RefTiming::Interactive
    })
}

impl RefJob {
    /// Whether this draw's picture is the live one.
    fn live_due(&self) -> bool {
        self.shot.is_some()
            && self.live.is_none()
            && self.frames_left == 0
            && (self.timing == RefTiming::Measure || self.reference.is_some())
    }

    /// One drawn frame: counts down `frames`, takes the trace once it is done
    /// (blocking in measure mode once the live picture is held), and holds `image`
    /// as the live picture when it is due. True when `image` was taken.
    fn on_draw(&mut self, image: Option<&Image>) -> bool {
        self.frames_left = self.frames_left.saturating_sub(1);
        let mut took = false;
        if self.live_due() {
            if let Some(img) = image {
                self.live = Some(img.clone());
                took = true;
            }
        }
        let wait =
            self.timing == RefTiming::Measure && (self.live.is_some() || self.shot.is_none());
        if self
            .worker
            .as_ref()
            .is_some_and(|w| wait || w.is_finished())
        {
            self.reference = self.worker.take().and_then(|w| w.join().ok());
            if self.reference.is_none() {
                self.shot = None;
            }
        }
        if !took && self.live_due() {
            if let Some(img) = image {
                self.live = Some(img.clone());
                took = true;
            }
        }
        took
    }
}

struct Running {
    id: u64,
    job: Job,
}

/// The debug tools for one picture. See `docs/systems/debugging.md`.
pub struct Tools {
    /// A value the command being dispatched wants joined to its job's reply
    /// (`mesh_context` and its screenshot), then the same by command id.
    attach_next: Option<Value>,
    attach: Vec<(u64, Value)>,
    frame: u64,
    paused: bool,
    fixed_dt: Option<f32>,
    steps_left: u32,
    dt: f32,
    look: Look,
    lights: HashMap<usize, LightEdit>,
    added: Vec<(Light, LightEdit)>,
    solo: Option<usize>,
    objects: HashMap<usize, ObjectEdit>,
    camera_path: Option<(Path, Vec<(f32, f32)>)>,
    jobs: Vec<Running>,
    /// Shot read this frame, if any.
    reading: Option<Shot>,
    captures: HashMap<String, Image>,
    references: HashMap<String, Reference>,
    timing: VecDeque<(u64, FrameTiming)>,
    overlay: Vec<ScreenRect>,
    quit: Option<i32>,
    out_dir: PathBuf,
    /// `<out>/gi`. Live `frames.csv` and a written scenario summary land here.
    gi_dir: PathBuf,
    /// Last sample sequence already appended to `frames.csv`.
    gi_flushed: u64,
    base_lights: usize,
    /// Last reflection pass: ray count, view count, GPU time, image bytes.
    reflection_stats: Option<genos_render::ReflectionGrade>,
    /// Editor gizmos for the current selection. Empty until `editor_gizmo_select`.
    gizmos: genos_gizmo::Session,
}

fn picture_pixels(value: u32) -> f32 {
    match u16::try_from(value) {
        Ok(small) => f32::from(small),
        Err(_) => f32::from(u16::MAX),
    }
}

impl Default for Tools {
    fn default() -> Self {
        Self::new()
    }
}

impl Tools {
    /// Register the commands on the MCP port and start with the picture as it is.
    pub fn new() -> Self {
        genos_mcp::command::register(crate::commands::specs());
        genos_mcp::command::publish(crate::commands::public_names());
        Self {
            attach_next: None,
            attach: Vec::new(),
            frame: 0,
            paused: false,
            fixed_dt: None,
            steps_left: 0,
            dt: 0.0,
            look: Look {
                view: DebugView::default(),
            },
            lights: HashMap::new(),
            added: Vec::new(),
            solo: None,
            objects: HashMap::new(),
            camera_path: None,
            jobs: Vec::new(),
            reading: None,
            captures: HashMap::new(),
            references: HashMap::new(),
            timing: VecDeque::new(),
            overlay: Vec::new(),
            quit: None,
            out_dir: genos_mcp::discovery_dir().join("shots"),
            gi_dir: PathBuf::from("genos-debug").join("gi"),
            gi_flushed: 0,
            base_lights: 0,
            reflection_stats: None,
            gizmos: genos_gizmo::Session::standard(),
        }
    }

    /// Where captures without a path go.
    pub fn set_out_dir(&mut self, dir: PathBuf) {
        self.out_dir = dir;
    }

    /// Where GI pass times and work counters are written. Default `genos-debug/gi`.
    pub fn set_gi_dir(&mut self, dir: PathBuf) {
        self.gi_dir = dir;
    }

    /// The view the next frame shows, unless a capture job asks for another.
    pub fn set_view(&mut self, mode: ViewMode) {
        self.look.view = DebugView { mode, lamp: 0 };
    }

    /// The view `set_view` stored. A panel uses it to mark the current picture.
    pub fn view_mode(&self) -> ViewMode {
        self.look.view.mode
    }

    /// The headless loop must keep drawing until all accepted jobs can reply.
    pub fn has_pending_jobs(&self) -> bool {
        !self.jobs.is_empty()
    }

    /// Whether the capture being read this frame keeps debug overlays.
    /// A frame with no capture job uses `cli_ui` (`--ui`).
    pub fn show_capture_overlay(&self, cli_ui: bool) -> bool {
        match self.reading {
            Some(shot) => shot.ui,
            None => cli_ui,
        }
    }

    /// Forget light, object, and camera-path edits. A scene switch calls this so
    /// the previous scene's edits do not land on the new one.
    pub fn drop_scene_edits(&mut self) {
        self.lights.clear();
        self.added.clear();
        self.solo = None;
        self.objects.clear();
        self.camera_path = None;
    }

    /// Run scene time on a fixed step from the start (a script or a test).
    pub fn set_fixed_step(&mut self, dt: Option<f32>) {
        self.fixed_dt = dt;
    }

    /// The fixed step, when scene time runs on one.
    pub fn fixed_step(&self) -> Option<f32> {
        self.fixed_dt
    }

    /// Hold the scene clock. MCP `step`, or [`Self::request_steps`], advances it.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Queue scene frames. The next `scene_dt` calls consume them one at a time.
    pub fn request_steps(&mut self, frames: u32) {
        self.steps_left = self.steps_left.saturating_add(frames.max(1));
    }

    /// Scene seconds this frame should advance: 0 while paused (unless stepping),
    /// the fixed step when set, else `real_dt`.
    pub fn scene_dt(&mut self, real_dt: f32) -> f32 {
        let step = self.fixed_dt.unwrap_or(real_dt);
        self.dt = if self.steps_left > 0 {
            self.steps_left -= 1;
            self.fixed_dt.unwrap_or(DEFAULT_STEP)
        } else if self.paused {
            0.0
        } else {
            step
        };
        self.dt
    }

    /// A `quit` command asked the example to stop, with this exit code.
    pub fn quit_code(&self) -> Option<i32> {
        self.quit
    }

    /// Ask the example to stop.
    pub fn request_quit(&mut self, code: i32) {
        self.quit = Some(code);
    }

    /// Rectangles the tools draw over the picture (probe markers).
    pub fn overlay(&self) -> &[ScreenRect] {
        &self.overlay
    }

    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Run queued commands, put back the edits the example's update undid, and set
    /// the view. True when the example must read the picture back this frame.
    pub fn before_draw(&mut self, ctx: &mut Ctx) -> bool {
        let aspect =
            f64::from(ctx.renderer.width().max(1)) / f64::from(ctx.renderer.height().max(1));
        genos_mcp::inspect::pull_drawn(ctx.host.scene(), ctx.camera);
        genos_mcp::inspect::publish_scene(ctx.host.scene(), ctx.camera, aspect);
        self.accept_commands(Some(ctx));
        genos_mcp::inspect::push_edits(ctx.host.scene());
        self.poll_scene_loads(ctx);
        self.poll_scene_commands(ctx);
        self.apply_edits(ctx.host.scene());
        self.apply_camera_path(ctx.camera);
        let materials = self.materials(ctx.host.scene().solid_len());
        for running in &mut self.jobs {
            if let Job::Reference(job) = &mut running.job {
                if job.worker.is_none() && job.reference.is_none() {
                    let setup = RefSetup {
                        max_bounces: job.max_bounces,
                        triangles: job.triangles,
                        max_spp: job.max_spp.max(job.spp),
                        noise_target: job.noise_target,
                        seconds: job.seconds,
                        specular: job.aov == Aov::Specular,
                        materials: materials.clone(),
                        meshes: ctx.host.gltf_surface(),
                        ..RefSetup::from_camera(
                            ctx.host.scene(),
                            ctx.camera,
                            job.size.0,
                            job.size.1,
                            job.spp,
                        )
                    };
                    job.geometry = setup.geometry();
                    let cache = job.cache.clone();
                    job.worker = Some(std::thread::spawn(move || {
                        use std::sync::atomic::Ordering;
                        reference::RENDERING.fetch_add(1, Ordering::SeqCst);
                        let r = match cache {
                            Some(dir) => reference::render_cached(&setup, &dir),
                            None => reference::render(&setup),
                        };
                        reference::RENDERING.fetch_sub(1, Ordering::SeqCst);
                        r
                    }));
                }
            }
        }
        let read = self.arm_readback();
        let look = self.reading.map_or(self.look, |s| s.look);
        ctx.renderer.set_debug_view(look.view);
        self.overlay.clear();
        read
    }

    /// `take` once, at the start of the present. A command that arrives after
    /// this returns is taken on a later present. `before_draw` is this plus the
    /// device. `ctx` is absent only when the command does not touch the device.
    fn accept_commands(&mut self, mut ctx: Option<&mut Ctx>) {
        for cmd in genos_mcp::command::take().unwrap_or_default() {
            let args = Args(&cmd.args);
            let result = self.dispatch(&cmd.name, &args, ctx.as_deref_mut());
            let attached = self.attach_next.take();
            match result {
                Ok(Step::Reply(value)) => genos_mcp::command::reply(cmd.id, Ok(value)),
                Ok(Step::Job(job)) => {
                    self.attach.extend(attached.map(|value| (cmd.id, value)));
                    self.jobs.push(Running { id: cmd.id, job });
                }
                Err(err) => genos_mcp::command::reply(cmd.id, Err(err)),
            }
        }
    }

    fn dispatch(
        &mut self,
        name: &str,
        args: &Args,
        mut ctx: Option<&mut Ctx>,
    ) -> Result<Step, String> {
        let ui_default = ctx
            .as_deref_mut()
            .is_some_and(|ctx| ctx.host.scene().debug.ui);
        // The reference tracer shoots rays from a perspective eye.
        if matches!(name, "reference" | "compare") && ctx.as_deref().is_some_and(|ctx| ctx.camera.parallel_half > 0.0) {
            return Err(format!("{name} needs a perspective view: the camera is in a parallel (orthographic) projection"));
        }
        if let Some(step) = self.frame_job(name, args, ui_default)? {
            return Ok(step);
        }
        let Some(ctx) = ctx else {
            return Err(format!("{name} needs the frame device"));
        };
        self.run(name, args, ctx)
    }

    /// Whether this present's picture must be read. The present is still
    /// `self.frame`; the draw about to happen is `self.frame + 1`.
    fn arm_readback(&mut self) -> bool {
        self.reading = self
            .jobs
            .iter()
            .find_map(|running| read_this_draw(self.frame, &running.job));
        self.reading.is_some()
    }

    /// Feed the frame's picture and stats to the waiting jobs and answer the done ones.
    pub fn after_draw(
        &mut self,
        renderer: &mut Renderer,
        pixels: Option<&[u8]>,
        timing: FrameTiming,
    ) {
        let offered = match (self.reading, pixels) {
            (Some(_), Some(px)) => {
                Some(Image::from_bgra(renderer.width(), renderer.height(), px))
            }
            _ => None,
        };
        let stats = renderer.settle_stats();
        // The lighting has settled and a frame drawn from its held light is on screen.
        let settled_now = renderer.picture_settled() && stats.settled;
        self.apply_present(
            offered,
            settled_now,
            stats.still_frames,
            timing.frame_ms,
            Some(timing),
            Some(renderer),
        );
    }

    /// Number this present, keep `offered` only when [`Self::arm_readback`] asked
    /// for it, and run the jobs. `before_draw` armed the read on the count before
    /// this number. The saved pixels are this present or they are absent.
    fn apply_present(
        &mut self,
        offered: Option<Image>,
        settled_now: bool,
        still_frames: u32,
        frame_wall_ms: f64,
        timing: Option<FrameTiming>,
        mut renderer: Option<&mut Renderer>,
    ) {
        let image = self.reading.as_ref().and(offered);
        self.frame += 1;
        if let Some(renderer) = renderer.as_mut() {
            self.reflection_stats = renderer.reflection_grade().ok();
        }
        if let Some(timing) = timing {
            self.timing.push_back((self.frame, timing));
            while self.timing.len() > 240 {
                self.timing.pop_front();
            }
        }
        let mut image_used = false;
        let mut done = Vec::new();
        for (index, running) in self.jobs.iter_mut().enumerate() {
            let finished: Option<Result<Value, String>> = match &mut running.job {
                Job::Frames { left, accepted } => frames_reply(self.frame, left, *accepted).map(Ok),
                Job::Settle {
                    left,
                    quiet,
                    need,
                    frames,
                    wall_ms,
                    then_frames,
                    capture,
                    hold,
                } => settle_on_present(
                    self.frame,
                    image.as_ref(),
                    settled_now,
                    still_frames,
                    frame_wall_ms,
                    left,
                    quiet,
                    *need,
                    frames,
                    wall_ms,
                    *then_frames,
                    capture,
                    hold,
                    &mut self.captures,
                ),
                Job::Shots {
                    shots,
                    got,
                    then,
                    at,
                } => {
                    let finished = shots_on_present(
                        self.frame,
                        image.as_ref(),
                        &mut image_used,
                        shots,
                        got,
                        then,
                        *at,
                        &mut self.captures,
                    );
                    finished
                }
                Job::Reference(job) => match renderer.as_deref_mut() {
                    None => Some(Err("reference needs the frame device".to_string())),
                    Some(renderer) => {
                        if job.on_draw(if image_used { None } else { image.as_ref() }) {
                            job.legacy_display = renderer.hdr_legacy_display();
                            job.scene = if job.legacy_display {
                                None
                            } else {
                                renderer.read_scene().ok().filter(|read| !read.rgb.is_empty())
                            };
                            image_used = true;
                        }
                        let ready =
                            job.reference.is_some() && (job.shot.is_none() || job.live.is_some());
                        let failed =
                            job.worker.is_none() && job.reference.is_none() && job.shot.is_none();
                        if failed {
                            Some(Err("the reference trace panicked".to_string()))
                        } else if ready {
                            let legacy_display = job.legacy_display;
                            Some(finish_reference(
                                job,
                                &self.out_dir,
                                &mut self.captures,
                                &mut self.references,
                                legacy_display,
                            ))
                        } else {
                            None
                        }
                    }
                },
                Job::SceneLoad { .. } | Job::SceneCommand { .. } => None,
                Job::Flicker {
                    left,
                    flicker,
                    heatmap,
                    frames_dir,
                    index,
                    ..
                } => {
                    if let Some(img) = &image {
                        flicker.add(img);
                        if let Some(dir) = frames_dir {
                            let _ = img.save(&dir.join(format!("frame-{index:04}.png")));
                        }
                        *index += 1;
                        *left = left.saturating_sub(1);
                    }
                    (*left == 0).then(|| {
                        let report = flicker.report();
                        if let Some(path) = heatmap {
                            flicker.heatmap(0.1).save(path)?;
                        }
                        Ok(obj(vec![
                            ("frames", num(report.frames as f64)),
                            ("mean_delta", num(report.mean_delta as f64)),
                            ("max_delta", num(report.max_delta as f64)),
                            ("pops", num(report.pops as f64)),
                            ("popped_share", num(report.popped_share as f64)),
                            ("mean_range", num(report.mean_range as f64)),
                            (
                                "means",
                                list(report.means.iter().map(|m| num(*m as f64)).collect()),
                            ),
                            (
                                "heatmap",
                                heatmap
                                    .as_ref()
                                    .map_or(Value::Null, |p| text(p.display().to_string())),
                            ),
                        ]))
                    })
                }
            };
            if let Some(result) = finished {
                done.push((index, result));
            }
        }
        for (index, result) in done.into_iter().rev() {
            let running = self.jobs.remove(index);
            // A context packet waits on its screenshot: the capture's reply
            // goes inside it.
            let held = self.attach.iter().position(|(id, _)| *id == running.id).map(|at| self.attach.swap_remove(at).1);
            let result = match (held, result) {
                (Some(Value::Object(mut pairs)), Ok(shot)) => {
                    pairs.push(("screenshot".to_string(), shot));
                    Ok(Value::Object(pairs))
                }
                (_, result) => result,
            };
            genos_mcp::command::reply(running.id, result);
        }
        if let Some(renderer) = renderer {
            self.flush_gi_frames(renderer);
        }
    }

    /// Append samples the renderer recorded after the last flush.
    ///
    /// The GPU timestamps are already in the sample. This write does not
    /// change that frame's pass time.
    fn flush_gi_frames(&mut self, renderer: &mut Renderer) {
        if !renderer.gi_metrics_enabled() {
            return;
        }
        let fresh: Vec<_> = renderer
            .gi_metrics_samples()
            .iter()
            .filter(|sample| sample.seq > self.gi_flushed)
            .copied()
            .collect();
        if let Some(last) = fresh.last() {
            self.gi_flushed = last.seq;
        }
        if let Err(err) = crate::gi_metrics::append_frames(&self.gi_dir, &fresh) {
            eprintln!("genos-debug: {err}");
        }
    }

    fn apply_edits(&mut self, scene: &mut Scene) {
        self.base_lights = scene.light_len();
        let frame = self.frame;
        for (index, edit) in &mut self.lights {
            if let Some(light) = scene.light_at_mut(*index) {
                edit.apply(light, frame);
            }
        }
        for (light, edit) in &mut self.added {
            let mut light = light.clone();
            edit.apply(&mut light, frame);
            scene.push_light(light);
        }
        if let Some(keep) = self.solo {
            let count = scene.light_len();
            for index in 0..count {
                if index != keep {
                    scene.light_mut(index).color = [0.0; 3];
                }
            }
        }
        let dt = self.dt;
        for (index, edit) in self.objects.iter_mut() {
            let Some(handle) = scene.solid_handle(*index) else {
                continue;
            };
            let mut position = scene.solid(*index).position;
            let mut yaw = scene.local_yaw(handle);
            if let Some((p, frozen)) = edit.frozen {
                position = p;
                yaw = frozen;
            } else {
                if let Some(path) = &edit.path {
                    position = path.at(self.frame);
                } else if let Some(p) = edit.position {
                    position = p;
                }
                if let Some(stored) = edit.yaw {
                    yaw = stored;
                }
                edit.spun += edit.spin * dt;
                yaw += edit.spun;
            }
            let _ = scene.move_object(handle, position.x, position.y, position.z);
            let _ = scene.set_rotation(
                handle,
                genos_scene::Quat::from_axis_angle(genos_scene::Vec3::Y, yaw),
            );
        }
    }

    /// The `object` roughness and metallic overrides, per solid index. A solid
    /// with only one of the two set keeps paint's value for the other
    /// (roughness 1, metallic 0). Empty when no solid has one.
    fn materials(&self, solids: usize) -> Vec<Option<reference::SolidMaterial>> {
        let mut out = vec![None; solids];
        let mut any = false;
        for (index, edit) in &self.objects {
            if edit.roughness.is_none() && edit.metallic.is_none() {
                continue;
            }
            if let Some(slot) = out.get_mut(*index) {
                *slot = Some(reference::SolidMaterial {
                    roughness: edit.roughness.unwrap_or(1.0),
                    metallic: edit.metallic.unwrap_or(0.0),
                });
                any = true;
            }
        }
        if any {
            out
        } else {
            Vec::new()
        }
    }

    fn apply_camera_path(&mut self, camera: &mut Camera) {
        let Some((path, turns)) = &self.camera_path else {
            return;
        };
        let p = path.at(self.frame);
        let n = turns.len();
        let t =
            ((self.frame.saturating_sub(path.start)) as f32 / path.frames.max(1) as f32).min(1.0);
        let f = t * (n.saturating_sub(1)) as f32;
        let i = (f.floor() as usize).min(n.saturating_sub(2));
        let s = f - i as f32;
        let (yaw, pitch) = if n >= 2 {
            (
                turns[i].0 + (turns[i + 1].0 - turns[i].0) * s,
                turns[i].1 + (turns[i + 1].1 - turns[i].1) * s,
            )
        } else {
            turns[0]
        };
        camera.set_pose(p, yaw, pitch);
        if t >= 1.0 {
            self.camera_path = None;
        }
    }

    /// All knobs: the example's.
    pub fn knobs(&self, host: &dyn Host) -> Vec<Knob> {
        host.knobs()
    }

    /// Set one knob by name, snapped to its step.
    pub fn set_knob(&mut self, host: &mut dyn Host, name: &str, value: f64) -> Result<f64, String> {
        let all = self.knobs(host);
        let knob = all
            .iter()
            .find(|k| k.name == name)
            .ok_or_else(|| format!("unknown knob {name}"))?;
        let v = knob.snap(value);
        host.set_knob(name, v)?;
        Ok(v)
    }

    fn shot_from(&self, args: &Args, ui_default: bool) -> Result<Shot, String> {
        let look = match args.str("mode")? {
            Some(m) => Look::parse(&m)?,
            None => self.look,
        };
        Ok(Shot {
            look,
            ui: Self::shot_ui(args, ui_default)?,
        })
    }

    fn shot_ui(args: &Args, ui_default: bool) -> Result<bool, String> {
        Ok(args.bool("ui")?.unwrap_or(ui_default))
    }

    fn path_arg(
        &self,
        args: &Args,
        key: &str,
        default_name: Option<&str>,
    ) -> Result<Option<PathBuf>, String> {
        Ok(match args.str(key)? {
            Some(p) => {
                let p = PathBuf::from(p);
                Some(if p.is_absolute() {
                    p
                } else {
                    self.out_dir.join(p)
                })
            }
            None => default_name.map(|n| self.out_dir.join(n)),
        })
    }

    /// `wait`, `step`, and `wait_settled`. None when `name` is some other command.
    /// These do not read the device. `run` handles the rest.
    fn frame_job(
        &mut self,
        name: &str,
        args: &Args,
        ui_default: bool,
    ) -> Result<Option<Step>, String> {
        match name {
            "step" => {
                let n = args.u32("frames")?.unwrap_or(1).max(1);
                self.steps_left += n;
                Ok(Some(Step::Job(Job::Frames {
                    left: n,
                    accepted: self.frame,
                })))
            }
            "wait" => Ok(Some(Step::Job(Job::Frames {
                left: args.u32("frames")?.unwrap_or(1).max(1),
                accepted: self.frame,
            }))),
            "wait_settled" => {
                let then_frames = args.u32("then_frames")?;
                let path = self.path_arg(args, "path", None)?;
                let size = match (args.u32("width")?, args.u32("height")?) {
                    (None, None) => None,
                    (Some(w), Some(h)) => Some((w.max(1), h.max(1))),
                    _ => return Err("wait_settled capture size needs width and height".into()),
                };
                if path.is_none() && (then_frames.unwrap_or(0) > 0 || size.is_some()) {
                    return Err("wait_settled capture needs a path".into());
                }
                if path.is_some() && then_frames.unwrap_or(0) == 0 {
                    return Err("wait_settled capture needs then_frames of at least 1".into());
                }
                let capture = if path.is_some() {
                    Some(FrameCapture {
                        path,
                        size,
                        look: self.look,
                        ui: Self::shot_ui(args, ui_default)?,
                    })
                } else {
                    None
                };
                Ok(Some(Step::Job(Job::Settle {
                    left: args.u32("timeout_frames")?.unwrap_or(600).max(1),
                    quiet: 0,
                    need: args.u32("quiet_frames")?.unwrap_or(3).max(1),
                    frames: 0,
                    wall_ms: 0.0,
                    then_frames,
                    capture,
                    hold: None,
                })))
            }
            _ => Ok(None),
        }
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "TODO(lint-2026-10-14): pass this settings value in from the caller. docs/LINT_RULES.md"
    )]
    fn run(&mut self, name: &str, args: &Args, ctx: &mut Ctx) -> Result<Step, String> {
        let ui_default = ctx.host.scene().debug.ui;
        let reply = |v: Value| Ok(Step::Reply(v));
        if let Some(step) = heat::dispatch(name, args, ctx)? {
            return Ok(step);
        }
        match name {
            "status" => {
                let stats = ctx.renderer.settle_stats();
                reply(obj(vec![
                    ("frame", num(self.frame as f64)),
                    ("paused", Value::Bool(self.paused)),
                    (
                        "fixed_dt",
                        self.fixed_dt.map_or(Value::Null, |d| num(d as f64)),
                    ),
                    ("view", text(self.look.name())),
                    (
                        "size",
                        list(vec![
                            num(ctx.renderer.width() as f64),
                            num(ctx.renderer.height() as f64),
                        ]),
                    ),
                    ("camera", camera_value(ctx.camera)),
                    ("stable", Value::Bool(stats.settled)),
                    ("still_frames", num(stats.still_frames as f64)),
                    ("cache_rays", num(stats.cache_rays as f64)),
                    (
                        "picture_settled",
                        Value::Bool(ctx.renderer.picture_settled()),
                    ),
                ]))
            }
            "knobs" => {
                let all = self.knobs(ctx.host);
                if let (Some(n), Some(v)) = (args.str("name")?, args.0.get("value")) {
                    let knob = all
                        .iter()
                        .find(|k| k.name == n)
                        .ok_or_else(|| format!("unknown knob {n}"))?;
                    let value = match v.as_f64() {
                        Some(f) => f,
                        None => knob.parse(v.as_str().unwrap_or(""))?,
                    };
                    self.set_knob(ctx.host, &n, value)?;
                }
                reply(list(
                    self.knobs(ctx.host)
                        .iter()
                        .map(|k| {
                            obj(vec![
                                ("name", text(k.name.clone())),
                                ("value", num(k.value)),
                                ("text", text(k.text.clone())),
                                ("min", num(k.min)),
                                ("max", num(k.max)),
                                ("step", num(k.step)),
                                (
                                    "choices",
                                    list(k.choices.iter().map(|c| text(c.clone())).collect()),
                                ),
                            ])
                        })
                        .collect(),
                ))
            }
            "projectors" => reply(projectors::command(ctx.host, args)?),
            "lights" => {
                let report = ctx.renderer.lamp_report(ctx.host.scene(), ctx.camera);
                reply(list(
                    report
                        .iter()
                        .map(|l| {
                            let edit = self.lights.get(&l.index);
                            obj(vec![
                                ("index", num(l.index as f64)),
                                ("added", Value::Bool(l.index >= self.base_lights)),
                                ("on", Value::Bool(
                                    !edit.is_some_and(|e| e.off) && self.solo.is_none_or(|s| s == l.index),
                                )),
                                ("directional", Value::Bool(l.directional)),
                                ("position", vec3(l.position)),
                                ("color", vec3(l.color)),
                                ("range", num(l.range as f64)),
                                ("distance", num(l.distance as f64)),
                                ("in_view", Value::Bool(l.in_view)),
                                ("screen_share", num(l.screen_share as f64)),
                                ("impact", num(l.impact as f64)),
                            ])
                        })
                        .collect(),
                ))
            }
            "light" => self.light_cmd(args, ctx).map(Step::Reply),
            "objects" => {
                let scene = ctx.host.scene();
                let mut rows = Vec::new();
                for i in 0..scene.solid_len() {
                    let (position, size, height, color) = {
                        let solid = scene.solid(i);
                        (solid.position, solid.size, solid.height, solid.color)
                    };
                    let yaw = scene
                        .solid_handle(i)
                        .map_or(0.0, |handle| scene.local_yaw(handle));
                    rows.push(obj(vec![
                        ("index", num(i as f64)),
                        ("position", vec3([position.x, position.y, position.z])),
                        ("yaw", num(yaw as f64)),
                        ("size", num(size as f64)),
                        ("height", num(height as f64)),
                        ("color", vec3(color)),
                        ("edited", Value::Bool(self.objects.contains_key(&i))),
                    ]));
                }
                reply(list(rows))
            }
            "object" => {
                args.only(
                    "object",
                    &[
                        "index",
                        "reset",
                        "position",
                        "path",
                        "frames",
                        "loop",
                        "yaw",
                        "spin",
                        "freeze",
                        "roughness",
                        "metallic",
                    ],
                )?;
                let index = args.u32("index")?.ok_or("object needs index")? as usize;
                let solid = ctx
                    .host
                    .scene()
                    .solid_at(index)
                    .ok_or_else(|| format!("no object {index}"))?
                    .clone();
                if args.bool("reset")? == Some(true) {
                    self.objects.remove(&index);
                    return reply(obj(vec![("index", num(index as f64))]));
                }
                let edit = self.objects.entry(index).or_default();
                if let Some(p) = args.vec3("position")? {
                    edit.position = Some(p);
                    edit.path = None;
                }
                if let Some(points) = args.points("path")? {
                    edit.path = Some(Path {
                        points,
                        frames: args.u32("frames")?.unwrap_or(60),
                        start: self.frame,
                        looped: args.bool("loop")?.unwrap_or(false),
                    });
                }
                if let Some(y) = args.f32("yaw")? {
                    edit.yaw = Some(y);
                    edit.spun = 0.0;
                }
                if let Some(s) = args.f32("spin")? {
                    edit.spin = s;
                }
                match args.bool("freeze")? {
                    Some(true) => {
                        let yaw = ctx
                            .host
                            .scene()
                            .solid_handle(index)
                            .map_or(0.0, |handle| ctx.host.scene().local_yaw(handle));
                        edit.frozen = Some((solid.position, yaw));
                    }
                    Some(false) => edit.frozen = None,
                    None => {}
                }
                if let Some(r) = args.f32("roughness")? {
                    edit.roughness = Some(unit("roughness", r)?);
                }
                if let Some(m) = args.f32("metallic")? {
                    edit.metallic = Some(unit("metallic", m)?);
                }
                let mut fields = vec![
                    ("index", num(index as f64)),
                    (
                        "position",
                        vec3([solid.position.x, solid.position.y, solid.position.z]),
                    ),
                    (
                        "yaw",
                        num(ctx
                            .host
                            .scene()
                            .solid_handle(index)
                            .map_or(0.0, |handle| ctx.host.scene().local_yaw(handle)) as f64),
                    ),
                ];
                if let Some(r) = edit.roughness {
                    fields.push(("roughness", num(r as f64)));
                }
                if let Some(m) = edit.metallic {
                    fields.push(("metallic", num(m as f64)));
                }
                reply(obj(fields))
            }
            "camera" => {
                let cam = &mut *ctx.camera;
                let mut pos = cam.position;
                let mut yaw = cam.yaw;
                let mut pitch = cam.pitch;
                let roll = args.f32("roll")?.unwrap_or(cam.roll);
                if let Some(p) = args.vec3("position")? {
                    pos = p;
                }
                if let Some(y) = args.f32("yaw")? {
                    yaw = y;
                }
                if let Some(p) = args.f32("pitch")? {
                    pitch = p;
                }
                if let Some(target) = args.vec3("look_at")? {
                    (yaw, pitch) = yaw_pitch(target - pos);
                }
                if let Some(points) = args.0.get("path").and_then(Value::as_array) {
                    // [[x, y, z, yaw, pitch], ...] over `frames`.
                    let mut ps = Vec::new();
                    let mut turns = Vec::new();
                    for item in points {
                        let c: Vec<f32> = item
                            .as_array()
                            .unwrap_or(&[])
                            .iter()
                            .filter_map(|v| v.as_f64().map(|f| f as f32))
                            .collect();
                        if c.len() != 5 {
                            return Err("camera path is a list of [x, y, z, yaw, pitch]".into());
                        }
                        ps.push(Vec3::new(c[0], c[1], c[2]));
                        turns.push((c[3], c[4]));
                    }
                    if ps.is_empty() {
                        return Err("camera path is empty".into());
                    }
                    self.camera_path = Some((
                        Path {
                            points: ps,
                            frames: args.u32("frames")?.unwrap_or(60),
                            start: self.frame,
                            looped: false,
                        },
                        turns,
                    ));
                } else {
                    cam.set_pose(pos, yaw, pitch.clamp(-PITCH_LIMIT, PITCH_LIMIT));
                    cam.roll = roll;
                }
                reply(camera_value(cam))
            }
            "time" => {
                if let Some(p) = args.bool("pause")? {
                    self.paused = p;
                }
                if let Some(d) = args.f64("fixed_dt")? {
                    self.fixed_dt = (d > 0.0).then_some(d as f32);
                }
                if args.bool("real_time")? == Some(true) {
                    self.fixed_dt = None;
                }
                reply(obj(vec![
                    ("paused", Value::Bool(self.paused)),
                    (
                        "fixed_dt",
                        self.fixed_dt.map_or(Value::Null, |d| num(d as f64)),
                    ),
                    ("frame", num(self.frame as f64)),
                ]))
            }
            "view" => {
                if let Some(m) = args.str("mode")? {
                    self.look = Look::parse(&m)?;
                }
                reply(obj(vec![("view", text(self.look.name()))]))
            }
            "capture" => {
                let shot = self.shot_from(args, ui_default)?;
                let name = args.str("name")?;
                let default = format!(
                    "frame-{:05}-{}.png",
                    self.frame,
                    shot.look.name().replace(':', "-")
                );
                let path = if args.bool("keep_only")? == Some(true) {
                    None
                } else {
                    self.path_arg(args, "path", Some(&default))?
                };
                let size = match (args.u32("width")?, args.u32("height")?) {
                    (Some(w), Some(h)) => Some((w.max(1), h.max(1))),
                    (Some(w), None) => {
                        let h = (w as f32 * ctx.renderer.height() as f32
                            / ctx.renderer.width().max(1) as f32)
                            .round() as u32;
                        Some((w.max(1), h.max(1)))
                    }
                    _ => None,
                };
                let at = capture_at(self.frame, args.u32("frame")?)?;
                Ok(Step::Job(Job::Shots {
                    shots: vec![shot],
                    got: Vec::new(),
                    then: Then::Save {
                        paths: vec![path],
                        names: vec![name],
                        size,
                        region: region_arg(args)?,
                    },
                    at,
                }))
            }
            "captures" => {
                // Several looks in consecutive frames, saved as <prefix>-<look>.png.
                let modes: Vec<String> = args
                    .0
                    .get("modes")
                    .and_then(Value::as_array)
                    .ok_or("captures needs modes: [\"full\", \"direct\", ...]")?
                    .iter()
                    .filter_map(|m| m.as_str().map(str::to_string))
                    .collect();
                let prefix = args
                    .str("prefix")?
                    .unwrap_or_else(|| format!("frame-{:05}", self.frame));
                let mut shots = Vec::new();
                let mut paths = Vec::new();
                let mut names = Vec::new();
                let ui = Self::shot_ui(args, ui_default)?;
                for m in &modes {
                    shots.push(Shot {
                        look: Look::parse(m)?,
                        ui,
                    });
                    let file = format!("{prefix}-{}.png", m.replace(':', "-"));
                    paths.push(self.path_arg(&Args(&Value::Null), "", Some(&file))?);
                    names.push(Some(format!("{prefix}-{m}")));
                }
                let size = args.u32("width")?.zip(args.u32("height")?);
                Ok(Step::Job(Job::Shots {
                    shots,
                    got: Vec::new(),
                    then: Then::Save {
                        paths,
                        names,
                        size,
                        region: region_arg(args)?,
                    },
                    at: None,
                }))
            }
            "luminance" => {
                let shot = self.shot_from(args, ui_default)?;
                Ok(Step::Job(Job::Shots {
                    shots: vec![shot],
                    got: Vec::new(),
                    then: Then::Save {
                        paths: vec![None],
                        names: vec![None],
                        size: None,
                        region: region_arg(args)?,
                    },
                    at: None,
                }))
            }
            "diff" => {
                let out = self.path_arg(args, "out", None)?;
                let threshold = args.u32("threshold")?.unwrap_or(8).min(255) as u8;
                let gain = args.f32("gain")?.unwrap_or(4.0);
                let region = region_arg(args)?;
                // Two stored captures or files, or two looks drawn now.
                if let (Some(a), Some(b)) = (args.str("a")?, args.str("b")?) {
                    let a = self.image_named(&a)?;
                    let b = self.image_named(&b)?;
                    return reply(diff_value(&a, &b, out, threshold, gain, region)?);
                }
                let a = Look::parse(
                    &args
                        .str("mode_a")?
                        .ok_or("diff needs a and b, or mode_a and mode_b")?,
                )?;
                let b = Look::parse(&args.str("mode_b")?.ok_or("diff needs mode_b")?)?;
                let ui = Self::shot_ui(args, ui_default)?;
                Ok(Step::Job(Job::Shots {
                    shots: vec![Shot { look: a, ui }, Shot { look: b, ui }],
                    got: Vec::new(),
                    then: Then::Diff {
                        out,
                        threshold,
                        gain,
                        region,
                    },
                    at: None,
                }))
            }
            "reference" | "compare" => {
                let shot = if name == "compare" {
                    let look = Look::parse(&args.str("mode")?.unwrap_or_else(|| "full".into()))?;
                    Some(Shot {
                        look,
                        ui: Self::shot_ui(args, ui_default)?,
                    })
                } else {
                    None
                };
                let (rw, rh) = (ctx.renderer.width().max(1), ctx.renderer.height().max(1));
                let width = args.u32("width")?.unwrap_or(rw.min(320)).max(1);
                let height = args
                    .u32("height")?
                    .unwrap_or_else(|| (width as f32 * rh as f32 / rw as f32).round() as u32)
                    .max(1);
                let max_bounces = match args.str("bounces")?.as_deref() {
                    Some("inf") | None => args.u32("bounces")?.unwrap_or(64),
                    Some(other) => other
                        .parse()
                        .map_err(|_| format!("bounces must be a number or inf, not {other}"))?,
                };
                let triangles = match args.str("geometry")?.as_deref() {
                    None | Some("shapes") => false,
                    Some("triangles") => true,
                    Some(other) => {
                        return Err(format!("geometry must be shapes or triangles, not {other}"))
                    }
                };
                let aov = match args.str("aov")?.as_deref() {
                    None | Some("full") => Aov::Full,
                    Some("specular") => Aov::Specular,
                    Some(other) => {
                        return Err(format!("aov must be full or specular, not {other}"))
                    }
                };
                let grid = args
                    .floats("grid", 2)?
                    .map_or((3, 3), |g| (g[0].max(1.0) as u32, g[1].max(1.0) as u32));
                let ref_name = args.str("name")?.unwrap_or_else(|| "reference".into());
                let cache = match args.str("cache")?.as_deref() {
                    Some("off") => None,
                    Some(dir) => Some(PathBuf::from(dir)),
                    None => Some(
                        std::env::var_os("GENOS_REFERENCE_CACHE")
                            .map_or_else(|| PathBuf::from("target/reference-cache"), PathBuf::from),
                    ),
                };
                let mut job = RefJob {
                    cache,
                    spp: args.u32("spp")?.unwrap_or(64).max(1),
                    max_spp: args.u32("max_spp")?.unwrap_or(16384),
                    noise_target: args.f32("noise")?.unwrap_or(0.03),
                    seconds: args.f32("seconds")?.unwrap_or(300.0),
                    block: args.u32("block")?.unwrap_or(2).max(1),
                    max_bounces,
                    triangles,
                    geometry: if triangles { "triangles" } else { "shapes" },
                    aov,
                    size: (width, height),
                    worker: None,
                    reference: None,
                    frames_left: args.u32("frames")?.unwrap_or(0),
                    shot,
                    live: None,
                    name: ref_name,
                    prefix: args.str("prefix")?.or_else(|| Some(name.to_string())),
                    grid,
                    region: region_arg(args)?,
                    paused: self.paused,
                    scene: None,
                    legacy_display: true,
                    timing: ref_timing(args)?,
                };
                // Reuse a stored reference instead of tracing again.
                if let Some(stored) = args.str("reference")? {
                    let r = self.references.get(&stored).ok_or_else(|| {
                        format!("no stored reference {stored}; run reference first")
                    })?;
                    job.reference = Some(r.clone());
                }
                if let Some(live) = args.str("live")? {
                    job.live = Some(self.image_named(&live)?);
                }
                Ok(Step::Job(Job::Reference(Box::new(job))))
            }
            "flicker" => {
                let frames = args.u32("frames")?.unwrap_or(60).max(2);
                let shot = self.shot_from(args, ui_default)?;
                Ok(Step::Job(Job::Flicker {
                    left: frames,
                    shot,
                    flicker: Flicker::new(
                        region_arg(args)?,
                        args.f32("threshold")?.unwrap_or(0.03),
                    ),
                    heatmap: self.path_arg(args, "heatmap", None)?,
                    frames_dir: self.path_arg(args, "frames_dir", None)?,
                    index: 0,
                }))
            }
            "timing" => reply(self.timing_value(args.u32("frames")?.unwrap_or(60) as usize)),
            "cone_stats" => {
                let stats = ctx.renderer.cone_stats()?;
                let items = stats
                    .iter()
                    .enumerate()
                    .map(|(c, s)| {
                        obj(vec![
                            ("cascade", num(c as f64)),
                            ("probes", num(f64::from(s.probes))),
                            ("cap", num(f64::from(s.cap))),
                            ("dropped_compact", num(f64::from(s.dropped_compact))),
                            ("dropped_insert", num(f64::from(s.dropped_insert))),
                            ("cones_traced", num(f64::from(s.cones_traced))),
                            ("cones_closed", num(f64::from(s.cones_closed))),
                            ("cones_kept", num(f64::from(s.cones_kept))),
                            ("seat_fallbacks", num(f64::from(s.seat_fallbacks))),
                        ])
                    })
                    .collect();
                let lamp_dropped = ctx.renderer.cone_lamp_drops()?;
                let map_tiles = ctx.renderer.cone_map_tiles()?;
                let specular_pixels = ctx.renderer.cone_specular_pixels()?;
                let passes = ctx.renderer.cone_pass_ms();
                let total: f64 = passes.iter().map(|(_, ms)| ms).sum();
                let mut pass_ms: Vec<(&str, Value)> = passes.iter().map(|(name, ms)| (*name, num(*ms))).collect();
                pass_ms.push(("total", num(total)));
                reply(obj(vec![
                    ("cascades", list(items)),
                    ("pass_ms", obj(pass_ms)),
                    ("lamp_dropped", num(f64::from(lamp_dropped))),
                    ("map_tiles_asked", list(map_tiles[0].iter().map(|n| num(f64::from(*n))).collect())),
                    ("map_tiles_traced", list(map_tiles[1].iter().map(|n| num(f64::from(*n))).collect())),
                    ("specular_pixels", num(f64::from(specular_pixels))),
                    ("field", text(ctx.renderer.cone_field_report())),
                ]))
            }
            "cone_pick" => {
                let x = args.u32("x")?.ok_or("cone_pick needs x")?;
                let y = args.u32("y")?.ok_or("cone_pick needs y")?;
                let Some(pick) = ctx.renderer.cone_pick(x, y)? else {
                    return reply(obj(vec![("pending", Value::Bool(true))]));
                };
                let f3 = |v: [f32; 3]| list(v.iter().map(|c| num(f64::from(*c))).collect());
                let levels = pick
                    .levels
                    .iter()
                    .map(|l| {
                        let probes = l
                            .probes
                            .iter()
                            .map(|p| {
                                obj(vec![
                                    ("in_hash", Value::Bool(p.state != genos_render::ConePickState::Absent)),
                                    ("seated", Value::Bool(p.state == genos_render::ConePickState::Seated)),
                                    ("own", Value::Bool(p.own)),
                                    ("surface", Value::Bool(p.surface)),
                                    ("weight", num(f64::from(p.weight))),
                                    ("passed", num(f64::from(p.passed))),
                                    ("dark_dirs", num(f64::from(p.dark_dirs))),
                                    ("lit_dirs", num(f64::from(p.lit_dirs))),
                                    ("mean_luma", num(f64::from(p.mean_luma))),
                                    ("mean_open", num(f64::from(p.mean_open))),
                                    ("outward_luma", num(f64::from(p.outward_luma))),
                                    ("seat", f3(p.seat)),
                                ])
                            })
                            .collect();
                        obj(vec![
                            ("lod", num(f64::from(l.lod))),
                            ("kept", num(f64::from(l.kept))),
                            ("own", list(l.own.iter().map(|v| num(f64::from(*v))).collect())),
                            ("probes", list(probes)),
                            (
                                "own_up",
                                list(l.own_up.iter().map(|(s, wt)| obj(vec![("seat", list(s.iter().map(|v| num(f64::from(*v))).collect())), ("weight", num(f64::from(*wt)))])).collect()),
                            ),
                            (
                                "own_dirs",
                                list(
                                    l.own_dirs
                                        .iter()
                                        .map(|c| {
                                            obj(vec![
                                                ("way", list(c.way.iter().map(|v| num(f64::from(*v))).collect())),
                                                ("luma", num(f64::from(c.luma))),
                                                ("open", num(f64::from(c.open))),
                                            ])
                                        })
                                        .collect(),
                                ),
                            ),
                        ])
                    })
                    .collect();
                reply(obj(vec![
                    ("lo", num(f64::from(pick.lo))),
                    ("hi", num(f64::from(pick.hi))),
                    ("hi_weight", num(f64::from(pick.hi_weight))),
                    ("position", f3(pick.position)),
                    ("normal", f3(pick.normal)),
                    ("face", num(f64::from(pick.face))),
                    ("field_sun", num(f64::from(pick.field_sun))),
                    ("irradiance", f3(pick.irradiance)),
                    ("levels", list(levels)),
                ]))
            }
            "cone_probes" => {
                let cascade = args.u32("cascade")?.unwrap_or(0);
                let around = args.vec3("around")?;
                let radius = args.f32("radius")?.unwrap_or(2.0);
                let probes = ctx.renderer.cone_probes(cascade)?;
                let items = probes
                    .iter()
                    .filter(|p| {
                        around.is_none_or(|a| {
                            let d = [p.seat[0] - a.x, p.seat[1] - a.y, p.seat[2] - a.z];
                            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= radius * radius
                        })
                    })
                    .map(|p| {
                        obj(vec![
                            ("key", num(f64::from(p.key))),
                            ("lod", num(f64::from(p.lod))),
                            ("face", num(f64::from(p.face))),
                            ("cell", list(p.cell.iter().map(|v| num(f64::from(*v))).collect())),
                            ("pixels", num(f64::from(p.pixels))),
                            ("seat", list(p.seat.iter().map(|v| num(f64::from(*v))).collect())),
                        ])
                    })
                    .collect();
                reply(obj(vec![("cascade", num(f64::from(cascade))), ("probes", list(items))]))
            }
            "level0_voxels" => {
                let around = args.vec3("around")?.ok_or("level0_voxels needs around [x,y,z]")?;
                let radius = args.f32("radius")?.unwrap_or(0.75);
                reply(level0_voxels_value(ctx.renderer, [around.x, around.y, around.z], radius)?)
            }
            "gi_metrics" => {
                if !ctx.renderer.gi_metrics_enabled() {
                    return Err(crate::gi_metrics::disabled_error());
                }
                if args.bool("reset")? == Some(true) {
                    ctx.renderer.gi_metrics_clear();
                    self.gi_flushed = 0;
                    crate::gi_metrics::truncate_frames(&self.gi_dir)?;
                }
                let name = args.str("write")?;
                let samples = ctx.renderer.gi_metrics_samples().to_vec();
                if let Some(name) = name {
                    if samples.is_empty() {
                        return Err("GI metrics window is empty".into());
                    }
                    let path = crate::gi_metrics::write_summary(&self.gi_dir, &name, &samples)?;
                    reply(crate::gi_metrics::with_path(
                        crate::gi_metrics::report_value(true, &samples),
                        &path,
                    ))
                } else {
                    reply(crate::gi_metrics::report_value(true, &samples))
                }
            }
            "get_lighting_settings" => reply(lighting_report(
                &ctx.renderer.lighting_settings().to_text(),
                ctx.renderer,
            )),
            "lighting_under_trusted" => reply(obj(vec![(
                "pixels",
                num(f64::from(ctx.renderer.lighting_under_trusted_pixels())),
            )])),
            "lighting_cascade_gaps" => reply(obj(vec![(
                "pixels",
                num(f64::from(ctx.renderer.lighting_cascade_gaps())),
            )])),
            "lighting_fill_compact_work" => {
                let work = ctx.renderer.lighting_fill_compact_work();
                reply(obj(vec![
                    ("serial", num(f64::from(work[0]))),
                    ("hist_groups", num(f64::from(work[1]))),
                ]))
            }
            "set_lighting_settings" => {
                let scene = ctx.host.scene();
                apply_lighting_update(&mut scene.lighting, args.0)?;
                let written = scene.lighting.to_text();
                ctx.renderer.clear_lighting_override();
                reply(lighting_report(&written, ctx.renderer))
            }
            "get_material_settings" => {
                reply(obj(vec![(
                    "text",
                    text(ctx.renderer.material_settings().to_text()),
                )]))
            }
            "get_material_stats" => reply(crate::material_stats::value(ctx.renderer)),
            "set_material_settings" => {
                let mut settings = ctx.renderer.material_settings();
                apply_material_update(&mut settings, args.0)?;
                let written = settings.to_text();
                ctx.renderer.set_material_settings(settings);
                reply(obj(vec![("text", text(written))]))
            }
            "list_presets" => {
                let presets = LightingPreset::all()
                    .iter()
                    .map(|preset| {
                        obj(vec![
                            ("name", text(preset.name())),
                            ("text", text(LightingSettings::preset(*preset).to_text())),
                        ])
                    })
                    .collect();
                reply(obj(vec![("presets", list(presets))]))
            }
            "apply_preset" => {
                let name = args.str("name")?.ok_or("apply_preset needs name")?;
                let preset =
                    LightingPreset::parse(&name).ok_or_else(|| format!("unknown preset {name}"))?;
                ctx.host.scene().lighting = LightingSettings::preset(preset);
                let written = ctx.host.scene().lighting.to_text();
                ctx.renderer.clear_lighting_override();
                reply(lighting_report(&written, ctx.renderer))
            }
            "get_debug_settings" => {
                let settings = ctx.renderer.debug_settings(ctx.host.scene());
                reply(obj(vec![("text", text(settings.to_text()))]))
            }
            "set_debug_settings" => {
                apply_debug_update(&mut ctx.host.scene().debug, args.0)?;
                let cli = ctx.renderer.debug_out_cli().map(str::to_string);
                let settings = ctx.host.scene().debug.effective(cli.as_deref());
                reply(obj(vec![("text", text(settings.to_text()))]))
            }
            "get_fps_counter" => {
                reply(fps_counter_value(&ctx.host.scene().fps_counter.effective()))
            }
            "get_scope_settings" | "set_scope_settings" => reply(settings::run(name, &mut ctx.host.scene().scope, ctx.renderer, args.0)?),
            "get_reflection_settings" => {
                reply(reflection_value(&ctx.host.scene().reflections.effective()))
            }
            "water_sample" => reply(water::sample(ctx.host.scene(), ctx.camera.position, args)?),
            "get_reflection_stats" => reply(reflection_stats_value(self.reflection_stats.as_ref())),
            "set_reflection_settings" => {
                apply_reflection_update(&mut ctx.host.scene().reflections, args.0)?;
                reply(reflection_value(&ctx.host.scene().reflections.effective()))
            }
            "set_fps_counter" => {
                apply_fps_update(&mut ctx.host.scene().fps_counter, args.0)?;
                reply(fps_counter_value(&ctx.host.scene().fps_counter.effective()))
            }
            "get_net_settings" => reply(net_value(&ctx.host.scene().net)),
            "set_net_settings" => {
                apply_net_update(&mut ctx.host.scene().net, args.0)?;
                reply(net_value(&ctx.host.scene().net))
            }
            "get_event_loop" => reply(event_loop_value(ctx.host.scene().event_loop)),
            "set_event_loop" => {
                apply_event_loop_update(&mut ctx.host.scene().event_loop, args.0)?;
                reply(event_loop_value(ctx.host.scene().event_loop))
            }
            "get_hdr_settings" => {
                let settings = ctx.host.scene().hdr.effective()?;
                reply(obj(vec![("text", text(settings.to_text()))]))
            }
            "set_hdr_settings" => {
                apply_hdr_update(&mut ctx.host.scene().hdr, args.0)?;
                let settings = ctx.host.scene().hdr.effective()?;
                reply(hdr_value(&settings, ctx.renderer))
            }
            "save_hdr_to_scene" => {
                let saved = ctx.host.save_hdr_to_scene()?;
                reply(obj(vec![
                    ("scene", text(saved.scene)),
                    ("path", text(saved.path)),
                    ("lines", list(saved.lines.into_iter().map(text).collect())),
                ]))
            }
            "get_hdr" => {
                let settings = ctx.host.scene().hdr.effective()?;
                reply(hdr_value(&settings, ctx.renderer))
            }
            "get_particle_settings" => reply(particle_settings_value(&ctx.host.scene().particles)),
            "set_particle_settings" => {
                apply_particle_update(&mut ctx.host.scene().particles, args.0)?;
                reply(particle_settings_value(&ctx.host.scene().particles))
            }
            "get_particle_stats" | "fx.stats" | "fx_stats" => {
                reply(particle_stats_value(&ctx.host.scene().particles, ctx.renderer))
            }
            "fx.set" | "fx_set" => {
                let param = args
                    .str("param")?
                    .ok_or_else(|| "fx.set needs param".to_string())?;
                let value = args
                    .str("value")?
                    .ok_or_else(|| "fx.set needs value".to_string())?;
                ctx.host.scene().particles.set_key(&param, &value)?;
                reply(particle_settings_value(&ctx.host.scene().particles))
            }
            "fx.list" | "fx_list" => reply(obj(vec![(
                "emitters",
                list(vec![text("stage1")]),
            )])),
            "fx.spawn" | "fx_spawn" => {
                let x = args
                    .f64("x")?
                    .ok_or_else(|| "fx.spawn needs x".to_string())?;
                let y = args
                    .f64("y")?
                    .ok_or_else(|| "fx.spawn needs y".to_string())?;
                let z = args
                    .f64("z")?
                    .ok_or_else(|| "fx.spawn needs z".to_string())?;
                let particles = &mut ctx.host.scene().particles;
                particles.set_key("origin", &format!("{x} {y} {z}"))?;
                particles.set_key("enabled", "on")?;
                if let Some(count) = args.f64("count")? {
                    if count < 0.0 || count > f64::from(u32::MAX) || count.fract() != 0.0 {
                        return Err("fx.spawn count is a whole number".into());
                    }
                    particles.set_key("count", &format!("{count:.0}"))?;
                } else if particles.count == 0 {
                    particles.set_key("count", &genos_scene::SPAWN_COUNT.to_string())?;
                }
                reply(particle_settings_value(particles))
            }
            "get_fog_settings" => reply(fog_settings_value(&ctx.host.scene().fog)),
            "set_fog_settings" => {
                apply_fog_update(&mut ctx.host.scene().fog, args.0)?;
                reply(fog_settings_value(&ctx.host.scene().fog))
            }
            "get_fog_stats" => reply(fog_stats_value(ctx.host.scene(), ctx.renderer)),
            "get_animation_settings" => reply(obj(vec![("text", text(genos_scene::EngineSettings::to_text(&ctx.host.scene().animation)))])),
            "set_animation_settings" => {
                apply_animation_update(&mut ctx.host.scene().animation, args.0)?;
                reply(obj(vec![("text", text(genos_scene::EngineSettings::to_text(&ctx.host.scene().animation)))]))
            }
            "get_menu_settings" => reply(menu_value(&ctx.host.scene().menu.effective())),
            "set_menu_settings" => {
                apply_menu_update(&mut ctx.host.scene().menu, args.0)?;
                reply(menu_value(&ctx.host.scene().menu.effective()))
            }
            "quit" => {
                self.quit = Some(args.f64("code")?.unwrap_or(0.0) as i32);
                reply(obj(vec![("quit", Value::Bool(true))]))
            }
            "list_scenes" => reply(list(ctx.host.list_scenes().into_iter().map(text).collect())),
            "load_scene" => {
                let name = args.str("name")?.ok_or("load_scene needs name")?;
                let checkpoint = args.str("checkpoint")?.unwrap_or_default();
                match ctx.host.begin_load(&name)? {
                    LoadPace::Ready => {
                        self.drop_scene_edits();
                        ctx.renderer.reset_lighting_cache();
                        reply(Self::scene_load_reply(ctx, &name, &checkpoint)?)
                    }
                    LoadPace::Pending => Ok(Step::Job(Job::SceneLoad { name, checkpoint })),
                }
            }
            "list_checkpoints" => reply(list(
                ctx.host.list_checkpoints().into_iter().map(text).collect(),
            )),
            "jump_checkpoint" => {
                let name = args.str("name")?.ok_or("jump_checkpoint needs name")?;
                let pose = ctx.host.jump_checkpoint(&name)?;
                Self::place_checkpoint(ctx.camera, pose);
                reply(obj(vec![
                    ("checkpoint", text(name)),
                    ("camera", camera_value(ctx.camera)),
                ]))
            }
            "list_commands" => {
                let only = args.str("section")?;
                if let Some(section) = &only {
                    if !crate::commands::SECTIONS.contains(&section.as_str()) {
                        return Err(format!(
                            "list_commands section is one of {}",
                            crate::commands::SECTIONS.join(", ")
                        ));
                    }
                }
                let specs = crate::commands::specs();
                let groups = crate::commands::SECTIONS
                    .iter()
                    .filter(|section| only.as_deref().is_none_or(|want| want == **section))
                    .map(|section| {
                        let commands = specs
                            .iter()
                            .filter(|spec| crate::commands::section_of(&spec.name) == *section)
                            .map(|spec| {
                                obj(vec![
                                    ("name", text(crate::commands::public_name(&spec.name))),
                                    // The name a script uses, and the deprecated alias.
                                    ("script_name", text(spec.name.clone())),
                                    ("description", text(spec.description.clone())),
                                ])
                            })
                            .collect();
                        (*section, list(commands))
                    })
                    .collect();
                reply(obj(groups))
            }
            "mesh_context" => {
                let aspect = ctx.renderer.width() as f32 / ctx.renderer.height().max(1) as f32;
                let packet = match ctx.host.scene_command(name, args.0, ctx.camera, aspect) {
                    Some(result) => result?,
                    None => return Err(format!("{name} needs a mesh scene; load one with load_scene")),
                };
                if args.bool("screenshot")? == Some(false) {
                    return reply(packet);
                }
                // The picture the person is looking at, saved small, in the same reply.
                let shot = genos_mcp::json::parse(r#"{"path":"mesh-context.png","width":960}"#)?;
                let step = self.run("capture", &Args(&shot), ctx)?;
                self.attach_next = Some(packet);
                Ok(step)
            }
            n if n.starts_with("foliage_") => {
                let aspect = ctx.renderer.width() as f32 / ctx.renderer.height().max(1) as f32;
                reply(ctx.host.scene_command(name, args.0, ctx.camera, aspect).ok_or("open genos-foliage-view")??)
            }
            n if n.starts_with("mesh_") || n.starts_with("editor_a") => {
                let aspect = ctx.renderer.width() as f32 / ctx.renderer.height().max(1) as f32;
                match ctx.host.scene_command(name, args.0, ctx.camera, aspect) {
                    Some(result) => {
                        let value = result?;
                        // The host runs it off the frame thread and answers by ticket.
                        match value.get(crate::knobs::SCENE_PENDING).and_then(Value::as_u64) {
                            Some(ticket) => Ok(Step::Job(Job::SceneCommand { ticket })),
                            None => reply(value),
                        }
                    }
                    None => Err(format!("{name} needs a mesh scene; load_scene")),
                }
            }
            "editor_gizmo_list"
            | "editor_gizmo_select"
            | "editor_gizmo_mode"
            | "editor_gizmo_drive"
            | "editor_gizmo_undo"
            | "editor_gizmo_redo"
            | "editor_gizmo_settings" => {
                self.prepare_gizmo_picture(args.0, ctx)?;
                reply(self.gizmos.command(name, args.0)?)
            }
            "list_entities"
            | "get_entity"
            | "entities_in_view"
            | "get_asset"
            | "set_transform"
            | "set_material"
            | "spawn"
            | "delete"
            | "undo" => {
                reply(genos_mcp::inspect::dispatch(name, args.0)?)
            }
            _ => Err(format!("unknown command {name}")),
        }
    }

    /// The live camera fills the gizmo picture unless the command passed one.
    fn prepare_gizmo_picture(&mut self, args: &Value, ctx: &Ctx) -> Result<(), String> {
        if let Some(picture) = args.get("picture") {
            self.gizmos.apply_picture(picture)?;
            return Ok(());
        }
        let width = picture_pixels(ctx.renderer.width());
        let height = picture_pixels(ctx.renderer.height());
        self.gizmos.set_picture(genos_gizmo::Picture::looking(
            ctx.camera.position,
            genos_scene::look_direction(ctx.camera.yaw, ctx.camera.pitch),
            width,
            height,
            ctx.camera.view_tan,
            ctx.camera.parallel_half,
        ));
        Ok(())
    }

    /// Answer the scene commands the host has finished.
    fn poll_scene_commands(&mut self, ctx: &mut Ctx) {
        let mut index = 0;
        while index < self.jobs.len() {
            let Job::SceneCommand { ticket } = self.jobs[index].job else {
                index += 1;
                continue;
            };
            match ctx.host.scene_command_poll(ticket) {
                Some(result) => {
                    let running = self.jobs.remove(index);
                    genos_mcp::command::reply(running.id, result);
                }
                None => index += 1,
            }
        }
    }

    fn poll_scene_loads(&mut self, ctx: &mut Ctx) {
        let pending = self
            .jobs
            .iter()
            .any(|running| matches!(running.job, Job::SceneLoad { .. }));
        if !pending {
            return;
        }
        match ctx.host.poll_load() {
            Ok(LoadPace::Pending) => {}
            Ok(LoadPace::Ready) => {
                self.drop_scene_edits();
                ctx.renderer.reset_lighting_cache();
                let ready: Vec<(usize, u64, String, String)> = self
                    .jobs
                    .iter()
                    .enumerate()
                    .filter_map(|(index, running)| match &running.job {
                        Job::SceneLoad { name, checkpoint } => {
                            Some((index, running.id, name.clone(), checkpoint.clone()))
                        }
                        _ => None,
                    })
                    .collect();
                for (index, id, name, checkpoint) in ready.into_iter().rev() {
                    let result = Self::scene_load_reply(ctx, &name, &checkpoint);
                    self.jobs.remove(index);
                    genos_mcp::command::reply(id, result);
                }
            }
            Err(err) => {
                let failed: Vec<(usize, u64)> = self
                    .jobs
                    .iter()
                    .enumerate()
                    .filter_map(|(index, running)| match running.job {
                        Job::SceneLoad { .. } => Some((index, running.id)),
                        _ => None,
                    })
                    .collect();
                for (index, id) in failed.into_iter().rev() {
                    self.jobs.remove(index);
                    genos_mcp::command::reply(id, Err(err.clone()));
                }
            }
        }
    }

    fn scene_load_reply(ctx: &mut Ctx, name: &str, checkpoint: &str) -> Result<Value, String> {
        let checkpoint = if checkpoint.is_empty() {
            ctx.host
                .list_checkpoints()
                .into_iter()
                .next()
                .unwrap_or_default()
        } else {
            checkpoint.to_string()
        };
        if !checkpoint.is_empty() {
            let pose = ctx.host.jump_checkpoint(&checkpoint)?;
            Self::place_checkpoint(ctx.camera, pose);
        }
        Ok(obj(vec![
            ("scene", text(name.to_string())),
            ("checkpoint", text(checkpoint)),
            ("camera", camera_value(ctx.camera)),
        ]))
    }

    fn place_checkpoint(camera: &mut Camera, pose: CheckpointPose) {
        camera.set_pose(
            Vec3::new(pose.position[0], pose.position[1], pose.position[2]),
            pose.yaw,
            pose.pitch,
        );
    }

    /// `solo_off` with no index and no `add` only clears the solo view.
    fn light_solo_off_is_complete(args: &Args) -> Result<bool, String> {
        Ok(args.bool("solo_off")? == Some(true)
            && args.bool("add")? != Some(true)
            && args.u32("index")?.is_none())
    }

    fn light_cmd(&mut self, args: &Args, ctx: &mut Ctx) -> Result<Value, String> {
        if args.bool("solo_off")? == Some(true) {
            self.solo = None;
            if Self::light_solo_off_is_complete(args)? {
                return Ok(obj(vec![("solo", Value::Null)]));
            }
        }
        if args.bool("add")? == Some(true) {
            let position = args.vec3("position")?.ok_or("a new light needs position")?;
            let color = args.rgb("color")?.unwrap_or([1.0, 0.9, 0.8]);
            let k = args.f32("intensity")?.unwrap_or(1.0);
            let light = Light {
                position,
                color: color.map(|c| c * k),
                direction: Vec3::ZERO,
            };
            self.added.push((light, LightEdit::default()));
            let index = self.base_lights + self.added.len() - 1;
            return Ok(obj(vec![("index", num(index as f64))]));
        }
        let index = args
            .u32("index")?
            .ok_or("light needs index (or add: true)")? as usize;
        let total = self.base_lights + self.added.len();
        if index >= total {
            return Err(format!("no light {index}; there are {total}"));
        }
        if args.bool("remove")? == Some(true) {
            if index >= self.base_lights {
                self.added.remove(index - self.base_lights);
            } else {
                self.lights.entry(index).or_default().off = true;
            }
            return Ok(obj(vec![("removed", num(index as f64))]));
        }
        if args.bool("reset")? == Some(true) {
            self.lights.remove(&index);
        }
        if args.bool("solo")? == Some(true) {
            self.solo = Some(index);
        }
        let edit = if index >= self.base_lights {
            &mut self.added[index - self.base_lights].1
        } else {
            self.lights.entry(index).or_default()
        };
        if let Some(on) = args.bool("on")? {
            edit.off = !on;
        }
        if let Some(c) = args.rgb("color")? {
            edit.color = Some(c);
        }
        if let Some(k) = args.f32("intensity")? {
            edit.intensity = Some(k);
        }
        if let Some(p) = args.vec3("position")? {
            edit.position = Some(p);
            edit.path = None;
        }
        if let Some(points) = args.points("path")? {
            edit.path = Some(Path {
                points,
                frames: args.u32("frames")?.unwrap_or(60),
                start: self.frame,
                looped: args.bool("loop")?.unwrap_or(false),
            });
        }
        let _ = ctx;
        Ok(obj(vec![("index", num(index as f64))]))
    }

    fn image_named(&self, name: &str) -> Result<Image, String> {
        if let Some(img) = self.captures.get(name) {
            return Ok(img.clone());
        }
        let path = PathBuf::from(name);
        let path = if path.is_absolute() {
            path
        } else {
            self.out_dir.join(path)
        };
        Image::load(&path).map_err(|err| format!("{name} is not a capture name or a PNG: {err}"))
    }

    fn timing_value(&self, frames: usize) -> Value {
        let recent: Vec<&(u64, FrameTiming)> =
            self.timing.iter().rev().take(frames.max(1)).collect();
        let n = recent.len().max(1) as f64;
        let mean =
            |f: &dyn Fn(&FrameTiming) -> f64| recent.iter().map(|(_, t)| f(t)).sum::<f64>() / n;
        let worst =
            |f: &dyn Fn(&FrameTiming) -> f64| recent.iter().map(|(_, t)| f(t)).fold(0.0, f64::max);
        let gpu: Vec<f64> = recent.iter().filter_map(|(_, t)| t.gpu_ms).collect();
        let frame_ms = mean(&|t| t.frame_ms);
        obj(vec![
            ("frames", num(recent.len() as f64)),
            (
                "fps",
                num(if frame_ms > 0.0 {
                    1000.0 / frame_ms
                } else {
                    0.0
                }),
            ),
            ("frame_ms", num(frame_ms)),
            ("frame_ms_worst", num(worst(&|t| t.frame_ms))),
            ("draw_cpu_ms", num(mean(&|t| t.draw_ms))),
            (
                "gpu_ms",
                if gpu.is_empty() {
                    Value::Null
                } else {
                    num(gpu.iter().sum::<f64>() / gpu.len() as f64)
                },
            ),
        ])
    }
}

enum Step {
    Reply(Value),
    Job(Job),
}

fn region_arg(args: &Args) -> Result<Region, String> {
    Ok(args
        .floats("region", 4)?
        .map_or_default(|r| Region([r[0], r[1], r[2], r[3]])))
}

fn yaw_pitch(d: Vec3) -> (f32, f32) {
    let len = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt().max(1.0e-6);
    let pitch = (d.y / len).clamp(-1.0, 1.0).asin();
    let yaw = d.x.atan2(-d.z);
    (yaw, pitch)
}

/// Level-0 voxels within `radius` of `around`, each with its four parent
/// cells at twice its size on the voxel's axis plane.
fn level0_voxels_value(renderer: &mut Renderer, around: [f32; 3], radius: f32) -> Result<Value, String> {
    let voxels = renderer.lighting_level0_voxels()?;
    let near: Vec<_> = voxels
        .into_iter()
        .filter(|v| {
            let d = [v.pos[0] - around[0], v.pos[1] - around[1], v.pos[2] - around[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= radius * radius
        })
        .collect();
    let mut items = Vec::with_capacity(near.len());
    for v in &near {
        let ax = (v.axis >> 1) as usize;
        let mut normal = [0.0f32; 3];
        normal[ax] = if v.axis & 1 == 0 { 1.0 } else { -1.0 };
        let size = 0.0625 * 2f32.powi(i32::try_from(v.level).unwrap_or(0) + 1);
        let (a1, a2) = ((ax + 1) % 3, (ax + 2) % 3);
        let queries: Vec<_> = (0..4)
            .map(|i| {
                let mut q = v.pos;
                q[a1] = ((v.pos[a1] / size - 0.5).floor() + (i & 1) as f32 + 0.5) * size;
                q[a2] = ((v.pos[a2] / size - 0.5).floor() + ((i >> 1) & 1) as f32 + 0.5) * size;
                genos_render::CacheQuery { position: q, normal, size }
            })
            .collect();
        let cells = renderer.read_cache_cells(&queries)?;
        let parents = cells
            .iter()
            .map(|c| {
                obj(vec![
                    ("found", Value::Bool(c.hit.slot.is_some())),
                    ("position", vec3(c.position)),
                    ("weight", num(f64::from(c.weight))),
                    ("radiance", vec3(c.radiance)),
                ])
            })
            .collect();
        items.push(obj(vec![
            ("cell", list(v.cell.iter().map(|c| num(f64::from(*c))).collect())),
            ("level", num(f64::from(v.level))),
            ("axis", num(f64::from(v.axis))),
            ("position", vec3(v.pos)),
            ("radiance", vec3(v.radiance)),
            ("slots", num(f64::from(v.weight))),
            ("parents", list(parents)),
        ]));
    }
    Ok(obj(vec![("count", num(near.len() as f64)), ("voxels", list(items))]))
}

fn camera_value(c: &Camera) -> Value {
    obj(vec![
        ("position", vec3([c.position.x, c.position.y, c.position.z])),
        ("yaw", num(c.yaw as f64)),
        ("pitch", num(c.pitch as f64)),
        ("roll", num(c.roll as f64)),
    ])
}

/// A material value must lie in 0..=1.
fn unit(key: &str, v: f32) -> Result<f32, String> {
    if (0.0..=1.0).contains(&v) {
        Ok(v)
    } else {
        Err(format!("{key} is 0 to 1, not {v}"))
    }
}

fn finish_reference(
    job: &mut RefJob,
    out_dir: &std::path::Path,
    captures: &mut HashMap<String, Image>,
    references: &mut HashMap<String, Reference>,
    legacy_display: bool,
) -> Result<Value, String> {
    let r = job.reference.take().ok_or("no reference")?;
    let prefix = job.prefix.clone().unwrap_or_else(|| "reference".into());
    let path = |what: &str| out_dir.join(format!("{prefix}-{what}.png"));
    r.image.save(&path("reference"))?;
    captures.insert(job.name.clone(), r.image.clone());
    let mut fields = vec![
        ("reference", text(path("reference").display().to_string())),
        ("spp", num(r.spp as f64)),
        ("bounces", num(job.max_bounces as f64)),
        ("geometry", text(job.geometry)),
        ("width", num(r.image.width as f64)),
        ("height", num(r.image.height as f64)),
        ("trace_seconds", num(r.seconds as f64)),
        ("noise", num(r.noise as f64)),
        ("paused", Value::Bool(job.paused)),
        (
            "coverage",
            num(r.hit.iter().filter(|h| **h).count() as f64 / r.hit.len().max(1) as f64),
        ),
    ];
    if job.aov == Aov::Specular {
        let spec = r
            .specular_image()
            .ok_or("aov specular asked, but the trace kept no specular layer")?;
        spec.save(&path("reference-spec"))?;
        fields.push((
            "reference_spec",
            text(path("reference-spec").display().to_string()),
        ));
    }
    if let Some(live) = &job.live {
        let (c, heat, grade) = if let Some(scene) = &job.scene {
            let (c, heat) = reference::compare_linear(scene, &r, job.region, job.grid, job.block);
            (c, heat, "scene")
        } else if legacy_display {
            let (c, heat) = reference::compare(live, &r, job.region, job.grid, job.block);
            (c, heat, "display")
        } else {
            return Err(
                "the scene image is missing, so this display transform is not graded".into(),
            );
        };
        live.resized(r.image.width, r.image.height)
            .save(&path("live"))?;
        heat.save(&path("heatmap"))?;
        let regions = c
            .regions
            .iter()
            .map(|(e, b)| obj(vec![("mean_rel", num(*e as f64)), ("bias", num(*b as f64))]))
            .collect();
        fields.extend([
            ("grade", text(grade)),
            ("live", text(path("live").display().to_string())),
            ("heatmap", text(path("heatmap").display().to_string())),
            ("mean_abs", num(c.mean_abs as f64)),
            ("mean_rel", num(c.mean_rel as f64)),
            ("p95_abs", num(c.p95_abs as f64)),
            ("p95_rel", num(c.p95_rel as f64)),
            ("bias", num(c.bias as f64)),
            ("ref_mean", num(c.ref_mean as f64)),
            ("live_mean", num(c.live_mean as f64)),
            (
                "grid",
                list(vec![num(c.grid.0 as f64), num(c.grid.1 as f64)]),
            ),
            ("regions", list(regions)),
        ]);
    }
    references.insert(job.name.clone(), r);
    Ok(obj(fields))
}

#[cfg(test)]
mod tests;
