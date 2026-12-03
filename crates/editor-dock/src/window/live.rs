//! The running window: the orbit camera, the pointer, the gizmos, and the
//! painted dock. The binary feeds [`EditorInput`] each frame and draws
//! [`EditorPaint`] over the picture.

use genos_gizmo::{Mode, Picture, Pixel, Session, Stroke, Subject};
use genos_scene::look_direction;
use genos_ui::Paint;

use crate::debug_panel::{DebugEvent, DebugWidget, Pointer as PanelPointer};
use crate::widgets::{
    fill, text, text_width, ADVANCE, BUTTON, DIM, PANEL, SCALE, SELECT, SPLIT, TEXT, TITLE,
};

use super::{dock, inside, view_rect, Editor, Leaf, Rect, SceneHandle, Vec3, HIERARCHY_ROW_H};

const INDENT: f32 = 14.0;
/// Fields a horizontal drag in the inspector changes.
const SCRUB_FIELDS: [&str; 8] = ["x", "y", "z", "half_x", "half_z", "height", "base", "size"];
/// Metres per pixel of an inspector drag.
const SCRUB_STEP: f32 = 0.01;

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
    Undo,
    Redo,
    Delete,
    Duplicate,
    Frame,
    /// Escape: drop the whole selection.
    Clear,
    Move,
    Rotate,
    Scale,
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
    Scrub {
        field: &'static str,
        start: f32,
        start_x: f32,
    },
    Hierarchy,
    Splitter {
        id: u32,
    },
}

/// Window state the headless check does not need.
pub(crate) struct Live {
    pub(crate) camera: OrbitCamera,
    gizmos: Session,
    prev: [bool; 3],
    last: [f32; 2],
    drag: Drag,
    /// The scrub value shown while the drag is open.
    scrub_value: Option<f32>,
    /// The last error a pointer action returned. The inspector shows it.
    note: String,
}

impl Live {
    pub(crate) fn new() -> Self {
        Self {
            camera: OrbitCamera::new(),
            gizmos: Session::standard(),
            prev: [false; 3],
            last: [0.0, 0.0],
            drag: Drag::None,
            scrub_value: None,
            note: String::new(),
        }
    }
}

/// Buttons on the viewport's title bar, left to right.
const TOOLS: [(&str, &str); 5] = [
    ("move", "Move"),
    ("rotate", "Rotate"),
    ("scale", "Scale"),
    ("undo", "Undo"),
    ("redo", "Redo"),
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
    pub fn adopt_scene(&mut self, scene: genos_scene::Scene) {
        self.scene = scene;
        self.rebuild();
        let alive =
            |editor: &Self, handle: SceneHandle| editor.rows.iter().any(|row| row.handle == handle);
        if self.selection.is_some_and(|handle| !alive(self, handle)) {
            self.selection = None;
            self.inspector = None;
        }
        let extra: Vec<SceneHandle> = self
            .extra
            .iter()
            .copied()
            .filter(|h| alive(self, *h))
            .collect();
        self.extra = extra;
        self.live.drag = Drag::None;
    }

    /// Open `scene` as a new document: no selection, no undo history.
    pub fn open_scene(&mut self, scene: genos_scene::Scene) {
        self.scene = scene;
        self.names.clear();
        self.selection = None;
        self.inspector = None;
        self.extra.clear();
        self.undo.clear();
        self.redo.clear();
        self.drag = None;
        self.live.drag = Drag::None;
        self.rebuild();
    }

    /// The Debug leaf's content box in window pixels, `[x, y, w, h]`. The
    /// window draws the debug pages there and sends them the pointer.
    #[must_use]
    pub fn debug_rect(&self) -> Option<[f32; 4]> {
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
        blocks: Vec<genos_ui::PanelBlock>,
        tab: Option<u32>,
        folds: Option<Vec<(u32, bool)>>,
    ) {
        self.panel.set_model(blocks, tab, folds);
    }

    /// What the Debug leaf's controls reported since the last call.
    pub fn take_debug_events(&mut self) -> Vec<DebugEvent> {
        let events = self.panel.take_events();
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

    /// Window pixel inside the hierarchy row called `name`.
    #[must_use]
    pub fn row_pixel(&self, name: &str) -> Option<[f32; 2]> {
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let leaf = placed
            .leaves
            .iter()
            .find(|item| item.leaf == Leaf::Outliner)?;
        let at = self
            .visible_rows()
            .iter()
            .position(|row| row.name == name)?;
        let line = f32::from(u16::try_from(at).ok()?);
        Some([
            leaf.content.x + 24.0,
            leaf.content.y + (line + 0.5) * HIERARCHY_ROW_H,
        ])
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

    fn picture(&self) -> Picture {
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
        for key in keys {
            match key {
                EditorKey::Undo => self.run("undo")?,
                EditorKey::Redo => self.run("redo")?,
                EditorKey::Delete => self.run("delete")?,
                EditorKey::Duplicate => self.run("duplicate")?,
                EditorKey::Frame => self.frame_camera()?,
                EditorKey::Clear => self.clear_selection(),
                EditorKey::Move => self.live.gizmos.set_mode(Mode::Translate),
                EditorKey::Rotate => self.live.gizmos.set_mode(Mode::Rotate),
                EditorKey::Scale => self.live.gizmos.set_mode(Mode::Scale),
            }
        }
        Ok(())
    }

    /// Drive an open orbit, pan, gizmo, scrub, hierarchy, or splitter drag.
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
                    let camera = &mut self.live.camera;
                    camera.yaw += dx * 0.008;
                    camera.pitch = (camera.pitch - dy * 0.008).clamp(-1.5, 1.5);
                } else {
                    self.live.drag = Drag::None;
                }
                Ok(true)
            }
            Drag::Pan => {
                if input.buttons[2] {
                    let picture = self.picture();
                    let step = picture.world_per_pixel(self.live.camera.distance);
                    self.live.camera.target = self.live.camera.target - picture.right * (dx * step)
                        + picture.up * (dy * step);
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
            Drag::Scrub {
                field,
                start,
                start_x,
            } => {
                let value = start + (x - start_x) * SCRUB_STEP;
                if released {
                    self.live.drag = Drag::None;
                    self.live.scrub_value = None;
                    if (x - start_x).abs() >= 1.0 {
                        self.set_field(field, &format!("{value}"))?;
                    }
                } else {
                    self.live.scrub_value = Some(value);
                }
                Ok(true)
            }
            Drag::Hierarchy => {
                if released {
                    self.live.drag = Drag::None;
                    if let Some(leaf) = placed
                        .leaves
                        .iter()
                        .find(|item| item.leaf == Leaf::Outliner)
                    {
                        self.hierarchy_pointer(
                            leaf.content,
                            x,
                            y,
                            false,
                            input.shift || input.ctrl,
                        )?;
                    }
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
        self.keys(&input.keys)?;
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let leaf_of = |leaf: Leaf| placed.leaves.iter().find(|item| item.leaf == leaf).copied();
        let viewport = leaf_of(Leaf::Viewport);
        let (x, y) = (input.x, input.y);
        let dx = x - self.live.last[0];
        let dy = y - self.live.last[1];
        let pressed = input.buttons[0] && !self.live.prev[0];
        let released = !input.buttons[0] && self.live.prev[0];
        let in_view = viewport.is_some_and(|leaf| inside(leaf.content, x, y));
        if in_view && input.wheel != 0.0 {
            let camera = &mut self.live.camera;
            camera.distance = (camera.distance * 0.88_f32.powf(input.wheel)).clamp(0.5, 500.0);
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
            } else if input.buttons[2] && !self.live.prev[2] && in_view {
                self.live.drag = Drag::Pan;
            }
        }
        if self.continue_drag(&placed, input, dx, dy, released)? {
            return Ok(());
        }
        if in_view && !pressed && !input.buttons[0] {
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
        let viewport = leaf_of(Leaf::Viewport);
        if let Some(bar) = placed.splitters.iter().find(|bar| inside(bar.rect, x, y)) {
            self.live.drag = Drag::Splitter { id: bar.id };
            return Ok(());
        }
        if let Some(leaf) = viewport {
            if inside(leaf.title, x, y) {
                for (id, _, rect) in tool_rects(leaf.title) {
                    if inside(rect, x, y) {
                        return self.press_tool(id);
                    }
                }
                return Ok(());
            }
            if inside(leaf.content, x, y) {
                // A shift or control click picks, even on a handle's pixels.
                if !toggle && self.live.gizmos.begin(Pixel::new(x, y)).is_ok() {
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
                let ray = self.picture().ray(Pixel::new(x, y));
                let direction = ray.direction.normalize();
                return self.apply_pick(ray.origin, direction, toggle);
            }
        }
        if let Some(leaf) = leaf_of(Leaf::Outliner) {
            if inside(leaf.content, x, y) {
                self.live.drag = Drag::Hierarchy;
                return self.hierarchy_pointer(leaf.content, x, y, true, toggle);
            }
        }
        if let Some(leaf) = leaf_of(Leaf::Inspector) {
            if inside(leaf.content, x, y) {
                if let Some(field) = self.field_at(leaf.content, y) {
                    let start = self
                        .inspector
                        .or(self.selection)
                        .and_then(|handle| self.scene.get_field(handle, field).ok())
                        .and_then(|text| text.parse::<f32>().ok());
                    if let Some(start) = start {
                        self.live.drag = Drag::Scrub {
                            field,
                            start,
                            start_x: x,
                        };
                    }
                }
            }
        }
        Ok(())
    }

    fn press_tool(&mut self, id: &str) -> Result<(), String> {
        match id {
            "move" => self.live.gizmos.set_mode(Mode::Translate),
            "rotate" => self.live.gizmos.set_mode(Mode::Rotate),
            "scale" => self.live.gizmos.set_mode(Mode::Scale),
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
        self.write_fields(list)?;
        self.sync_gizmos();
        Ok(())
    }

    /// Aim the orbit at the selection.
    fn frame_camera(&mut self) -> Result<(), String> {
        self.frame_selection()?;
        self.live.camera.target = Vec3::new(self.frame[0], self.frame[1], self.frame[2]);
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

    fn field_rows(&self) -> Vec<(&'static str, String)> {
        let Some(handle) = self.inspector.or(self.selection) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for key in super::FIELD_KEYS {
            if let Ok(text) = self.scene.get_field(handle, key) {
                out.push((key, text));
            }
        }
        out
    }

    fn field_at(&self, content: Rect, y: f32) -> Option<&'static str> {
        let mut cursor = content.y + HIERARCHY_ROW_H + 4.0;
        for (key, _) in self.field_rows() {
            if y >= cursor && y < cursor + HIERARCHY_ROW_H {
                return SCRUB_FIELDS.contains(&key).then_some(key);
            }
            cursor += HIERARCHY_ROW_H;
        }
        None
    }

    /// Paint the dock and the gizmo strokes.
    #[must_use]
    pub fn paint(&mut self) -> EditorPaint {
        self.sync_gizmos();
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
                Leaf::Outliner => self.paint_hierarchy(&mut rects, leaf.content),
                Leaf::Inspector => self.paint_inspector(&mut rects, leaf.content),
                Leaf::Bottom => self.panel.paint(leaf.content, self.viewport, &mut rects, &mut over),
                Leaf::Viewport => {
                    viewport = leaf.content;
                    let mode = self.gizmo_mode();
                    for (id, label, rect) in tool_rects(leaf.title) {
                        let on = matches!(
                            (id, mode),
                            ("move", "translate") | ("rotate", "rotate") | ("scale", "scale")
                        );
                        fill(&mut rects, rect, if on { SELECT } else { BUTTON });
                        text(&mut rects, label, rect.x + 6.0, rect.y + 1.0, TEXT, rect.w);
                    }
                }
            }
        }
        for splitter in &placed.splitters {
            fill(&mut rects, splitter.rect, SPLIT);
        }
        let overlay = self.live.gizmos.overlay();
        let strokes = overlay
            .strokes
            .into_iter()
            .filter(|stroke| {
                inside(viewport, stroke.a[0], stroke.a[1])
                    && inside(viewport, stroke.b[0], stroke.b[1])
            })
            .collect();
        let mut rects = reorder(rects);
        rects.extend(reorder(over));
        EditorPaint {
            rects,
            strokes,
            viewport,
        }
    }

    fn paint_hierarchy(&self, out: &mut Vec<Paint>, content: Rect) {
        let selected = self.selected();
        let mut y = content.y;
        for row in self.visible_rows() {
            if y + HIERARCHY_ROW_H > content.y + content.h {
                break;
            }
            let line = Rect {
                x: content.x,
                y,
                w: content.w,
                h: HIERARCHY_ROW_H,
            };
            if selected.contains(&row.handle) {
                fill(out, line, SELECT);
            }
            let mut x = content.x + 6.0;
            for _ in 0..row.depth {
                x += INDENT;
            }
            text(out, &row.name, x, y + 2.0, TEXT, content.x + content.w - x);
            y += HIERARCHY_ROW_H;
        }
    }

    fn paint_inspector(&self, out: &mut Vec<Paint>, content: Rect) {
        let mut y = content.y + 2.0;
        let clip = content.w - 12.0;
        let Some(handle) = self.inspector.or(self.selection) else {
            return;
        };
        let name = self
            .rows
            .iter()
            .find(|row| row.handle == handle)
            .map_or("", |row| row.name.as_str());
        text(out, name, content.x + 6.0, y, TEXT, clip);
        y = content.y + HIERARCHY_ROW_H + 4.0;
        let scrub = match &self.live.drag {
            Drag::Scrub { field, .. } => Some(*field),
            Drag::None
            | Drag::Gizmo(_)
            | Drag::Orbit
            | Drag::Pan
            | Drag::Hierarchy
            | Drag::Splitter { .. } => None,
        };
        for (key, value) in self.field_rows() {
            if y + HIERARCHY_ROW_H > content.y + content.h {
                break;
            }
            text(out, key, content.x + 6.0, y + 2.0, DIM, clip);
            let shown = match (scrub, self.live.scrub_value) {
                (Some(field), Some(live)) if field == key => format!("{live:.3}"),
                _ => short_number(&value),
            };
            let x = content.x + 6.0 + ADVANCE * 9.0;
            text(out, &shown, x, y + 2.0, TEXT, content.x + content.w - x);
            y += HIERARCHY_ROW_H;
        }
        if !self.live.note.is_empty() && y + HIERARCHY_ROW_H <= content.y + content.h {
            text(
                out,
                &self.live.note,
                content.x + 6.0,
                y + 4.0,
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

/// Three decimals for each number in a field's text.
fn short_number(text: &str) -> String {
    text.split_whitespace()
        .map(|part| {
            part.parse::<f32>()
                .map_or_else(|_| part.to_string(), |value| format!("{value:.3}"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}
