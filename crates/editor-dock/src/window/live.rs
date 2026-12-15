//! The running window: the orbit camera, the pointer, the gizmos, and the
//! painted dock. The binary feeds [`EditorInput`] each frame and draws
//! [`EditorPaint`] over the picture.

use genos_gizmo::{Mode, Picture, Pixel, Session, Stroke, Subject};
use genos_scene::{look_direction, saved::Overrides, Scene};
use genos_ui::Paint;

use crate::debug_panel::{DebugEvent, DebugWidget, Pointer as PanelPointer};
use crate::widgets::{
    fill, text, text_width, ADVANCE, BUTTON, DIM, LINK, PANEL, ROW_H, SCALE, SELECT, SPLIT, TEXT,
    TITLE,
};

use super::{dock, inside, view_rect, Editor, Leaf, Rect, SceneHandle, Vec3};

/// Two presses on one row this close, in milliseconds, are a double click.
const DOUBLE_CLICK_MS: u64 = 400;
/// Gap above the first row of the selection panel, in pixels.
const PANEL_TOP: f32 = 4.0;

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
    /// A printable character typed this frame (no Control held). Only a
    /// focused text box reads it.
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
    /// Keyboard walk held this frame: `[right, forward, up]`, each -1, 0, or 1.
    /// The arrow keys, and Shift with Up or Down for `up`. The orbit target
    /// moves, so the camera keeps its angle and distance.
    pub walk: [f32; 3],
    /// Relative pointer motion this frame, in pixels, while the window holds
    /// the pointer locked. A drag then uses it and not the pointer position,
    /// so it goes on past the screen edge and cannot jump when the lock ends.
    pub motion: Option<[f32; 2]>,
}

/// The dock rectangles and the gizmo strokes for one frame.
#[derive(Clone, Debug)]
pub struct EditorPaint {
    pub rects: Vec<Paint>,
    pub strokes: Vec<Stroke>,
    /// The viewport leaf's content box: the picture shows through it.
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
    Splitter {
        id: u32,
    },
    /// A tuning row's value, dragged from `from` (pixels) off `start`.
    Tune {
        session: String,
        object: String,
        field: String,
        from: f32,
        start: f64,
    },
}

/// Window state the headless check does not need.
pub(crate) struct Live {
    pub(crate) camera: OrbitCamera,
    pub(super) gizmos: Session,
    pub(super) prev: [bool; 3],
    pub(super) last: [f32; 2],
    drag: Drag,
    tune_start: Option<Box<Scene>>,
    pub(super) edits: Overrides,
    pub(super) save_error: Option<String>,
    /// The last error a pointer action returned. The selection panel shows it.
    pub(super) note: String,
    /// First bill row shown, in rows. The wheel moves it.
    scroll: usize,
    /// The clock of the last input frame.
    pub(super) now_ms: u64,
    /// When and on which bill row the last press landed.
    click: Option<(u64, usize)>,
    /// The glide and the viewport double click.
    pub(crate) cam: super::camera::CameraState,
}

impl Live {
    /// A new selection starts at the top of the panel.
    pub(crate) fn reset_panel(&mut self) {
        self.scroll = 0;
        self.click = None;
    }

    pub(crate) fn new() -> Self {
        Self {
            camera: OrbitCamera::new(),
            gizmos: Session::standard(),
            prev: [false; 3],
            last: [0.0, 0.0],
            drag: Drag::None,
            tune_start: None,
            edits: Overrides::default(),
            save_error: None,
            note: String::new(),
            scroll: 0,
            now_ms: 0,
            click: None,
            cam: super::camera::CameraState::default(),
        }
    }
}

/// Buttons on the viewport's title bar, left to right.
const TOOLS: [(&str, &str); 9] = [
    ("meshes", "Meshes"),
    ("move", "Move"),
    ("rotate", "Rotate"),
    ("scale", "Scale"),
    ("undo", "Undo"),
    ("redo", "Redo"),
    ("hold", "Hold"),
    ("sun", "Sun"),
    ("viewport", "Viewport"),
];

fn tool_rects(title: Rect) -> Vec<(&'static str, &'static str, Rect)> {
    let mut x = title.x + text_width("Viewport") + 20.0;
    let mut out = Vec::new();
    for (id, label) in TOOLS {
        let w = text_width(label) + 12.0;
        out.push((
            id,
            label,
            Rect {
                x,
                y: title.y + 2.0,
                w,
                h: (title.h - 4.0).max(0.0),
            },
        ));
        x += w + 6.0;
    }
    out
}

impl Editor {
    /// The open scene.
    #[must_use]
    pub fn scene(&self) -> &genos_scene::Scene {
        &self.scene
    }

    /// Take a scene an agent edited. The selection drops a handle that died.
    pub fn adopt_scene(&mut self, mut scene: genos_scene::Scene) {
        self.reconcile_tool(&mut scene);
        if self.hold {
            if self.held.as_ref().is_some_and(|held| held.0 != self.scene_name) {
                self.flush_held();
            }
            let count = self.held.as_ref().map_or(0, |held| held.2);
            self.held = Some((self.scene_name.clone(), scene, count.saturating_add(1)));
            return;
        }
        let old = std::mem::replace(&mut self.scene, scene);
        self.rebuild();
        self.record_outside_edit(old);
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
        self.live.tune_start = None;
        self.live.edits = Overrides::default();
        self.live.save_error = None;
        self.rebuild();
    }

    /// The Debug leaf's content box in window pixels, `[x, y, w, h]`. The
    /// window draws the debug pages there and sends them the pointer.
    #[must_use]
    pub fn debug_rect(&self) -> Option<[f32; 4]> {
        if !self.workspace.docked() {
            return self.settings_area().map(|r| [r.x, r.y, r.w, r.h]);
        }
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let leaf = placed
            .leaves
            .iter()
            .find(|item| item.leaf == Leaf::Bottom)?;
        let c = leaf.content;
        Some([c.x, c.y, c.w, c.h])
    }

    fn debug_area(&self) -> Option<Rect> {
        let [x, y, w, h] = self.debug_rect()?;
        Some(Rect { x, y, w, h })
    }

    /// Give the Debug leaf its rows: tabs, folds, and controls with their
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

    /// What the Debug leaf's controls reported since the last call.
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

    /// The Debug leaf's controls as laid out now, in window pixels, with the
    /// choices of an open list. For a click test.
    #[must_use]
    pub fn debug_widgets(&self) -> Vec<DebugWidget> {
        self.debug_area()
            .map_or_else(Vec::new, |area| self.panel.widgets(area, self.viewport))
    }

    /// Move the orbit to look from `eye` along `yaw` and `pitch`, keeping its distance.
    pub fn look_from(&mut self, eye: Vec3, yaw: f32, pitch: f32) {
        let camera = &mut self.live.camera;
        camera.yaw = yaw;
        camera.pitch = pitch.clamp(-1.5, 1.5);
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
        if !self.workspace.docked() {
            return self.workspace_bill_pixel(label);
        }
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let content = placed
            .leaves
            .iter()
            .find(|item| item.leaf == Leaf::Inspector)?
            .content;
        let bill = self.bill();
        let first = self.bill_first(content, bill.len());
        let at = bill.iter().position(|line| line.label.trim() == label)?;
        let shown = at.checked_sub(first).filter(|n| *n < self.bill_capacity(content))?;
        let line = f32::from(u16::try_from(shown).ok()?);
        Some([content.x + 24.0, content.y + PANEL_TOP + (line + 0.5) * ROW_H])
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
        if self.workspace.docked() {
            self.hold_assets_width();
        }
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
            if self.world_of(handle).is_none() {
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
        self.sync_gizmos();
        let result = self.input_inner(input);
        self.live.prev = input.buttons;
        self.live.last = [input.x, input.y];
        if let Err(err) = &result {
            self.live.note.clone_from(err);
        }
        result
    }

    fn keys(&mut self, keys: &[EditorKey]) -> Result<(), String> {
        // A focused Assets panel takes the typing keys and the letters' commands.
        if self.assets.focused() {
            self.assets_keys(keys)?;
            for key in keys {
                match key {
                    EditorKey::Undo => self.run("undo")?,
                    EditorKey::UndoAgent => self.run("undo_agent")?,
                    EditorKey::Redo => self.run("redo")?,
                    EditorKey::Duplicate => self.run("duplicate")?,
                    EditorKey::Find
                    | EditorKey::Delete
                    | EditorKey::Frame
                    | EditorKey::SelectParent
                    | EditorKey::Clear
                    | EditorKey::Move
                    | EditorKey::Rotate
                    | EditorKey::Scale
                    | EditorKey::Char(_)
                    | EditorKey::Backspace
                    | EditorKey::Enter
                    | EditorKey::Up
                    | EditorKey::Down
                    | EditorKey::Left
                    | EditorKey::Right => {}
                }
            }
            return Ok(());
        }
        for key in keys {
            match key {
                EditorKey::Find => self.show_surface("find")?,
                EditorKey::Undo => self.run("undo")?,
                EditorKey::UndoAgent => self.run("undo_agent")?,
                EditorKey::Redo => self.run("redo")?,
                EditorKey::Delete => self.run("delete")?,
                EditorKey::Duplicate => self.run("duplicate")?,
                EditorKey::Frame => self.focus_selection()?,
                EditorKey::SelectParent => self.run("select_parent")?,
                EditorKey::Clear => self.clear_selection(),
                EditorKey::Move => self.live.gizmos.set_mode(Mode::Translate),
                EditorKey::Rotate => self.live.gizmos.set_mode(Mode::Rotate),
                EditorKey::Scale => self.live.gizmos.set_mode(Mode::Scale),
                EditorKey::Char(_)
                | EditorKey::Backspace
                | EditorKey::Enter
                | EditorKey::Up
                | EditorKey::Down
                | EditorKey::Left
                | EditorKey::Right => {}
            }
        }
        Ok(())
    }

    /// Drive an open orbit, pan, gizmo, or splitter drag.
    /// `true` means this event is finished.
    fn continue_drag(
        &mut self,
        placed: &dock::Layout,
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
                    self.orbit_by(dx, dy);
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
            Drag::Splitter { id } => {
                if released {
                    self.live.drag = Drag::None;
                } else if let Some(bar) = placed.splitters.iter().find(|bar| bar.id == id) {
                    let ratio = dock::ratio_at(bar, x, y);
                    dock::set_ratio(&mut self.root, id, ratio);
                }
                Ok(true)
            }
        }
    }

    fn input_inner(&mut self, input: &EditorInput) -> Result<(), String> {
        if self.workspace.docked() {
            self.hold_assets_width();
        }
        let placed = self.window_layout();
        let leaf_of = |leaf: Leaf| placed.leaves.iter().find(|item| item.leaf == leaf).copied();
        let viewport = leaf_of(Leaf::Viewport);
        let (x, y) = (input.x, input.y);
        let (dx, dy) = input.motion.map_or((x - self.live.last[0], y - self.live.last[1]), |m| (m[0], m[1]));
        self.step_glide();
        let since_ms = input.now_ms.saturating_sub(self.live.now_ms);
        let pressed = input.buttons[0] && !self.live.prev[0];
        let released = !input.buttons[0] && self.live.prev[0];
        let in_view = viewport.is_some_and(|leaf| inside(leaf.content, x, y));
        self.live.now_ms = input.now_ms;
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
        if matches!(self.live.drag, Drag::None) && self.workspace_input(input, pressed)? {
            return Ok(());
        }
        self.keys(&input.keys)?;
        // The arrows walk the Assets tree while it has focus, not the camera.
        let walk = if self.assets.focused() { [0.0; 3] } else { input.walk };
        self.walk(walk, since_ms);
        if let Some(leaf) = leaf_of(Leaf::Assets) {
            self.assets.hover(leaf.content, x, y);
        }
        if in_view && input.wheel != 0.0 && !self.debug_area().is_some_and(|r| self.panel.wants(x, y, r)) {
            let camera = &mut self.live.camera;
            camera.distance = (camera.distance * 0.88_f32.powf(input.wheel)).clamp(0.5, 500.0);
        }
        if input.wheel != 0.0 {
            if let Some(leaf) = leaf_of(Leaf::Assets).filter(|leaf| inside(leaf.content, x, y)) {
                self.assets.scroll(leaf.content, input.wheel);
            }
            if let Some(leaf) = leaf_of(Leaf::Inspector).filter(|leaf| inside(leaf.content, x, y)) {
                self.scroll_bill(leaf.content, input.wheel);
            }
        }
        self.panel.hover(x, y);
        if matches!(self.live.drag, Drag::None) {
            if let Some(area) = self.debug_area().filter(|area| self.panel.wants(x, y, *area)) {
                let pointer = PanelPointer {
                    x,
                    y,
                    pressed,
                    held: input.buttons[0],
                    wheel: input.wheel,
                };
                self.panel.input(area, self.viewport, pointer);
                return Ok(());
            }
            if input.buttons[1] && !self.live.prev[1] && in_view {
                self.live.drag = Drag::Orbit;
                self.stop_glide();
            } else if input.buttons[2] && !self.live.prev[2] && in_view {
                self.live.drag = Drag::Pan;
                self.stop_glide();
            }
        }
        if self.continue_drag(&placed, input, dx, dy, released)? {
            return Ok(());
        }
        if self.workspace.gizmos() && in_view && !pressed && !input.buttons[0] {
            let _ = self.live.gizmos.hover_at(Pixel::new(x, y));
        }
        if pressed {
            self.live.note.clear();
            return self.press(&placed, x, y, input.shift || input.ctrl);
        }
        Ok(())
    }

    fn press(&mut self, placed: &dock::Layout, x: f32, y: f32, toggle: bool) -> Result<(), String> {
        let leaf_of = |leaf: Leaf| placed.leaves.iter().find(|item| item.leaf == leaf).copied();
        if !leaf_of(Leaf::Assets).is_some_and(|leaf| inside(leaf.content, x, y)) {
            self.assets.blur();
        }
        let viewport = leaf_of(Leaf::Viewport);
        if let Some(bar) = placed.splitters.iter().find(|bar| inside(bar.rect, x, y)) {
            self.live.drag = Drag::Splitter { id: bar.id };
            return Ok(());
        }
        if let Some(leaf) = viewport {
            if self.workspace.docked() && inside(leaf.title, x, y) {
                if x < leaf.title.x + text_width("Viewport") + 12.0 {
                    return self.show_surface("viewport");
                }
                for (id, _, rect) in tool_rects(leaf.title) {
                    if inside(rect, x, y) {
                        return self.press_tool(id);
                    }
                }
                return Ok(());
            }
            if inside(leaf.content, x, y) {
                // A second press on a thing is a double click, even on a handle's pixels.
                if !toggle && self.live.cam.is_double(self.live.now_ms, [x, y]) {
                    if let Some(handle) = self.thing_at(leaf.content, x, y) {
                        self.live.cam.double_click(self.live.now_ms, [x, y]);
                        self.select(handle)?;
                        return self.focus_selection();
                    }
                }
                // A shift or control click picks, even on a handle's pixels.
                if self.workspace.gizmos() && !toggle && self.live.gizmos.begin(Pixel::new(x, y)).is_ok() {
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
                return self.press_picture(leaf.content, x, y, toggle);
            }
        }
        if let Some(leaf) = leaf_of(Leaf::Assets) {
            if inside(leaf.content, x, y) {
                return self.press_assets(leaf.content, x, y);
            }
        }
        if let Some(leaf) = leaf_of(Leaf::Inspector) {
            if inside(leaf.content, x, y) {
                return self.press_bill(leaf.content, x, y);
            }
        }
        Ok(())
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
            let hit = super::pick::pick_ray(&self.scene, ray.origin, direction);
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
        }
        Ok(())
    }

    /// The thing a second press would pick: an icon, or what the ray meets.
    fn thing_at(&self, content: Rect, x: f32, y: f32) -> Option<SceneHandle> {
        if let Some(handle) = self.indicator_at(content, x, y) {
            return Some(handle);
        }
        let ray = self.picture().ray(Pixel::new(x, y));
        super::pick::pick_ray(&self.scene, ray.origin, ray.direction.normalize()).handle
    }

    fn orbit_by(&mut self, dx: f32, dy: f32) {
        self.stop_glide();
        let camera = &mut self.live.camera;
        camera.yaw += dx * super::camera::ORBIT_PER_PX;
        camera.pitch = (camera.pitch - dy * super::camera::ORBIT_PER_PX).clamp(-1.5, 1.5);
    }

    fn pan_by(&mut self, dx: f32, dy: f32) {
        self.stop_glide();
        let picture = self.picture();
        let step = picture.world_per_pixel(self.live.camera.distance);
        self.live.camera.target = self.live.camera.target - picture.right * (dx * step) + picture.up * (dy * step);
    }

    /// A left drag in empty space: orbit round the focus point, or pan with Shift.
    fn look_by(&mut self, input: &EditorInput, dx: f32, dy: f32) {
        if input.shift {
            self.pan_by(dx, dy);
        } else {
            self.orbit_by(dx, dy);
        }
    }

    /// True while an orbit, pan, or empty-space drag is under way.
    pub(super) fn pointer_drag(&self) -> bool {
        matches!(self.live.drag, Drag::Orbit | Drag::Pan | Drag::Look)
    }

    /// A press on the selection panel. Two presses on one row that names
    /// something open it.
    fn press_bill(&mut self, content: Rect, x: f32, y: f32) -> Result<(), String> {
        let Some(row) = self.bill_row_at(content, y) else {
            self.live.click = None;
            return Ok(());
        };
        self.press_bill_row(row, x)
    }

    pub(super) fn press_bill_row(&mut self, row: usize, x: f32) -> Result<(), String> {
        if let Some(act) = self.bill().get(row).and_then(|line| line.act.clone()) {
            self.live.click = None;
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
        if self.bill().get(row).is_some_and(|line| line.button || (!self.workspace.docked() && line.opens.is_some())) {
            self.live.click = None;
            return self.open_row(row);
        }
        if !self.workspace.docked() {
            return Ok(());
        }
        let now = self.live.now_ms;
        let double = self
            .live
            .click
            .is_some_and(|(at, last)| last == row && now.saturating_sub(at) <= DOUBLE_CLICK_MS);
        if double {
            self.live.click = None;
            return self.open_row(row);
        }
        self.live.click = Some((now, row));
        Ok(())
    }

    /// Rows of the bill that fit in `content`.
    fn bill_capacity(&self, content: Rect) -> usize {
        let note = if self.live.note.is_empty() { 0.0 } else { ROW_H };
        let bottom = content.y + content.h - note;
        let mut rows = 0;
        let mut top = content.y + PANEL_TOP;
        while top + ROW_H <= bottom {
            rows += 1;
            top += ROW_H;
        }
        rows
    }

    /// The first bill row on screen, after the wheel.
    fn bill_first(&self, content: Rect, total: usize) -> usize {
        self.live
            .scroll
            .min(total.saturating_sub(self.bill_capacity(content)))
    }

    fn bill_row_at(&self, content: Rect, y: f32) -> Option<usize> {
        let total = self.bill().len();
        let first = self.bill_first(content, total);
        let mut top = content.y + PANEL_TOP;
        for row in first..total.min(first + self.bill_capacity(content)) {
            if y >= top && y < top + ROW_H {
                return Some(row);
            }
            top += ROW_H;
        }
        None
    }

    /// A wheel notch moves the bill one row. Positive scrolls up.
    fn scroll_bill(&mut self, content: Rect, wheel: f32) {
        let most = self.bill().len().saturating_sub(self.bill_capacity(content));
        let scroll = &mut self.live.scroll;
        *scroll = if wheel > 0.0 {
            scroll.saturating_sub(1)
        } else {
            (*scroll + 1).min(most)
        };
    }

    fn press_tool(&mut self, id: &str) -> Result<(), String> {
        match id {
            "move" => self.live.gizmos.set_mode(Mode::Translate),
            "rotate" => self.live.gizmos.set_mode(Mode::Rotate),
            "scale" => self.live.gizmos.set_mode(Mode::Scale),
            "sun" => self.select_sun()?,
            "meshes" => self.open_mesh_drawer(true)?,
            other => self.run(other)?,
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

    /// Paint the dock and the gizmo strokes, or the full-screen mesh view.
    #[must_use]
    pub fn paint(&mut self) -> EditorPaint {
        self.sync_gizmos();
        self.refresh_viewer();
        if self.viewer.is_some() {
            let window = view_rect(self.viewport);
            let (rects, strokes) = self.paint_viewer(window);
            return EditorPaint { rects: reorder(rects), strokes, viewport: window };
        }
        if !self.workspace.docked() {
            self.update_matches();
            return self.paint_workspace();
        }
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let mut rects = Vec::new();
        let mut over = Vec::new();
        let mut viewport = Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        for leaf in &placed.leaves {
            if leaf.leaf != Leaf::Viewport {
                fill(&mut rects, leaf.content, PANEL);
            }
            fill(&mut rects, leaf.title, TITLE);
            let title = super::leaf_title(leaf.leaf);
            let fitted = crate::checks::fit_tab(title, leaf.title.w - 8.0);
            text(
                &mut rects,
                &fitted,
                leaf.title.x + 6.0,
                leaf.title.y + 3.0,
                TEXT,
                leaf.title.w - 8.0,
            );
            match leaf.leaf {
                Leaf::Outliner => {}
                Leaf::Assets => self.assets.paint(&mut rects, leaf.content),
                Leaf::Inspector => self.paint_inspector(&mut rects, leaf.content),
                Leaf::Bottom => self.panel.paint(leaf.content, self.viewport, &mut rects, &mut over),
                Leaf::Viewport => {
                    viewport = leaf.content;
                    let mode = self.gizmo_mode();
                    for (id, label, rect) in tool_rects(leaf.title) {
                        let on = (id == "hold" && self.hold)
                            || matches!(
                                (id, mode),
                                ("move", "translate") | ("rotate", "rotate") | ("scale", "scale")
                            );
                        fill(&mut rects, rect, if on { SELECT } else { BUTTON });
                        text(&mut rects, label, rect.x + 6.0, rect.y + 1.0, TEXT, rect.w);
                    }
                    let status = self.mesh_load.status();
                    let note = status.as_deref().unwrap_or(&self.note);
                    if !note.is_empty() {
                        let strip = Rect { x: leaf.content.x, y: leaf.content.y + leaf.content.h - 18.0, w: leaf.content.w, h: 18.0 };
                        fill(&mut rects, strip, TITLE);
                        text(&mut rects, note, strip.x + 6.0, strip.y + 2.0, TEXT, strip.w - 12.0);
                    }
                }
            }
        }
        for splitter in &placed.splitters {
            fill(&mut rects, splitter.rect, SPLIT);
        }
        let overlay = self.live.gizmos.overlay();
        let mut strokes: Vec<Stroke> = overlay
            .strokes
            .into_iter()
            .filter(|stroke| {
                inside(viewport, stroke.a[0], stroke.a[1])
                    && inside(viewport, stroke.b[0], stroke.b[1])
            })
            .collect();
        strokes.extend(self.pulse_strokes(viewport));
        strokes.extend(self.indicator_strokes(viewport, &[]));
        let mut rects = reorder(rects);
        rects.extend(reorder(over));
        EditorPaint {
            rects,
            strokes,
            viewport,
        }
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

    fn paint_inspector(&self, out: &mut Vec<Paint>, content: Rect) {
        let bill = self.bill();
        let clip = content.w - 12.0;
        let value_x = content.x + 6.0 + ADVANCE * 9.0;
        let first = self.bill_first(content, bill.len());
        let shown = self.bill_capacity(content);
        let mut y = content.y + PANEL_TOP;
        let label_clip = (value_x - (content.x + 6.0) - 4.0).max(0.0);
        for line in bill.iter().skip(first).take(shown) {
            if line.button {
                let rect = Rect { x: content.x + 6.0, y: y + 1.0, w: content.w - 12.0, h: ROW_H - 2.0 };
                fill(out, rect, BUTTON);
                text(out, &format!("{}  {}", line.label, line.value), rect.x + 8.0, y + 2.0, LINK, rect.w - 16.0);
                y += ROW_H;
                continue;
            }
            text(out, &line.label, content.x + 6.0, y + 2.0, DIM, label_clip);
            let color = if line.opens.is_some() { LINK } else { TEXT };
            text(
                out,
                &line.value,
                value_x,
                y + 2.0,
                color,
                content.x + content.w - value_x - 6.0,
            );
            y += ROW_H;
        }
        if !self.live.note.is_empty() {
            let bottom = content.y + content.h - ROW_H;
            text(
                out,
                &self.live.note,
                content.x + 6.0,
                bottom + 4.0,
                [0.9, 0.5, 0.4],
                clip,
            );
        }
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
