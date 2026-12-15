use super::super::{
    custom::{Component, Kind, Range},
    px, Rect, SceneHandle,
};
use super::controls::Act;
use super::draw::{rect, Color, Frame, BG, HOT, LINE, MINT, MUTED, SOFT, TEXT};
use super::{Editor, Surface};
use genos_json::Value;

#[derive(Debug)]
pub(super) struct Drag {
    id: String,
    pub binding: String,
    pub value: f64,
    range: Range,
    left: f32,
    width: f32,
    selection: Option<SceneHandle>,
    scene: String,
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
            && editor.workspace.surface == Surface::Scene
            && !editor.tools.active()
            && editor
                .custom
                .layout
                .components
                .iter()
                .any(|c| c.id == self.id && c.bind == self.binding && c.visible)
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
    fn component_rect(&self, c: &Component, next: &mut f32) -> Option<Rect> {
        if !c.visible
            || c.kind
                .as_deref()
                .is_some_and(|k| self.kind_of(self.selection) != Some(k))
            || c.scene
                .as_deref()
                .is_some_and(|name| self.scene_name() != name)
        {
            return None;
        }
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
            let Some(mut binding) = self.binding(&c.bind).filter(|b| b.reason.is_none()) else {
                continue;
            };
            let Some(r) = self.component_rect(c, &mut next) else {
                continue;
            };
            let Rect { x, y, w: width, .. } = r;
            let accent = c.accent.map_or(MINT, Color::Rgb);
            let label = c.label.as_ref().unwrap_or(&binding.label);
            ui.panel(r);
            let mut bg = BG;
            let interactive = c.widget != "readout";
            if interactive && ui.hot(r) {
                bg = SOFT;
                ui.round(r, 11., bg);
            }
            if c.widget == "button" {
                ui.round(rect(x + 11., y + 11., 3., r.h - 22.), 1., accent);
                ui.centered(rect(x + 18., y, width - 28., r.h), label, TEXT, bg);
                ui.hits
                    .push((r, Act::Component(c.bind.clone(), Value::Null)));
                continue;
            }
            if let Some(drag) = self
                .workspace
                .component_drag
                .as_ref()
                .filter(|d| d.id == c.id)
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
                let rail = y + r.h - 19.;
                ui.round(rect(left, rail, track, 4.), 2., LINE);
                ui.round(rect(left, rail, track * fraction, 4.), 2., accent);
                ui.round(
                    rect(left + track * fraction - 6., rail - 4., 12., 12.),
                    6.,
                    accent,
                );
                ui.hits.push((
                    r,
                    Act::Drag(Drag {
                        id: c.id.clone(),
                        binding: c.bind.clone(),
                        value,
                        range,
                        left,
                        width: track,
                        selection: self.selection,
                        scene: self.scene_name().into(),
                    }),
                ));
                r.h - 24.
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
                    continue;
                };
                ui.hits.push((r, Act::Component(c.bind.clone(), value)));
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
}
