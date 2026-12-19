//! Window and capture targets live on the worker's event thread. Document
//! snapshots are immutable; each target owns its own temporal history.
mod capture;
mod catalog;
mod drag;
mod preferences;
mod settings;
mod toolbar;
mod window;
mod workspace;

use crate::project::Project;
use capture::Captures;
use genos_mcp::{
    camera_value,
    json::{self, object, string, Value},
    ProjectPicture, ProjectScene, ProjectSession,
};
use genos_render::World;
use genos_scene::Scene;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;
pub(super) use window::display_request;
use window::Viewport;
use workspace::Workspace;

mod worlds;
use worlds::Worlds;

// Give saved solids a studio light when there is no authored environment.
fn studio(mut scene: Scene, prefs: Option<&preferences::Preferences>) -> World {
    use genos_scene::{AmbientMode, Light, LightingPreset, LightingSettings, Sky, Vec3};
    scene.sky = Some(Sky {
        color: [0.075, 0.11, 0.16],
    });
    scene.lighting = LightingSettings::preset(LightingPreset::Fallback);
    scene.lighting.ambient.mode = AmbientMode::Hemisphere;
    scene.lighting.ambient.color = [0.85, 0.91, 1.0];
    scene.lighting.ambient.ground = [0.43, 0.46, 0.52];
    scene.lighting.ambient.intensity = 0.55;
    scene.push_light(Light {
        position: Vec3::new(-4., 9., 6.),
        direction: Vec3::new(0.4, -0.8, -0.45),
        color: [1.45, 1.29, 1.14],
    });
    if let Some(prefs) = prefs {
        prefs.apply(&mut scene);
    }
    World::from_scene(scene)
}

pub(super) struct Views {
    author: ProjectSession,
    pub(super) ask: super::ask::Ask,
    display: Value,
    window: Option<Viewport>,
    workspace: Option<Workspace>,
    worlds: Worlds,
    captures: Captures,
    frames: u64,
    error: Option<String>,
    game: Option<(u32, mpsc::Receiver<Result<(), String>>)>,
}

impl Views {
    pub fn new(scene: &ProjectScene) -> Self {
        Self {
            ask: super::ask::Ask::new(),
            author: scene.connect_as("author".into()),
            display: Value::Null,
            window: None,
            workspace: None,
            worlds: Worlds::default(),
            captures: Captures::default(),
            frames: 0,
            error: None,
            game: None,
        }
    }

    pub fn restore(&mut self, state: &Value) -> Result<(), String> {
        self.author
            .restore(state.get("author").ok_or("missing author view")?)?;
        if let Some(ask) = state.get("ask") {
            self.ask.restore(ask)?;
        }
        self.display = state.get("display").ok_or("missing window state")?.clone();
        Ok(())
    }

    pub fn holding(&self) -> bool {
        self.window.as_ref().is_some_and(|w| w.menu.holding)
    }

    pub fn held(&mut self, count: usize) {
        if let Some(w) = &mut self.window {
            w.menu.held = count;
        }
    }

    pub fn report(&mut self, message: &str) {
        if let Some(w) = &mut self.window {
            w.message(message);
        }
    }

    pub fn editing(&self) -> bool {
        self.window.as_ref().is_some_and(Viewport::editing)
            || self
                .workspace
                .as_ref()
                .is_some_and(|w| w.editor.interacting() || w.editor.ask_open())
    }

    pub fn checkpoint(&self) -> Value {
        object([
            ("author", self.author.snapshot()),
            ("ask", self.ask.snapshot()),
            ("display", self.display.clone()),
        ])
    }

    pub fn path(&self) -> std::path::PathBuf {
        self.author.active_path()
    }
    pub fn open(&self) -> bool {
        !self.display.is_null()
    }

    pub fn info(&self, info: &mut Value) {
        let gpu = self.captures.bytes() + self.window.as_ref().map_or(0, Viewport::bytes);
        let number = |n| json::int(i64::try_from(n).unwrap_or(i64::MAX));
        if let Value::Object(fields) = info {
            let (queued, listening) = self.ask.summary();
            fields.extend([
                (
                    "ask_pending".into(),
                    number(u64::try_from(queued).unwrap_or(u64::MAX)),
                ),
                (
                    "ask_listeners".into(),
                    number(u64::try_from(listening).unwrap_or(u64::MAX)),
                ),
                (
                    "game_pid".into(),
                    self.game
                        .as_ref()
                        .map_or(Value::Null, |(id, _)| number(u64::from(*id))),
                ),
                ("hold".into(), json::bool(self.holding())),
                (
                    "held".into(),
                    number(
                        self.window
                            .as_ref()
                            .map_or(0, |w| u64::try_from(w.menu.held).unwrap_or(u64::MAX)),
                    ),
                ),
                ("window_open".into(), json::bool(self.window.is_some())),
                ("frame_count".into(), number(self.frames)),
                ("gpu_bytes".into(), number(gpu)),
                ("capture_targets".into(), number(self.captures.len())),
                (
                    "last_render_error".into(),
                    self.error.as_ref().map_or(Value::Null, string),
                ),
                (
                    "author_camera".into(),
                    self.author
                        .active_camera()
                        .map_or(Value::Null, |camera| camera_value(&camera)),
                ),
            ]);
        }
    }

    pub fn activate(&mut self, project: &Project) -> Result<(), String> {
        if self.open() && self.window.is_none() {
            self.show(project, &self.display.clone())?;
        }
        Ok(())
    }

    pub fn show(&mut self, project: &Project, display: &Value) -> Result<(), String> {
        if self.window.is_some() {
            return Ok(());
        }
        let mut window = Viewport::open(display).inspect_err(|e| self.error = Some(e.clone()))?;
        let picture = self.author.picture(None)?;
        let system = display
            .get("preferences")
            .and_then(Value::as_str)
            .map(|p| Path::new(p).with_file_name("editor.json"));
        let workspace = self.workspace.get_or_insert_with(|| {
            Workspace::new(&project.root, system.clone(), &window.menu.prefs)
        });
        workspace.attach(&project.root, system, &window.menu.prefs);
        workspace.sync(&picture);
        workspace
            .with_inbox(&mut self.ask.inbox, |dock| {
                window.present(&picture, 0., dock)
            })
            .inspect_err(|e| self.error = Some(e.clone()))?;
        self.frames += 1;
        self.error = None;
        self.window = Some(window);
        self.display = display.clone();
        Ok(())
    }

    pub fn close(&mut self) {
        if self.window.take().is_some() {
            if let Some(w) = &mut self.workspace {
                w.editor.close_ask();
                let _ = w.editor.cancel_interaction();
                w.revision_reset();
            }
            let _ = self.author.execute("editor.preview", &object([]));
        }
        self.display = Value::Null;
    }

    /// Active presentation is paced by the device. During Play or minimization
    /// keep pumping window events without spinning on an idle viewport.
    pub fn frame(&mut self, project: &Project) -> Duration {
        match self.draw(project) {
            Ok(window::Frame::Presented | window::Frame::Closed) => Duration::ZERO,
            Ok(window::Frame::Minimized) => Duration::from_millis(16),
            Err(e) => {
                eprintln!("window: {e}");
                self.error = Some(e);
                self.close();
                Duration::ZERO
            }
        }
    }

    pub fn check_game(&mut self) {
        if let Some((_, rx)) = &self.game {
            if let Ok(result) = rx.try_recv() {
                self.game = None;
                if let Err(error) = result {
                    if let Some(window) = self.window.as_mut() {
                        window.message(&error);
                    }
                    self.error = Some(error);
                }
            }
        }
    }

    fn draw(&mut self, project: &Project) -> Result<window::Frame, String> {
        self.check_game();
        let Some(window) = self.window.as_mut() else {
            return Ok(window::Frame::Minimized);
        };
        let mut picture = self.author.picture(None)?;
        let dock = self.workspace.as_mut().ok_or("Window has no workspace")?;
        let before = (self.ask.inbox.serial, self.ask.inbox.ids().len());
        let frame = dock.with_inbox(&mut self.ask.inbox, |dock| {
            window.draw(
                &mut picture,
                self.game.is_some(),
                project,
                &self.author,
                dock,
            )
        });
        if before != (self.ask.inbox.serial, self.ask.inbox.ids().len()) {
            self.ask.reconcile(&picture);
        }
        let frame = frame?;
        if window.requested_play() && self.game.is_none() {
            match window.play(project, &self.display) {
                Ok(mut child) => {
                    let (tx, rx) = mpsc::channel();
                    self.game = Some((child.id(), rx));
                    self.error = None;
                    std::thread::spawn(move || {
                        let result = child.wait().map_err(|e| e.to_string()).and_then(|s| {
                            if s.success() {
                                Ok(())
                            } else {
                                Err(format!("Game exited with {s}"))
                            }
                        });
                        let _ = tx.send(result);
                    });
                }
                Err(error) => {
                    window.message(&format!("Play failed. {error}"));
                    self.error = Some(error);
                }
            }
        }
        match frame {
            window::Frame::Closed => self.close(),
            window::Frame::Presented => {
                self.frames += 1;
                self.author.move_camera(picture.camera);
            }
            window::Frame::Minimized => (),
        }
        Ok(frame)
    }

    pub fn detach(&mut self, token: &str) {
        self.ask.detach(token);
        self.captures.release(token);
        if self.captures.len() == 0 {
            self.worlds = Worlds::default();
        }
    }

    pub fn capture(
        &mut self,
        root: &Path,
        token: &str,
        client: &str,
        session: &ProjectSession,
        params: &Value,
    ) -> Value {
        let result = self
            .captures
            .take(root, token, client, session, params, &mut self.worlds);
        match result {
            Ok(response) => {
                self.frames += 1;
                self.error = None;
                response
            }
            Err(e) => {
                self.error = Some(e.clone());
                genos_mcp::tool_content(e, true)
            }
        }
    }
}
