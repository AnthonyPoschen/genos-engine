//! The terrain editor owns tool selection. Each tool retains its own draft.
use super::{Editor, EditorInput, EditorKey, Rig, ScreenRect};
use genos_ui::Rect;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Scene,
    Cells,
    Terrain,
    Flora,
    Studio,
    Walk,
    Fly,
}

#[derive(Default)]
pub(super) struct Menu {
    enabled: bool,
    open: bool,
    previous: bool,
    held: bool,
    rows: Vec<Mode>,
    hits: Vec<Rect>,
    error: Option<String>,
}

impl Menu {
    fn input(&mut self, p: &mut EditorInput) -> Option<Mode> {
        let click = p.buttons[0] && !self.previous;
        self.previous = p.buttons[0];
        if !self.enabled {
            self.open = false;
            self.hits.clear();
            return None;
        }
        let hit = self.hits.iter().position(|r| r.contains(p.x, p.y));
        let mut selected = None;
        if self.open && p.keys.contains(&EditorKey::Clear) {
            p.keys.retain(|k| *k != EditorKey::Clear);
            self.open = false;
        } else if click && (self.open || hit == Some(0)) {
            self.held = true;
            self.error = None;
            selected = hit
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| self.rows.get(i))
                .copied();
            self.open = hit == Some(0) && !self.open;
        }
        if !p.buttons[0] {
            self.held = false;
        }
        if self.held || self.open {
            p.buttons = [false; 3];
            p.wheel = 0.;
        }
        selected
    }

    fn draw(&mut self, editor: &Editor, active: Mode, flora: bool, out: &mut Vec<ScreenRect>) {
        if !self.enabled {
            return;
        }
        let mut rows = Vec::new();
        self.rows.clear();
        let mut add = |mode, label| {
            self.rows.push(mode);
            rows.push((label, active == mode));
        };
        add(Mode::Scene, "Scene");
        add(Mode::Cells, "Cells");
        add(Mode::Terrain, "Terrain");
        if flora {
            add(Mode::Flora, "Flora    [B]");
            add(Mode::Studio, "Flora Studio");
        }
        add(Mode::Walk, "Walk");
        add(Mode::Fly, "Fly");
        let (paint, hits) = editor.paint_modes(self.open, &rows, self.error.as_deref());
        self.hits = hits;
        out.extend(paint.into_iter().map(|p| ScreenRect {
            x: p.x,
            y: p.y,
            w: p.w,
            h: p.h,
            color: p.color,
        }));
    }
}

impl Rig {
    pub(super) fn mode_input(
        &mut self,
        p: &mut EditorInput,
        pic: genos_gizmo::Picture,
        visible: bool,
        focused: bool,
    ) {
        self.modes.enabled = visible;
        if !focused {
            self.modes.open = false;
            self.modes.previous = false;
            self.modes.held = false;
            self.modes.hits.clear();
            return;
        }
        if let Some(mode) = self.modes.input(p) {
            if let Err(err) = self.select_mode(mode, pic) {
                self.modes.error = Some(err);
                self.modes.open = true;
            }
        }
    }

    fn select_mode(&mut self, mode: Mode, pic: genos_gizmo::Picture) -> Result<(), String> {
        match mode {
            Mode::Walk | Mode::Fly => {
                return self.editor.drive_on_terrain(
                    if mode == Mode::Walk {
                        r#"{"do":"camera","mode":"walk"}"#
                    } else {
                        r#"{"do":"camera","mode":"free"}"#
                    },
                    &|eye| self.live.survey_height(eye),
                );
            }
            Mode::Cells => self.editor.show_cells()?,
            _ => self.editor.run("viewport")?,
        }
        if mode == Mode::Studio {
            self.brush.open_studio(&self.live)?;
        }
        if mode == Mode::Terrain {
            self.grades.open(&mut self.live, pic)?;
        } else {
            self.grades.active = false;
        }
        if self.brush.active != matches!(mode, Mode::Flora | Mode::Studio) {
            self.brush.toggle();
        }
        Ok(())
    }

    pub(super) fn draw_modes(
        &mut self,
        out: &mut Vec<ScreenRect>,
        lines: &mut Vec<genos_render::ScreenLine>,
    ) {
        let active = if self.editor.cells_open() {
            Mode::Cells
        } else if self.brush.active {
            Mode::Flora
        } else if self.grades.active {
            Mode::Terrain
        } else {
            Mode::Scene
        };
        self.modes.draw(
            &self.editor,
            active,
            self.live.terrain_grass().is_some(),
            out,
        );
        if self.modes.open {
            // The renderer draws strokes over text. Keep unrelated outlines.
            if let Some(first) = self.modes.hits.get(1) {
                let last = self.modes.hits.last().unwrap_or(first);
                lines.retain(|line| {
                    line.a[0].max(line.b[0]) < first.x - 6.
                        || line.a[0].min(line.b[0]) > first.x + first.w + 6.
                        || line.a[1].max(line.b[1]) < first.y - 6.
                        || line.a[1].min(line.b[1]) > last.y + last.h + 6.
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(menu: &mut Menu, x: f32, y: f32) -> Option<Mode> {
        let mut pointer = EditorInput {
            x,
            y,
            buttons: [true, false, false],
            ..Default::default()
        };
        let row = menu.input(&mut pointer);
        assert!(!pointer.buttons[0], "the scene received a mode selection");
        menu.input(&mut pointer);
        row
    }

    #[test]
    fn choose_flora_and_studio_from_the_toolbar() {
        let mut editor = Editor::new();
        editor.set_viewport([1280., 720.]);
        editor.set_scene_name("ae-veyra");
        editor.set_workspace_font(&genos_ui::desktop_face());
        editor.set_play_available(true);
        let mut menu = Menu {
            enabled: true,
            ..Default::default()
        };
        let mut out = Vec::new();
        menu.draw(&editor, Mode::Scene, true, &mut out);
        let top = menu.hits[0];
        let x = top.x + 32.;
        for (offset, mode) in [
            (76., Mode::Scene),
            (112., Mode::Cells),
            (148., Mode::Terrain),
            (184., Mode::Flora),
            (220., Mode::Studio),
            (256., Mode::Walk),
            (292., Mode::Fly),
        ] {
            assert!(click(&mut menu, x, top.y + 20.).is_none());
            out.clear();
            menu.draw(&editor, Mode::Flora, true, &mut out);

            assert_eq!(click(&mut menu, x, top.y + offset), Some(mode));
            assert!(!menu.open);
        }
        click(&mut menu, x, top.y + 20.);
        menu.draw(&editor, Mode::Scene, false, &mut out);
        assert_eq!(click(&mut menu, x, top.y + 184.), Some(Mode::Walk));
        click(&mut menu, x, top.y + 20.);
        click(&mut menu, 10., 600.);
        assert!(!menu.open);
    }
}
