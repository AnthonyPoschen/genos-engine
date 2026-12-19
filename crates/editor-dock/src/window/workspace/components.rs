use super::super::{
    custom::{Binding, Component, InspectRow, Kind, Range},
    px, Rect, SceneHandle,
};
use super::controls::Act;
use super::draw::{rect, Color, Frame, BG, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::submenu::Trigger;
use super::{Editor, Surface};
use genos_json::Value;

#[derive(Debug)]
pub(super) struct Drag {
    id: String,
    inspector: bool,
    pub binding: String,
    pub value: f64,
    range: Range,
    left: f32,
    width: f32,
    selection: Option<SceneHandle>,
    scene: String,
    surface: Surface,
}

impl Drag {
    pub fn update(&mut self, x: f32) {
        let t = f64::from(((x - self.left) / self.width).clamp(0., 1.));
        self.value = self
            .range
            .snap(self.range.min + t * (self.range.max - self.range.min));
    }
    pub fn matches(&self, editor: &Editor) -> bool {
        self.scene == editor.scene_name()
            && self.selection == editor.selection
            && editor.workspace.surface == self.surface
            && !editor.tools.active()
            && if self.inspector {
                editor
                    .kind_of(self.selection)
                    .and_then(|kind| editor.custom.layout.inspectors.get(kind))
                    .zip(self.selection)
                    .is_some_and(|(rows, h)| {
                        rows.iter().enumerate().any(|(index, row)| {
                            row.bind == self.binding
                                && row.widget == "slider"
                                && InspectRow::control_id(h, index) == self.id
                                && row.visible(editor, h)
                        })
                    })
            } else {
                editor.custom.layout.components.iter().any(|c| {
                    c.id == self.id && c.bind == self.binding && editor.component_visible(c)
                })
            }
    }
}

fn change_action(target: Option<SceneHandle>, bind: &str, value: Value) -> Act {
    if let Some(h) = target {
        Act::Panel(h, super::pins::Action::Bind(bind.to_owned(), value))
    } else {
        Act::Component(bind.to_owned(), value)
    }
}

fn next_value(kind: &Kind, current: &Value) -> Option<Value> {
    match kind {
        Kind::Toggle => Some(Value::Bool(!current.as_bool()?)),
        Kind::Choice(steps) if !steps.is_empty() => {
            let n = current.as_f64()?;
            let i = steps
                .iter()
                .position(|s| (s.value - n).abs() < 1e-6)
                .map_or(0, |i| (i + 1) % steps.len());
            Some(genos_json::float(steps[i].value))
        }
        Kind::Text | Kind::Button | Kind::Slider(_) | Kind::Choice(_) => None,
    }
}

impl Editor {
    pub(super) fn component_visible(&self, c: &Component) -> bool {
        let surface = if c.settings {
            Surface::Settings
        } else {
            Surface::Scene
        };
        c.visible
            && (c.widget != "color" || self.light_selected())
            && self.workspace.surface == surface
            && c.target.matches(self, self.selection)
    }

    fn component_rect(&self, c: &Component, next: &mut f32) -> Option<Rect> {
        let [width, height] = self.viewport;
        let size = c.panel.width.unwrap_or(256.).min(width - 28.);
        let x = c
            .panel
            .x
            .unwrap_or(width - size - 14.)
            .min(width - size - 4.)
            .max(0.);
        let y = c
            .panel
            .y
            .unwrap_or(*next)
            .min(height - c.height - 4.)
            .max(0.);
        if c.panel.y.is_none() {
            if *next + c.height > height {
                return None;
            }
            *next += c.height + 8.;
        }
        Some(rect(x, y, size, c.height))
    }

    pub(super) fn draw_components(&self, ui: &mut Frame) {
        let mut next = if self.viewport[0] < 760. { 68. } else { 14. };
        for c in &self.custom.layout.components {
            if !self.component_visible(c) {
                continue;
            }
            let Some(binding) = self.binding(&c.bind).filter(|b| b.reason.is_none()) else {
                continue;
            };
            if let Some(r) = self.component_rect(c, &mut next) {
                self.draw_control(ui, c, r, binding);
            }
        }
    }

    pub(super) fn draw_control(&self, ui: &mut Frame, c: &Component, r: Rect, binding: Binding) {
        self.draw_bound_control(ui, c, r, binding, None);
    }

    pub(super) fn draw_bound_control(
        &self,
        ui: &mut Frame,
        c: &Component,
        r: Rect,
        binding: Binding,
        target: Option<SceneHandle>,
    ) {
        if !c.settings {
            ui.panel(r);
        }
        if c.widget == "color" {
            if let Some(picker) = target.or(self.selection).and_then(|h| self.light_picker(h)) {
                let button = Rect {
                    h: if target.is_some() { 42. } else { r.h },
                    ..r
                };
                let action = Trigger::action(ui, c, target);
                let open = self
                    .workspace
                    .submenu
                    .as_ref()
                    .is_some_and(|m| m.belongs_to(c, target));
                picker.button(
                    ui,
                    button,
                    c.label.as_deref().unwrap_or("Color"),
                    action,
                    open,
                );
            }
            return;
        }
        self.draw_value(ui, c, r, binding, target);
    }

    fn draw_value(
        &self,
        ui: &mut Frame,
        c: &Component,
        r: Rect,
        mut binding: Binding,
        target: Option<SceneHandle>,
    ) {
        let change = |value| change_action(target, &c.bind, value);
        let Rect { x, y, w: width, .. } = r;
        let accent = c.accent.map_or(MINT, Color::Rgb);
        let label = c.label.as_ref().unwrap_or(&binding.label);
        let mut bg = BG;
        let interactive = c.widget != "readout";
        if interactive && ui.hot(r) {
            bg = SOFT;
            ui.round(r, 11., bg);
        }
        if c.widget == "button" {
            ui.round(rect(x + 11., y + 11., 3., r.h - 22.), 1., accent);
            ui.centered(rect(x + 18., y, width - 28., r.h), label, TEXT, bg);
            ui.hits.push((r, change(Value::Null)));
            return;
        }
        if let Some(drag) = self
            .workspace
            .component_drag
            .as_ref()
            .filter(|d| d.id == c.id && (!d.inspector || target == d.selection))
        {
            binding.value = genos_json::float(drag.value);
        }
        let display = binding.display();
        let right = (ui.font.width(&display) + 12.).min(width * 0.53);
        let top = if let Some(range) = c.range {
            let value = binding.value.as_f64().unwrap_or(range.min);
            let fraction = px(((value - range.min) / (range.max - range.min)).clamp(0., 1.))
                .unwrap_or_default();
            let left = x + 16.;
            let track = width - 32.;
            let rail = y + r.h - if c.settings { 9. } else { 19. };
            ui.round(rect(left, rail, track, 4.), 2., LINE);
            ui.round(rect(left, rail, track * fraction, 4.), 2., accent);
            ui.round(
                rect(left + track * fraction - 6., rail - 4., 12., 12.),
                6.,
                accent,
            );
            let drag = Drag {
                inspector: target.is_some(),
                id: c.id.clone(),
                binding: c.bind.clone(),
                value,
                range,
                left,
                width: track,
                selection: target.or(self.selection),
                scene: self.scene_name().into(),
                surface: self.workspace.surface,
            };
            ui.hits.push((
                r,
                if let Some(h) = target {
                    Act::Panel(h, super::pins::Action::Drag(drag))
                } else {
                    Act::Drag(drag)
                },
            ));
            if c.settings {
                r.h - 14.
            } else {
                r.h - 24.
            }
        } else {
            r.h
        };
        let value_area = rect(x + width - right - 10., y, right, top);
        ui.text(
            rect(x + 14., y, width - right - 28., top),
            label,
            if interactive { TEXT } else { MUTED },
            bg,
        );
        let mut value_bg = bg;
        if interactive && c.range.is_none() {
            let Some(value) = next_value(&binding.kind, &binding.value) else {
                return;
            };
            let action = if c.submenu.is_some() {
                Trigger::action(ui, c, target)
            } else {
                change(value)
            };
            ui.hits.push((r, action));
            value_bg = if ui.hot(r) { HOT } else { SOFT };
            ui.round(
                rect(value_area.x, y + (top - 28.) / 2., right, 28.),
                7.,
                value_bg,
            );
        }
        ui.centered(
            value_area,
            &display,
            if interactive { accent } else { TEXT },
            value_bg,
        );
    }
}
