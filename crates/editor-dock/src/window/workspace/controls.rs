use super::super::{inside, EditorInput, EditorKey};
use super::{Editor, Surface, ToolChoice};

#[derive(Clone, Debug)]
pub(super) struct Track {
    pub field: String,
    pub left: f32,
    pub width: f32,
    pub min: f64,
    pub max: f64,
    pub step: f64,
}

impl Track {
    pub(super) fn at(&self, x: f32) -> f64 {
        let value = self.min
            + (self.max - self.min) * f64::from(((x - self.left) / self.width).clamp(0.0, 1.0));
        super::super::custom::Range {
            min: self.min,
            max: self.max,
            step: self.step,
        }
        .snap(value)
    }
}

#[derive(Debug)]
pub(super) enum Act {
    Block,
    Close,
    Back,
    Show(&'static str),
    AskScene,
    Rename(super::super::SceneHandle),
    Panel(super::super::SceneHandle, super::pins::Action),
    Command(&'static str),
    Gizmo(&'static str),
    Meshes,
    Setting(crate::debug_panel::Setting),
    LightGizmos(bool),
    Antialias(&'static str),
    Scope(bool),
    Sort,
    Range,
    Refresh,
    Clear,
    Page(bool),
    Choose(usize),
    PlayChoice(usize),
    Bill(usize),
    Record,
    StopRecording,
    RemoveRecording,
    Send,
    AgentPage(usize),
    Cancel(i64),
    Start(ToolChoice),
    Adjust(Track),
    Component(String, genos_json::Value),
    Drag(super::components::Drag),
    Menu(Box<super::submenu::Trigger>),
    DismissMenu,
    MenuChoice(f64),
    ApplyAll(bool),
    Before(bool),
    Pin(bool),
    Finish(bool),
    ClearMarks,
    Cell(super::cell_panel::CellAction),
}

impl Editor {
    fn dismiss_workspace(&mut self) -> Result<(), String> {
        if self.tools.active() {
            return self.end_preview(true);
        }
        match self.workspace.surface {
            Surface::Scene => self.clear_selection(),
            Surface::Ask | Surface::Inspect | Surface::Find | Surface::Move | Surface::Settings | Surface::Cells => {
                self.show_surface("viewport")?;
            }
        }
        Ok(())
    }

    fn back_one_page(&mut self) -> Result<(), String> {
        if !self.tools.active() {
            let surface = self.workspace.surface;
            match surface {
                Surface::Ask => {
                    let (page, scroll) = self.workspace.ask_return.unwrap_or_default();
                    self.show_surface(page.name())?;
                    self.workspace.scroll = scroll;
                    return Ok(());
                }
                Surface::Inspect if self.selection.is_none() && self.workspace.from_find => {
                    return self.show_surface("find");
                }
                Surface::Scene if self.back_on_pin()? => return Ok(()),
                Surface::Scene
                | Surface::Find
                | Surface::Inspect
                | Surface::Move
                | Surface::Settings
                | Surface::Cells => (),
            }
        }
        self.dismiss_workspace()
    }

    fn page_results(&mut self, forward: bool) {
        let page = self.page_size();
        let cursor = self.finder.cursor / page * page;
        self.finder.cursor = if forward {
            (cursor + page).min(self.finder.hits.len().saturating_sub(1))
        } else {
            cursor.saturating_sub(page)
        };
    }

    pub(super) fn activate(&mut self, act: Act, x: f32, y: f32) -> Result<(), String> {
        self.walkthrough_action(&act);
        match act {
            Act::Block => (),
            Act::Close => self.dismiss_workspace()?,
            Act::Back => self.back_one_page()?,
            Act::Show(name) if self.workspace.surface.name() == name => self.dismiss_workspace()?,
            Act::Show(name) => self.show_surface(name)?,
            Act::AskScene => {
                if self.workspace.scene_ask || self.workspace.surface == Surface::Ask {
                    if !self.workspace.walking() {
                        self.workspace.clear_draft();
                        if self.workspace.surface == Surface::Ask {
                            self.show_surface("viewport")?;
                        }
                    }
                } else {
                    self.workspace.scene_ask = true;
                }
            }
            Act::Panel(handle, action) => self.panel_action(handle, action, [x, y])?,
            Act::LightGizmos(on) => self.set_light_gizmos(on),
            Act::Antialias(mode) => {
                if self.forced_antialias.is_none() {
                    self.set_antialias(mode)?;
                }
                self.panel.back();
                self.workspace.scroll = 0;
            }
            Act::Setting(setting) => {
                if self.panel.activate(setting, x) {
                    self.workspace.scroll = 0;
                }
            }
            Act::Command(id) => self.run(id)?,
            Act::Gizmo(mode) => {
                self.show_surface("move")?;
                self.set_gizmo_mode(mode)?;
            }
            Act::Meshes => self.open_mesh_drawer(true)?,
            Act::Scope(assets) => {
                self.finder.assets = assets;
                self.search_again();
            }
            Act::Range => {
                self.finder.radius = match self.finder.radius {
                    None => Some(10.0),
                    Some(n) if n < 20.0 => Some(50.0),
                    Some(n) if n < 100.0 => Some(250.0),
                    Some(_) => None,
                };
                self.search_again();
            }
            Act::Sort => {
                self.finder.nearest = !self.finder.nearest;
                self.search_again();
            }
            Act::Refresh => {
                self.assets.refresh();
                self.search_again();
            }
            Act::Clear => {
                self.finder.query.clear();
                self.search_again();
            }
            Act::ClearMarks => self.clear_marks(),
            Act::Cell(action) => self.cell_action(action),
            Act::Page(forward) => self.page_results(forward),
            Act::Choose(index) => self.choose_result(index)?,
            Act::PlayChoice(index) => self.choose_play_item(index),
            Act::Bill(row) => self.press_bill_row(row, x)?,
            Act::Rename(handle) => self.begin_name(handle)?,
            Act::Record => self.record_audio()?,
            Act::StopRecording => self.workspace.recording.stop(),
            Act::RemoveRecording => self.discard_audio(),
            Act::Send => self.ask(&self.workspace.draft.clone())?,
            Act::AgentPage(index) => self.workspace.agent_page = index,
            Act::Cancel(id) => self.acknowledge(id)?,
            Act::Start(tool) => self.begin_preview(&tool)?,
            Act::Adjust(track) => {
                self.set_tool(&track.field, track.at(x))?;
                self.workspace.slider = Some(track);
            }
            Act::Component(id, value) => self.write_binding(&id, &value)?,
            Act::Menu(trigger) => self.open_submenu(*trigger)?,
            Act::DismissMenu => self.dismiss_submenu()?,
            Act::MenuChoice(value) => self.choose_option(value)?,
            Act::Drag(mut drag) => {
                drag.update(x);
                self.workspace.component_drag = Some(drag);
            }
            Act::ApplyAll(all) => {
                self.scope_tool(all)?;
                self.commit_tool()?;
            }
            Act::Before(before) => self.compare_tool(before)?,
            Act::Pin(pinned) => self.pin_tool(pinned)?,
            Act::Finish(keep) => self.end_preview(keep)?,
        }
        Ok(())
    }

    fn type_query(&mut self, key: EditorKey) -> Result<(), String> {
        if self.workspace.group_input.is_some() && !self.workspace.composing() {
            self.type_group(key);
            return Ok(());
        }
        let find = !self.workspace.composing() && self.workspace.surface == Surface::Find;
        let text = if find {
            &mut self.finder.query
        } else {
            &mut self.workspace.draft
        };
        match key {
            EditorKey::Char(c)
                if !c.is_control() && text.chars().count() < if find { 100 } else { 500 } =>
            {
                text.push(c);
            }
            EditorKey::Backspace => {
                text.pop();
            }
            EditorKey::Enter if !find => return self.activate(Act::Send, 0.0, 0.0),
            EditorKey::Enter if !self.finder.hits.is_empty() => {
                return self.choose_result(self.finder.cursor)
            }
            EditorKey::Up if find => {
                self.finder.cursor = self.finder.cursor.saturating_sub(1);
                return Ok(());
            }
            EditorKey::Down if find => {
                self.finder.cursor =
                    (self.finder.cursor + 1).min(self.finder.hits.len().saturating_sub(1));
                return Ok(());
            }
            EditorKey::Left | EditorKey::Right if find => {
                return self.activate(Act::Scope(key == EditorKey::Right), 0.0, 0.0)
            }
            EditorKey::Clear => return self.dismiss_workspace(),
            EditorKey::Undo
            | EditorKey::UndoAgent
            | EditorKey::Redo
            | EditorKey::Delete
            | EditorKey::Duplicate
            | EditorKey::Frame
            | EditorKey::SelectParent
            | EditorKey::Move
            | EditorKey::Rotate
            | EditorKey::Scale
            | EditorKey::Char(_)
            | EditorKey::Enter
            | EditorKey::Up
            | EditorKey::Down
            | EditorKey::Left
            | EditorKey::Right
            | EditorKey::Find => return Ok(()),
        }
        if find {
            self.search_again();
        }
        Ok(())
    }

    fn scroll_workspace(&mut self, up: bool) {
        if self.workspace.surface == Surface::Find {
            self.page_results(!up);
        } else {
            let limit = self.scroll_limit();
            let value = &mut self.workspace.scroll;
            *value = if up {
                value.saturating_sub(1)
            } else {
                (*value + 1).min(limit)
            };
        }
    }

    fn drag_workspace_slider(&mut self, track: Track, input: &EditorInput) -> Result<(), String> {
        if !self.tools.active() {
            return Ok(());
        }
        if (input.x - self.live.last[0]).abs() > f32::EPSILON {
            if let Err(error) = self.set_tool(&track.field, track.at(input.x)) {
                if self.workspace.inline.is_some() {
                    self.finish_tool(false)?;
                }
                return Err(error);
            }
        }
        if input.buttons[0] {
            self.workspace.slider = Some(track);
        } else if let Some(handle) = self.workspace.inline {
            self.finish_inspector_light(handle)?;
        } else {
            self.commit_tool()?;
        }
        Ok(())
    }

    fn hit_panel(&mut self, input: &EditorInput, pressed: bool) -> Result<bool, String> {
        let (x, y) = (input.x, input.y);
        if pressed || input.wheel != 0.0 || input.buttons[1] || input.buttons[2] {
            let frame = self.workspace_frame();
            let card = frame.object_card;
            if let Some((_, action)) = frame.hits.into_iter().rev().find(|(r, _)| inside(*r, x, y))
            {
                if pressed {
                    if matches!(
                        action,
                        Act::Show("inspect" | "ask")
                            | Act::Bill(_)
                            | Act::Start(_)
                            | Act::Finish(_)
                            | Act::Back
                            | Act::Close
                            | Act::Send
                    ) {
                        self.remember_card(card);
                    }
                    self.activate(action, x, y)?;
                } else if input.wheel != 0.0 {
                    if self.workspace.scene_ask && self.toolbar_ask_rect().contains(x, y) {
                        let limit = self
                            .workspace
                            .requests
                            .len()
                            .saturating_sub(self.request_capacity());
                        let at = &mut self.workspace.ask_scroll;
                        *at = if input.wheel > 0.0 {
                            at.saturating_sub(1)
                        } else {
                            (*at + 1).min(limit)
                        };
                    } else if card.is_some_and(|r| r.contains(x, y))
                        || !self.scroll_pin(x, y, input.wheel > 0.)
                    {
                        self.scroll_workspace(input.wheel > 0.0);
                    }
                }
                return Ok(true);
            }
            if pressed && self.workspace.scene_ask && self.workspace.composing() {
                if !self.workspace.drafting() {
                    self.workspace.clear_draft();
                }
                return Ok(true);
            }
            if pressed
                && !self.tools.active()
                && !matches!(self.workspace.surface, Surface::Scene | Surface::Move | Surface::Cells)
            {
                self.remember_card(card);
                self.dismiss_workspace()?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(in crate::window) fn workspace_input(
        &mut self,
        input: &EditorInput,
        pressed: bool,
    ) -> Result<bool, String> {
        if self.workspace.pin_drag.is_some() && self.move_pinned_panel(input) {
            return Ok(true);
        }
        if self.workspace.submenu.is_some() && self.submenu_input(input, pressed)? {
            return Ok(true);
        }
        let x = input.x;
        if self.workspace.surface == Surface::Settings && self.panel.drag(x, input.buttons[0]) {
            return Ok(true);
        }
        if self.edit_name_input(input, pressed)? {
            return Ok(true);
        }
        if let Some(mut drag) = self.workspace.component_drag.take() {
            if !input.keys.contains(&EditorKey::Clear) && drag.matches(self) {
                drag.update(x);
                if input.buttons[0] {
                    self.workspace.component_drag = Some(drag);
                } else {
                    self.write_binding(&drag.binding, &genos_json::float(drag.value))?;
                }
            }
            return Ok(true);
        }
        if input.keys.contains(&EditorKey::Find) && !self.tools.active() {
            if self.workspace.scene_ask && self.workspace.composing() {
                if self.workspace.drafting() {
                    return Ok(true);
                }
                self.workspace.clear_draft();
            }
            self.show_surface(if self.workspace.surface == Surface::Find {
                "viewport"
            } else {
                "find"
            })?;
            return Ok(true);
        }
        self.update_matches();
        if pressed || !input.keys.is_empty() {
            self.live.note.clear();
        }
        if input.keys.contains(&EditorKey::Clear) {
            if self.workspace.inline.is_some() {
                self.finish_tool(false)?;
            } else if self.workspace.scene_ask && self.workspace.composing() {
                self.workspace.clear_draft();
            } else if self.workspace.group_input.is_some() || self.workspace.confirm_delete.is_some() {
                self.cell_action(super::cell_panel::CellAction::Cancel);
            } else if self.cells_open() && self.workspace.focus_group().is_some() {
                self.cell_action(super::cell_panel::CellAction::Back);
            } else if self.workspace.surface == Surface::Settings && self.panel.back() {
                self.workspace.scroll = 0;
            } else {
                let card = self.workspace_frame().object_card;
                self.remember_card(card);
                self.back_one_page()?;
            }
            return Ok(true);
        }
        if let Some(track) = self.workspace.slider.take() {
            self.drag_workspace_slider(track, input)?;
            return Ok(true);
        }
        if self.workspace.typing() {
            for key in &input.keys {
                self.type_query(*key)?;
                if !self.workspace.typing() {
                    return Ok(true);
                }
            }
        }
        if self.hit_panel(input, pressed)? {
            return Ok(true);
        }
        if self.tools.active() || self.workspace.typing() {
            return Ok(true);
        }
        if self.selection.is_none() && self.workspace.surface == Surface::Move {
            self.show_surface("viewport")?;
        }
        if self.selection.is_some()
            && input
                .keys
                .iter()
                .any(|key| matches!(key, EditorKey::Move | EditorKey::Rotate | EditorKey::Scale))
        {
            self.show_surface("move")?;
        }
        Ok(false)
    }

    pub(in crate::window) fn workspace_bill_pixel(&self, label: &str) -> Option<[f32; 2]> {
        self.workspace_frame()
            .inspector_rows
            .into_iter()
            .rev()
            .find(|(h, name, _)| *h == self.selection && name == label)
            .map(|(_, _, point)| point)
    }

    pub(super) fn pending_request(&self, at: usize) -> Option<(i64, String)> {
        let request = self.workspace.requests.iter().rev().nth(at)?;
        let mut label = String::new();
        if let Some(agent) = self.agent_claim(request.id) {
            label.push_str("Claimed by ");
            label.push_str(&agent);
            label.push_str("  /  ");
        }
        if let Some(clip) = &request.audio {
            label.push_str("Audio ");
            label.push_str(&super::audio::timer(clip.duration_ms()));
            label.push_str("  ");
        }
        label.push_str(&request.text);
        Some((request.id, label))
    }
}
