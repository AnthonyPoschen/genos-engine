//! Each scene owns its pinned panels. Only a slider gesture takes the edit lock.
use super::super::{field_value, tools::Preview, EditorInput, EditorKey, FieldValue, SceneHandle};
use super::controls::{Act, Track};
use super::draw::{rect, Frame, BG, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::paint::{GAP, TOP};
use super::{Editor, Rect};
use genos_json::{array, bool as flag, float, object, string, Value};

mod paint;

#[cfg(test)]
mod tests;

pub(in crate::window) struct Panel {
    pub(in crate::window) handle: SceneHandle,
    origin: [f32; 2],
    light: Option<(FieldValue, Preview)>,
}

pub(super) struct Drag {
    pub(super) handle: SceneHandle,
    offset: [f32; 2],
    start: [f32; 2],
}

#[derive(Debug)]
pub(super) enum Action {
    Pin,
    Unpin,
    Close,
    Header,
    Inspect,
    Move,
    Ask,
    Adjust(Track),
}

impl Action {
    pub(super) fn label(&self) -> &str {
        match self {
            Self::Pin => "pin panel",
            Self::Unpin => "unpin panel",
            Self::Header => "focus panel",
            Self::Close => "close panel",
            Self::Inspect => "inspect",
            Self::Move => "move",
            Self::Ask => "ask",
            Self::Adjust(track) => &track.field,
        }
    }
}

pub(super) fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

fn pin_button(ui: &mut Frame, r: Rect, h: SceneHandle, pinned: bool) {
    let ink = if pinned || ui.hot(r) { MINT } else { MUTED };
    if ui.hot(r) {
        ui.round(r, 7., HOT);
    }
    let x = r.x + 15.;
    let y = r.y + 15.;
    ui.box_at(rect(x - 5., y - 8., 10., 2.), ink);
    if pinned {
        ui.box_at(rect(x - 4., y - 6., 8., 7.), ink);
    } else {
        for dx in [-4., 2.] {
            ui.box_at(rect(x + dx, y - 6., 2., 7.), ink);
        }
    }
    ui.box_at(rect(x - 5., y, 10., 2.), ink);
    ui.box_at(rect(x - 7., y + 2., 14., 2.), ink);
    ui.box_at(rect(x - 1., y + 4., 2., 5.), ink);
    ui.hits.push((
        r,
        Act::Panel(h, if pinned { Action::Unpin } else { Action::Pin }),
    ));
}

impl Editor {
    pub(super) fn single_object(&self) -> Option<SceneHandle> {
        self.selection.filter(|_| self.extra.is_empty())
    }

    pub(super) fn selection_pinned(&self) -> bool {
        self.tools
            .panels
            .iter()
            .any(|p| Some(p.handle) == self.single_object())
    }

    pub(super) fn draw_pin_button(&self, ui: &mut Frame, r: Rect, y: f32) {
        if let Some(h) = self.single_object() {
            pin_button(
                ui,
                rect(r.x + r.w - 74., r.y + y, 30., 30.),
                h,
                self.selection_pinned(),
            );
        }
    }

    fn pin_rect(&self, handle: SceneHandle, [x, y]: [f32; 2]) -> Rect {
        let w = self.panel_width("selection");
        let height = if self.kind_of(Some(handle)) == Some("light") {
            if self.viewport[0] < 760. {
                184.
            } else {
                197.
            }
        } else {
            126.
        };
        let right = (self.viewport[0] - w - GAP).max(0.);
        let bottom = (self.viewport[1] - height - GAP).max(0.);
        let left = x.max(GAP).min(right);
        let top = if left < self.panel_width("toolbar") + GAP {
            TOP
        } else {
            GAP
        };
        rect(left, y.max(top).min(bottom), w, height)
    }

    fn free_of_pins(&self, area: Rect) -> bool {
        self.tools
            .panels
            .iter()
            .all(|p| !overlap(area, self.pin_rect(p.handle, p.origin)))
    }

    // Keep transient Inspect, selection and tool panels out of the user's layout.
    pub(super) fn avoid_pins(&self, area: Rect) -> Rect {
        if self.free_of_pins(area) {
            return area;
        }
        let [w, h] = self.viewport;
        let right = w - area.w - GAP;
        let bottom = h - area.h - GAP;
        for x in [GAP, right, (w - area.w) * 0.5] {
            for y in [area.y, TOP, bottom] {
                let next = self.beside_ask(rect(x, y, area.w, area.h));
                if x >= 0. && y >= TOP && self.free_of_pins(next) {
                    return next;
                }
            }
        }
        area
    }

    fn next_pin(&self, handle: SceneHandle) -> [f32; 2] {
        let [w, h] = self.viewport;
        let first = self.pin_rect(handle, [w, GAP]);
        let mut occupied: Vec<_> = self
            .tools
            .panels
            .iter()
            .map(|p| self.pin_rect(p.handle, p.origin))
            .collect();
        let ask = self.toolbar_ask_rect();
        let narrow = first.x < ask.x + ask.w + GAP;
        if !narrow {
            // Leave the light icons visible when there is room beside the scene.
            occupied.extend(
                self.tools
                    .panels
                    .iter()
                    .map(|p| p.handle)
                    .chain([handle])
                    .filter_map(|item| self.anchor(item))
                    .map(|[x, y]| rect(x - 24., y - 24., 48., 48.)),
            );
        }
        if self.workspace.scene_ask || (narrow && ask.y + ask.h + first.h + 2. * GAP <= h) {
            occupied.push(ask);
        }
        let mut x = first.x;
        while x >= 0. {
            let mut area = self.pin_rect(handle, [x, GAP]);
            while area.y + area.h <= h {
                let Some(bottom) = occupied
                    .iter()
                    .filter(|r| overlap(**r, area))
                    .map(|r| r.y + r.h + GAP)
                    .max_by(f32::total_cmp)
                else {
                    return [area.x, area.y];
                };
                area.y = bottom;
            }
            x -= first.w + GAP;
        }
        // When every slot is occupied, leave previous headers exposed.
        let shift = crate::widgets::px(self.tools.panels.len() % 6) * 30.;
        [first.x - shift, first.y + shift]
    }

    fn cached_light(&self, panel: &Panel) -> Option<Preview> {
        let (previous, controls) = panel.light.as_ref()?;
        (field_value(&self.scene, panel.handle, "color") == Ok(*previous)).then(|| controls.clone())
    }

    pub(super) fn finish_pinned_light(&mut self, handle: SceneHandle) -> Result<(), String> {
        let controls = match self.keep_light() {
            Ok(controls) => controls,
            Err(error) => {
                self.finish_tool(false)?;
                return Err(error);
            }
        };
        if let Some(panel) = self.tools.panels.iter_mut().find(|p| p.handle == handle) {
            panel.light = field_value(&self.scene, handle, "color")
                .ok()
                .map(|v| (v, controls));
        }
        Ok(())
    }

    fn pin_object(&mut self, h: SceneHandle) -> Result<(), String> {
        if Some(h) != self.single_object() || self.selection_pinned() {
            return Err("Select one unpinned object".into());
        }
        let light = if self.tools.active() {
            if !self.tool_preview().is_some_and(|p| p.choice.built_in()) {
                return Err("Finish the current preview first".into());
            }
            let controls = self.keep_light()?;
            field_value(&self.scene, h, "color")
                .ok()
                .map(|v| (v, controls))
        } else {
            None
        };
        let origin = self.next_pin(h);
        self.tools.panels.push(Panel {
            handle: h,
            origin,
            light,
        });
        self.show_surface("viewport")
    }

    pub(super) fn panel_action(
        &mut self,
        h: SceneHandle,
        action: Action,
        [x, y]: [f32; 2],
    ) -> Result<(), String> {
        if matches!(action, Action::Pin) {
            return self.pin_object(h);
        }
        let i = self
            .tools
            .panels
            .iter()
            .position(|p| p.handle == h)
            .ok_or("Panel is no longer available")?;
        if matches!(action, Action::Unpin | Action::Close) {
            self.tools.panels.remove(i);
            if matches!(action, Action::Close)
                && Some(h) == self.single_object()
                && !self.tools.active()
                && !self.workspace.drafting()
            {
                self.clear_selection();
            }
            return Ok(());
        }
        if self.tools.active() {
            return Err("Finish the current preview first".into());
        }
        if Some(h) != self.single_object() {
            self.select(h)?;
        }
        let panel = self.tools.panels.remove(i);
        let area = self.pin_rect(h, panel.origin);
        let previous = self.cached_light(&panel);
        self.tools.panels.push(panel);
        match action {
            Action::Header => {
                self.workspace.pin_drag = Some(Drag {
                    handle: h,
                    offset: [x - area.x, y - area.y],
                    start: [area.x, area.y],
                });
            }
            Action::Inspect => self.show_surface("inspect")?,
            Action::Move => {
                self.show_surface("move")?;
                self.set_gizmo_mode("translate")?;
            }
            Action::Ask => self.show_surface("ask")?,
            Action::Adjust(track) => {
                self.resume_light(previous)?;
                if let Err(error) = self.set_tool(&track.field, track.at(x)) {
                    self.finish_tool(false)?;
                    return Err(error);
                }
                self.workspace.inline = Some(h);
                self.workspace.slider = Some(track);
            }
            Action::Pin | Action::Unpin | Action::Close => (),
        }
        Ok(())
    }

    pub(super) fn move_pinned_panel(&mut self, input: &EditorInput) -> bool {
        let Some(drag) = self.workspace.pin_drag.take() else {
            return false;
        };
        let cancel = input.keys.contains(&EditorKey::Clear);
        let r = self.pin_rect(
            drag.handle,
            [input.x - drag.offset[0], input.y - drag.offset[1]],
        );
        if let Some(panel) = self
            .tools
            .panels
            .iter_mut()
            .find(|p| p.handle == drag.handle)
        {
            panel.origin = if cancel { drag.start } else { [r.x, r.y] };
            if !cancel && input.buttons[0] {
                self.workspace.pin_drag = Some(drag);
            }
        }
        true
    }

    pub(super) fn pinned_json(&self) -> Value {
        array(
            self.tools
                .panels
                .iter()
                .map(|p| {
                    let r = self.pin_rect(p.handle, p.origin);
                    let anchor = self.anchor(p.handle);
                    object([
                        (
                            "id",
                            string(format!("{}:{}", p.handle.index(), p.handle.generation())),
                        ),
                        ("name", string(self.row_name(p.handle).unwrap_or_default())),
                        (
                            "kind",
                            string(self.kind_of(Some(p.handle)).unwrap_or("object")),
                        ),
                        ("active", flag(self.selection == Some(p.handle))),
                        (
                            "bounds",
                            array([r.x, r.y, r.w, r.h].map(|n| float(f64::from(n))).to_vec()),
                        ),
                        (
                            "anchor",
                            anchor.map_or(Value::Null, |v| {
                                array(v.map(|n| float(f64::from(n))).to_vec())
                            }),
                        ),
                    ])
                })
                .collect(),
        )
    }
}
