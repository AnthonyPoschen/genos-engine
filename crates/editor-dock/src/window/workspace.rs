use super::{finder::Target, tools::ToolChoice, view_rect, Editor, OrbitCamera, Rect};
use genos_json::{array, bool as flag, float, int, object, string, Value};
use super::cells::{groups::Groups, Grid, Marks};

mod agents;
mod audio;
mod cards;
mod cell_panel;
mod components;
mod composer;
mod controls;
mod draw;
mod embedded;
mod inbox;
pub use inbox::AskInbox;
mod inspector;
mod palette;
mod picker;
mod names;
mod paint;
pub(super) mod pins;
mod play_menu;
mod settings;
mod submenu;
mod timeline;

use genos_ask::AskAgents;
pub use play_menu::PlayMenu;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Surface {
    #[default]
    Scene,
    Find,
    Inspect,
    Move,
    Ask,
    Settings,
    Cells,
}

impl Surface {
    fn name(self) -> &'static str {
        match self {
            Self::Scene => "viewport",
            Self::Find => "find",
            Self::Inspect => "inspect",
            Self::Move => "move",
            Self::Ask => "ask",
            Self::Settings => "settings",
            Self::Cells => "cells",
        }
    }
}

#[derive(Default)]
pub(super) struct HostRequests {
    pub(super) history: Option<&'static str>,
    settings: bool,
}

#[derive(Default)]
pub(super) enum CellTask {
    #[default]
    Mark,
    Browse,
    Move,
    Subgroup(String),
    Notes,
}

impl Workspace {
    pub(super) fn focus_group(&self) -> Option<&String> {
        self.pending_parent().or(self.active_group.as_ref())
    }

    pub(super) fn browsing_group(&self) -> bool {
        matches!(self.cell_task, CellTask::Browse | CellTask::Move)
    }

    pub(super) fn note_mode(&self) -> bool {
        matches!(self.cell_task, CellTask::Notes)
    }

    pub(super) fn pending_parent(&self) -> Option<&String> {
        match &self.cell_task {
            CellTask::Subgroup(parent) => Some(parent),
            CellTask::Mark | CellTask::Notes | CellTask::Browse | CellTask::Move => None,
        }
    }
}

#[derive(Default)]
pub(super) struct WorldGrid {
    pub(super) shown: bool,
    pub(super) bounds: Vec<([i32; 2], [u32; 2])>,
    pub(super) in_view: Marks,
    pub(super) focus: Option<[f32; 2]>,
}

#[derive(Default)]
pub(super) struct Workspace {
    pub(super) host: Option<HostRequests>,
    pub(super) surface: Surface,
    pub(super) dirty: bool,
    eye: Option<OrbitCamera>,
    font: draw::Font,
    draft: String,
    pub(super) agents: AskAgents,
    agent_page: usize,
    recording: audio::Recording,
    scene_ask: bool,
    ask_scroll: usize,
    rename: Option<names::Edit>,
    pin_drag: Option<pins::Drag>,
    placement: Option<pins::Placement>,
    pub(super) inline: Option<super::SceneHandle>,
    submenu: Option<submenu::Open>,
    recorded: Option<Subject>,
    microphone: Option<fn() -> std::process::Command>,
    requests: Vec<Request>,
    serial: i64,
    pub(super) scroll: usize,
    from_find: bool,
    slider: Option<controls::Track>,
    component_drag: Option<components::Drag>,
    preview_origin: Option<[f32; 2]>,
    return_surface: Option<(Surface, usize)>,
    ask_return: Option<(Surface, usize)>,
    notice: String,
    until: u64,
    pub(super) cell_m: Option<f32>,
    pub(super) marked: Marks,
    pub(super) grid: Grid,
    pub(super) world_grid: WorldGrid,
    pub(super) cell_task: CellTask,
    pub(super) active_group: Option<String>,
    pub(super) groups: Groups,
    pub(super) visible_groups: std::collections::BTreeMap<String, usize>,
    pub(super) group_error: Option<String>,
    pub(super) group_input: Option<cell_panel::NameEdit>,
    pub(super) confirm_delete: Option<String>,
}

struct Request {
    id: i64,
    text: String,
    subject: Subject,
    audio: Option<audio::Clip>,
}

struct Subject {
    label: String,
    scene: String,
    selection: Value,
    asset: Value,
    camera: Value,
    recorded_pins: Value,
    timeline: Option<timeline::Timeline>,
    marked_cells: Value,
}

impl Request {
    fn json(&self, claimed_by: Option<String>) -> Value {
        let mut request = object([
            ("id", int(self.id)),
            ("text", string(&self.text)),
            ("scene", string(&self.subject.scene)),
            ("selection", self.subject.selection.clone()),
            ("asset", self.subject.asset.clone()),
            ("camera", self.subject.camera.clone()),
            ("marked_cells", self.subject.marked_cells.clone()),
            ("claimed_by", claimed_by.map_or(Value::Null, string)),
        ]);
        if let (Some(clip), Value::Object(fields)) = (&self.audio, &mut request) {
            fields.push(("audio".into(), clip.metadata()));
            fields.push(("pinned_panels".into(), self.subject.recorded_pins.clone()));
            if let Some(timeline) = &self.subject.timeline {
                fields.push(("timeline".into(), timeline.summary(self.id)));
            }
        }
        request
    }
}

impl Workspace {
    fn walking(&self) -> bool {
        self.scene_ask && matches!(self.recording, audio::Recording::Active(_))
    }

    fn composing(&self) -> bool {
        self.surface == Surface::Ask || (self.scene_ask && !self.walking())
    }

    fn remove_clip(&mut self) {
        self.recording = audio::Recording::Idle;
        self.recorded = None;
    }

    fn clear_draft(&mut self) {
        self.draft.clear();
        self.remove_clip();
        self.scene_ask = false;
        self.ask_scroll = 0;
    }

    pub(super) fn close_preview(&mut self) {
        self.inline = None;
        self.slider = None;
        self.component_drag = None;
        if let Some((surface, scroll)) = self.return_surface.take() {
            self.surface = surface;
            self.scroll = scroll;
        }
    }

    pub(super) fn reset(&mut self) {
        if let Some(host) = &mut self.host {
            *host = HostRequests::default();
        }
        self.clear_draft();
        self.marked.clear();
        self.visible_groups.clear();
        self.world_grid = WorldGrid::default();
        self.cell_task = CellTask::Mark;
        self.grid = Grid::Regional;
        self.active_group = None;
        self.reset_navigation();
    }

    pub(super) fn reset_selection(&mut self) {
        if !self.scene_ask {
            self.clear_draft();
        }
        self.reset_navigation();
    }

    fn reset_navigation(&mut self) {
        self.surface = Surface::Scene;
        self.slider = None;
        self.component_drag = None;
        self.rename = None;
        self.group_input = None;
        self.confirm_delete = None;
        self.pin_drag = None;
        self.placement = None;
        self.submenu = None;
        self.inline = None;
        self.return_surface = None;
        self.ask_return = None;
        self.scroll = 0;
        self.from_find = false;
        self.notice.clear();
        self.dirty = true;
    }

    pub(super) fn gizmos(&self) -> bool {
        self.surface == Surface::Move
    }

    pub(super) fn typing(&self) -> bool {
        self.group_input.is_some() || self.rename.is_some() || self.composing() || self.surface == Surface::Find
    }

    pub(super) fn drafting(&self) -> bool {
        self.rename.is_some() || (self.composing() && (!self.draft.is_empty() || self.recording.has_audio()))
    }
}

fn index(n: usize) -> Value {
    int(i64::try_from(n).unwrap_or(i64::MAX))
}

impl Editor {
    /// Open a full-window scene.
    #[must_use]
    pub fn workspace() -> Self {
        Self::new()
    }

    pub(super) fn show_surface(&mut self, name: &str) -> Result<(), String> {
        if self.workspace.scene_ask && name == "ask" {
            return Err("Close toolbar Ask first".into());
        }
        if self.tools.active() {
            return Err("keep or discard the preview first".into());
        }
        if let Some(host) = &mut self.workspace.host {
            if name == "settings" {
                host.settings = true;
                return Ok(());
            }
        }
        let surface = match name {
            "viewport" => Surface::Scene,
            "find" => Surface::Find,
            "settings" => Surface::Settings,
            "ask" => Surface::Ask,
            "cells" => Surface::Cells,
            "move" if self.selection.is_some() => Surface::Move,
            "inspect"
                if self.selection.is_some()
                    || self.assets.selected_path().is_some()
                    || !self.tuning.is_empty() =>
            {
                Surface::Inspect
            }
            "move" | "inspect" => return Err("select an object first".into()),
            _ => return Err(format!("unknown panel {name}")),
        };
        if surface == Surface::Ask && self.workspace.surface != Surface::Ask {
            self.workspace.ask_return = Some((self.workspace.surface, self.workspace.scroll));
        }
        self.workspace.scroll = 0;
        if self.workspace.surface == Surface::Ask {
            self.workspace.ask_return = None;
            self.workspace.clear_draft();
        }
        self.workspace.submenu = None;
        self.panel.home();
        self.workspace.surface = surface;
        self.workspace.group_input = None;
        self.workspace.confirm_delete = None;
        if surface == Surface::Cells {
            self.reload_groups();
        }
        self.workspace.notice.clear();
        if surface == Surface::Find {
            self.stop_glide();
            self.workspace.dirty = true;
            self.update_matches();
        }
        Ok(())
    }

    pub(super) fn update_matches(&mut self) {
        if self.workspace.placement.as_ref().is_some_and(|p| !p.matches(self)) {
            self.workspace.placement = None;
        }
        if self.workspace.surface == Surface::Find
            && (self.workspace.dirty || (!self.finder.assets && self.workspace.eye != Some(self.live.camera)))
        {
            self.refresh_find();
            self.workspace.eye = Some(self.live.camera);
            self.workspace.dirty = false;
        }
    }

    fn search_again(&mut self) {
        self.finder.cursor = 0;
        self.workspace.dirty = true;
        self.update_matches();
    }

    fn choose_result(&mut self, at: usize) -> Result<(), String> {
        self.choose_find(at)?;
        self.finder.cursor = at;
        self.workspace.from_find = true;
        self.show_surface(if self.finder.assets { "inspect" } else { "viewport" })
    }

    fn target_name(&self) -> String {
        if let Some(h) = self.selection {
            if self.extra.is_empty() {
                return self.row_name(h).unwrap_or_default();
            }
            return format!("{} objects", self.extra.len() + 1);
        }
        self.assets.selected_path().map_or_else(
            || self.scene_label().to_owned(),
            |p| p.rsplit('/').next().unwrap_or(p).to_owned(),
        )
    }

    fn scene_label(&self) -> &str {
        if self.scene_name.is_empty() {
            "Scene"
        } else {
            &self.scene_name
        }
    }

    fn selection_targets(&self) -> Value {
        self.selection_snapshot(usize::MAX)
    }

    fn selection_snapshot(&self, limit: usize) -> Value {
        array(
            self.selection
                .into_iter()
                .chain(self.extra.iter().copied())
                .take(limit)
                .filter_map(|h| {
                    let row = self.rows.iter().find(|r| r.handle == h)?;
                    Some(object([
                        ("id", string(format!("{}:{}", h.index(), h.generation()))),
                        ("handle", string(self.row_id(h, row.kind))),
                        ("name", string(&row.name)),
                        ("kind", string(row.kind)),
                    ]))
                })
                .collect(),
        )
    }

    fn request_subject(&self, scene_wide: bool) -> Subject {
        Subject {
            label: if scene_wide {
                self.scene_label().to_owned()
            } else {
                self.target_name()
            },
            scene: self.scene_name.clone(),
            selection: if scene_wide {
                array(vec![])
            } else {
                self.selection_targets()
            },
            asset: if scene_wide {
                Value::Null
            } else {
                self.assets.selected_path().map_or(Value::Null, string)
            },
            camera: self.camera_json(),
            recorded_pins: Value::Null,
            timeline: None,
            marked_cells: self.marked_cells_json(),
        }
    }

    fn ask(&mut self, text: &str) -> Result<(), String> {
        if self.tools.active() && !self.workspace.scene_ask {
            return Err("keep or discard the preview first".into());
        }
        if self.workspace.recording.has_audio() && self.workspace.microphone.is_none() {
            return Err("only the author can queue recorded audio".into());
        }
        if matches!(self.workspace.recording, audio::Recording::Active(_)) {
            return Err("stop recording before you queue the request".into());
        }
        let text = AskAgents::validate_request(
            text,
            self.workspace.recording.has_audio(),
            self.workspace.requests.len(),
        )?;
        self.workspace.serial = self.workspace.serial.checked_add(1).ok_or("Ask request ids exhausted")?;
        let request = Request {
            id: self.workspace.serial,
            text: text.into(),
            subject: self.workspace.recorded.take().unwrap_or_else(|| self.request_subject(false)),
            audio: self.workspace.recording.take_clip(),
        };
        self.workspace.requests.push(request);
        if self.workspace.scene_ask {
            self.workspace.clear_draft();
        } else {
            self.show_surface("viewport")?;
        }
        self.notify("Queued for agent");
        Ok(())
    }

    pub(super) fn notify(&mut self, text: &str) {
        text.clone_into(&mut self.workspace.notice);
        self.workspace.until = self.live.now_ms.saturating_add(4000);
    }

    fn acknowledge(&mut self, id: i64) -> Result<(), String> {
        let i = self
            .workspace
            .requests
            .iter()
            .position(|request| request.id == id)
            .ok_or("no pending request with that id")?;
        self.workspace.requests.remove(i);
        self.workspace.agents.forget(id);
        Ok(())
    }

    /// Offer a tool for its matching objects without interrupting the author's view.
    ///
    /// # Errors
    /// Reject stale targets and invalid controls before exposing a tool.
    pub fn agent_tool(&mut self, args: &Value) -> Result<Value, String> {
        self.register_tool(args)?;
        self.notify(
            if args.get("enabled").and_then(Value::as_bool) == Some(false) {
                "Tool added (inactive)"
            } else {
                "Agent tool ready"
            },
        );
        Ok(self.tools_json())
    }

    fn search_json(&self) -> Value {
        if self.workspace.surface != Surface::Find {
            return Value::Null;
        }
        let f = &self.finder;
        let (first, end) = self.result_range();
        let rows = f.hits[first..end]
            .iter()
            .map(|hit| {
                let target = match &hit.target {
                    Target::Object(h) => string(format!("{}:{}", h.index(), h.generation())),
                    Target::Asset(path) => string(path),
                };
                object([
                    ("target", target),
                    ("name", string(&hit.label)),
                    ("detail", string(&hit.detail)),
                    (
                        "meters",
                        hit.distance.map_or(Value::Null, |d| float(f64::from(d))),
                    ),
                ])
            })
            .collect();
        object([
            ("scope", string(if f.assets { "assets" } else { "scene" })),
            ("query", string(&f.query)),
            ("nearest", flag(f.nearest)),
            ("radius", f.radius.map_or(Value::Null, |n| float(f64::from(n)))),
            ("total", index(f.hits.len())),
            ("cursor", index(f.cursor)),
            ("offset", index(first)),
            ("rows", array(rows)),
        ])
    }

    pub(super) fn workspace_json(&self) -> Value {
        object([
            (
                "panel",
                string(if self.tools.active() {
                    "preview"
                } else if self.workspace.composing() {
                    "ask"
                } else {
                    self.workspace.surface.name()
                }),
            ),
            ("scene", string(&self.scene_name)),
            ("save_error", self.live.save_error.as_ref().map_or(Value::Null, string)),
            ("camera", self.camera_json()),
            (
                "play_menu",
                self.play_menu().map_or(Value::Null, PlayMenu::json),
            ),
            ("selection", self.selection_targets()),
            ("asset", self.assets.selected_path().map_or(Value::Null, string)),
            ("marked_cells", self.cell_context()),
            ("find", self.search_json()),
            ("recording", self.workspace.recording_status()),
            ("toolbar_ask", flag(self.workspace.scene_ask)),
            ("pinned_panels", self.pinned_json()),
            ("color_picker", self.palette_json()),
            ("submenu", self.submenu_json()),
            ("light_mode", self.light_mode_json(self.selection)),
            ("renaming", flag(self.workspace.rename.is_some())),
            ("agents", self.workspace.agents.roster()),
            ("ui", self.ui_status()),
            (
                "requests",
                array(
                    self.workspace
                        .requests
                        .iter()
                        .map(|r| r.json(self.agent_claim(r.id)))
                        .collect(),
                ),
            ),
            ("tools", self.tools_json()),
        ])
    }

    /// During a preview the displayed scene can include a drag or a temporary Before view.
    #[must_use]
    pub fn previewing(&self) -> bool {
        self.tools.active()
    }

    pub(super) fn drive_workspace(&mut self, action: &str, args: &Value) -> Result<(), String> {
        let text = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("missing {k}"))
        };
        match action {
            "workspace" => self.show_surface(text("panel")?),
            "ask" => self.ask(text("text")?),
            "cells" => self.drive_cells(args),
            "tool" => {
                let mut tool = args.clone();
                if let Value::Object(pairs) = &mut tool {
                    pairs.retain(|(k, _)| k != "do");
                }
                self.agent_tool(&tool).map(|_| ())
            }
            "find" => {
                let assets = match args
                    .get("scope")
                    .map(|_| text("scope"))
                    .transpose()?
                    .unwrap_or("scene")
                {
                    "assets" => true,
                    "scene" => false,
                    _ => return Err("scope needs scene or assets".into()),
                };
                let radius = args
                    .get("radius")
                    .map(|v| {
                        v.as_f64()
                            .filter(|d| *d > 0.0)
                            .ok_or_else(|| "radius must be positive".to_string())
                            .and_then(super::px)
                    })
                    .transpose()?;
                self.finder.query = args
                    .get("query")
                    .map(|_| text("query"))
                    .transpose()?
                    .unwrap_or("")
                    .into();
                self.finder.assets = assets;
                self.finder.radius = radius;
                self.finder.nearest = args.get("nearest").and_then(Value::as_bool).unwrap_or(true);
                self.finder.cursor = 0;
                self.show_surface("find")?;
                if let Some(n) = args.get("choose") {
                    self.choose_result(
                        n.as_u64()
                            .and_then(|n| usize::try_from(n).ok())
                            .ok_or("choose needs a result index")?,
                    )?;
                }
                Ok(())
            }
            "preview" => match text("action")? {
                "open" => self.begin_preview(&ToolChoice::Agent(text("name")?.into())),
                "set" => self.set_tool(
                    text("field")?,
                    args.get("value").and_then(Value::as_f64).ok_or("missing value")?,
                ),
                "before" => self.compare_tool(true),
                "after" => self.compare_tool(false),
                "all" => self.scope_tool(true),
                "this" => self.scope_tool(false),
                "pin" => self.pin_tool(
                    args.get("value")
                        .and_then(Value::as_bool)
                        .ok_or("pin needs a boolean")?,
                ),
                "keep" => self.end_preview(true),
                "discard" => self.end_preview(false),
                _ => Err("unknown preview action".into()),
            },
            _ => Err("unknown workspace action".into()),
        }
    }

    pub(super) fn begin_preview(&mut self, choice: &ToolChoice) -> Result<(), String> {
        self.open_tool(choice)?;
        if !self.workspace.scene_ask {
            self.workspace.clear_draft();
        }
        self.workspace.return_surface = Some((self.workspace.surface, self.workspace.scroll));
        // A position slider can move its target across the middle of the view.
        // Keep the controls on their original side for the whole preview.
        self.workspace.preview_origin = self.selection.and_then(|h| self.anchor(h));
        self.workspace.surface = Surface::Scene;
        self.workspace.scroll = 0;
        Ok(())
    }

    fn end_preview(&mut self, keep: bool) -> Result<(), String> {
        self.finish_tool(keep)?;
        self.notify(if keep { "Changes kept" } else { "Changes discarded" });
        Ok(())
    }
}
