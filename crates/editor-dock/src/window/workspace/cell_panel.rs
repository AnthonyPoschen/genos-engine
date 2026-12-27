use super::super::{
    cells::{Grid, DETAIL_M, FINE_SIZES},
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
    Edit,
    Back,
    Children(bool),
    Child,
    Parent,
    Move(String),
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
        if self.workspace.group_input.as_ref().is_some()
            && !matches!(
                action,
                Cancel | Save | CellAction::ToggleGrid | CellAction::Visibility(_)
            )
        {
            self.notify("Save or cancel the current field first");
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
            CellAction::Back => self.leave_group(),
            CellAction::Children(show) => self.show_children(show),
            CellAction::Edit | CellAction::Child | CellAction::Notes => {
                self.begin_group_task(&action)
            }
            Choose(grid) => {
                if self.workspace.note_mode() && self.workspace.grid != grid {
                    self.workspace.marked.clear();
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
            CellAction::Parent => {
                self.workspace.cell_task = CellTask::Move;
                self.workspace.scroll = 0;
                Ok(())
            }
            CellAction::Move(parent) => {
                let Some(name) = self.workspace.active_group.clone() else {
                    return;
                };
                self.group_action("parent", &name, Some(&parent)).map(|()| {
                    self.workspace.cell_task = CellTask::Browse;
                    self.workspace.scroll = 0;
                })
            }
            CellAction::Description | CellAction::Elevation => {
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
            Recall(name) => {
                if self.workspace.pending_parent().is_some() && !self.workspace.marked.is_empty() {
                    self.notify("Save or cancel the new subgroup first");
                    return;
                }
                self.group_action("recall", &name, None)
            }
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

    fn show_children(&mut self, show: bool) -> Result<(), String> {
        let names: Vec<_> = self
            .group_rows()
            .into_iter()
            .map(|(n, _, _)| n.clone())
            .collect();
        names
            .iter()
            .try_for_each(|n| self.group_action(if show { "show" } else { "hide" }, n, None))
    }

    fn begin_group_task(&mut self, action: &CellAction) -> Result<(), String> {
        let ws = &mut self.workspace;
        let name = ws.active_group.clone().ok_or("Choose a group")?;
        let group = ws.groups.get(&name).ok_or("Unknown group")?;
        ws.grid = if !group.cells.regional.is_empty() && !matches!(action, CellAction::Notes) {
            Grid::Regional
        } else if !group.cells.regional.is_empty() && group.cell_m <= DETAIL_M {
            Grid::Fine(FINE_SIZES[0])
        } else if group.cells.detail.is_empty() && group.cells.regional.is_empty() {
            group
                .cells
                .fine
                .keys()
                .next_back()
                .copied()
                .map_or(Grid::Detail, Grid::Fine)
        } else {
            Grid::Detail
        };
        ws.scroll = 0;
        if matches!(action, CellAction::Child) {
            ws.marked.clear();
            ws.active_group = None;
            ws.cell_task = CellTask::Subgroup(name);
        } else if matches!(action, CellAction::Notes) {
            ws.marked.clear();
            ws.cell_task = CellTask::Notes;
        } else {
            ws.cell_task = CellTask::Mark;
        }
        Ok(())
    }

    fn leave_group(&mut self) -> Result<(), String> {
        let ws = &self.workspace;
        let current = ws.focus_group().cloned();
        let target = if matches!(ws.cell_task, CellTask::Browse) {
            current
                .as_ref()
                .and_then(|n| ws.groups.get(n)?.parent.clone())
        } else {
            current.clone()
        };
        if let Some(name) = target {
            self.group_action("recall", &name, None)?;
        } else {
            self.clear_marks();
        }
        self.workspace.scroll = self
            .group_rows()
            .iter()
            .position(|(name, _, _)| Some(*name) == current.as_ref())
            .unwrap_or(0)
            .min(self.scroll_limit());
        Ok(())
    }

    fn edit_group_field(&mut self, action: &CellAction) {
        let Some(name) = self.workspace.active_group.clone() else {
            return;
        };
        let Some(group) = self.workspace.groups.get(&name) else {
            return;
        };
        let (action, text) = if matches!(action, CellAction::Description) {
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
        let size = match ws.grid {
            Grid::Detail => 256,
            Grid::Fine(size) => size,
            Grid::Regional => return Err("Choose a smaller grid for notes".into()),
        };
        if !group.cells.contains_at(cell, size, group.cell_m) {
            return Err(format!("Choose a {size} m cell inside the group"));
        }
        ws.marked.clear();
        ws.marked.insert_local(size, cell);
        ws.scroll = 0;
        ws.group_input = Some(NameEdit {
            scroll_back: 0,
            original: ws.active_group.clone(),
            action: "note",
            text: group.notes.get(&(size, cell)).cloned().unwrap_or_default(),
        });
        Ok(())
    }

    fn save_group_name(&mut self) -> Result<(), String> {
        let Some(edit) = &self.workspace.group_input else {
            return Ok(());
        };
        let text = edit.text.trim().to_owned();
        if let Some(old) = edit.original.clone() {
            self.group_action(edit.action, &old, Some(&text))?;
        } else {
            let parent = self.workspace.pending_parent().cloned();
            self.group_action("save", &text, None)?;
            if let Some(owner) = parent {
                self.group_action("recall", &owner, None)?;
                self.workspace.scroll = self
                    .group_rows()
                    .iter()
                    .position(|(n, _, _)| **n == text)
                    .unwrap_or(0)
                    .min(self.scroll_limit());
            }
        }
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

    fn list_top(&self) -> f32 {
        if matches!(self.workspace.cell_task, CellTask::Move) {
            124.
        } else if self.workspace.browsing_group() {
            244. + 22. * px(self.description_lines().len())
        } else {
            127.
        }
    }

    pub(super) fn group_capacity(&self) -> usize {
        (1..=8)
            .take_while(|n| self.list_top() + 58. + 38. * px(*n) <= self.viewport[1] - TOP)
            .count()
            .max(1)
    }

    pub(super) fn group_count(&self) -> usize {
        self.group_rows().len()
    }

    fn cells_height(&self, rows: usize) -> f32 {
        let ws = &self.workspace;
        if ws.cell_m.is_none() {
            46.
        } else if ws.group_error.is_some() {
            136.
        } else if ws.note_mode() {
            166. + 22. * px(self.description_lines().len())
        } else if ws.browsing_group() || ws.pending_parent().is_some() {
            self.list_top() + 52. + 38. * px(rows)
        } else if rows > 0 {
            174. + px(rows) * 38.
        } else {
            142.
        }
    }

    pub(super) fn draw_cells(&self, ui: &mut Frame) {
        let ws = &self.workspace;
        let rows = self.group_count().min(self.group_capacity());
        let w = self.panel_width("cells").min(400.);
        let h = self.cells_height(rows);
        let area = self.beside_ask(self.place_panel("cells", rect(GAP, TOP, w, h)));
        ui.panel(area);
        let (x, y, width) = (area.x + 12., area.y + 7., w - 24.);
        ui.close(rect(x + width - 28., y, 30., 30.));
        let Some(size) = ws.cell_m else {
            ui.text(rect(x, y, width - 40., 32.), "No terrain", MUTED, BG);
            return;
        };
        if let Some(err) = &ws.group_error {
            ui.text(rect(x, y + 42., width, 36.), err, MUTED, BG);
            return;
        }
        if let Some(name) = ws.focus_group() {
            let label = if matches!(ws.cell_task, CellTask::Browse) {
                ws.groups[name]
                    .parent
                    .as_ref()
                    .map_or_else(|| "< All groups".into(), |p| format!("< {p}"))
            } else if ws.note_mode() {
                "< Done".into()
            } else {
                "< Cancel".into()
            };
            ui.button(
                rect(x, y, width - 128., 32.),
                &label,
                Act::Cell(CellAction::Back),
                SOFT,
            );
        } else {
            ui.text(
                rect(x, y, width - 198., 32.),
                &format!("{} marked", ws.marked.len()),
                TEXT,
                BG,
            );
            if !ws.marked.is_empty() {
                ui.button(
                    rect(x + width - 104., y, 68., 32.),
                    "Clear",
                    Act::ClearMarks,
                    BG,
                );
            }
        }
        let grid_x = if ws.focus_group().is_some() {
            width - 118.
        } else {
            width - 190.
        };
        ui.button(
            rect(x + grid_x, y, 80., 32.),
            "Grid",
            Act::Cell(CellAction::ToggleGrid),
            if ws.world_grid.shown { MINT } else { SOFT },
        );
        if let (CellTask::Move, Some(name)) = (&ws.cell_task, &ws.active_group) {
            ui.text(
                rect(x, y + 40., width, 32.),
                &format!("Move {name}"),
                MINT,
                BG,
            );
            if ws.groups[name].parent.is_some() {
                ui.button(
                    rect(x, y + 82., width, 32.),
                    "Move to top level",
                    Act::Cell(CellAction::Move(String::new())),
                    SOFT,
                );
            } else {
                ui.text(
                    rect(x, y + 82., width, 32.),
                    "Only groups covering every cell are listed",
                    MUTED,
                    BG,
                );
            }
        } else if ws.browsing_group() || ws.note_mode() {
            self.draw_focus(ui, x, y, width);
        } else {
            self.draw_picker(ui, x, y, width, size);
        }
        if !ws.note_mode() && (rows > 0 || ws.browsing_group() || ws.pending_parent().is_some()) {
            self.draw_group_rows(ui, x, y + self.list_top(), width, rows);
        }
    }

    fn draw_focus(&self, ui: &mut Frame, x: f32, y: f32, w: f32) {
        let ws = &self.workspace;
        let Some(name) = ws.active_group.as_ref() else {
            return;
        };
        let group = &ws.groups[name];
        let count = if ws.note_mode() {
            ws.marked.local_cells().next().map_or_else(
                || format!("{} m", ws.grid.metres(group.cell_m)),
                |(size, [a, b])| format!("{size} m   [{a}, {b}]"),
            )
        } else {
            format!("{} cells", group.cells.len())
        };
        let right = if ws.note_mode() { 185. } else { 102. };
        ui.text(rect(x, y + 40., w - right - 2., 34.), name, MINT, BG);
        ui.centered(rect(x + w - right, y + 40., right, 34.), &count, MUTED, BG);
        let top = y + 84.;
        let half = (w - 6.) / 2.;
        if let Some(edit) = &ws.group_input {
            Self::draw_input(ui, x, top, w, edit);
        } else if ws.note_mode() {
            self.draw_fine_picker(ui, x, top, w);
        } else {
            ui.button(
                rect(x, top, half, 36.),
                "Edit cells",
                Act::Cell(CellAction::Edit),
                SOFT,
            );
            ui.button(
                rect(x + half + 6., top, half, 36.),
                "+ New subgroup",
                Act::Cell(CellAction::Child),
                MINT,
            );
        }
        let lines = self.description_lines();
        let description = rect(x, top + 44., w, 12. + px(lines.len()) * 22.);
        let bg = if !ws.note_mode() && ui.hot(description) {
            super::draw::HOT
        } else {
            SOFT
        };
        ui.round(description, 7., bg);
        for (i, line) in lines.iter().enumerate() {
            ui.text(
                rect(x + 8., description.y + 6. + px(i) * 22., w - 16., 22.),
                line,
                TEXT,
                bg,
            );
        }
        if ws.note_mode() {
            return;
        }
        ui.hits
            .push((description, Act::Cell(CellAction::Description)));
        let t = description.y + description.h + 8.;
        let label = group.elevation_m.map_or_else(
            || "Set elevation".to_owned(),
            |[lo, hi]| format!("{lo} to {hi} m"),
        );
        ui.button(
            rect(x, t, half, 32.),
            &label,
            Act::Cell(CellAction::Elevation),
            SOFT,
        );
        if ws.cell_m.is_some_and(|m| m >= DETAIL_M) {
            ui.button(
                rect(x + half + 6., t, half, 32.),
                &format!("Cell notes ({})", group.notes.len()),
                Act::Cell(CellAction::Notes),
                SOFT,
            );
        }
        let third = (w - 12.) / 3.;
        for (i, (title, action)) in [
            ("Rename", CellAction::Rename),
            ("Move", CellAction::Parent),
            ("Save as", CellAction::Name),
        ]
        .into_iter()
        .enumerate()
        {
            ui.button(
                rect(x + px(i) * (third + 6.), t + 39., third, 32.),
                title,
                Act::Cell(action),
                BG,
            );
        }
    }

    fn draw_fine_picker(&self, ui: &mut Frame, x: f32, y: f32, w: f32) {
        let ws = &self.workspace;
        let base = if ws.cell_m.is_some_and(|m| m > DETAIL_M) {
            Some(Grid::Detail)
        } else {
            (!ws.note_mode()).then_some(Grid::Regional)
        };
        let width = if base.is_some() {
            (w - 16.) / 5.
        } else {
            (w - 12.) / 4.
        };
        let grids = base.into_iter().chain(FINE_SIZES.map(Grid::Fine));
        for (i, grid) in grids.enumerate() {
            let label = if i == 0 && !ws.note_mode() {
                "< 256 m".into()
            } else {
                format!("{} m", grid.metres(DETAIL_M))
            };
            ui.button(
                rect(x + px(i) * (width + 4.), y, width, 36.),
                &label,
                Act::Cell(CellAction::Choose(grid)),
                if ws.grid == grid { MINT } else { SOFT },
            );
        }
    }

    fn draw_picker(&self, ui: &mut Frame, x: f32, y: f32, w: f32, size: f32) {
        let ws = &self.workspace;
        if matches!(ws.grid, Grid::Fine(_)) {
            self.draw_fine_picker(ui, x, y + 39., w);
        } else {
            let half = if size > DETAIL_M {
                (w - 90.) / 2.
            } else if size >= DETAIL_M {
                w - 84.
            } else {
                w
            };
            for (dx, grid, metres, count) in [
                (0., Grid::Regional, size, ws.marked.regional.len()),
                (half + 6., Grid::Detail, DETAIL_M, ws.marked.detail.len()),
            ] {
                if dx > 0. && size <= DETAIL_M {
                    break;
                }
                ui.button(
                    rect(x + dx, y + 39., half, 36.),
                    &format!("{metres} m   ({count})"),
                    Act::Cell(CellAction::Choose(grid)),
                    if ws.grid == grid { MINT } else { SOFT },
                );
            }
            if size >= DETAIL_M {
                ui.button(
                    rect(x + w - 78., y + 39., 78., 36.),
                    "Fine >",
                    Act::Cell(CellAction::Choose(Grid::Fine(FINE_SIZES[0]))),
                    SOFT,
                );
            }
        }
        let top = y + 84.;
        let field = rect(x, top, w, 36.);
        if let Some(edit) = &ws.group_input {
            Self::draw_input(ui, x, top, w, edit);
        } else if let Some(parent) = ws.pending_parent() {
            if ws.marked.is_empty() {
                ui.text(field, &format!("Mark cells inside {parent}"), MUTED, BG);
            } else {
                ui.button(
                    field,
                    &format!("Save subgroup of {parent}"),
                    Act::Cell(CellAction::Name),
                    MINT,
                );
            }
        } else if let Some(name) = &ws.active_group {
            if ws.marked.is_empty() || ws.groups[name].cells == ws.marked {
                ui.text(field, &format!("Toggle cells to edit {name}"), MUTED, BG);
            } else {
                ui.button(
                    field,
                    &format!("Update {name}"),
                    Act::Cell(CellAction::Update),
                    MINT,
                );
            }
        } else if !ws.marked.is_empty() {
            ui.button(field, "Save group", Act::Cell(CellAction::Name), SOFT);
        } else {
            ui.text(
                field,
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

    fn description_lines(&self) -> Vec<&str> {
        let ws = &self.workspace;
        let Some(group) = ws.active_group.as_ref().and_then(|n| ws.groups.get(n)) else {
            return vec![];
        };
        if ws.note_mode() {
            let Some(cell) = ws.marked.local_cells().next() else {
                return vec!["Click to edit a note. Saved cells are green."];
            };
            let text = ws
                .group_input
                .as_ref()
                .filter(|e| e.action == "note")
                .map(|e| e.text.as_str())
                .or_else(|| group.notes.get(&cell).map(String::as_str))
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

    fn group_rows(&self) -> Vec<(&String, &super::super::cells::groups::Group, bool)> {
        let ws = &self.workspace;
        if ws.note_mode() || (ws.active_group.is_some() && !ws.browsing_group()) {
            return Vec::new();
        }
        let focus = ws.focus_group();
        let mut rows: Vec<_> = ws
            .groups
            .iter()
            .map(|(name, group)| {
                let matches = !ws.browsing_group()
                    && Some(group.cell_m) == ws.cell_m
                    && group.cells.includes_mark(&ws.marked, group.cell_m);
                (name, group, matches)
            })
            .filter(|(name, group, matches)| {
                if let (CellTask::Move, Some(owner)) = (&ws.cell_task, focus) {
                    let moving = &ws.groups[owner];
                    return moving.parent.as_ref() != Some(*name)
                        && !self.group_path_names(name).contains(&owner.as_str())
                        && moving.fits_inside(group);
                }
                group.parent.as_ref() == focus || (focus.is_none() && *matches)
            })
            .collect();
        rows.sort_by_cached_key(|(name, _, matches)| (!matches, self.group_path_names(name)));
        rows
    }

    fn draw_list_heading(
        &self,
        ui: &mut Frame,
        area: super::Rect,
        start: usize,
        rows: usize,
        total: usize,
        all: bool,
    ) {
        let (x, top, width) = (area.x, area.y, area.w);
        let ws = &self.workspace;
        if matches!(ws.cell_task, CellTask::Move) {
            ui.text(
                rect(x, top, width, 30.),
                if total == 0 {
                    "No other group contains these cells"
                } else {
                    "Choose a parent"
                },
                MUTED,
                BG,
            );
        } else if ws.focus_group().is_some() {
            let title = if total == 0 {
                "No subgroups yet".to_owned()
            } else if total > rows {
                format!("Subgroups   {}-{} of {}", start + 1, start + rows, total)
            } else {
                format!("Subgroups   {total}")
            };
            ui.text(rect(x, top, width - 108., 30.), &title, MUTED, BG);
            if total > 0 {
                ui.button(
                    rect(x + width - 100., top, 100., 30.),
                    if all { "Hide all" } else { "Show all" },
                    Act::Cell(CellAction::Children(!all)),
                    SOFT,
                );
            }
        } else {
            let single = ws
                .marked
                .regional
                .first()
                .or_else(|| ws.marked.detail.first())
                .filter(|_| ws.marked.len() == 1);
            let prefix = single.map_or_else(
                || "Groups".into(),
                |[x, z]| format!("+ includes [{x}, {z}]"),
            );
            let title = format!("{prefix}   {}-{} of {}", start + 1, start + rows, total);
            ui.text(rect(x, top, width, 30.), &title, MUTED, BG);
        }
    }

    fn draw_group_rows(&self, ui: &mut Frame, x: f32, top: f32, width: f32, rows: usize) {
        use CellAction::{Confirm, Recall};
        let ws = &self.workspace;
        let groups = self.group_rows();
        let start = ws.scroll.min(groups.len() - rows);
        let all = groups
            .iter()
            .all(|(n, _, _)| ws.visible_groups.contains_key(*n));
        self.draw_list_heading(ui, rect(x, top, width, 30.), start, rows, groups.len(), all);
        for (i, (name, group, matches)) in groups.into_iter().skip(start).take(rows).enumerate() {
            let row = top + 36. + px(i) * 38.;
            if matches!(ws.cell_task, CellTask::Move) {
                ui.button(
                    rect(x, row, width, 33.),
                    name,
                    Act::Cell(CellAction::Move(name.clone())),
                    SOFT,
                );
                continue;
            }
            if ws.confirm_delete.as_ref() == Some(name) {
                Self::draw_delete(ui, x, row, width, name);
                continue;
            }
            let remove = 36.;
            let membership = if matches { "+ " } else { "" };
            let children = ws
                .groups
                .values()
                .filter(|g| g.parent.as_ref() == Some(name))
                .count();
            let branch = if children == 0 {
                String::new()
            } else {
                format!("   > {children}")
            };
            let label = format!("{membership}{name}  ({}){branch}", group.cells.len());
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
                rect(x, row, width - remove - 82., 33.),
                &label,
                Act::Cell(Recall(name.clone())),
                SOFT,
            );
            ui.dismiss(
                rect(x + width - remove, row, remove, 33.),
                Act::Cell(Confirm(name.clone())),
            );
        }
    }

    fn draw_delete(ui: &mut Frame, x: f32, row: f32, width: f32, name: &str) {
        ui.button(
            rect(x, row, 82., 33.),
            "Delete",
            Act::Cell(CellAction::Delete(name.into())),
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
    }

    fn draw_input(ui: &mut Frame, x: f32, top: f32, width: f32, edit: &NameEdit) {
        use CellAction::{Cancel, Save};
        let field = rect(x, top, width - 128., 36.);
        ui.round(field, 6., SOFT);
        let shown = if edit.text.is_empty() {
            match edit.action {
                "elevation" => "Min max (m), e.g. -5 800",
                "description" => "Description",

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
}
