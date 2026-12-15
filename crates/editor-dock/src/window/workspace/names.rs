//! A name edit belongs to a placed instance, including when another object is pinned.
use super::super::{EditorInput, EditorKey, SceneHandle};
use super::controls::Act;
use super::draw::{rect, Frame, BG, DARK, HOT, MINT, MUTED, SOFT, TEXT};
use super::{Editor, Rect};

pub(super) struct Edit {
    handle: SceneHandle,
    chars: Vec<char>,
    cursor: usize,
    selected: bool,
}

impl Edit {
    fn key(&mut self, key: EditorKey) {
        if self.selected
            && matches!(
                key,
                EditorKey::Char(_) | EditorKey::Backspace | EditorKey::Delete
            )
        {
            self.chars.clear();
            self.cursor = 0;
            self.selected = false;
        }
        match key {
            EditorKey::Char(c) if !c.is_control() && self.chars.len() < 128 => {
                self.chars.insert(self.cursor, c);
                self.cursor += 1;
            }
            EditorKey::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.chars.remove(self.cursor);
            }
            EditorKey::Delete if self.cursor < self.chars.len() => {
                self.chars.remove(self.cursor);
            }
            EditorKey::Left => {
                self.cursor = if self.selected {
                    0
                } else {
                    self.cursor.saturating_sub(1)
                };
                self.selected = false;
            }
            EditorKey::Right => {
                self.cursor = (self.cursor + 1).min(self.chars.len());
                self.selected = false;
            }
            EditorKey::Find
            | EditorKey::Undo
            | EditorKey::UndoAgent
            | EditorKey::Redo
            | EditorKey::Delete
            | EditorKey::Duplicate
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
            | EditorKey::Down => (),
        }
    }

    fn paint(&self, ui: &mut Frame, area: Rect) {
        let (ink, bg) = if self.selected {
            (DARK, MINT)
        } else {
            (TEXT, SOFT)
        };
        let prefix = self.chars[..self.cursor].iter().collect::<String>();
        let left = ui.font.tail(&prefix, area.w - 14.);
        let mut shown = left.to_string();
        shown.extend(&self.chars[self.cursor..]);
        ui.round(area, 5., bg);
        ui.text(
            rect(area.x + 5., area.y, area.w - 9., area.h),
            &shown,
            ink,
            bg,
        );
        if !self.selected {
            ui.box_at(
                rect(
                    area.x + 5. + ui.font.width(left),
                    area.y + (area.h - 17.) / 2.,
                    1.,
                    17.,
                ),
                MINT,
            );
        }
    }
}

impl Editor {
    pub(super) fn begin_name(&mut self, handle: SceneHandle) -> Result<(), String> {
        if self.tools.active() {
            return Err("Finish the current preview first".into());
        }
        if self.single_object() != Some(handle) {
            self.select(handle)?;
        }
        let chars = self.row_name(handle)?.chars().collect::<Vec<_>>();
        self.workspace.rename = Some(Edit {
            handle,
            cursor: chars.len(),
            chars,
            selected: true,
        });
        Ok(())
    }

    pub(super) fn edit_name_input(
        &mut self,
        input: &EditorInput,
        pressed: bool,
    ) -> Result<bool, String> {
        let Some(mut edit) = self.workspace.rename.take() else {
            return Ok(false);
        };
        if self.single_object() != Some(edit.handle) || input.keys.contains(&EditorKey::Clear) {
            return Ok(true);
        }
        for key in &input.keys {
            edit.key(*key);
        }
        if pressed || input.keys.contains(&EditorKey::Enter) {
            let name = edit.chars.iter().collect::<String>();
            if let Err(error) = self.rename(name.trim()) {
                self.workspace.rename = Some(edit);
                return Err(error);
            }
            self.live.note.clear();
            // Allow a click on another panel to focus it after committing the name.
            if pressed {
                let hit = self
                    .workspace_frame()
                    .hits
                    .into_iter()
                    .rev()
                    .find(|(r, _)| r.contains(input.x, input.y));
                return Ok(
                    !matches!(hit,Some((_,act)) if !matches!(act,Act::Rename(_) | Act::Block)),
                );
            }
        } else {
            self.workspace.rename = Some(edit);
        }
        Ok(true)
    }

    pub(super) fn draw_selection_name(&self, ui: &mut Frame, area: Rect) {
        if let Some(handle) = self.single_object() {
            self.draw_object_name(ui, area, handle, false);
        } else {
            ui.text(area, &self.target_name(), TEXT, BG);
        }
    }

    pub(super) fn draw_object_name(
        &self,
        ui: &mut Frame,
        area: Rect,
        h: SceneHandle,
        drag_header: bool,
    ) {
        let name = self.row_name(h).unwrap_or_default();
        if self.kind_of(Some(h)) == Some("model") && self.scene.models().any(|(id, model)| id==h && model.document().is_some()) {
            ui.text(area,&name,TEXT,BG);
            return;
        }
        if let Some(edit) = self.workspace.rename.as_ref().filter(|e| e.handle == h) {
            edit.paint(ui, area);
            ui.hits.push((area, Act::Block));
            return;
        }
        let text = rect(area.x, area.y, area.w - 27., area.h);
        ui.text(text, &name, TEXT, BG);
        let x = area.x + ui.font.width(&name).min(text.w) + 3.;
        let icon = rect(x, area.y + (area.h - 24.) / 2., 24., 24.);
        let hit = if drag_header { icon } else { area };
        let hot = ui.hot(hit);
        if hot {
            ui.round(icon, 5., HOT);
        }
        let ink = if hot { MINT } else { MUTED };
        for i in 0_i16..9 {
            let d = f32::from(i);
            ui.box_at(rect(icon.x + 6. + d, icon.y + 15. - d, 3., 3.), ink);
        }
        ui.box_at(rect(icon.x + 16., icon.y + 5., 3., 3.), ink);
        ui.box_at(rect(icon.x + 5., icon.y + 17., 2., 2.), ink);
        ui.hits.push((hit, Act::Rename(h)));
    }
}
