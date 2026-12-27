use super::super::{
    cells::{Grid, DETAIL_M},
    EditorKey,
};
use super::controls::Act;
use super::draw::{rect, Frame, BG, MINT, MUTED, SOFT, TEXT};
use super::paint::{GAP, TOP};
use super::{CellTask, Editor};
use crate::widgets::px;

#[derive(Debug)]
pub(super) enum CellAction {
    Choose(Grid),
    ToggleGrid,
    Child,
    Parent,
    Notes,
    Name,
    Rename,
    Update,
    Cancel,
    Save,
    Visibility(String),
    Description,
    Elevation,
    Recall(String),
    Confirm(String),
    Delete(String),
}

pub(in crate::window) struct NameEdit {
    text: String,
    original: Option<String>,
    action: &'static str,
    scroll_back: usize,
}

impl Editor {
    pub(super) fn cell_action(&mut self, action: CellAction) {
        use CellAction::{Cancel, Choose, Confirm, Delete, Name, Recall, Rename, Save, Update};
        if self
            .workspace
            .group_input
            .as_ref()
            .is_some_and(|edit| edit.action == "note")
            && !matches!(
                action,
                Cancel | Save | CellAction::ToggleGrid | CellAction::Visibility(_)
            )
        {
            self.notify("Save or cancel the cell note first");
            return;
        }
        if !matches!(action, Delete(_)) {
            self.workspace.confirm_delete = None;
        }
        let result = match action {
            CellAction::ToggleGrid => {
                self.workspace.world_grid.shown = !self.workspace.world_grid.shown;
                Ok(())
            }
            CellAction::Child => {
                let Some(parent) = self.workspace.active_group.clone() else {
                    return;
                };
                self.clear_marks();
                self.workspace.cell_task = CellTask::Subgroup(parent.clone());
                self.group_action("show", &parent, None)
            }
            CellAction::Notes => {
                let Some(name) = self.workspace.active_group.clone() else {
                    return;
                };
                if self.workspace.note_mode() {
                    self.group_action("recall", &name, None)
                } else {
                    self.workspace.cell_task = CellTask::Notes;
                    self.workspace.grid = Grid::Detail;
                    self.workspace.marked.clear();
                    self.group_action("show", &name, None)
                }
            }
            Choose(grid) => {
                if self.workspace.note_mode() && grid == Grid::Regional {
                    self.workspace.cell_task = CellTask::Mark;
                    self.workspace.group_input = None;
                }
                self.workspace.grid = grid;
                Ok(())
            }
            Name | Rename => {
                let original = self
                    .workspace
                    .active_group
                    .clone()
                    .filter(|_| matches!(action, Rename));
                self.workspace.group_input = Some(NameEdit {
                    scroll_back: 0,
                    text: original.clone().unwrap_or_default(),
                    action: if original.is_some() { "rename" } else { "save" },
                    original,
                });
                Ok(())
            }
            CellAction::Visibility(name) => {
                let show = !self.workspace.visible_groups.contains_key(&name);
                self.group_action(if show { "show" } else { "hide" }, &name, None)
            }
            CellAction::Description | CellAction::Elevation | CellAction::Parent => {
                self.edit_group_field(&action);
                Ok(())
            }
            Cancel => {
                self.workspace.group_input = None;
                Ok(())
            }
            Update => {
                let Some(name) = self.workspace.active_group.clone() else {
                    return;
                };
                self.group_action("update", &name, None)
                    .map(|()| self.notify("Group updated"))
            }
            Save => self.save_group_name(),
            Recall(name) => self.group_action("recall", &name, None),
            Confirm(name) => {
                self.workspace.confirm_delete = Some(name);
                Ok(())
            }
            Delete(name) => self.group_action("delete", &name, None).map(|()| {
                self.workspace.scroll = self.workspace.scroll.min(self.scroll_limit());
                self.notify("Group deleted");
            }),
        };
        if let Err(error) = result {
            self.notify(&error);
        }
    }

    fn edit_group_field(&mut self, action: &CellAction) {
        let Some(name) = self.workspace.active_group.clone() else {
            return;
        };
        let Some(group) = self.workspace.groups.get(&name) else {
            return;
        };
        let (action, text) = if matches!(action, CellAction::Parent) {
            ("parent", group.parent.clone().unwrap_or_default())
        } else if matches!(action, CellAction::Description) {
            ("description", group.description.clone())
        } else {
            (
                "elevation",
                group
                    .elevation_m
                    .map_or_else(String::new, |[a, b]| format!("{a} {b}")),
            )
        };
        self.workspace.group_input = Some(NameEdit {
            scroll_back: 0,
            action,
            text,
            original: Some(name),
        });
    }

    pub(in crate::window) fn pick_note(&mut self, cell: [i32; 2]) -> Result<(), String> {
        let ws = &mut self.workspace;
        if ws.group_input.is_some() {
            return Err("Save or cancel the current edit first".into());
        }
        let group = ws
            .active_group
            .as_ref()
            .and_then(|n| ws.groups.get(n))
            .ok_or("Choose a group")?;
        if !group.contains_detail(cell) {
            return Err("Choose a 256 m cell inside the group".into());
        }
        ws.marked.clear();
        ws.marked.detail.insert(cell);
        ws.scroll = 0;
        ws.group_input = Some(NameEdit {
            scroll_back: 0,
            original: ws.active_group.clone(),
            action: "note",
            text: group.notes.get(&cell).cloned().unwrap_or_default(),
        });
        Ok(())
    }

    fn save_group_name(&mut self) -> Result<(), String> {
        let Some(edit) = &self.workspace.group_input else {
            return Ok(());
        };
        let mut name = edit.text.trim().to_owned();
        if let Some(old) = edit.original.clone() {
            let action = edit.action;
            self.group_action(action, &old, Some(&name))?;
            if action != "rename" {
                name = old;
            }
        } else {
            self.group_action("save", &name, None)?;
        }
        self.workspace.scroll = self
            .group_rows()
            .iter()
            .position(|(n, _, _)| **n == name)
            .unwrap_or(0)
            .min(self.scroll_limit());
        self.notify("Group saved");
        Ok(())
    }

    pub(super) fn type_group(&mut self, key: EditorKey) {
        let max_scroll = self
            .workspace
            .group_input
            .as_ref()
            .filter(|e| e.action == "note")
            .map_or(0, |e| {
                self.workspace
                    .font
                    .lines(&e.text, (self.panel_width("cells").min(400.) - 41.).max(1.))
                    .len()
                    .saturating_sub(5)
            });
        let Some(edit) = self.workspace.group_input.as_mut() else {
            return;
        };
        if key == EditorKey::Up || key == EditorKey::Down {
            edit.scroll_back = if key == EditorKey::Up {
                (edit.scroll_back + 1).min(max_scroll)
            } else {
                edit.scroll_back.saturating_sub(1)
            };
            return;
        }
        edit.scroll_back = 0;
        if let EditorKey::Char(c) = key {
            if !c.is_control()
                && edit.text.chars().count()
                    < if edit.action == "note" {
                        1024
                    } else if edit.action == "description" {
                        160
                    } else {
                        48
                    }
            {
                edit.text.push(c);
            }
        } else if key == EditorKey::Backspace {
            edit.text.pop();
        } else if key == EditorKey::Enter {
            self.cell_action(CellAction::Save);
        }
    }

    pub(super) fn group_capacity(&self) -> usize {
        let details = self.details_height();
        (1..=7)
            .take_while(|n| px(*n) * 38. + 200. + details < self.viewport[1] - TOP)
            .count()
            .max(1)
    }

    pub(super) fn draw_cells(&self, ui: &mut Frame) {
        use CellAction::Choose;
        let ws = &self.workspace;
        let groups = &ws.groups;
        let rows = groups.len().min(self.group_capacity());
        let w = self.panel_width("cells").min(400.);
        let h = if ws.cell_m.is_none() {
            46.
        } else if ws.group_error.is_some() {
            136.
        } else {
            142. + self.details_height() + if rows > 0 { 32. + px(rows) * 38. } else { 0. }
        };
        let area = self.beside_ask(self.place_panel("cells", rect(GAP, TOP, w, h)));
        ui.panel(area);
        let x = area.x + 12.;
        let y = area.y + 7.;
        let width = w - 24.;
        ui.close(rect(x + width - 28., y, 30., 30.));
        let Some(cell_m) = ws.cell_m else {
            ui.text(rect(x, y, width - 40., 32.), "No terrain", MUTED, BG);
            return;
        };
        let count = ws.marked.len();
        ui.text(
            rect(x, y, width - 198., 32.),
            &ws.active_group.as_ref().map_or_else(
                || format!("{count} marked"),
                |name| format!("{count} marked   {name}"),
            ),
            TEXT,
            BG,
        );
        ui.button(
            rect(x + width - 190., y, 80., 32.),
            "Grid",
            Act::Cell(CellAction::ToggleGrid),
            if ws.world_grid.shown { MINT } else { SOFT },
        );
        if count > 0 || ws.pending_parent().is_some() || ws.note_mode() {
            ui.button(
                rect(x + width - 104., y, 68., 32.),
                "Clear",
                Act::ClearMarks,
                BG,
            );
        }
        let split = cell_m > DETAIL_M;
        let half = if split { (width - 6.) / 2. } else { width };
        let grid = |mode| if ws.grid == mode { MINT } else { SOFT };
        ui.button(
            rect(x, y + 39., half, 36.),
            &format!("{cell_m} m   ({})", ws.marked.regional.len()),
            Act::Cell(Choose(Grid::Regional)),
            grid(Grid::Regional),
        );
        if split {
            ui.button(
                rect(x + half + 6., y + 39., half, 36.),
                &format!("256 m   ({})", ws.marked.detail.len()),
                Act::Cell(Choose(Grid::Detail)),
                grid(Grid::Detail),
            );
        }
        let top = y + 84.;
        if let Some(error) = &ws.group_error {
            ui.text(rect(x, top, width, 34.), error, MUTED, BG);
            return;
        }
        self.draw_group_actions(ui, x, top, width);
        if rows == 0 {
            return;
        }
        self.draw_cell_details(ui, x, top, width);
        self.draw_group_rows(ui, x, top + self.details_height(), width, rows);
    }

    fn draw_cell_details(&self, ui: &mut Frame, x: f32, top: f32, width: f32) {
        let ws = &self.workspace;
        if let Some(group) = ws
            .active_group
            .as_ref()
            .and_then(|name| ws.groups.get(name))
        {
            let description = rect(x, top + 42., width, self.details_height() - 82.);
            let bg = if ui.hot(description) {
                super::draw::HOT
            } else {
                SOFT
            };
            ui.round(description, 7., bg);
            for (i, line) in self.description_lines().iter().enumerate() {
                ui.text(
                    rect(x + 8., description.y + 5. + 22. * px(i), width - 16., 22.),
                    line,
                    TEXT,
                    bg,
                );
            }
            if !ws.note_mode() {
                ui.hits
                    .push((description, Act::Cell(CellAction::Description)));
            }
            let label = group.elevation_m.map_or_else(
                || "Set elevation range (m)".into(),
                |[a, b]| format!("Elevation   {a} to {b} m"),
            );
            let tools = top + self.details_height() + 5.;
            ui.button(
                rect(x, tools - 40., width, 32.),
                &label,
                Act::Cell(CellAction::Elevation),
                SOFT,
            );
            let half = (width - 6.) / 2.;
            let parent = group
                .parent
                .as_ref()
                .map_or_else(|| "Set parent".to_owned(), |n| format!("Parent  {n}"));
            ui.button(
                rect(x, tools, half, 32.),
                &parent,
                Act::Cell(CellAction::Parent),
                SOFT,
            );
            if ws.cell_m.is_some_and(|m| m > DETAIL_M) {
                let label = if ws.note_mode() {
                    "Done notes".into()
                } else {
                    format!("Cell notes ({})", group.notes.len())
                };
                ui.button(
                    rect(x + half + 6., tools, half, 32.),
                    &label,
                    Act::Cell(CellAction::Notes),
                    if ws.note_mode() { MINT } else { SOFT },
                );
            }
        }
    }

    fn description_lines(&self) -> Vec<&str> {
        let ws = &self.workspace;
        let Some(group) = ws.active_group.as_ref().and_then(|n| ws.groups.get(n)) else {
            return vec![];
        };
        if ws.note_mode() {
            let Some(cell) = ws.marked.detail.first() else {
                return vec!["Click a 256 m cell to edit its note"];
            };
            let text = ws
                .group_input
                .as_ref()
                .filter(|e| e.action == "note")
                .map(|e| e.text.as_str())
                .or_else(|| group.notes.get(cell).map(String::as_str))
                .unwrap_or("");
            if text.is_empty() {
                return vec!["Enter a note for this cell"];
            }
            let lines = ws
                .font
                .lines(text, (self.panel_width("cells").min(400.) - 41.).max(1.));
            let end = lines
                .len()
                .saturating_sub(ws.group_input.as_ref().map_or(0, |edit| edit.scroll_back))
                .max(5)
                .min(lines.len());
            return lines[end.saturating_sub(5)..end].to_vec();
        }
        let description = ws
            .group_input
            .as_ref()
            .filter(|edit| edit.action == "description")
            .map_or(group.description.as_str(), |edit| edit.text.as_str());
        if description.is_empty() {
            return vec!["Add description"];
        }
        ws.font.lines(
            description,
            (self.panel_width("cells").min(400.) - 41.).max(1.),
        )
    }

    fn details_height(&self) -> f32 {
        match self.description_lines().len() {
            0 => 0.,
            n => 92. + px(n) * 22.,
        }
    }

    fn group_rows(&self) -> Vec<(&String, &super::super::cells::groups::Group, bool)> {
        let ws = &self.workspace;
        let mut rows: Vec<_> = ws
            .groups
            .iter()
            .map(|(name, group)| {
                let matches = Some(group.cell_m) == ws.cell_m
                    && group.cells.includes_mark(&ws.marked, group.cell_m);
                (name, group, matches)
            })
            .collect();
        rows.sort_by_cached_key(|(name, _, matches)| (!matches, self.group_path_names(name)));
        rows
    }

    fn draw_group_rows(&self, ui: &mut Frame, x: f32, top: f32, width: f32, rows: usize) {
        use CellAction::{Confirm, Delete, Recall};
        let ws = &self.workspace;
        let groups = &ws.groups;
        let start = ws.scroll.min(groups.len() - rows);
        let single = ws
            .marked
            .regional
            .first()
            .or_else(|| ws.marked.detail.first())
            .filter(|_| ws.marked.len() == 1);
        let title = if let Some([ix, iz]) = single {
            format!(
                "+ includes [{}, {}]   {}-{} of {}   Scroll",
                ix,
                iz,
                start + 1,
                start + rows,
                groups.len()
            )
        } else if rows < groups.len() {
            format!(
                "Groups   {}-{} of {}   Scroll",
                start + 1,
                start + rows,
                groups.len()
            )
        } else {
            "Groups".into()
        };
        ui.text(rect(x, top + 43., width, 30.), &title, MUTED, BG);
        for (i, (name, group, matches)) in self
            .group_rows()
            .into_iter()
            .skip(start)
            .take(rows)
            .enumerate()
        {
            let row = top + 75. + px(i) * 38.;
            let selected = ws.active_group.as_ref() == Some(name);
            let confirm = ws.confirm_delete.as_ref() == Some(name);
            if confirm {
                ui.button(
                    rect(x, row, 82., 33.),
                    "Delete",
                    Act::Cell(Delete(name.clone())),
                    SOFT,
                );
                ui.text(
                    rect(x + 88., row, width - 176., 33.),
                    &format!("Remove {name}?"),
                    TEXT,
                    BG,
                );
                ui.button(
                    rect(x + width - 82., row, 82., 33.),
                    "Cancel",
                    Act::Cell(CellAction::Cancel),
                    MINT,
                );
                continue;
            }
            let remove = 36.;
            let dirty = if selected && !ws.note_mode() && group.cells != ws.marked {
                "* "
            } else {
                ""
            };
            let membership = if matches { "+ " } else { "" };
            let depth = self.group_path_names(name).len() - 1;
            let inset = 14. * px(depth.min(6));
            let branch = if depth > 0 { "- " } else { "" };
            let label = format!("{membership}{dirty}{branch}{name}  ({})", group.cells.len());
            let visible = ws.visible_groups.get(name).copied();
            let sx = x + width - remove - 76.;
            ui.button(
                rect(sx, row, 70., 33.),
                if visible.is_some() { "Hide" } else { "Show" },
                Act::Cell(CellAction::Visibility(name.clone())),
                SOFT,
            );
            if let Some(i) = visible {
                ui.round(
                    rect(sx + 4., row + 4., 5., 25.),
                    2.,
                    super::draw::Color::Rgb(super::super::cells::group_color(i)),
                );
            }

            ui.button(
                rect(x + inset, row, width - remove - 82. - inset, 33.),
                &label,
                Act::Cell(Recall(name.clone())),
                if selected { MINT } else { SOFT },
            );
            ui.dismiss(
                rect(x + width - remove, row, remove, 33.),
                Act::Cell(Confirm(name.clone())),
            );
        }
    }

    fn draw_input(ui: &mut Frame, x: f32, top: f32, width: f32, edit: &NameEdit) {
        use CellAction::{Cancel, Save};
        let field = rect(x, top, width - 128., 36.);
        ui.round(field, 6., SOFT);
        let shown = if edit.text.is_empty() {
            match edit.action {
                "elevation" => "Min max (m), e.g. -5 800",
                "description" => "Description",
                "parent" => "Parent name or blank",
                "note" => "Cell note",
                _ => "Group name",
            }
            .into()
        } else {
            format!("{}|", ui.font.tail(&edit.text, field.w - 19.))
        };
        ui.text(
            rect(x + 7., top, field.w - 12., 36.),
            &shown,
            if edit.text.is_empty() { MUTED } else { TEXT },
            SOFT,
        );
        let label = if edit.action == "rename" {
            "Rename"
        } else {
            "Save"
        };
        ui.button(
            rect(x + width - 122., top, 82., 36.),
            label,
            Act::Cell(Save),
            MINT,
        );
        ui.dismiss(rect(x + width - 36., top, 36., 36.), Act::Cell(Cancel));
    }

    fn draw_group_actions(&self, ui: &mut Frame, x: f32, top: f32, width: f32) {
        use CellAction::{Name, Rename, Update};
        let ws = &self.workspace;
        if let Some(edit) = &ws.group_input {
            Self::draw_input(ui, x, top, width, edit);
        } else if ws.note_mode() {
            ui.text(
                rect(x, top, width, 36.),
                "Pick a cell to read or change its note",
                MUTED,
                BG,
            );
        } else if let Some(parent) = ws.pending_parent() {
            if ws.marked.is_empty() {
                ui.text(
                    rect(x, top, width, 36.),
                    &format!("Mark cells inside {parent}"),
                    MUTED,
                    BG,
                );
            } else {
                ui.button(
                    rect(x, top, width, 36.),
                    &format!("Save subgroup of {parent}"),
                    Act::Cell(Name),
                    MINT,
                );
            }
        } else if let Some(group) = ws
            .active_group
            .as_ref()
            .and_then(|name| ws.groups.get(name))
        {
            let third = (width - 18.) / 4.;
            if group.cells != ws.marked && !ws.marked.is_empty() {
                ui.button(rect(x, top, third, 36.), "Update", Act::Cell(Update), MINT);
            } else {
                ui.centered(
                    rect(x, top, third, 36.),
                    if ws.marked.is_empty() {
                        "Empty"
                    } else {
                        "Saved"
                    },
                    MUTED,
                    BG,
                );
            }
            ui.button(
                rect(x + third + 6., top, third, 36.),
                "Rename",
                Act::Cell(Rename),
                SOFT,
            );
            ui.button(
                rect(x + 2. * (third + 6.), top, third, 36.),
                "Subgroup",
                Act::Cell(CellAction::Child),
                SOFT,
            );
            if !ws.marked.is_empty() {
                ui.button(
                    rect(x + width - third, top, third, 36.),
                    "Save as",
                    Act::Cell(Name),
                    SOFT,
                );
            }
        } else if !ws.marked.is_empty() {
            ui.button(
                rect(x, top, width, 36.),
                "Save group",
                Act::Cell(Name),
                SOFT,
            );
        } else {
            ui.text(
                rect(x, top, width, 36.),
                if ws.world_grid.shown {
                    "Orange + marks ungrouped regions"
                } else {
                    "Click terrain to mark cells"
                },
                MUTED,
                BG,
            );
        }
    }
}
