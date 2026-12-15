//! The color picker is a transient child of the row. It owns pointer input
//! until dismissed. Each gesture uses the same preview and undo path as light sliders.
use super::super::{color_value, EditorInput, EditorKey, FieldValue, SceneHandle};
use super::controls::Act;
use super::draw::{rect, Frame};
use super::paint::{GAP, TOP};
use super::picker::{self, Picker, Track};
use super::pins::Action;
use super::{view_rect, Editor, Rect};
use genos_json::{object, string, Value};

#[derive(Clone, Copy)]
pub(super) struct Palette {
    handle: SceneHandle,
    picker: Picker,
    expected: FieldValue,
    brightness: f64,
    drag: Option<Track>,
}

impl Editor {
    pub(super) fn light_picker(&self, h: SceneHandle) -> Option<Picker> {
        let rgb = self.light_rgb(h).ok()?;
        Some(Picker::new(self.inspector_light(h).picker_color(rgb)))
    }

    fn current_palette(&self) -> Option<Palette> {
        let p = self.workspace.palette?;
        (self.selection == Some(p.handle) && color_value(&self.scene, p.handle) == Some(p.expected))
            .then_some(p)
    }

    // An agent can replace an inspector while someone is using the picker.
    // Release the gesture if the owning row no longer exists on screen.
    pub(in crate::window) fn sync_palette(&mut self) -> Result<(), String> {
        if let Some(p) = self.workspace.palette {
            if !self
                .workspace_frame()
                .hits
                .iter()
                .any(|(_, a)| matches!(a, Act::Panel(h, Action::CloseColor) if *h == p.handle))
            {
                self.workspace.palette = None;
                if p.drag.is_some() && self.workspace.inline == Some(p.handle) {
                    self.finish_tool(false)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn palette_json(&self) -> Value {
        self.current_palette().map_or(Value::Null, |p| {
            object([
                (
                    "id",
                    string(format!("{}:{}", p.handle.index(), p.handle.generation())),
                ),
                ("hex", string(p.picker.hex())),
                ("dragging", genos_json::bool(p.drag.is_some())),
            ])
        })
    }

    pub(super) fn open_palette(&mut self, h: SceneHandle) -> Result<(), String> {
        let picker = self.light_picker(h).ok_or("No color on this light")?;
        self.workspace.palette = Some(Palette {
            handle: h,
            picker,
            expected: color_value(&self.scene, h).ok_or("Light is unavailable")?,
            brightness: self.inspector_light(h).sliders[0].value,
            drag: None,
        });
        Ok(())
    }

    // Prefer the side away from the lamp. In a narrow viewport use the space
    // below or above the triggering row without changing its parent's layout.
    fn palette_area(&self, row: Rect, h: SceneHandle) -> Rect {
        let [width, height] = self.viewport;
        let w = (width - 2. * GAP).clamp(1., 320.);
        let top = if height >= 300. { TOP } else { GAP };
        let ph = picker::height(height - top - GAP - 20.) + 20.;
        let left = row.x - 20. - w;
        let right = row.x + row.w + 20.;
        let point = self.anchor(h);
        let sides = if point.is_some_and(|[x, _]| x > row.x + row.w * 0.5) {
            [left, right]
        } else {
            [right, left]
        };
        let max_y = (height - GAP - ph).max(0.);
        let side = sides
            .into_iter()
            .find(|x| *x >= GAP && *x + w + GAP <= width);
        if let Some(x) = side {
            return rect(x, (row.y - 10.).max(top).min(max_y), w, ph);
        }
        let x = (row.x + row.w - w).max(GAP).min(width - GAP - w);
        let below = row.y + row.h + 8.;
        let above = row.y - ph - 8.;
        let y = if below <= max_y {
            below
        } else if above >= top {
            above
        } else {
            below.min(max_y)
        };
        rect(x, y, w, ph)
    }

    pub(super) fn draw_palette(&self, ui: &mut Frame) {
        let Some(p) = self.current_palette() else {
            return;
        };
        let Some((row, _)) = ui
            .hits
            .iter()
            .rev()
            .find(|(_, a)| matches!(a,Act::Panel(h, Action::Color) if *h==p.handle))
        else {
            return;
        };
        let r = self.palette_area(*row, p.handle);
        ui.hits.push((
            view_rect(self.viewport),
            Act::Panel(p.handle, Action::CloseColor),
        ));
        ui.panel(r);
        p.picker
            .draw(ui, rect(r.x + 4., r.y + 10., r.w - 8., r.h - 20.), p.handle);
    }

    pub(super) fn begin_pick(
        &mut self,
        h: SceneHandle,
        track: Track,
        x: f32,
        y: f32,
    ) -> Result<(), String> {
        if self.current_palette().is_none_or(|p| p.handle != h) {
            return Ok(());
        }
        self.begin_light_gesture(h, self.inspector_light(h))?;
        self.update_pick(h, track, x, y, true)
    }

    fn update_pick(
        &mut self,
        h: SceneHandle,
        track: Track,
        x: f32,
        y: f32,
        down: bool,
    ) -> Result<(), String> {
        let picker = track.at(x, y);
        let brightness = self
            .workspace
            .palette
            .ok_or("Color picker is closed")?
            .brightness;
        if let Err(error) = self.preview_color(h, picker.rgb(), brightness) {
            self.workspace.palette = None;
            self.finish_tool(false)?;
            return Err(error);
        }
        if !down {
            self.finish_inspector_light(h)?;
        }
        self.workspace.palette = Some(Palette {
            handle: h,
            picker,
            expected: color_value(&self.scene, h).ok_or("Light is unavailable")?,
            brightness,
            drag: down.then_some(track),
        });
        Ok(())
    }

    pub(super) fn palette_input(
        &mut self,
        input: &EditorInput,
        pressed: bool,
    ) -> Result<bool, String> {
        let Some(p) = self.current_palette() else {
            self.workspace.palette = None;
            return Ok(false);
        };
        if input.keys.contains(&EditorKey::Clear) || input.buttons[1] || input.buttons[2] {
            self.workspace.palette = None;
            if p.drag.is_some() && self.workspace.inline == Some(p.handle) {
                self.finish_tool(false)?;
            }
            return Ok(true);
        }
        if let Some(track) = p.drag {
            if self.workspace.inline == Some(p.handle) {
                if !input.buttons[0]
                    || self.live.last.map(f32::to_bits) != [input.x, input.y].map(f32::to_bits)
                {
                    self.update_pick(p.handle, track, input.x, input.y, input.buttons[0])?;
                }
            } else {
                self.workspace.palette = None;
            }
        } else if pressed {
            // Do not replay a dismissing click against the scene or the card underneath.
            let action = self
                .workspace_frame()
                .hits
                .into_iter()
                .rev()
                .find(|(r, _)| r.contains(input.x, input.y))
                .map(|(_, a)| a);
            if let Some(a @ Act::Panel(_, Action::Pick(_) | Action::CloseColor)) = action {
                self.activate(a, input.x, input.y)?;
            } else if !matches!(action, Some(Act::Block)) {
                self.workspace.palette = None;
            }
        }
        Ok(true)
    }
}
