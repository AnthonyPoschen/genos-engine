//! The editor window: viewport, selection panel, and debug pages.
//!
//! The dock tree is [`genos_ui::dock::editor_tree`]. This crate paints the
//! leaves and owns the selection. It does not open a window and it does not
//! call Vulkan.

use std::collections::BTreeMap;

use genos_ecs::SceneHandle;
use genos_json::Value;
use genos_scene::{
    set_parent, world_point, EditError, Floor, HierarchyError, Light, LocalTransform, Parent,
    Scene, Shape, Solid, Vec3, Wall,
};
use genos_ui::dock::{self, DockNode, Leaf};
use genos_ui::Rect;

use crate::checks::{self, Command, COMMANDS, LEAF_TITLES};
use crate::debug_panel::DebugPanel;
use crate::pages::{self, DebugPage};
use crate::pick::{self, Pick};

const VIEW: [f32; 2] = [1280.0, 720.0];

/// One object in the scene: its handle, name, kind, and parent.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    handle: SceneHandle,
    parent: Option<SceneHandle>,
    depth: u32,
    name: String,
    kind: &'static str,
}

/// Selection, debug page, palette, and the framed point.
#[derive(Clone, Debug)]
struct Shot {
    selection: Option<SceneHandle>,
    debug_tab: u32,
    palette: bool,
    frame: [f32; 3],
}

mod assets_pane;
mod assets_tree;
mod camera;
mod custom;
mod finder;
mod tools;
mod workspace;
mod lamps;
mod live;
mod viewer;
mod viewer_checks;
mod viewer_load;
mod viewer_draw;
mod viewer_shade;
mod viewer_bones;
mod viewer_panels;
mod record;
mod scenes;
mod tuning;
mod selection;

pub use live::{EditorInput, EditorKey, EditorPaint, OrbitCamera};
use record::Entry;
pub use record::Author;
pub use selection::{AssetKind, Open};
pub use viewer::{AdsView, MeshSource, ViewChannel, ViewerState};
pub use viewer_shade::PreviewMaterial;

/// The editor window.
pub struct Editor {
    finder: finder::Finder,
    tools: tools::Tools,
    workspace: workspace::Workspace,
    custom: custom::Custom,
    root: DockNode,
    scene: Scene,
    rows: Vec<Row>,
    selection: Option<SceneHandle>,
    debug_tab: u32,
    palette: bool,
    frame: [f32; 3],
    viewport: [f32; 2],
    stale_rejects: u32,
    shot: Option<Shot>,
    pages: Vec<DebugPage>,
    /// The Debug leaf's controls.
    panel: DebugPanel,
    /// Object names, keyed by handle index and generation.
    names: BTreeMap<(u32, u32), String>,
    /// Handles added with shift. The primary handle stays in `selection`.
    extra: Vec<SceneHandle>,
    /// The change record: every change with its author, oldest first.
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    /// While set, an agent's edits wait: the viewed scene's in `held`, the others' in the agent tools.
    hold: bool,
    /// The newest scene an agent handed over during a hold, its name, and how many arrived.
    held: Option<(String, Scene, u32)>,
    /// Unviewed scenes with an agent edit the tools are keeping back.
    held_elsewhere: u32,
    /// One line about the agent's last edit, shown under the viewport.
    note: String,
    /// Objects an agent just changed, with the frames left to mark them.
    pulse: Vec<(SceneHandle, u8)>,
    /// The open scenes the scene dropdown lists, by the value each one is picked with.
    picker: Vec<(f64, String)>,
    /// Scenes open but not viewed, each with its own undo and tuning.
    docs: Vec<scenes::Doc>,
    /// Tuning sessions an agent or a person has open.
    tuning: Vec<tuning::Session>,
    /// The session the change being written belongs to.
    tuning_tag: Option<String>,
    /// Who is changing the scene now: a person's pointer, or `drive`.
    author: Author,
    /// The batch the next agent change joins. One `drive` call is one batch.
    batch: u64,
    /// The id of the next recorded change.
    next_change: u64,
    /// When set, a viewport click uses this ray instead of the camera.
    aim: Option<(Vec3, Vec3)>,
    last_pick: Pick,
    /// The running window's camera, gizmos, and pointer drag.
    live: live::Live,
    /// The open scene's name, for the selection panel.
    scene_name: String,
    /// What double clicks asked to open and the editor could not.
    opens: Vec<Open>,
    /// Where open mesh documents are read, once the program says.
    mesh_source: Option<viewer::MeshSource>,
    /// The mesh viewer, when open.
    viewer: Option<viewer::Viewer>,
    mesh_load: viewer_load::MeshLoad,
    mesh_checks: viewer_checks::Checks,
    /// A document the viewer opens on as soon as it exists.
    viewer_waits: Option<String>,
    /// The view settings that came with a waiting `open_viewer`, applied when it opens.
    viewer_wait_view: Option<genos_json::Value>,
    /// The scene camera and selection as they were when the full-screen view opened.
    viewer_restore: Option<viewer::ViewerRestore>,
    /// The docked Assets panel state.
    assets: assets_pane::AssetsPane,
    /// True when a hardware GPU renders the mesh viewer instead of the CPU pass.
    viewer_gpu: bool,
}

impl Editor {
    /// An empty floor and the dock. The debug pages are the menu table.
    #[must_use]
    pub fn new() -> Self {
        let scene = Scene::empty(floor());
        let mut editor = Self {
            finder: finder::Finder::default(),
            tools: tools::Tools::default(),
            workspace: workspace::Workspace::default(),
            custom: custom::Custom::default(),
            root: dock::editor_tree(),
            scene,
            rows: Vec::new(),
            selection: None,
            debug_tab: 0,
            palette: false,
            frame: [0.0, 0.0, 0.0],
            viewport: VIEW,
            stale_rejects: 0,
            shot: None,
            pages: pages::debug_pages(),
            panel: DebugPanel::default(),
            names: BTreeMap::new(),
            extra: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            hold: false,
            held: None,
            held_elsewhere: 0,
            note: String::new(),
            pulse: Vec::new(),
            picker: Vec::new(),
            docs: Vec::new(),
            tuning: Vec::new(),
            tuning_tag: None,
            author: Author::You,
            batch: 0,
            next_change: 1,
            aim: None,
            last_pick: Pick {
                handle: None,
                distance: None,
                tested: 0,
            },
            live: live::Live::new(),
            scene_name: String::new(),
            opens: Vec::new(),
            mesh_source: None,
            viewer: None,
            mesh_load: viewer_load::MeshLoad::default(),
            mesh_checks: viewer_checks::Checks::default(),
            viewer_waits: None,
            viewer_wait_view: None,
            viewer_restore: None,
            assets: assets_pane::AssetsPane::new(),
            viewer_gpu: false,
        };
        editor.rebuild();
        editor
    }

    /// Replace the open scene with a floor, a wall, a child solid, and a light.
    pub fn open_demo(&mut self) {
        let wall = Wall {
            position: Vec3::new(2.0, 0.0, 0.0),
            half_x: 0.2,
            half_z: 2.0,
            height: 3.0,
            base: 0.0,
            color: [0.8, 0.8, 0.8],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        };
        let solid = Solid {
            shape: Shape::Square,
            position: Vec3::new(0.0, 0.0, 1.0),
            size: 1.0,
            height: 1.0,
            color: [0.2, 0.6, 0.3],
            absorption: 0.0,
            reflectance: -1.0,
            color_mix: -1.0,
        };
        let light = Light {
            position: Vec3::new(0.0, 2.0, 0.0),
            color: [1.0, 0.9, 0.7],
            direction: Vec3::ZERO,
        };
        self.scene = Scene::from_lists(floor(), vec![wall], vec![solid], vec![light]);
        if let (Some(parent), Some(child)) = (self.scene.wall_handle(0), self.scene.solid_handle(0))
        {
            let _ = set_parent(&mut self.scene, child, parent);
        }
        self.names.clear();
        self.extra.clear();
        self.undo.clear();
        self.tuning.clear();
        self.tools = tools::Tools::default();
        self.workspace.reset();
        self.redo.clear();
        self.rebuild();
        let handle = self.scene.floor_handle();
        let _ = self.select(handle);
        self.remember();
    }

    /// JSON the agent reads: leaves, selection, bill, frame, debug rows.
    #[must_use]
    pub fn inspect(&self) -> String {
        let leaves = leaf_values(&self.window_layout());
        let rows = self.row_values();
        let page = self.pages.get(usize::try_from(self.debug_tab).unwrap_or(0));
        let debug_rows: Vec<Value> = page.map_or_default(|page| {
            page.rows
                .iter()
                .map(|row| genos_json::string(row.setting.clone()))
                .collect()
        });
        let ratios = {
            let mut pairs = Vec::new();
            dock::collect_ratios(&self.root, &mut pairs);
            pairs
                .into_iter()
                .map(|(id, ratio)| {
                    genos_json::object([
                        ("id", genos_json::int(i64::from(id))),
                        ("ratio", genos_json::float(f64::from(ratio))),
                    ])
                })
                .collect::<Vec<_>>()
        };
        let value = genos_json::object([
            ("leaves", genos_json::array(leaves)),
            ("workspace", self.workspace_json()),
            ("rows", genos_json::array(rows)),
            ("selection", handle_json(self.selection)),
            (
                "selection_kind",
                genos_json::string(self.kind_of(self.selection).unwrap_or("")),
            ),
            (
                "frame",
                genos_json::array(vec![
                    genos_json::float(f64::from(self.frame[0])),
                    genos_json::float(f64::from(self.frame[1])),
                    genos_json::float(f64::from(self.frame[2])),
                ]),
            ),
            (
                "debug_tab",
                genos_json::string(page.map_or_default(|page| page.title.clone())),
            ),
            ("debug_rows", genos_json::array(debug_rows)),
            ("palette", genos_json::bool(self.palette)),
            ("commands", command_json()),
            ("ratios", genos_json::array(ratios)),
            ("stale_rejects", genos_json::int(i64::from(self.stale_rejects))),
            ("changes", self.changes_json()),
            ("scenes", self.scenes_json()),
            ("hold", genos_json::bool(self.hold)),
            ("note", genos_json::string(self.note.clone())),
            ("pulse", genos_json::int(i64::try_from(self.pulse.len()).unwrap_or(i64::MAX))),
            (
                "held",
                genos_json::int(self.held.as_ref().map_or(0, |held| i64::from(held.2)).saturating_add(i64::from(self.held_elsewhere))),
            ),
            ("tuning", self.tuning_json()),
            ("camera", self.camera_json()),
            ("sun", self.sun_json()),
            ("viewer", self.viewer_json()),
            (
                "undo_len",
                genos_json::int(i64::try_from(self.undo.len()).unwrap_or(0)),
            ),
            (
                "redo_len",
                genos_json::int(i64::try_from(self.redo.len()).unwrap_or(0)),
            ),
            (
                "cycle_rejects",
                genos_json::int(i64::from(self.scene.cycle_rejects)),
            ),
            ("fields", genos_json::array(self.field_json())),
            ("bill", genos_json::array(self.bill_json())),
            (
                "selected_asset",
                self.assets
                    .selected_path()
                    .map_or(Value::Null, genos_json::string),
            ),
            (
                "asset_count",
                genos_json::int(i64::try_from(self.assets.asset_count()).unwrap_or(0)),
            ),
            ("assets", self.assets.summary()),
            ("pick", pick_json(&self.last_pick)),
            (
                "x_bits",
                genos_json::int(i64::from(self.translation_bits().0)),
            ),
            (
                "review",
                genos_json::string(
                    "Select an object. The selection panel lists its bill of materials. Frame selection writes its world position.",
                ),
            ),
        ]);
        genos_json::encode(&value)
    }

    /// Apply one JSON command.
    ///
    /// # Errors
    ///
    /// The object is not a known command, or the handle is not in the scene.
    pub fn drive(&mut self, text: &str) -> Result<(), String> {
        let value = genos_json::parse(text)?;
        let action = value
            .get("do")
            .and_then(Value::as_str)
            .ok_or("drive needs a do string")?;
        // A scripted pointer stands in for a person's. Everything else is an agent's.
        let author = if action == "pointer" { Author::You } else { Author::Agent };
        self.batch = self.batch.saturating_add(1);
        self.as_author(author, |editor| editor.drive_action(action, &value))
    }

    fn as_author<T>(&mut self, author: Author, edit: impl FnOnce(&mut Self) -> T) -> T {
        let caller = std::mem::replace(&mut self.author, author);
        let result = edit(self);
        self.author = caller;
        result
    }

    fn drive_action(&mut self, action: &str, value: &Value) -> Result<(), String> {
        // An edit that names another open scene lands there, and the view stays put.
        if let Some(scene) = value.get("scene").and_then(Value::as_str) {
            if scene != self.scene_name
                && matches!(
                    action,
                    "set_field" | "rename" | "reparent" | "tune_open" | "tune_set" | "tune_lock" | "tune_discard"
                )
            {
                return self.edit_in(scene, |editor| editor.drive_action(action, value));
            }
        }
        match action {
            "ui" => {
                let mut args = value.clone();
                if let Value::Object(pairs) = &mut args {
                    pairs.retain(|(key, _)| key != "do");
                }
                self.ui_call(&args)?;
            }
            "find" | "ask" | "tool" | "preview" | "workspace" => {
                self.drive_workspace(action, value)?;
            }
            "scene_view" => {
                let name = value.get("name").and_then(Value::as_str).ok_or("scene_view needs name")?;
                self.view_scene(name)?;
            }
            "open_demo" => self.open_demo(),
            "select" => self.drive_select(value)?,
            "select_name" => self.drive_select_name(value)?,
            "select_asset" => {
                let path = value
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or("select_asset needs path")?;
                self.select_asset_path(path)?;
            }
            "refresh_assets" => {
                self.assets.refresh();
                self.workspace.dirty = true;
            }
            "asset_tree" => {
                let mut args = value.clone();
                if let Value::Object(pairs) = &mut args {
                    pairs.retain(|(key, _)| key != "do");
                }
                self.asset_tree_call(&args)?;
            }
            "gizmo" => {
                let mode = value
                    .get("mode")
                    .and_then(Value::as_str)
                    .ok_or("gizmo needs mode")?;
                if !self.workspace.docked() {
                    self.show_surface("move")?;
                }
                self.set_gizmo_mode(mode)?;
            }
            "command" => {
                let id = value
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("command needs id")?;
                self.run(id)?;
            }
            "pointer" => self.drive_pointer(value)?,
            "set_field" | "rename" | "reparent" | "pick" | "aim" => {
                self.drive_edit(action, value)?;
            }
            "tune_open" | "tune_set" | "tune_lock" | "tune_discard" => self.drive_tune(action, value)?,
            "ratio" => self.drive_ratio(value)?,
            "focus" => self.focus_selection()?,
            "select_sun" => self.select_sun()?,
            "camera" => self.drive_camera(value)?,
            "open" => {
                let label = value
                    .get("label")
                    .and_then(Value::as_str)
                    .ok_or("open needs label")?;
                self.open_label(label)?;
            }
            "viewport" => {
                let w = value
                    .get("w")
                    .and_then(Value::as_f64)
                    .ok_or("viewport needs w")?;
                let h = value
                    .get("h")
                    .and_then(Value::as_f64)
                    .ok_or("viewport needs h")?;
                self.viewport = [px(w)?, px(h)?];
            }
            other => {
                return self
                    .drive_viewer(other, value)
                    .unwrap_or_else(|| Err(format!("unknown drive {other}")));
            }
        }
        Ok(())
    }

    fn drive_select(&mut self, value: &Value) -> Result<(), String> {
        if value.get("kind").is_some() || value.get("id").is_some() || value.get("name").is_some() {
            return self.select_described(value);
        }
        let index = value
            .get("index")
            .and_then(Value::as_i64)
            .ok_or("select needs index, or kind and id or name")?;
        let generation = value
            .get("generation")
            .and_then(Value::as_i64)
            .ok_or("select needs generation, or kind and id or name")?;
        let index = u32::try_from(index).map_err(|_| "select index is not a handle")?;
        let generation =
            u32::try_from(generation).map_err(|_| "select generation is not a handle")?;
        let Some(handle) = SceneHandle::new(index, generation) else {
            self.stale_rejects = self.stale_rejects.saturating_add(1);
            return Err("scene handle is stale".into());
        };
        self.select(handle)
    }

    /// Select by `kind` and `id` (`index:generation`) or `name`.
    fn select_described(&mut self, value: &Value) -> Result<(), String> {
        let kind = value
            .get("kind")
            .and_then(Value::as_str)
            .ok_or("select needs kind, and id or name")?;
        let handle = if let Some(id) = value.get("id").and_then(Value::as_str) {
            handle_from_id(id)?
        } else if let Some(name) = value.get("name").and_then(Value::as_str) {
            self.row_named(name)?
        } else {
            return Err("select needs id or name".into());
        };
        if !self.rows.iter().any(|row| row.handle == handle) {
            self.stale_rejects = self.stale_rejects.saturating_add(1);
            return Err("scene handle is stale".into());
        }
        let got = self.kind_of(Some(handle)).unwrap_or("");
        if got != kind {
            let who = value
                .get("name")
                .and_then(Value::as_str)
                .or_else(|| value.get("id").and_then(Value::as_str))
                .unwrap_or("that object");
            return Err(format!("{who} is a {got}, not a {kind}"));
        }
        self.select(handle)
    }

    /// What a live MCP `select` replies: the object and whether it has an Open mesh button.
    #[must_use]
    pub fn select_json(&self) -> Value {
        let handle = self.selection;
        let row = handle.and_then(|handle| self.rows.iter().find(|row| row.handle == handle));
        let id = handle.map_or(Value::Null, |handle| {
            genos_json::string(format!("{}:{}", handle.index(), handle.generation()))
        });
        genos_json::object([
            ("id", id),
            ("name", genos_json::string(row.map_or("", |row| row.name.as_str()))),
            ("kind", genos_json::string(row.map_or("", |row| row.kind))),
            (
                "open_mesh",
                genos_json::bool(self.bill().iter().any(|line| line.button && line.label.trim() == "Open mesh")),
            ),
        ])
    }

    fn drive_select_name(&mut self, value: &Value) -> Result<(), String> {
        let name = value
            .get("name")
            .and_then(Value::as_str)
            .ok_or("select_name needs name")?;
        let handle = self
            .rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.handle)
            .ok_or_else(|| format!("no row named {name}"))?;
        self.select(handle)
    }

    fn drive_pointer(&mut self, value: &Value) -> Result<(), String> {
        let x = value
            .get("x")
            .and_then(Value::as_f64)
            .ok_or("pointer needs x")?;
        let y = value
            .get("y")
            .and_then(Value::as_f64)
            .ok_or("pointer needs y")?;
        let down = value.get("down").and_then(Value::as_bool).unwrap_or(false);
        let shift = value.get("shift").and_then(Value::as_bool).unwrap_or(false);
        if !self.workspace.docked() {
            return self.input(&EditorInput {
                x: px(x)?,
                y: px(y)?,
                buttons: [down, false, false],
                shift,
                now_ms: self.live.now_ms,
                ..EditorInput::default()
            });
        }
        self.pointer(px(x)?, px(y)?, down, shift)
    }

    fn drive_ratio(&mut self, value: &Value) -> Result<(), String> {
        let id = value
            .get("id")
            .and_then(Value::as_i64)
            .ok_or("ratio needs id")?;
        let ratio = value
            .get("ratio")
            .and_then(Value::as_f64)
            .ok_or("ratio needs ratio")?;
        let id = u32::try_from(id).map_err(|_| "ratio id is not a split")?;
        if !dock::set_ratio(&mut self.root, id, px(ratio)?) {
            return Err(format!("no split {id}"));
        }
        Ok(())
    }

    /// Run one command by id.
    ///
    /// # Errors
    ///
    /// `id` is not in the command list, or the selection has no parent.
    pub fn run(&mut self, id: &str) -> Result<(), String> {
        if self.tools.active() && matches!(id, "undo" | "redo" | "undo_agent" | "duplicate" | "delete") {
            return Err("keep or discard the tool preview first".into());
        }
        match id {
            "find" | "ask" | "inspect" | "settings" | "viewport" | "dock" => self.show_surface(id)?,
            "open_demo" => self.open_demo(),
            "frame_selection" => self.frame_selection()?,
            "focus_selection" => self.focus_selection()?,
            "select_sun" => self.select_sun()?,
            "select_parent" => self.select_parent()?,
            "palette" => self.palette = !self.palette,
            "debug_next" => {
                if let Some(id) = self.panel.next_tab() {
                    self.set_debug_tab(id);
                } else {
                    let count = u32::try_from(self.pages.len()).unwrap_or(1).max(1);
                    self.debug_tab = self.debug_tab.saturating_add(1) % count;
                }
            }
            "restore" => self.restore(),
            "undo" => self.human_edit(|editor| editor.undo_by(editor.author))?,
            "undo_agent" => self.human_edit(|editor| editor.undo_by(Author::Agent))?,
            "hold" => self.set_hold(!self.hold),
            "redo" => self.human_edit(|editor| editor.redo_by(editor.author))?,
            "duplicate" => self.duplicate()?,
            "delete" => self.delete()?,
            other => return Err(format!("unknown command {other}")),
        }
        Ok(())
    }

    /// Remember the selection, the page, and the frame.
    pub fn remember(&mut self) {
        self.shot = Some(Shot {
            selection: self.selection,
            debug_tab: self.debug_tab,
            palette: self.palette,
            frame: self.frame,
        });
    }

    /// Put back the last [`Self::remember`] shot. A missing shot clears the selection.
    pub fn restore(&mut self) {
        let Some(shot) = self.shot.clone() else {
            self.selection = None;
            self.frame = [0.0, 0.0, 0.0];
            return;
        };
        self.selection = shot.selection;
        self.debug_tab = shot.debug_tab;
        self.palette = shot.palette;
        self.frame = shot.frame;
    }

    /// Point the frame at the selection's world position.
    ///
    /// # Errors
    ///
    /// Nothing is selected, or the handle is not in the scene.
    pub fn frame_selection(&mut self) -> Result<(), String> {
        let handle = self.selection.ok_or("nothing selected")?;
        let model = self
            .scene
            .models()
            .find(|(item, _)| *item == handle)
            .map(|(_, model)| model.center);
        self.frame = self
            .world_of(handle)
            .or(model)
            .ok_or("scene handle is stale")?;
        Ok(())
    }

    /// Select `handle` and frame it.
    ///
    /// # Errors
    ///
    /// The handle is not a live object in the open scene.
    pub fn select(&mut self, handle: SceneHandle) -> Result<(), String> {
        if self.workspace.drafting() {
            return Err("finish the request before changing selection".into());
        }
        if self.tools.active() && self.selection != Some(handle) {
            return Err("keep or discard the tool preview first".into());
        }
        if self.rows.iter().all(|row| row.handle != handle) {
            self.stale_rejects = self.stale_rejects.saturating_add(1);
            return Err("scene handle is stale".into());
        }
        self.selection = Some(handle);
        self.assets.clear_selection();
        self.extra.clear();
        self.live.reset_panel();
        if let Some(point) = self.world_of(handle) {
            self.frame = point;
        }
        self.open_sun_tuning(handle);
        Ok(())
    }

    /// The open scene's name, which the selection panel shows.
    ///
    /// Once more than one scene is open the editor owns the names, and this does nothing.
    pub fn set_scene_name(&mut self, name: &str) {
        if self.docs.is_empty() && self.scene_name != name {
            name.clone_into(&mut self.scene_name);
        }
    }

    /// The debug page titles, for the tab check.
    #[must_use]
    pub fn page_titles(&self) -> Vec<String> {
        self.pages.iter().map(|page| page.title.clone()).collect()
    }

    /// Setting keys on every debug page, in table order.
    #[must_use]
    pub fn debug_settings(&self) -> Vec<String> {
        pages::setting_keys(&self.pages)
    }

    /// Content width of each leaf at `viewport`.
    #[must_use]
    pub fn leaf_widths(&self, viewport: [f32; 2]) -> Vec<(String, f32)> {
        let placed = dock::layout(&self.root, view_rect(viewport));
        placed
            .leaves
            .iter()
            .map(|leaf| (leaf_title(leaf.leaf).to_string(), leaf.content.w))
            .collect()
    }

    /// Fail when a tab would wrap inside a word at `viewport`.
    ///
    /// # Errors
    ///
    /// A fitted title breaks a word or grows a second line.
    pub fn check_tabs(&self, viewport: [f32; 2]) -> Result<(), String> {
        let placed = dock::layout(&self.root, view_rect(viewport));
        for leaf in &placed.leaves {
            let title = leaf_title(leaf.leaf);
            let fitted = checks::fit_tab(title, leaf.title.w);
            if !checks::tab_keeps_words(title, &fitted) {
                return Err(format!("tab {title} wraps at width {}", leaf.title.w));
            }
            if leaf.leaf == Leaf::Bottom {
                self.check_debug_tabs(leaf.content.w)?;
            }
        }
        Ok(())
    }

    fn check_debug_tabs(&self, width: f32) -> Result<(), String> {
        let mut slots = 0.0_f32;
        for _ in &self.pages {
            slots += 1.0;
        }
        let slot = if slots == 0.0 { width } else { width / slots };
        for page in &self.pages {
            let fitted = checks::fit_tab(&page.title, slot);
            if !checks::tab_keeps_words(&page.title, &fitted) {
                return Err(format!("debug tab {} wraps", page.title));
            }
        }
        Ok(())
    }

    fn select_parent(&mut self) -> Result<(), String> {
        let handle = self.selection.ok_or("nothing selected")?;
        let parent = self
            .rows
            .iter()
            .find(|row| row.handle == handle)
            .and_then(|row| row.parent)
            .ok_or("selection has no parent")?;
        self.select(parent)
    }

    fn pointer(&mut self, x: f32, y: f32, down: bool, shift: bool) -> Result<(), String> {
        let placed = self.window_layout();
        if let Some(leaf) = placed
            .leaves
            .iter()
            .find(|leaf| leaf.leaf == Leaf::Viewport)
        {
            if inside(leaf.content, x, y) && down {
                let (origin, direction) = match self.aim {
                    Some(ray) => ray,
                    None => camera_ray(leaf.content, x, y, self.frame)?,
                };
                return self.apply_pick(origin, direction, shift);
            }
        }
        Ok(())
    }

    fn rebuild(&mut self) {
        self.workspace.dirty = true;
        let mut flat = Vec::new();
        let floor = self.scene.floor_handle();
        let floor_name = self.name_of(floor, "floor", 0);
        flat.push(entry(&self.scene, floor, &floor_name, "floor"));
        for index in 0..self.scene.wall_len() {
            if let Some(handle) = self.scene.wall_handle(index) {
                let name = self.name_of(handle, "wall", index);
                flat.push(entry(&self.scene, handle, &name, "wall"));
            }
        }
        for index in 0..self.scene.solid_len() {
            if let Some(handle) = self.scene.solid_handle(index) {
                let name = self.name_of(handle, "solid", index);
                flat.push(entry(&self.scene, handle, &name, "solid"));
            }
        }
        for index in 0..self.scene.light_len() {
            if let Some(handle) = self.scene.light_handle(index) {
                let name = self.name_of(handle, "light", index);
                flat.push(entry(&self.scene, handle, &name, "light"));
            }
        }
        let models: Vec<(SceneHandle, String)> = self
            .scene
            .models()
            .map(|(handle, model)| (handle, model.name.clone()))
            .collect();
        for (index, (handle, label)) in models.into_iter().enumerate() {
            if !label.is_empty() {
                self.names
                    .entry((handle.index(), handle.generation()))
                    .or_insert(label);
            }
            let name = self.name_of(handle, "model", index);
            flat.push(entry(&self.scene, handle, &name, "model"));
        }
        // Group once so thousands of siblings do not each scan the entire scene.
        let mut children = BTreeMap::<_, Vec<Row>>::new();
        for row in flat {
            children.entry(row.parent).or_default().push(row);
        }
        self.rows.clear();
        walk(&mut children, None, 0, &mut self.rows);
    }

    fn world_of(&self, handle: SceneHandle) -> Option<[f32; 3]> {
        let local = local_position(&self.scene, handle)?;
        let point = world_point(&self.scene, handle, local);
        Some([point.x, point.y, point.z])
    }

    fn kind_of(&self, handle: Option<SceneHandle>) -> Option<&str> {
        let handle = handle?;
        self.rows
            .iter()
            .find(|row| row.handle == handle)
            .map(|row| row.kind)
    }

    fn name_of(&mut self, handle: SceneHandle, kind: &str, index: usize) -> String {
        let key = (handle.index(), handle.generation());
        if let Some(name) = self.names.get(&key) {
            return name.clone();
        }
        let name = match kind {
            "floor" => "Floor".to_string(),
            "wall" => format!("Wall {}", index + 1),
            "solid" => format!("Solid {}", index + 1),
            "light" => format!("Light {}", index + 1),
            "model" => format!("Model {}", index + 1),
            _ => format!("Object {}", index + 1),
        };
        self.names.insert(key, name.clone());
        name
    }

    fn row_named(&self, name: &str) -> Result<SceneHandle, String> {
        self.rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.handle)
            .ok_or_else(|| format!("no row named {name}"))
    }

    fn selected(&self) -> Vec<SceneHandle> {
        let mut list = Vec::new();
        if let Some(handle) = self.selection {
            list.push(handle);
        }
        for handle in &self.extra {
            if !list.contains(handle) {
                list.push(*handle);
            }
        }
        list
    }

    /// Drop the selection.
    fn clear_selection(&mut self) {
        self.selection = None;
        self.extra.clear();
        if !self.workspace.docked() {
            self.assets.clear_selection();
            self.workspace.reset_selection();
        }
    }

    /// A shift or control click: a selected object leaves the group, and an
    /// unselected one joins it. The next in the group becomes the primary
    /// when the primary leaves.
    fn select_toggle(&mut self, handle: SceneHandle) -> Result<(), String> {
        if self.rows.iter().all(|row| row.handle != handle) {
            self.stale_rejects = self.stale_rejects.saturating_add(1);
            return Err("scene handle is stale".into());
        }
        if self.extra.contains(&handle) {
            self.extra.retain(|other| *other != handle);
        } else if self.selection == Some(handle) {
            if self.extra.is_empty() {
                self.clear_selection();
            } else {
                let next = self.extra.remove(0);
                self.selection = Some(next);
            }
        } else {
            return self.select_add(handle);
        }
        Ok(())
    }

    fn select_add(&mut self, handle: SceneHandle) -> Result<(), String> {
        if self.rows.iter().all(|row| row.handle != handle) {
            self.stale_rejects = self.stale_rejects.saturating_add(1);
            return Err("scene handle is stale".into());
        }
        if self.selection.is_none() {
            return self.select(handle);
        }
        if self.selection != Some(handle) && !self.extra.contains(&handle) {
            self.extra.push(handle);
        }
        Ok(())
    }

    fn translation_bits(&self) -> (u32, u32, u32) {
        let Some(handle) = self.selection else {
            return (0, 0, 0);
        };
        let pose = self.scene.local_transform(handle);
        (
            pose.translation.x.to_bits(),
            pose.translation.y.to_bits(),
            pose.translation.z.to_bits(),
        )
    }

    fn field_json(&self) -> Vec<Value> {
        let Some(handle) = self.selection else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for key in FIELD_KEYS {
            let Ok(text) = self.scene.get_field(handle, key) else {
                continue;
            };
            let mixed = self.selected().iter().any(|other| {
                *other != handle
                    && self
                        .scene
                        .get_field(*other, key)
                        .is_ok_and(|value| value != text)
            });
            let shown = if mixed { "mixed".to_string() } else { text };
            out.push(genos_json::object([
                ("key", genos_json::string(key)),
                ("value", genos_json::string(shown)),
            ]));
        }
        out
    }

    fn row_values(&self) -> Vec<Value> {
        self.rows
            .iter()
            .map(|row| {
                genos_json::object([
                    ("name", genos_json::string(row.name.clone())),
                    ("kind", genos_json::string(row.kind)),
                    ("index", genos_json::int(i64::from(row.handle.index()))),
                    (
                        "generation",
                        genos_json::int(i64::from(row.handle.generation())),
                    ),
                    ("depth", genos_json::int(i64::from(row.depth))),
                ])
            })
            .collect()
    }

    fn drive_edit(&mut self, action: &str, value: &Value) -> Result<(), String> {
        match action {
            "set_field" => {
                let field = value
                    .get("field")
                    .and_then(Value::as_str)
                    .ok_or("set_field needs field")?;
                let text = field_text(value)?;
                self.set_field(field, &text)?;
            }
            "rename" => {
                let name = value
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or("rename needs name")?;
                self.rename(name)?;
            }
            "reparent" => {
                let child = value
                    .get("child")
                    .and_then(Value::as_str)
                    .ok_or("reparent needs child")?;
                let parent = value
                    .get("parent")
                    .and_then(Value::as_str)
                    .ok_or("reparent needs parent")?;
                let child = self.row_named(child)?;
                let parent = self.row_named(parent)?;
                self.reparent(child, parent)?;
            }
            "pick" => {
                let origin = vec3_of(value, "x", "y", "z")?;
                let direction = vec3_of(value, "dx", "dy", "dz")?;
                self.apply_pick(origin, direction, false)?;
            }
            "aim" => {
                let origin = vec3_of(value, "x", "y", "z")?;
                let direction = vec3_of(value, "dx", "dy", "dz")?;
                self.aim = Some((origin, direction));
            }
            _ => return Err(format!("unknown drive {action}")),
        }
        Ok(())
    }

    fn set_field(&mut self, field: &str, value: &str) -> Result<(), String> {
        let handles = self.selected();
        if handles.is_empty() {
            return Err("nothing selected".into());
        }
        let list = handles
            .into_iter()
            .map(|handle| (handle, field.to_string(), value.to_string()))
            .collect();
        self.write_fields(list)
    }

    /// Write each `(handle, field, value)` and push one undo step.
    fn write_fields(&mut self, list: Vec<(SceneHandle, String, String)>) -> Result<(), String> {
        let list = self.expand_sun_clock(list);
        for (handle, field, _) in &list {
            self.check_tool_edit(*handle, field)?;
        }
        let first = list.first().map_or_else(String::new, |item| item.1.clone());
        let writes = self.change_fields(list)?;
        if writes.is_empty() {
            return Err(format!("field {first} was not written"));
        }
        self.push_step(Step::Fields(writes));
        self.rebuild();
        Ok(())
    }

    fn change_fields(&mut self, list: Vec<(SceneHandle, String, String)>) -> Result<Vec<FieldWrite>, String> {
        let mut writes = Vec::new();
        for (handle, field, value) in list {
            let before = match field_value(&self.scene, handle, &field) {
                Ok(bits) => bits,
                Err(FieldMiss::Unknown) => continue,
                Err(FieldMiss::Stale) => {
                    self.roll_back(&writes);
                    return Err("scene handle is stale".into());
                }
            };
            match self.scene.set_field(handle, &field, &value) {
                Ok(true) => {
                    let name = self.row_name(handle).unwrap_or_default();
                    let mut write = FieldWrite { name, handle, field, before, after: before };
                    let Ok(after) = field_value(&self.scene, handle, &write.field) else {
                        writes.push(write);
                        self.roll_back(&writes);
                        return Err("field was not read".into());
                    };
                    if write.name.is_empty() {
                        writes.push(write);
                        self.roll_back(&writes);
                        return Err("scene handle is stale".into());
                    }
                    write.after = after;
                    writes.push(write);
                }
                Ok(false) | Err(EditError::Unknown) => {}
                Err(err) => {
                    self.roll_back(&writes);
                    return Err(err.to_string());
                }
            }
        }
        Ok(writes)
    }

    fn rename(&mut self, name: &str) -> Result<(), String> {
        if name.is_empty() {
            return Err("name is empty".into());
        }
        let handle = self.selection.ok_or("nothing selected")?;
        let key = (handle.index(), handle.generation());
        let before = self
            .names
            .get(&key)
            .cloned()
            .unwrap_or_else(|| "Object".to_string());
        if before == name {
            return Ok(());
        }
        self.names.insert(key, name.to_string());
        self.push_step(Step::Rename {
            key,
            before,
            after: name.to_string(),
        });
        self.rebuild();
        Ok(())
    }

    /// Move `child` under `parent`.
    ///
    /// An object that already has a parent records one undo step. A root has
    /// no parent row. [`set_parent`] can add one, and [`Scene`] keeps the
    /// component store private, so this crate cannot remove that row. The
    /// link is applied and left off the undo ring.
    fn reparent(&mut self, child: SceneHandle, parent: SceneHandle) -> Result<(), String> {
        let before = self
            .scene
            .object_world()
            .get::<Parent>(child)
            .map(|link| link.of);
        match set_parent(&mut self.scene, child, parent) {
            Ok(()) => {}
            Err(HierarchyError::Cycle) => {
                return Err("parent link would cycle".into());
            }
            Err(err) => return Err(err.to_string()),
        }
        let Some(before) = before else {
            self.rebuild();
            return Ok(());
        };
        self.push_step(Step::Reparent {
            child,
            before,
            after: parent,
        });
        self.rebuild();
        Ok(())
    }

    fn duplicate(&mut self) -> Result<(), String> {
        let handle = self.selection.ok_or("nothing selected")?;
        let mut snapshot = self.snapshot(handle)?;
        // A copy is a new object. The live children stay on the original.
        snapshot.children.clear();
        let live = self.birth(&snapshot)?;
        if let Some(given) = self.names.get(&(live.index(), live.generation())) {
            snapshot.name.clone_from(given);
        }
        self.push_step(Step::Birth(snapshot));
        self.rebuild();
        self.select(live)?;
        Ok(())
    }

    fn delete(&mut self) -> Result<(), String> {
        let handle = self.selection.ok_or("nothing selected")?;
        if handle == self.scene.floor_handle() {
            return Err("the floor stays".into());
        }
        let snapshot = self.snapshot(handle)?;
        self.forget(handle)?;
        self.push_step(Step::Death(snapshot));
        self.selection = None;
        self.extra.clear();
        self.rebuild();
        Ok(())
    }

    /// A live field edit undoes through [`Scene::undo`]. A freed generation
    /// leaves its patch on that ring, so that step writes the stored bits
    /// onto the row that now has the same name.
    fn revert_step(&mut self, step: &mut Step) -> Result<(), String> {
        match step {
            Step::Fields(writes) => self.revert_fields(writes),
            Step::Rename { key, before, after } => {
                let handle = self.resolve_named(*key, after)?;
                self.names
                    .insert((handle.index(), handle.generation()), before.clone());
                Ok(())
            }
            Step::Reparent { child, before, .. } => {
                set_parent(&mut self.scene, *child, *before).map_err(|err| err.to_string())
            }
            Step::Birth(snapshot) => {
                let handle = self.row_named(&snapshot.name)?;
                self.forget(handle)
            }
            Step::Death(snapshot) => {
                let live = self.birth(snapshot)?;
                self.rebuild();
                self.select(live)
            }
        }
    }

    fn reapply_step(&mut self, step: &mut Step) -> Result<(), String> {
        match step {
            Step::Fields(writes) => self.reapply_fields(writes),
            Step::Rename { key, before, after } => {
                let handle = self.resolve_named(*key, before)?;
                self.names
                    .insert((handle.index(), handle.generation()), after.clone());
                Ok(())
            }
            Step::Reparent { child, after, .. } => {
                set_parent(&mut self.scene, *child, *after).map_err(|err| err.to_string())
            }
            Step::Birth(snapshot) => {
                let live = self.birth(snapshot)?;
                self.rebuild();
                self.select(live)
            }
            Step::Death(snapshot) => {
                let handle = self.row_named(&snapshot.name)?;
                self.forget(handle)?;
                self.selection = None;
                Ok(())
            }
        }
    }

    fn revert_fields(&mut self, writes: &[FieldWrite]) -> Result<(), String> {
        let mut done = 0_usize;
        let mut failure = None;
        for write in writes.iter().rev() {
            if let Err(err) = self.revert_one_field(write) {
                failure = Some(err);
                break;
            }
            done = done.saturating_add(1);
        }
        if let Some(err) = failure {
            let start = writes.len().saturating_sub(done);
            for write in &writes[start..] {
                let _ = self.reapply_one_field(write);
            }
            return Err(err);
        }
        Ok(())
    }

    fn reapply_fields(&mut self, writes: &[FieldWrite]) -> Result<(), String> {
        let mut done = 0_usize;
        let mut failure = None;
        for write in writes {
            if let Err(err) = self.reapply_one_field(write) {
                failure = Some(err);
                break;
            }
            done = done.saturating_add(1);
        }
        if let Some(err) = failure {
            for write in writes.iter().take(done).rev() {
                let _ = self.revert_one_field(write);
            }
            return Err(err);
        }
        Ok(())
    }

    /// Undo goes by value, not through [`Scene::undo`]: that ring is a stack,
    /// and a change by one author can sit under another's.
    fn revert_one_field(&mut self, write: &FieldWrite) -> Result<(), String> {
        self.apply_field(write, write.before)
    }

    fn reapply_one_field(&mut self, write: &FieldWrite) -> Result<(), String> {
        self.apply_field(write, write.after)
    }

    fn apply_field(&mut self, write: &FieldWrite, value: FieldValue) -> Result<(), String> {
        let handle = self.resolve_handle(write.handle, &write.name)?;
        match value {
            FieldValue::Pose(pose) => {
                self.scene
                    .set_local(handle, pose)
                    .map_err(|err| err.to_string())?;
            }
            FieldValue::Num(bits) => {
                self.write_number(handle, &write.field, f32::from_bits(bits))?;
            }
            FieldValue::Color(bits) => self.write_color(handle, bits)?,
            FieldValue::Shape(shape) => self.write_shape(handle, shape)?,
        }
        Ok(())
    }

    fn resolve_handle(&self, handle: SceneHandle, name: &str) -> Result<SceneHandle, String> {
        if self.rows.iter().any(|row| row.handle == handle) {
            return Ok(handle);
        }
        self.row_named(name)
    }

    fn resolve_named(&self, key: (u32, u32), name: &str) -> Result<SceneHandle, String> {
        if let Some(handle) = SceneHandle::new(key.0, key.1) {
            if self.rows.iter().any(|row| row.handle == handle) {
                return Ok(handle);
            }
        }
        self.row_named(name)
    }

    fn row_name(&self, handle: SceneHandle) -> Result<String, String> {
        self.rows
            .iter()
            .find(|row| row.handle == handle)
            .map(|row| row.name.clone())
            .ok_or_else(|| "scene handle is stale".to_string())
    }

    /// Put back what a batch had written before it failed, newest first.
    fn roll_back(&mut self, writes: &[FieldWrite]) {
        for write in writes.iter().rev() {
            let _ = self.apply_field(write, write.before);
        }
    }

    fn write_number(&mut self, handle: SceneHandle, field: &str, value: f32) -> Result<(), String> {
        if handle == self.scene.floor_handle() {
            match field {
                "half_x" => self.scene.floor.half_x = value,
                "half_z" => self.scene.floor.half_z = value,
                _ => return Err(format!("field {field} was not written")),
            }
            self.scene.sync_floor();
            return Ok(());
        }
        if let Some(index) = wall_index(&self.scene, handle) {
            let Some(wall) = self.scene.wall_at_mut(index) else {
                return Err("scene handle is stale".into());
            };
            match field {
                "half_x" => wall.half_x = value,
                "half_z" => wall.half_z = value,
                "height" => wall.height = value,
                "base" => wall.base = value,
                "absorption" => wall.absorption = value,
                _ => return Err(format!("field {field} was not written")),
            }
            return Ok(());
        }
        if let Some(index) = self.scene.solid_index(handle) {
            let Some(solid) = self.scene.solid_at_mut(index) else {
                return Err("scene handle is stale".into());
            };
            match field {
                "size" => solid.size = value,
                "height" => solid.height = value,
                "absorption" => solid.absorption = value,
                _ => return Err(format!("field {field} was not written")),
            }
            return Ok(());
        }
        if light_index(&self.scene, handle).is_some() {
            return self
                .scene
                .set_field(handle, field, &format!("{value}"))
                .map(|_| ())
                .map_err(|_| format!("field {field} was not written"));
        }
        Err(format!("field {field} was not written"))
    }

    fn write_color(&mut self, handle: SceneHandle, bits: [u32; 3]) -> Result<(), String> {
        let color = [
            f32::from_bits(bits[0]),
            f32::from_bits(bits[1]),
            f32::from_bits(bits[2]),
        ];
        if handle == self.scene.floor_handle() {
            self.scene.floor.color = color;
            self.scene.sync_floor();
            return Ok(());
        }
        if let Some(index) = wall_index(&self.scene, handle) {
            let Some(wall) = self.scene.wall_at_mut(index) else {
                return Err("scene handle is stale".into());
            };
            wall.color = color;
            return Ok(());
        }
        if let Some(index) = self.scene.solid_index(handle) {
            let Some(solid) = self.scene.solid_at_mut(index) else {
                return Err("scene handle is stale".into());
            };
            solid.color = color;
            return Ok(());
        }
        if let Some(index) = light_index(&self.scene, handle) {
            let Some(light) = self.scene.light_at_mut(index) else {
                return Err("scene handle is stale".into());
            };
            light.color = color;
            return Ok(());
        }
        Err("scene handle is stale".into())
    }

    fn write_shape(&mut self, handle: SceneHandle, shape: Shape) -> Result<(), String> {
        let Some(index) = self.scene.solid_index(handle) else {
            return Err("field shape was not written".into());
        };
        let Some(solid) = self.scene.solid_at_mut(index) else {
            return Err("scene handle is stale".into());
        };
        solid.shape = shape;
        Ok(())
    }

    fn apply_pick(&mut self, origin: Vec3, direction: Vec3, toggle: bool) -> Result<(), String> {
        let hit = pick::pick_ray(&self.scene, origin, direction);
        self.last_pick = hit;
        if let Some(handle) = hit.handle {
            if toggle {
                self.select_toggle(handle)?;
            } else {
                self.select(handle)?;
            }
        } else if !toggle {
            self.clear_selection();
        }
        Ok(())
    }

    /// The sizes a scale writes, as numbers: `size`, `height`, `half_x`, `half_z`.
    fn dims_of(&self, handle: SceneHandle) -> Vec<(&'static str, f32)> {
        ["size", "height", "half_x", "half_z"]
            .into_iter()
            .filter_map(|field| {
                let text = self.scene.get_field(handle, field).ok()?;
                Some((field, text.parse::<f32>().ok()?))
            })
            .collect()
    }

    /// From the position (the base) to the middle of the box the renderer
    /// draws: half the height above the base.
    fn pivot_offset(&self, handle: SceneHandle) -> Vec3 {
        let number = |field: &str| {
            self.scene
                .get_field(handle, field)
                .ok()
                .and_then(|text| text.parse::<f32>().ok())
        };
        match number("height") {
            Some(height) => Vec3::new(0.0, number("base").unwrap_or(0.0) + height * 0.5, 0.0),
            None => Vec3::ZERO,
        }
    }

    fn push_step(&mut self, step: Step) {
        self.record(step);
    }

    fn snapshot(&self, handle: SceneHandle) -> Result<Removed, String> {
        let kind = self.kind_of(Some(handle)).ok_or("scene handle is stale")?;
        let name = self
            .rows
            .iter()
            .find(|row| row.handle == handle)
            .map(|row| row.name.clone())
            .ok_or("scene handle is stale")?;
        let parent = self
            .scene
            .object_world()
            .get::<Parent>(handle)
            .map(|link| link.of);
        let pose = self.scene.local_transform(handle);
        let mut children = Vec::new();
        self.scene.object_world().for_each::<Parent>(|child, link| {
            if link.of == handle {
                children.push((child, self.scene.local_transform(child)));
            }
        });
        let (wall, solid, light) = match kind {
            "wall" => {
                let index = wall_index(&self.scene, handle).ok_or("scene handle is stale")?;
                (self.scene.wall_at(index).cloned(), None, None)
            }
            "solid" => {
                let index = self
                    .scene
                    .solid_index(handle)
                    .ok_or("scene handle is stale")?;
                (None, self.scene.solid_at(index).cloned(), None)
            }
            "light" => {
                let index = light_index(&self.scene, handle).ok_or("scene handle is stale")?;
                (None, None, self.scene.light_at(index).cloned())
            }
            "floor" => return Err("the floor stays".into()),
            _ => return Err("a model changes through an agent".into()),
        };
        Ok(Removed {
            name,
            parent,
            pose,
            children,
            wall,
            solid,
            light,
        })
    }

    fn birth(&mut self, snapshot: &Removed) -> Result<SceneHandle, String> {
        if let Some(wall) = snapshot.wall.clone() {
            self.scene.push_wall(wall);
            let handle = self
                .scene
                .wall_handle(self.scene.wall_len().saturating_sub(1))
                .ok_or("wall was not spawned")?;
            return self.finish_birth(handle, snapshot);
        }
        if let Some(solid) = snapshot.solid.clone() {
            self.scene.push_solid(solid);
            let handle = self
                .scene
                .solid_handle(self.scene.solid_len().saturating_sub(1))
                .ok_or("solid was not spawned")?;
            return self.finish_birth(handle, snapshot);
        }
        if let Some(light) = snapshot.light.clone() {
            self.scene.push_light(light);
            let handle = self
                .scene
                .light_handle(self.scene.light_len().saturating_sub(1))
                .ok_or("light was not spawned")?;
            return self.finish_birth(handle, snapshot);
        }
        Err("nothing to restore".into())
    }

    fn finish_birth(
        &mut self,
        handle: SceneHandle,
        snapshot: &Removed,
    ) -> Result<SceneHandle, String> {
        self.scene
            .set_local(handle, snapshot.pose)
            .map_err(|err| err.to_string())?;
        if let Some(parent) = snapshot.parent {
            if self.scene.object_world().alive(parent) {
                set_parent(&mut self.scene, handle, parent).map_err(|err| err.to_string())?;
            }
        }
        for (child, pose) in &snapshot.children {
            if self.scene.object_world().alive(*child) {
                self.scene
                    .set_local(*child, *pose)
                    .map_err(|err| err.to_string())?;
                set_parent(&mut self.scene, *child, handle).map_err(|err| err.to_string())?;
            }
        }
        let taken = self
            .names
            .iter()
            .any(|(key, name)| name == &snapshot.name && handle_alive(&self.scene, *key));
        let copy = if taken {
            format!("{} copy", snapshot.name)
        } else {
            snapshot.name.clone()
        };
        self.names
            .insert((handle.index(), handle.generation()), copy);
        Ok(handle)
    }

    fn forget(&mut self, handle: SceneHandle) -> Result<(), String> {
        if let Some(index) = wall_index(&self.scene, handle) {
            let _ = self.scene.remove_wall(index);
            return Ok(());
        }
        if let Some(index) = self.scene.solid_index(handle) {
            let _ = self.scene.remove_solid(index);
            return Ok(());
        }
        if let Some(index) = light_index(&self.scene, handle) {
            let _ = self.scene.remove_light(index);
            return Ok(());
        }
        Err("scene handle is stale".into())
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

fn field_value(scene: &Scene, handle: SceneHandle, field: &str) -> Result<FieldValue, FieldMiss> {
    if !scene.object_world().alive(handle) {
        return Err(FieldMiss::Stale);
    }
    if matches!(field, "x" | "y" | "z" | "rotation" | "scale") {
        return Ok(FieldValue::Pose(scene.local_transform(handle)));
    }
    if field == "color" {
        return color_value(scene, handle).ok_or(FieldMiss::Stale);
    }
    if field == "shape" {
        let Some(index) = scene.solid_index(handle) else {
            return Err(FieldMiss::Unknown);
        };
        let solid = scene.solid_at(index).ok_or(FieldMiss::Stale)?;
        return Ok(FieldValue::Shape(solid.shape));
    }
    number_value(scene, handle, field)
}

fn color_value(scene: &Scene, handle: SceneHandle) -> Option<FieldValue> {
    let color = if handle == scene.floor_handle() {
        scene.floor.color
    } else if let Some(index) = wall_index(scene, handle) {
        scene.wall_at(index)?.color
    } else if let Some(index) = scene.solid_index(handle) {
        scene.solid_at(index)?.color
    } else {
        let index = light_index(scene, handle)?;
        scene.light_at(index)?.color
    };
    Some(FieldValue::Color([
        color[0].to_bits(),
        color[1].to_bits(),
        color[2].to_bits(),
    ]))
}

fn number_value(scene: &Scene, handle: SceneHandle, field: &str) -> Result<FieldValue, FieldMiss> {
    let value = if handle == scene.floor_handle() {
        match field {
            "half_x" => scene.floor.half_x,
            "half_z" => scene.floor.half_z,
            _ => return Err(FieldMiss::Unknown),
        }
    } else if let Some(index) = wall_index(scene, handle) {
        let wall = scene.wall_at(index).ok_or(FieldMiss::Stale)?;
        match field {
            "half_x" => wall.half_x,
            "half_z" => wall.half_z,
            "height" => wall.height,
            "base" => wall.base,
            "absorption" => wall.absorption,
            _ => return Err(FieldMiss::Unknown),
        }
    } else if let Some(index) = scene.solid_index(handle) {
        let solid = scene.solid_at(index).ok_or(FieldMiss::Stale)?;
        match field {
            "size" => solid.size,
            "height" => solid.height,
            "absorption" => solid.absorption,
            _ => return Err(FieldMiss::Unknown),
        }
    } else if let Some(index) = light_index(scene, handle) {
        // A sun's azimuth, elevation, and time of day.
        scene.light_at(index).ok_or(FieldMiss::Stale)?;
        let text = scene.get_field(handle, field).map_err(|_| FieldMiss::Unknown)?;
        text.parse::<f32>().map_err(|_| FieldMiss::Unknown)?
    } else {
        return Err(FieldMiss::Unknown);
    };
    Ok(FieldValue::Num(value.to_bits()))
}

fn floor() -> Floor {
    Floor {
        position: Vec3::new(0.0, 0.0, 0.0),
        half_x: 4.0,
        half_z: 4.0,
        color: [0.6, 0.6, 0.6],
    }
}

fn entry(scene: &Scene, handle: SceneHandle, name: &str, kind: &'static str) -> Row {
    let parent = scene
        .object_world()
        .get::<Parent>(handle)
        .map(|link| link.of);
    Row {
        handle,
        parent,
        depth: 0,
        name: name.to_string(),
        kind,
    }
}

fn walk(children: &mut BTreeMap<Option<SceneHandle>, Vec<Row>>, parent: Option<SceneHandle>, depth: u32, out: &mut Vec<Row>) {
    if let Some(rows) = children.remove(&parent) {
        for mut row in rows {
            let handle = row.handle;
            row.depth = depth;
            out.push(row);
            walk(children, Some(handle), depth.saturating_add(1), out);
        }
    }
}

pub(crate) fn local_position(scene: &Scene, handle: SceneHandle) -> Option<Vec3> {
    if handle == scene.floor_handle() {
        return Some(scene.floor.position);
    }
    for index in 0..scene.wall_len() {
        if scene.wall_handle(index) == Some(handle) {
            return scene.wall_at(index).map(|wall| wall.position);
        }
    }
    for index in 0..scene.solid_len() {
        if scene.solid_handle(index) == Some(handle) {
            return scene.solid_at(index).map(|solid| solid.position);
        }
    }
    for index in 0..scene.light_len() {
        if scene.light_handle(index) == Some(handle) {
            return scene.light_at(index).map(|light| light.position);
        }
    }
    None
}

fn handle_from_id(id: &str) -> Result<SceneHandle, String> {
    let (index, generation) = id
        .split_once(':')
        .ok_or_else(|| format!("select id is index:generation, not {id}"))?;
    let index = index
        .parse()
        .map_err(|_| format!("select id is index:generation, not {id}"))?;
    let generation = generation
        .parse()
        .map_err(|_| format!("select id is index:generation, not {id}"))?;
    SceneHandle::new(index, generation).ok_or_else(|| format!("select id is not a handle: {id}"))
}

fn px(value: f64) -> Result<f32, String> {
    if !value.is_finite() {
        return Err("number is not finite".into());
    }
    let px = format!("{value}")
        .parse::<f32>()
        .map_err(|_| "number is outside f32".to_string())?;
    if px.is_finite() {
        Ok(px)
    } else {
        Err("number is outside f32".into())
    }
}

const FIELD_KEYS: [&str; 12] = [
    "x", "y", "z", "rotation", "scale", "half_x", "half_z", "height", "base", "size", "shape",
    "color",
];

/// Bits of one field write. Pose fields store the whole local transform.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FieldValue {
    Pose(LocalTransform),
    Num(u32),
    Color([u32; 3]),
    Shape(Shape),
}

/// Why a field could not be read back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldMiss {
    Stale,
    Unknown,
}

/// One object in a field step. `name` finds it again after a new generation.
#[derive(Clone, Debug)]
struct FieldWrite {
    name: String,
    handle: SceneHandle,
    field: String,
    before: FieldValue,
    after: FieldValue,
}

/// One editor undo step. A field step stores the bits it wrote.
#[derive(Clone, Debug)]
enum Step {
    Fields(Vec<FieldWrite>),
    Rename {
        key: (u32, u32),
        before: String,
        after: String,
    },
    Reparent {
        child: SceneHandle,
        before: SceneHandle,
        after: SceneHandle,
    },
    Birth(Removed),
    Death(Removed),
}

/// Enough of one object to spawn it again.
#[derive(Clone, Debug)]
struct Removed {
    name: String,
    parent: Option<SceneHandle>,
    pose: LocalTransform,
    children: Vec<(SceneHandle, LocalTransform)>,
    wall: Option<Wall>,
    solid: Option<Solid>,
    light: Option<Light>,
}

fn view_rect(viewport: [f32; 2]) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w: viewport[0],
        h: viewport[1],
    }
}

fn leaf_name(leaf: Leaf) -> &'static str {
    match leaf {
        Leaf::Outliner => "outliner",
        Leaf::Assets => "assets",
        Leaf::Viewport => "viewport",
        Leaf::Inspector => "selection",
        Leaf::Bottom => "debug",
    }
}

/// The editor's tree has no outliner. The shared enum keeps one for the
/// curve-editor demo shell, which the editor never lays out.
fn leaf_title(leaf: Leaf) -> &'static str {
    match leaf {
        Leaf::Outliner => leaf.title(),
        Leaf::Assets => LEAF_TITLES[0],
        Leaf::Viewport => LEAF_TITLES[1],
        Leaf::Inspector => LEAF_TITLES[2],
        Leaf::Bottom => LEAF_TITLES[3],
    }
}

fn handle_json(handle: Option<SceneHandle>) -> Value {
    let Some(handle) = handle else {
        return Value::Null;
    };
    genos_json::object([
        ("index", genos_json::int(i64::from(handle.index()))),
        (
            "generation",
            genos_json::int(i64::from(handle.generation())),
        ),
    ])
}

fn handle_alive(scene: &Scene, key: (u32, u32)) -> bool {
    SceneHandle::new(key.0, key.1).is_some_and(|handle| scene.object_world().alive(handle))
}

fn leaf_values(placed: &genos_ui::dock::Layout) -> Vec<Value> {
    placed
        .leaves
        .iter()
        .map(|leaf| {
            genos_json::object([
                ("name", genos_json::string(leaf_name(leaf.leaf))),
                ("title", genos_json::string(leaf_title(leaf.leaf))),
                ("x", genos_json::float(f64::from(leaf.content.x))),
                ("y", genos_json::float(f64::from(leaf.content.y))),
                ("w", genos_json::float(f64::from(leaf.content.w))),
                ("h", genos_json::float(f64::from(leaf.content.h))),
            ])
        })
        .collect()
}

fn wall_index(scene: &Scene, handle: SceneHandle) -> Option<usize> {
    (0..scene.wall_len()).find(|index| scene.wall_handle(*index) == Some(handle))
}

fn light_index(scene: &Scene, handle: SceneHandle) -> Option<usize> {
    (0..scene.light_len()).find(|index| scene.light_handle(*index) == Some(handle))
}

fn inside(rect: Rect, x: f32, y: f32) -> bool {
    x >= rect.x && y >= rect.y && x <= rect.x + rect.w && y <= rect.y + rect.h
}

fn camera_ray(content: Rect, x: f32, y: f32, frame: [f32; 3]) -> Result<(Vec3, Vec3), String> {
    if content.w <= f32::MIN_POSITIVE || content.h <= f32::MIN_POSITIVE {
        return Err("viewport has no area".into());
    }
    let nx = ((x - content.x) / content.w) * 2.0 - 1.0;
    let ny = 1.0 - ((y - content.y) / content.h) * 2.0;
    let eye = Vec3::new(0.0, 4.0, 8.0);
    let target = Vec3::new(frame[0], frame[1], frame[2]);
    let forward = (target - eye).normalize();
    if forward.length_squared() <= f32::MIN_POSITIVE {
        return Err("camera looks nowhere".into());
    }
    let right = forward.cross(Vec3::Y).normalize();
    let up = right.cross(forward).normalize();
    let aspect = content.w / content.h;
    let half = (60.0_f32.to_radians() * 0.5).tan();
    let direction = (forward + right * (nx * half * aspect) + up * (ny * half)).normalize();
    if direction.length_squared() <= f32::MIN_POSITIVE {
        return Err("pick ray is zero".into());
    }
    Ok((eye, direction))
}

fn vec3_of(value: &Value, x: &str, y: &str, z: &str) -> Result<Vec3, String> {
    let component = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("pick needs {key}"))
            .and_then(px)
    };
    Ok(Vec3::new(component(x)?, component(y)?, component(z)?))
}

fn field_text(value: &Value) -> Result<String, String> {
    if let Some(text) = value.get("value").and_then(Value::as_str) {
        return Ok(text.to_string());
    }
    if let Some(number) = value.get("value").and_then(Value::as_f64) {
        return Ok(format!("{number}"));
    }
    Err("set_field needs value".into())
}

fn pick_json(pick: &Pick) -> Value {
    genos_json::object([
        ("handle", handle_json(pick.handle)),
        (
            "distance",
            pick.distance.map_or(Value::Null, |distance| {
                genos_json::float(f64::from(distance))
            }),
        ),
        ("tested", genos_json::int(i64::from(pick.tested))),
    ])
}

fn command_json() -> Value {
    let items = COMMANDS
        .iter()
        .copied()
        .map(|command: Command| {
            genos_json::object([
                ("id", genos_json::string(command.id)),
                ("label", genos_json::string(command.label)),
                ("key", genos_json::string(command.key)),
                ("tooltip", genos_json::string(command.tooltip)),
            ])
        })
        .collect();
    genos_json::array(items)
}

/// Open the demo, select the child solid, and require the selection and its bill to match.
///
/// # Errors
///
/// The selection, the frame, a tab, or a menu label failed the check.
pub fn prove() -> Result<(), String> {
    let mut editor = Editor::new();
    if editor.page_titles().is_empty() {
        return Err("debug menu produced no pages".into());
    }
    editor.drive(r#"{"do":"open_demo"}"#)?;
    editor.drive(r#"{"do":"select_name","name":"Solid 1"}"#)?;
    editor.drive(r#"{"do":"command","id":"frame_selection"}"#)?;
    editor.drive(r#"{"do":"ratio","id":1,"ratio":0.01}"#)?;
    let report = genos_json::parse(&editor.inspect())?;
    let leaves = report
        .get("leaves")
        .and_then(Value::as_array)
        .ok_or("inspect has no leaves")?;
    if leaves.len() != 4 {
        return Err(format!("leaf count is {}", leaves.len()));
    }
    let names: Vec<&str> = leaves
        .iter()
        .filter_map(|leaf| leaf.get("name").and_then(Value::as_str))
        .collect();
    if names != ["assets", "viewport", "selection", "debug"] {
        return Err(format!("leaves are {names:?}"));
    }
    let selection = report.get("selection").ok_or("inspect has no selection")?;
    let bill = report
        .get("bill")
        .and_then(Value::as_array)
        .ok_or("inspect has no bill")?;
    let object = bill
        .iter()
        .find(|row| row.get("label").and_then(Value::as_str) == Some("Object"))
        .and_then(|row| row.get("value"))
        .and_then(Value::as_str);
    if object != Some("Solid 1") {
        return Err(format!("the bill describes {object:?}, the selection is Solid 1"));
    }
    let kind = report
        .get("selection_kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    if kind != "solid" {
        return Err(format!("selection kind is {kind}"));
    }
    let frame = report
        .get("frame")
        .and_then(Value::as_array)
        .ok_or("inspect has no frame")?;
    let point: Vec<f64> = frame.iter().filter_map(Value::as_f64).collect();
    let framed = |index: usize, want: f64| {
        point
            .get(index)
            .is_some_and(|value| (*value - want).abs() <= 0.001)
    };
    if point.len() != 3 || !framed(0, 2.0) || !framed(1, 0.0) || !framed(2, 1.0) {
        return Err(format!(
            "frame is {point:?}, the child solid's world position is [2, 0, 1]"
        ));
    }
    let ratio = report
        .get("ratios")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_i64) == Some(1))
        })
        .and_then(|row| row.get("ratio"))
        .and_then(Value::as_f64)
        .ok_or("split 1 has no ratio")?;
    if (ratio - 0.15).abs() > 0.001 {
        return Err(format!("ratio 0.01 stayed {ratio}"));
    }
    checks::check_commands(&editor.pages)?;
    editor.check_tabs([200.0, 160.0])?;
    let rows = report
        .get("rows")
        .and_then(Value::as_array)
        .ok_or("inspect has no rows")?;
    let solid = rows
        .iter()
        .find(|row| row.get("name").and_then(Value::as_str) == Some("Solid 1"))
        .ok_or("hierarchy has no Solid 1")?;
    let depth = solid.get("depth").and_then(Value::as_i64).unwrap_or(0);
    if depth != 1 {
        return Err(format!("Solid 1 depth is {depth}"));
    }
    let same = selection.get("index") == solid.get("index")
        && selection.get("generation") == solid.get("generation");
    if !same {
        return Err("selection handle is not the Solid 1 row".into());
    }
    Ok(())
}
