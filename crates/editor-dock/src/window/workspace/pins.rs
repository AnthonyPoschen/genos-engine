//! Each scene owns its pinned panels. Only a slider gesture takes the edit lock.
use super::super::{
    field_value, tools::Preview, tuning::RowAct, EditorInput, EditorKey, FieldValue, SceneHandle,
};
use super::controls::{Act, Track};
use super::draw::{rect, Frame, BG, HOT, MINT, MUTED};
use super::paint::{GAP, TOP};
use super::{Editor, OrbitCamera, Rect, Surface, ToolChoice};
use genos_json::{array, bool as flag, float, object, string, Value};

mod paint;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Selection,
    Inspect,
    Light { from_inspect: bool },
}

pub(in crate::window) struct Panel {
    pub(in crate::window) handle: SceneHandle,
    origin: [f32; 2],
    page: Page,
    pub(super) scroll: usize,
    light: Option<(FieldValue, Preview)>,
}

pub(super) struct Drag {
    handle: SceneHandle,
    offset: [f32; 2],
    start: Rect,
    pinned: bool,
    moved: bool,
    previous: Option<Placement>,
}

impl Drag {
    pub(super) fn pinned_handle(&self) -> Option<SceneHandle> {
        self.pinned.then_some(self.handle)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Placement {
    handle: SceneHandle,
    camera: OrbitCamera,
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
    Reposition(Rect),
    Back,
    Bill(usize),
    Start(ToolChoice),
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
            Self::Reposition(_) => "position panel",
            Self::Back => "back",
            Self::Bill(_) => "inspect row",
            Self::Start(tool) => tool.label(),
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

    pub(super) fn card_buttons(
        &self,
        ui: &mut Frame,
        r: Rect,
        pin: Option<SceneHandle>,
        can_pin: bool,
    ) {
        ui.dismiss(
            rect(r.x + r.w - 40., r.y + 9., 30., 30.),
            pin.map_or(Act::Close, |h| Act::Panel(h, Action::Close)),
        );
        if can_pin {
            if let Some(h) = pin.or_else(|| self.single_object()) {
                pin_button(
                    ui,
                    rect(r.x + r.w - 74., r.y + 9., 30., 30.),
                    h,
                    if pin.is_some() || self.selection_pinned() {
                        Action::Unpin
                    } else {
                        Action::Pin([r.x, r.y])
                    },
                );
            }
        }
    }

    pub(super) fn pin_rect(&self, panel: &Panel) -> Rect {
        let h = Some(panel.handle);
        let (name, height) = match panel.page {
            Page::Selection => ("selection", self.selection_height(self.tools_for(h).len())),
            Page::Inspect => ("inspect", self.inspect_height(self.bill_for(h, 1).len())),
            Page::Light { .. } => ("preview", 79. + 2. * self.light_row_height()),
        };
        self.bound_card(rect(
            panel.origin[0],
            panel.origin[1],
            self.panel_width(name),
            height,
        ))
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

    pub(super) fn panel_header(&self, ui: &mut Frame, area: Rect, pin: Option<SceneHandle>) {
        ui.panel(area);
        let head = Rect { h: 46., ..area };
        if let Some(h) = pin {
            ui.hits.push((head, Act::Panel(h, Action::Header)));
        } else if let Some(h) = self.single_object() {
            ui.object_card = Some(area);
            ui.hits
                .push((head, Act::Panel(h, Action::Reposition(area))));
        }
    }

    // Start the next page at the visible corner, including any clamp on the previous page.
    pub(super) fn remember_card(&mut self, area: Option<Rect>) {
        let (Some(handle), Some(r)) = (self.single_object(), area) else {
            return;
        };
        let origin = [r.x, r.y];
        if let Some(panel) = self.tools.panels.iter_mut().find(|p| p.handle == handle) {
            panel.origin = origin;
        }
        self.workspace.placement = Some(Placement {
            handle,
            camera: self.camera(),
            origin,
        });
    }

    pub(super) fn card_position(&self, area: Rect) -> Rect {
        if let Some(p) = self.workspace.placement.filter(|p| p.matches(self)) {
            return self.beside_ask(self.bound_card(Rect {
                x: p.origin[0],
                y: p.origin[1],
                ..area
            }));
        }
        let area = if self.single_object().is_some() {
            self.bound_card(area)
        } else {
            area
        };
        self.avoid_pins(self.beside_ask(area))
    }

    fn free_of_pins(&self, area: Rect) -> bool {
        self.tools
            .panels
            .iter()
            .all(|p| !overlap(area, self.pin_rect(p)))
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

    pub(super) fn back_on_pin(&mut self) -> Result<bool, String> {
        if let Some(h) = self.single_object() {
            if self
                .tools
                .panels
                .iter()
                .any(|p| p.handle == h && p.page != Page::Selection)
            {
                self.panel_action(h, Action::Back, self.live.last)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn scroll_pin(&mut self, x: f32, y: f32, up: bool) -> bool {
        let Some(i) = self
            .tools
            .panels
            .iter()
            .rposition(|p| self.pin_rect(p).contains(x, y))
        else {
            return false;
        };
        let panel = &self.tools.panels[i];
        let h = Some(panel.handle);
        let limit = match panel.page {
            Page::Selection => self.tools_for(h).len().saturating_sub(self.tool_capacity()),
            Page::Inspect => self
                .bill_for(h, 1)
                .len()
                .saturating_sub(self.bill_capacity_visible()),
            Page::Light { .. } => return true,
        };
        let at = &mut self.tools.panels[i].scroll;
        *at = if up {
            at.saturating_sub(1)
        } else {
            (*at + 1).min(limit)
        };
        true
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
        let inspect = self.workspace.surface == Surface::Inspect;
        let page = if light.is_some() {
            Page::Light {
                from_inspect: inspect,
            }
        } else if inspect {
            Page::Inspect
        } else {
            Page::Selection
        };
        self.workspace.placement = None;
        self.tools.panels.push(Panel {
            page,
            scroll: self.workspace.scroll,
            handle: h,
            origin,
            light,
        });
        self.show_surface("viewport")
    }

    fn release_panel(&mut self, i: usize, close: bool) -> Result<(), String> {
        let h = self.tools.panels[i].handle;
        if !close && self.single_object() == Some(h) {
            let panel = &self.tools.panels[i];
            let (area, page, scroll) = (self.pin_rect(panel), panel.page, panel.scroll);
            match page {
                Page::Selection => (),
                Page::Inspect => self.show_surface("inspect")?,
                Page::Light { from_inspect } => {
                    self.resume_light(self.cached_light(panel))?;
                    let parent = if from_inspect {
                        Surface::Inspect
                    } else {
                        Surface::Scene
                    };
                    self.workspace.return_surface = Some((parent, scroll));
                    self.workspace.surface = Surface::Scene;
                }
            }
            self.workspace.scroll = scroll;
            self.remember_card(Some(area));
        }
        self.tools.panels.remove(i);
        if close
            && Some(h) == self.single_object()
            && !self.tools.active()
            && !self.workspace.drafting()
        {
            self.clear_selection();
        }
        Ok(())
    }

    fn focus_pin(&mut self, handle: SceneHandle, action: &Action) -> Result<(), String> {
        // Browsing a pin must not steal an in-progress preview or change a draft's target.
        if self.tools.active() || self.workspace.drafting() {
            if matches!(
                action,
                Action::Header
                    | Action::Inspect
                    | Action::Back
                    | Action::Start(ToolChoice::LightSettings)
            ) {
                return Ok(());
            }
            return Err("Finish the current request or preview first".into());
        }
        if Some(handle) != self.single_object() {
            self.select(handle)?;
        }
        if matches!(self.workspace.surface, Surface::Inspect | Surface::Ask) {
            self.show_surface("viewport")?;
        }
        Ok(())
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
        if let Action::Reposition(area) = action {
            self.start_panel_drag(h, area, [x, y], false);
            return Ok(());
        }
        let i = self
            .tools
            .panels
            .iter()
            .position(|p| p.handle == h)
            .ok_or("Panel is no longer available")?;
        if matches!(action, Action::Unpin | Action::Close) {
            return self.release_panel(i, matches!(action, Action::Close));
        }
        let mut action = action;
        if let Action::Bill(index) = action {
            if matches!(
                self.bill_for(Some(h), 1)
                    .get(index)
                    .and_then(|line| line.act.as_ref()),
                Some(RowAct::LightSettings)
            ) {
                action = Action::Start(ToolChoice::LightSettings);
            }
        }
        self.focus_pin(h, &action)?;
        // Raise only the panel being used. Resolve its rows against its own object.
        let mut panel = self.tools.panels.remove(i);
        let area = self.pin_rect(&panel);
        panel.origin = [area.x, area.y];
        let top = self.tools.panels.len();
        self.tools.panels.push(panel);
        let panel = &mut self.tools.panels[top];
        match action {
            Action::Header => self.start_panel_drag(h, area, [x, y], true),
            Action::Inspect => {
                panel.page = Page::Inspect;
                panel.scroll = 0;
            }
            Action::Back => {
                panel.page = match panel.page {
                    Page::Light { from_inspect: true } => Page::Inspect,
                    Page::Inspect
                    | Page::Selection
                    | Page::Light {
                        from_inspect: false,
                    } => Page::Selection,
                };
            }
            Action::Start(ToolChoice::LightSettings) => {
                panel.page = Page::Light {
                    from_inspect: panel.page == Page::Inspect,
                };
            }
            Action::Start(choice) => {
                self.remember_card(Some(area));
                self.begin_preview(&choice)?;
            }
            Action::Bill(index) => self.press_bill_row(index, x)?,
            Action::Move => {
                self.show_surface("move")?;
                self.set_gizmo_mode("translate")?;
            }
            Action::Ask => {
                self.remember_card(Some(area));
                self.show_surface("ask")?;
            }
            Action::Adjust(track) => {
                self.resume_light(self.cached_light(&self.tools.panels[top]))?;
                if let Err(error) = self.set_tool(&track.field, track.at(x)) {
                    self.finish_tool(false)?;
                    return Err(error);
                }
                self.workspace.inline = Some(h);
                self.workspace.slider = Some(track);
            }
            Action::Reposition(_) | Action::Pin(_) | Action::Unpin | Action::Close => (),
        }
        Ok(())
    }

    fn start_panel_drag(
        &mut self,
        handle: SceneHandle,
        start: Rect,
        [x, y]: [f32; 2],
        pinned: bool,
    ) {
        self.workspace.pin_drag = Some(Drag {
            handle,
            offset: [x - start.x, y - start.y],
            start,
            pinned,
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
        if !drag.pinned {
            if self.single_object() != Some(drag.handle) {
                return true;
            }
            if cancel {
                self.workspace.placement = drag.previous;
            } else if drag.moved {
                self.workspace.placement = Some(Placement {
                    handle: drag.handle,
                    camera: self.camera(),
                    origin: [x, y],
                });
            }
        } else if drag.moved {
            let r = if cancel {
                drag.start
            } else {
                self.bound_card(Rect { x, y, ..drag.start })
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
                    let r = self.pin_rect(p);
                    let page = match p.page {
                        Page::Selection => "selection",
                        Page::Inspect => "inspect",
                        Page::Light { .. } => "light_settings",
                    };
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
                        ("page", string(page)),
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
