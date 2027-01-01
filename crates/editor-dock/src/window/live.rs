//! The running window: the orbit camera, the pointer, the gizmos, and the
//! workspace. The binary feeds [`EditorInput`] each frame and draws
//! [`EditorPaint`] over the picture.

use genos_gizmo::{Mode, Picture, Pixel, Session, Stroke, Subject};
use genos_scene::{look_direction, saved::Overrides, Scene};
use genos_ui::Paint;

use crate::debug_panel::DebugEvent;
use crate::widgets::SCALE;

use super::{inside, view_rect, Editor, Rect, SceneHandle, Vec3};

/// An orbit around a target point. Yaw and pitch are the look direction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl OrbitCamera {
    #[must_use]
    pub fn new() -> Self {
        Self {
            target: Vec3::new(1.0, 0.5, 0.5),
            yaw: 0.7,
            pitch: -0.45,
            distance: 9.0,
        }
    }

    #[must_use]
    pub fn forward(&self) -> Vec3 {
        look_direction(self.yaw, self.pitch)
    }

    #[must_use]
    pub fn eye(&self) -> Vec3 {
        self.target - self.forward() * self.distance
    }

    /// The full-window picture the renderer draws with this camera.
    #[must_use]
    pub fn picture(&self, width: f32, height: f32) -> Picture {
        Picture::looking(
            self.eye(),
            self.forward(),
            width.max(1.0),
            height.max(1.0),
            genos_gizmo::DEFAULT_VIEW_TAN,
            0.0,
        )
    }
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self::new()
    }
}

/// A command key the window read this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKey {
    Find,
    Undo,
    /// Ctrl+Alt+Z: undo the agent's last batch.
    UndoAgent,
    Redo,
    Delete,
    Duplicate,
    Frame,
    /// Select the parent of the selection.
    SelectParent,
    /// Escape: drop the whole selection.
    Clear,
    Move,
    Rotate,
    Scale,
    /// A printable character. Text input takes priority over viewport shortcuts.
    Char(char),
    Backspace,
    Enter,
    /// Arrow presses, for a focused list. The held arrows also walk the camera.
    Up,
    Down,
    Left,
    Right,
}

/// One frame of pointer and keys, in window pixels.
#[derive(Clone, Debug, Default)]
pub struct EditorInput {
    pub x: f32,
    pub y: f32,
    /// Left, right, and middle buttons, held this frame.
    pub buttons: [bool; 3],
    /// Wheel notches. Positive is toward the screen.
    pub wheel: f32,
    pub shift: bool,
    pub ctrl: bool,
    pub keys: Vec<EditorKey>,
    /// A clock in milliseconds. Only differences matter: a double click.
    pub now_ms: u64,
    /// Held travel axes `[right, forward, up]`, each -1, 0, or 1.
    pub walk: [f32; 3],
    /// Relative pointer motion this frame, in pixels, while the window holds
    /// the pointer locked. A drag then uses it and not the pointer position,
    /// so it goes on past the screen edge and cannot jump when the lock ends.
    pub motion: Option<[f32; 2]>,
}

/// The workspace rectangles and the gizmo strokes for one frame.
#[derive(Clone, Debug)]
pub struct EditorPaint {
    pub rects: Vec<Paint>,
    pub strokes: Vec<Stroke>,
    /// The scene viewport in window pixels.
    pub viewport: Rect,
}

/// One object a gizmo drag holds: its pose and its sizes when the press began.
#[derive(Clone, Debug)]
struct GizmoStart {
    handle: SceneHandle,
    pose: genos_scene::LocalTransform,
    dims: Vec<(&'static str, f32)>,
}

#[derive(Clone, Debug)]
enum Drag {
    None,
    Gizmo(Vec<GizmoStart>),
    Orbit,
    Pan,
    /// A left press on empty space that has not moved far enough to orbit.
    Empty {
        from: [f32; 2],
        /// A Shift or Ctrl press: a click on nothing leaves the selection.
        keep: bool,
    },
    /// A left drag that began on empty space: orbit, or pan with Shift.
    Look,
    /// A tuning row's value, dragged from `from` (pixels) off `start`.
    Tune {
        session: String,
        object: String,
        field: String,
        from: f32,
        start: f64,
    },
}

enum Play {
    Unavailable,
    Ready,
    Playing(Box<PlaySession>),
}

struct PlaySession {
    camera: OrbitCamera,
    state: super::camera::CameraState,
    looking: bool,
    look: [f32; 2],
    menu: Option<super::PlayMenu>,
    choice: Option<usize>,
}

/// Window state the headless check does not need.
pub(crate) struct Live {
    pub(crate) camera: OrbitCamera,
    pub(super) gizmos: Session,
    pub(super) prev: [bool; 3],
    pub(super) last: [f32; 2],
    drag: Drag,
    picture_press: Option<SceneHandle>,
    play: Play,
    tune_start: Option<Box<Scene>>,
    pub(super) edits: Overrides,
    pub(super) save_error: Option<String>,
    /// The last error a pointer action returned. The selection panel shows it.
    pub(super) note: String,
    /// The clock of the last input frame.
    pub(super) now_ms: u64,
    /// The glide and the viewport double click.
    pub(crate) cam: super::camera::CameraState,
}

impl Live {
    pub(crate) fn new() -> Self {
        Self {
            camera: OrbitCamera::new(),
            gizmos: Session::standard(),
            prev: [false; 3],
            last: [0.0, 0.0],
            drag: Drag::None,
            picture_press: None,
            play: Play::Unavailable,
            tune_start: None,
            edits: Overrides::default(),
            save_error: None,
            note: String::new(),
            now_ms: 0,
            cam: super::camera::CameraState::default(),
        }
    }
}

impl Editor {
    /// Offer Play only in scenes that the project supports.
    pub fn set_play_available(&mut self, available: bool) {
        if !available {
            self.stop_play();
            self.live.play = Play::Unavailable;
        } else if matches!(self.live.play, Play::Unavailable) {
            self.live.play = Play::Ready;
        }
    }

    pub(super) fn play_available(&self) -> bool {
        !matches!(self.live.play, Play::Unavailable) && self.live.cam.drive.is_none() && self.viewer.is_none()
    }

    /// True while the project controls the viewport through Play.
    #[must_use]
    pub fn playing(&self) -> bool {
        matches!(self.live.play, Play::Playing(_))
    }

    pub(super) fn start_play(&mut self) -> Result<(), String> {
        if !self.play_available() {
            return Err("Play is unavailable in this view".into());
        }
        if !self.playing() {
            self.live.play = Play::Playing(Box::new(PlaySession {
                camera: self.live.camera,
                state: self.live.cam.clone(),
                looking: false,
                look: [0.; 2],
                menu: None,
                choice: None,
            }));
            self.free_camera();
            self.show_preview(Some(String::new()));
        }
        Ok(())
    }

    pub(super) fn stop_play(&mut self) {
        if let Play::Playing(saved) = &mut self.live.play {
            self.live.camera = saved.camera;
            std::mem::swap(&mut self.live.cam, &mut saved.state);
            self.live.play = Play::Ready;
        }
    }

    /// Return control to the editor and show the project error.
    pub fn play_failed(&mut self, error: String) {
        self.stop_play();
        self.live.note = error;
    }

    pub fn show_play_menu(&mut self, menu: Option<super::PlayMenu>) {
        if let Play::Playing(play) = &mut self.live.play {
            play.menu = menu;
            play.choice = None;
        }
    }

    pub(super) fn play_menu(&self) -> Option<&super::PlayMenu> {
        match &self.live.play {
            Play::Playing(play) => play.menu.as_ref(),
            Play::Unavailable | Play::Ready => None,
        }
    }

    pub(super) fn choose_play_item(&mut self, index: usize) {
        if let Play::Playing(play) = &mut self.live.play {
            if play
                .menu
                .as_ref()
                .is_some_and(|menu| menu.enabled && index < menu.choices.len())
            {
                play.choice = Some(index);
            }
        }
    }

    pub fn take_play_choice(&mut self) -> Option<usize> {
        match &mut self.live.play {
            Play::Playing(play) => play.choice.take(),
            Play::Unavailable | Play::Ready => None,
        }
    }

    /// Right and up in radians for the current frame.
    #[must_use]
    pub fn play_look(&self) -> [f32; 2] {
        match &self.live.play {
            Play::Playing(play) => play.look,
            Play::Unavailable | Play::Ready => [0.; 2],
        }
    }

    /// Release the right drag when the window loses focus.
    pub fn cancel_play_look(&mut self) {
        if let Play::Playing(play) = &mut self.live.play {
            play.looking = false;
            play.look = [0.; 2];
        }
    }

    /// The open scene.
    #[must_use]
    pub fn scene(&self) -> &genos_scene::Scene {
        &self.scene
    }

    /// Take a scene an agent edited. The selection drops a handle that died.
    pub fn adopt_scene(&mut self, scene: Scene) {
        self.adopt(scene, false);
    }

    /// Refresh the running scene between frames. Unlike a document edit,
    /// this cannot carry new names or other external row overrides.
    pub fn adopt_runtime_scene(&mut self, scene: Scene) {
        self.adopt(scene, true);
    }

    fn adopt(&mut self, mut scene: Scene, runtime: bool) {
        self.reconcile_tool(&mut scene);
        if self.hold {
            if self.held.as_ref().is_some_and(|held| held.0 != self.scene_name) {
                self.flush_held();
            }
            let count = self.held.as_ref().map_or(0, |held| held.2);
            self.held = Some((self.scene_name.clone(), scene, count.saturating_add(1)));
            return;
        }
        // Runtime weather changes the sky and sun while the user works.
        // Rebuilding the hierarchy here would also cancel an active drag.
        if runtime && self.scene.shares_rows_except_light_directions(&scene) {
            self.scene = scene;
            return;
        }
        let old = std::mem::replace(&mut self.scene, scene);
        self.rebuild();
        if self.workspace.host.is_none() {
            self.record_outside_edit(old);
        }
        let alive =
            |editor: &Self, handle: SceneHandle| editor.rows.iter().any(|row| row.handle == handle);
        if self.selection.is_some_and(|handle| !alive(self, handle)) {
            self.selection = None;
        }
        let extra: Vec<SceneHandle> = self
            .extra
            .iter()
            .copied()
            .filter(|h| alive(self, *h))
            .collect();
        self.extra = extra;
        self.live.drag = Drag::None;
        self.live.tune_start = None;
    }

    /// Turn the hold switch on or off. While it is on, an agent's edits wait
    /// instead of landing, in every scene. Turning it off applies them. The
    /// viewed scene keeps its newest queued scene, which already holds the
    /// edits before it. The agent tools keep the unviewed scenes' edits: the
    /// host does not take them while [`Editor::holding`].
    pub fn set_hold(&mut self, on: bool) {
        self.hold = on;
        if !on {
            self.flush_held();
        }
    }

    fn flush_held(&mut self) {
        if let Some((name, scene, _)) = self.held.take() {
            let hold = std::mem::replace(&mut self.hold, false);
            // The scene may have been closed since: an edit to nothing is dropped.
            let _ = self.adopt_scene_of(&name, scene);
            self.hold = hold;
        }
    }

    /// Tell the editor how many unviewed scenes have an edit the tools are
    /// keeping back during a hold, for `inspect`.
    pub fn set_held_elsewhere(&mut self, count: u32) {
        self.held_elsewhere = count;
    }

    /// Whether the hold switch is on.
    #[must_use]
    pub fn holding(&self) -> bool {
        self.hold
    }

    /// Open `scene` as a new document: no selection, no undo history.
    pub fn open_scene(&mut self, scene: genos_scene::Scene) {
        self.open_scene_with_overrides(scene, &Overrides::default());
    }

    /// Open a built catalogue scene with its per-instance labels.
    pub fn open_scene_with_overrides(&mut self, scene: Scene, overrides: &Overrides) {
        self.set_play_available(false);
        self.free_camera();
        self.mesh_load.cancel();
        self.tools = super::tools::Tools::default();
        self.workspace.reset();
        self.assets.clear_selection();
        self.scene = scene;
        self.names.clear();
        self.names.extend(overrides.instance_names(&self.scene).map(|(h, name)| {
            ((h.index(), h.generation()), name.to_owned())
        }));
        self.selection = None;
        self.extra.clear();
        self.undo.clear();
        self.tuning.clear();
        self.redo.clear();
        self.live.drag = Drag::None;
        self.live.picture_press = None;
        self.live.tune_start = None;
        self.live.edits = Overrides::default();
        self.live.save_error = None;
        self.rebuild();
    }

    /// The Settings controls in window pixels, when visible.
    #[must_use]
    pub fn debug_rect(&self) -> Option<[f32; 4]> {
        self.settings_area().map(|r| [r.x, r.y, r.w, r.h])
    }

    /// Give Settings its rows: tabs, folds, and controls with their
    /// live values. `tab` and `folds` are set when the program changed them.
    pub fn show_debug(
        &mut self,
        mut blocks: Vec<genos_ui::PanelBlock>,
        tab: Option<u32>,
        folds: Option<Vec<(u32, bool)>>,
    ) {
        self.list_open_scenes(&mut blocks);
        self.panel.set_model(blocks, tab, folds);
    }

    /// What the Settings controls reported since the last call.
    pub fn take_debug_events(&mut self) -> Vec<DebugEvent> {
        let events = self.panel.take_events();
        let events = self.pick_open_scene(events);
        for event in &events {
            if let DebugEvent::Tab(id) = event {
                self.set_debug_tab(*id);
            }
        }
        events
    }

    pub(crate) fn set_debug_tab(&mut self, id: u32) {
        let Some(title) = self.panel.tab_title(id) else {
            return;
        };
        if let Some(index) = self.pages.iter().position(|page| page.title == title) {
            self.debug_tab = u32::try_from(index).unwrap_or(0);
        }
    }

    /// Start free movement from the given eye position and direction.
    pub fn look_from(&mut self, eye: Vec3, yaw: f32, pitch: f32) {
        self.free_camera();
        let camera = &mut self.live.camera;
        camera.yaw = yaw;
        camera.pitch = pitch.clamp(-genos_scene::PITCH_LIMIT, genos_scene::PITCH_LIMIT);
        camera.target = eye + camera.forward() * camera.distance;
    }

    /// The selected objects, the primary first.
    #[must_use]
    pub fn selection(&self) -> Vec<SceneHandle> {
        self.selected()
    }

    /// Window pixel inside the selection panel's row called `label`. For a
    /// click test.
    #[must_use]
    pub fn bill_pixel(&self, label: &str) -> Option<[f32; 2]> {
        self.workspace_bill_pixel(label)
    }

    /// World position of the gizmo's centre for the selection's primary object.
    #[must_use]
    pub fn gizmo_origin(&mut self) -> Option<Vec3> {
        self.sync_gizmos();
        let handle = self.selection?;
        self.live
            .gizmos
            .subject(handle.index())
            .map(|subject| subject.translation)
    }

    /// Window size in pixels.
    pub fn set_viewport(&mut self, viewport: [f32; 2]) {
        self.viewport = viewport;
    }

    /// The camera the renderer draws with.
    #[must_use]
    pub fn camera(&self) -> OrbitCamera {
        self.live.camera
    }

    /// The gizmo mode name: translate, rotate, or scale.
    #[must_use]
    pub fn gizmo_mode(&self) -> &'static str {
        self.live.gizmos.mode().name()
    }

    /// Set the gizmo mode by name: translate, rotate, or scale.
    ///
    /// # Errors
    ///
    /// The name is not a mode.
    pub fn set_gizmo_mode(&mut self, name: &str) -> Result<(), String> {
        let mode = Mode::parse(name).ok_or_else(|| format!("{name} is not a gizmo mode"))?;
        self.live.gizmos.set_mode(mode);
        Ok(())
    }

    pub(super) fn picture(&self) -> Picture {
        self.live.camera.picture(self.viewport[0], self.viewport[1])
    }

    /// Give the gizmo session the selection's world poses. Skipped mid-drag.
    fn sync_gizmos(&mut self) {
        let picture = self.picture();
        self.live.gizmos.set_picture(picture);
        if matches!(self.live.drag, Drag::Gizmo(_)) {
            return;
        }
        let mut subjects = Vec::new();
        for handle in self.selected() {
            if self.world_of(handle).is_none() || (!self.light_gizmos && super::light_index(&self.scene, handle).is_some()) {
                continue;
            }
            let local = self.scene.local_transform(handle);
            let centre = self
                .scene
                .world_matrix(handle)
                .transform_point(self.pivot_offset(handle));
            subjects.push(Subject {
                index: handle.index(),
                generation: handle.generation(),
                translation: centre,
                rotation: local.rotation,
                scale: local.scale,
                components: vec![genos_gizmo::POSE_KEY.to_string()],
                scalars: Vec::new(),
            });
        }
        self.live.gizmos.replace(subjects);
    }

    /// The local pose a gizmo subject asks for.
    fn subject_local(&self, handle: SceneHandle) -> Option<genos_scene::LocalTransform> {
        let subject = self.live.gizmos.subject(handle.index())?;
        let parent = self.rows.iter().find(|row| row.handle == handle)?.parent;
        let pivot = self.pivot_offset(handle);
        let scaled = Vec3::new(
            subject.scale.x * pivot.x,
            subject.scale.y * pivot.y,
            subject.scale.z * pivot.z,
        );
        let base = subject.translation - subject.rotation.rotate(scaled);
        let translation = match parent {
            Some(parent) => self
                .scene
                .world_matrix(parent)
                .inverse()
                .transform_point(base),
            None => base,
        };
        Some(genos_scene::LocalTransform {
            translation,
            rotation: subject.rotation,
            scale: subject.scale,
        })
    }

    /// Collect completed human edits for the open scene. The host drains
    /// these after input, before accepting any changes from other sources.
    pub fn take_scene_edits(&mut self) -> Overrides {
        std::mem::take(&mut self.live.edits)
    }

    /// Report the latest attempt to save. Idle frames leave the warning visible.
    pub fn set_save_error(&mut self, error: Option<String>) {
        self.live.save_error = error;
    }

    /// Keep agent writes and changes to the camera out of the file.
    pub(super) fn human_edit(
        &mut self,
        edit: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let before = (self.author == super::Author::You).then(|| self.scene.clone());
        edit(self)?;
        if let Some(before) = before {
            self.live.edits.update(&before, &self.scene)?;
        }
        Ok(())
    }

    /// One frame of pointer and keys.
    ///
    /// # Errors
    ///
    /// An edit the pointer or a key asked for failed. The state stays usable.
    pub fn input(&mut self, input: &EditorInput) -> Result<(), String> {
        self.input_on_terrain(input, &|_| None)
    }

    /// Process a frame with the height of the terrain at each camera position.
    ///
    /// # Errors
    /// An edit the pointer or a key requested failed.
    pub fn input_on_terrain(
        &mut self,
        input: &EditorInput,
        height: &dyn Fn(Vec3) -> Option<f32>,
    ) -> Result<(), String> {
        self.live.picture_press = None;
        self.sync_gizmos();
        let before = self.live.camera;
        let result = self.input_inner(input, height);
        if !self.live.cam.walking() && before != self.live.camera {
            self.update_ground(height);
        }
        self.live.prev = input.buttons;
        self.live.last = [input.x, input.y];
        if let Err(err) = &result {
            self.live.note.clone_from(err);
        }
        result
    }

    fn keys(&mut self, keys: &[EditorKey]) -> Result<(), String> {
        for key in keys {
            match key {
                EditorKey::Find => self.show_surface("find")?,
                EditorKey::Undo => self.run("undo")?,
                EditorKey::UndoAgent => self.run("undo_agent")?,
                EditorKey::Redo => self.run("redo")?,
                EditorKey::Delete => self.run("delete")?,
                EditorKey::Duplicate => self.run("duplicate")?,
                EditorKey::Frame => self.frame_view()?,
                EditorKey::SelectParent => self.run("select_parent")?,
                EditorKey::Clear => self.clear_selection(),
                EditorKey::Move => self.live.gizmos.set_mode(Mode::Translate),
                EditorKey::Rotate => self.live.gizmos.set_mode(Mode::Rotate),
                EditorKey::Scale => self.live.gizmos.set_mode(Mode::Scale),
                EditorKey::Char('g' | 'G') => self.toggle_walk(),
                EditorKey::Char(c) => self.live.cam.adjust_speed(*c, self.live.now_ms),
                EditorKey::Backspace
                | EditorKey::Enter
                | EditorKey::Up
                | EditorKey::Down
                | EditorKey::Left
                | EditorKey::Right => {}
            }
        }
        Ok(())
    }

    /// Drive an open orbit, pan, gizmo or tuning drag.
    /// `true` means this event is finished.
    fn continue_drag(
        &mut self,
        input: &EditorInput,
        dx: f32,
        dy: f32,
        released: bool,
    ) -> Result<bool, String> {
        let (x, y) = (input.x, input.y);
        match self.live.drag.clone() {
            Drag::None => Ok(false),
            Drag::Orbit => {
                if input.buttons[1] {
                    self.turn_by(dx, dy);
                } else {
                    self.live.drag = Drag::None;
                }
                Ok(true)
            }
            Drag::Pan => {
                if input.buttons[2] {
                    self.pan_by(dx, dy);
                } else {
                    self.live.drag = Drag::None;
                }
                Ok(true)
            }
            Drag::Empty { from, keep } => {
                if released || !input.buttons[0] {
                    // A click on nothing: the selection goes, as a press used to do.
                    self.live.drag = Drag::None;
                    if !keep {
                        self.clear_selection();
                    }
                } else if (x - from[0]).hypot(y - from[1]) >= super::camera::DRAG_START {
                    self.live.drag = Drag::Look;
                    self.look_by(input, dx, dy);
                }
                Ok(true)
            }
            Drag::Look => {
                if input.buttons[0] {
                    self.look_by(input, dx, dy);
                } else {
                    self.live.drag = Drag::None;
                }
                Ok(true)
            }
            Drag::Gizmo(before) => {
                if released {
                    self.live.drag = Drag::None;
                    self.finish_gizmo(&before)?;
                } else if self.live.gizmos.drag_to(Pixel::new(x, y)).is_ok() {
                    for start in &before {
                        self.preview_gizmo(start);
                    }
                }
                Ok(true)
            }
            Drag::Tune { session, object, field, from, start } => {
                if released {
                    self.live.drag = Drag::None;
                    if let Some(before) = self.live.tune_start.take() {
                        self.live.edits.update(&before, &self.scene)?;
                    }
                } else {
                    let value = start + f64::from(x - from) * super::tuning::drag_step(&field);
                    self.tune_set(&session, &object, &field, &format!("{value:.3}"))?;
                }
                Ok(true)
            }
        }
    }

    fn input_inner(&mut self, input: &EditorInput, height: &dyn Fn(Vec3) -> Option<f32>) -> Result<(), String> {
        let viewport = view_rect(self.viewport);
        let (x, y) = (input.x, input.y);
        let (dx, dy) = input.motion.map_or((x - self.live.last[0], y - self.live.last[1]), |m| (m[0], m[1]));
        let was_looking = matches!(&self.live.play, Play::Playing(play) if play.looking);
        self.cancel_play_look();
        if !input.keys.contains(&EditorKey::Clear) {
            self.step_glide();
        }
        let since_ms = input.now_ms.saturating_sub(self.live.now_ms);
        let pressed = input.buttons[0] && !self.live.prev[0];
        let released = !input.buttons[0] && self.live.prev[0];
        let in_view = inside(viewport, x, y);
        self.live.now_ms = input.now_ms;
        self.update_ground(height);
        // The mesh view takes the whole window. Escape closes it and restores the scene.
        if self.viewer.is_some() {
            if input.keys.iter().any(|key| matches!(key, EditorKey::Clear)) {
                self.close_viewer();
                return Ok(());
            }
            let window = view_rect(self.viewport);
            return self.viewer_input(window, input, dx, dy, pressed).map(|_| ());
        }
        if input.keys.contains(&EditorKey::Clear) && self.mesh_load.status().is_some() {
            self.mesh_load.cancel();
            return Ok(());
        }
        if self.playing() && self.viewport_keys() && input.keys.contains(&EditorKey::Clear) {
            return Ok(());
        }
        if matches!(self.live.drag, Drag::None) && self.workspace_input(input, pressed)? {
            return Ok(());
        }
        if let Play::Playing(play) = &mut self.live.play {
            if input.buttons[1] && !input.ctrl && in_view {
                play.looking = was_looking || !self.live.prev[1];
                if was_looking {
                    let scale = super::camera::ORBIT_PER_PX;
                    play.look = [dx * scale, -dy * scale];
                }
            }
            return Ok(());
        }
        self.keys(&input.keys)?;
        self.navigate(input, if in_view { input.wheel } else { 0.0 }, since_ms, height);
        if matches!(self.live.drag, Drag::None) {
            if input.buttons[1] && !self.live.prev[1] && in_view {
                self.live.drag = Drag::Orbit;
                self.stop_glide();
                return Ok(());
            } else if input.buttons[2] && !self.live.prev[2] && in_view {
                self.live.drag = Drag::Pan;
                self.stop_glide();
                return Ok(());
            }
        }
        if self.continue_drag(input, dx, dy, released)? {
            return Ok(());
        }
        if self.workspace.gizmos() && in_view && !pressed && !input.buttons[0] {
            let _ = self.live.gizmos.hover_at(Pixel::new(x, y));
        }
        if pressed && in_view {
            self.live.note.clear();
            return self.press(viewport, x, y, input.shift || input.ctrl, height);
        }
        Ok(())
    }

    fn press(&mut self, viewport: Rect, x: f32, y: f32, toggle: bool, height: &dyn Fn(Vec3) -> Option<f32>) -> Result<(), String> {
        if self.workspace.surface == super::workspace::Surface::Cells {
            self.mark_cell_click(x, y, height);
            return Ok(());
        }
        // A double click focuses the object even over a gizmo handle.
        if !toggle && self.live.cam.is_double(self.live.now_ms, [x, y]) {
            if let Some(handle) = self.thing_at(viewport, x, y) {
                self.live.cam.double_click(self.live.now_ms, [x, y]);
                self.select(handle)?;
                return self.focus_selection();
            }
        }
        // Shift or Control clicks always pick.
        let hit = (self.workspace.gizmos() && !toggle)
            .then(|| self.live.gizmos.begin(Pixel::new(x, y)));
        if let Some(Ok((anchor, handle))) = hit {
            self.walkthrough_gizmo(anchor, handle);
            let before = self
                .selected()
                .into_iter()
                .map(|handle| GizmoStart {
                    handle,
                    pose: self.scene.local_transform(handle),
                    dims: self.dims_of(handle),
                })
                .collect();
            self.live.drag = Drag::Gizmo(before);
            return Ok(());
        }
        self.press_picture(viewport, x, y, toggle)
    }

    /// A press in the picture: an icon, then a solid in the ray, then empty
    /// space. A second press close to the first on a thing also centres the
    /// camera on it.
    fn press_picture(&mut self, content: Rect, x: f32, y: f32, toggle: bool) -> Result<(), String> {
        let double = self.live.cam.double_click(self.live.now_ms, [x, y]);
        let hit = if let Some(handle) = self.indicator_at(content, x, y) {
            self.last_pick = super::Pick { handle: Some(handle), distance: Some(0.0), tested: 0 };
            if toggle {
                self.select_toggle(handle)?;
            } else {
                self.select(handle)?;
            }
            true
        } else {
            let ray = self.picture().ray(Pixel::new(x, y));
            let direction = ray.direction.normalize();
            let hit = self.viewport_pick(ray.origin, direction);
            if hit.handle.is_some() {
                self.apply_pick(ray.origin, direction, toggle)?;
            } else {
                self.last_pick = hit;
                self.live.drag = Drag::Empty { from: [x, y], keep: toggle };
            }
            hit.handle.is_some()
        };
        if hit && double && !toggle {
            self.focus_selection()?;
        } else if hit && !toggle {
            self.live.picture_press = self.selection;
        }
        Ok(())
    }

    /// The thing a second press would pick: an icon, or what the ray meets.
    fn thing_at(&self, content: Rect, x: f32, y: f32) -> Option<SceneHandle> {
        if let Some(handle) = self.indicator_at(content, x, y) {
            return Some(handle);
        }
        let ray = self.picture().ray(Pixel::new(x, y));
        self.viewport_pick(ray.origin, ray.direction.normalize()).handle
    }

    fn turn_by(&mut self, dx: f32, dy: f32) {
        self.stop_glide();
        let orbit = self.orbiting();
        let camera = &mut self.live.camera;
        let eye = camera.eye();
        camera.yaw += dx * super::camera::ORBIT_PER_PX;
        camera.pitch = (camera.pitch - dy * super::camera::ORBIT_PER_PX)
            .clamp(-genos_scene::PITCH_LIMIT, genos_scene::PITCH_LIMIT);
        if !orbit {
            camera.target = eye + camera.forward() * camera.distance;
        }
    }

    fn pan_by(&mut self, dx: f32, dy: f32) {
        if self.orbiting() || self.live.cam.walking() {
            self.turn_by(dx, dy);
            return;
        }
        self.stop_glide();
        let picture = self.picture();
        let step = picture.world_per_pixel(self.live.camera.distance);
        self.live.camera.target = self.live.camera.target - picture.right * (dx * step) + picture.up * (dy * step);
    }

    fn look_by(&mut self, input: &EditorInput, dx: f32, dy: f32) {
        if input.shift {
            self.pan_by(dx, dy);
        } else {
            self.turn_by(dx, dy);
        }
    }

    /// True while an orbit, pan, or empty-space drag is under way.
    pub(super) fn pointer_drag(&self) -> bool {
        matches!(self.live.drag, Drag::Orbit | Drag::Pan | Drag::Look)
            || matches!(&self.live.play, Play::Playing(play) if play.looking)
    }

    pub(super) fn dragging_gizmo(&self) -> bool {
        matches!(self.live.drag, Drag::Gizmo(_))
    }

    /// Return a plain object press once, after panels and handles have had priority.
    pub fn take_picture_press(&mut self) -> Option<SceneHandle> {
        self.live.picture_press.take()
    }

    pub(super) fn dragging_picture(&self) -> bool {
        !matches!(self.live.drag, Drag::None)
    }

    pub(super) fn cancel_picture_drag(&mut self) {
        self.live.picture_press = None;
        self.live.prev = [false; 3];
        if let Drag::Gizmo(starts) = std::mem::replace(&mut self.live.drag, Drag::None) {
            for start in starts {
                let _ = self.scene.set_local(start.handle, start.pose);
            }
            self.sync_gizmos();
        }
        if let Some(scene) = self.live.tune_start.take() {
            self.scene = *scene;
        }
    }

    pub(super) fn press_bill_row(&mut self, row: usize, x: f32) -> Result<(), String> {
        if let Some(act) = self.bill().get(row).and_then(|line| line.act.clone()) {
            return match act {
                super::tuning::RowAct::LightSettings => self.open_row(row),
                super::tuning::RowAct::Lock(name) => self.tune_lock(&name),
                super::tuning::RowAct::Discard(name) => self.human_edit(|editor| editor.tune_discard(&name)),
                super::tuning::RowAct::Drag { session, object, field } => {
                    let start = self.tuned_number(&object, &field).ok_or("that value is not a number")?;
                    self.live.tune_start = Some(Box::new(self.scene.clone()));
                    self.live.drag = Drag::Tune { session, object, field, from: x, start };
                    Ok(())
                }
            };
        }
        if self.bill().get(row).is_some_and(|line| line.button || line.opens.is_some()) {
            return self.open_row(row);
        }
        Ok(())
    }

    /// Show a drag on the open scene. A move writes the position, a turn
    /// writes the rotation, and a scale writes `LocalTransform.scale`. Geometry
    /// sizes stay the authored base.
    fn preview_gizmo(&mut self, start: &GizmoStart) {
        let Some(after) = self.subject_local(start.handle) else {
            return;
        };
        let mut pose = start.pose;
        match self.live.gizmos.mode() {
            Mode::Translate => pose.translation = after.translation,
            // Keep the visual centre: a pitch or roll swings the base.
            Mode::Rotate => {
                pose.rotation = after.rotation;
                pose.translation = after.translation;
            }
            Mode::Scale => pose.scale = after.scale,
        }
        let _ = self.scene.set_local(start.handle, pose);
    }

    /// Put the dragged objects back, then write the result as one undo step.
    fn finish_gizmo(&mut self, before: &[GizmoStart]) -> Result<(), String> {
        let mode = self.live.gizmos.mode();
        let committed = self.live.gizmos.end().unwrap_or(false);
        let mut list = Vec::new();
        for start in before {
            let after = self.subject_local(start.handle);
            let _ = self.scene.set_local(start.handle, start.pose);
            for (field, value) in &start.dims {
                let _ = self.write_number(start.handle, field, *value);
            }
            let Some(after) = after.filter(|_| committed) else {
                continue;
            };
            let handle = start.handle;
            match mode {
                Mode::Translate if after.translation != start.pose.translation => {
                    list.push((handle, "x".to_string(), format!("{}", after.translation.x)));
                    list.push((handle, "y".to_string(), format!("{}", after.translation.y)));
                    list.push((handle, "z".to_string(), format!("{}", after.translation.z)));
                }
                Mode::Rotate if after.rotation != start.pose.rotation => {
                    let r = after.rotation;
                    list.push((
                        handle,
                        "rotation".to_string(),
                        format!("{} {} {} {}", r.x, r.y, r.z, r.w),
                    ));
                    if after.translation != start.pose.translation {
                        list.push((handle, "x".to_string(), format!("{}", after.translation.x)));
                        list.push((handle, "y".to_string(), format!("{}", after.translation.y)));
                        list.push((handle, "z".to_string(), format!("{}", after.translation.z)));
                    }
                }
                Mode::Scale if after.scale != start.pose.scale => {
                    let s = after.scale;
                    list.push((
                        handle,
                        "scale".to_string(),
                        format!("{} {} {}", s.x, s.y, s.z),
                    ));
                }
                Mode::Translate | Mode::Rotate | Mode::Scale => {}
            }
        }
        if list.is_empty() {
            return Ok(());
        }
        self.human_edit(|editor| editor.write_fields(list))?;
        self.sync_gizmos();
        Ok(())
    }

    /// Drive one gizmo drag in window pixels, as a person's press, move,
    /// and release would. For the check and the tests.
    ///
    /// # Errors
    ///
    /// The press missed every handle, or the write failed.
    pub fn drag_gizmo(&mut self, from: [f32; 2], to: [f32; 2]) -> Result<(), String> {
        let frames = [
            (from, false),
            (from, true),
            (
                [f32::midpoint(from[0], to[0]), f32::midpoint(from[1], to[1])],
                true,
            ),
            (to, true),
            (to, false),
        ];
        let undo_before = self.undo.len();
        for (at, left) in frames {
            self.input(&EditorInput {
                x: at[0],
                y: at[1],
                buttons: [left, false, false],
                ..EditorInput::default()
            })?;
        }
        if self.undo.len() == undo_before {
            return Err("the drag wrote no undo step".into());
        }
        Ok(())
    }

    /// Window pixel of the selection's gizmo handle `name` (for example `translate.x`).
    #[must_use]
    pub fn gizmo_handle_pixel(&mut self, name: &str) -> Option<[f32; 2]> {
        self.sync_gizmos();
        let handle = self.selection?;
        let grab = self.live.gizmos.grab(handle.index(), name)?;
        let pixel = self.picture().project(grab)?;
        Some([pixel.x, pixel.y])
    }

    /// The window pixel a world point lands on.
    #[must_use]
    pub fn project(&self, point: Vec3) -> Option<[f32; 2]> {
        let pixel = self.picture().project(point)?;
        Some([pixel.x, pixel.y])
    }

    /// Paint the workspace and the gizmo strokes, or the full-screen mesh view.
    #[must_use]
    pub fn paint(&mut self) -> EditorPaint {
        self.paint_on_terrain(&|_| None)
    }

    /// Paint the workspace with marked terrain cells draped on the ground.
    #[must_use]
    pub fn paint_on_terrain(&mut self, height: &dyn Fn(Vec3) -> Option<f32>) -> EditorPaint {
        self.sync_gizmos();
        self.refresh_viewer();
        if self.viewer.is_some() {
            let window = view_rect(self.viewport);
            let (rects, strokes) = self.paint_viewer(window);
            return EditorPaint { rects: reorder(rects), strokes, viewport: window };
        }
        self.update_matches();
        self.paint_workspace(height)
    }

    /// A ring round each object an agent just changed, growing as it fades out.
    pub(super) fn pulse_strokes(&mut self, viewport: Rect) -> Vec<Stroke> {
        let mut strokes = Vec::new();
        let mut kept = Vec::new();
        for (handle, left) in std::mem::take(&mut self.pulse) {
            if left == 0 || !self.rows.iter().any(|row| row.handle == handle) {
                continue;
            }
            kept.push((handle, left.saturating_sub(1)));
            let local = self.scene.local_transform(handle).translation;
            let at = self.scene.world_point(handle, local);
            let Some(center) = self.project(at) else {
                continue;
            };
            let grown = f32::from(super::record::PULSE_FRAMES.saturating_sub(left));
            let half = 14.0 + grown * 0.4;
            let corners = [
                [center[0] - half, center[1] - half],
                [center[0] + half, center[1] - half],
                [center[0] + half, center[1] + half],
                [center[0] - half, center[1] + half],
            ];
            for (index, from) in corners.iter().enumerate() {
                let to = corners[(index + 1) % 4];
                if inside(viewport, from[0], from[1]) && inside(viewport, to[0], to[1]) {
                    strokes.push(Stroke { a: *from, b: to, width: 2.0, color: [1.0, 0.78, 0.2] });
                }
            }
        }
        self.pulse = kept;
        strokes
    }

}

/// Panel fills first, then text. A fill never covers a label.
fn reorder(rects: Vec<Paint>) -> Vec<Paint> {
    let (mut big, small): (Vec<Paint>, Vec<Paint>) = rects
        .into_iter()
        .partition(|paint| paint.w > SCALE * 2.0 || paint.h > SCALE * 2.0);
    big.extend(small);
    big
}

#[test]
fn weather_keeps_an_orbit_drag_but_a_scene_edit_still_reconciles() {
    let mut editor = Editor::new();
    editor.open_demo();
    editor.live.drag = Drag::Orbit;
    let mut noon = editor.scene().clone();
    noon.light_mut(0).direction = -Vec3::Y;
    noon.lighting.time_of_day = 12.;
    editor.adopt_runtime_scene(noon);
    assert!(editor.pointer_drag());
    assert_eq!(editor.scene().light(0).direction, -Vec3::Y);
    let mut dusk = editor.scene().clone();
    dusk.light_mut(0).direction = -Vec3::X;
    assert_ne!(&dusk, editor.scene());
    editor.adopt_runtime_scene(dusk);
    assert!(editor.pointer_drag());
    let mut edited = editor.scene().clone();
    edited.light_mut(0).color = [0.125; 3];
    editor.adopt_runtime_scene(edited);
    assert!(!editor.pointer_drag());
    assert_eq!(editor.scene().light(0).color, [0.125; 3]);

    let mut removed = editor.scene().clone();
    let handle = removed.solid_handle(0);
    editor.selection = handle;
    removed.remove_solid(0);
    editor.adopt_runtime_scene(removed);
    assert!(handle.is_some() && editor.selection.is_none());
}
