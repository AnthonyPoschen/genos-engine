//! Each scene owns its pinned panels. Only a slider gesture takes the edit lock.
use super::super::{field_value, tools::Preview, EditorInput, EditorKey, FieldValue, SceneHandle};
use super::controls::{Act, Track};
use super::draw::{rect, Frame, BG, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::paint::{GAP, TOP};
use super::{Editor, OrbitCamera, Rect};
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
    handle: SceneHandle,
    offset: [f32; 2],
    start: Rect,
    card: Option<&'static str>,
    moved: bool,
    previous: Option<Placement>,
}

impl Drag {
    pub(super) fn pinned_handle(&self) -> Option<SceneHandle> {
        self.card.is_none().then_some(self.handle)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Placement {
    handle: SceneHandle,
    camera: OrbitCamera,
    card: &'static str,
    origin: [f32; 2],
}

impl Placement {
    pub(super) fn matches(&self, editor: &Editor) -> bool {
        editor.single_object() == Some(self.handle) && editor.camera() == self.camera
    }
}

#[derive(Debug)]
pub(super) enum Action {
    Pin([f32; 2]),
    Unpin,
    Close,
    Header,
    Reposition(&'static str, Rect),
    Inspect,
    Move,
    Ask,
    Adjust(Track),
}

impl Action {
    pub(super) fn label(&self) -> &str {
        match self {
            Self::Pin(_) => "pin panel",
            Self::Unpin => "unpin panel",
            Self::Header => "focus panel",
            Self::Reposition(_, _) => "position panel",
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

fn pin_button(ui: &mut Frame, r: Rect, h: SceneHandle, action: Action) {
    let pinned = matches!(action, Action::Unpin);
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
    ui.hits.push((r, Act::Panel(h, action)));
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
                if self.selection_pinned() {
                    Action::Unpin
                } else {
                    Action::Pin([r.x, r.y])
                },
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
        self.bound_card(rect(x, y, w, height))
    }

    fn bound_card(&self, area: Rect) -> Rect {
        let Rect { x, y, w, h } = area;
        let right = (self.viewport[0] - w - GAP).max(0.);
        let bottom = (self.viewport[1] - h - GAP).max(0.);
        let left = x.max(GAP).min(right);
        let top = if left < self.panel_width("toolbar") + GAP {
            TOP
        } else {
            GAP
        };
        rect(left, y.max(top).min(bottom), w, h)
    }

    pub(super) fn panel_header(&self, ui: &mut Frame, name: &'static str, area: Rect) {
        ui.panel(area);
        if let Some(h) = self.single_object() {
            let head = Rect { h: 46., ..area };
            ui.hits
                .push((head, Act::Panel(h, Action::Reposition(name, area))));
        }
    }

    pub(super) fn card_position(&self, name: &str, area: Rect) -> Rect {
        let Some(handle) = self.single_object().filter(|_| name != "ask") else {
            return self.avoid_pins(self.beside_ask(area));
        };
        // Reserve the pinned height up front so expanding a light never pushes its header up.
        let pin = self.pin_rect(handle, [area.x, area.y]);
        let space = Rect {
            w: area.w.max(pin.w),
            h: area.h.max(pin.h),
            ..area
        };
        let placed = self
            .workspace
            .placement
            .as_ref()
            .filter(|p| p.card == name && p.matches(self));
        let r = if let Some(p) = placed {
            self.beside_ask(self.bound_card(Rect {
                x: p.origin[0],
                y: p.origin[1],
                ..space
            }))
        } else {
            self.avoid_pins(self.beside_ask(self.bound_card(space)))
        };
        Rect {
            x: r.x,
            y: r.y,
            ..area
        }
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
        // Try the other side at the object's height before using space under Ask.
        for y in [area.y, bottom, TOP] {
            for x in [right, GAP, (w - area.w) * 0.5] {
                let next = self.beside_ask(rect(x, y, area.w, area.h));
                if x >= 0. && y >= TOP && self.free_of_pins(next) {
                    return next;
                }
            }
        }
        area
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

    fn pin_object(&mut self, h: SceneHandle, origin: [f32; 2]) -> Result<(), String> {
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
        self.workspace.placement = None;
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
        if let Action::Pin(origin) = action {
            return self.pin_object(h, origin);
        }
        if let Action::Reposition(card, area) = action {
            self.start_panel_drag(h, area, [x, y], Some(card));
            return Ok(());
        }
        let i = self
            .tools
            .panels
            .iter()
            .position(|p| p.handle == h)
            .ok_or("Panel is no longer available")?;
        if matches!(action, Action::Unpin | Action::Close) {
            let panel = self.tools.panels.remove(i);
            if matches!(action, Action::Unpin) && self.single_object() == Some(h) {
                let current = self.pin_rect(h, panel.origin);
                self.workspace.placement = Some(Placement {
                    handle: h,
                    camera: self.camera(),
                    card: "selection",
                    origin: [current.x, current.y],
                });
            }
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
            Action::Header => self.start_panel_drag(h, area, [x, y], None),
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
            Action::Reposition(_, _) | Action::Pin(_) | Action::Unpin | Action::Close => (),
        }
        Ok(())
    }

    fn start_panel_drag(
        &mut self,
        handle: SceneHandle,
        start: Rect,
        [x, y]: [f32; 2],
        card: Option<&'static str>,
    ) {
        self.workspace.pin_drag = Some(Drag {
            handle,
            offset: [x - start.x, y - start.y],
            start,
            card,
            moved: false,
            previous: self.workspace.placement,
        });
    }

    pub(super) fn move_pinned_panel(&mut self, input: &EditorInput) -> bool {
        let Some(mut drag) = self.workspace.pin_drag.take() else {
            return false;
        };
        let cancel = input.keys.contains(&EditorKey::Clear);
        let [x, y] = [input.x - drag.offset[0], input.y - drag.offset[1]];
        drag.moved |= (x - drag.start.x).abs().max((y - drag.start.y).abs()) >= 4.;
        if let Some(card) = drag.card {
            if self.single_object() != Some(drag.handle) {
                return true;
            }
            if cancel {
                self.workspace.placement = drag.previous;
            } else if drag.moved {
                self.workspace.placement = Some(Placement {
                    handle: drag.handle,
                    camera: self.camera(),
                    card,
                    origin: [x, y],
                });
            }
        } else if drag.moved {
            let r = if cancel {
                drag.start
            } else {
                self.pin_rect(drag.handle, [x, y])
            };
            if let Some(panel) = self
                .tools
                .panels
                .iter_mut()
                .find(|p| p.handle == drag.handle)
            {
                panel.origin = [r.x, r.y];
            }
        }
        if !cancel && input.buttons[0] {
            self.workspace.pin_drag = Some(drag);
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
