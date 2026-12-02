//! The stage-1 editor window: hierarchy, viewport, inspector, and debug pages.
//!
//! The dock tree is [`genos_ui::dock::editor_tree`]. This crate paints the
//! leaves and owns the selection. It does not open a window and it does not
//! call Vulkan.

use genos_ecs::SceneHandle;
use genos_json::Value;
use genos_scene::{
    set_parent, world_point, Floor, Light, Parent, Scene, Shape, Solid, Wall, Vec3,
};
use genos_ui::dock::{self, DockNode, Leaf};
use genos_ui::Rect;

use crate::checks::{self, Command, COMMANDS, LEAF_TITLES};
use crate::pages::{self, DebugPage};

/// Height of one hierarchy row, in pixels. A pointer test uses this so a
/// click lands on a row instead of the gap the layout does not draw.
pub const HIERARCHY_ROW_H: f32 = 20.0;
const VIEW: [f32; 2] = [1280.0, 720.0];

/// One hierarchy row.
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
    inspector: Option<SceneHandle>,
    debug_tab: u32,
    palette: bool,
    frame: [f32; 3],
}

/// The editor window.
#[derive(Clone, Debug)]
pub struct Editor {
    root: DockNode,
    scene: Scene,
    rows: Vec<Row>,
    expanded: Vec<u32>,
    selection: Option<SceneHandle>,
    inspector: Option<SceneHandle>,
    debug_tab: u32,
    palette: bool,
    frame: [f32; 3],
    viewport: [f32; 2],
    /// Selects in the tree and leaves the inspector on the previous handle.
    split_selection: bool,
    stale_rejects: u32,
    shot: Option<Shot>,
    pages: Vec<DebugPage>,
}

impl Editor {
    /// An empty floor and the dock. The debug pages are the menu table.
    #[must_use]
    pub fn new() -> Self {
        let scene = Scene::empty(floor());
        let mut editor = Self {
            root: dock::editor_tree(),
            scene,
            rows: Vec::new(),
            expanded: Vec::new(),
            selection: None,
            inspector: None,
            debug_tab: 0,
            palette: false,
            frame: [0.0, 0.0, 0.0],
            viewport: VIEW,
            split_selection: false,
            stale_rejects: 0,
            shot: None,
            pages: pages::debug_pages(),
        };
        editor.rebuild();
        editor
    }

    /// Plant the check's bug: a select updates the tree and not the inspector.
    pub fn split_selection(&mut self) {
        self.split_selection = true;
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
            yaw: 0.0,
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
        self.rebuild();
        let handle = self.scene.floor_handle();
        let _ = self.select(handle);
        self.remember();
    }

    /// JSON the agent reads: leaves, selection, inspector, frame, debug rows.
    #[must_use]
    pub fn inspect(&self) -> String {
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let leaves: Vec<Value> = placed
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
            .collect();
        let rows: Vec<Value> = self
            .visible_rows()
            .into_iter()
            .map(|row| {
                genos_json::object([
                    ("name", genos_json::string(row.name.clone())),
                    ("kind", genos_json::string(row.kind)),
                    ("index", genos_json::int(i64::from(row.handle.index()))),
                    ("generation", genos_json::int(i64::from(row.handle.generation()))),
                    ("depth", genos_json::int(i64::from(row.depth))),
                ])
            })
            .collect();
        let tab = usize::try_from(self.debug_tab).unwrap_or(0);
        let page = self.pages.get(tab);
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
            ("rows", genos_json::array(rows)),
            ("selection", handle_json(self.selection)),
            ("inspector", handle_json(self.inspector)),
            (
                "inspector_kind",
                genos_json::string(self.kind_of(self.inspector).unwrap_or("")),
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
            (
                "review",
                genos_json::string(
                    "Select a hierarchy row. The inspector shows that handle. Frame selection writes its world position.",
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
        match action {
            "open_demo" => self.open_demo(),
            "select" => {
                let index = value
                    .get("index")
                    .and_then(Value::as_i64)
                    .ok_or("select needs index")?;
                let generation = value
                    .get("generation")
                    .and_then(Value::as_i64)
                    .ok_or("select needs generation")?;
                let index = u32::try_from(index).map_err(|_| "select index is not a handle")?;
                let generation =
                    u32::try_from(generation).map_err(|_| "select generation is not a handle")?;
                let Some(handle) = SceneHandle::new(index, generation) else {
                    self.stale_rejects = self.stale_rejects.saturating_add(1);
                    return Err("scene handle is stale".into());
                };
                self.select(handle)?;
            }
            "select_name" => {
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
                self.select(handle)?;
            }
            "command" => {
                let id = value
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or("command needs id")?;
                self.run(id)?;
            }
            "pointer" => {
                let x = value
                    .get("x")
                    .and_then(Value::as_f64)
                    .ok_or("pointer needs x")?;
                let y = value
                    .get("y")
                    .and_then(Value::as_f64)
                    .ok_or("pointer needs y")?;
                let down = value.get("down").and_then(Value::as_bool).unwrap_or(false);
                if down {
                    self.pointer(px(x)?, px(y)?)?;
                }
            }
            "ratio" => {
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
            other => return Err(format!("unknown drive {other}")),
        }
        Ok(())
    }

    /// Run one command by id.
    ///
    /// # Errors
    ///
    /// `id` is not in the command list, or the selection has no parent.
    pub fn run(&mut self, id: &str) -> Result<(), String> {
        match id {
            "open_demo" => self.open_demo(),
            "frame_selection" => self.frame_selection()?,
            "select_parent" => self.select_parent()?,
            "palette" => self.palette = !self.palette,
            "debug_next" => {
                let count = u32::try_from(self.pages.len()).unwrap_or(1).max(1);
                self.debug_tab = self.debug_tab.saturating_add(1) % count;
            }
            "restore" => self.restore(),
            other => return Err(format!("unknown command {other}")),
        }
        Ok(())
    }

    /// Remember the selection, the page, and the frame.
    pub fn remember(&mut self) {
        self.shot = Some(Shot {
            selection: self.selection,
            inspector: self.inspector,
            debug_tab: self.debug_tab,
            palette: self.palette,
            frame: self.frame,
        });
    }

    /// Put back the last [`Self::remember`] shot. A missing shot clears the selection.
    pub fn restore(&mut self) {
        let Some(shot) = self.shot.clone() else {
            self.selection = None;
            self.inspector = None;
            self.frame = [0.0, 0.0, 0.0];
            return;
        };
        self.selection = shot.selection;
        self.inspector = shot.inspector;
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
        self.frame = self.world_of(handle).ok_or("scene handle is stale")?;
        Ok(())
    }

    /// Select `handle` and show it in the inspector.
    ///
    /// # Errors
    ///
    /// The handle is not a live object in the open scene.
    pub fn select(&mut self, handle: SceneHandle) -> Result<(), String> {
        if self.rows.iter().all(|row| row.handle != handle) {
            self.stale_rejects = self.stale_rejects.saturating_add(1);
            return Err("scene handle is stale".into());
        }
        self.selection = Some(handle);
        if !self.split_selection {
            self.inspector = Some(handle);
            if let Some(point) = self.world_of(handle) {
                self.frame = point;
            }
        }
        Ok(())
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

    fn pointer(&mut self, x: f32, y: f32) -> Result<(), String> {
        let placed = dock::layout(&self.root, view_rect(self.viewport));
        let Some(leaf) = placed.leaves.iter().find(|leaf| leaf.leaf == Leaf::Outliner) else {
            return Ok(());
        };
        let content = leaf.content;
        if x < content.x || y < content.y || x > content.x + content.w || y > content.y + content.h
        {
            return Ok(());
        }
        let rows = self.visible_rows();
        let mut cursor = content.y;
        for row in &rows {
            if y >= cursor && y < cursor + HIERARCHY_ROW_H {
                let handle = row.handle;
                return self.select(handle);
            }
            cursor += HIERARCHY_ROW_H;
        }
        Ok(())
    }

    fn rebuild(&mut self) {
        let mut flat = Vec::new();
        flat.push(entry(
            &self.scene,
            self.scene.floor_handle(),
            "Floor",
            "floor",
        ));
        for index in 0..self.scene.wall_len() {
            if let Some(handle) = self.scene.wall_handle(index) {
                let name = format!("Wall {}", index + 1);
                flat.push(entry(&self.scene, handle, &name, "wall"));
            }
        }
        for index in 0..self.scene.solid_len() {
            if let Some(handle) = self.scene.solid_handle(index) {
                let name = format!("Solid {}", index + 1);
                flat.push(entry(&self.scene, handle, &name, "solid"));
            }
        }
        for index in 0..self.scene.light_len() {
            if let Some(handle) = self.scene.light_handle(index) {
                let name = format!("Light {}", index + 1);
                flat.push(entry(&self.scene, handle, &name, "light"));
            }
        }
        let mut rows = Vec::new();
        let roots: Vec<SceneHandle> = flat
            .iter()
            .filter(|row| row.parent.is_none())
            .map(|row| row.handle)
            .collect();
        for handle in roots {
            walk(&flat, handle, 0, &mut rows);
        }
        self.expanded = rows.iter().map(|row| row.handle.index()).collect();
        self.rows = rows;
    }

    fn visible_rows(&self) -> Vec<Row> {
        let mut out = Vec::new();
        for row in &self.rows {
            if self.row_shown(row) {
                out.push(row.clone());
            }
        }
        out
    }

    fn row_shown(&self, row: &Row) -> bool {
        let mut cursor = row.parent;
        while let Some(handle) = cursor {
            if !self.expanded.contains(&handle.index()) {
                return false;
            }
            cursor = self
                .rows
                .iter()
                .find(|item| item.handle == handle)
                .and_then(|item| item.parent);
        }
        true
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
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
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
    let parent = scene.object_world().get::<Parent>(handle).map(|link| link.of);
    Row {
        handle,
        parent,
        depth: 0,
        name: name.to_string(),
        kind,
    }
}

fn walk(flat: &[Row], handle: SceneHandle, depth: u32, out: &mut Vec<Row>) {
    let Some(mut row) = flat.iter().find(|row| row.handle == handle).cloned() else {
        return;
    };
    row.depth = depth;
    out.push(row);
    let children: Vec<SceneHandle> = flat
        .iter()
        .filter(|row| row.parent == Some(handle))
        .map(|row| row.handle)
        .collect();
    for child in children {
        walk(flat, child, depth.saturating_add(1), out);
    }
}

fn local_position(scene: &Scene, handle: SceneHandle) -> Option<Vec3> {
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

fn px(value: f64) -> Result<f32, String> {
    if !value.is_finite() {
        return Err("number is not finite".into());
    }
    #[expect(clippy::as_conversions, reason = "JSON numbers are f64; the dock measures f32 pixels")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a viewport pixel and a split ratio are inside f32"
    )]
    let px = value as f32;
    if px.is_finite() {
        Ok(px)
    } else {
        Err("number is outside f32".into())
    }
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
        Leaf::Outliner => "hierarchy",
        Leaf::Viewport => "viewport",
        Leaf::Inspector => "inspector",
        Leaf::Bottom => "debug",
    }
}

fn leaf_title(leaf: Leaf) -> &'static str {
    match leaf {
        Leaf::Outliner => LEAF_TITLES[0],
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
        ("generation", genos_json::int(i64::from(handle.generation()))),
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

/// Open the demo, select the child solid, and require the inspector to match.
///
/// # Errors
///
/// The selection, the frame, a tab, or a menu label failed the check.
pub fn prove(split_selection: bool) -> Result<(), String> {
    let mut editor = Editor::new();
    if editor.page_titles().is_empty() {
        return Err("debug menu produced no pages".into());
    }
    if split_selection {
        editor.split_selection();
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
    if names != ["hierarchy", "viewport", "inspector", "debug"] {
        return Err(format!("leaves are {names:?}"));
    }
    let selection = report.get("selection").ok_or("inspect has no selection")?;
    let inspector = report.get("inspector").ok_or("inspect has no inspector")?;
    if selection != inspector {
        return Err("inspector handle differs from the selection".into());
    }
    let kind = report
        .get("inspector_kind")
        .and_then(Value::as_str)
        .unwrap_or("");
    if kind != "solid" {
        return Err(format!("inspector kind is {kind}"));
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
